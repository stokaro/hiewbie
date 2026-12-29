// The assembled site knows which articles share the latest release's canonical URL.
// This follows Ptah's docs/site/scripts/lib/archive-version-banner.mjs and latest-docs.mjs.
import { cp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { extname, join } from 'node:path';

const origin = 'https://docs.hiewbie.com';
const canonicalLink = /<link\b(?=[^>]*\brel=["']canonical["'])[^>]*>\s*/gi;
const sitemapLink = /<link\b(?=[^>]*\brel=["']sitemap["'])[^>]*>/gi;
const rootSitemap = '<link rel="sitemap" href="/sitemap.xml">';
const articleStart = /<main\b[^>]*\bdata-pagefind-body\b[^>]*>/i;
const nonArticle = /<meta\b(?=[^>]*\bhttp-equiv=["']refresh["'])[^>]*>|<meta\b(?=[^>]*\bname=["']robots["'])(?=[^>]*\bcontent=["'][^"']*\bnoindex\b)[^>]*>/i;
const textFiles = new Set(['.html', '.css', '.js', '.mjs', '.xml', '.json', '.svg']);

async function* paths(root, relative = '') {
  for (const entry of await readdir(join(root, relative), { withFileTypes: true })) {
    const path = relative ? `${relative}/${entry.name}` : entry.name;
    if (entry.isDirectory()) yield* paths(root, path);
    else if (entry.isFile()) yield path;
  }
}

function route(path) {
  return path.replace(/(^|\/)index\.html$/, '$1').split('/').map(encodeURIComponent).join('/');
}

function article(html, path) {
  if (!html || /(^|\/)404\.html$/.test(path) || nonArticle.test(html)) return null;
  const title = html.match(/<title\b[^>]*>[\s\S]*?<\/title>/i)?.[0];
  const start = articleStart.exec(html);
  if (!title || !start) return null;
  const bodyStart = start.index + start[0].length;
  const bodyEnd = html.indexOf('</main>', bodyStart);
  return bodyEnd < 0 ? null : { title, body: html.slice(bodyStart, bodyEnd) };
}

export function canonicalPage(html, { path, version, newest, latestHtml }) {
  const clean = html.replace(canonicalLink, '').replace(sitemapLink, rootSitemap);
  const document = article(clean, path);
  if (!document) return { html: clean };
  const latest = article(latestHtml, path);
  const duplicate = latest && (version === newest ||
    (version !== 'edge' && document.title === latest.title && document.body === latest.body));
  const target = duplicate ? 'latest' : version;
  const url = `${origin}/${target}/${route(path)}`;
  if (!clean.includes('</head>')) throw new Error(`${version}/${path} is missing </head>`);
  return { html: clean.replace('</head>', `<link rel="canonical" href="${url}"></head>`), url };
}

export function rebaseLatest(text, tag) {
  const prefix = `/${tag.replaceAll('.', '\\.')}`;
  return text.replaceAll(`${origin}/${tag}/`, `${origin}/latest/`)
    .replace(new RegExp(`(["'\x60]|\\burl=|url\\(\\s*)${prefix}(?=/|["'\x60])`, 'g'), '$1/latest')
    .replace(/\bsrcset="([^"]*)"/g, (all, sources) =>
      `srcset="${sources.replace(new RegExp(`(^|,\\s*)${prefix}/`, 'g'), '$1/latest/')}"`,
    );
}

export async function publishCanonicals(folder, { latest, versions }) {
  const newestPages = new Map();
  if (latest) {
    const numbered = join(folder, latest);
    const alias = join(folder, 'latest');
    await cp(numbered, alias, { recursive: true });
    for await (const path of paths(alias)) {
      if (!textFiles.has(extname(path))) continue;
      const file = join(alias, path);
      const source = await readFile(file, 'utf8');
      if (path.endsWith('.html')) newestPages.set(path, source);
      const rebased = rebaseLatest(source, latest);
      if (source !== rebased) await writeFile(file, rebased);
    }
  }

  const home = join(folder, 'index.html');
  await writeFile(home, (await readFile(home, 'utf8')).replace(sitemapLink, rootSitemap));
  const urls = new Set([`${origin}/`]);
  const folders = [...versions.map(({ slug }) => slug), ...(latest ? ['latest'] : [])];
  for (const version of folders) {
    const root = join(folder, version);
    await rm(join(root, 'sitemap-0.xml'), { force: true });
    await rm(join(root, 'sitemap-index.xml'), { force: true });
    for await (const path of paths(root)) {
      if (!path.endsWith('.html')) continue;
      const file = join(root, path);
      const source = await readFile(file, 'utf8');
      const { html, url } = canonicalPage(source, { path, version, newest: latest, latestHtml: newestPages.get(path) });
      if (url) urls.add(url);
      if (source !== html) await writeFile(file, html);
    }
  }
  const xml = [...urls].sort().map((url) => `<url><loc>${url}</loc></url>`).join('\n');
  await writeFile(join(folder, 'sitemap.xml'), `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${xml}\n</urlset>\n`);
  await writeFile(join(folder, 'robots.txt'), `User-agent: *\nAllow: /\nSitemap: ${origin}/sitemap.xml\n`);
}
