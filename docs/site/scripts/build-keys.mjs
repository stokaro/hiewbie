// Writes src/data/keys.json from the key inventories of the repository.
//
//   node scripts/build-keys.mjs           write the file
//   node scripts/build-keys.mjs --check   fail when the file is out of date

import { readFile, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { notes } from '../src/data/key-notes.mjs';
import { commonKeys, documentKeys, layers, otherKeys, views, windowKeys } from './inventory.mjs';

const root = new URL('../../../', import.meta.url);
const output = new URL('../src/data/keys.json', import.meta.url);
const read = (path) => readFile(new URL(path, root), 'utf8');

const functions = await read('docs/reference/native-document-functions.md');
const data = {
  views: views.map(({ id, name, editing }) => ({ id, name, editing })),
  layers,
  keys: documentKeys(functions, notes),
  windows: windowKeys(await read('docs/reference/native-dialog-functions.md')),
  common: commonKeys(functions),
  other: otherKeys(await read('README.md'), functions),
};
const text = `${JSON.stringify(data, null, 1)}\n`;

if (process.argv.includes('--check')) {
  const current = await readFile(output, 'utf8').catch(() => '');
  if (current !== text) {
    console.error('src/data/keys.json does not match the key inventories. Run: npm run keys');
    process.exit(1);
  }
  console.log(`${data.keys.length} keys and ${data.windows.length} windows match the inventories.`);
} else {
  await writeFile(output, text);
  console.log(`Wrote ${fileURLToPath(output)}: ${data.keys.length} keys, ${data.windows.length} windows.`);
}
