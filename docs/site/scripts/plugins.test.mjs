import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readdir, readFile } from 'node:fs/promises';
import { test } from 'node:test';
import * as notes from '../src/data/plugin-notes.mjs';
import {
  compare,
  hostFunctions,
  interfaceOf,
  lines,
  manifestKeys,
  pixelLetters,
  plugin,
  readyPlugin,
  recordLetters,
  sameOrder,
  signature,
  summary,
} from './plugins.mjs';

const source = new URL('../src/', import.meta.url);
const data = async (name) => JSON.parse(await readFile(new URL(`data/${name}.json`, source), 'utf8'));
const page = (name) => readFile(new URL(`content/docs/plugins/${name}.mdx`, source), 'utf8');

/** (module (import "hiewbie" "read" (func)) (func (export "hiewbie_abi")) (func (export "other"))) */
const wasm = Uint8Array.from([
  0, 97, 115, 109, 1, 0, 0, 0,
  1, 4, 1, 96, 0, 0,
  2, 16, 1, 7, ...Buffer.from('hiewbie'), 4, ...Buffer.from('read'), 0, 0,
  3, 3, 2, 0, 0,
  7, 23, 2, 11, ...Buffer.from('hiewbie_abi'), 0, 1, 5, ...Buffer.from('other'), 0, 2,
  10, 7, 2, 2, 0, 11, 2, 0, 11,
]);

const files = {
  manifest: 'hiewbie-extension 4\nkind=plugin\nid=sum\nname=Sum\nversion=1\ninput=block\ncapability=edit\nhelp=a=b\n',
  readme: '# Sum\n\nAdds the bytes of a `.bin` file, or\nof a block. It is an example.\n\n## More\n',
  bytes: wasm,
  recordingBytes: 1_001,
};
const entry = { id: 'sum', surfaces: { browser: 'available' }, commands: ['extension.sum.add'], dependencies: [] };

test('the summary is the first sentence of the README', () => {
  assert.deepEqual(summary(files.readme, ''), [
    { text: 'Adds the bytes of a ' },
    { code: '.bin' },
    { text: ' file, or of a block.' },
  ]);
  assert.throws(() => summary('Sum\n\nAdds.', ''), /starts with a title/);
});

test('a plugin has the facts of its manifest and its module', () => {
  assert.deepEqual(lines(files.manifest).at(-1), ['help', 'a=b']);
  const sum = plugin(entry, files);
  assert.equal(sum.group, 'edits');
  assert.equal(sum.input, 'the marked block');
  assert.equal(sum.recordingKilobytes, 2);
  assert.deepEqual([sum.imports, sum.exports], [['read'], ['hiewbie_abi']]);
  assert.throws(() => plugin({ ...entry, id: 'other' }, files), /has the manifest of sum/);
  assert.throws(() => plugin({ ...entry, surfaces: { browser: 'maybe' } }, files), /unknown surface/);
  const other = Uint8Array.from(wasm);
  other[18] = 'H'.charCodeAt(0);
  assert.throws(() => interfaceOf(other), /is not from the host/);
});

test('a ready plugin starts with a file only when its manifest names one', () => {
  const start = (line) => readyPlugin('sum', { ...files, manifest: files.manifest.replace('capability=edit', line) }).start;
  assert.equal(start('format=0:7F454C46'), 'file');
  assert.equal(start('machine=sum:elf:8'), 'file');
  assert.equal(start('config=sum:profile'), 'configured');
  assert.equal(start('contributes=decoder@2'), 'chosen');
  assert.equal(start('command=browse:-:Browse:Show the index'), 'command');
});

test('the interface comes from the sources of the program', () => {
  const runtime = `fn provided(import: &ImportType) -> bool {
    let (params, results) = match (import.module(), import.name()) {
        ("hiewbie", "document_len" | "cursor") => (&[], &[I64]),
        ("hiewbie", "names") => {
            (&[I32, I32], &[I32])
        }
        _ => return false,
    };`;
  assert.deepEqual(hostFunctions(runtime), {
    document_len: { parameters: [], results: ['i64'] },
    cursor: { parameters: [], results: ['i64'] },
    names: { parameters: ['i32', 'i32'], results: ['i32'] },
  });
  assert.throws(() => hostFunctions(runtime.replace('(&[], &[I64])', 'UNKNOWN')), /Cannot read the types/);
  assert.equal(signature('names', { args: ['to', 'len'] }, hostFunctions(runtime).names), 'names(to: i32, len: i32) -> i32');
  assert.throws(() => signature('names', { args: ['to'] }, hostFunctions(runtime).names), /names 1/);

  const core = `const OPTIONAL_LINES: [&str; 2] = [
    "provides",
    "address-space",
];
fn parse_analysis(input: &str) {
    let id = field(&mut lines, "id");`;
  assert.deepEqual(manifestKeys(core), ['id', 'provides', 'address-space', 'help']);
  const report = 'if let Some(reason) = text.strip_prefix("X ") {\n [("F ", false), ("N ", true)] \n}\n "Z "';
  assert.deepEqual(recordLetters(report), ['X', 'F', 'N']);
  const grid = 'fn parse_pixel_reply(\n            "M " => {\n            "E " => match proposals {\n}\n            "V " => {';
  assert.deepEqual(pixelLetters(grid), ['M', 'E']);
});

test('the notes must match what the program accepts', () => {
  assert.throws(() => compare('Lines', { id: {} }, ['id', 'name']), /Lines without a note: name/);
  assert.throws(() => compare('Lines', { id: {}, gone: {} }, ['id']), /does not have: gone/);
  assert.throws(() => sameOrder({ name: {}, id: {} }, ['id', 'name']), /note of name= is not in the order/);
});

test('the notes link to headings of the repository', async () => {
  const anchors = new Map();
  const headings = async (path) => {
    if (!anchors.has(path)) {
      const text = await readFile(new URL(`../../../docs/${path}`, import.meta.url), 'utf8');
      const names = [...text.matchAll(/^#+ (.+)$/gm)].map(([, name]) =>
        name.toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, '').replaceAll(' ', '-'),
      );
      anchors.set(path, names);
    }
    return anchors.get(path);
  };
  for (const table of Object.values(notes)) {
    for (const [name, { more }] of Object.entries(table)) {
      if (!more) continue;
      const [path, anchor] = more.split('#');
      const known = await headings(path);
      if (anchor) assert.ok(known.includes(anchor), `${name}: ${path} has no heading #${anchor}`);
    }
  }
});

test('the gallery page has each group once', async () => {
  const { groups } = await data('plugins');
  const shown = [...(await page('gallery')).matchAll(/<PluginGallery group="([^"]+)"/g)].map((match) => match[1]);
  assert.deepEqual(shown.toSorted(), groups.map((group) => group.id).toSorted());
});

test('a page shows its commands in the order of the run', async () => {
  const sessions = await data('sessions');
  for (const name of new Set(sessions.map((session) => session.page))) {
    const text = await readFile(new URL(`content/docs/${name}.mdx`, source), 'utf8');
    const shown = [...text.matchAll(/<Session id="([^"]+)"/g)].map((match) => match[1]);
    assert.deepEqual(shown, sessions.filter((session) => session.page === name).map((session) => session.id), name);
  }
  const output = (id) => sessions.find((session) => session.id === id).output;
  assert.match(output('run'), /Selected bytes: 9\n/);
  assert.match(output('checksum'), /CRC-32: CBF43926\n/);
  for (const session of sessions) assert.doesNotMatch(session.output ?? '', /\/(private|var|tmp|home|Users)\//, session.id);
});

test('each language has its source and the command that builds it', async () => {
  const root = new URL('../../../examples/first-plugin/languages/', import.meta.url);
  const languages = await data('languages');
  assert.deepEqual((await readdir(root)).toSorted(), languages.map(({ id }) => id).toSorted());
  for (const { id, file, build } of languages) {
    assert.deepEqual(await readdir(new URL(`${id}/`, root)), [file]);
    assert.ok(build.includes(file) && build.includes('selected-bytes.wasm'), id);
  }
});

test('the first plugin is a project of three files', async () => {
  const root = new URL('../../../examples/first-plugin/selected-bytes/', import.meta.url);
  const names = (await readdir(root)).filter((name) => name !== 'target').toSorted();
  assert.deepEqual(names, ['Cargo.lock', 'Cargo.toml', 'selected-bytes.manifest', 'src']);
});


test('every ready HXE plugin has a captured screenshot and provenance', async () => {
  const { plugins, ready } = await data('plugins');
  const screens = await data('plugin-screens');
  const ids = [...plugins, ...ready].map(({ id }) => id);
  assert.equal(new Set(ids).size, ids.length, 'duplicate documentation route');
  assert.deepEqual(screens.map(({ id }) => id).sort(), ready.map(({ id }) => id).sort());
  const digest = (bytes) => createHash('sha256').update(bytes).digest('hex');
  for (const screen of screens) {
    const image = await readFile(new URL(`../public/plugin-screens/${screen.id}.png`, source));
    assert.match(screen.hxeSha256, /^[0-9a-f]{64}$/);
    assert.equal(digest(image), screen.imageSha256, `${screen.id}: unexpected screenshot bytes`);
    assert.equal(image.readUInt32BE(16), screen.width);
    assert.equal(image.readUInt32BE(20), screen.height);
    assert.match(screen.version, /^hiewbie \d+\.\d+\.\d+ \(\w{10}\)$/);
    assert.ok(screen.caption.length > 0);
  }
});
