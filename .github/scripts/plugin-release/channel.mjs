import { isDeepStrictEqual } from 'node:util';
import { compareVersions, parseJson, parseSource, parseTag } from './catalog.mjs';

export function request(env, readSource) {
  const { OPERATION: operation, TARGET_TAG: tag, GITHUB_REF: ref, GITHUB_EVENT_NAME: event } = env;
  if (event === 'workflow_dispatch') {
    if (ref !== 'refs/heads/main' || !['initialize', 'withdraw', 'verify'].includes(operation)) {
      throw new Error('Catalog maintenance requires a manual run on main');
    }
    if ((operation === 'withdraw') !== Boolean(tag)) throw new Error('Supply a release tag only for withdrawal');
    return tag ? { operation, ...parseTag(tag) } : { operation };
  }
  if (event !== 'push' || operation !== 'publish' || !tag || ref !== 'refs/tags/' + tag) {
    throw new Error('Expected a verified release tag');
  }
  const { id, version } = parseTag(tag);
  if (!/^[0-9a-f]{64}$/.test(env.SHA256 ?? '')) throw new Error('Missing archive digest');
  const item = parseSource(readSource()).plugins.find(entry => entry.id === id);
  if (item?.version !== version) throw new Error('Candidate no longer current on main');
  if (!isDeepStrictEqual(item, parseJson(env.ENTRY))) throw new Error('Tagged metadata changed');
  return { operation, id, version, item: { ...item, sha256: env.SHA256 } };
}

const sorted = entries => [...entries.keys()].sort().map(id => entries.get(id));

// Reapply to the latest R2 snapshot after each conditional write conflict.
export function change(data, { operation, id, version, item: next }) {
  if (operation === 'initialize' || operation === 'verify') return null;
  const active = new Map(data.plugins.map(item => [item.id, item]));
  const blocked = new Map(data.withdrawn.map(item => [item.id, item]));
  const old = active.get(id);
  const floor = blocked.get(id)?.through;
  if (operation === 'withdraw') {
    if (!old && floor === version) return null;
    if (old?.version !== version) throw new Error('Withdrawal must target the exact published version');
    active.delete(id);
    blocked.set(id, { id, through: version });
  } else {
    if (floor && compareVersions(version, floor) <= 0) throw new Error('Cannot republish a withdrawn version');
    if (isDeepStrictEqual(old, next)) return null;
    if (old && compareVersions(version, old.version) <= 0) throw new Error('Cannot replace or downgrade a release');
    active.set(id, next);
  }
  return { schema: 2, revision: data.revision + 1n, plugins: sorted(active), withdrawn: sorted(blocked) };
}
