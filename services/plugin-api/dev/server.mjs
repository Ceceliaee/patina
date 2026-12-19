import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
import { Readable } from 'node:stream';
import { demo } from './local.mjs';

const port = Number(process.env.PORT ?? '8787');
const origin = 'http://127.0.0.1:' + port;
const api = demo(origin);
const routes = readFileSync(new URL('../public/_redirects', import.meta.url), 'utf8')
  .trim().split(/\r?\n/).map(line => line.split(' '));
const content = new Map([
  ...routes.filter(([, target, status]) => target === '/' && status === '200')
    .map(([path]) => [path, ['index.html', 'text/html']]),
  ['/account.js', ['account.js', 'text/javascript']],
  ['/account.css', ['account.css', 'text/css']],
]);
const headers = Object.fromEntries(readFileSync(new URL('../public/_headers', import.meta.url), 'utf8')
  .split(/\r?\n/).filter(line => line.startsWith('  ')).map(line => line.trim().split(/: (.*)/).slice(0, 2)));

createServer(async (incoming, outgoing) => {
  try {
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
        outgoing.end(readFileSync(new URL('../public/' + file[0], import.meta.url)));
        return;
      }
    }
    const response = await api.fetch(new Request(url, {
      method: incoming.method, headers: incoming.headers,
      body: incoming.method === 'POST' ? Readable.toWeb(incoming) : undefined, duplex: 'half',
    }));
    outgoing.writeHead(response.status, Object.fromEntries(response.headers));
    outgoing.end(Buffer.from(await response.arrayBuffer()));
  } catch {
    outgoing.writeHead(400).end();
  }
}).listen(port, '127.0.0.1', () => console.log('账户中心 · Patina 本机模拟环境', origin));
