import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { home, index, publishedReleases, versioned } from './versions.mjs';

const published = [
  { tag: 'v0.10.0', released: '2027-03-01' },
  { tag: 'v0.9.0', released: '2027-02-01' },
  { tag: 'v0.1.0', released: '2026-12-21' },
];

test('the inventory retains all releases unless explicitly excluded', () => {
  assert.deepEqual(index(published, ['v0.9.0']), {
    latest: 'v0.10.0',
    versions: [
      { slug: 'edge' },
      { slug: 'v0.10.0', released: '2027-03-01' },
      { slug: 'v0.1.0', released: '2026-12-21' },
    ],
  });
  assert.equal(index(published, ['v0.10.0']).latest, 'v0.9.0');
  assert.deepEqual(index(published, ['v0.10.0', 'v0.9.0', 'v0.1.0']), { versions: [{ slug: 'edge' }] });
  assert.throws(() => index(published, ['edge']), /must be an array of version tags/);
});

test('only public stable releases are published, even when a next tag is already present', async () => {
  const expected = { tag_name: 'v0.2.0', published_at: '2026-10-10T00:00:00Z' };
  const records = [expected, { ...expected, tag_name: 'v0.10.0' }, { ...expected, tag_name: 'v0.11.0', draft: true },
    { ...expected, tag_name: 'nightly', prerelease: true }];
  assert.deepEqual(await publishedReleases(async () => Response.json(records)), [
    { tag: 'v0.10.0', released: '2026-10-10' }, { tag: 'v0.2.0', released: '2026-10-10' },
  ]);
  await assert.rejects(publishedReleases(async () => new Response(null, { status: 503 })), /HTTP 503/);
  assert.throws(() => index([]), /No public stable releases/);
});

test('the links of a page stay in its version', () => {
  const page = `<link href="/version-picker.css"><a class="x" href="/guides/search/#masks">a</a><a href="/edge/hiew/">b</a>
<form action="/reference/keys/"><a href="//example.com/">c</a><a href="#top">d</a><a href="/">home</a><code>href=&quot;/x/&quot;</code>
<a href="https://github.com/stokaro/hiewbie/blob/main/docs/commands.md#search">e</a>
<a href="https://github.com/stokaro/hiewbie/raw/main/examples/plugins/block-sum/block-sum.hxe">f</a>`;
  const edge = versioned(page, '/edge/');
  assert.equal(
    edge,
    page.replace('"/guides/', '"/edge/guides/').replace('"/reference/', '"/edge/reference/'),
  );
  assert.equal(versioned(edge, '/edge/'), edge);
  const release = versioned(page.replace('/edge/', '/v0.2.0/'), '/v0.2.0/');
  assert.match(release, /href="\/v0\.2\.0\/guides\/search\/#masks"/);
  assert.match(release, /hiewbie\/blob\/v0\.2\.0\/docs\/commands\.md#search/);
  assert.match(release, /hiewbie\/raw\/v0\.2\.0\/examples\/plugins\/block-sum/);
});

test('a release links to its own archives and checksums and keeps nightly separate', () => {
  const root = 'https://github.com/stokaro/hiewbie/releases';
  const page = `<a href="${root}/latest">Download</a><a href="${root}/latest/download/SHA256SUMS">Verify</a>
<a href="${root}/download/nightly/SHA256SUMS">Nightly</a>`;
  assert.equal(versioned(page, '/edge/'), page);
  const tagged = versioned(page, '/v0.2.0/');
  assert.ok(tagged.includes(`href="${root}/tag/v0.2.0"`));
  assert.ok(tagged.includes(`href="${root}/download/v0.2.0/SHA256SUMS"`));
  assert.ok(tagged.includes(`href="${root}/download/nightly/SHA256SUMS"`));
});

test('the home page has the versions of the index', () => {
  const page = `<link rel="canonical" href="https://docs.hiewbie.com/edge/home/"><ul class="x" data-versions><li>old</li></ul><ul><li>other</li></ul>`;
  const versions = index(published);
  const html = home(page, versions);
  assert.match(html, /<link rel="canonical" href="https:\/\/docs\.hiewbie\.com\/">/);
  assert.deepEqual(
    [...html.matchAll(/<li><a href="([^"]*)"><b>([^<]*)<\/b><span>([^<]*)</g)].map((match) => match.slice(1)),
    [
      ['/edge/', 'edge', 'The main branch'],
      ['/latest/', 'v0.10.0', 'Latest release, 2027-03-01'],
    ],
  );
  assert.match(html, /<ul><li>other<\/li><\/ul>$/);
  assert.throws(() => home('<ul></ul>', versions), /no place for the versions/);
});

test('the release tags do not cut the history of a full clone', async (context) => {
  const folder = await mkdtemp(join(tmpdir(), 'hiewbie-tags-'));
  context.after(() => rm(folder, { recursive: true, force: true }));
  const script = fileURLToPath(new URL('../../../scripts/fetch_release_tags.sh', import.meta.url));
  const git = (directory, ...options) =>
    execFileSync('git', ['-C', join(folder, directory), ...options], { encoding: 'utf8', stdio: 'pipe' }).trim();
  const identity = ['-c', 'user.name=Test', '-c', 'user.email=test@example.com', '-c', 'commit.gpgsign=false'];
  const commit = (count) => {
    for (let index = 0; index < count; index += 1) {
      git('origin', ...identity, 'commit', '--quiet', '--allow-empty', '--message', 'Test');
    }
  };
  git('', 'init', '--quiet', 'origin');
  commit(3);
  const address = pathToFileURL(join(folder, 'origin')).href;
  git('', 'clone', '--quiet', address, 'full');
  git('', 'clone', '--quiet', '--depth', '1', address, 'shallow');
  git('origin', '-c', 'tag.gpgsign=false', 'tag', 'v0.1.0');
  commit(1);

  const state = (directory) => {
    execFileSync('bash', [script], { cwd: join(folder, directory), stdio: 'pipe' });
    return [
      git(directory, 'rev-list', '--count', 'HEAD'),
      git(directory, 'rev-parse', '--is-shallow-repository'),
      git(directory, 'tag', '--list'),
    ];
  };
  assert.deepEqual(state('full'), ['3', 'false', 'v0.1.0']);
  assert.deepEqual(state('shallow'), ['1', 'true', 'v0.1.0']);
});
