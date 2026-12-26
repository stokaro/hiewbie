// Answers as docs.hiewbie.com does: through the Worker that hosts the site,
// with its redirects, headers and error pages.

import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { extname } from 'node:path';
import worker from '../../../online-worker.mjs';

const types = {
  '.css': 'text/css',
  '.gif': 'image/gif',
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript',
  '.json': 'application/json',
  '.svg': 'image/svg+xml',
  '.wasm': 'application/wasm',
  '.woff2': 'font/woff2',
};

/** The file of a folder at a path, or 404. `change` gets the text of a page. */
export async function file(folder, path, change = (html) => html) {
  const page = path.endsWith('/') ? `${path}index.html` : extname(path) ? path : `${path}.html`;
  const name = new URL(`.${page}`, folder);
  try {
    if (!name.href.startsWith(folder.href)) throw new Error('outside the site');
    const extension = extname(name.pathname);
    const body = await readFile(name);
    return new Response(extension === '.html' ? change(body.toString()) : body, {
      headers: { 'content-type': types[extension] ?? 'application/octet-stream' },
    });
  } catch {
    return new Response(null, { status: 404 });
  }
}

/** Starts the server on this computer and gives its address. `asset` answers for a path below the folder of the documentation. */
export async function serve(asset, port = 0) {
  const server = createServer(async (request, response) => {
    const fetch = ({ url }) => asset(decodeURIComponent(new URL(url).pathname).replace(/^\/docs/, ''));
    const answer = await worker.fetch(
      new Request(`https://docs.hiewbie.com${request.url}`, { method: request.method }),
      { ASSETS: { fetch } },
    );
    const headers = Object.fromEntries(answer.headers);
    if (headers.location) headers.location = headers.location.replace('https://docs.hiewbie.com', site);
    response.writeHead(answer.status, headers);
    response.end(Buffer.from(await answer.arrayBuffer()));
  });
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, '127.0.0.1', resolve);
  });
  const site = `http://127.0.0.1:${server.address().port}`;
  return { server, site };
}
