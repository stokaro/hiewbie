import assert from 'node:assert/strict';
import { readdir, readFile } from 'node:fs/promises';
import { test } from 'node:test';

const source = new URL('../src/', import.meta.url);
const tours = JSON.parse(await readFile(new URL('data/tours.json', source), 'utf8'));

async function pages() {
  const root = new URL('content/docs/', source);
  const names = (await readdir(root, { recursive: true })).filter((name) => name.endsWith('.mdx'));
  return Promise.all(names.map(async (name) => ({ name, text: await readFile(new URL(name, root), 'utf8') })));
}

test('a page shows every step of a tour, in the order of the keys', async () => {
  const all = await pages();
  for (const [tour, { steps }] of Object.entries(tours)) {
    const shown = all
      .map(({ name, text }) => ({
        name,
        steps: [...text.matchAll(/<Step tour="([^"]+)" at="([^"]+)"/g)].filter((match) => match[1] === tour).map((match) => match[2]),
      }))
      .filter((page) => page.steps.length > 0);
    assert.equal(shown.length, 1, `${tour} is on ${shown.length} pages`);
    assert.deepEqual(shown[0].steps, steps.map((step) => step.id), `${tour} on ${shown[0].name}`);
  }
});

test('each figure names a stored screen and says what it shows', async () => {
  const screens = new Set((await readdir(new URL('data/screens/', source))).map((name) => name.replace('.json', '')));
  for (const { name, text } of await pages()) {
    for (const [, tour, step, rest] of text.matchAll(/<Step tour="([^"]+)" at="([^"]+)"([^>]*)>/g)) {
      const label = /label="([^"]+)"/.exec(rest)?.[1];
      if (label) assert.ok(screens.has(`${tour}-${step}`), `${name}: there is no screen ${tour}-${step}`);
    }
    for (const [tag] of text.matchAll(/<Screen [^>]*>/g)) {
      const screen = /name="([^"]+)"/.exec(tag)?.[1];
      assert.ok(screens.has(screen), `${name}: there is no screen ${screen}`);
      assert.match(tag, /label="[^"]+"/, `${name}: ${screen} has no label`);
    }
  }
});

test('no stored screen names a folder of the computer that made it', async () => {
  const root = new URL('data/screens/', source);
  for (const name of await readdir(root)) {
    assert.doesNotMatch(await readFile(new URL(name, root), 'utf8'), /\/(private|var|tmp|home|Users)\//, name);
  }
});
