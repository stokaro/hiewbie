// The fields of settings.json. scripts/settings.mjs joins them with the file
// that `hiewbie --write-config` writes, so a new field without a note, or a
// note for a field that is gone, stops the build.
//
//   field    the path of the field; <name> stands for any name
//   values   what it accepts, HTML
//   does     what it changes, HTML
//   optional `--write-config` leaves the field out while it has this value, or no value where the text is empty

const key = (name) => `<kbd>${name}</kbd>`;
const code = (name) => `<code>${name}</code>`;
const codes = (...names) => names.map(code).join(', ');
const yes = 'true or false';
const shape = `1 to 100, ${codes('underline', 'bar', 'block')}`;

export const settingGroups = [
  {
    id: 'start',
    title: 'Opening a file',
    fields: [
      { field: 'startup', values: `${codes('text', 'hex', 'code')} or null`, does: 'The first view of a file. With null it is Text' },
      {
        field: 'raw_decoder',
        values: codes('auto', 'x86-16', 'x86-32', 'x86-64', 'arm', 'thumb', 'aarch64'),
        does: 'The processor of a file that no header describes',
      },
      { field: 'raw_code_detection', values: yes, does: 'Looks for ARM code in such a file before it takes <code>raw_decoder</code>' },
      { field: 'arm_code_detection', values: yes, does: 'Uses the rule of HIEW 8.63 for ARM code, which reads only the first bytes' },
      { field: 'remember_position', values: yes, does: 'Opens a file at the place and in the view where you left it' },
      { field: 'autoload_names', values: codes('ask', 'always', 'never'), does: 'Imports the names of HIEW from <code>FILE.names</code>' },
      { field: 'autoload_map', values: codes('ask', 'always', 'never'), does: 'Imports the names of the linker from <code>FILE.map</code> beside a PE file' },
      { field: 'autoload_ordinals', values: yes, does: 'Reads the names of functions that a PE file imports by number' },
      {
        field: 'confirm_longer_instruction',
        values: yes,
        does: 'Asks before an instruction that is longer than the old one overwrites the bytes after it',
      },
      { field: 'archives', values: codes('ask', 'list', 'bytes'), does: 'Opening an archive asks what to open, shows its files, or shows its bytes' },
      { field: 'restore_mtime', values: yes, does: `${key('Esc')} gives a saved file its old time back. ${key('F10')} keeps the new one` },
      { field: 'save_edit_undo', values: yes, optional: 'false', does: `Keeps the bytes that ${key('F9')} replaces, so that ${key('F3')} in a later edit gives them back` },
      { field: 'alert_sound', values: yes, optional: 'false', does: `Rings the bell of the terminal when a red window opens. ${key('Alt+B')} switches it until the program ends` },
    ],
  },
  {
    id: 'look',
    title: 'How it looks',
    fields: [
      { field: 'theme', values: codes('classic', 'high-contrast', 'monochrome', 'forest'), does: 'The colors' },
      { field: 'layout.wide', values: yes, does: 'Up to 32 bytes in a row of Hex. With false, up to 16 as in HIEW' },
      { field: 'layout.inspector', values: yes, does: 'Show the Inspector in wide Hex and Decode when space permits' },
      { field: 'layout.instruction_descriptions', values: yes, does: 'Explain supported Decode instructions in the Inspector, including those from portable decoders' },
      { field: 'layout.hex_line_width', values: '1 to 64', optional: '', does: 'Always this number of bytes in a row, where it fits' },
      { field: 'layout.bar', values: codes('left', 'right', 'percent'), does: 'Where the position in the file is shown' },
      { field: 'code_colors.number', values: '0 to 255', does: 'The color of numbers in the code, as an attribute of a DOS screen' },
      { field: 'code_colors.memory', values: '0 to 255', does: 'The color of addresses in brackets' },
      { field: 'code_colors.name', values: '0 to 255', does: 'The color of names' },
      { field: 'code_colors.comment', values: '0 to 255', optional: '', does: 'The color of comments' },
      { field: 'naked_operands', values: yes, does: `The code starts without names and comments, as after ${key('Alt+F11')}` },
    ],
  },
  {
    id: 'text',
    title: 'Text',
    fields: [
      { field: 'text.encoding', values: `${code('auto')} or a name from ${code('hiewbie --encodings')}`, does: 'The encoding of Text' },
      { field: 'text.newline', values: codes('auto', 'crlf', 'cr', 'lf', 'null'), does: 'What ends a line' },
      { field: 'text.wrap', values: 'true, false or null', does: 'Breaks long lines at the edge of the window. With null the file decides' },
      { field: 'text.tabs', values: 'true, false or null', does: 'Shows a tab as spaces. With null the file decides' },
      { field: 'text.tab_size', values: '1 to 32', optional: '8', does: 'Columns between two tab stops' },
      { field: 'text.xlt_code_page', values: 'a number or null', does: 'The code page of the characters that a table of HIEW (<code>.xlt</code>) gives' },
    ],
  },
  {
    id: 'keys',
    title: 'Keys and fields',
    fields: [
      { field: 'later_keys', values: yes, optional: 'false', does: 'Uses the keys that HIEW 8.79 to 8.89 changed in Hex and for the ruler' },
      { field: 'jump_table', values: '1 to 36 letters and digits', does: 'The first key comes back from a jump. The others are the keys of the jumps on the screen' },
      { field: 'aliases', values: 'a list', does: 'Commands for keys that you choose, see <a href="#your-own-keys">Your own keys</a>' },
      { field: 'mouse', values: yes, does: 'The mouse' },
      { field: 'kbd_flush', values: yes, does: 'Drops the keys that you pressed while the program was busy' },
      { field: 'line_edit_mode', values: codes('overwrite', 'insert'), does: 'What typing does in a field with text' },
      { field: 'cursor.overwrite', values: shape, does: 'The cursor of a field that overwrites' },
      { field: 'cursor.insert', values: shape, does: 'The cursor of a field that inserts, and of a Hex edit that inserts' },
      { field: 'cursor.edit', values: shape, does: 'The cursor in the bytes of the file' },
      { field: 'cursor.keep', values: codes('never', 'windows-terminal', 'always'), does: 'Where the cursor keeps the shape that your terminal gives it' },
    ],
  },
  {
    id: 'modules',
    title: 'HEM modules',
    fields: [
      { field: 'hem_directory', values: 'a folder or null', does: `The folder that ${key('F11')} lists. With null it is <code>Hem</code> beside the program` },
      { field: 'hem.portable.module_bytes', values: 'bytes or null', does: 'The largest module that the interpreter on macOS, Linux and FreeBSD accepts' },
      { field: 'hem.portable.total_module_bytes', values: 'bytes or null', does: 'The same for a module and the modules that it calls' },
      { field: 'hem.portable.module_count', values: '1 to 64 or null', does: 'How many modules run together' },
      { field: 'hem.portable.memory_bytes', values: 'bytes or null', does: 'The memory of the interpreted program' },
      { field: 'hem.portable.address_space_bytes', values: 'bytes', optional: '1073741824', does: 'The highest address of the interpreted program' },
      { field: 'hem.portable.overrides', values: 'SHA-256 and limits', does: 'Other limits for one module' },
    ],
  },
  {
    id: 'safety',
    title: 'Unsaved changes',
    fields: [
      { field: 'spill.journal', values: yes, does: 'Keeps a private draft of an edit, which survives a crash. A draft takes up to 2 GiB. <code>false</code> turns it off' },
      { field: 'spill.bytes', values: '4194304 to 2147483648', does: 'How much disk space the unsaved changes of one file may take. The draft of <code>spill.journal</code> comes on top' },
      { field: 'spill.segments', values: '32 to 131072', does: 'How many separate changes one file may have' },
    ],
  },
];
