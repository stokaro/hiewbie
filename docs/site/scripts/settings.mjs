// Joins the fields of settings.json with their notes.
//
// The fields and their first values come from the file that the program writes
// (src/data/sessions.json, the session `settings-written`), so the page cannot
// name a field that the program does not have, or leave one out.

const isObject = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);

/** Every field of a value as [path, value]. An empty object is a field. */
export function fields(value, path = '') {
  return Object.entries(value).flatMap(([name, inner]) => {
    const here = path ? `${path}.${name}` : name;
    return isObject(inner) && Object.keys(inner).length ? fields(inner, here) : [[here, inner]];
  });
}

/** The value of a field as the page shows it. */
export function shown(value) {
  return isObject(value) ? '{}' : JSON.stringify(value);
}

/**
 * The groups of notes, each field with its first value. The file that the program writes leaves out the fields whose note
 * has `optional`, which is their first value, or an empty text when they have none.
 */
export function joined(written, groups) {
  const { version, active, profiles, ...common } = JSON.parse(written);
  if (version !== 1 || !profiles[active]) throw new Error('The written settings have another form');
  const found = new Map([...fields(profiles[active]), ...fields(common)]);
  const notes = groups.flatMap((group) => group.fields);
  const names = notes.map((note) => note.field);
  const twice = names.filter((name, index) => names.indexOf(name) !== index);
  const missing = [...found.keys()].filter((name) => !names.includes(name));
  const gone = notes.filter((note) => note.optional === undefined && !found.has(note.field)).map((note) => note.field);
  if (twice.length) throw new Error(`Settings with two notes: ${twice.join(', ')}`);
  if (missing.length) throw new Error(`Settings without a note: ${missing.join(', ')}`);
  if (gone.length) throw new Error(`Notes for settings that the program does not write: ${gone.join(', ')}`);
  return groups.map((group) => ({
    ...group,
    fields: group.fields.map((note) => ({ ...note, written: found.has(note.field),
      first: found.has(note.field) ? shown(found.get(note.field)) : note.optional })),
  }));
}
