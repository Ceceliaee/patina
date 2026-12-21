import assert from 'node:assert/strict';
import test from 'node:test';
import { change, request, type Task } from './channel.ts';
import type { Plugin, Snapshot } from './catalog.ts';

const empty: Snapshot = { schema: 2, revision: 1n, plugins: [], withdrawn: [] };
const focus = { id: 'patina.focus', name: 'Focus', version: '1.9.0', api: 1 };
const reminders = { ...focus, id: 'patina.reminders', name: 'Reminders' };
const digest = 'a'.repeat(64);
const tagOf = (item: Plugin) => 'plugin-' + item.id.slice('patina.'.length) + '-v' + item.version;

function manual(operation: string, tag = '', ref = 'refs/heads/main') {
  return request({
    GITHUB_EVENT_NAME: 'workflow_dispatch', GITHUB_REF: ref, OPERATION: operation, TARGET_TAG: tag,
  });
}

function publish(item: Plugin, overrides: NodeJS.ProcessEnv = {}, main = [item]) {
  const tag = tagOf(item);
  return request({
    GITHUB_EVENT_NAME: 'push', GITHUB_REF: 'refs/tags/' + tag, OPERATION: 'publish',
    TARGET_TAG: tag, ENTRY: JSON.stringify(item), SHA256: digest, ...overrides,
  }, () => JSON.stringify({ schema: 1, plugins: main }));
}

function changed(data: Snapshot, task: Task) {
  const next = change(data, task);
  assert.ok(next, 'Expected an updated snapshot');
  return next;
}

test('manual operations run only on main and require a tag exactly for withdrawal', () => {
  const tag = tagOf(focus);
  for (const operation of ['initialize', 'verify']) {
    assert.deepEqual(manual(operation), { operation });
    assert.throws(() => manual(operation, tag), /only for withdrawal/);
  }
  assert.deepEqual(manual('withdraw', tag), {
    operation: 'withdraw', id: focus.id, name: 'focus', version: focus.version,
  });
  assert.throws(() => manual('withdraw'), /only for withdrawal/);
  assert.throws(() => manual('withdraw', tag + '-rc'), /release tag/);
  for (const operation of ['initialize', 'verify', 'withdraw']) {
    assert.throws(() => manual(operation, '', 'refs/heads/other'), /manual run on main/);
    assert.throws(() => publish(focus, { OPERATION: operation }), /verified release tag/);
  }
  assert.throws(() => manual('publish', tag), /manual run on main/);
  assert.throws(() => manual('repair'), /manual run on main/);
});

test('a push must match the tag, verified digest, and latest main catalog entry', () => {
  assert.deepEqual(publish(focus, {}, [reminders, focus]), {
    operation: 'publish', id: focus.id, version: focus.version, item: { ...focus, sha256: digest },
  });
  for (const overrides of [
    { GITHUB_EVENT_NAME: 'pull_request' }, { GITHUB_REF: 'refs/heads/main' },
    { TARGET_TAG: tagOf(reminders) }, { TARGET_TAG: '' },
  ]) assert.throws(() => publish(focus, overrides), /verified release tag/);
  for (const SHA256 of ['', digest.toUpperCase(), digest.slice(1), digest + '\n']) {
    assert.throws(() => publish(focus, { SHA256 }), /archive digest/);
  }
  assert.throws(() => publish(focus, {}, [reminders]), /current on main/);
  assert.throws(() => publish(focus, {}, [{ ...focus, version: '1.10.0' }]), /current on main/);
  assert.throws(() => publish(focus, {}, [{ ...focus, name: 'Changed' }]), /metadata changed/);
  assert.throws(() => publish(focus, { ENTRY: JSON.stringify(reminders) }), /metadata changed/);
  assert.throws(() => publish(focus, {}, [focus, focus]), /Duplicate plugin entry/);
});

test('retries and manual checks preserve a live snapshot and cannot replace or downgrade a version', () => {
  const active = changed(empty, publish(focus));
  assert.deepEqual(active, { ...empty, revision: 2n, plugins: [{ ...focus, sha256: digest }] });
  for (const task of [publish(focus), manual('initialize'), manual('verify')]) {
    assert.equal(change(active, task), null);
  }
  for (const task of [
    publish(focus, { SHA256: 'b'.repeat(64) }),
    publish({ ...focus, name: 'Changed' }),
    publish({ ...focus, version: '1.8.9' }),
  ]) assert.throws(() => change(active, task), /replace or downgrade/);
  assert.equal(changed(active, publish({ ...focus, version: '1.10.0' })).revision, 3n);
});

test('withdrawal is exact and idempotent, and a newer fix retains the withdrawal floor', () => {
  const active = changed(empty, publish(focus));
  const withdraw = manual('withdraw', tagOf(focus));
  const fix = { ...focus, version: '1.10.0' };
  assert.throws(() => change(empty, withdraw), /exact published version/);
  assert.throws(() => change(active, manual('withdraw', tagOf(fix))), /exact published version/);
  const removed = changed(active, withdraw);
  const withdrawn = [{ id: focus.id, through: focus.version }];
  assert.deepEqual(removed, { ...empty, revision: 3n, withdrawn });
  assert.equal(change(removed, withdraw), null);
  for (const version of [focus.version, '1.8.9']) {
    assert.throws(() => change(removed, publish({ ...focus, version })), /withdrawn/);
  }
  const restored = changed(removed, publish(fix));
  assert.deepEqual(restored, { ...empty, revision: 4n, plugins: [{ ...fix, sha256: digest }], withdrawn });
  assert.throws(() => change(restored, withdraw), /exact published version/);
  const next = changed(restored, manual('withdraw', tagOf(fix)));
  assert.deepEqual(next.withdrawn, [{ id: focus.id, through: fix.version }]);
});

test('changes preserve other rows, sort both lists by ID, and leave the input unchanged', () => {
  const first = changed({ ...empty, revision: 9007199254740993n }, publish(reminders));
  const both = changed(first, publish(focus));
  assert.equal(both.revision, 9007199254740995n);
  assert.deepEqual(both.plugins.map(item => item.id), [focus.id, reminders.id]);
  const remaining = changed(both, manual('withdraw', tagOf(reminders)));
  assert.deepEqual(remaining.plugins, [{ ...focus, sha256: digest }]);
  const removed = changed(remaining, manual('withdraw', tagOf(focus)));
  assert.deepEqual(removed.withdrawn.map(item => item.id), [focus.id, reminders.id]);
  assert.deepEqual(first.plugins, [{ ...reminders, sha256: digest }]);
  assert.deepEqual(both.withdrawn, []);
});
