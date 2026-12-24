// Checks every internal link, fragment and asset of the built site.
//
//   npm run build && node scripts/check-links.mjs

import { readdir, readFile, stat } from 'node:fs/promises';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { EDGE, SHARED } from './versions.mjs';

const entities = { '&#38;': '&', '&amp;': '&', '&#39;': "'", '&quot;': '"' };
const decode = (text) => text.replace(/&(?:#38|amp|#39|quot);/g, (entity) => entities[entity]);

/** The ids and the link targets of a page. */
export function anchors(html) {
  const body = html.replace(/<(script|style)\b[^>]*>[\s\S]*?<\/\1>/g, (block) => block.slice(0, block.indexOf('>') + 1));
  const attributes = (name) => [...body.matchAll(new RegExp(`\\s${name}="([^"]*)"`, 'g'))].map((match) => decode(match[1]));
  return { ids: attributes('id'), links: [...attributes('href'), ...attributes('src')] };
}

/** The broken links of a site, given its pages and a test for other files. */
export async function problems(pages, exists) {
  const found = [];
  for (const [path, { ids, links }] of pages) {
    const repeated = ids.filter((id, index) => ids.indexOf(id) !== index);
    for (const id of new Set(repeated)) found.push(`${path}: the id "${id}" is there twice`);
    for (const link of new Set(links)) {
      const target = new URL(link, `http://site${path}`);
      if (target.host !== 'site' || !target.protocol.startsWith('http')) continue;
      const page = pages.get(target.pathname);
      if (!page) {
        if (!(await exists(decodeURIComponent(target.pathname)))) found.push(`${path}: ${link} does not exist`);
      } else if (target.hash && !page.ids.includes(decodeURIComponent(target.hash.slice(1)))) {
        found.push(`${path}: ${link} has no such place on the page`);
      }
    }
  }
  return found;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const dist = fileURLToPath(new URL('../dist/', import.meta.url));
  const base = `/${process.env.DOCS_VERSION || EDGE}/`;
  const pages = new Map();
  for (const name of await readdir(dist, { recursive: true })) {
    if (!name.endsWith('.html')) continue;
    const path = `${base}${relative(dist, join(dist, name)).split(sep).join('/')}`.replace(/(^|\/)index\.html$/, '$1');
    pages.set(path, anchors(await readFile(join(dist, name), 'utf8')));
  }
  if (pages.size === 0) throw new Error('There are no pages in dist. Run: npm run build');
  const isFile = async (path) => {
    // The home page and the menu are above the versions.
    if (path === '/' || SHARED.includes(path.slice(1))) return true;
    if (!path.startsWith(base)) return false;
    return stat(join(dist, path.slice(base.length))).then((entry) => entry.isFile(), () => false);
  };
  const found = await problems(pages, isFile);
  for (const problem of found) console.error(problem);
  if (found.length) process.exit(1);
  console.log(`The internal links of ${pages.size} pages work.`);
}
