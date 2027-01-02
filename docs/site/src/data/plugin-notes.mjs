// The words of the plugin reference. scripts/plugins.mjs joins them with what
// the program accepts and what the example plugins use, and fails when a line,
// a function or a record has no note, or a note has nothing to describe.
//
// `more` is a page of the repository, relative to docs/.

const abi = 'adr/0008-wasm-plugin-runtime.md';
const points = 'adr/0015-extension-contribution-points.md';
const views = 'adr/0013-integrated-plugin-workflows.md';
const commands = 'commands.md';

/** The lines of a manifest with `kind=plugin`, in the order that they must have. */
export const manifest = {
  id: { value: 'lowercase letters, digits and hyphens', does: 'The identity of the plugin. One plugin with this ID can be loaded at a time.' },
  name: { value: 'up to 40 characters', does: 'The name in the list of extensions.' },
  version: { value: 'numbers with dots', does: 'Your own version of the plugin.' },
  input: { value: '`block`, `window`, `document` or `request`', does: 'What the plugin gets: the marked block of up to 64 KiB, 64 KiB from the cursor, access to the whole file, or a request of another plugin. For a larger block use `document`.' },
  provides: { value: '`name:version`', does: 'Offers a service to other plugins. Needs `input=request`.', more: `${abi}#services` },
  format: { value: '`offset:bytes` in hexadecimal, `??` for any byte', does: 'F8 opens the plugin for files with these bytes. With `pixels@1` the bytes choose the view of a file, and F8 never opens the plugin.', more: `${abi}#format-signatures` },
  contributes: { value: '`decoder@2`, `assembler@1`, `address-map@2`, `format-view@2`, `pixels@1`', does: 'Adds an instruction set, its assembler, a map of addresses, the screens of F8 or a grid of pixels. Every such line needs interface 2. All but the decoder and the assembler also need `input=document`.', more: points },
  decoder: { value: 'name and properties of the instruction set', does: 'Describes an instruction set of `contributes=decoder@1` or `decoder@2`.', more: `${points}#decoder` },
  cpu: { value: 'name of a processor', does: 'A processor that the user can choose for the instruction set.', more: `${points}#decoder` },
  machine: { value: 'machine numbers of a file format', does: 'The header of such a file selects the instruction set.', more: `${points}#decoder-version-2` },
  odd: { value: 'instruction set for odd addresses', does: 'An odd branch target continues in the other instruction set, as in Thumb.', more: `${points}#instruction-modes` },
  bundle: { value: 'slots of a bundle', does: 'Several instructions share one group of bytes, as in IA-64.', more: `${points}#bundles` },
  context: { value: 'instruction set and a number of bytes', does: 'The decoder sees this many bytes in front of the instructions, up to 1,024.', more: `${points}#bytes-in-front-of-the-window` },
  unit: { value: 'bytes of one address', does: 'Code, Goto and the raw base count addresses in units, as in words of a PIC.', more: `${points}#address-units` },
  'elf-code': { value: 'ELF header and marker bytes', does: 'Checks a manually selected decoder against the current ELF file and limits it to executable sections.', more: `${points}#explicit-elf-code-profiles` },
  'address-space': { value: 'name and size', does: 'Describes the addresses of `contributes=address-map@2`.', more: `${points}#address-map` },
  code: { value: 'instruction set of the address space', does: 'Code uses this instruction set for the mapped addresses.', more: `${points}#address-map` },
  label: { value: '1 to 3 characters', does: 'The name that the title shows in Hex while the map applies, such as `NES`.', more: `${points}#address-map` },
  reads: { value: '`names`, `image` or `view`', does: 'Gives the plugin your names and comments, the sections and addresses of the file, or the size of its view.', more: `${abi}#names` },
  storage: { value: '`private`', does: 'Keeps up to 64 KiB between runs, for settings.', more: `${abi}#private-data` },
  output: { value: '`text` or `bytes`', does: 'The plugin makes up to 16 MiB that the user can save.', more: `${abi}#derived-output` },
  run: { value: '`long`', does: 'A run may take ten minutes instead of ten seconds and must report its progress.', more: `${abi}#long-runs` },
  uses: { value: '`name:version`', does: 'Needs the service of another plugin.', more: `${abi}#services` },
  argument: { value: '`id:kind:label:default`', does: 'Asks for a value before the run. Kinds: `text`, `hex`, `number`, `choice`, `file` and `large-file`. Up to four lines.', more: `${commands}#values-for-a-module` },
  config: { value: 'the argument that is this file', does: 'The user gives a file that describes the instruction set.', more: `${points}#configured-decoders` },
  http: { value: 'address of a server', does: 'The plugin may ask to send requests to this server. The user decides about each one.', more: `${abi}#requests` },
  link: { value: 'address of a server', does: 'A row can open a page of this server in the web browser, after a question.', more: `${abi}#row-commands` },
  program: { value: 'a command', does: 'The plugin may ask to run this command. The user decides. Not in the browser.', more: `${abi}#programs` },
  key: { value: '`key:label:description`', does: 'A function key of the results: F5, F6, F7 or F9, also with Shift, Ctrl or Alt.', more: `${abi}#function-keys-of-a-view` },
  asks: { value: '`key:argument`', does: 'The function key first asks for this value.', more: `${abi}#function-keys-of-a-view` },
  command: { value: '`id:arguments:name:description`', does: 'A command in the list of commands, `extension.PLUGIN.ID`. A `-` in place of the arguments means none.', more: `${views}#identity-and-declarations` },
  placement: { value: '`id:index,main,context`', does: 'Where the command is: the list of commands, and the Tools and context menus of the browser.', more: `${views}#identity-and-declarations` },
  applies: { value: '`id:conditions`', does: 'When the command is available, for example `document,block`.', more: `${views}#identity-and-declarations` },
  shortcut: { value: '`id:key`', does: 'Suggests a key for the command. Keys of the editor and of the user come first.', more: `${views}#identity-and-declarations` },
  view: { value: '`id:command:name:type`', does: 'A view that stays open beside the file: `list`, `structure`, `map` or `pixels`. Needs interface 2.', more: `${views}#resident-view-model` },
  subscribe: { value: '`view:events`', does: 'Which changes redraw the view: the cursor, the block, the bytes, the mode, the focus or the size.', more: `${views}#identity-and-declarations` },
  writes: { value: '`modified-time`', does: 'A row can offer to set the time of the file, after a question.', more: `${abi}#row-commands` },
  capability: { value: '`edit` or `resize`', does: 'The plugin proposes changed bytes, or ranges with a new length. The user reviews them.', more: `${commands}#edit-extensions` },
  help: { value: 'a line of text', does: 'F1 shows these lines. Up to 24, with 62 characters each. They come last.', more: `${abi}#help-text` },
};

/** The functions that a plugin exports. The host calls them. */
export const exports = {
  hiewbie_abi: { type: '() -> i32', does: 'Returns the version of the interface, 1 or 2.', required: 'always' },
  hiewbie_input: { type: '(len: i32) -> i32', does: 'Returns the address where the host writes `len` bytes of the input.', required: 'unless `input=document`, and always for `contributes=decoder` and `contributes=format-view`' },
  hiewbie_analyze: { type: '(len: i32) -> i32', does: 'Does the work and returns the length of the report.', required: 'always' },
  hiewbie_output: { type: '() -> i32', does: 'Returns the address of the report.', required: 'always' },
  hiewbie_event: { type: '(row: i32, key: i32) -> i32', does: 'Gets a key that the user pressed on a row and returns the length of the new report.', required: 'for `key=` and `format-view@2`' },
  hiewbie_update: { type: '(events: i32) -> i32', does: 'Draws a view that stays open again after a change.', required: 'for `view=`' },
  hiewbie_decode: { does: 'Decodes the instructions of a window of bytes.', required: 'for `contributes=decoder`', more: `${points}#decoder` },
  hiewbie_describe: { does: 'Describes one decoded instruction for the wide Inspector.', required: 'optional with `decoder@2`', more: `${points}#instruction-descriptions` },
  hiewbie_profile: { does: 'Chooses the processor from the header of the file.', required: 'optional, for `decoder@2`', more: `${points}#decoder-version-2` },
  hiewbie_configure: { does: 'Checks the file that describes the instruction set and keeps its short form.', required: 'for a `config=` line', more: `${points}#configured-decoders` },
  hiewbie_assemble: { does: 'Turns one typed instruction into bytes.', required: 'for `contributes=assembler@1`', more: `${points}#assembler` },
  hiewbie_map: { does: 'Returns the ranges, banks and vectors of the address space.', required: 'for `contributes=address-map`', more: `${points}#address-map` },
  hiewbie_screen: { does: 'Returns the first screen of F8.', required: 'for `contributes=format-view`', more: `${points}#format-view` },
};

/** The functions that a plugin imports from the module `hiewbie`, by the line that allows them. */
export const imports = {
  document_len: { args: [], does: 'The length of the file.', needs: '`input=document`' },
  cursor: { args: [], does: 'The offset of the cursor when the run started.', needs: '`input=document`' },
  read: { args: ['offset', 'to', 'len'], does: 'Copies up to 64 KiB of the file to `to` and returns how many bytes.', needs: '`input=document`' },
  names: { args: ['from', 'to', 'len'], does: 'Copies a part of the list of names and comments, starting at its byte `from`, and returns the length of the whole list.', needs: '`reads=names`' },
  image: { args: ['from', 'to', 'len'], does: 'Copies a part of the description of the open file and its sections, starting at its byte `from`, and returns the length of the whole text.', needs: '`reads=image`' },
  view_columns: { args: [], does: 'The characters of a row that fit the view.', needs: '`reads=view`' },
  view_rows: { args: [], does: 'The rows that fit the view.', needs: '`reads=view`' },
  view_column: { args: [], does: 'The selected column.', needs: '`reads=view`' },
  load: { args: ['to', 'len'], does: 'Copies the kept data and returns its length.', needs: '`storage=private`' },
  store: { args: ['from', 'len'], does: 'Replaces the kept data.', needs: '`storage=private`' },
  emit: { args: ['from', 'len'], does: 'Adds bytes to the output.', needs: '`output=`' },
  argument: { args: ['index', 'to', 'len'], does: 'Copies a value that the user entered, and returns its length.', needs: '`argument=`' },
  read_argument: { args: ['index', 'offset', 'to', 'len'], does: 'Copies a part of a large file that the user named.', needs: '`argument=` with `large-file`' },
  progress: { args: ['from', 'len'], does: 'Shows how far a long run is.', needs: '`run=long`' },
  show: { args: ['from', 'len'], does: 'Shows an early report during a long run.', needs: '`run=long`' },
  call: { args: ['service', 'from', 'len'], does: 'Sends a request of up to 64 KiB to a service and returns the length of the reply.', needs: '`uses=`' },
  reply: { args: ['to', 'len'], does: 'Copies the last reply, which has up to 64 KiB, and returns its length.', needs: '`uses=`' },
  request: { args: ['from', 'len'], does: 'Sends an HTTP request and returns its status, or a negative number.', needs: '`http=`' },
  response: { args: ['to', 'len'], does: 'Copies the next bytes of the answer or of the output of a program.', needs: '`http=` or `program=`' },
  execute: { args: ['program', 'from', 'len'], does: 'Runs a command of the manifest and returns its exit status, or a negative number.', needs: '`program=`' },
  replace: { args: ['offset', 'removed', 'from', 'len'], does: 'Proposes other bytes in place of a range.', needs: '`capability=resize`' },
  invocation: { args: ['to', 'len'], does: 'Copies the ID of the command or view that started the run.', needs: 'interface 2' },
  context: { args: ['kind'], does: 'Reads one number about the editor: the cursor, the block, the mode or the size of the view.', needs: 'interface 2' },
};

/** The lines of a report. */
export const records = {
  M: { form: 'M text', does: 'The message of the report. At most one.' },
  F: { form: 'F offset length label', does: 'A finding: a range of bytes with a label. F3 can mark it in the views.' },
  N: { form: 'N offset length name', does: 'A finding whose text is a name for its first byte. F4 can keep it.' },
  K: { form: 'K color', does: 'Gives the finding before it a color: `yellow`, `cyan`, `green` or `magenta`.' },
  V: { form: 'V text', does: 'A row of the view of the plugin.' },
  G: { form: 'G offset length text', does: 'A row that goes to a range.' },
  C: { form: 'C offset length command text', does: 'A row that runs a command of the editor on a range. `C - -` runs it without one.', more: `${abi}#row-commands` },
  S: { form: 'S column length style', does: 'Gives a part of the row before it a style: `heading`, `dim`, `good`, `warning` or `error`.' },
  L: { form: 'L column length offset length', does: 'Gives a part of the row before it a range of its own.' },
  D: { form: 'D path type value', does: 'Says which field of a parser the row before it shows. The view then finds the field at the cursor.', more: `${abi}#parsed-fields` },
  U: { form: 'U key reason', does: 'Dims a function key of the plugin and says why.' },
  X: { form: 'X reason', does: 'The whole report: why the plugin has no answer for this input.' },
};

/** The lines that a pixels view answers with, in place of a report. */
export const pixels = {
  Q: { form: 'Q index rrggbb', does: 'A color of the palette, with an index from 0 to F.' },
  Y: { form: 'Y row cells', does: 'A row of up to 256 cells, with one hexadecimal digit for each cell. The rows come in order from 0.' },
  Z: { form: 'Z x y width height offset length', does: 'The bytes behind a rectangle of cells.' },
  E: { form: 'E offset bytes', does: 'Bytes to write, in hexadecimal. Only in the reply to a key, and with `capability=edit`.' },
  M: { form: 'M text', does: 'The message below the grid. At most one.' },
};
