// What each HEM module does, and what hiewbie has for the same work.
//
//   variants    IDs of docs/evidence/hem/corpus.json
//   desktop     a folder of docs/evidence/hem/windows-qualification
//   reference   a module, or a list, of docs/evidence/hem/windows-helper-reference.json
//   portable    an artifact of docs/evidence/hem/portable-qualified-traces.json
//   instead     HTML: a key, or a link to an example plugin

const plugin = (id) => `<a href="/plugins/gallery/#${id}">${id}</a>`;
const key = (name) => `<kbd>${name}</kbd>`;
const crypt = `${key('Alt+F3')} runs a Crypt program on the block`;
const header = `${key('F8')}, then ${key('F3')} edits the header`;

/** Samples of the module kit, without a use of their own. */
export const skipped = ['hiew-sdk-samples'];

export const moduleNotes = [
  { name: 'AddBlock, SubBlock', does: 'Add a value to each byte of a block, or subtract it', variants: ['hiew-add-block', 'hiew-sub-block'], reference: ['AddBlock', 'SubBlock'], instead: crypt },
  { name: 'BASE64', does: 'Encodes a block as Base64', variants: ['dosprog-base64'], reference: 'BASE64' },
  { name: 'BL_FILE', does: 'Writes a block to a file named with its address', variants: ['dosprog-bl-file'], instead: `${key('F2')} writes the block to a file` },
  { name: 'BL_MD5', does: 'Computes the MD5 of a block', variants: ['dosprog-bl-md5'] },
  { name: 'BLOCK', does: 'XORs, adds or subtracts over a block', variants: ['dosprog-block'], instead: crypt },
  { name: 'CalcLuator', does: 'A calculator with the language Lua', desktop: 'calcluator', instead: `${key('Alt+=')} opens the calculator, without Lua` },
  { name: 'CopyAs', does: 'Copies a block in several notations', variants: ['merces-copyas', 'svd-copyas'], instead: `${plugin('copy-as-c')}, only as a C array` },
  { name: 'CRACK', does: 'Lists the differences of two files as a patch', variants: ['dosprog-crack'], instead: `${plugin('file-diff')} lists the differences` },
  { name: 'CURSOR', does: 'Highlights the row of the cursor', variants: ['dosprog-cursor'] },
  { name: 'Detect It Easy', does: 'Runs Detect It Easy and shows its result', desktop: 'detect-it-easy', instead: plugin('file-type') },
  { name: 'DSymLoad', does: 'Loads the names of a PDB file', desktop: 'dsymload', instead: `${plugin('nm-names')} loads the output of <code>nm</code>` },
  { name: 'Elevate', does: 'Starts the program again as an administrator', desktop: 'elevate' },
  { name: 'El Torito', does: 'Shows the boot catalog of a CD image', variants: ['hiew-eltorito'], reference: 'ElTorito' },
  { name: 'Entropy Analyzer', does: 'Draws the entropy of a file', desktop: 'entropy-analyzer', instead: plugin('entropy-map') },
  { name: 'FileWalker', does: 'Walks through the parts of JPG and ZIP files', variants: ['hiew-filewalker'], reference: 'FileWalker', instead: `${plugin('zip-entries')}, for ZIP` },
  { name: 'GOTO', does: 'Goes to the parts of an MZ or PE file', variants: ['dosprog-goto'], instead: `${key('F8')} opens the header, and its keys go to the parts` },
  { name: 'HashCalc', does: 'Computes hashes and CRCs with your settings', desktop: 'hashcalc', instead: `${plugin('block-sum')}, for CRC-32 and simple sums` },
  { name: 'Hashes', does: 'Computes CRC-32, MD5, SHA-1 and SHA-256', variants: ['merces-hashes', 'svd-hashes'], instead: `${plugin('block-sum')}, for CRC-32` },
  { name: 'KBD_CYR', does: 'Types Russian and Ukrainian letters and box characters', variants: ['dosprog-kbd-cyr'], instead: `<a href="https://github.com/stokaro/hiewbie/blob/main/examples/key-maps/README.md">Key maps</a> for the same letters` },
  { name: 'KeyHelp', does: 'Sends keys that a terminal does not have', variants: ['taviso-hiewkey', 'svd-keyhelp'], instead: `${key('F1')}, then ${key('Tab')} shows the keys with ${key('Shift')}, ${key('Alt')} and ${key('Ctrl')}. ${key('F1')}, then ${key('/')} lists all commands` },
  { name: 'Kiewtai', does: 'Marks the fields of many file formats', variants: ['taviso-kiewtai'], reference: 'kiewtai' },
  { name: 'LibView', does: 'Lists the symbols of a library', variants: ['hiew-libview'], reference: 'LibView', instead: plugin('library-symbols') },
  { name: 'LoadMapEx', does: 'Loads the names of a map file', desktop: 'loadmapex', instead: `${key('F12')} in the list of names reads a map file` },
  { name: 'Locate', does: 'Writes the address of the cursor to a file', variants: ['dosprog-locate'] },
  { name: 'Map and Jump', does: 'Draws a map of the file and goes to a place in it', desktop: 'mapandjump', instead: plugin('byte-map') },
  { name: 'mbytes2csrc, MBYTES2', does: 'Copy a block as source code', variants: ['hiew-mbytes2csrc', 'dosprog-mbytes2'], instead: `${plugin('copy-as-c')}, only as a C array` },
  { name: 'MSVC Demangler', does: 'Shows decorated C++ names as declarations', desktop: 'msvc-demangler', instead: `${key('F5')} in the list of PE exports` },
  { name: 'Names PE (map)', does: 'Loads the names of a map file', desktop: 'namespemap', instead: `${key('F12')} in the list of names reads a map file` },
  { name: 'PE CheckSum Adjuster', does: 'Changes the time stamp so that the old checksum fits', variants: ['hiew-checksumadjust'], reference: 'CheckSumAdjust', instead: `${plugin('pe-checksum')} writes the correct checksum` },
  { name: 'PE Sniffer', does: 'Names the packer or the compiler', desktop: 'pe-sniffer', instead: `${plugin('file-type')}, with the program Detect It Easy` },
  { name: 'PE Verify', does: 'Checks the structure of a PE file', desktop: 'peverify' },
  { name: 'PE_ASLR, PE_Win9x', does: 'Change one flag or version of the PE header', variants: ['dosprog-pe-aslr', 'dosprog-pe-win9x'], instead: header },
  { name: 'PE_HINTS', does: 'Corrects the hints of PE imports', variants: ['dosprog-pe-hints'] },
  { name: 'PE_OVL', does: 'Works with the data after a PE image', variants: ['dosprog-pe-ovl'] },
  { name: 'PE_RWE', does: 'Changes the attributes of a PE section', variants: ['dosprog-pe-rwe'], instead: `${key('F8')}, ${key('F6')}, then ${key('F2')} changes the attributes` },
  { name: 'PE_SPLIT', does: 'Splits a PE file into its parts and joins them', variants: ['dosprog-pe-split'] },
  { name: 'PE_TAIL!, PE_TAILS', does: 'Show or correct the space after the data of a section', variants: ['dosprog-pe-tail', 'dosprog-pe-tails'] },
  { name: 'PE_TIME', does: 'Copies the link time to the file time, or back', variants: ['dosprog-pe-time'], instead: `${plugin('pe-time')}, from the link time to the file time` },
  { name: 'PeEntryPointHere', does: 'Makes the cursor the entry point of a PE file', reference: 'PeEntryPointHere', portable: 'PeEntryPointHere.hem', instead: header },
  { name: 'PInvoke Viewer', does: 'Lists the native functions that a .NET program calls', desktop: 'pinvoke-viewer' },
  { name: 'PyHiew', does: 'Runs scripts in Python', desktop: 'pyhiew' },
  { name: 'SECTOR', does: 'Writes sectors of a disk to a file', variants: ['dosprog-sector'], desktop: 'sector', instead: `${key('F9')}, then ${key('Alt+F3')} opens a disk` },
  { name: 'TempLuator', does: 'Shows a file with a template in Lua', desktop: 'templuator' },
  { name: 'VerInfoX', does: 'Shows the version resource of a program', desktop: 'verinfox' },
  { name: 'WhereComesFrom', does: 'Lists the references to an address of a PE file', desktop: 'wherecomesfrom', instead: `${key('F6')} finds a reference, and ${key('Ctrl+F6')} the next one` },
  { name: 'XorBlock', does: 'XORs a block', reference: 'XorBlock', portable: 'XorBlock.hem', instead: crypt },
];
