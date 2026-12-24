// The explanations of the key lookup, one per action.
//
// The slots, labels, commands and reasons come from the inventories that the
// program's tests write (scripts/build-keys.mjs). This file adds what those
// tables do not say: the effect, an example, and other words for the action.
// The build fails when an action has no note or a note has no action.
//
// The name of a note is the footer label. Two actions with one label are told
// apart by the text after the colon, which is part of the command's arguments.
//
//   effect   what changes on the screen or in the file
//   example  a small case with its result
//   words    other words a reader may search for
//   see      notes of related keys

export const notes = {
  Help: {
    effect:
      'Opens Help for the current view, edit state or window. Select a row and press Space to run its command.',
    example: 'In Help, press Tab for the list of the Shift, Ctrl and Alt keys.',
    words: ['manual', 'shortcuts', 'key list'],
  },
  Unwrap: {
    effect:
      'Switches line wrapping. With wrapping off, a long line leaves the screen on the right and the arrow keys scroll it.',
    example: 'The label shows the next state: Unwrap while lines wrap, Wrap while they do not.',
    words: ['wrap', 'long lines', 'line wrapping'],
  },
  PutBlk: {
    effect:
      'Writes the marked bytes to a file. Enter the file name, the offset in that file and a character table.',
    example:
      'Press * on the first byte and * on the last one, then F2. Leave the offset empty and keep As Is to get exactly the marked bytes.',
    words: ['export block', 'write block', 'save selection', 'copy bytes to a file', 'extract'],
    see: ['GetBlk', 'PrtBlk', 'CpyBlk'],
  },
  Asm: {
    effect:
      'Opens the assembler on the instruction at the cursor. Enter writes the new bytes and goes to the next instruction.',
    example: 'Type nop and press Enter. The change waits in the edit until F9 saves it.',
    words: ['assemble', 'change instruction', 'patch code', 'assembler'],
    see: ['NOPs', 'Update'],
  },
  Edit: {
    effect:
      'Starts editing at the cursor. New bytes stay in the edit until F9 writes them or Esc drops them.',
    example: 'Press F3, type 90, then F9 to save or Esc to restore the byte.',
    words: ['modify', 'change bytes', 'patch', 'write'],
    see: ['Update', 'Undo', 'Asm'],
  },
  Rest: {
    effect: 'Restores the byte at the cursor to its value in the saved file and goes to the next one.',
    words: ['restore', 'undo a byte', 'revert'],
    see: ['Save'],
  },
  Undo: {
    effect: 'Restores the byte at the cursor to its value in the saved file and goes to the next one.',
    example: 'Ctrl+Z takes back the last change, wherever the cursor is. Ctrl+Y repeats it.',
    words: ['restore', 'revert', 'undo a byte'],
    see: ['Edit', 'Update'],
  },
  Mode: {
    effect: 'Opens the list of the views: Text, Hex and Decode.',
    example: 'Enter without F4 goes through the three views in turn.',
    words: ['switch view', 'hex', 'text', 'disassembly', 'decode'],
  },
  Byte: {
    effect: 'Shows the byte at the cursor as eight bits. F2 inverts a bit, Enter puts the byte into the edit.',
    words: ['bits', 'flags', 'binary', '8-bit'],
    see: ['Word', 'Dword:bits'],
  },
  Word: {
    effect:
      'Shows the two bytes at the cursor as the bits of a little-endian word. F2 inverts a bit, Enter puts the word into the edit.',
    words: ['bits', 'flags', 'binary', '16-bit'],
    see: ['Byte', 'Dword:bits'],
  },
  'Dword:bits': {
    effect:
      'Shows the four bytes at the cursor as the bits of a little-endian doubleword. F2 inverts a bit, Enter puts it into the edit.',
    words: ['bits', 'flags', 'binary', '32-bit'],
    see: ['Byte', 'Word', 'Dword:value'],
  },
  Goto: {
    effect: 'Goes to an offset, an address or a name.',
    example:
      '1F0 is a hexadecimal offset, 100t a decimal one, .401000 a virtual address, +10 a step from the cursor, and 50% the middle of the file.',
    words: ['jump', 'go to address', 'offset', 'symbol', 'percent'],
    see: ['Base', 'GoCurs', 'Global'],
  },
  LnFeed: {
    effect: 'Chooses which bytes end a line in Text.',
    words: ['line ending', 'newline', 'CRLF', 'LF'],
    see: ['Unwrap', 'TabOff'],
  },
  DatRef: {
    effect:
      'Finds the first reference to the byte at the cursor. When an instruction refers to it, the view changes to Decode.',
    example: 'Put the cursor on the first byte of a string and press F6 to see the code that uses it.',
    words: ['cross reference', 'xref', 'who uses this', 'find references'],
    see: ['Refer', 'NextRf', '1byte'],
  },
  Refer: {
    effect: 'Finds the first instruction or pointer that refers to the address at the cursor.',
    example: 'At the start of a function, F6 goes to its first call. Ctrl+F6 goes to the next one.',
    words: ['cross reference', 'xref', 'callers', 'find references'],
    see: ['NextRf', '1byte', 'DatRef'],
  },
  Search: {
    effect:
      'Opens the search window with a text field and a Hex field. The search starts at the cursor.',
    example: 'Type 7F 45 4C 46 in the Hex field to find the start of an ELF file.',
    words: ['find', 'pattern', 'find bytes', 'find text'],
    see: ['NextSr', 'Direct', 'Replac', 'Other'],
  },
  Crypt: {
    effect:
      'Runs the Crypt program on the value at the cursor and shows the result before it changes the edit. Without a program it opens the Crypt window.',
    words: ['decrypt', 'encrypt', 'decode loop'],
    see: ['CrySet', 'CryBlk', 'Xor'],
  },
  Table: {
    effect:
      'Chooses how bytes become characters: As Is, a table of your own, Unicode or UTF-8. The file does not change.',
    example: 'In the list, F2 opens the full catalog. Type 1251 there to find Windows Cyrillic.',
    words: ['encoding', 'code page', 'charset', 'character table', 'UTF-8', 'Unicode'],
    see: ['Encode'],
  },
  Header: {
    effect:
      'Opens the header of an executable file. From there the function keys lead to the sections, the imports, the exports and the entry point.',
    example: 'In a PE file, F8 and then F5 goes to the entry point.',
    words: ['PE', 'ELF', 'Mach-O', 'sections', 'imports', 'exports', 'entry point'],
    see: ['Names', 'Global'],
  },
  Xor: {
    effect:
      'Applies the XOR pattern to the bytes at the cursor and moves behind them. The first time it asks for the pattern.',
    words: ['xor', 'mask', 'decode bytes'],
    see: ['XorSet', 'Crypt'],
  },
  Files: {
    effect: 'Opens the list of files. Enter opens a file or a folder, and Esc returns to the document.',
    words: ['open file', 'browse', 'folder', 'directory'],
    see: ['FilArg', 'Leave'],
  },
  Save: {
    effect: 'Writes the changes to the file and returns to the view.',
    words: ['write', 'store', 'commit'],
    see: ['Rest'],
  },
  Update: {
    effect: 'Writes the changes to the file and returns to the view.',
    example: 'Alt+S writes the changed bytes to a new file and leaves the original as it is.',
    words: ['save', 'write', 'commit'],
    see: ['Edit', 'Undo'],
  },
  Quit: {
    effect:
      'Closes the program and keeps the modification time that a save gave the file. Esc closes it too, and puts back the time from before you opened the file.',
    words: ['exit', 'close', 'leave the program', 'mtime'],
    see: ['Leave'],
  },
  Trunc: {
    effect: 'Cuts the file at the cursor after a question. The bytes disappear from the file when F9 saves the edit.',
    words: ['truncate', 'shorten', 'cut the end', 'file size'],
    see: ['DelBlk', 'Insert'],
  },
  Hem: {
    effect:
      'Opens the list of extensions: hiewbie plugins (.hxe) and original HIEW modules (.hem). Enter runs the selected one.',
    words: ['plugin', 'extension', 'module', 'hxe', 'macOS Ctrl+N'],
  },
  Names: {
    effect:
      'Opens the list of names and comments. Enter goes to the selected one, and F9 filters the list.',
    words: ['symbols', 'comments', 'bookmarks', 'labels'],
    see: ['AddNam'],
  },
  DisAsm: {
    effect: 'Switches Decode between x86 and ARM of the same width.',
    words: ['architecture', 'processor', 'ARM', 'AArch64', 'x86'],
    see: ['OpSize'],
  },
  DelBlk: {
    effect: 'Removes the marked bytes after a question. The bytes behind the block take its place.',
    words: ['delete block', 'remove bytes', 'cut'],
    see: ['MovBlk', 'Trunc', 'Insert'],
  },
  Insert: {
    effect: 'Inserts bytes at the cursor. Enter a hexadecimal count, and after it the value to fill them with.',
    example: '10 90 inserts sixteen bytes with the value 90.',
    words: ['add bytes', 'grow', 'make room'],
    see: ['DelBlk', 'GetBlk'],
  },
  PrtBlk: {
    effect: 'Writes the marked range as text, in the form of the current view.',
    example: 'In Decode the file gets the instructions with their addresses, names and comments. The name * puts the text on the clipboard.',
    words: ['print', 'listing', 'copy disassembly', 'clipboard', 'text dump'],
    see: ['PutBlk'],
  },
  CpyBlk: {
    effect: 'Copies the marked bytes to the cursor. Insert chooses between overwriting and inserting.',
    words: ['copy block', 'duplicate', 'paste'],
    see: ['MovBlk', 'PutBlk'],
  },
  MovBlk: {
    effect: 'Moves the marked bytes to the cursor. Insert chooses between overwriting and inserting.',
    words: ['move block', 'cut and paste'],
    see: ['CpyBlk', 'DelBlk'],
  },
  NextSr: {
    effect: 'Repeats the last search in the same direction. Without one it opens the search window.',
    words: ['find next', 'search again', 'repeat search'],
    see: ['Search', 'Direct'],
  },
  OffTbl: {
    effect:
      'Reads the bytes at the cursor as a table of pointers and lists where they lead. Enter follows the selected one.',
    words: ['pointer table', 'jump table', 'vtable', 'offsets'],
    see: ['GoCurs', 'Jump'],
  },
  GoCurs: {
    effect: 'Takes the value at the cursor as an address and goes there, in Hex or in Decode.',
    words: ['follow pointer', 'dereference', 'go to value'],
    see: ['OffTbl', 'Jump', 'Goto'],
  },
  Jump: {
    effect: 'Adds the value at the cursor to the current offset and goes there.',
    example: 'It follows a length or a relative offset that is stored in the file.',
    words: ['relative offset', 'skip', 'follow length'],
    see: ['GoCurs', 'OffTbl'],
  },
  AddNam: {
    effect: 'Gives the address at the cursor a name. Decode shows it instead of the number.',
    example: 'A semicolon adds a comment instead of a name.',
    words: ['label', 'rename', 'symbol', 'comment', 'annotate'],
    see: ['Names', 'Naked'],
  },
  OpSize: {
    effect: 'Switches x86 decoding between 16, 32 and 64 bits.',
    words: ['bitness', '16-bit', '32-bit', '64-bit', 'operand size'],
    see: ['DisAsm'],
  },
  GetBlk: {
    effect:
      'Reads bytes from another file. Enter the file name, the offset and the length, then check the summary.',
    example: 'Insert chooses between overwriting the bytes at the cursor and inserting before them.',
    words: ['import block', 'read block', 'paste from a file', 'load bytes'],
    see: ['PutBlk', 'Insert'],
  },
  Replac: {
    effect:
      'Finds a pattern and overwrites it with another. It asks at each match, and All replaces the rest.',
    words: ['find and replace', 'substitute'],
    see: ['Search'],
  },
  ReRead: {
    effect: 'Reads the open file again, for example after another program changed it in place.',
    words: ['refresh', 'reload', 'file changed'],
    see: ['ReLoad'],
  },
  Base: {
    effect: 'Moves the displayed addresses. The bytes and the file offsets do not change.',
    example: 'Enter 100 to show the first byte at address 100, as a DOS COM file has it in memory.',
    words: ['base address', 'load address', 'relocate', 'image base'],
    see: ['Global', 'Goto'],
  },
  TabOff: {
    effect: 'Switches between moving to the next tab stop and showing the tab as one character.',
    words: ['tab', 'tab expansion', 'whitespace'],
    see: ['Unwrap', 'LnFeed'],
  },
  NextRf: {
    effect: 'Finds the next reference to the address of the last F6 search.',
    words: ['next xref', 'next reference', 'next caller'],
    see: ['Refer'],
  },
  Other: {
    effect: 'Goes to the first byte that differs from the byte at the cursor.',
    example: 'On a run of zeros it goes to the end of the run.',
    words: ['skip zeros', 'end of padding', 'different byte'],
    see: ['Search', 'Direct'],
  },
  CrySet: {
    effect: 'Opens the Crypt window to write or change a small program that transforms bytes.',
    words: ['crypt program', 'decryption loop', 'script'],
    see: ['Crypt', 'CryBlk'],
  },
  Encode: {
    effect: 'Opens the short list of encodings: Auto, CP866 and both byte orders of UTF-16.',
    words: ['encoding', 'UTF-16', 'CP866', 'detect encoding'],
    see: ['Table'],
  },
  XorSet: {
    effect: 'Changes the XOR pattern that F8 applies. An empty pattern removes it.',
    words: ['xor key', 'mask'],
    see: ['Xor'],
  },
  FilArg: {
    effect: 'Lists the files that the command line named. Enter opens one.',
    example: 'hiewbie old.bin new.bin opens the first file and keeps the second one in this list.',
    words: ['arguments', 'command line', 'several files'],
    see: ['PrvFil', 'NxtFil', 'Files'],
  },
  SavSta: {
    effect: 'Writes the position, the settings of the views and the histories to a state file. It asks for the name.',
    words: ['save session', 'remember position', 'state', 'workspace'],
  },
  PrvFil: {
    effect: 'Opens the previous file from the command line.',
    words: ['previous file', 'compare files'],
    see: ['NxtFil', 'FilArg'],
  },
  NxtFil: {
    effect: 'Opens the next file from the command line.',
    words: ['next file', 'compare files'],
    see: ['PrvFil', 'FilArg'],
  },
  Global: {
    effect:
      'Switches the address column between file offsets and virtual addresses. A virtual address starts with a dot.',
    example: 'In a PE file, .00401000 becomes the offset of the same byte in the file.',
    words: ['virtual address', 'file offset', 'RVA', 'VA'],
    see: ['Goto', 'Base'],
  },
  FilBlk: {
    effect: 'Fills the marked bytes with a pattern that repeats to the end of the block.',
    example: 'The pattern 90 turns the marked code into NOPs.',
    words: ['fill', 'overwrite with zeros', 'wipe'],
    see: ['DelBlk', 'NOPs'],
  },
  NOPs: {
    effect: 'Replaces the instruction at the cursor with NOPs of the same length.',
    words: ['remove instruction', 'disable call', 'patch out'],
    see: ['Asm', 'FilBlk'],
  },
  CryBlk: {
    effect: 'Runs a Crypt program over the marked bytes and shows the result before it changes the edit.',
    words: ['decrypt block', 'decode block', 'transform'],
    see: ['CrySet', 'Crypt', 'FilBlk'],
  },
  'Dword:value': {
    effect: 'Enters a 32-bit number at the cursor in little-endian order.',
    example: '100t enters the decimal number 100, and -1 enters FF FF FF FF.',
    words: ['write integer', 'number', '32-bit', 'little endian'],
    see: ['Qword', 'Dword:bits'],
  },
  Qword: {
    effect: 'Enters a 64-bit number at the cursor in little-endian order.',
    words: ['write integer', 'number', '64-bit', 'little endian'],
    see: ['Dword:value'],
  },
  ReLoad: {
    effect: 'Opens the file at the current path again, for example after a build replaced it.',
    words: ['refresh', 'reopen', 'file replaced'],
    see: ['ReRead'],
  },
  OrdLdr: {
    effect:
      'Loads names for the ordinals of a 16-bit Windows (NE) program from hiew7.ord, and then switches them on and off.',
    words: ['NE', 'ordinals', '16-bit Windows'],
    see: ['Naked'],
  },
  String: {
    effect: 'Lists the readable text in the file or in the marked block. Enter goes to the selected string.',
    words: ['strings', 'text in a binary', 'extract strings'],
    see: ['Search', 'DatRef'],
  },
  Direct: {
    effect: 'Reverses the direction of the search. The title line shows it with an arrow.',
    words: ['backward', 'search up', 'direction'],
    see: ['NextSr', 'Search'],
  },
  '1byte': {
    effect:
      'Chooses where the reference search tries to decode: at the start of each instruction, or at every byte.',
    words: ['alignment', 'reference scan', 'misaligned code'],
    see: ['Refer', 'NextRf'],
  },
  Leave: {
    effect: 'Closes the current file and returns to the one before it.',
    words: ['close file', 'back to the previous file'],
    see: ['Quit', 'Files'],
  },
  Naked: {
    effect: 'Shows the plain operands of the instructions, without names and comments. Press it again to show them.',
    words: ['hide names', 'hide comments', 'raw operands'],
    see: ['AddNam', 'Names'],
  },
};
