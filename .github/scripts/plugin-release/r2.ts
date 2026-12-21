import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstatSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { isDeepStrictEqual } from 'node:util';
import { INDEX_LIMIT, encodeSnapshot, entry, parseJson, parseSnapshot, type Release } from './catalog.ts';
import { change, request, type Task } from './channel.ts';
import { readManifest } from './zip.ts';

export type Run = (
  program: 'aws' | 'curl', args: string[], options: { env: NodeJS.ProcessEnv; maxBuffer?: number },
) => { status: number | null; stdout?: Buffer; stderr?: Buffer | string };
type Options = { root?: string; run?: Run; wait?: (ms: number) => Promise<void> };
type Store = ReturnType<typeof storage>;

const BUCKET = 'patina-releases';
const CATALOG = 'plugins/catalog.json';
const ZIP_LIMIT = 8 * 1024 * 1024;
const digest = (bytes: Buffer) => createHash('sha256').update(bytes).digest('hex');
const archiveKey = ({ id, version }: Release) => 'plugins/' + id.slice('patina.'.length) + '/' + version + '/' + id + '.zip';
class Conflict extends Error {}

function bounded(path: string, limit: number) {
  const info = lstatSync(path);
  if (!info.isFile() || info.size > limit) throw new Error('Expected a regular file within the size limit');
  return readFileSync(path);
}

function storage(env: NodeJS.ProcessEnv, run: Run, temp: string, base: string) {
  const { R2_ACCOUNT_ID: account, R2_BUCKET: bucket } = env;
  // Keep the readback host independent of the desktop mirror and runtime environment.
  if (!/^[0-9a-f]{32}$/.test(account ?? '') || bucket !== BUCKET ||
      !/^https:\/\/[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.ceceliaee\.com$/.test(base) ||
      !env.AWS_ACCESS_KEY_ID || !env.AWS_SECRET_ACCESS_KEY) {
    throw new Error('Invalid R2 credentials or public endpoint mismatch');
  }
  const endpoint = `https://${account}.r2.cloudflarestorage.com`;
  const path = join(temp, 'transfer');
  function aws(action: 'put-object' | 'get-object' | 'list-objects-v2', ...args: string[]) {
    const result = run('aws', ['--endpoint-url', endpoint, '--output', 'json', 's3api',
      action, '--bucket', BUCKET, ...args], { env, maxBuffer: 16 * 1024 * 1024 });
    if (result.status !== 0) {
      const error = result.stderr?.toString() ?? '';
      if (action === 'put-object' && /PreconditionFailed|ConditionalRequestConflict|\b(?:409|412)\b/.test(error)) {
        throw new Conflict();
      }
      if (action === 'get-object' && /\(NoSuchKey\)/.test(error)) return null;
      throw new Error(`R2 ${action} failed`);
    }
    return result.stdout?.toString() ?? '';
  }
  function get(key: string, limit: number) {
    const result = aws('get-object', '--key', key, '--range', `bytes=0-${limit}`, path);
    if (result === null) return null;
    const { ETag }: { ETag?: unknown } = JSON.parse(result);
    if (typeof ETag !== 'string' || !ETag) throw new Error(`Missing ETag for ${key}`);
    return { bytes: bounded(path, limit), etag: ETag };
  }
  function put(key: string, bytes: Buffer, etag?: string) {
    const zip = key.endsWith('.zip');
    if (zip && etag) throw new Error('Immutable ZIPs are create-only');
    const condition = etag ? ['--if-match', etag] : ['--if-none-match', '*'];
    const headers = zip ? ['--content-type', 'application/zip']
      : ['--content-type', 'application/json', '--cache-control', 'no-cache'];
    writeFileSync(path, bytes);
    aws('put-object', '--key', key, '--body', path, ...headers, ...condition);
  }
  function readback(key: string, limit: number) {
    // Public checks use only the pinned HTTPS origin, with no credentials or redirects.
    const result = run('curl', ['--disable', '--fail', '--silent', '--show-error', '--proto', '=https',
      '--retry', '4', '--retry-all-errors', '--max-time', '120', '--max-filesize', String(limit),
      '--write-out', '%{http_code}', '--output', path, base + '/' + key], { env: { PATH: env.PATH } });
    if (result.status !== 0 || result.stdout?.toString() !== '200') throw new Error('Public R2 download failed for ' + key);
    return bounded(path, limit);
  }
  function confirmEmpty() {
    const result = aws('list-objects-v2', '--prefix', 'plugins/', '--max-keys', '1', '--no-paginate');
    if (!result) throw new Error('Missing R2 listing');
    const list: { KeyCount: number; IsTruncated: boolean; Contents?: unknown[] } = JSON.parse(result);
    if (list.KeyCount !== 0 || list.IsTruncated !== false || list.Contents?.length) {
      throw new Error('Existing plugin history. Restore the original catalog before publishing');
    }
  }
  return { get, put, readback, confirmEmpty };
}

function checkZip(bytes: Buffer, item: Release) {
  if (digest(bytes) !== item.sha256) throw new Error('ZIP digest differs for ' + item.id);
  const manifest = parseJson(readManifest(bytes, item.id, INDEX_LIMIT));
  const slug = item.id.slice('patina.'.length);
  if (!isDeepStrictEqual(entry(slug, manifest), entry(slug, item))) {
    throw new Error('Manifest differs for ' + item.id);
  }
}

function syncZip(store: Store, item: Release, incoming?: Buffer) {
  const key = archiveKey(item);
  const stored = store.get(key, ZIP_LIMIT);
  if (stored) checkZip(stored.bytes, item);
  else if (incoming) store.put(key, incoming);
  else throw new Error('Missing published ZIP for ' + item.id);
  if (digest(store.readback(key, ZIP_LIMIT)) !== item.sha256) throw new Error('Public R2 readback mismatch for ' + key);
}

function confirmCatalog(store: Store, task: Task, bytes: Buffer, revision: bigint) {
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

function apply(store: Store, task: Task, incoming?: Buffer) {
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

export async function publish(env: NodeJS.ProcessEnv, { root = '.', run = spawnSync, wait = sleep }: Options = {}) {
  const task = request(env, () => bounded(join(root, 'main-catalog.json'), INDEX_LIMIT));
  const base = bounded(join(root, 'origin.txt'), 256).toString('utf8').trimEnd();
  let incoming: Buffer | undefined;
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
