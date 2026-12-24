// The files behind the pages for HIEW users (scripts/hiew.mjs).
import register from '../../../ux-deviations.md?raw';
import inventory from '../../../evidence/hiew-8.63-settings-inventory.json';
import macosArm64 from '../../../evidence/hem/corpus-results/macos-arm64.json';
import windowsX64 from '../../../evidence/hem/corpus-results/windows-x64-hyperv.json';
import helper from '../../../evidence/hem/windows-helper-reference.json';
import traces from '../../../evidence/hem/portable-qualified-traces.json';
import * as facts from '../../scripts/hiew.mjs';
import { moduleNotes, skipped } from './hem-notes.mjs';
import { settingNotes } from './hiew-settings-notes.mjs';

const results = import.meta.glob('../../../evidence/hem/windows-qualification/*/result.json', { eager: true, import: 'default' });
const desktop = Object.fromEntries(Object.entries(results).map(([path, result]) => [path.split('/').at(-2), result]));
const corpus = { macos: macosArm64, windows: windowsX64 };

export const decisions = facts.decisions(register);
export const settings = facts.settings(inventory, settingNotes);
export const modules = facts.modules(moduleNotes, skipped, { corpus, desktop, helper, traces });
