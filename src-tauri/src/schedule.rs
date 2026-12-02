//! Ordering and admission for project-wide scheduled runs.

use chrono::{DateTime, Datelike, Local, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScheduleConfig {
    pub enabled: bool,
    pub plans: Vec<Plan>,
    pub legacy_reviewed: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub weekdays: Vec<u32>,
    pub time: String,
    pub rest_seconds: u64,
    pub instance_ids: Vec<String>,
    #[serde(default)]
    pub continue_on_failure: bool,
    #[serde(default)]
    pub export_logs: bool,
}

impl Plan {
    fn trigger_time(&self) -> Option<NaiveTime> {
        let time = NaiveTime::parse_from_str(&self.time, "%H:%M").ok()?;
        (self.time == time.format("%H:%M").to_string()
            && !self.id.is_empty()
            && !self.name.trim().is_empty()
            && self.rest_seconds <= 86400
            && !self.instance_ids.is_empty()
            && self.instance_ids.iter().all(|id| !id.is_empty()))
        .then_some(time)
    }
}

pub(crate) const CONFIG_FILENAME: &str = "mxu-schedule.json";
static CONFIG_ACCESS: Mutex<()> = Mutex::new(());

#[derive(Serialize)]
pub struct ConfigSnapshot {
    pub config: ScheduleConfig,
    pub revision: String,
}

#[derive(Deserialize)]
pub struct SaveConfig {
    pub config: ScheduleConfig,
    pub revision: String,
}

pub fn executable_directory() -> Result<PathBuf, String> {
    std::env::current_exe()
        .map_err(|error| error.to_string())?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "MXU executable has no parent directory".to_string())
}

pub(crate) fn read_config_at(path: &Path) -> Result<ConfigSnapshot, String> {
    use sha2::{Digest, Sha256};

    let contents = match std::fs::read(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error.to_string()),
    };
    let payload = contents
        .strip_prefix(&[0xef, 0xbb, 0xbf])
        .unwrap_or(&contents);
    let config = if payload.is_empty() {
        ScheduleConfig::default()
    } else {
        serde_json::from_slice(payload).map_err(|error| error.to_string())?
    };
    Ok(ConfigSnapshot {
        config,
        revision: format!("{:x}", Sha256::digest(&contents)),
    })
}

fn save_config_at(path: &Path, request: SaveConfig) -> Result<ConfigSnapshot, String> {
    let mut ids = BTreeSet::new();
    if request.config.plans.iter().any(|plan| {
        plan.id.is_empty()
            || !ids.insert(&plan.id)
            || plan.rest_seconds > 86400
            || (plan.enabled
                && (plan.trigger_time().is_none()
                    || plan.weekdays.is_empty()
                    || plan.weekdays.iter().any(|day| *day > 6)))
    }) {
        return Err("INVALID_SCHEDULE_CONFIG".into());
    }
    if read_config_at(path)?.revision != request.revision {
        return Err("SCHEDULE_CONFIG_CHANGED".into());
    }
    write_json_atomically(path, &request.config)?;
    read_config_at(path)
}

fn write_json_atomically(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let parent = path.parent().ok_or("schedule file has no parent")?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let mut stage = tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    serde_json::to_writer_pretty(&mut stage, value).map_err(|error| error.to_string())?;
    stage
        .as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    stage.persist(path).map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn schedule_config() -> Result<ConfigSnapshot, String> {
    let _access = CONFIG_ACCESS.lock().map_err(|error| error.to_string())?;
    read_config_at(&executable_directory()?.join(CONFIG_FILENAME))
}

#[tauri::command]
pub fn save_schedule_config(request: SaveConfig) -> Result<ConfigSnapshot, String> {
    let _access = CONFIG_ACCESS.lock().map_err(|error| error.to_string())?;
    save_config_at(&executable_directory()?.join(CONFIG_FILENAME), request)
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Slot {
    date: i32,
    minute: u32,
    plan_id: String,
}

#[derive(Clone, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Journal {
    consumed: BTreeSet<Slot>,
    #[serde(default)]
    unfinished: BTreeSet<Slot>,
}

impl Journal {
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::File::open(path) {
            Ok(file) => serde_json::from_reader(file).map_err(|error| error.to_string()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn interrupted(&self) -> bool {
        !self.unfinished.is_empty()
    }

    fn replace(&mut self, updated: Self, path: &Path) -> Result<(), String> {
        if updated != *self {
            write_json_atomically(path, &updated)?;
            *self = updated;
        }
        Ok(())
    }
}

struct Batch {
    slot: Slot,
    plan: Plan,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub token: u64,
    pub instance_id: String,
    pub plan_name: String,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Phase {
    Ready,
    Starting,
    Running,
    Exporting,
    Resting(Instant),
}

pub struct ActiveBatch {
    batch: Batch,
    index: usize,
    pub phase: Phase,
    pub step: Option<Step>,
    pub cancel_requested: bool,
    pub generation: Option<u64>,
    pub executor: Option<String>,
    pub last_heartbeat: Option<Instant>,
    pub submission_in_progress: bool,
    pub start_reported: bool,
    pub stop_sent: bool,
    failed: bool,
}

impl ActiveBatch {
    pub fn wants_export(&self) -> bool {
        self.batch.plan.export_logs
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    plan_name: Option<String>,
    instance_id: Option<String>,
    phase: &'static str,
    queued: Vec<String>,
    rest_seconds: Option<u64>,
    last_result: Option<&'static str>,
}

#[derive(Default)]
pub struct Schedule {
    pending: VecDeque<Batch>,
    pub active: Option<ActiveBatch>,
    next_token: u64,
    manual: HashMap<u64, ManualStart>,
    last_result: Option<&'static str>,
}

struct ManualStart {
    instance_id: String,
    heartbeat: Instant,
    in_flight: usize,
    released: bool,
}

impl Schedule {
    pub fn enqueue(
        &mut self,
        config: &ScheduleConfig,
        now: DateTime<Local>,
        journal: &mut Journal,
        path: &Path,
    ) -> Result<(), String> {
        let today = now.num_days_from_ce();
        let time = now
            .time()
            .with_second(0)
            .unwrap()
            .with_nanosecond(0)
            .unwrap();
        self.pending.retain(|batch| {
            config.enabled
                && batch.slot.date == today
                && config
                    .plans
                    .iter()
                    .any(|plan| plan.enabled && plan.id == batch.plan.id)
        });
        if !config.enabled {
            return Ok(());
        }

        let mut candidates = Vec::new();
        let mut seen = BTreeSet::new();
        for plan in &config.plans {
            if !plan.enabled
                || !plan
                    .weekdays
                    .contains(&now.weekday().num_days_from_sunday())
                || plan.trigger_time() != Some(time)
            {
                continue;
            }
            let slot = Slot {
                date: today,
                minute: time.num_seconds_from_midnight() / 60,
                plan_id: plan.id.clone(),
            };
            if !journal.consumed.contains(&slot) && seen.insert(slot.clone()) {
                candidates.push(Batch {
                    slot,
                    plan: plan.clone(),
                });
            }
        }
        if candidates.is_empty() {
            return Ok(());
        }
        let mut updated = journal.clone();
        updated.consumed.retain(|slot| slot.date >= today - 2);
        for batch in &candidates {
            updated.consumed.insert(batch.slot.clone());
            updated.unfinished.insert(batch.slot.clone());
        }
        journal.replace(updated, path)?;
        self.pending.extend(candidates);
        Ok(())
    }

    pub fn record_restart(&mut self, journal: &Journal) {
        if journal.interrupted() {
            self.last_result = Some("interrupted");
        }
    }

    pub fn sync_unfinished(&self, journal: &mut Journal, path: &Path) -> Result<(), String> {
        let mut updated = journal.clone();
        updated.unfinished = self
            .pending
            .iter()
            .map(|batch| batch.slot.clone())
            .chain(self.active.iter().map(|active| active.batch.slot.clone()))
            .collect();
        journal.replace(updated, path)
    }

    pub fn begin_manual(&mut self, instance_id: &str) -> Option<u64> {
        if self.active.is_some()
            || !self.pending.is_empty()
            || self
                .manual
                .values()
                .any(|lease| lease.instance_id == instance_id)
        {
            return None;
        }
        self.next_token += 1;
        self.manual.insert(
            self.next_token,
            ManualStart {
                instance_id: instance_id.to_owned(),
                heartbeat: Instant::now(),
                in_flight: 0,
                released: false,
            },
        );
        Some(self.next_token)
    }

    pub fn renew_manual(&mut self, token: u64) -> bool {
        self.manual
            .get_mut(&token)
            .filter(|lease| !lease.released)
            .is_some_and(|lease| {
                lease.heartbeat = Instant::now();
                true
            })
    }

    pub fn enter_manual(&mut self, token: u64, instance_id: &str) -> bool {
        self.manual
            .get_mut(&token)
            .filter(|lease| !lease.released && lease.instance_id == instance_id)
            .is_some_and(|lease| {
                lease.in_flight += 1;
                true
            })
    }

    pub fn leave_manual(&mut self, token: u64) {
        if let Some(lease) = self.manual.get_mut(&token) {
            lease.in_flight = lease.in_flight.saturating_sub(1);
            if lease.released && lease.in_flight == 0 {
                self.manual.remove(&token);
            }
        }
    }

    pub fn end_manual(&mut self, token: u64) {
        if let Some(lease) = self.manual.get_mut(&token) {
            lease.released = true;
            if lease.in_flight == 0 {
                self.manual.remove(&token);
            }
        }
    }

    pub fn expire_manual(&mut self, threshold: Duration) {
        self.manual
            .retain(|_, lease| lease.in_flight > 0 || lease.heartbeat.elapsed() <= threshold);
    }

    pub fn promote(&mut self, resources_idle: bool) {
        if self.active.is_some() || !resources_idle || !self.manual.is_empty() {
            return;
        }
        self.active = self.pending.pop_front().map(|batch| ActiveBatch {
            batch,
            index: 0,
            phase: Phase::Ready,
            step: None,
            cancel_requested: false,
            generation: None,
            executor: None,
            last_heartbeat: None,
            submission_in_progress: false,
            start_reported: false,
            stop_sent: false,
            failed: false,
        });
    }

    pub fn dispatch(&mut self, now: Instant) -> Option<Step> {
        let active = self.active.as_mut()?;
        if active.cancel_requested
            || !(active.phase == Phase::Ready
                || matches!(active.phase, Phase::Resting(until) if now >= until))
        {
            return None;
        }
        self.next_token += 1;
        let step = Step {
            token: self.next_token,
            instance_id: active.batch.plan.instance_ids[active.index].clone(),
            plan_name: active.batch.plan.name.clone(),
        };
        active.phase = Phase::Starting;
        active.step = Some(step.clone());
        Some(step)
    }

    pub fn step_owns(&self, token: u64, instance_id: &str) -> bool {
        self.active.as_ref().is_some_and(|active| {
            !active.cancel_requested
                && active.phase == Phase::Starting
                && active
                    .step
                    .as_ref()
                    .is_some_and(|step| step.token == token && step.instance_id == instance_id)
        })
    }

    pub fn cancel(&mut self) {
        if let Some(active) = self.active.as_mut() {
            active.cancel_requested = true;
            if matches!(active.phase, Phase::Ready | Phase::Resting(_)) {
                self.active = None;
                self.last_result = Some("cancelled");
            }
        }
    }

    pub fn finish_step(&mut self, success: bool, now: Instant) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        active.failed |= !success;
        if active.cancel_requested
            || (!success && !active.batch.plan.continue_on_failure)
            || active.index + 1 == active.batch.plan.instance_ids.len()
        {
            self.last_result = Some(if active.cancel_requested {
                "cancelled"
            } else if active.failed {
                "failed"
            } else {
                "completed"
            });
            self.active = None;
        } else {
            active.index += 1;
            active.step = None;
            active.generation = None;
            active.executor = None;
            active.last_heartbeat = None;
            active.start_reported = false;
            active.stop_sent = false;
            active.phase =
                Phase::Resting(now + Duration::from_secs(active.batch.plan.rest_seconds));
        }
    }

    pub fn status(&self, now: Instant) -> Status {
        let active = self.active.as_ref();
        let phase = match active.map(|run| &run.phase) {
            None if !self.pending.is_empty() => "queued",
            None => "idle",
            Some(_) if active.is_some_and(|run| run.cancel_requested) => "stopping",
            Some(Phase::Ready) => "ready",
            Some(Phase::Starting) => "starting",
            Some(Phase::Running) => "running",
            Some(Phase::Exporting) => "exporting",
            Some(Phase::Resting(_)) => "resting",
        };
        Status {
            plan_name: active.map(|run| run.batch.plan.name.clone()),
            instance_id: active.map(|run| run.batch.plan.instance_ids[run.index].clone()),
            phase,
            queued: self
                .pending
                .iter()
                .map(|batch| batch.plan.name.clone())
                .collect(),
            rest_seconds: active.and_then(|run| match run.phase {
                Phase::Resting(until) => Some(until.saturating_duration_since(now).as_secs()),
                _ => None,
            }),
            last_result: self.last_result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(day: u32, hour: u32, minute: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 12, day, hour, minute, 0)
            .earliest()
            .unwrap()
    }

    fn plan(id: &str, time: &str, instance_ids: &[&str]) -> Plan {
        Plan {
            id: id.into(),
            name: id.into(),
            enabled: true,
            weekdays: vec![1, 3],
            time: time.into(),
            rest_seconds: 60,
            instance_ids: instance_ids.iter().map(|id| (*id).into()).collect(),
            continue_on_failure: false,
            export_logs: true,
        }
    }

    #[test]
    fn executable_config_is_independent_and_rejects_a_stale_editor() {
        let temp = tempfile::tempdir().unwrap();
        let executable_config = temp.path().join(CONFIG_FILENAME);
        let opened = read_config_at(&executable_config).unwrap();
        let first_revision = opened.revision.clone();
        assert!(opened.config.plans.is_empty());
        let config = ScheduleConfig {
            enabled: true,
            plans: vec![plan("early", "04:00", &["A", "B"])],
            legacy_reviewed: true,
        };
        let saved = save_config_at(
            &executable_config,
            SaveConfig {
                revision: opened.revision,
                config: config.clone(),
            },
        )
        .unwrap();
        assert_ne!(saved.revision, first_revision);
        assert_eq!(saved.config.plans[0].weekdays, [1, 3]);
        assert_eq!(
            read_config_at(&executable_config).unwrap().config.plans[0].instance_ids,
            ["A", "B"]
        );
        let stale = save_config_at(
            &executable_config,
            SaveConfig {
                config,
                revision: first_revision,
            },
        );
        assert_eq!(stale.err().as_deref(), Some("SCHEDULE_CONFIG_CHANGED"));
    }

    #[test]
    fn overlapping_plans_wait_for_all_steps_and_the_configured_rest() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("slots.json");
        let config = ScheduleConfig {
            legacy_reviewed: false,
            enabled: true,
            plans: vec![
                plan("early", "04:00", &["A", "B"]),
                plan("late", "12:00", &["B", "F"]),
            ],
        };
        let mut schedule = Schedule::default();
        let mut journal = Journal::default();
        let now = Instant::now();
        let manual = schedule.begin_manual("A").unwrap();
        schedule
            .enqueue(&config, at(7, 4, 0), &mut journal, &file)
            .unwrap();
        schedule.promote(true);
        assert!(schedule.dispatch(now).is_none());
        assert!(schedule.begin_manual("F").is_none());
        schedule.end_manual(manual);
        schedule.promote(true);
        let a = schedule.dispatch(now).unwrap();
        assert_eq!(a.instance_id, "A");
        assert!(schedule.step_owns(a.token, "A"));
        schedule
            .enqueue(&config, at(7, 12, 0), &mut journal, &file)
            .unwrap();
        assert_eq!(schedule.status(now).queued, ["late"]);
        schedule.finish_step(true, now);
        assert!(schedule.dispatch(now + Duration::from_secs(59)).is_none());
        let next = now + Duration::from_secs(60);
        let b = schedule.dispatch(next).unwrap();
        assert_eq!(b.instance_id, "B");
        assert!(!schedule.step_owns(a.token, "A"));
        schedule.finish_step(true, next);
        schedule.promote(false);
        assert!(schedule.dispatch(next).is_none());
        schedule.promote(true);
        assert_eq!(schedule.dispatch(next).unwrap().instance_id, "B");
    }

    #[test]
    fn weekdays_and_persistent_slots_prevent_replay_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("slots.json");
        let config = ScheduleConfig {
            legacy_reviewed: false,
            enabled: true,
            plans: vec![plan("early", "04:00", &["A"])],
        };
        let mut journal = Journal::default();
        let mut schedule = Schedule::default();
        let now = Instant::now();
        schedule
            .enqueue(&config, at(8, 4, 0), &mut journal, &file)
            .unwrap(); // Tue
        assert_eq!(schedule.status(now).phase, "idle");
        schedule
            .enqueue(&config, at(7, 4, 0), &mut journal, &file)
            .unwrap(); // Mon
        let mut restarted = Schedule::default();
        let mut journal = Journal::load(&file).unwrap();
        restarted
            .enqueue(&config, at(7, 4, 0), &mut journal, &file)
            .unwrap();
        assert_eq!(restarted.status(now).phase, "idle");
        restarted
            .enqueue(&config, at(9, 4, 0), &mut journal, &file)
            .unwrap(); // Wed
        assert_eq!(restarted.status(now).phase, "queued");
    }

    #[test]
    fn same_minute_uses_list_order_and_cancelling_does_not_run_remaining_steps() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("slots.json");
        let config = ScheduleConfig {
            legacy_reviewed: false,
            enabled: true,
            plans: vec![plan("z", "04:00", &["A", "B"]), plan("a", "04:00", &["F"])],
        };
        let now = Instant::now();
        let mut schedule = Schedule::default();
        schedule
            .enqueue(&config, at(7, 4, 0), &mut Journal::default(), &file)
            .unwrap();
        schedule.promote(true);
        let step = schedule.dispatch(now).unwrap();
        assert_eq!(step.plan_name, "z");
        schedule.cancel();
        assert!(!schedule.step_owns(step.token, "A"));
        assert!(schedule.begin_manual("A").is_none());
        schedule.finish_step(true, now);
        assert_eq!(schedule.status(now).last_result, Some("cancelled"));
        schedule.promote(true);
        assert_eq!(schedule.dispatch(now).unwrap().instance_id, "F");
    }
}
