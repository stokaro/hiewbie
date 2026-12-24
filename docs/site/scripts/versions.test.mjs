import assert from 'node:assert/strict';
import { test } from 'node:test';
import { index, releases, versioned } from './versions.mjs';

const refs = 'v0.9.0 2027-02-01\nv0.10.0 2027-03-01\nv0.1.0 2026-12-21\nv0.11.0-rc.1 2027-04-01\n';

test('the releases are in the order of their numbers, without other tags', () => {
  assert.deepEqual(releases(refs), [
    { tag: 'v0.10.0', released: '2027-03-01' },
    { tag: 'v0.9.0', released: '2027-02-01' },
    { tag: 'v0.1.0', released: '2026-12-21' },
  ]);
});

test('a release without a site leads to its files', () => {
  assert.deepEqual(index(releases(refs), (tag) => tag !== 'v0.1.0'), {
    latest: 'v0.10.0',
    versions: [
      { slug: 'edge' },
      { slug: 'v0.10.0', released: '2027-03-01' },
      { slug: 'v0.9.0', released: '2027-02-01' },
      { slug: 'v0.1.0', released: '2026-12-21', url: 'https://github.com/stokaro/hiewbie/tree/v0.1.0#readme' },
    ],
  });
});

test('a checkout without tags does not publish a site without its releases', () => {
  assert.throws(() => index(releases('\n'), () => true), /There are no release tags/);
});

test('the links of a page stay in its version', () => {
  const page = `<link href="/version-picker.css"><a class="x" href="/guides/search/#masks">a</a><a href="/edge/hiew/">b</a>
<form action="/reference/keys/"><a href="//example.com/">c</a><a href="#top">d</a><code>href=&quot;/x/&quot;</code>
<a href="https://github.com/stokaro/hiewbie/blob/main/docs/commands.md#search">e</a>`;
  const edge = versioned(page, '/edge/');
  assert.equal(
    edge,
    page.replace('"/guides/', '"/edge/guides/').replace('"/reference/', '"/edge/reference/'),
  );
  assert.equal(versioned(edge, '/edge/'), edge);
  const release = versioned(page.replace('/edge/', '/v0.2.0/'), '/v0.2.0/');
  assert.match(release, /href="\/v0\.2\.0\/guides\/search\/#masks"/);
  assert.match(release, /hiewbie\/blob\/v0\.2\.0\/docs\/commands\.md#search/);
});
