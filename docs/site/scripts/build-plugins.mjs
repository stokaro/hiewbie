// Writes src/data/plugins.json, the data of the plugin gallery and reference.
//
//   node scripts/build-plugins.mjs           write the file
//   node scripts/build-plugins.mjs --check   fail when the file is out of date

import { readdir, readFile, stat, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import * as notes from '../src/data/plugin-notes.mjs';
import { plugin, pluginData, readyPlugin } from './plugins.mjs';

const root = new URL('../../../', import.meta.url);
const output = new URL('../src/data/plugins.json', import.meta.url);
const read = (path) => readFile(new URL(path, root), 'utf8');

const inventory = JSON.parse(await read('examples/plugins/inventory.json'));
const plugins = await Promise.all(
  inventory.plugins.map(async (entry) => {
    const folder = `examples/plugins/${entry.id}`;
    const recording = entry.recordings.find((path) => path.endsWith('.gif'));
    return plugin(entry, {
      manifest: await read(`${folder}/${entry.id}.manifest`),
      readme: await read(entry.readme),
      bytes: await readFile(new URL(`${folder}/${entry.id}.hxe`, root)),
      recordingBytes: (await stat(new URL(recording, root))).size,
    });
  }),
);
// A folder without a manifest has code that several plugins share.
const names = await readdir(new URL('plugins/', root), { recursive: true });
const ids = names.filter((name) => /^([^/\\]+)[/\\]\1\.manifest$/.test(name)).map((name) => name.split(/[/\\]/)[0]);
const ready = await Promise.all(
  ids.sort().map(async (id) =>
    readyPlugin(id, {
      manifest: await read(`plugins/${id}/${id}.manifest`),
      readme: await read(`plugins/${id}/README.md`),
      bytes: await readFile(new URL(`plugins/${id}/${id}.hxe`, root)),
    }),
  ),
);
const runtime = 'crates/hiewbie-plugin/src/';
const modules = (await readdir(new URL(runtime, root))).filter(
  (name) => name.endsWith('.rs') && !['lib.rs', 'pixels.rs', 'tests.rs'].includes(name),
);
const data = pluginData({
  plugins,
  ready,
  notes,
  runtime: await read(`${runtime}lib.rs`),
  pixels: await read(`${runtime}pixels.rs`),
  others: await Promise.all(modules.sort().map((name) => read(runtime + name))),
  core: await read('crates/hiewbie-core/src/extensions.rs'),
});
const text = `${JSON.stringify(data, null, 1)}\n`;

if (process.argv.includes('--check')) {
  const current = await readFile(output, 'utf8').catch(() => '');
  if (current !== text) {
    console.error('src/data/plugins.json does not match the example plugins and the interface. Run: npm run plugins');
    process.exit(1);
  }
  console.log(`${data.plugins.length} plugins and ${data.imports.length} host functions match the sources.`);
} else {
  await writeFile(output, text);
  console.log(`Wrote ${fileURLToPath(output)}: ${data.plugins.length} plugins.`);
}
