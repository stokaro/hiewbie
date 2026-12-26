// Writes the sample ELF of the web editor. The terminal screens of the site
// show this file, so a reader can open the same one with Explore a sample.
//
//   node scripts/sample.mjs <directory>

import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

/** Runs the one function of web/shell.mjs that needs no browser. */
export async function sampleFile() {
  const source = await readFile(new URL('../../../web/shell.mjs', import.meta.url), 'utf8');
  const start = source.indexOf('export function createSampleFile()');
  const end = source.indexOf('\n}\n', start);
  if (start < 0 || end < 0) throw new Error('web/shell.mjs has no createSampleFile()');
  const module = await import(`data:text/javascript,${encodeURIComponent(source.slice(start, end + 2))}`);
  const file = module.createSampleFile();
  return { name: file.name, bytes: Buffer.from(await file.arrayBuffer()) };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const directory = process.argv[2];
  if (!directory) throw new Error('usage: node scripts/sample.mjs <directory>');
  const { name, bytes } = await sampleFile();
  await writeFile(join(directory, name), bytes);
  console.log(join(directory, name));
}
