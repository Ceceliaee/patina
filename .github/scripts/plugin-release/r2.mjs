import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstatSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { isDeepStrictEqual } from 'node:util';
import { INDEX_LIMIT, encodeSnapshot, entry, parseJson, parseSnapshot } from './catalog.mjs';
import { change, request } from './channel.mjs';
import { readManifest } from './zip.mjs';

const CATALOG = 'plugins/catalog.json';
const ZIP_LIMIT = 8 * 1024 * 1024;
const digest = bytes => createHash('sha256').update(bytes).digest('hex');
const archiveKey = ({ id, version }) => 'plugins/' + id.slice('patina.'.length) + '/' + version + '/' + id + '.zip';
class Conflict extends Error {}

function bounded(path, limit) {
  const info = lstatSync(path);
  if (!info.isFile() || info.size > limit) throw new Error('Expected a regular file within the size limit');
  return readFileSync(path);
}

function storage(env, run, temp, base) {
  const { R2_ACCOUNT_ID: account, R2_BUCKET: bucket } = env;
  // Keep the readback host independent of the desktop mirror and runtime environment.
  if (!/^[0-9a-f]{32}$/.test(account ?? '') || bucket !== 'patina-releases' ||
      !/^https:\/\/[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.ceceliaee\.com$/.test(base) ||
      !env.AWS_ACCESS_KEY_ID || !env.AWS_SECRET_ACCESS_KEY) {
    throw new Error('Invalid R2 credentials or public endpoint mismatch');
  }
  const endpoint = `https://${account}.r2.cloudflarestorage.com`;
  const path = join(temp, 'transfer');
  function aws(action, ...args) {
    const result = run('aws', ['--endpoint-url', endpoint, '--output', 'json', 's3api',
      action, '--bucket', bucket, ...args], { env, maxBuffer: 16 * 1024 * 1024 });
    if (result.status !== 0) {
      if (action === 'put-object' && /PreconditionFailed|ConditionalRequestConflict|\b(?:409|412)\b/.test(result.stderr)) {
        throw new Conflict();
      }
      if (action === 'get-object' && /\(NoSuchKey\)/.test(result.stderr)) return null;
      throw new Error(`R2 ${action} failed`);
    }
    return result.stdout;
  }
  function get(key, limit) {
    const result = aws('get-object', '--key', key, '--range', `bytes=0-${limit}`, path);
    if (result === null) return null;
    const { ETag } = JSON.parse(result);
    if (typeof ETag !== 'string' || !ETag) throw new Error(`Missing ETag for ${key}`);
    return { bytes: bounded(path, limit), etag: ETag };
  }
  function put(key, bytes, etag) {
    const zip = key.endsWith('.zip');
    if (zip && etag) throw new Error('Immutable ZIPs are create-only');
    const condition = etag ? ['--if-match', etag] : ['--if-none-match', '*'];
    const headers = zip ? ['--content-type', 'application/zip']
      : ['--content-type', 'application/json', '--cache-control', 'no-cache'];
    writeFileSync(path, bytes);
    aws('put-object', '--key', key, '--body', path, ...headers, ...condition);
  }
  function readback(key, limit) {
    // Public checks use only the pinned HTTPS origin, with no credentials or redirects.
    const result = run('curl', ['--disable', '--fail', '--silent', '--show-error', '--proto', '=https',
      '--retry', '4', '--retry-all-errors', '--max-time', '120', '--max-filesize', String(limit),
      '--write-out', '%{http_code}', '--output', path, base + '/' + key], { env: { PATH: env.PATH } });
    if (result.status !== 0 || result.stdout.toString() !== '200') throw new Error('Public R2 download failed for ' + key);
    return bounded(path, limit);
  }
  function confirmEmpty() {
    const list = JSON.parse(aws('list-objects-v2', '--prefix', 'plugins/', '--max-keys', '1', '--no-paginate'));
    if (list.KeyCount !== 0 || list.IsTruncated !== false || list.Contents?.length) {
      throw new Error('Existing plugin history. Restore the original catalog before publishing');
    }
  }
  return { get, put, readback, confirmEmpty };
}

function checkZip(bytes, item) {
  if (digest(bytes) !== item.sha256) throw new Error('ZIP digest differs for ' + item.id);
  const manifest = parseJson(readManifest(bytes, item.id, INDEX_LIMIT));
  const slug = item.id.slice('patina.'.length);
  if (!isDeepStrictEqual(entry(slug, manifest), entry(slug, item))) {
    throw new Error('Manifest differs for ' + item.id);
  }
}

function syncZip(store, item, incoming) {
  const key = archiveKey(item);
  const stored = store.get(key, ZIP_LIMIT);
  if (stored) checkZip(stored.bytes, item);
  else if (incoming) store.put(key, incoming);
  else throw new Error('Missing published ZIP for ' + item.id);
  if (digest(store.readback(key, ZIP_LIMIT)) !== item.sha256) throw new Error('Public R2 readback mismatch for ' + key);
}

function confirmCatalog(store, task, bytes, revision) {
  const live = store.readback(CATALOG, INDEX_LIMIT);
  if (live.equals(bytes)) return revision;
  // An unrelated publish may have advanced R2 between our conditional PUT and GET.
  // Only retry a newer snapshot if the private object agrees and our edit survived.
  const current = store.get(CATALOG, INDEX_LIMIT);
  if (current?.bytes.equals(live)) {
    const data = parseSnapshot(live);
    if (data.revision > revision && !change(data, task)) throw new Conflict();
  }
  throw new Error('Public R2 readback mismatch for ' + CATALOG);
}

function apply(store, task, incoming) {
  const prior = store.get(CATALOG, INDEX_LIMIT);
  if (!prior) {
    if (task.operation !== 'initialize') throw new Error('Missing R2 catalog. Initialize or restore it first');
    store.confirmEmpty();
    const initial = encodeSnapshot({ schema: 2, revision: 1n, plugins: [], withdrawn: [] });
    store.put(CATALOG, initial);
    return confirmCatalog(store, task, initial, 1n);
  }

  const data = parseSnapshot(prior.bytes);
  const next = change(data, task);
  const bytes = next ? encodeSnapshot(next) : prior.bytes;
  if (task.operation === 'publish') syncZip(store, task.item, incoming);
  if (task.operation === 'verify') {
    for (const item of data.plugins) syncZip(store, item);
  }
  // An unavailable ZIP must never block a withdrawal. Keep historical ZIPs immutable.
  if (next) store.put(CATALOG, bytes, prior.etag);
  return confirmCatalog(store, task, bytes, next?.revision ?? data.revision);
}

export async function publish(env, { root = '.', run = spawnSync, wait = sleep } = {}) {
  const task = request(env, () => bounded(join(root, 'main-catalog.json'), INDEX_LIMIT));
  const base = bounded(join(root, 'origin.txt'), 256).toString('utf8').trimEnd();
  let incoming;
  if (task.operation === 'publish') {
    incoming = bounded(join(root, 'incoming', task.id + '.zip'), ZIP_LIMIT);
    checkZip(incoming, task.item);
  }
  const temp = mkdtempSync(join(tmpdir(), 'patina-r2-'));
  try {
    const store = storage(env, run, temp, base);
    for (let attempt = 0; attempt < 6; ++attempt) {
      try {
        return apply(store, task, incoming);
      } catch (error) {
        if (!(error instanceof Conflict)) throw error;
        if (attempt < 5) await wait(100 * 2 ** attempt);
      }
    }
    throw new Error('R2 concurrent updates did not settle. Retry the job');
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
}

if (import.meta.main) console.log('Verified R2 catalog revision ' + await publish(process.env));
