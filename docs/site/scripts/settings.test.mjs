import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';
import { settingGroups } from '../src/data/settings-notes.mjs';
import { fields, joined } from './settings.mjs';

const written = JSON.stringify({
  version: 1,
  active: 'classic',
  spill: { bytes: 8 },
  profiles: { classic: { theme: 'classic', layout: { bar: 'left' }, limits: {}, aliases: [] } },
});
const note = (field, more = {}) => ({ field, values: '', does: '', ...more });
const notes = (...more) => [{ fields: [note('theme'), note('layout.bar'), note('limits'), note('aliases'), note('spill.bytes'), ...more] }];

test('a field of the written file has its note and its first value', () => {
  const [group] = joined(written, notes(note('layout.size', { optional: '' }), note('tab', { optional: '8' })));
  assert.deepEqual(
    group.fields.map(({ field, first }) => [field, first]),
    [
      ['theme', '"classic"'], ['layout.bar', '"left"'], ['limits', '{}'], ['aliases', '[]'], ['spill.bytes', '8'],
      ['layout.size', ''], ['tab', '8'],
    ],
  );
  assert.deepEqual(group.fields.filter((field) => !field.written).map(({ field }) => field), ['layout.size', 'tab']);
});

test('the notes and the written file must match', () => {
  assert.throws(() => joined(written, [{ fields: [note('theme')] }]), /without a note: layout\.bar, limits, aliases, spill\.bytes/);
  assert.throws(() => joined(written, notes(note('gone'))), /does not write: gone/);
  assert.throws(() => joined(written, notes(note('theme'))), /two notes: theme/);
});

test('the example profile uses fields that the page explains', async () => {
  const example = JSON.parse(await readFile(new URL('../../../examples/settings/reading.json', import.meta.url), 'utf8'));
  const known = settingGroups.flatMap((group) => group.fields.map(({ field }) => field));
  for (const [field] of fields(example.profiles[example.active])) assert.ok(known.includes(field), `${field} has no note`);
});
