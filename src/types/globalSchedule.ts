import type { SchedulePolicy } from './interface';

export interface GlobalSchedulePlan {
  id: string;
  name: string;
  enabled: boolean;
  weekdays: number[];
  time: string;
  restSeconds: number;
  instanceIds: string[];
  continueOnFailure: boolean;
  exportLogs: boolean;
}

export interface GlobalScheduleConfig {
  enabled: boolean;
  plans: GlobalSchedulePlan[];
  legacyReviewed: boolean;
}

export function createSchedulePlan(name: string, id: string): GlobalSchedulePlan {
  return {
    id,
    name,
    enabled: true,
    weekdays: [0, 1, 2, 3, 4, 5, 6],
    time: '04:00',
    restSeconds: 60,
    instanceIds: [],
    continueOnFailure: false,
    exportLogs: false,
  };
}

interface LegacyScheduledInstance {
  id: string;
  name: string;
  schedulePolicies?: SchedulePolicy[];
}

export function previewLegacySchedules(
  instances: readonly LegacyScheduledInstance[],
): GlobalSchedulePlan[] {
  return instances.flatMap((instance) =>
    (instance.schedulePolicies ?? []).flatMap((policy) => {
      if (!policy.enabled || !policy.weekdays.length) return [];
      return (policy.times ?? []).filter(validScheduleTime).map((time) => ({
        ...createSchedulePlan(
          instance.name + ' · ' + policy.name,
          'legacy:' + JSON.stringify([instance.id, policy.id, time]),
        ),
        weekdays: [...policy.weekdays],
        time,
        instanceIds: [instance.id],
      }));
    }),
  );
}

export function validScheduleTime(time: string): boolean {
  return /^(?:[01]\d|2[0-3]):[0-5]\d$/.test(time);
}

export function validSchedulePlan(plan: GlobalSchedulePlan): boolean {
  return (
    plan.name.trim().length > 0 &&
    validScheduleTime(plan.time) &&
    plan.weekdays.some((day) => Number.isInteger(day) && day >= 0 && day <= 6) &&
    Number.isInteger(plan.restSeconds) &&
    plan.restSeconds >= 0 &&
    plan.restSeconds <= 86400 &&
    plan.instanceIds.length > 0 &&
    plan.instanceIds.every(Boolean)
  );
}
