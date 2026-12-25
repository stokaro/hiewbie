import assert from 'node:assert/strict';
import { readdir, readFile } from 'node:fs/promises';
import { test } from 'node:test';
import { approved, decisions, modules, settings } from './hiew.mjs';

const register = `# HIEW UX decisions

[HIEW 8.63](reference/hiew-8.63.md) is the baseline. This register

## H01 Search

### H01-04

**Approved by the owner on 2026-12-24.** Text. **Declined** for the rest.

### H01-05

**Pending.** Text.

## DEC-01

**Accepted by the owner
on 2026-12-16**

### FK-02

**Declined by the owner on 2026-12-18.**

### FK-60

Text.
`;

test('only an approved decision has a place on a page', () => {
  const found = decisions(register);
  assert.equal(found.version, 'HIEW 8.63');
  assert.deepEqual(approved(found, 'H01-04 DEC-01'), ['H01-04', 'DEC-01']);
  assert.throws(() => approved(found, 'H01-05'), /H01-05 is not approved: Pending/);
  assert.throws(() => approved(found, 'H01-04 FK-02'), /FK-02 is not approved: Declined by the owner/);
  assert.throws(() => approved(found, 'FK-60'), /FK-60 is not approved: without a decision/);
  assert.throws(() => approved(found, 'H09-01'), /has no decision H09-01/);
  assert.throws(() => decisions(register.replace('### FK-02', '### FK-60')), /has FK-60 twice/);
  assert.throws(() => decisions('# Decisions'), /does not name its baseline/);
});

test('the article names a decision for each difference and does not promise full parity', async () => {
  const text = await readFile(new URL('../src/content/docs/hiew/beyond.mdx', import.meta.url), 'utf8');
  const known = decisions(await readFile(new URL('../../ux-deviations.md', import.meta.url), 'utf8'));
  const list = [...text.matchAll(/<Decided ids="([^"]+)"/g)].flatMap((match) => approved(known, match[1]));
  assert.ok(list.length > 30);
  assert.equal(new Set(list).size, list.length, 'a decision is on the page twice');
  assert.match(text, /not a complete copy/);
  const start = text.indexOf('## More systems');
  assert.ok(start > text.indexOf('## Where HIEW is the better choice'), 'the losses come first');
  const body = text.slice(start, text.indexOf('## If you want'));
  const claims = body.split(/\n\n|\n- /).filter((part) => /^(\*\*|- )/.test(part) && part.includes('HIEW'));
  for (const claim of claims) assert.match(claim, /<Decided ids=/, claim.slice(0, 60));
});

test('the pages name the oldest Windows of the release targets', async () => {
  const read = (path) => readFile(new URL(`../${path}`, import.meta.url), 'utf8');
  const targets = await read('../build-and-release.md');
  const [, x64] = targets.match(/\| Windows x64 MSVC \| Windows \*\*10 (\d+) \/ build/);
  const [, arm64] = targets.match(/\| Windows ARM64 MSVC \| Windows \*\*(11 \w+) \/ build/);
  const pages = ['hiew/beyond', 'start/install', 'reference/systems'].map((page) => `content/docs/${page}.mdx`);
  for (const page of [...pages, 'pages/home.astro']) {
    const text = (await read(`src/${page}`)).replace(/\s+/g, ' ');
    assert.match(text, new RegExp(`Windows 10 version ${x64}`), page);
    for (const [sentence] of text.matchAll(new RegExp(`Windows 10 version ${x64}[^|<]*`, 'g')))
      assert.match(sentence, new RegExp(`(ARM64[^.]*Windows ${arm64}|Windows ${arm64} on ARM64)`), `${page}: ${sentence}`);
  }
});

test('each setting has one note', () => {
  const inventory = { dispositions: { exact: { keys: ['Tab', 'Wrap'] } } };
  const note = { keys: ['Tab', 'Wrap'], does: '' };
  assert.deepEqual(settings(inventory, { exact: [note] }), { exact: [note] });
  assert.doesNotThrow(() => settings(inventory, { exact: [note, { keys: ['HemPath'], extra: true }] }));
  assert.throws(() => settings(inventory, { exact: [{ keys: ['Tab'] }] }), /without a note: Wrap/);
  assert.throws(() => settings(inventory, { exact: [note, { keys: ['Mouse'] }] }), /does not have: Mouse/);
  assert.throws(() => settings(inventory, { exact: [note, { keys: ['Tab'] }] }), /has two notes/);
  assert.throws(() => settings(inventory, {}), /No notes for the settings of the kind exact/);
});

test('a module is tested where a recorded run passed', () => {
  const results = (status) => ({ variants: [{ id: 'crack', status }, { id: 'sample', status }] });
  const runs = {
    corpus: { macos: results('passed'), windows: results('not_run') },
    desktop: { map: { scenarios: [{ status: 'passed' }, { status: 'failed' }] } },
    helper: {
      scenarios: [
        { module: 'XorBlock', exit_code: 1 },
        { module: 'XorBlock', exit_code: 0, copy: {} },
        { module: 'BASE64', exit_code: 0, report: { set_offset: null } },
      ],
    },
    traces: { profiles: { xor: { artifacts: [{ name: 'XorBlock.hem' }] } } },
  };
  const notes = [
    { name: 'CRACK', variants: ['crack'] },
    { name: 'Map', desktop: 'map' },
    { name: 'XorBlock', reference: 'XorBlock', portable: 'XorBlock.hem' },
    { name: 'BASE64', reference: 'BASE64' },
    { name: 'XorBlock, BASE64', reference: ['XorBlock', 'BASE64'] },
  ];
  assert.deepEqual(
    modules(notes, ['sample'], runs).map(({ windows, macos }) => [windows, macos]),
    [['No test', 'Tested'], ['No test', 'No test'], ['Tested', 'Tested'], ['No test', 'No test'], ['No test', 'No test']],
  );
  // A row with two modules needs a passed run of each, and an excluded module cannot run at all.
  const two = (first, second) => {
    const variants = [{ id: 'crack', status: first }, { id: 'sample', status: second }];
    const row = { name: 'Both', variants: ['crack', 'sample'], desktop: 'map' };
    const both = { macos: { variants }, windows: { variants } };
    return modules([row], [], { ...runs, corpus: both }).map(({ windows, macos }) => [windows, macos])[0];
  };
  assert.deepEqual(two('passed', 'passed'), ['Tested', 'Tested']);
  assert.deepEqual(two('passed', 'not_run'), ['No test', 'No test']);
  assert.deepEqual(two('excluded', 'excluded'), ['No test', 'Not supported']);
  assert.throws(() => modules(notes, [], runs), /without a note: sample/);
  assert.throws(() => modules([...notes, { variants: ['gone'] }], ['sample'], runs), /does not have: gone/);
  assert.throws(() => modules(notes.slice(0, 1), ['sample'], runs), /Windows runs without a note: map/);
  assert.throws(() => modules([...notes, { reference: 'Gone' }], ['sample'], runs), /No reference run of Gone/);
});

test('a page for HIEW users links each decision through the check', async () => {
  const folder = new URL('../src/content/docs/hiew/', import.meta.url);
  for (const name of await readdir(folder)) {
    const text = await readFile(new URL(name, folder), 'utf8');
    assert.doesNotMatch(text, /ux-deviations\.md#/, `${name} has a link without a check`);
  }
});
