import { useEffect, useState } from 'react';
import { ArrowDown, ArrowUp, CalendarClock, Plus, Trash2 } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useAppStore } from '@/stores/appStore';
import {
  loadScheduleConfig,
  loadScheduleStatus,
  saveScheduleConfig,
  stopActiveSchedule,
  type GlobalScheduleStatus,
  type ScheduleConfigSnapshot,
} from '@/services/globalScheduleService';
import {
  createSchedulePlan,
  previewLegacySchedules,
  validSchedulePlan,
  type GlobalScheduleConfig,
  type GlobalSchedulePlan,
} from '@/types/globalSchedule';

const week = [1, 2, 3, 4, 5, 6, 0];
const buttonClass =
  'rounded-md border border-border px-2.5 py-1.5 hover:bg-bg-hover disabled:opacity-40';
const fieldClass = 'min-w-0 rounded-md border border-border bg-bg-primary px-2 py-1.5';

function reordered<T>(items: T[], index: number, offset: number): T[] {
  const result = [...items];
  [result[index], result[index + offset]] = [result[index + offset], result[index]];
  return result;
}

export function GlobalScheduleSection() {
  const { t } = useTranslation();
  const instances = useAppStore((state) => state.instances);
  const [snapshot, setSnapshot] = useState<ScheduleConfigSnapshot>();
  const [status, setStatus] = useState<GlobalScheduleStatus>();
  const [saving, setSaving] = useState(false);
  const [draft, setDraft] = useState<GlobalScheduleConfig | null>(null);
  const [selectedId, setSelectedId] = useState<string>();
  const [feedback, setFeedback] = useState('');
  const config = draft ?? snapshot?.config;
  useEffect(() => {
    let active = true;
    void loadScheduleConfig().then(
      (result) => {
        if (active) setSnapshot(result);
      },
      () => {
        if (active) setFeedback('globalSchedule.loadFailed');
      },
    );
    const refreshStatus = () => {
      void loadScheduleStatus().then(
        (result) => {
          if (active) setStatus(result);
        },
        () => {},
      );
    };
    refreshStatus();
    const timer = window.setInterval(refreshStatus, 2_000);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, []);
  if (!config || !snapshot) {
    return (
      <section id="section-global-schedule">
        <h2>{t('globalSchedule.title')}</h2>
        <p role="status">{t(feedback || 'globalSchedule.loading')}</p>
      </section>
    );
  }
  const plan = config.plans.find((item) => item.id === selectedId) ?? config.plans[0];
  const index = plan ? config.plans.indexOf(plan) : -1;
  const days = t('schedule.weekdays', { returnObjects: true }) as string[];
  const legacy = config.legacyReviewed ? [] : previewLegacySchedules(instances);
  const instanceExists = (id: string) => instances.some((instance) => instance.id === id);

  const edit = (next: GlobalScheduleConfig) => {
    setDraft(next);
    setFeedback('');
  };
  const update = (fields: Partial<GlobalSchedulePlan>) => {
    edit({
      ...config,
      plans: config.plans.map((item) => (item.id === plan?.id ? { ...item, ...fields } : item)),
    });
  };
  const updateTime = (value: string) => {
    update({ time: value.replace(/^(\d{2}:\d{2}):00(?:\.0+)?$/, '$1') });
  };
  const save = async () => {
    const invalid = config.plans.find(
      (item) =>
        !Number.isInteger(item.restSeconds) ||
        item.restSeconds < 0 ||
        item.restSeconds > 86400 ||
        (item.enabled &&
          (!validSchedulePlan(item) || item.instanceIds.some((id) => !instanceExists(id)))),
    );
    if (invalid) {
      setSelectedId(invalid.id);
      setFeedback('globalSchedule.invalid');
      return;
    }
    setSaving(true);
    try {
      setSnapshot(await saveScheduleConfig(snapshot.revision, config));
      setDraft((current) => (current === config ? null : current));
      setFeedback('globalSchedule.saved');
    } catch (error) {
      setFeedback(
        String(error).includes('SCHEDULE_CONFIG_CHANGED')
          ? 'globalSchedule.conflict'
          : 'globalSchedule.saveFailed',
      );
    } finally {
      setSaving(false);
    }
  };

  return (
    <section id="section-global-schedule" className="space-y-4 scroll-mt-4">
      <h2 className="flex items-center gap-2 text-sm font-semibold text-text-primary uppercase tracking-wider">
        <CalendarClock className="h-4 w-4" /> {t('globalSchedule.title')}
      </h2>
      <div className="space-y-4 rounded-xl border border-border bg-bg-secondary p-4">
        {status && (
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border p-3">
            <div className="text-sm">
              <p>
                {t('globalSchedule.phase.' + status.phase)}
                {status.planName ? ' · ' + status.planName : ''}
              </p>
              {status.phase === 'resting' && (
                <p>{t('globalSchedule.countdown', { seconds: status.restSeconds })}</p>
              )}
              {status.queued.length > 0 && (
                <p>{t('globalSchedule.waiting', { plans: status.queued.join(' · ') })}</p>
              )}
              {status.lastResult && <p>{t('globalSchedule.result.' + status.lastResult)}</p>}
            </div>
            {status.planName && (
              <button
                type="button"
                className={buttonClass}
                disabled={status.phase === 'stopping'}
                onClick={() =>
                  void stopActiveSchedule()
                    .then(loadScheduleStatus)
                    .then(setStatus)
                    .catch(() => setFeedback('globalSchedule.stopFailed'))
                }
              >
                {t('globalSchedule.stop')}
              </button>
            )}
          </div>
        )}
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className="text-sm text-text-secondary">{t('globalSchedule.queueHint')}</p>
          <label className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={config.enabled}
              onChange={(e) => edit({ ...config, enabled: e.target.checked })}
            />
            {t('globalSchedule.enabled')}
          </label>
        </div>
        {legacy.length > 0 && (
          <details className="space-y-2 rounded-md border border-border p-3">
            <summary className="cursor-pointer">{t('globalSchedule.legacy')}</summary>
            <ul className="text-sm text-text-secondary">
              {legacy.map((item) => (
                <li key={item.id}>
                  {item.time} · {item.name}
                </li>
              ))}
            </ul>
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                className={buttonClass}
                onClick={() =>
                  edit({
                    ...config,
                    legacyReviewed: true,
                    plans: [...config.plans, ...legacy],
                  })
                }
              >
                {t('globalSchedule.importLegacy')}
              </button>
              <button
                type="button"
                className={buttonClass}
                onClick={() => edit({ ...config, legacyReviewed: true })}
              >
                {t('globalSchedule.dismissLegacy')}
              </button>
            </div>
          </details>
        )}
        <div className="flex flex-wrap gap-2">
          {config.plans.map((item) => (
            <button
              key={item.id}
              type="button"
              aria-pressed={item.id === plan?.id}
              className={buttonClass + (item.id === plan?.id ? ' bg-accent/15 text-accent' : '')}
              onClick={() => setSelectedId(item.id)}
            >
              {item.name || t('globalSchedule.unnamed')} · {item.time}
            </button>
          ))}
          <button
            type="button"
            className={buttonClass}
            onClick={() => {
              const id = Array.from(crypto.getRandomValues(new Uint32Array(4)), (part) =>
                part.toString(16).padStart(8, '0'),
              ).join('');
              const item = createSchedulePlan(
                t('globalSchedule.newName', { number: config.plans.length + 1 }),
                id,
              );
              setSelectedId(item.id);
              edit({ ...config, plans: [...config.plans, item] });
            }}
          >
            <Plus className="mr-1 inline size-4" />
            {t('globalSchedule.addPlan')}
          </button>
        </div>
        {plan && (
          <div className="space-y-3 rounded-lg border border-border p-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <label className="flex items-center gap-2">
                <input
                  type="checkbox"
                  checked={plan.enabled}
                  onChange={(e) => update({ enabled: e.target.checked })}
                />
                {t('globalSchedule.planEnabled')}
              </label>
              <div className="flex gap-2">
                <button
                  type="button"
                  className={buttonClass}
                  disabled={index === 0}
                  aria-label={t('globalSchedule.planUp')}
                  onClick={() => edit({ ...config, plans: reordered(config.plans, index, -1) })}
                >
                  <ArrowUp className="size-4" />
                </button>
                <button
                  type="button"
                  className={buttonClass}
                  disabled={index === config.plans.length - 1}
                  aria-label={t('globalSchedule.planDown')}
                  onClick={() => edit({ ...config, plans: reordered(config.plans, index, 1) })}
                >
                  <ArrowDown className="size-4" />
                </button>
                <button
                  type="button"
                  className={buttonClass}
                  aria-label={t('globalSchedule.deletePlan')}
                  onClick={() =>
                    edit({ ...config, plans: config.plans.filter((item) => item.id !== plan.id) })
                  }
                >
                  <Trash2 className="size-4" />
                </button>
              </div>
            </div>
            <div className="grid gap-2 sm:grid-cols-3">
              <label className="grid gap-1">
                {t('globalSchedule.name')}
                <input
                  className={fieldClass}
                  maxLength={60}
                  value={plan.name}
                  onChange={(e) => update({ name: e.target.value })}
                />
              </label>
              <label className="grid gap-1">
                {t('globalSchedule.time')}
                <input
                  className={fieldClass}
                  type="time"
                  value={plan.time}
                  onInput={(e) => updateTime(e.currentTarget.value)}
                  onChange={(e) => updateTime(e.currentTarget.value)}
                />
              </label>
              <label className="grid gap-1">
                {t('globalSchedule.rest')}
                <input
                  className={fieldClass}
                  type="number"
                  min={0}
                  max={86400}
                  step={1}
                  value={Number.isFinite(plan.restSeconds) ? plan.restSeconds : ''}
                  onChange={(e) => update({ restSeconds: e.target.valueAsNumber })}
                />
              </label>
            </div>
            <fieldset>
              <legend className="mb-1">{t('schedule.repeatDays')}</legend>
              <div className="flex flex-wrap gap-2">
                <button
                  type="button"
                  className={buttonClass}
                  onClick={() => update({ weekdays: [...week] })}
                >
                  {t('schedule.everyday')}
                </button>
                {week.map((day) => (
                  <label
                    key={day}
                    className="flex items-center gap-1 rounded-md border border-border px-2 py-1"
                  >
                    <input
                      type="checkbox"
                      checked={plan.weekdays.includes(day)}
                      onChange={(e) =>
                        update({
                          weekdays: e.target.checked
                            ? [...plan.weekdays, day]
                            : plan.weekdays.filter((item) => item !== day),
                        })
                      }
                    />
                    {days[day]}
                  </label>
                ))}
              </div>
            </fieldset>
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={plan.continueOnFailure}
                onChange={(e) => update({ continueOnFailure: e.target.checked })}
              />
              {t('globalSchedule.continueOnFailure')}
            </label>
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={plan.exportLogs}
                onChange={(e) => update({ exportLogs: e.target.checked })}
              />
              {t('globalSchedule.exportLogs')}
            </label>
            {plan.exportLogs && (
              <p className="text-sm text-text-secondary">{t('globalSchedule.exportHint')}</p>
            )}
            <ol className="space-y-2">
              {plan.instanceIds.map((id, step) => (
                <li key={step} className="flex items-center gap-2">
                  <span>{step + 1}</span>
                  <select
                    className={fieldClass + ' flex-1'}
                    aria-label={t('globalSchedule.step', { number: step + 1 })}
                    value={id}
                    onChange={(e) =>
                      update({
                        instanceIds: plan.instanceIds.map((item, i) =>
                          i === step ? e.target.value : item,
                        ),
                      })
                    }
                  >
                    {!instanceExists(id) && (
                      <option value={id}>{t('globalSchedule.missingInstance')}</option>
                    )}
                    {instances.map((instance) => (
                      <option key={instance.id} value={instance.id}>
                        {instance.name}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    className={buttonClass}
                    aria-label={t('globalSchedule.stepUp')}
                    disabled={step === 0}
                    onClick={() => update({ instanceIds: reordered(plan.instanceIds, step, -1) })}
                  >
                    <ArrowUp className="size-4" />
                  </button>
                  <button
                    type="button"
                    className={buttonClass}
                    aria-label={t('globalSchedule.stepDown')}
                    disabled={step + 1 === plan.instanceIds.length}
                    onClick={() => update({ instanceIds: reordered(plan.instanceIds, step, 1) })}
                  >
                    <ArrowDown className="size-4" />
                  </button>
                  <button
                    type="button"
                    className={buttonClass}
                    aria-label={t('globalSchedule.deleteStep')}
                    onClick={() =>
                      update({ instanceIds: plan.instanceIds.filter((_, i) => i !== step) })
                    }
                  >
                    <Trash2 className="size-4" />
                  </button>
                </li>
              ))}
            </ol>
            <button
              type="button"
              className={buttonClass}
              disabled={!instances.length}
              onClick={() =>
                update({
                  instanceIds: [
                    ...plan.instanceIds,
                    (instances.find(({ id }) => !plan.instanceIds.includes(id)) ?? instances[0]).id,
                  ],
                })
              }
            >
              <Plus className="mr-1 inline size-4" />
              {t('globalSchedule.addStep')}
            </button>
          </div>
        )}
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p role="status" className="text-sm text-text-secondary">
            {feedback && t(feedback)}
          </p>
          <button
            type="button"
            className="rounded-md bg-accent px-4 py-2 text-white disabled:opacity-40"
            disabled={!draft || saving}
            onClick={save}
          >
            {t('globalSchedule.save')}
          </button>
        </div>
      </div>
    </section>
  );
}
