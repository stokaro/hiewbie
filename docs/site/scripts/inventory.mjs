// Reads the key inventories that the program's tests write and joins them with
// the notes of src/data/key-notes.mjs.
//
// Every function takes text and returns data, so inventory.test.mjs can feed it
// a small table. scripts/build-keys.mjs reads and writes the files.

const REPOSITORY = 'https://github.com/stokaro/hiewbie/blob/main/';

/** The columns of the document inventory, in the order of the table. */
export const views = [
  { id: 'text', name: 'Text', column: 'Text view', editing: false },
  { id: 'hex', name: 'Hex', column: 'Hex view', editing: false },
  { id: 'code', name: 'Code', column: 'Code view', editing: false },
  { id: 'text-edit', name: 'Text edit', column: 'Text edit', editing: true },
  { id: 'hex-edit', name: 'Hex edit', column: 'Hex edit', editing: true },
  { id: 'code-edit', name: 'Code edit', column: 'Code edit', editing: true },
];

export const layers = ['Plain', 'Shift', 'Ctrl', 'Alt'];

/** Splits a Markdown table row into its cells. */
export function cells(row) {
  const parts = row.trim().split(/(?<!\\)\|/).slice(1, -1);
  return parts.map((part) => part.trim().replaceAll('\\|', '|'));
}

/** The rows of the first table after `heading`, without the header rows. */
export function table(text, heading) {
  const lines = text.split('\n');
  const start = heading === null ? 0 : lines.indexOf(heading);
  if (start < 0) throw new Error(`The inventory has no heading "${heading}"`);
  const first = lines.findIndex((line, index) => index >= start && line.startsWith('| '));
  if (first < 0) throw new Error(`There is no table after "${heading}"`);
  const rows = [];
  for (let index = first; index < lines.length && lines[index].startsWith('|'); index += 1) {
    rows.push(cells(lines[index]));
  }
  if (rows.length < 3 || !rows[1].every((cell) => /^-+$/.test(cell))) {
    throw new Error(`The table after "${heading}" has no rows`);
  }
  return { header: rows[0], rows: rows.slice(2) };
}

/** `Label` `command` `{"argument":…}` native text (unavailable: reason) */
export function binding(cell) {
  if (cell === '—') return null;
  const match = /^`([^`]+)`((?: `[^`]+`)*)(?: ([^`(][^`]*?))?(?: \((unavailable|blank): (.*)\))?$/.exec(cell);
  if (!match) throw new Error(`Cannot read the binding "${cell}"`);
  const [, label, code, native = '', state = 'available', reason = ''] = match;
  const [command = '', argument = ''] = [...code.matchAll(/`([^`]+)`/g)].map((part) => part[1]);
  return { label, command, argument, native, state, reason };
}

/** The note of a binding: its label, or `Dword:value` where a label has two actions. */
export function noteName(notes, { label, argument }) {
  if (Object.hasOwn(notes, label)) return label;
  const kind = /-(bits|value)"/.exec(argument)?.[1];
  const name = kind ? `${label}:${kind}` : label;
  return Object.hasOwn(notes, name) ? name : null;
}

export function slug(text) {
  return text.toLowerCase().replaceAll('+', '-').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
}

/** The keys of the six views, each with one entry per action. */
export function documentKeys(text, notes) {
  const { header, rows } = table(text, '## Writable document without a block');
  const expected = ['Key', ...views.map((view) => view.column)];
  if (header.join() !== expected.join()) {
    throw new Error(`The columns are "${header.join(', ')}", not "${expected.join(', ')}"`);
  }
  const used = new Set();
  const keys = rows.map(([key, ...columns]) => {
    const id = slug(key);
    const actions = [];
    columns.forEach((cell, index) => {
      const bound = binding(cell);
      if (!bound) return;
      const name = noteName(notes, bound);
      if (!name) throw new Error(`${key} ${bound.label} has no note in src/data/key-notes.mjs`);
      used.add(name);
      let action = actions.find((entry) => entry.note === name);
      if (!action) {
        action = { note: name, label: bound.label, command: bound.command, places: [] };
        actions.push(action);
      }
      if (action.command !== bound.command && bound.command) action.command = bound.command;
      const view = views[index].id;
      const place = { view, anchor: `${id}-${view}`, state: bound.state };
      if (bound.reason) place.reason = bound.reason;
      action.places.push(place);
    });
    const modifier = key.includes('+') ? key.split('+')[0] : 'Plain';
    return { id, key, layer: modifier, slot: Number(/F(\d+)$/.exec(key)[1]), actions };
  });
  for (const name of Object.keys(notes)) {
    if (!used.has(name)) throw new Error(`The note "${name}" belongs to no key`);
    for (const other of notes[name].see ?? []) {
      if (!Object.hasOwn(notes, other)) throw new Error(`"${name}" refers to the unknown note "${other}"`);
    }
  }
  return keys;
}

/** The function keys of the windows, without the windows that have none. */
export function windowKeys(text) {
  const { rows } = table(text, null);
  return rows.flatMap(([name, , list]) => {
    if (!list.includes('`')) return [];
    const keys = list.split('<br>').flatMap((item) => {
      const match =
        /^((?:`[^`]+`)(?: \/ `[^`]+`)*)(?: ((?!\*\*).+?))?( \*\*Unlabeled\*\*)?( \*\*Outside footer\*\*)?(?: \*\*Unavailable\*\* \((.*)\))?$/i.exec(item);
      if (!match) throw new Error(`Cannot read "${item}" of the window "${name}"`);
      const [, chords, label, , , reason] = match;
      if (!label) return [];
      const key = { keys: [...chords.matchAll(/`([^`]+)`/g)].map((part) => part[1].replace('-', '+')), label };
      return [reason ? { ...key, reason } : key];
    });
    return keys.length ? [{ id: slug(name), name, keys }] : [];
  });
}

/** Turns the inline Markdown of a table cell into parts that a component can draw. */
export function inline(text, directory = '') {
  const parts = [];
  const pattern = /`([^`]+)`|\[([^\]]+)\]\(([^)]+)\)/g;
  let end = 0;
  for (const match of text.matchAll(pattern)) {
    if (match.index > end) parts.push({ text: text.slice(end, match.index) });
    if (match[1]) parts.push({ code: match[1] });
    else {
      const href = match[3].startsWith('http')
        ? match[3]
        : new URL(match[3], `${REPOSITORY}${directory}`).href;
      parts.push({ text: match[2].replaceAll('`', ''), href });
    }
    end = match.index + match[0].length;
  }
  if (end < text.length) parts.push({ text: text.slice(end) });
  return parts;
}

/** The key table of the README, which also has the keys without an F number. */
export function otherKeys(text) {
  return table(text, '## Current controls').rows.map(([where, keys, effect]) => ({
    where: inline(where),
    keys: inline(keys),
    effect: inline(effect),
  }));
}

/** What Enter, Escape and Backspace do in each state. */
export function commonKeys(text) {
  return table(text, '## Enter, Escape, and Backspace').rows.map(([state, enter, escape, backspace]) => ({
    state,
    enter,
    escape,
    backspace,
  }));
}
