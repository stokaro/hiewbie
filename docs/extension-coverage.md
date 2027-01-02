# What extensions can do, compared with HEM modules

Issue [#250](https://github.com/stokaro/hiewbie/issues/250) lists 52 HEM modules and
what they need from the editor. This page compares those needs with hiewbie's own
WebAssembly extensions. It says nothing about running original HEM files; see
[ADR 0007](adr/0007-extension-boundary.md) for that.

| State | Meaning |
| --- | --- |
| Works | A module can do this in the native editor and in the browser, and an automated test runs such a module |
| Part | Some of it works; the row says what does not |
| Missing | The extension interface has nothing for it, and the row says why if that is on purpose |

The modules named as evidence are the [examples](../examples/plugins/README.md) or
small test modules. The same example files run on macOS, Linux, Windows, FreeBSD and
in the browser. See the [packaged host and browser results](evidence/portable-extension-runs.md). No HEM module was ported, so a row says that the interface is
there, not that a particular module has a replacement.

## Services of the editor

| Need | State | What there is, and what is not |
| --- | --- | --- |
| Read the open file | Works | A marked block, up to 64 KiB from the cursor, or any range of the whole file, with staged bytes, also above 4 GiB (`zip-entries`, `entropy-map`) |
| Inspect an embedded file | Works | [CUDA fatbin](../plugins/fatbin/README.md) opens a checked slice or decoded image read-only. Backspace returns to the selected record after local jumps. |
| Cursor and file length | Works | `same-bytes` works on the bytes at the cursor |
| Section addresses, file name and current mode | Works | `section-entropy`. Mapped ranges translate between a file offset, an RVA and a VA |
| Second file | Works | The user names a file of up to 64 MiB before the run, and the module reads its content (`pattern-list`, `file-diff`). A module cannot ask for a file during a run |
| Change bytes | Works | One proposal in a run, one undo step, with consent (`int3-to-nop`, `pe-checksum`) |
| Insert and remove bytes | Works | Up to 256 ranges in one undo step (`hex-to-bytes`) |
| Read back its own change in the same run | Works | `hiewbie.read` returns the bytes that the run has put in place of the same number (`a_document_module_reads_the_bytes_it_has_replaced`). After an insertion or a removal the module still sees the old bytes, because their offsets would move |
| Write a new file | Works | Up to 16 MiB of derived data that the user saves under a name of their choice (`copy-as-c`) |
| Append to a file | Works | The user can add the same data to the end of a file with F2 in the prompt or `--extension-append`. Native only: a browser page can only download a new file |
| Change file times | Works | The modification time of the open file, after a question each time (`pe-time`). Not in the browser |
| Go to an address, change the mode, mark a block, list references | Works | The module attaches the command to a row, and the user accepts the row (`mz-header`) |
| Open other commands of the editor | Works | The contributed `extension.command-menu.open` entry opens 16 checked commands that mark or open something, such as file information, file history, macros, the calculator and the search, without a place in the file. Not saving, quitting or editing |
| Search | Part | A module scans the bytes itself. A row can open the search of the editor or continue the last one, but it cannot set the pattern |
| Read names and comments | Works | `names-to-header` |
| Add names and comments | Works | The user keeps the findings of a run as names and comments with F4, up to 16,384 for a file (`nm-names`, `int3-runs`). A name or comment that is there already stays, and a module cannot change or delete what the user wrote |
| Color ranges in the views | Works | F3 marks findings in Hex, Decode and, in the native editor, Text, in one of four colors that the module chooses (`png-chunks`) or only underlined. The user's colors come first |
| Clipboard | Works | The user copies text output (`copy-as-c`) and gives the text on the clipboard to a module in place of a file (`file-diff`). A module never reads or writes the clipboard itself |
| Keep settings | Works | 64 KiB for each extension (`mz-header`) |
| Packaged data files | Part | Data can be a part of the module, which has at most 1 MiB |
| Use another module | Works | A versioned service gets bytes and returns bytes (`base64-text` and `base64-decoder`). A service has no state between calls and returns one reply to each. A long caller can show the replies as they come |
| HTTP | Works | GET, HEAD and POST to servers that the manifest names, each after a decision of the user (`known-file`). In the browser the server must allow requests from the site |
| Local connections | Part | HTTP requests also go to a server on this computer, such as `http://localhost:8080` (`known-file`). No other protocol, and a module cannot wait for a connection from outside |
| Run another program | Works | Up to four commands of the manifest, each after a decision of the user, with a copy of the open file, input from the module and up to 16 MiB of output (`file-type`). Not in the browser. A module cannot put its own values into a command, and it gets the output when the program has ended |
| Open a link | Works | A row shows a page of a server that the manifest names in the web browser, after a question with the whole address (`pe-time`) |
| Documents that are not files, such as a process | Part | A module reads a [device](commands.md#native-devices) that the editor has open, such as a disk, like a file (`entropy-map` in the Linux and macOS device tests). The editor does not open the memory of a process, so a module cannot either (#253) |
| Elevated rights | Missing | On purpose: the editor never asks the system for more rights than it was started with. Start it with them to open a device |

## User interface

| Need | State | What there is, and what is not |
| --- | --- | --- |
| List, load, reload and unload | Works | F11 with the extension directory, F2, F5 and F8; a single `.hxe` that does not load stays in the list with its error |
| Contribute ordinary commands | Works | Every non-service example contributes a namespaced schema 4 command to the shared native/browser command index, with checked applicability and the existing argument, result, output, protected-effect, and edit-review workflows. Browser `main` commands also appear in the ordinary Tools menu and `context` commands in the byte/instruction context menu. The native terminal collapses those placements into the searchable F1 index. A unique unreserved shortcut suggestion dispatches the same command; built-ins and explicit aliases win, while duplicate plugin suggestions remain unbound with a diagnostic (`command-menu`) |
| Nonmodal resident views | Works | ABI 2 `byte-map`, `entropy-map`, and `same-bytes` keep host-rendered map or list views open while the native or browser editor remains usable. Context snapshots update them for the declared cursor, revision, focus, and size events. Keyboard and pointer selection, navigation, focus transfer, resize, close, cancel, unload, and stale-result cleanup are covered. Modal structured reports remain the task-specific representation for examples that do not need resident state |
| Open for a file type | Works | F8 for files that the manifest describes by their bytes (`zip-entries`) |
| Ask for values | Part | Up to four fields before the run: text, hexadecimal bytes, a number, a file or a choice from a list (`dwords-in-range`, `block-sum`). No linked text and hexadecimal fields |
| Ask during a run | Part | A module can end its run with a view and ask there: its rows take keys (`mz-header`), and a function key can ask for a typed value (`library-symbols`). Each answer starts the module again with what it remembers. It cannot stop in the middle of an analysis to ask |
| List of results with navigation | Works | Findings and view rows go to their bytes and keep a return position |
| Fields of an existing parser | Works | A `D` record gives a row the path, the type and the value of a [parsed field](adr/0008-wasm-plugin-runtime.md#parsed-fields). The view opens at the field with the byte at the cursor and keeps the field after an edit, and `--json` prints the fields. [`ksy`](../plugins/ksy/README.md) reads Kaitai Struct descriptions, and [`parser-output`](../plugins/parser-output/README.md) takes the fields from an external program. Fields are read-only |
| Long lists | Works | Up to 4,096 rows and as many findings in a report of 256 KiB. A module can turn pages with keys when there are more (`zip-entries`) |
| Actions on a row | Works | The module gets printable keys, Enter, and up to eight function keys with a label in the bar, a description and a disabled state (`mz-header`). It can use F5, F6, F7 and F9 with Shift, Ctrl and Alt; the editor keeps the others |
| Help of the module | Works | F1 shows the text of the manifest and the function keys of the module above the keys of the editor (`block-sum`, `mz-header`) |
| Styled text | Part | Five styles for parts of a row (`entropy-map`). No text longer than a row, and no editing |
| Graphs and maps | Works | Host-rendered rows of characters, each with an address of its own, fill a resident view and redraw after resize (`byte-map`). Keys or the mouse select a character, printable actions zoom, and Enter or double-click navigates without closing the map. Grids of colored cells use the `pixels` point below; the guest has no DOM access |
| Progress, early results and cancel | Works | `entropy-map` reports initial progress and early rows, then keeps a resident map that recalculates after edits or resize |
| Work after each cursor move | Works | The `same-bytes` resident list follows cursor and revision changes until the view closes; the older F3 follow route remains available for compatible schema 4 plugin declarations |
| Change what keys type | Works | A [key map](../examples/key-maps/README.md) changes the characters that keys type into Text and Hex. It is data, not a module, and one is on at a time. No map for commands or for dialogs |

## Contribution points

[ADR 0015](adr/0015-extension-contribution-points.md) lets a module supply
parts of a platform that the host then uses in its own views. A manifest
declares each point with `contributes=<point>@<version>`.

For example, the [CUBIN index](../plugins/cubin/README.md) locates kernels
in the current image. The [NVIDIA SASS plugin](../plugins/sass/README.md)
provides a decoder for a subset of `sm_90`. Select it with Ctrl+A. In
Decode, `view.code-or-hex` keeps the same profile at a matching kernel.
The [ELF profile](adr/0015-extension-contribution-points.md#explicit-elf-code-profiles)
checks the file and section before the editor asks for instructions.
Data and unsupported images remain available in Hex.

| Need | State | What there is, and what is not |
| --- | --- | --- |
| Decode an instruction set in Code | Part | `contributes=decoder@1` or `decoder@2` with `decoder=` and `cpu=` lines (`chip8-decoder`). With `decoder@2`, `machine=` lines and `hiewbie_profile` choose the decoder and its profile from the header of an ELF, PE, TE, COFF or Mach-O file, an instruction has up to 32 bytes, delay slots are marked, `odd=` lines connect the decoders of two instruction modes, a `bundle=` line describes code whose instructions share an address, a `context=` line gives the decoder up to 1,024 bytes in front of a window ([`w65816`](../plugins/w65816/README.md)), a `unit=` line says that one address stands for several bytes ([`pic`](../plugins/pic/README.md)), and a `config=` line names a file of the user that describes the instruction set (`opcode-table`, `microcode`). The architecture is `<plugin>.<decoder>` in `analysis.set-architecture`, the native Ctrl+A and Shift+F1 list and the browser's architecture list while the module is loaded, and its profiles go through `analysis.set-cpu-profile`. Code rows, stepping, the jump-table keys, labels and reference search work, and the host caches the instructions by revision. An invalid reply, a trap or a decoder that takes more than 20 million fuel or 10 seconds stops the module for the document, and Code shows data rows with the reason. `--run-extension FILE.hxe --contribution decoder` prints the instructions, their spans and targets without a terminal, `--references` the places that refer to an address, and there `--arch` and `--cpu` take the extension's names. Tests: the manifest and runtime tests in `hiewbie-core` and `hiewbie-plugin`, the core Code tests, the native terminal test, the browser session test, the CLI tests of the listing command and of the contribution, `build/extension-check.sh` and a step of `scripts/web_smoke.mjs`. Native Code uses the operand spans for HIEW's columns and colors, and [`plugins/riscv`](../plugins/riscv/README.md), [`plugins/mips`](../plugins/mips/README.md), [`plugins/ppc`](../plugins/ppc/README.md), [`plugins/loongarch`](../plugins/loongarch/README.md), [`plugins/sparc`](../plugins/sparc/README.md), [`plugins/s390`](../plugins/s390/README.md), [`plugins/ebpf`](../plugins/ebpf/README.md), [`plugins/alpha`](../plugins/alpha/README.md), [`plugins/superh`](../plugins/superh/README.md), [`plugins/ebc`](../plugins/ebc/README.md), [`plugins/ia64`](../plugins/ia64/README.md) and [`plugins/m68k`](../plugins/m68k/README.md) are real instruction sets. Not yet: reference search with a decoder that needs a file (`config=`), colors in the browser, a second key on a row with a code target, keys for more than two data addresses of a row, and `--disassemble` with an extension's architecture, which loads no module |
| Assemble a typed instruction | Part | `contributes=assembler@1` with a decoder of the same module and `hiewbie_assemble` ([`avr`](../plugins/avr/README.md)). The assembler field of the editor, its preview, the confirmation of a longer instruction, NOP and undo work as for the built-in assemblers. The module answers with up to eight encodings or one reason, and the host has the decoder of the module read each encoding back before it offers it. A trap, a limit or an invalid reply stops the assembler for the document and leaves the decoder. `--contribution assembler` with `--assemble` prints the encodings without a terminal. Tests: the manifest and runtime tests in `hiewbie-core` and `hiewbie-plugin`, the core assembly tests, the native terminal tests, a browser session test, the CLI tests and a step of `scripts/web_smoke.mjs`. Not yet: symbols, labels and instruction search, decoders with a `config=` or `bundle=` line, and a step in `build/extension-check.sh` |
| Map CPU addresses to the file, with banks | Part | `contributes=address-map@2` with an `address-space=` line (`banked-map`, `gameboy`, `gba`, `nes-cartridge`, `xtensa`). The host checks the `R`, `S`, `B`, `M`, `E`, `N` and `C` records of `hiewbie_map` and caches the map by revision and bank selection. Goto with a leading dot, Entry, the vectors and the branch targets of Code, including those of an extension's decoder, use the map; history keeps the bank and the mirror. `analysis.select-bank` switches a bank, and native Shift+F8 lists the slots, banks and vectors. A `code=` line names the decoder that Code uses with the map, a `label=` line the format name in the Hex title, an `N` record a part of the file without an address, and a `C` record the profile of that decoder, or that the code is for another one. Built-in formats keep their own addresses unless `analysis.set-address-map` names the map. An invalid reply, a trap, or a map that takes more than 50 million fuel or 10 seconds drops the map for the document with the reason. `--contribution address-map` prints the map, selects banks with `--bank` and looks up an address or a file offset without a terminal. Tests: the manifest, map and runtime tests in `hiewbie-core` and `hiewbie-plugin`, the core navigation tests, the native terminal test, the browser session test, the CLI tests of the layout command and of the contribution, `build/extension-check.sh` and a step of `scripts/web_smoke.mjs`. An installed plugin that claims the file loads when the file opens. Not yet: a bank list in the browser, access flags that restrict anything, and bank switching by writes |
| Own F8 with screens and edits | Part | `contributes=format-view@2` with `hiewbie_screen` and `hiewbie_event` (`gameboy`, `gba`, `header-fields`, `nes-cartridge`, `xtensa`). F8 opens the plugin's screens for a file that no built-in format claims and that matches its `format=` signature, in which `??` is any byte, or for any file after `analysis.set-format-view` names the plugin. Every reply describes the whole screen: windows in four forms of HIEW ([EXT-01](ux-deviations.md#ext-01), [NES-02](ux-deviations.md#nes-02)) with their lines, roles and colors, the function keys, a prompt for text, a file or a new file, a message or a red window, and what the editor does next: go to an offset or an address, mark a block, select a bank. The host checks each record, draws the windows, opens the files and lists the keys on F1. With `capability=edit` a reply has `E` ranges that become a reviewed proposal and one undo step. A trap, an invalid reply or a call over 50 million fuel or 10 seconds stops the view and changes no byte. `--contribution format-view` prints a screen without a terminal, `--extension-key` presses keys on it, and `--extension-copy` writes a proposal to a new file after a saved Always decision. Tests: the manifest and runtime tests in `hiewbie-core` and `hiewbie-plugin`, the native terminal tests, the browser session tests, the CLI tests, the `extensions` fuzz target, `build/extension-check.sh` and steps of `scripts/web_smoke.mjs`. Not yet: screens that share their state with a command of the same module other than through private data, and edits that resize the document. Without the point a `format=` line still opens an ordinary view (`zip-entries`) |
| Draw pixels | Part | `contributes=pixels@1` with a `view=` line of the kind `pixels` (`tile-pixels`). The view opens for a file that no built-in format claims and that matches the plugin's `format=` signature, or for any file after `analysis.set-pixel-view` names it. The host checks the `Q`, `Y`, `Z`, `E` and `M` records of each reply: at most 256 by 256 cells, 16 palette entries and 4096 rectangles with bytes. The terminal draws two cells per character in 24-bit color and the browser a canvas; the arrows or a click select a cell, Enter or a double click goes to its bytes, and a printable key goes to the plugin. With `capability=edit` the reply to a key proposes bytes and shows the grid as it would be; the usual review applies them as one undo step, and Esc brings the grid back. A trap, an invalid reply or a call over 50 million fuel or 10 seconds stops the view for the document and changes no byte. `--contribution pixels` prints the grid, the palette and the byte ranges of the cells without a terminal. Tests: the manifest, grid and runtime tests in `hiewbie-core` and `hiewbie-plugin`, the core precedence test, the native terminal tests, the browser session test, the CLI tests of the tiles command and of the contribution, `build/extension-check.sh` and a step of `scripts/web_smoke.mjs`. Not yet: zoom, more than 16 colors, tiles that change size, and pixel edits from the command line |

## Limits that a module cannot cross

These hold for every extension and have tests of their own:

- Each run has a limit for memory, instructions and time, and Escape ends it.
- A module never sees a directory, and never names a file to open or to write.
- A change needs consent. A saved decision belongs to one ID and one SHA-256 of the
  module.
- A module that uses an interface its manifest does not declare never loads.
- A result for an older state of the file cannot change or move anything.

[Fuzzing](fuzzing.md) covers what a module can pass to the editor.

## HEM modules by what they still need

| Modules | State | Missing interface |
| --- | --- | --- |
| XorBlock, AddBlock, SubBlock, BLOCK | Works | |
| mbytes2csrc, CopyAs, MBYTES2, BASE64 | Works | |
| Hashes, BL_MD5, Hash Calculator | Works | |
| Entropy Analyzer, EntropyView, MapAndJump | Works | |
| FileWalker, ElTorito, PE_TAIL!, GOTO, PeVerify, PE Sniffer | Works | A module has to parse what is not a section itself, such as a directory or a signature database |
| VerInfoX, WhereComesFrom, PInvoke Viewer, Kiewtai | Works | |
| PeEntryPointHere, PE_RWE, PE_ASLR, PE_HINTS, PE_Win9x, PE CheckSum Adjuster | Works | |
| PE_TAILS, PE_OVL | Works | An overlay above 16 MiB cannot be saved by the module; the editor saves a marked block of any size |
| PE_SPLIT | Part | One run derives one file, so a split needs a run for each part |
| BL_FILE, Locate, CRACK | Works | |
| NamesPeMap, LoadMapEx, DSymLoad | Part | Choice of what wins when a name exists: the name of the user always stays. A file has at most 16,384 names and comments. The editor itself imports [MAP files](annotations.md) |
| MSVC Demangler, LibView | Works | A function key asks for the name or the filter over the view. `library-symbols` lists and filters a library; a demangler has to bring its own rules for names |
| HiewLua, CalcLuator, TempLuator, PyHiew | Part | [`python`](../plugins/python/README.md) runs Python scripts, also with a part of the functions of PyHiew. Scripts of another language run as a module with the script as a file, and a function key asks for the next line of a console. No calls back into other commands and no text of more than one line |
| SciView | Missing | A text editor as a service |
| Hiewkey | Works | `command-menu` is such a menu |
| cursor | Part | A color for the whole line |
| KBD_CYR | Works | |
| PE_TIME | Works | |
| Detect It Easy HEM, Strings.py | Works | The program or the script must be in a directory of `PATH` |
| IDA-Names-Server.py | Part | A module cannot wait for names from IDA. It can get them over HTTP from a server on this computer, or from a file, and the user keeps them with F4 |
| SECTOR | Works | The user opens the device in the editor, and the module reads it. The editor saves a marked block of it |
| Elevate, fsPlus | Missing | Elevated rights, process memory; see above |
