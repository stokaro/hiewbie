# What extensions can do, compared with HEM modules

Issue [#250](https://github.com/stokaro/hiewbie/issues/250) lists 52 HEM modules and
what they need from the editor. This page compares those needs with hiewbie's own
WebAssembly extensions. It says nothing about running original HEM files; see
[ADR 0007](adr/0007-extension-boundary.md) for that.

| State | Meaning |
| --- | --- |
| Works | A module can do this in the native editor and in the browser, and an automated test runs such a module |
| Part | Some of it works; the row says what does not |
| Missing | The extension interface has nothing for it |

The modules named as evidence are the [examples](../examples/plugins/README.md) or
small test modules. The same example files run on macOS, Linux, Windows, FreeBSD and
in the browser; see the [release guests](build-and-release.md). No HEM module was ported, so a row says that the interface is
there, not that a particular module has a replacement.

## Services of the editor

| Need | State | What there is, and what is not |
| --- | --- | --- |
| Read the open file | Works | A marked block, up to 64 KiB from the cursor, or any range of the whole file, with staged bytes, also above 4 GiB (`zip-entries`, `entropy-map`) |
| Cursor and file length | Works | `same-bytes` works on the bytes at the cursor |
| Section addresses, file name and current mode | Missing | A module gets file offsets only. It cannot translate between an offset, an RVA and a VA, and has to parse the headers itself |
| Second file | Part | The user names a file of up to 1 MiB, and the module gets its content (`pattern-list`). There is no access to a larger file or to another open document |
| Change bytes | Works | One proposal in a run, one undo step, with consent (`int3-to-nop`) |
| Insert and remove bytes | Works | Up to 256 ranges in one undo step (`hex-to-bytes`) |
| Read back its own change in the same run | Missing | The module sees the file as it was when the run started |
| Write a new file | Works | Up to 16 MiB of derived data that the user saves under a name of their choice (`copy-as-c`) |
| Append to a file, change file times | Missing | |
| Go to an address, change the mode, mark a block, list references | Works | The module attaches the command to a row, and the user accepts the row (`mz-header`) |
| Search | Part | A module scans the bytes itself. It cannot start the editor's search or continue it with F7 |
| Read names and comments | Works | `names-to-header` |
| Add comments | Part | The user keeps findings as comments with F4. A module cannot add a name, and cannot change or delete what the user wrote |
| Color ranges in the views | Part | Findings are underlined in Hex, Decode and, in the native editor, Text. A module cannot choose a color |
| Clipboard | Part | On Windows, text output can go to the clipboard. A module cannot read the clipboard |
| Keep settings | Works | 64 KiB for each extension (`mz-header`) |
| Packaged data files | Part | Data can be a part of the module, which has at most 1 MiB |
| Use another module | Works | A versioned service gets bytes and returns bytes (`base64-text` and `base64-decoder`). A service has no state between calls and returns one reply, not a stream |
| HTTP, other network access, local connections | Missing | |
| Run another program | Missing | |
| Open a link | Missing | |
| Documents that are not files, such as a process | Missing | The editor itself opens [devices](commands.md#native-devices); no test runs a module on one |
| Elevated rights | Missing | |

## User interface

| Need | State | What there is, and what is not |
| --- | --- | --- |
| List, load, reload and unload | Works | F11 with the extension directory, F2, F5 and F8; a manifest that does not load stays in the list with its error |
| Open for a file type | Works | F8 for files that the manifest describes by their bytes (`zip-entries`) |
| Ask for values | Part | Up to four fields of text, hexadecimal bytes, a number or a file before the run (`dwords-in-range`). No choice from a list, and no linked text and hexadecimal fields |
| Ask during a run | Missing | |
| List of results with navigation | Works | Findings and view rows go to their bytes and keep a return position |
| Long lists | Part | 256 rows at a time. A module can turn pages with keys (`zip-entries`) |
| Actions on a row | Part | The module gets printable keys and Enter (`mz-header` folds sections). Function keys belong to the editor, and the module cannot label the bar |
| Help of the module | Missing | |
| Styled text | Part | Five styles for parts of a row (`entropy-map`). No text longer than a row, and no editing |
| Graphs and maps | Part | Rows of characters that go to their bytes. A module does not get mouse, focus or size events, only the rows the user accepts |
| Progress, early results and cancel | Works | `entropy-map` |
| Work after each cursor move | Works | `same-bytes`, until the user stops it |
| Change the meaning of keys | Missing | |

## Limits that a module cannot cross

These hold for every extension and have tests of their own:

- Each run has a limit for memory, instructions and time, and Escape ends it.
- A module never sees a path, and never names a file to open or to write.
- A change needs consent. A saved decision belongs to one ID and one SHA-256 of the
  module.
- A module that uses an interface its manifest does not declare never loads.
- A result for an older state of the file cannot change or move anything.

[Fuzzing](fuzzing.md) covers what a module can pass to the editor.

## HEM modules by what they still need

| Modules | State | Missing interface |
| --- | --- | --- |
| XorBlock, AddBlock, SubBlock, BLOCK | Works | The second operand from a file is limited to 1 MiB |
| mbytes2csrc, CopyAs, MBYTES2, BASE64 | Part | Clipboard outside of Windows |
| Hashes, BL_MD5 | Part | Clipboard outside of Windows |
| Hash Calculator | Part | Reading the clipboard |
| Entropy Analyzer, EntropyView, MapAndJump | Part | Mouse, zoom and size events |
| FileWalker, ElTorito, PE_TAIL!, GOTO, PeVerify, PE Sniffer | Part | Section addresses; the module has to parse the headers itself |
| VerInfoX, WhereComesFrom, PInvoke Viewer | Part | Section addresses; reports longer than 256 rows need pages |
| Kiewtai | Part | Colors for fields, more than 256 fields |
| PeEntryPointHere, PE_RWE, PE_ASLR, PE_HINTS, PE_Win9x, PE CheckSum Adjuster | Works | |
| PE_TAILS, PE_OVL | Works | An overlay above 16 MiB cannot be saved by the module; the editor saves a marked block of any size |
| PE_SPLIT | Part | More than one output file |
| BL_FILE, Locate | Part | A file name with the address, append, clipboard |
| CRACK | Part | A second file above 1 MiB, append |
| NamesPeMap, LoadMapEx, DSymLoad | Missing | Adding names, choice of what wins when a name exists, network access for a symbol server. The editor itself imports [MAP files](annotations.md) |
| MSVC Demangler, LibView | Part | Fields that the user can edit in the view |
| HiewLua, CalcLuator, TempLuator, PyHiew | Part | Scripts run as a module with the script as a file. No calls back, output streams or edited text |
| SciView | Missing | A text editor as a service |
| Hiewkey | Part | Commands that run after the dialog closes are limited to the five row commands |
| cursor | Part | A color for the whole line |
| KBD_CYR | Missing | Key mappings |
| PE_TIME | Missing | File times |
| Detect It Easy HEM, Strings.py | Missing | Running another program. A scanner inside a module works |
| IDA-Names-Server.py | Missing | Local connections, adding names |
| SECTOR | Part | No test runs a module on a device. The editor saves a marked block of one itself |
| Elevate, fsPlus | Missing | Elevated rights, process memory |
