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

/**
 * The note of a binding: its label, or the label with a part that tells two actions apart.
 * The part is the kind of a value (`Dword:value`), the key (`AddNam:Alt+F12`), or `native`
 * for an action without a command (`Table:native`).
 */
export function noteName(notes, { label, command, argument }, key = '') {
  const kind = /-(bits|value)"/.exec(argument)?.[1];
  const names = [`${label}:${key}`, ...(kind ? [`${label}:${kind}`] : []), ...(command ? [] : [`${label}:native`]), label];
  return names.find((name) => Object.hasOwn(notes, name)) ?? null;
}

export function slug(text) {
  return text.toLowerCase().replaceAll('+', '-').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
}

/** What the rows of the context table change, by key and view: another label, and the keys that a read-only file blocks. */
function contexts(text) {
  return table(text, '## Context-dependent differences').rows.flatMap(([context, key, cell]) => {
    const bound = key === '—' ? null : binding(cell);
    if (!bound) return [];
    const [name, column] = context.split(/, (?=[^,]+$)/);
    const editing = name.startsWith('Editing');
    const view = views.find((entry) => entry.name === `${column}${editing ? ' edit' : ''}`);
    if (!view) throw new Error(`The context "${context}" has an unknown view`);
    return [{ name, key, view: view.id, bound }];
  });
}

/** The keys of the six views, each with one entry per action. */
export function documentKeys(text, notes) {
  const { header, rows } = table(text, '## Writable document without a block');
  const expected = ['Key', ...views.map((view) => view.column)];
  if (header.join() !== expected.join()) {
    throw new Error(`The columns are "${header.join(', ')}", not "${expected.join(', ')}"`);
  }
  const used = new Map();
  const changes = contexts(text);
  // One note describes one action. Its label can change with the state.
  const find = (key, bound) => {
    const name = noteName(notes, bound, key);
    if (!name) throw new Error(`${key} ${bound.label} has no note in src/data/key-notes.mjs`);
    const action = bound.command ? `${bound.command} ${bound.argument}` : bound.native;
    if (action && used.get(name) && used.get(name) !== action) {
      throw new Error(`The note "${name}" covers two actions: ${used.get(name)} and ${action}`);
    }
    used.set(name, action || used.get(name) || '');
    return name;
  };
  const keys = rows.map(([key, ...columns]) => {
    const id = slug(key);
    const actions = [];
    const anchors = new Map();
    const add = (bound, index) => {
      const name = find(key, bound);
      let action = actions.find((entry) => entry.note === name);
      if (!action) {
        action = { note: name, label: bound.label, command: bound.command, places: [] };
        actions.push(action);
      }
      if (action.command !== bound.command && bound.command) action.command = bound.command;
      const view = views[index].id;
      const base = `${id}-${view}`;
      const count = anchors.get(base) ?? 0;
      anchors.set(base, count + 1);
      const anchor = count === 0 ? base : `${base}-${count + 1}`;
      const place = { view, anchor, state: bound.state };
      if (bound.reason) place.reason = bound.reason;
      action.places.push(place);
    };
    columns.forEach((cell, index) => {
      const bound = binding(cell);
      if (bound) add(bound, index);
      for (const change of changes.filter((entry) => entry.key === key && entry.view === views[index].id)) {
        // A key that only this state has.
        if (!bound) {
          add({ ...change.bound, state: 'other', reason: change.name }, index);
          continue;
        }
        const action = actions.find((entry) => entry.note === noteName(notes, bound, key));
        if (change.bound.label !== bound.label) {
          const labels = notes[action.note].labels ?? {};
          if (!Object.hasOwn(labels, change.bound.label)) {
            throw new Error(`The note "${action.note}" does not have the label ${change.bound.label} of "${change.name}"`);
          }
          action.labels = [...new Set([...(action.labels ?? []), change.bound.label])];
        } else if (change.name === 'Read-only' && change.bound.state === 'unavailable') {
          action.writes = true;
        }
      }
    });
    for (const { note, labels = [] } of actions) {
      const gone = Object.keys(notes[note].labels ?? {}).find((label) => !labels.includes(label));
      if (gone) throw new Error(`The note "${note}" has the label ${gone}, and the program does not`);
    }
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

/** The single keys of a cell such as `Ctrl-* / Ctrl-K` or "Alt+1 to Alt+8", in the spelling of the README. */
export function singleKeys(text) {
  const names = { Escape: 'Esc', Semicolon: ';', Minus: '-' };
  return text
    .replace(/<br>/g, ' / ')
    .replaceAll('`', '')
    .replace(/, \S+ in Help/g, '')
    .replaceAll('..', '–')
    .replaceAll('–.', '...')
    .split(/ (?:\/|to|or|\.\.\.) |, |(?<=[a-z])\/(?=[A-Z])/)
    .map((key) => key.trim().replace(/^(Ctrl|Alt|Shift)-(?=.)/, '$1+'))
    .map((key) => key.replace(/^((?:(?:Ctrl|Alt|Shift)\+)?)(.+)$/, (_, held, name) => held + (names[name] ?? name)))
    .filter((key) => key !== '');
}

/** The key table of the README, which also has the keys without an F number. */
export function otherKeys(text, functions) {
  const { rows } = table(text, '## Current controls');
  const known = new Set(rows.flatMap(([, keys]) => singleKeys(keys)));
  for (const [view, keys] of table(functions, '## Other keys in Help').rows) {
    const missing = singleKeys(keys).filter((key) => !known.has(key));
    if (missing.length > 0) throw new Error(`Help of ${view} has keys that the README does not: ${missing.join('  ')}`);
  }
  const ids = new Set();
  return rows.map(([where, keys, effect]) => {
    const words = (text, count) => text.replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').split(' ').slice(0, count);
    const id = slug([...words(where, 3), ...words(effect, 5)].join(' '));
    if (ids.has(id)) throw new Error(`Two rows of the README table have the place "${id}"`);
    ids.add(id);
    return { id, where: inline(where), keys: inline(keys), effect: inline(effect) };
  });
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
