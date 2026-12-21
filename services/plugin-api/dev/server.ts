import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
import { Readable } from 'node:stream';
import { build } from '../build.ts';
import { demo } from './local.ts';

const assets = build();
const port = Number(process.env.PORT ?? '8787');
const origin = 'http://127.0.0.1:' + port;
const api = demo(origin);
const routes = readFileSync(new URL('_redirects', assets), 'utf8')
  .trim().split(/\r?\n/).map(line => line.split(' '));
const content = new Map<string, [string, string]>([
  ...routes.filter(([, target, status]) => target === '/' && status === '200')
    .map(([path]): [string, [string, string]] => [path, ['index.html', 'text/html']]),
  ['/account.js', ['account.js', 'text/javascript']],
  ['/account.css', ['account.css', 'text/css']],
]);
const headers = Object.fromEntries(readFileSync(new URL('_headers', assets), 'utf8')
  .split(/\r?\n/).filter(line => line.startsWith('  ')).map(line => line.trim().split(/: (.*)/).slice(0, 2)));

createServer(async (incoming, outgoing) => {
  try {
    if (!incoming.url) throw new Error('Missing request URL');
    const url = new URL(incoming.url, origin);
    if (url.origin !== origin || incoming.headers.host !== url.host) {
      outgoing.writeHead(403).end();
      return;
    }
    if (incoming.method === 'GET' || incoming.method === 'HEAD') {
      if (url.pathname === '/') {
        outgoing.writeHead(302, { ...headers, Location: '/account' }).end();
        return;
      }
      const file = content.get(url.pathname);
      if (file) {
        outgoing.writeHead(200, { ...headers, 'Content-Type': file[1] + '; charset=utf-8' });
        outgoing.end(readFileSync(new URL(file[0], assets)));
        return;
      }
    }
    const requestHeaders = new Headers();
    for (const [name, value] of Object.entries(incoming.headers)) {
      if (Array.isArray(value)) value.forEach(item => requestHeaders.append(name, item));
      else if (value !== undefined) requestHeaders.set(name, value);
    }
    const init: RequestInit & { duplex: 'half' } = {
      method: incoming.method, headers: requestHeaders,
      // Node and lib.dom declare different BYOB overloads for the same Web stream.
      body: incoming.method === 'POST' ? Readable.toWeb(incoming) as ReadableStream<Uint8Array> : undefined,
      duplex: 'half',
    };
    const response = await api.fetch(new Request(url, init));
    outgoing.writeHead(response.status, Object.fromEntries(response.headers));
    outgoing.end(Buffer.from(await response.arrayBuffer()));
  } catch {
    outgoing.writeHead(400).end();
  }
}).listen(port, '127.0.0.1', () => console.log('账户中心 · Patina 本机模拟环境', origin));
