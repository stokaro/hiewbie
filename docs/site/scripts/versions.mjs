// Puts the versions of the documentation into one folder, as docs.hiewbie.com serves them:
//
//   npm run build && node scripts/versions.mjs <folder>
//
//   index.html            the home page of all versions, from dist/home
//   edge/                 the main branch, from dist
//   v0.2.0/               a release, built from its tag
//   versions.json         the list for the menu
//   version-picker.js     the menu, one copy for all versions
//   version-picker.css
//
// The tags must be there: bash scripts/fetch_release_tags.sh, in the root of the repository

import { execFileSync } from 'node:child_process';
import { cp, mkdir, mkdtemp, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { publishCanonicals } from './publication.mjs';

export const EDGE = 'edge';
export const SHARED = ['version-picker.js', 'version-picker.css', 'legacy-docs.css'];
/** The folder of the home page in a build. The site has it above the versions. */
export const HOME = 'home';
const RELEASE = /^v(\d+)\.(\d+)\.(\d+)$/;
const REPOSITORY = 'https://github.com/stokaro/hiewbie';

const numbers = (tag) => RELEASE.exec(tag).slice(1).map(Number);

/** Orders release tags, the newest first. v0.10.0 is newer than v0.9.0. */
export function newestFirst(a, b) {
  const [left, right] = [numbers(a), numbers(b)];
  const index = left.findIndex((value, index) => value !== right[index]);
  return index < 0 ? 0 : right[index] - left[index];
}

/** The complete deployment inventory. Only edge and latest are linked in the UI. */
export function index(list, excluded = []) {
  if (!Array.isArray(excluded) || excluded.some((tag) => typeof tag !== 'string' || !RELEASE.test(tag))) {
    throw new Error('excluded-releases.json must be an array of version tags');
  }
  if (!list.length) throw new Error('No public stable releases were found');
  const versions = list.filter(({ tag }) => !excluded.includes(tag));
  return {
    ...(versions[0] ? { latest: versions[0].tag } : {}),
    versions: [{ slug: EDGE }, ...versions.map(({ tag, released }) => ({ slug: tag, released }))],
  };
}

export async function publishedReleases(fetchPage = fetch) {
  const headers = { Accept: 'application/vnd.github+json', 'User-Agent': 'hiewbie-docs' };
  if (process.env.GH_TOKEN) headers.Authorization = `Bearer ${process.env.GH_TOKEN}`;
  const list = [];
  for (let page = 1; ; page += 1) {
    const response = await fetchPage(`https://api.github.com/repos/stokaro/hiewbie/releases?per_page=100&page=${page}`, {
      headers,
      signal: AbortSignal.timeout(20_000),
    });
    if (!response.ok) throw new Error(`Could not read published releases (HTTP ${response.status})`);
    const releases = await response.json();
    if (!Array.isArray(releases)) throw new Error('GitHub returned an invalid release list');
    for (const release of releases) {
      if (release.draft || release.prerelease || !RELEASE.test(release.tag_name)) continue;
      if (!/^\d{4}-\d{2}-\d{2}T/.test(release.published_at)) throw new Error(`No publication date for ${release.tag_name}`);
      list.push({ tag: release.tag_name, released: release.published_at.slice(0, 10) });
    }
    if (releases.length < 100) return list.toSorted((a, b) => newestFirst(a.tag, b.tag));
  }
}

/** The documentation home links readers to edge and the latest stable release. */
export function home(html, { latest, versions }) {
  const current = versions.find(({ slug }) => slug === latest && slug !== EDGE);
  const rows = `<li><a href="/edge/"><b>edge</b><span>The main branch</span></a></li>` + (current
    ? `<li><a href="/latest/"><b>${current.slug}</b><span>Latest release, ${current.released}</span></a></li>`
    : '');
  const list = /(<ul\b[^>]*\bdata-versions\b[^>]*>)[\s\S]*?(<\/ul>)/;
  if (!list.test(html)) throw new Error('The home page has no place for the versions.');
  return html.replace(list, (all, start, end) => `${start}${rows}${end}`)
    .replaceAll(`docs.hiewbie.com/${EDGE}/${HOME}/`, 'docs.hiewbie.com/');
}

/** Adds the folder of the version to the links of a page, except the link to the home page, and the tag of a release to the links to the repository. */
export function versioned(html, base) {
  const links = html.replace(/<(?:a|area|form|img|source|video)\b[^>]*>/g, (tag) =>
    tag.replace(/(\s(?:href|src|action|poster)=")\/(?!\/)([^"]*)/g, (all, start, path) =>
      !path || `/${path}`.startsWith(base) ? all : `${start}${base}${path}`,
    ),
  );
  const tag = base.replaceAll('/', '');
  if (tag === EDGE) return links;
  return links
    .replace(/(github\.com\/stokaro\/hiewbie\/(?:blob|raw|tree)\/)main\//g, `$1${tag}/`)
    .replaceAll(`href="${REPOSITORY}/releases/latest"`, `href="${REPOSITORY}/releases/tag/${tag}"`)
    .replaceAll(`href="${REPOSITORY}/releases/latest/download/`, `href="${REPOSITORY}/releases/download/${tag}/`);
}

async function main(folder) {
  const site = fileURLToPath(new URL('../', import.meta.url));
  const git = (...args) => {
    const binary = args.at(-1)?.binary === true;
    if (binary) args.pop();
    return execFileSync('git', ['-C', site, ...args], {
      encoding: binary ? null : 'utf8', maxBuffer: 32 * 1024 * 1024, stdio: ['ignore', 'pipe', 'pipe'],
    });
  };
  const run = (command, args, cwd, env) =>
    execFileSync(command, args, { cwd, stdio: 'inherit', env: { ...process.env, ASTRO_TELEMETRY_DISABLED: '1', ...env } });
  const hasSite = (tag) => git('ls-tree', '--full-tree', '--name-only', tag, 'docs/site/package-lock.json').trim() !== '';

  const excluded = JSON.parse(await readFile(join(site, 'excluded-releases.json'), 'utf8'));
  const versions = index(await publishedReleases(), excluded);
  // Refuse to publish a partial history. Each public release must have a local tag.
  for (const { slug } of versions.versions.slice(1)) git('rev-parse', '--verify', `refs/tags/${slug}^{commit}`);
  if ((await readdir(folder).catch(() => [])).length) throw new Error(`${folder} is not empty.`);
  await mkdir(folder, { recursive: true });
  await cp(join(site, 'dist'), join(folder, EDGE), { recursive: true });
  for (const name of SHARED) await cp(join(site, 'public', name), join(folder, name));
  await writeFile(join(folder, 'index.html'), home(await readFile(join(folder, EDGE, HOME, 'index.html'), 'utf8'), versions));
  for (const { slug } of versions.versions.slice(1)) {
    if (!hasSite(slug)) {
      const { buildLegacyDocs } = await import('./legacy-docs.mjs');
      await buildLegacyDocs(slug, join(folder, slug), git);
      continue;
    }
    const work = await mkdtemp(join(tmpdir(), 'hiewbie-docs-'));
    const tree = join(work, slug);
    git('worktree', 'add', '--detach', tree, slug);
    try {
      run('npm', ['ci', '--ignore-scripts'], join(tree, 'docs/site'));
      run('npm', ['run', 'build'], join(tree, 'docs/site'), { DOCS_VERSION: slug });
      await cp(join(tree, 'docs/site/dist'), join(folder, slug), { recursive: true });
    } finally {
      git('worktree', 'remove', '--force', tree);
      await rm(work, { recursive: true, force: true });
    }
  }
  for (const { slug } of versions.versions) await rm(join(folder, slug, HOME), { recursive: true, force: true });
  await publishCanonicals(folder, versions);
  await writeFile(join(folder, 'build-info.json'), `${JSON.stringify({ source_commit: git('rev-parse', 'HEAD').trim(), latest: versions.latest ?? null, versions: versions.versions.map(({ slug }) => slug) }, null, 2)}\n`);
  await writeFile(join(folder, 'versions.json'), `${JSON.stringify(versions, null, 2)}\n`);
  console.log(`${folder}: ${versions.versions.map(({ slug }) => slug).join(', ')}`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  if (!process.argv[2]) throw new Error('usage: node scripts/versions.mjs <folder>');
  await main(resolve(process.argv[2]));
}
