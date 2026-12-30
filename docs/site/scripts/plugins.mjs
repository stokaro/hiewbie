// Joins the example plugins, the interface that the program accepts and the
// notes of src/data/plugin-notes.mjs into the data of the plugin pages.
//
// Every function takes text or bytes and returns data, so plugins.test.mjs can
// feed it small samples. scripts/build-plugins.mjs reads and writes the files.

import { inline } from './inventory.mjs';

/** What a plugin does first of all. The first line that it has decides. */
const groups = [
  { id: 'service', has: ['provides'] },
  { id: 'views', has: ['contributes'] },
  { id: 'edits', has: ['capability'] },
  { id: 'output', has: ['output'] },
  { id: 'outside', has: ['http', 'program'] },
  { id: 'resident', has: ['view'] },
  { id: 'reports', has: ['input'] },
];

const inputs = {
  block: 'the marked block',
  window: '64 KiB from the cursor',
  document: 'the whole file',
  request: 'a request of another plugin',
};

const surfaces = {
  available: 'Terminal and browser',
  service: 'Terminal and browser',
  'available-view-only': 'Terminal, and browser without some of its actions',
  'unavailable-native-program': 'Terminal only',
};

/** The `key=value` lines of a manifest. */
export function lines(manifest) {
  return manifest
    .split(/\r?\n/)
    .slice(1)
    .filter((line) => line !== '')
    .map((line) => [line.slice(0, line.indexOf('=')), line.slice(line.indexOf('=') + 1)]);
}

/** The first sentence below the title of a README, as parts of text and code. */
export function summary(readme, directory) {
  const [title, first] = readme.split(/\n\s*\n/);
  if (!title.startsWith('# ') || !first) throw new Error('A README starts with a title and a paragraph');
  // A dot inside a file name or a link does not end the sentence.
  const text = first.replace(/\s+/g, ' ').trim().replace(/\*\*([^*]+)\*\*/g, '$1');
  const sentence = /^.*?\.(?= [A-Z`]|$)/.exec(text)?.[0];
  if (!sentence) throw new Error(`"${title}" has no first sentence`);
  return inline(sentence, directory);
}

/** The imports and exports of a module, without the host's own memory. */
export function interfaceOf(bytes) {
  const module = new WebAssembly.Module(bytes);
  return {
    imports: WebAssembly.Module.imports(module).map(({ module: from, name }) => {
      if (from !== 'hiewbie') throw new Error(`The import ${from}.${name} is not from the host`);
      return name;
    }),
    exports: WebAssembly.Module.exports(module)
      .map(({ name }) => name)
      .filter((name) => name.startsWith('hiewbie_')),
  };
}

/** One entry of the gallery. */
export function plugin(entry, { manifest, readme, bytes, recordingBytes }) {
  const declared = lines(manifest);
  const value = (key) => declared.find(([name]) => name === key)?.[1];
  const keys = [...new Set(declared.map(([key]) => key))];
  if (value('id') !== entry.id) throw new Error(`${entry.id} has the manifest of ${value('id')}`);
  const surface = surfaces[entry.surfaces.browser];
  const input = inputs[value('input')];
  if (!surface || !input) throw new Error(`${entry.id} has an unknown surface or input`);
  return {
    id: entry.id,
    name: value('name'),
    summary: summary(readme, `examples/plugins/${entry.id}/`),
    group: groups.find((group) => group.has.some((key) => keys.includes(key))).id,
    input,
    surface,
    commands: entry.commands,
    needs: entry.dependencies,
    recordingKilobytes: Math.ceil(recordingBytes / 1000),
    keys,
    ...interfaceOf(bytes),
  };
}

/** A plugin of the folder plugins/, which is ready for daily use. */
export function readyPlugin(id, { manifest, readme, bytes }) {
  const declared = lines(manifest);
  const [, name] = declared.find(([key]) => key === 'name');
  const keys = [...new Set(declared.map(([key]) => key))];
  // Without a signature or a machine no file selects the plugin.
  const claims = ['format', 'machine'].some((key) => keys.includes(key));
  const start = claims ? 'file' : keys.includes('config') ? 'configured'
    : keys.includes('command') && !keys.includes('decoder') ? 'command' : 'chosen';
  return { id, name, start, summary: summary(readme, `plugins/${id}/`), keys, ...interfaceOf(bytes) };
}

/** The host functions and their types, from the match of the plugin runtime. */
export function hostFunctions(source) {
  const start = source.indexOf('fn provided(');
  const body = source.slice(start, source.indexOf('_ => return false', start));
  if (start < 0 || !body) throw new Error('The plugin runtime has no list of its imports');
  const functions = {};
  const arm = /\("hiewbie", ([^)]+)\) => \{?\s*\(&\[([^\]]*)\], &\[([^\]]*)\]\)/g;
  const types = (list) => list.split(',').map((type) => type.trim().toLowerCase()).filter(Boolean);
  for (const [, names, parameters, results] of body.matchAll(arm)) {
    for (const [, name] of names.matchAll(/"([a-z_]+)"/g)) {
      functions[name] = { parameters: types(parameters), results: types(results) };
    }
  }
  const written = body.match(/\("hiewbie", /g)?.length ?? 0;
  if (written === 0 || written !== [...body.matchAll(arm)].length) throw new Error('Cannot read the types of the imports');
  return functions;
}

/** The functions that the runtime calls in a plugin. */
export function guestFunctions(sources) {
  return [...new Set(sources.flatMap((source) => [...source.matchAll(/"(hiewbie_[a-z]+)"/g)].map((match) => match[1])))];
}

/** The keys of a plugin manifest, from its parser. */
export function manifestKeys(source) {
  const start = source.indexOf('fn parse_analysis(');
  const list = /const OPTIONAL_LINES: \[&str; \d+\] = \[([^\]]+)\]/.exec(source)?.[1];
  if (start < 0 || !list) throw new Error('The core has no parser of plugin manifests');
  const required = [...source.slice(start).matchAll(/field\(&mut lines, "([a-z]+)"\)/g)].map((match) => match[1]);
  const optional = [...list.matchAll(/"([a-z-]+)"/g)].map((match) => match[1]);
  return [...new Set([...required, ...optional, 'help'])];
}

/** The letters of the report records, from the parser of a report. */
export function recordLetters(source) {
  const start = source.indexOf('text.strip_prefix("X ")');
  if (start < 0) throw new Error('The plugin runtime has no parser of a report');
  const end = source.indexOf('\n}\n', start);
  return [...new Set([...source.slice(start, end).matchAll(/"([A-Z]) "/g)].map((match) => match[1]))];
}

/** The letters of the records of a pixels view, from its parser. */
export function pixelLetters(source) {
  const start = source.indexOf('fn parse_pixel_reply(');
  if (start < 0) throw new Error('The plugin runtime has no parser of a pixels view');
  const end = source.indexOf('\n}\n', start);
  return [...source.slice(start, end).matchAll(/^\s+"([A-Z]) " =>/gm)].map((match) => match[1]);
}

/** Fails unless the notes describe exactly what the program has. */
export function compare(what, notes, found) {
  const described = Object.keys(notes);
  const missing = found.filter((name) => !described.includes(name));
  const extra = described.filter((name) => !found.includes(name));
  if (missing.length > 0) throw new Error(`${what} without a note: ${missing.join(', ')}`);
  if (extra.length > 0) throw new Error(`Notes about ${what} that the program does not have: ${extra.join(', ')}`);
}

/** Fails unless the notes have the order that a manifest must have. */
export function sameOrder(notes, found) {
  const moved = Object.keys(notes).find((key, index) => key !== found[index]);
  if (moved) throw new Error(`The note of ${moved}= is not in the order of the manifest`);
}

/** The type of a host function with the names of its parameters. */
export function signature(name, { args }, { parameters, results }) {
  if (args.length !== parameters.length) {
    throw new Error(`${name} has ${parameters.length} parameters, and its note names ${args.length}`);
  }
  const list = args.map((arg, index) => `${arg}: ${parameters[index]}`).join(', ');
  return `${name}(${list})${results.length > 0 ? ` -> ${results.join(', ')}` : ''}`;
}

/** The data of the gallery and of the reference. */
export function pluginData({ plugins, ready, notes, runtime, pixels, others, core }) {
  const functions = hostFunctions(runtime);
  const keys = manifestKeys(core);
  compare('Manifest lines', notes.manifest, keys);
  sameOrder(notes.manifest, keys);
  compare('Exports', notes.exports, guestFunctions([runtime, pixels, ...others]));
  compare('Imports', notes.imports, Object.keys(functions));
  compare('Report records', notes.records, recordLetters(runtime));
  compare('Pixels records', notes.pixels, pixelLetters(pixels));
  // An example shows a line best. The other plugins come in only where no example has it.
  const used = (list, name) => {
    const having = (entries, folder) =>
      entries.filter((entry) => entry[list].includes(name)).map(({ id }) => ({ id, path: `${folder}/${id}` }));
    const examples = having(plugins, 'examples/plugins');
    return examples.length > 0 ? examples : having(ready, 'plugins');
  };
  const text = (note) => ({ does: inline(note.does), ...(note.more && { more: note.more }) });
  return {
    groups: groups
      .map(({ id }) => ({ id, plugins: plugins.filter((entry) => entry.group === id).map((entry) => entry.id) }))
      .filter((group) => group.plugins.length > 0),
    plugins: plugins.map(({ keys, imports, exports, group, ...entry }) => entry),
    ready: ready.map(({ id, name, start, summary }) => ({ id, name, start, summary })),
    manifest: Object.entries(notes.manifest).map(([key, note]) => ({
      key,
      value: inline(note.value),
      ...text(note),
      usedBy: used('keys', key),
    })),
    exports: Object.entries(notes.exports).map(([name, note]) => ({
      name,
      signature: `${name}${note.type ?? ''}`,
      required: inline(note.required),
      ...text(note),
      usedBy: used('exports', name),
    })),
    imports: Object.entries(notes.imports).map(([name, note]) => ({
      name,
      signature: signature(name, note, functions[name]),
      needs: inline(note.needs),
      ...text(note),
      usedBy: used('imports', name),
    })),
    records: Object.values(notes.records).map((note) => ({ form: note.form, ...text(note) })),
    pixels: Object.values(notes.pixels).map((note) => ({ form: note.form, ...text(note) })),
  };
}
