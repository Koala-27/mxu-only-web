import { invoke } from '@tauri-apps/api/core';
import type { GlobalScheduleConfig } from '@/types/globalSchedule';
import { apiGet, apiPost, apiPut } from '@/utils/backendApi';
import { isTauri } from '@/utils/paths';
import { taskStartService } from '@/services/taskStartService';
import { useAppStore } from '@/stores/appStore';
import { loggers } from '@/utils/logger';

export interface ScheduleConfigSnapshot {
  config: GlobalScheduleConfig;
  revision: string;
}

export function loadScheduleConfig(): Promise<ScheduleConfigSnapshot> {
  return isTauri() ? invoke('schedule_config') : apiGet('/schedule/config');
}

export function saveScheduleConfig(
  revision: string,
  config: GlobalScheduleConfig,
): Promise<ScheduleConfigSnapshot> {
  const request = { revision, config };
  return isTauri()
    ? invoke('save_schedule_config', { request })
    : apiPut('/schedule/config', request);
}

export function claimManualStart(instanceId: string): Promise<number> {
  return isTauri()
    ? invoke('begin_manual_task', { instanceId })
    : apiPost('/schedule/manual/claim', { instanceId });
}

export function releaseManualStart(token: number): Promise<void> {
  return isTauri()
    ? invoke('end_manual_task', { token })
    : apiPost('/schedule/manual/release', { token });
}

export function maintainManualStart(token: number): () => void {
  const timer = window.setInterval(() => {
    const renew = isTauri()
      ? invoke('renew_manual_task', { token })
      : apiPost('/schedule/manual/renew', { token });
    void renew.catch((error) => loggers.task.warn('Task admission renewal failed', error));
  }, 20_000);
  return () => window.clearInterval(timer);
}

export interface GlobalScheduleStatus {
  planName: string | null;
  instanceId: string | null;
  phase:
    | 'idle'
    | 'queued'
    | 'ready'
    | 'starting'
    | 'running'
    | 'resting'
    | 'stopping'
    | 'exporting';
  queued: string[];
  restSeconds: number | null;
  lastResult: 'completed' | 'failed' | 'cancelled' | 'interrupted' | null;
}

export function loadScheduleStatus(): Promise<GlobalScheduleStatus> {
  return isTauri() ? invoke('schedule_status') : apiGet('/schedule/status');
}

export function stopActiveSchedule(): Promise<void> {
  return isTauri() ? invoke('stop_schedule') : apiPost('/schedule/stop');
}

interface ScheduledStep {
  token: number;
  instanceId: string;
  planName: string;
}

export function startScheduleExecutor(): () => void {
  if (!isTauri()) return () => {};
  const executor = Array.from(crypto.getRandomValues(new Uint32Array(4)), (part) =>
    part.toString(16).padStart(8, '0'),
  ).join('');
  let polling = false;
  const tick = async () => {
    if (polling || !taskStartService.ready()) return;
    polling = true;
    try {
      const step = await invoke<ScheduledStep | null>('poll_schedule_executor', { executor });
      if (!step) return;
      const run = async () => {
        const instance = useAppStore.getState().instances.find(({ id }) => id === step.instanceId);
        try {
          if (instance) {
            await taskStartService.start(instance, {
              schedulePolicyName: step.planName,
              launchToken: step.token,
            });
          }
        } finally {
          await invoke('report_schedule_start', { executor, token: step.token });
        }
      };
      void run().catch((error) => loggers.task.warn('Scheduled tab preparation failed', error));
    } catch (error) {
      loggers.task.warn('Schedule executor polling failed', error);
    } finally {
      polling = false;
    }
  };
  void tick();
  const timer = window.setInterval(() => void tick(), 2_000);
  return () => window.clearInterval(timer);
}
