// Serves the built site on this computer, with the home page and the version menu:
//
//   npm run build && npm run preview
//   npm run preview -- <folder>       a folder that scripts/versions.mjs made, with the releases

import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { file, serve } from './server.mjs';
import { EDGE, home, HOME, SHARED } from './versions.mjs';

const dist = new URL('../dist/', import.meta.url);
// The build of the main branch is the only version here.
const versions = { latest: EDGE, versions: [{ slug: EDGE }] };

async function built(path) {
  if (path === '/versions.json') return Response.json(versions);
  if (path === '/') return file(dist, `/${HOME}/`, (html) => home(html, versions));
  if (SHARED.includes(path.slice(1))) return file(dist, path);
  return path.startsWith(`/${EDGE}/`) ? file(dist, path.slice(EDGE.length + 1)) : new Response(null, { status: 404 });
}

const folder = process.argv[2] && pathToFileURL(`${resolve(process.argv[2])}/`);
await readFile(new URL('index.html', folder || dist)).catch(() => {
  throw new Error(`${folder ? process.argv[2] : 'dist'} has no site. Run: npm run build`);
});
const { site } = await serve(folder ? (path) => file(folder, path) : built, 4321);
console.log(`${site}/`);
