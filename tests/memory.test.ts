import assert from 'node:assert/strict';
import { test } from 'node:test';
import { planTabs, type PlanInput } from '../src/app/tabPlan.ts';
import { farPages } from '../src/features/pdf/pageBudget.ts';
import { overLimit, policyFor, POLICIES } from '../src/shared/memoryPolicy.ts';

const MINUTE = 60_000;
const NOW = 100 * MINUTE;

function plan(used: Record<string, number>, more: Partial<PlanInput> = {}) {
  return planTabs({
    tabs: ['a', 'b', 'c', 'd'].map((id) => ({ id, project: `/p/${id}` })),
    active: 'a',
    now: NOW,
    lastUsed: (id) => used[id],
    asleep: () => false,
    held: () => false,
    liveTabs: 4,
    idleMs: 15 * MINUTE,
    release: false,
    ...more,
  });
}

const recent = { a: NOW, b: NOW - 1 * MINUTE, c: NOW - 2 * MINUTE, d: NOW - 3 * MINUTE };

test('recent tabs stay awake', () => {
  const p = plan(recent);
  assert.deepEqual([...p.live].sort(), ['a', 'b', 'c', 'd']);
  assert.deepEqual(p.sleep, []);
});

test('the least recently used tabs sleep first', () => {
  const p = plan(recent, { liveTabs: 2 });
  assert.deepEqual([...p.live], ['a', 'b']);
  assert.deepEqual(p.sleep, ['c', 'd']);
});

test('an idle tab sleeps', () => {
  assert.deepEqual(plan({ ...recent, d: NOW - 16 * MINUTE }).sleep, ['d']);
});

test('release keeps the active tab and every held tab', () => {
  const p = plan(recent, { release: true, held: (id) => id === 'c' });
  assert.deepEqual([...p.live], ['a', 'c']);
  assert.deepEqual(p.sleep, ['b', 'd']);
  assert.deepEqual(p.held, ['c']);
});

test('a held tab never sleeps, however long it is idle', () => {
  const p = plan({ a: NOW, b: 0 }, { held: () => true, liveTabs: 1 });
  assert.ok(p.live.has('b'));
});

test('tabs that were never opened or already sleep are left alone', () => {
  const p = plan({ a: NOW, b: NOW }, { asleep: (id) => id === 'b' });
  assert.deepEqual([...p.live], ['a']);
  assert.deepEqual(p.sleep, []);
});

test('an unknown mode falls back to balanced', () => {
  assert.equal(policyFor(undefined), POLICIES.balanced);
  assert.equal(policyFor('toString'), POLICIES.balanced);
  assert.equal(policyFor('saver'), POLICIES.saver);
});

test('the limit is off at zero', () => {
  assert.equal(overLimit(9e12, 0), false);
  assert.equal(overLimit(9e12, undefined), false);
  assert.equal(overLimit(1024 ** 3 + 1, 1024), true);
  assert.equal(overLimit(1024 ** 3, 1024), false);
});

test('only pages far from the visible ones are dropped', () => {
  assert.deepEqual(farPages([1, 4, 5, 6, 9], [5], 1), [1, 9]);
  assert.deepEqual(farPages([1, 2], [], 1), []);
});
