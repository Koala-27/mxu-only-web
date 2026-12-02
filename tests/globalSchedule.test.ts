import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  createSchedulePlan,
  previewLegacySchedules,
  validSchedulePlan,
} from '../src/types/globalSchedule.ts';

test('旧规则按单个时刻预览，保留标签页 ID、星期和旧配置', () => {
  const input = [
    {
      id: 'tab-a',
      name: 'A',
      schedulePolicies: [
        { id: 's1', name: '旧任务', enabled: true, weekdays: [1, 3], times: ['04:00', '12:00'] },
        { id: 's2', name: '关闭', enabled: false, weekdays: [2], times: ['05:00'] },
      ],
    },
  ];
  const original = structuredClone(input);
  const plans = previewLegacySchedules(input);
  assert.deepEqual(
    plans.map(({ time }) => time),
    ['04:00', '12:00'],
  );
  assert.deepEqual(plans[0].weekdays, [1, 3]);
  assert.deepEqual(plans[1].instanceIds, ['tab-a']);
  assert.notEqual(plans[0].id, plans[1].id);
  assert.deepEqual(
    previewLegacySchedules(input).map(({ id }) => id),
    plans.map(({ id }) => id),
  );
  assert.deepEqual(input, original);
});

test('新计划默认每天、休息 60 秒且关闭日志清理，要求有效时间和步骤', () => {
  const plan = createSchedulePlan('夜间计划', 'plan-1');
  assert.equal(plan.restSeconds, 60);
  assert.equal(plan.exportLogs, false);
  assert.equal(plan.weekdays.length, 7);
  assert.equal(validSchedulePlan(plan), false);
  plan.instanceIds = ['tab-a', 'tab-b'];
  assert.equal(validSchedulePlan(plan), true);
  assert.equal(validSchedulePlan({ ...plan, time: '04:00:00' }), false);
  assert.equal(validSchedulePlan({ ...plan, restSeconds: -1 }), false);
  assert.equal(validSchedulePlan({ ...plan, weekdays: [] }), false);
});
