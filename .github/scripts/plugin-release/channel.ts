import { isDeepStrictEqual } from 'node:util';
import { byId, compareVersions, parseJson, parseSource, parseTag, type Release, type Snapshot } from './catalog.ts';

export type Task =
  | { operation: 'initialize' }
  | { operation: 'verify' }
  | { operation: 'withdraw'; id: string; name: string; version: string }
  | { operation: 'publish'; id: string; version: string; item: Release };

export function request(env: NodeJS.ProcessEnv, readSource?: () => string | Uint8Array): Task {
  const { OPERATION: operation, TARGET_TAG: tag, GITHUB_REF: ref, GITHUB_EVENT_NAME: event } = env;
  if (event === 'workflow_dispatch') {
    if (ref !== 'refs/heads/main' || (operation !== 'initialize' && operation !== 'withdraw' && operation !== 'verify')) {
      throw new Error('Catalog maintenance requires a manual run on main');
    }
    if (operation === 'withdraw' && tag) return { operation, ...parseTag(tag) };
    if (operation === 'withdraw' || tag) throw new Error('Supply a release tag only for withdrawal');
    return { operation };
  }
  if (event !== 'push' || operation !== 'publish' || !tag || ref !== 'refs/tags/' + tag) {
    throw new Error('Expected a verified release tag');
  }
  const { id, version } = parseTag(tag);
  if (!env.SHA256 || !/^[0-9a-f]{64}$/.test(env.SHA256)) throw new Error('Missing archive digest');
  if (!readSource || !env.ENTRY) throw new Error('Missing catalog metadata');
  const item = parseSource(readSource()).plugins.find(entry => entry.id === id);
  if (item?.version !== version) throw new Error('Candidate no longer current on main');
  if (!isDeepStrictEqual(item, parseJson(env.ENTRY))) throw new Error('Tagged metadata changed');
  return { operation, id, version, item: { ...item, sha256: env.SHA256 } };
}

// Reapply to the latest R2 snapshot after each conditional write conflict.
export function change(data: Snapshot, task: Task): Snapshot | null {
  if (task.operation === 'initialize' || task.operation === 'verify') return null;
  const { id, version } = task;
  const active = new Map(data.plugins.map(item => [item.id, item]));
  const blocked = new Map(data.withdrawn.map(item => [item.id, item]));
  const old = active.get(id);
  const floor = blocked.get(id)?.through;
  if (task.operation === 'withdraw') {
    if (!old && floor === version) return null;
    if (old?.version !== version) throw new Error('Withdrawal must target the exact published version');
    active.delete(id);
    blocked.set(id, { id, through: version });
  } else {
    if (floor && compareVersions(version, floor) <= 0) throw new Error('Cannot republish a withdrawn version');
    if (isDeepStrictEqual(old, task.item)) return null;
    if (old && compareVersions(version, old.version) <= 0) throw new Error('Cannot replace or downgrade a release');
    active.set(id, task.item);
  }
  return {
    schema: 2, revision: data.revision + 1n,
    plugins: [...active.values()].sort(byId), withdrawn: [...blocked.values()].sort(byId),
  };
}
