use crate::commands::{file_ops, maa_core, utils, AppConfigState, MaaState};
use crate::schedule::{self, Journal, Phase, Status, Step};
use chrono::Local;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, State};

const EXECUTOR_TIMEOUT: Duration = Duration::from_secs(90);
const BUSY: &str = "GLOBAL_SCHEDULE_BUSY";

pub(crate) fn claim_manual(state: &MaaState, instance_id: &str) -> Result<u64, String> {
    state
        .schedule
        .lock()
        .map_err(|e| e.to_string())?
        .begin_manual(instance_id)
        .ok_or_else(|| BUSY.to_string())
}

pub(crate) fn release_manual(state: &MaaState, token: u64) {
    if let Ok(mut schedule) = state.schedule.lock() {
        schedule.end_manual(token);
    }
}

pub(crate) fn renew_manual(state: &MaaState, token: u64) -> Result<(), String> {
    if state
        .schedule
        .lock()
        .map_err(|e| e.to_string())?
        .renew_manual(token)
    {
        Ok(())
    } else {
        Err(BUSY.into())
    }
}

/// Keep admission until the native start request settles, including on failed RPCs.
pub(crate) struct Submission<'a> {
    state: &'a MaaState,
    token: u64,
    scheduled: bool,
    temporary: bool,
}

impl Drop for Submission<'_> {
    fn drop(&mut self) {
        if let Ok(mut schedule) = self.state.schedule.lock() {
            if self.scheduled {
                if let Some(active) = schedule.active.as_mut() {
                    if active
                        .step
                        .as_ref()
                        .is_some_and(|step| step.token == self.token)
                    {
                        active.submission_in_progress = false;
                    }
                }
            } else {
                schedule.leave_manual(self.token);
                if self.temporary {
                    schedule.end_manual(self.token);
                }
            }
        }
    }
}

impl Submission<'_> {
    pub(crate) fn record_generation(&self, instance_id: &str) {
        if !self.scheduled {
            return;
        }
        let Ok(mut schedule) = self.state.schedule.lock() else {
            return;
        };
        let Some(active) = schedule.active.as_mut() else {
            return;
        };
        if !active
            .step
            .as_ref()
            .is_some_and(|step| step.token == self.token)
        {
            return;
        }
        active.generation = self.state.instances.lock().ok().and_then(|instances| {
            instances
                .get(instance_id)
                .map(|instance| instance.run_completion.generation())
        });
    }
}

pub(crate) fn admit_submission<'a>(
    state: &'a MaaState,
    instance_id: &str,
    token: Option<u64>,
    allow_scheduled: bool,
) -> Result<Submission<'a>, String> {
    let mut queue = state.schedule.lock().map_err(|e| e.to_string())?;
    let (token, scheduled, temporary) = match token {
        Some(token) if queue.enter_manual(token, instance_id) => (token, false, false),
        Some(token) if allow_scheduled && queue.step_owns(token, instance_id) => {
            let active = queue.active.as_mut().ok_or(BUSY)?;
            if active.submission_in_progress || active.generation.is_some() {
                return Err(BUSY.to_string());
            }
            active.submission_in_progress = true;
            (token, true, false)
        }
        Some(_) => return Err(BUSY.to_string()),
        None => {
            let token = queue.begin_manual(instance_id).ok_or(BUSY)?;
            queue.enter_manual(token, instance_id);
            (token, false, true)
        }
    };
    Ok(Submission {
        state,
        token,
        scheduled,
        temporary,
    })
}

pub(crate) fn current_status(state: &MaaState) -> Result<Status, String> {
    Ok(state
        .schedule
        .lock()
        .map_err(|e| e.to_string())?
        .status(Instant::now()))
}

pub(crate) fn request_stop(state: &MaaState) -> Result<(), String> {
    state.schedule.lock().map_err(|e| e.to_string())?.cancel();
    Ok(())
}

pub(crate) fn cancel_instance_schedule(state: &MaaState, instance_id: &str) {
    if let Ok(mut queue) = state.schedule.lock() {
        if queue
            .active
            .as_ref()
            .and_then(|active| active.step.as_ref())
            .is_some_and(|step| step.instance_id == instance_id)
        {
            queue.cancel();
        }
    }
}

#[tauri::command]
pub fn schedule_status(state: State<'_, Arc<MaaState>>) -> Result<Status, String> {
    current_status(&state)
}

#[tauri::command]
pub fn stop_schedule(state: State<'_, Arc<MaaState>>) -> Result<(), String> {
    request_stop(&state)
}

#[tauri::command]
pub fn begin_manual_task(
    state: State<'_, Arc<MaaState>>,
    instance_id: String,
) -> Result<u64, String> {
    claim_manual(&state, &instance_id)
}

#[tauri::command]
pub fn end_manual_task(state: State<'_, Arc<MaaState>>, token: u64) {
    release_manual(&state, token);
}

#[tauri::command]
pub fn renew_manual_task(state: State<'_, Arc<MaaState>>, token: u64) -> Result<(), String> {
    renew_manual(&state, token)
}

#[tauri::command]
pub fn poll_schedule_executor(
    state: State<'_, Arc<MaaState>>,
    executor: String,
) -> Result<Option<Step>, String> {
    let mut queue = state.schedule.lock().map_err(|e| e.to_string())?;
    let now = Instant::now();
    if let Some(active) = queue.active.as_mut() {
        if !active.cancel_requested && active.executor.as_deref() == Some(executor.as_str()) {
            active.last_heartbeat = Some(now);
        }
    } else {
        let instances = state.instances.lock().map_err(|e| e.to_string())?;
        queue.promote(instances.values().all(|instance| !instance.is_running()));
    }
    let step = queue.dispatch(now);
    if let Some(active) = queue.active.as_mut().filter(|_| step.is_some()) {
        active.executor = Some(executor);
        active.last_heartbeat = Some(now);
    }
    Ok(step)
}

#[tauri::command]
pub fn report_schedule_start(
    state: State<'_, Arc<MaaState>>,
    executor: String,
    token: u64,
) -> Result<(), String> {
    let mut queue = state.schedule.lock().map_err(|e| e.to_string())?;
    if let Some(active) = queue.active.as_mut() {
        if active.phase == Phase::Starting
            && active.executor.as_deref() == Some(executor.as_str())
            && active.step.as_ref().is_some_and(|step| step.token == token)
        {
            active.start_reported = true;
            active.phase = Phase::Running;
        }
    }
    Ok(())
}

enum Work {
    Stop(String),
    Export(Step, bool),
}

fn collect_work(state: &MaaState) -> Option<Work> {
    let mut queue = state.schedule.lock().ok()?;
    queue.expire_manual(EXECUTOR_TIMEOUT);
    let active = queue.active.as_mut()?;
    let step = active.step.as_ref()?.clone();
    if active.phase == Phase::Exporting {
        return None;
    }
    let now = Instant::now();
    let expired = active
        .last_heartbeat
        .is_some_and(|seen| seen.elapsed() > EXECUTOR_TIMEOUT);
    active.cancel_requested |= expired;
    if active.cancel_requested && !active.stop_sent {
        active.stop_sent = true;
        return Some(Work::Stop(step.instance_id));
    }
    if active.submission_in_progress || (!active.start_reported && !expired) {
        return None;
    }
    let instances = state.instances.lock().ok()?;
    let runtime = instances.get(&step.instance_id);
    if runtime.is_some_and(|instance| instance.is_running()) {
        if active.cancel_requested {
            return Some(Work::Stop(step.instance_id));
        }
        return None;
    }
    let success = runtime.is_some_and(|instance| {
        active.generation == Some(instance.run_completion.generation())
            && instance.task_run_state.overall_status.as_deref() == Some("Succeeded")
    });
    if active.wants_export() && active.generation.is_some() {
        active.phase = Phase::Exporting;
        Some(Work::Export(step, success))
    } else {
        queue.finish_step(success, now);
        None
    }
}

fn export_step(state: &MaaState, config: &AppConfigState, step: &Step) -> Result<(), String> {
    let logs = state
        .log_buffer
        .lock()
        .map_err(|e| e.to_string())?
        .get_all()
        .get(&step.instance_id)
        .map(|entries| entries.iter().cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    let saved_config = config.config.lock().map_err(|e| e.to_string())?;
    let name = saved_config
        .get("instances")
        .and_then(|instances| instances.as_array())
        .and_then(|instances| {
            instances.iter().find(|instance| {
                instance.get("id").and_then(|id| id.as_str()) == Some(step.instance_id.as_str())
            })
        })
        .and_then(|instance| instance.get("name"))
        .and_then(|name| name.as_str())
        .unwrap_or(&step.instance_id)
        .to_owned();
    drop(saved_config);
    let (project_name, project_version) = {
        let interface = config.project_interface.lock().map_err(|e| e.to_string())?;
        let field = |key| {
            interface.as_ref()?.get(key)?.as_str().map(str::to_owned)
        };
        (field("name"), field("version"))
    };
    let path = file_ops::export_scheduled_step_logs(
        &utils::get_app_data_dir()?,
        &name,
        project_name,
        project_version,
        &logs,
    )?;
    log::info!("Schedule step '{}' exported logs to {}", name, path);
    Ok(())
}

fn enqueue_due(
    state: &MaaState,
    path: &Path,
    journal: &mut Journal,
    journal_path: &Path,
) -> Result<(), String> {
    let config = schedule::read_config_at(path)?.config;
    state.schedule.lock().map_err(|e| e.to_string())?.enqueue(
        &config,
        Local::now(),
        journal,
        journal_path,
    )
}

pub(crate) fn start_worker(app: AppHandle, state: Arc<MaaState>, config: Arc<AppConfigState>) {
    tauri::async_runtime::spawn(async move {
        let Ok(dir) = schedule::executable_directory() else {
            return;
        };
        let config_path = dir.join(schedule::CONFIG_FILENAME);
        let journal_path = dir.join("cache").join("mxu-schedule-slots.json");
        let mut journal = match Journal::load(&journal_path) {
            Ok(journal) => journal,
            Err(error) => {
                log::error!("Cannot load schedule journal: {error}");
                return;
            }
        };
        if let Ok(mut queue) = state.schedule.lock() {
            queue.record_restart(&journal);
        }
        let mut last_error = None;
        let mut ticker = tokio::time::interval(Duration::from_secs(1));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            let error = enqueue_due(&state, &config_path, &mut journal, &journal_path).err();
            if error != last_error {
                if let Some(error) = &error {
                    log::error!("Cannot enqueue scheduled plans: {error}");
                }
                last_error = error;
            }
            match collect_work(&state) {
                Some(Work::Stop(id)) => {
                    state.pre_action_stop_requests.set(id.clone(), true);
                    let _ = maa_core::stop_task_impl(&app, &state, &id);
                }
                Some(Work::Export(step, success)) => {
                    let state = Arc::clone(&state);
                    let config = Arc::clone(&config);
                    tauri::async_runtime::spawn_blocking(move || {
                        let result = export_step(&state, &config, &step);
                        if let Err(error) = &result {
                            log::error!("Scheduled log export or cleanup failed: {error}");
                        }
                        if let Ok(mut queue) = state.schedule.lock() {
                            queue.finish_step(success && result.is_ok(), Instant::now());
                        }
                    });
                }
                None => {}
            }
            if let Ok(queue) = state.schedule.lock() {
                if let Err(error) = queue.sync_unfinished(&mut journal, &journal_path) {
                    log::warn!("Cannot update schedule execution journal: {error}");
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::{Plan, ScheduleConfig};
    use chrono::TimeZone;

    #[test]
    fn scheduled_admission_is_exclusive_until_cancellation_and_inflight_cleanup() {
        let state = MaaState::default();
        let dir = tempfile::tempdir().unwrap();
        let config = ScheduleConfig {
            enabled: true,
            legacy_reviewed: true,
            plans: vec![Plan {
                id: "early".into(),
                name: "early".into(),
                time: "04:00".into(),
                enabled: true,
                weekdays: vec![1],
                rest_seconds: 60,
                instance_ids: vec!["A".into(), "B".into()],
                continue_on_failure: true,
                export_logs: false,
            }],
        };
        let step = {
            let mut queue = state.schedule.lock().unwrap();
            queue
                .enqueue(
                    &config,
                    Local
                        .with_ymd_and_hms(2026, 12, 7, 4, 0, 0)
                        .earliest()
                        .unwrap(),
                    &mut Journal::default(),
                    &dir.path().join("slots.json"),
                )
                .unwrap();
            queue.promote(true);
            let step = queue.dispatch(Instant::now()).unwrap();
            queue.active.as_mut().unwrap().last_heartbeat = Some(Instant::now());
            step
        };
        assert!(claim_manual(&state, "B").is_err());
        assert!(admit_submission(&state, "A", Some(step.token), false).is_err());
        assert!(admit_submission(&state, "B", Some(step.token), true).is_err());
        let admission = admit_submission(&state, "A", Some(step.token), true).unwrap();
        assert!(admit_submission(&state, "A", Some(step.token), true).is_err());
        request_stop(&state).unwrap();
        assert!(matches!(collect_work(&state), Some(Work::Stop(id)) if id == "A"));

        state
            .schedule
            .lock()
            .unwrap()
            .active
            .as_mut()
            .unwrap()
            .start_reported = true;
        assert!(collect_work(&state).is_none());
        assert!(claim_manual(&state, "B").is_err());
        drop(admission);
        assert!(collect_work(&state).is_none());
        assert!(claim_manual(&state, "B").is_ok());
    }
}
