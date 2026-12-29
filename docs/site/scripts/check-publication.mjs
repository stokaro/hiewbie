import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const origin = 'https://docs.hiewbie.com';
const canonical = (html) => [...html.matchAll(/<link\b[^>]*\brel="canonical"[^>]*\bhref="([^"]+)"[^>]*>/g)]
  .map((match) => match[1]);

async function check(read, expected) {
  const inventory = JSON.parse(await read('/versions.json'));
  assert.deepEqual(inventory.versions.map(({ slug }) => slug), expected.versions);
  assert.equal(inventory.latest ?? null, expected.latest);
  const home = await read('/');
  assert.deepEqual(canonical(home), [`${origin}/`]);
  const versionList = home.match(/<ul\b[^>]*\bdata-versions\b[^>]*>([\s\S]*?)<\/ul>/)[1];
  assert.deepEqual([...versionList.matchAll(/href="([^"]+)"/g)].map((match) => match[1]),
    expected.latest ? ['/edge/', '/latest/'] : ['/edge/']);
  const sitemap = await read('/sitemap.xml');
  assert.match(await read('/robots.txt'), /Sitemap: https:\/\/docs\.hiewbie\.com\/sitemap\.xml/);
  const pages = [...expected.versions, ...(expected.latest ? ['latest'] : [])];
  for (const slug of pages) {
    const [url] = canonical(await read(`/${slug}/`));
    assert.ok(url === `${origin}/${slug}/` || (slug !== 'edge' && url === `${origin}/latest/`), `${slug}: incorrect canonical ${url}`);
    if (slug === expected.latest) assert.equal(url, `${origin}/latest/`);
    assert.ok(sitemap.includes(`<loc>${url}</loc>`), `${slug}: missing from sitemap`);
  }
  if (expected.latest) {
    assert.ok(!sitemap.includes(`<loc>${origin}/${expected.latest}/</loc>`));
  }
  console.log(`Validated ${expected.source_commit} and ${pages.join(', ')}`);
}

const [mode, folder] = process.argv.slice(2);
if (mode === '--local') {
  const read = async (path) => readFile(join(folder, path, path.endsWith('/') ? 'index.html' : ''), 'utf8');
  await check(read, JSON.parse(await read('/build-info.json')));
} else {
  const expected = JSON.parse(await readFile(mode, 'utf8'));
  const read = async (path) => {
    const response = await fetch(new URL(path, origin), {
      redirect: 'error', headers: { 'Cache-Control': 'no-cache' }, signal: AbortSignal.timeout(10_000),
    });
    if (!response.ok) throw new Error(`${path}: HTTP ${response.status}`);
    return response.text();
  };
  const deadline = Date.now() + 15 * 60 * 1000;
  while (true) {
    try {
      assert.deepEqual(JSON.parse(await read('/build-info.json')), expected);
      await check(read, expected);
      break;
    } catch (error) {
      if (Date.now() >= deadline) throw error;
      await sleep(15_000);
    }
  }
}
