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

export const EDGE = 'edge';
export const SHARED = ['version-picker.js', 'version-picker.css'];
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

/** The releases in the output of git for-each-ref: a tag, a space and its date in each line. */
export function releases(refs) {
  return refs
    .split('\n')
    .map((line) => line.split(' '))
    .filter(([tag]) => RELEASE.test(tag))
    .map(([tag, released]) => ({ tag, released }))
    .toSorted((a, b) => newestFirst(a.tag, b.tag));
}

/** What the menu shows. A release without a site leads to its files in the repository. */
export function index(list, hasSite) {
  if (list.length === 0) throw new Error('There are no release tags. Run in the root of the repository: bash scripts/fetch_release_tags.sh');
  return {
    latest: list[0].tag,
    versions: [
      { slug: EDGE },
      ...list.map(({ tag, released }) =>
        hasSite(tag) ? { slug: tag, released } : { slug: tag, released, url: `${REPOSITORY}/tree/${tag}#readme` },
      ),
    ],
  };
}

/** The home page of the site, from the home page of the edge build. It gets the list of the versions. */
export function home(html, { latest, versions }) {
  const about = ({ slug, released, url }) => {
    if (slug === EDGE) return 'The main branch, as in the browser editor';
    return `${slug === latest ? 'The newest release' : 'Released'}, ${released}${url ? ', as files on GitHub' : ''}`;
  };
  const rows = versions.map(
    (version) => `<li><a href="${version.url ?? `/${version.slug}/`}"><b>${version.slug}</b><span>${about(version)}</span></a></li>`,
  );
  const list = /(<ul\b[^>]*\bdata-versions\b[^>]*>)[\s\S]*?(<\/ul>)/;
  if (!list.test(html)) throw new Error('The home page has no place for the versions.');
  return html
    .replace(list, (all, start, end) => `${start}${rows.join('')}${end}`)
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
  const git = (...args) => execFileSync('git', ['-C', site, ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
  const run = (command, args, cwd, env) =>
    execFileSync(command, args, { cwd, stdio: 'inherit', env: { ...process.env, ASTRO_TELEMETRY_DISABLED: '1', ...env } });
  const hasSite = (tag) => git('ls-tree', '--full-tree', '--name-only', tag, `docs/site/public/${SHARED[0]}`).trim() !== '';

  const list = releases(git('for-each-ref', '--format=%(refname:strip=2) %(creatordate:short)', 'refs/tags/v*'));
  const versions = index(list, hasSite);
  if ((await readdir(folder).catch(() => [])).length) throw new Error(`${folder} is not empty.`);
  await mkdir(folder, { recursive: true });
  await cp(join(site, 'dist'), join(folder, EDGE), { recursive: true });
  for (const name of SHARED) await cp(join(site, 'public', name), join(folder, name));
  await writeFile(join(folder, 'index.html'), home(await readFile(join(folder, EDGE, HOME, 'index.html'), 'utf8'), versions));
  for (const { slug, url } of versions.versions) {
    if (slug === EDGE || url) continue;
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
  // Only the root has the home page. The map of a version lists the pages of that version.
  for (const { slug, url } of versions.versions) {
    if (url) continue;
    await rm(join(folder, slug, HOME), { recursive: true, force: true });
    const map = join(folder, slug, 'sitemap-0.xml');
    const pages = await readFile(map, 'utf8');
    await writeFile(map, pages.replace(`<url><loc>https://docs.hiewbie.com/${slug}/${HOME}/</loc></url>`, ''));
  }
  await writeFile(join(folder, 'versions.json'), `${JSON.stringify(versions, null, 2)}\n`);
  console.log(`${folder}: ${versions.versions.map(({ slug, url }) => (url ? `${slug} (repository)` : slug)).join(', ')}`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  if (!process.argv[2]) throw new Error('usage: node scripts/versions.mjs <folder>');
  await main(resolve(process.argv[2]));
}
