// The facts of the pages for HIEW users. They come from the repository while
// the site is built, so a page cannot name a decision, a setting or a tested
// module that the repository does not have.
//
//   docs/ux-deviations.md                               decisions of the owner
//   docs/evidence/hiew-8.63-settings-inventory.json     names of hiew8.ini
//   docs/evidence/hem/                                  runs of HEM modules
//
// src/data/hiew.mjs reads these files.

/** The compared version, and the decision about each ID of the register. */
export function decisions(register) {
  const baseline = register.match(/^\[(HIEW [\d.]+)\]\([^)]+\) is the baseline\./m);
  if (!baseline) throw new Error('docs/ux-deviations.md does not name its baseline');
  const parts = register.split(/^#{2,3} ([A-Z][A-Z0-9]*-[A-Z0-9-]+)$/m);
  const found = new Map();
  for (let index = 1; index < parts.length; index += 2) {
    const id = parts[index];
    if (found.has(id)) throw new Error(`docs/ux-deviations.md has ${id} twice`);
    const status = parts[index + 1].match(/\*\*([^*]+)\*\*/)?.[1].replace(/\s+/g, ' ') ?? 'without a decision';
    found.set(id, { status, approved: /^(Approved|Accepted|Decided)\b/.test(status) });
  }
  return { version: baseline[1], found };
}

/** The IDs of a list such as "H01-04 FK-59", all of them approved. */
export function approved({ found }, list) {
  return list.split(/\s+/).map((id) => {
    const decision = found.get(id);
    if (!decision) throw new Error(`docs/ux-deviations.md has no decision ${id}`);
    if (!decision.approved) throw new Error(`${id} is not approved: ${decision.status}`);
    return id;
  });
}

/** Each name of the inventory with its note. A name without a note is an error, and a note without a name. */
export function settings(inventory, notes) {
  const result = {};
  for (const [kind, { keys }] of Object.entries(inventory.dispositions)) {
    const groups = notes[kind];
    if (!groups) throw new Error(`No notes for the settings of the kind ${kind}`);
    const known = groups.flatMap((group) => group.keys);
    const missing = keys.filter((key) => !known.includes(key));
    const unknown = groups.filter((group) => !group.extra).flatMap((group) => group.keys).filter((key) => !keys.includes(key));
    if (missing.length) throw new Error(`Settings without a note: ${missing.join(', ')}`);
    if (unknown.length) throw new Error(`Notes for settings that the inventory does not have: ${unknown.join(', ')}`);
    if (new Set(known).size !== known.length) throw new Error(`A setting of the kind ${kind} has two notes`);
    result[kind] = groups;
  }
  return result;
}

const PASSED = 'passed';
const EXCLUDED = 'excluded';

/**
 * Whether a run of the Windows helper recorded what the module did: changed bytes, names, a place to go to, or a check
 * of its own. A run that has only a message or a menu does not show the result.
 */
function hasOutcome({ exit_code, copy, checks, report }) {
  if (checks) return Object.values(checks).every(Boolean);
  if (exit_code !== 0) return false;
  return Boolean(copy ?? report?.set_offset ?? report?.labels?.length ?? report?.file_changed);
}

/**
 * What the recorded runs of each module show for Windows and for macOS.
 *
 * @param runs corpus: the results by backend; desktop: the results on a Windows desktop by folder;
 *   helper: the runs of the Windows helper; traces: the runs of the interpreter
 */
export function modules(notes, skipped, { corpus, desktop, helper, traces }) {
  const reference = Map.groupBy(helper.scenarios, (scenario) => scenario.module);
  const portable = new Set(Object.values(traces.profiles).flatMap((profile) => profile.artifacts.map(({ name }) => name)));
  const variants = Object.values(corpus)[0].variants.map((variant) => variant.id);
  const used = new Set(notes.flatMap((note) => note.variants ?? []));
  const unused = variants.filter((id) => !used.has(id) && !skipped.includes(id));
  const missing = [...used].filter((id) => !variants.includes(id));
  if (unused.length) throw new Error(`HEM modules without a note: ${unused.join(', ')}`);
  if (missing.length) throw new Error(`Notes for modules that the corpus does not have: ${missing.join(', ')}`);
  const shown = new Set(notes.map((note) => note.desktop).filter(Boolean));
  const absent = Object.keys(desktop).filter((name) => !shown.has(name));
  if (absent.length) throw new Error(`Windows runs without a note: ${absent.join(', ')}`);

  const status = (backend, id) => corpus[backend].variants.find((variant) => variant.id === id)?.status;
  // A row can name several modules. It is tested when each of them passed.
  const passed = (backend, { variants: ids = [] }) => ids.length > 0 && ids.every((id) => status(backend, id) === PASSED);
  const excluded = (backend, { variants: ids = [] }) => ids.length > 0 && ids.every((id) => status(backend, id) === EXCLUDED);
  return notes.map((note) => {
    const references = [note.reference ?? []].flat();
    if (note.desktop && !desktop[note.desktop]) throw new Error(`No Windows run of ${note.desktop}`);
    for (const name of references) if (!reference.has(name)) throw new Error(`No reference run of ${name}`);
    if (note.portable && !portable.has(note.portable)) throw new Error(`No portable run of ${note.portable}`);
    const windows =
      passed('windows', note) ||
      (references.length > 0 && references.every((name) => reference.get(name).some(hasOutcome))) ||
      (note.desktop && desktop[note.desktop].scenarios.every((scenario) => scenario.status === PASSED));
    return {
      ...note,
      windows: windows ? 'Tested' : 'No test',
      macos: passed('macos', note) || note.portable ? 'Tested' : excluded('macos', note) ? 'Not supported' : 'No test',
    };
  });
}
