import assert from 'node:assert/strict';
import { readFile, readdir } from 'node:fs/promises';
import { test } from 'node:test';
import { anchors, problems } from './check-links.mjs';
import { binding, documentKeys, inline, noteName, windowKeys } from './inventory.mjs';

const header = `## Writable document without a block

| Key | Text view | Hex view | Code view | Text edit | Hex edit | Code edit |
| --- | --- | --- | --- | --- | --- | --- |
`;
const f2 =
  '| F2 | `Unwrap` `text.toggle-wrap` | `PutBlk` `block.export` (unavailable: Mark a block (with *)) | `PutBlk` `block.export` | — | — | `Asm` `edit.open-assembly` |\n';
const note = (more = {}) => ({ effect: 'Does it.', words: [], ...more });
const notes = { Unwrap: note(), PutBlk: note(), Asm: note() };

test('a binding has a label, a command, an argument and a reason', () => {
  assert.equal(binding('—'), null);
  assert.deepEqual(binding('`Dword` `edit.open-integer` `{"editor":"dword-bits"}`'), {
    label: 'Dword',
    command: 'edit.open-integer',
    argument: '{"editor":"dword-bits"}',
    native: '',
    state: 'available',
    reason: '',
  });
  const base = binding('`Base` `view.open-display-base` (blank: Available in Hex or Code view)');
  assert.equal(base.state, 'blank');
  assert.equal(base.reason, 'Available in Hex or Code view');
  assert.equal(binding('`Xor` Apply the pattern').native, 'Apply the pattern');
  assert.throws(() => binding('PutBlk'), /Cannot read/);
});

test('two actions with one label have separate notes', () => {
  const both = { 'Dword:bits': note(), 'Dword:value': note() };
  assert.equal(noteName(both, binding('`Dword` `x` `{"editor":"dword-value"}`')), 'Dword:value');
  assert.equal(noteName(both, binding('`Dword` `x`')), null);
});

test('a key has one entry per action and one anchor per view', () => {
  const [key] = documentKeys(header + f2, notes);
  assert.deepEqual(key.actions.map((action) => action.label), ['Unwrap', 'PutBlk', 'Asm']);
  assert.deepEqual(key.actions[1].places, [
    { view: 'hex', anchor: 'f2-hex', state: 'unavailable', reason: 'Mark a block (with *)' },
    { view: 'code', anchor: 'f2-code', state: 'available' },
  ]);
});

test('the notes and the inventory must match', () => {
  const { Asm, ...without } = notes;
  assert.throws(() => documentKeys(header + f2, without), /F2 Asm has no note/);
  assert.throws(() => documentKeys(header + f2, { ...notes, Gone: note() }), /"Gone" belongs to no key/);
  assert.throws(() => documentKeys(header + f2, { ...notes, Asm: { ...Asm, see: ['Gone'] } }), /unknown note "Gone"/);
  assert.throws(() => documentKeys(header.replace('Code edit', 'Other') + f2, notes), /The columns are/);
});

test('a window without function keys is left out', () => {
  const text = `| Context | Reference | Bindings |
| --- | --- | --- |
| Goto address | H16 | \`F1\` / \`Ctrl+G\` Help<br>\`F5\` GoLast **Unavailable** (No match) |
| Search history | H10 | No shared binding table |
`;
  assert.deepEqual(windowKeys(text), [
    {
      id: 'goto-address',
      name: 'Goto address',
      keys: [
        { keys: ['F1', 'Ctrl+G'], label: 'Help' },
        { keys: ['F5'], label: 'GoLast', reason: 'No match' },
      ],
    },
  ]);
});

test('a link of the README leads to the repository', () => {
  assert.deepEqual(inline('Press `*` ([more](docs/commands.md#blocks))'), [
    { text: 'Press ' },
    { code: '*' },
    { text: ' (' },
    { text: 'more', href: 'https://github.com/stokaro/hiewbie/blob/main/docs/commands.md#blocks' },
    { text: ')' },
  ]);
});

test('an attribute is decoded once', () => {
  assert.deepEqual(anchors('<a href="/?a=1&amp;b=&#39;2&#39;&amp;amp;c">x</a>').links, ["/?a=1&b='2'&amp;c"]);
});

test('a broken link, a missing fragment and a repeated id are problems', async () => {
  const pages = new Map([
    ['/', anchors('<a href="/keys/#f2">a</a><a href="/keys/#f3">b</a><a href="/gone/">c</a><img src="/a.svg">')],
    ['/keys/', anchors('<p id="f2"></p><p id="f2"></p><a href="https://example.org/x">d</a><script>x = \'<p id="f3">\'</script>')],
  ]);
  assert.deepEqual(await problems(pages, async (path) => path === '/a.svg'), [
    '/: /keys/#f3 has no such place on the page',
    '/: /gone/ does not exist',
    '/keys/: the id "f2" is there twice',
  ]);
});

test('the program has each message of the page', async () => {
  const page = await readFile(new URL('../src/content/docs/reference/messages.mdx', import.meta.url), 'utf8');
  const messages = [...page.matchAll(/^\| `([^`]+)` \|/gm)].map((match) => match[1]);
  assert.ok(messages.length > 20);
  const crates = new URL('../../../crates/', import.meta.url);
  const files = (await readdir(crates, { recursive: true })).filter(
    (name) => /^hiewbie(-core)?\/src\/.*\.rs$/.test(name) && !/tests?(\.rs|\/)/.test(name),
  );
  const source = (await Promise.all(files.map((name) => readFile(new URL(name, crates), 'utf8')))).join('\n');
  for (const message of messages) {
    for (const part of message.split('…').map((part) => part.trim()).filter((part) => part.length > 1)) {
      assert.ok(source.includes(part), `the program does not say "${part}"`);
    }
  }
});

test('each topic has a page, and the web editor links only known topics', async () => {
  const topics = JSON.parse(await readFile(new URL('../src/data/topics.json', import.meta.url), 'utf8'));
  for (const [id, { path }] of Object.entries(topics)) {
    const name = `../src/content/docs${path.slice(0, -1)}`;
    const page = await Promise.any(
      ['.mdx', '/index.mdx'].map((end) => readFile(new URL(name + end, import.meta.url), 'utf8')),
    ).catch(() => null);
    assert.ok(page, `the topic ${id} has no page ${path}`);
  }
  const editor = await readFile(new URL('../../../web/terminal.mjs', import.meta.url), 'utf8');
  const [, list] = editor.match(/const documentationTopics = \{([^}]+)\}/);
  const used = [...list.matchAll(/: "([^"]+)"/g)].map((match) => match[1]);
  assert.ok(used.length > 10);
  for (const id of used) assert.ok(Object.hasOwn(topics, id), `the web editor links the unknown topic ${id}`);
});
