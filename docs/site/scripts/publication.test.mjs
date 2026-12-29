import assert from 'node:assert/strict';
import { test } from 'node:test';
import { canonicalPage, rebaseLatest } from './publication.mjs';

const page = (body, extra = '') => `<html><head><title>Commands</title><link rel="canonical" href="https://old.invalid/">${extra}</head><main data-pagefind-body>${body}</main></html>`;
const info = { path: 'guides/search/index.html', newest: 'v0.3.0', latestHtml: page('Search in Hex') };
const origin = 'https://docs.hiewbie.com';

test('canonical follows the version and equivalence of the rendered article', () => {
  for (const [body, version, canonical] of [
    ['Search in Hex', 'edge', 'edge'],
    ['Search in Hex', 'v0.3.0', 'latest'],
    ['Search in Hex', 'v0.2.0', 'latest'],
    ['Search in Text', 'v0.2.0', 'v0.2.0'],
    ['Search in Hex', 'latest', 'latest'],
  ]) {
    const result = canonicalPage(page(body), { ...info, version });
    assert.equal(result.url, `${origin}/${canonical}/guides/search/`);
    assert.equal((result.html.match(/rel="canonical"/g) ?? []).length, 1);
  }
  assert.equal(canonicalPage(page('Search in Hex'), { ...info, latestHtml: undefined, version: 'v0.2.0' }).url,
    `${origin}/v0.2.0/guides/search/`);
});

test('a 404, redirect, or noindex page cannot claim a canonical URL', () => {
  for (const [path, extra] of [
    ['404.html', ''],
    ['index.html', '<meta http-equiv="refresh" content="0; url=/other/">'],
    ['index.html', '<meta name="robots" content="noindex, nofollow">'],
  ]) {
    const result = canonicalPage(page('Article', extra), { ...info, version: 'edge', path });
    assert.equal(result.url, undefined);
    assert.doesNotMatch(result.html, /rel="canonical"/);
  }
});

test('latest rebases page routes and assets while preserving release downloads and source links', () => {
  const html = `<a href="/v0.3.0/reference/">ref</a><script>const base="/v0.3.0/"</script>
<link rel="canonical" href="${origin}/v0.3.0/"><a href="https://github.com/stokaro/hiewbie/releases/download/v0.3.0/file.zip">download</a>`;
  assert.equal(rebaseLatest(html, 'v0.3.0'), html.replace('/v0.3.0/reference/', '/latest/reference/')
    .replace('base="/v0.3.0/"', 'base="/latest/"').replace(`${origin}/v0.3.0/`, `${origin}/latest/`));
});
