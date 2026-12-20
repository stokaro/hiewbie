# 0012. Original HEM modules through a 32-bit Windows helper

**Decision.** On Windows, hiewbie runs original HEM modules in a separate
32-bit helper process, `hiewbie-hem-host.exe`. The helper loads one module with
the Windows loader and implements the HIEW gateway. It forwards every call that
needs the editor or the user to hiewbie over a bounded message protocol. The
editor answers from the current logical document and collects the module's
writes as one proposed edit. This ADR records the implementation decision that
EXT-007 asks for. The work is tracked in
[#253](https://github.com/stokaro/hiewbie/issues/253).

## Why a helper process

The published HEM modules are 32-bit DLLs. They use the cdecl convention and
4-byte pointers in one-byte-packed structures. A 64-bit hiewbie cannot load
them. No native 32-bit Windows build of hiewbie exists, and
[build/targets.json](../../build/targets.json) has no such target. Windows x64
runs 32-bit programs through WOW64, so a small 32-bit program can host the DLL
next to the 64-bit editor. Windows on ARM64 runs the same x86 helper through
Windows emulation alongside a native ARM64 editor.

The helper process has further benefits:

- A module that crashes, stops or corrupts memory ends the helper, not the
  editor. The editor reports the exception code and keeps the document. The
  helper's last-chance exception filter also reports the module and offset of
  the fault and, for an access violation, the address it read, wrote or ran.
- The helper's standard output and error go to `NUL` after it takes the
  protocol pipes. A module that writes to the console it shares with the editor
  (see "Shared console") changes the screen only until the editor repaints
  after the run. Standard input is the shared console input, as a module's is
  in HIEW's process: Hiew Keyboard Helper (.SVD. and taviso) types the key the
  user picks, such as Ctrl+Backspace for the file history, by writing it there
  with `WriteConsoleInputA`. The editor reads such keys after the module
  returns as if the user had typed them, as HIEW does. This adds no right the
  module lacks: native code can already write the file or send keys to any
  window. Hiew Keyboard Helper writes the key from a thread after it returns
  (64 ms later, the .SVD. build up to a second), when HIEW reads keys again
  with the module still loaded. The helper unloads the module after each run,
  so after the module returns it waits up to 2 seconds for the threads that
  the module started during the call, and only then reports the return. A
  module without such threads loses no time. `--run-hem` then takes the keys
  that wait in the console input and reports them as `console_keys`, so they
  do not reach the shell. Without a console, standard input is `NUL` as well.
- A module keeps its state for one run: the editor unloads the module and
  ends the helper when the run ends. HIEW keeps a module loaded until it
  exits, so a module that remembers something between calls, such as
  XorBlock's last mask, forgets it here.

The helper is not a sandbox. The module runs with the user's rights and can use
any Windows API. The documentation says so, and the editor must ask for consent
before it runs a module for the first time.

## What crosses the boundary

The `hiewbie-hem` crate holds independent definitions of the SDK 0.54 layouts:
the host information, the module registration, the call structure, every
gateway packet, the function-key rows and the status codes. The host
information tells modules HIEW 8.63 and SDK 0.52, the versions HIEW 8.63
reports; a module built for 0.54 still gets the wide file name in its larger
`HiewGate_GetData` packet. The same crate
defines the protocol between the helper and the editor. The helper copies
packet fields after it checks that the memory is readable or writable. It
copies strings with a length limit, converts the OEM and ANSI code pages, and
sends typed requests. A request carries values, not addresses. The editor
never reads the helper's memory.

The shared gateway also implements the SDK 0.54 `GetData` reply rule: a valid
request returns `HEM_OK` and reports the actual copied layout size in `cbSize`.
It copies at most 832 bytes even if a newer module provides a larger packet,
and leaves the extra bytes untouched. Its UTF-16 filename field ends with a
zero code unit and never splits a surrogate pair at the 260-unit field limit.
This behavior follows the [SDK 0.54 source contract](https://github.com/0xeb/hiew-sdk-cpp/blob/f7d11ccea798cdd8f1fba4aa2a674aa8e8e9473d/src/hiewsdk/hem_en.txt#L338-L341);
the helper still reports SDK 0.52 and HIEW 8.63, and a licensed HIEW 8.86
comparison has not been recorded.

| Gateway service | Where it is answered |
| --- | --- |
| GetData, FileRead, FileWrite, FileOpenForWrite | Editor: the logical document, with the module's own writes |
| MarkBlock, Global2Local, Local2Global, Find | Editor: the shared commands and address maps |
| Message, Window, Menu, GetString, GetStringDual, GetFilename, MessageWaitOpen/Close, IsKeyBreak | Frontend: the user, or `--hem-answer` without a terminal |
| SetErrorMsg | Editor: shown when the module returns an error |
| GetMemory, FreeMemory, ReallocMemory | Helper: its process heap, at most 1 GiB, tracked per module |
| Names, ColorMarker | Editor: names, comments and colors that the run proposes; see [Names and colors](#names-and-colors) |
| GetHem2HemGate | Helper: the gate of a peer named with `--hem-peer`, or "not found"; see [Hem2Hem](#hem2hem) |

A read returns at most 1 MiB per message and a write at most 1 MiB, so a large
transfer becomes several messages. A frame is limited to 1 MiB plus 64 KiB.

Global2Local maps a file offset to a local address: in an executable, the
virtual address. Local2Global maps back. In an executable with an image base, a
local address below the base is relative to it, so a module can pass an RVA
from a PE header as it is: PE_HINTS passes the RVA of the import directory. An
address that does not map gets the offset -1 with a status of 0. HIEW 8.63 does
both: item 20 of the fixture module shows the answers for fixed values, and on
the reference kit's `pe.exe` HIEW and hiewbie give the same ones (for example
2010 and 402010 both map to 810, and 9000 to -1).

## Writes

FileWrite does not change the document. The editor keeps the writes of one
invocation in order, and FileRead returns them over the document bytes, so a
module that writes and reads again sees its own data. Writes may overlap and
repeat. A write past the end of the file fails and leaves the length unchanged.
One invocation may write at most 256 MiB.

When the module returns a result of zero or more, the editor compares the final
bytes with the document as the invocation found it. Only the bytes that differ
become ranges of one `ProposedEdit`. Unchanged bytes shorter than 16 between two
changes stay in one range. A module that rewrites the whole PE header to change
its entry point therefore proposes the three bytes that change. A result below
zero discards the writes. The review and the undo step are those of the other
extensions. A document that changed while the module ran rejects the proposal.

A module can also write the file itself, since it runs with the user's rights.
PE CheckSum Adjuster opens the current file, rewrites `TimeDateStamp` through a
mapped view so that the computed checksum matches the stored one, and returns
`HEM_RETURN_FILERELOAD` so that the host reads the file again. Before the module
loads, the editor records the file's length and modification time, and compares
them when the run ends. Those are not enough: on Windows Server 2022 the
fixture's write through a mapped view left the modification time unchanged. So
the editor also records the SHA-256 of a file up to 64 MiB, which costs one read
of the file before and one after the run.

A larger file is not read. The editor holds a read oplock (level R, through
`FSCTL_REQUEST_OPLOCK`) on its own handle during the run instead, and Windows
breaks it when any handle writes the file or creates a writable section for it.
In a Hyper-V isolated Windows Server 2022 container, a probe on an 80 MiB file
found the oplock kept by reading, by a read-only mapping and by opening the file
for writing without writing, and broken by `WriteFile` and by a write through a
mapped view, flushed or not, while the modification time stayed the same for
the mapped writes. The watch costs no I/O, needs no memory beyond one request,
and never delays the writer, because a level R break needs no acknowledgement.
It sees that a write happened, not which bytes changed: a module that maps the
file for writing counts as having changed it. Dropping the watch cancels the
request and waits up to five seconds for it to end; if it does not, the request
buffers are left to the system instead of being freed.

Windows may refuse the oplock, for instance on a file system without oplocks or
while another program has the file mapped for writing. Then nothing shows
whether the bytes of a large file changed, and the editor does not assume that
they did not: as for a change, it drops the gateway writes, which may describe
bytes that are no longer there, and reads the file again, and the notes say
that the file was not watched.

When the file changed, or may have, the gateway writes are dropped, and the
editor reads the file again: F11 when the review closes, through the same path
as Alt+F4, and `--run-hem` reports `file_changed` or `file_unverified` and
writes no copy. Reading the file again needs no unsaved edits in the editor; with
them, the reload refuses and the edits stay. This applies after every run, also
one that failed, crashed or was stopped, since the module may have written the
file before it ended.

The reload flag alone is a weak signal: XorBlock and PeEntryPointHere return it
after writing through the gateway, and XorBlock returns it when canceled too.
Their writes are reviewed as usual, and the review shows them, since the hash or
the watch shows that the file did not change.

## Evidence

The `hiewbie-hem-fixture` crate is an MIT module written for these tests. It
uses document data, reads and writes, host memory, menus with function keys,
windows, text and byte input, find with continuation, block marking, address
conversion, errors and the wait loop. The Windows x64 and ARM64 CI jobs build the helper
and the fixture for i686 and run `crates/hiewbie/tests/hem_cli.rs` against
the release builds and again against debug builds, which check the
preconditions of the helper's unsafe copies. They also run the 32-bit unit
tests. A renamed copy of the fixture plays a peer: it answers through its own
handle, and without `--hem-peer` the request is "not found". The fixture also
adds, reads, finds and deletes names and comments at file offsets and local
addresses and colors ranges; the test checks the report and that neither the
file nor the annotation sidecar changes, also for a read-only file.

For a file above 64 MiB, `hem_cli` and the F11 tests run fixture items 14 and
19 on a generated file with a hole after its first bytes. Item 14 writes through
a mapped view and asks for a reload; item 19 writes through the gateway, then
through a mapped view, and asks for nothing. Both are reported as changes, item
19's gateway write is dropped, no copy is written, and the F11 review reads the
file again; a run of item 8 that only reads keeps the file as unchanged. The unit
tests in `hem_run.rs` check the watch on Windows and the outcome of each check,
including a file that was not watched, on every platform.

The F11 tests in `crates/hiewbie/src/terminal/hem_tests.rs` drive the terminal
editor with keys. Windows CI runs them with the helper and the fixture: the
grant, the menu, byte input, the review, the edit as one undo step, and a stop
followed by a new run. Four tests use `HIEWBIE_HEM_XORBLOCK` and
`HIEWBIE_HEM_PEENTRY`, checked against the hashes in the reference record.
The portable macOS arm64 job supplies the modules and sets `HIEWBIE_HEM_PE_INPUT`
to the generated PE32 from `hem_windows_reference.pe_input()`. XorBlock 1.00
inverts 16 marked bytes with mask FF. PeEntryPointHere 1.05 changes the entry
RVA from 1000h to 1100h, changing just byte A9h. The tests check the original
bytes before review, the staged document, Undo, Redo and both cancel paths.
A renamed copy of the fixture
in the `Hem` folder plays a peer that F11 loads on request: refused, once, and
always allowed. With `HIEWBIE_HEM_CALCLUATOR`, `HIEWBIE_HEM_SCIVIEW` and
`HIEWBIE_HEM_HIEWLUA`, CalcLuator 1.02 runs from F11 with SciView and HiewLua
in the folder: F11 asks for each, both load, and SciView's window then waits
until the test stops the module. With `HIEWBIE_HEM_KIEWTAI`, kiewtai 0.5 parses a
PE32 file that the test generates: its MicrosoftPe fields show in the Hex view
in cyan and yellow, underlined, from `data1` at offset 2 to `numberOfSections` at
0x46, with the comment `MicrosoftPe.mz.ofsPe` at 0x3C; the MZ signature it checks
has no color. Closing the review keeps nothing, and F4 in a second run keeps the
colors, which then show without underline. The fixture's names and colors show,
stay after closing, are kept by F4, and go with F4 and F3 again.

The repository, packages and retained test artifacts exclude third-party
modules. The replay jobs fetch public inputs from the authors and check their
digests. The records are reference runs of hiewbie.
[Comparison with HIEW 8.63](#comparison-with-hiew-863) replays most of their
scenarios in licensed HIEW; other statements about what HIEW does with a module
are inferences from the module, its notes and the HEM SDK. [scripts/hem_windows_reference.py](../../scripts/hem_windows_reference.py)
checks the downloaded archives by SHA-256 and builds a kit for a Windows host.
The [HEM corpus](../hem-corpus.md) pins the same archives for the dosprog
modules, the GitHub releases they share, and later portable profiles;
[its results](../hem-corpus-results.md) record which of them work through the
helper, checked against values computed independently.
The kit generates its inputs: bytes 00..FF, a small PE32 program with fixed
bytes (an entry point that calls a function, two imports, relocations and a
checksum field), a copy of the helper with its PDB for DSymLoad, a ZIP, an ISO 9660 image with an El Torito boot catalog, a COFF
library and a decorated C++ name; the container's own 32-bit `version.dll`
serves as a file with a version resource. For a module with dialogs of its own,
the kit's `click.ps1` runs the editor in a console window and works the helper's
dialogs with window messages, by a plan per scenario: find a window, press a
button, pick tree and list items, type into a control and send it keys, read
controls, close the window. The record
keeps each step and the texts read, and compares them with values the script
computes.
[The reference record](../evidence/hem/windows-helper-reference.json) holds the
module and program hashes, the full reports, the changed bytes of each copy and
the files that the modules wrote. On Windows Server 2022 (build 20348.5499,
Hyper-V isolated container) with the x64 editor and the x86 helper, the input
files kept their hashes and:

| Module | Result |
| --- | --- |
| XorBlock 1.00 | XORs the marked block with the entered mask; the copy holds the expected bytes |
| PeEntryPointHere 1.05 | Sets the entry point to the cursor (file offset 500, RVA 1100); one header byte changes. Read-only files show its own message |
| SDK Sample1 and Sample3 | Menu with function keys, window, text input, wait loop, return offset; Sample3's sum matches an independent calculation |
| SDK Sample1 with Sample2 as a peer | Item 4 receives Sample2's gate, and Sample2 shows its own message through its own handle. Without the peer, the request is "not found" |
| Hashes 2.00 | CRC-32, MD5 and SHA-256 of the block match an independent calculation |
| CopyAs 2.00 | Its menu of the block in six notations appears |
| kiewtai 0.5 | Its MicrosoftPe parser comments and colors each field it parses. It leaves 115 comments, such as `MicrosoftPe._m_pe.coffHdr.machine`, and 114 colored ranges; a later field at the same offset replaces an earlier one. Its alternating white and light-blue backgrounds become yellow and cyan marks |
| SDK Sample2, HiewLua 1.02, SciView 1.02 on their own | Refused: they only serve other modules and run as peers. HiewLua loads its `HiewLua.dll` from the program folder |
| CalcLuator 1.02 | Alone, it reports that it cannot reach SciView. With SciView and HiewLua as peers and a console window, it receives both gates and shows its help in a SciView window. There `print(6*7, hiew.filesizelo, hiew.offsetlo)` and F5 print `42 256 0`, the editor's file size and cursor offset; `hiew.setoffset(64)` and `hiew.exit()` end the module with result 0 and the cursor offset 40 |
| EntropyAnalyzer 1.02, PInvoker 1.00 | Not loaded: the error names `MSVCR100.dll` and the Visual C++ 2010 runtime, which Server Core lacks. With the runtime, see below |
| pyhiew 0.30 | Not loaded: the error names `python27.dll` and a 32-bit Python. With Python, see below |
| PeVerify 0.43 | Its window lists what it checks in the PE header, such as a zero checksum. DEP is off: the module is packed with ASPack |
| Names PE (map) 1.30 | Asks for a map file next to the input; Esc ends it. DEP is off, as for PeVerify |
| PE Sniffer 1.02 | Loads `PESniffer.dll` from the program folder, reads its 638 signatures from `Signs.txt` there and shows its verdict for the file. DEP is off: the DLL has its entry point in its data section |
| WhereComesFrom 2.02 | Lists the 14 references it finds in the generated PE input as one menu, among them both calls to the function at 401040 and the import thunks. DEP is off, as for PeVerify |
| CheckSumAdjust 1.33 | On a copy of the generated PE whose CheckSum is set, it rewrites `TimeDateStamp` in the file and asks for a reload; the report says that the file changed, and the record lists the three bytes of `TimeDateStamp` that changed |
| LoadMapEx 1.00 | Asks for a map file, reports that it cannot load `pe.map`, and returns 0. It then makes a heap call that Windows reports as heap corruption, which the helper survives (see "Long lists and heap corruption") |
| Elevate 1.03 | Stops at its own breakpoint: it needs a console window. With a console window, it starts `"C:\probe\hiewbie.exe" /Oh=00000000 "C:\probe\data.bin"` with the `runas` verb and returns 1, and the editor ends normally. The container's account is already an administrator, so Windows asked nothing; the scenario stops the new editor. Before the helper named the editor to modules, Elevate started an elevated helper with these arguments, which exited at once |
| AddBlock 1.00, SubBlock 1.00 | Add or subtract the entered mask in the marked block; with mask 01 the copies hold the expected bytes |
| Marked bytes to C-Source 1.00 | Item 1, Byte, copies the block as C source to the clipboard, which the record does not show |
| Hiew Keyboard Helper | Lists keys in a menu; Esc gives its own "Action was cancelled." |
| FileWalker 1.12 | On the ZIP, lists both local headers, both central directory entries and the end record with their offsets; item 2 moves the cursor to the second local header at 42 |
| El Torito 1.00 | On the ISO, shows the boot catalog of sector 20 and its boot entry; item 3 moves the cursor to the boot image at A800 (RBA 21) in code mode |
| COFF Library Viewer 1.01 | Lists both symbols of the library with their member at 150; item 2 moves the cursor there in code mode |
| VerInfoX 1.00 | Shows the version resource of `version.dll` as a resource script in a window |
| DSymLoad 1.05 | Shows its options window. F12 loads the symbols of `symbols.exe`, a copy of the helper, from the helper's PDB next to it, and proposes 1,102 names; the record keeps the first 200. hiewbie refuses 18 more, each empty, longer than 160 bytes or with control characters |
| Map and Jump 1.00 | On the 256-byte input, reports that the file is too small. Its map needs 2 KiB or more and keys from the console, which `--run-hem` does not give it; F11 does (see [The console while a module works](#the-console-while-a-module-works)) |
| HashCalc 1.00 | In a console window, OK in its "Select Hash Algorithms" dialog takes the default algorithms, and its window shows MD2, MD4, MD5, SHA1, SHA256, SHA384, SHA512, CRC32 and CRC<T> of the block. MD5, the SHA digests and CRC32, which is CRC-32/MPEG-2, match an independent calculation. Closing the window ends the module with 0 |
| MSVC Demangler 1.00 | In a console window, its dialog shows the decorated name at the cursor, `?probe@@YAHH@Z`, and `int __cdecl probe(int)`. Closing the dialog ends the module with 0 |
| TempLuator 1.03 | With SciView and HiewLua as peers and a console window, End and Enter in its "Select Template" dialog pick the last of its 15 templates, `zip.lua`. HiewLua reads the file from SciView's window thread (see [Calls from other threads](#calls-from-other-threads)), and SciView shows the parsed ZIP: the CRC-32 and name of the first member match the archive. No one closes SciView's window, so the run stops after 30 seconds |

The kit also runs the modules of the dosprog.com collection that the old-dos.ru
mirror still serves. Their archives are RAR 2.0, which Python cannot unpack, so
the kit takes the unpacked modules with `--dosprog` and checks each by SHA-256;
the record lists the archive URLs and both hashes. Ten are packed with UPX and
PE_TIME with PECompact, and none is marked compatible with DEP. GOTO, PE_RWE,
PE_TAILS, PE_HINTS, PE_OVL, PE_ASLR, BLOCK, BL_MD5 and KBD_CYR could not be
downloaded.

| Module | Result |
| --- | --- |
| BASE64 1.00 | Copies the marked block as BASE64 to the clipboard and says so |
| BL_FILE 1.00 | Writes the marked block to the file it asks for; `00000000` holds the 64 marked bytes |
| CRACK 1.00 | Compares the file with `orig.bin` and writes `orig.bin.CRK`, which lists the three bytes that differ under the entered comment |
| CURSOR 2.00 | Before the helper offered HIEW's import layout, it returned -1 with "Unsupported version of HIEW32.EXE". Now Enable replaces `WriteConsoleOutputW` (see [Console imports](#console-imports)). `--run-hem` reports the hook, and on the probe screen the module adds 28h to the cursor row: 17h becomes 3Fh and the cursor cells 71h become 79h |
| Locate | Item 2 asks for a comment and adds the file name, the cursor offset and the comment to `Locate.txt` |
| MBYTES2 1.00 | Byte, then C, copies the block as C source to the clipboard |
| PE_SPLIT 1.00 | "split" writes the DOS stub, the four sections and a text map `pe.exe.pe` next to the input |
| PE_TAIL 1.00 | At an offset past the virtual size of `.text`, reports the tail of section 1 |
| PE_TIME 1.00 | "FileTime as LinkTime" sets the file time of its input to its TimeDateStamp. The bytes stay; the report says that the file changed on disk |
| PE_Win9x 1.00 | Proposes OS version 1.0 and subsystem version 4.0 in place of 6.0, two header bytes, and says "OSver/OSsub is set to 1/4" |
| SECTOR 1.00 | Not supported: it reads sectors of a disk, which needs administrator rights and raw disk access. In a container LogicalDrive C leaves an empty output file and a result of -1 |

[The runtime record](../evidence/hem/windows-helper-runtimes.json) comes from the
same script with `--runtimes`, in a fresh container of the same image. The kit
installs the Visual C++ 2010 SP1 runtime (x86), Python 2.7.18 (32-bit) and
Python 2.5.4 (32-bit) from their official installers, whose hashes and
Authenticode signatures it records, and puts pyhiew 0.30's `PyHiew` folder next
to `hiewbie.exe`. pyhiew 0.30 has a module for each Python version, and both
read that folder.

pyhiew 0.5.1 reads its scripts from the `pyhiew` folder next to the program that
loaded it, which is the helper. Windows names ignore case, so next to the main
programs that would be pyhiew 0.30's folder. The kit therefore puts a copy of the
editor and the helper in `py3`, with pyhiew 0.5.1 and its folder, and `tar` in
the container unpacks the official 32-bit embeddable package of Python 3.15.3
there. The package has no signature of its own; the record has the one of its
`python315.dll`.

| Module | Result with the runtime |
| --- | --- |
| pyhiew 0.30 | Its script browser lists the eight scripts of the `PyHiew` folder. `hello` shows its message. `PEiD` reads its signature file and checks the cursor offset of a PE file. `Decompress` takes the marked zlib stream, asks for a file name and writes the decompressed bytes, which match the compressed text |
| pyhiew 0.30, Python 2.5 module | The script browser lists the same eight scripts, `hello` shows its message, and `Decompress` writes the same bytes as the Python 2.7 module. A manual run before the install was refused with an error that names `python25.dll` |
| pyhiew 0.5.1 | Its script browser lists the 23 scripts of the `pyhiew` folder. The examples show messages and windows with function keys, read the first 16 bytes, take a string, show the HIEW and SDK versions the editor reports, show the file name, length and cursor offset, mark a block and run a menu. The names example adds two global names, one local name and two comments, and finds each name by its kind. Its counts read 1 local, 2 global and 3 in all; before [#560](https://github.com/stokaro/hiewbie/issues/560) each count answered the number of all names. The search example finds a run of CC bytes in a PE file at 421, the next match at 422, and searching backward from 422 finds 422 again: hiewbie counts a match that starts at the offset given, and HIEW's choice there has not been observed. `example_write` asks for confirmation; after F1, hiewbie proposes `TEST` at offset 0 and the copy has it. `Decompress` writes the same bytes as pyhiew 0.30's. `PEiD` finds no signature file, which the 0.5.1 archive does not include, and `EntropyView` reports that PyQt5 is not installed |
| EntropyAnalyzer 1.02 | With a console window, it finds the editor's window and starts its .NET viewer. Windows Forms then refuses a modal form outside an interactive desktop, and Server Core has no TrueType fonts, so the viewer reports "an [un]expected exception in managed code" in a message box. The record lists those exceptions from an ETW trace of the helper. Without a console window, it reports "Could not find Hiew console window handle", its own message for that case |
| PInvoker 1.00 | With a console window, it finds the editor's window and shows its warning about loading assemblies, owned by that window. A manual run with the warning turned off read a .NET assembly and failed to create its viewer: Server Core has no WebBrowser control |

At the time of this record no interactive Windows desktop was available. The
[desktop qualification](#desktop-qualification) later ran both viewers there.

### Packaged Windows ARM64 replay

The [ARM64 replay](../../scripts/qualify_windows_hem.py) runs on a separate
GitHub-hosted Windows ARM64 VM. It checks the guest and processor before
fetching either module. It verifies the archive checksum, build commit,
manifest digests and PE machine types for the ARM64 editor and i686 helper.
The test DLL travels separately. The editor must report HEM as unavailable
alone and limited after the helper is placed beside it, with no helper override.

The CLI must report the fixture crash and then produce a correct copy on the
next invocation. For XorBlock and PeEntryPointHere, the replay checks the
dialog exchanges and the entire output against the x64 helper record and the
previous licensed [HIEW 8.63 comparison](../evidence/hem/windows-hiew-comparison.json).
ConPTY drives F11 with real key records. Separate saves after Undo and Redo
must preserve or change exactly the expected bytes. Denying a grant, canceling
the mask or declining a new entry point must leave the file untouched. No
helper may remain after the editor exits. Only the structured results survive
the job. This comparison uses the recorded HIEW outputs on the same inputs.
It does not establish a licensed HIEW run on ARM64 or desktop module support.
The [first hosted run at `84373d01`](https://github.com/stokaro/hiewbie/actions/runs/49938749785/job/153940669871) passed all six scenarios on
Windows build 26200.

### Desktop qualification

The [Windows qualification ledger](../evidence/hem/windows-qualification/README.md)
records original modules run from F11 on an interactive Windows 10 desktop, in a
console window of the editor's own, by
[`hem_desktop_qualification.py`](../../scripts/hem_desktop_qualification.py).
Each module has a report, a machine-readable result, screenshots and a
screencast. The checks compare the module's output with values computed from
generated inputs, check cancellation in the consent dialog and a second run in
the same session, and check that the input file keeps its bytes. Elevate's run
denies the Windows UAC prompt. SECTOR ran on a disposable test machine, with
the owner's approval: as administrator it read sector 0 of drive C, and as a
standard user Windows refused it the drive.

## Comparison with HIEW 8.63

[scripts/hem_hiew_reference.py](../../scripts/hem_hiew_reference.py) replays
scenarios of the reference record in licensed HIEW 8.63 on a Windows host where
the operator supplies HIEW; nothing in the repository copies, hashes or packages
it. From the record and the kit that produced it, the script builds a kit with
the same inputs and modules and turns each scenario into keys: the start mode,
the block marked with `*`, the cursor, F11 and Enter, then the answers the helper
gave, such as a menu item, a mask in the hex field of a dual input, or text.
Each scenario runs in its own folder with an INI whose `HemPath` names only its
modules. Files that the helper's kit puts next to `hiewbie.exe`, such as
`HiewLua.dll`, `PESniffer.dll` and `Signs.txt`, go next to HIEW for the run.
[scripts/hiew_reference_probe.ps1](../../scripts/hiew_reference_probe.ps1)
runs HIEW in an 80×25 ConPTY and reads the screen after each key.

[The comparison record](../evidence/hem/windows-hiew-comparison.json) keeps for
each scenario the keys, the hash of the input afterward, the hashes of the files
the module wrote, the cursor offset after the module, and how many lines of the
texts in the helper's report HIEW showed. The helper ran in `C:\probe`, so the
scenario folder reads as `C:\probe\` before texts and written files are
compared. In a PE file HIEW shows the cursor as a local address, which the
script compares through the section table. HIEW clips a menu line at the width
of its frame and shows only the rows of a long list that the keys scroll to;
the record counts rows that were not scrolled to apart from missing ones. No
screen goes into the repository. `scripts/test_hem_hiew_reference.py` checks the
key plans and the reduction, and that the record's keys are the plans of the
reference record. The record names the commit of the helper record it compares;
a later helper record is compared only when HIEW runs again.

In a Hyper-V isolated container of the same image (build 20348.5499), 36 of the
37 replayed scenarios agree with the helper's record:

| What was compared | Scenarios |
| --- | --- |
| The same bytes in the file afterward | XorBlock, AddBlock and SubBlock with their masks; PeEntryPointHere's entry-point header edit; CheckSumAdjust, which writes the file itself; and every run that leaves the file as it was, including the canceled and declined ones |
| The same written files, with the folder read as the helper's | BL_FILE's `00000000`, CRACK's `orig.bin.CRK`, Locate's `Locate.txt`, and PE_SPLIT's DOS stub, four sections and `pe.exe.pe` |
| The same cursor offset after the module | Sample3's end of block, FileWalker at 42, El Torito at A800 and the COFF library viewer at 150 |
| Every line of the module's texts that HIEW's frames show | All 36, among them the versions in Sample1's first item, Hashes' digests, CopyAs' six notations, PE_TIME's dialogs, PE Sniffer's verdict with 638 signatures, CalcLuator's error without SciView, LoadMapEx's error, the KeyHelp list, and the first rows of WhereComesFrom, kiewtai and VerInfoX |

The first comparison found one difference: Sample1's first item showed "Hiew
8.63, SDK 0.52" in HIEW and "Hiew 8.63, SDK 0.54" with the helper, which offered
modules the SDK version of the header it was written from; the SDK ties 0.54 to
HIEW 8.86. Since [#570](https://github.com/stokaro/hiewbie/issues/570) the
helper reports 0.52, and the record compares the helper record made after that
change.

One scenario cannot be compared. HIEW 8.63 has no read-only session like
`--read-only`. With the file's read-only attribute set, HIEW wrote
PeEntryPointHere's three bytes into the file as it does without the attribute
and showed no message; the helper refuses the write, and the module reports
"File is read-only".

For the Hem2Hem pair both modules share one folder. F11 lists only Sample1:
Sample2 has no entry point of its own, and hiewbie refuses to run it alone for
the same reason. Sample1's item 4 then reaches Sample2 by name, as through
`--hem-peer`.

A module's text window, the `Window` service, shows as many lines as the
screen has rows less eight: 17 at 80×25 and 27 at 100×35. HIEW highlights the
current line in bright white and scrolls only when it leaves the window. PgDn
turns a page and puts the current line at the bottom; PgUp turns a page back
and puts it at the top. Home and End go to the first and last lines, and Left
and Right do nothing. The [window record](../evidence/hem/window-scroll-hiew-863.json)
keeps the first visible and current line after each key for VerInfoX's
28-line and 60-line windows, and the panel's geometry. hiewbie draws the window
the same way, and a unit test replays those keys
([#877](https://github.com/stokaro/hiewbie/issues/877)).

The script does not replay scenarios that need a module's own dialogs (HashCalc,
MSVC Demangler, TempLuator, CalcLuator with SciView), a runtime (EntropyAnalyzer,
PInvoker, pyhiew), raw disk access (SECTOR), a process that the module starts
(Elevate), HIEW's own process (CURSOR), or the names that DSymLoad proposes;
nor the runs that hiewbie refuses before a module starts: Sample2, HiewLua and
SciView on their own, and XorBlock without a block.

## Program path

A module runs in HIEW's process, and `GetModuleFileName(NULL)` names HIEW.
Elevate starts that program again with the `runas` verb and HIEW's
`/O<mode>=<offset> "<file>"` arguments; its Hem2Hem gate starts any program the
same way. Other modules look for files next to the program.

The editor gives the helper its own path in an environment variable, which the
helper removes before loading anything. After loading a module or a peer, and
before `Hem_Load`, the helper points the image's import address slots for
`GetModuleFileNameA` and `GetModuleFileNameW` at its own functions. For a null
handle, or the helper's own handle, they copy the editor's path with the same
truncation, result and last error as Windows; for other handles they call
Windows. Only the module images change. The DLLs a module loads, such as a
Python runtime, still see the helper, which lives in the editor's folder, so
paths relative to the folder do not change. A module that finds the function
another way, through `GetProcAddress`, also sees the helper.

This adds no access the module did not have: it could start the editor itself.
Windows asks the user through UAC before an elevated start, as it does for HIEW.

## Console imports

CURSOR and KBD_CYR change HIEW's screens and keys through HIEW's own imports
([#575](https://github.com/stokaro/hiewbie/issues/575)). Their code does this:

1. `GetModuleHandleA(NULL)` gives the program. They check its `MZ` and `PE`
   headers and require `IMAGE_FILE_32BIT_MACHINE`.
2. They read the import address slots of the first import descriptor.
3. They write the address of their own function into the slot that holds what
   their own import of the function resolves to: `WriteConsoleOutputW` for
   CURSOR, `ReadConsoleInputA` for KBD_CYR.

Both modules do this from `DllMain`, CURSOR again in its entry. Neither reads
HIEW's code or data. "Unsupported version of HIEW32.EXE" is what they report
when no slot changed.

The helper's own imports follow the linker's order and lie in read-only memory.
So before it loads a module, the helper points its import directory at a table
of its own, which the program header still describes as a PE import directory.
The table's first and only descriptor names `KERNEL32.DLL`, and its slots, in
writable memory, hold the addresses of `ReadConsoleInputA`,
`ReadConsoleInputW`, `WriteConsoleOutputA` and `WriteConsoleOutputW`. The
helper's own calls are already bound to its real imports and do not change.

After each call into the module, the helper compares the slots with the
addresses they started with and reports the changed ones with the return.

A module that hooked `WriteConsoleOutputW` or `ReadConsoleInputA` stays loaded
in its helper until the editor exits, as modules stay loaded in HIEW. Running it
again from F11 calls its entry in that helper, so CURSOR's Enable, Disable and
Mask, and KBD_CYR's choice of switch keys, act on the live hook.

After each frame, the editor converts the screen to `CHAR_INFO` cells, a UTF-16
character and a 16-color attribute each, the form in which HIEW writes its
screens. The helper writes those cells to the window of the shared console
through the hooked slot. The module changes the cells before it calls Windows.
hiewbie draws the Hex cursor in the colors of HIEW's cursor, blue on light gray
(71h), so CURSOR finds it. Colors of another theme, or RGB colors, become the
nearest of the 16 console colors. A write that fails or takes more than two
seconds unloads the module and says so.

`--run-hem` names the hooked functions as `hooks`. When the module hooked
`WriteConsoleOutputW`, it also passes a probe screen of 80 by 25 cells through
the hook and reports what changed as `screen_changes`. The probe goes to a
console screen buffer that is never shown, so it does not draw over the
shell.

Keys go the other way ([#598](https://github.com/stokaro/hiewbie/issues/598)).
KBD_CYR's replacement calls the real `ReadConsoleInputA` through its own
import, then changes the record it got. PECompact fills that import as the
module unpacks, outside the import directory of the file. So after `DllMain`,
the helper points the module's import of `ReadConsoleInputA` at a feeder of its
own: the slots of the module's import directory that hold the function's
address or, when none does, every aligned word of the module image that holds
it. The feeder returns the record that the editor passed, once, and calls
Windows for every other read, so a word that only looked like a slot changes
nothing.

While such a module is loaded, the editor takes each key record from the
console before it decodes it and sends it to the helper. The helper converts
the character to the console's input code page, as `ReadConsoleInputA` gives
it, calls the hooked slot, and converts the character that comes back. A
character the module did not change keeps the editor's UTF-16 unit. The editor
decodes the record it gets back as the key the user pressed; a key that the
module swallows does not reach the editor. A console with VT input reports a
key that types a character as the character alone, so the editor rebuilds the
press of the key that types it on the current keyboard layout, as HIEW's
console would report it. Modifier keys and keys that type nothing stay records.
A key that the module does not return within two seconds unloads it, and the
key goes on unchanged.

HIEW draws a module's dialogs and reads their keys inside the module's call, so
they pass through the module's hooks too, even in the run that installs them
([#600](https://github.com/stokaro/hiewbie/issues/600)). Before each request
to the editor, the helper reports the hooks the module has installed so far,
if they changed. While the module waits for the user's answer, the editor
passes the frames of the dialog and the keys it reads through the module, and
the helper serves them inside the call. While the module works,
nothing passes through it, since it could not answer.

`--run-hem` passes eight probe key records through a hooked
`ReadConsoleInputA`: F down and up, Left Ctrl down, Left Shift down and up,
Left Ctrl up, then F down and up again. It reports the records the module
changed as `key_changes`.

The review after such a run says that the module stays loaded and that every
screen or every key passes through it. A resident module sees every screen and
every key until the editor exits, passwords typed into the editor included; it
already runs with the user's rights, and could read the shared console by
itself while it runs. At most eight modules stay loaded at once.

hiewbie loads a module only after the user picks it and grants it. HIEW loads
every module of its folder at F11, so there both modules replace their slots
before the user picks one. Both modules keep their settings in an `.ini` file
next to the program that `GetModuleFileNameA(NULL)` names. That is the editor
or the helper, depending on when the module asks (see
[Program path](#program-path)); a package keeps both in one folder, and the
runs below found `cursor.ini` and `kbd_cyr.ini` there.

In licensed HIEW 8.63, CURSOR's Enable adds 28h to the attributes of the cursor
row in Hex mode, and Down moves the highlight; loading the module without
Enable changes nothing. hiewbie's cursor row has the same attributes, cell for
cell. With KBD_CYR's switch set to Ctrl+Shift, Left Ctrl+Shift and then F in
the text column of Hex edit mode write A0h, the CP866 code of the Cyrillic
letter on that key, in HIEW 8.63 and in hiewbie; without the switch HIEW writes
66h. A second Left Ctrl+Shift turns the translation off again in both. Running
CURSOR again and picking Disable gives the cursor row its own attributes back
in both, and the row stays so as the cursor moves. While the menu of the
second run is open, the row stays masked in both.
[The record](evidence/hem/console-hooks.json) lists both programs.

## Shared console

A module runs in HIEW's process and shares HIEW's console. EntropyAnalyzer and
PInvoker depend on it: they read the console title and look up the top-level
window with that title, and show their viewers over it. The helper therefore
shares the editor's console. Only an editor without a console starts it without
a window, since Windows would otherwise open a console window for it.

Sharing the console adds no access the module did not have: native code can
attach to its parent's console by itself. It does let a module write to the
screen, so the editor repaints the whole screen when a module ends. Ctrl+C and
Ctrl+Break belong to the editor, and the helper ignores them. The module also
sees the editor's console title. A console without a window, as in a service or a
container, gives the modules nothing to find, and they report it as they would
in HIEW.

## Program folder

HIEW keeps modules in `%HIEW%\Hem` and their companion DLLs, settings and
scripts next to `hiew32.exe`. Modules find them there because HIEW is the
process that loads them. For the helper, its own folder next to `hiewbie.exe`
plays that role. The helper adds it to the DLL search path, after the module's
folder and before the system folders, and the current directory is no longer
searched. When Windows cannot load a module (error 126), the helper reads the
import tables of the module and of companion DLLs it finds in those two
folders, and names each DLL that it cannot find, with the runtime that
provides well-known ones.

## Hem2Hem

A module asks for another module's gate by its short name and then calls the
gate itself, with a pointer of its choice. HIEW loads every module in its `Hem`
folder at startup, so any of them can answer. The helper loads only the module
to run and the peers that the user names with `--hem-peer`. Each peer is native
code, and loading a module because it sits in the same folder would run code
the user did not choose.

In F11 the helper also asks the editor when a module requests a gate that no
loaded module offers. The editor looks in the `Hem` folder for a file whose name
without `.hem` matches the short name, ignoring ASCII case: `SciView.hem` for
"SciView". A file with a saved grant loads at once; any other needs the user's
answer in a dialog that names the asking module, the file and its SHA-256. This
keeps HIEW's result, the gate is there when asked for, without running code the
user did not choose. File names stand in for short names because a short name is
known only after the module's load code ran. CalcLuator, TempLuator and the
modules they call match; the SDK's Sample2 registers "Sample TWO" and needs a
rename. A loaded file that registers a different short name stays loaded until
the run ends, and the request gets "not found" with a note. If the run turned
DEP on, a peer that is not marked compatible with it is refused with a note:
Windows does not let a process turn DEP off again. `--run-hem` loads only the
peers named with `--hem-peer`.

Peers load in the same process after the module, in the order given, at most
16. Each receives its own handle (2, 3 and so on) and may register only a
Hem2Hem gate. The gateway accepts packets from any loaded handle. A request for
a gate gets the gate of the loaded module whose short name matches without
regard to ASCII case, "the other module offers no gate" when that module
registered none, or "not found". The editor records each request and its
status in the report. The call itself runs inside the helper, so a peer's
gateway calls are part of the same invocation: its questions reach the user and
its writes join the proposed edit. Peers unload after the module, in reverse
order.

A module that neither calls the gateway nor returns for 120 seconds, or the
time given with `--hem-timeout`, is stopped. TempLuator does this when its
result stays in a SciView window that no one closes. The report keeps the questions,
the Hem2Hem requests and the notes, has no result, and the writes are dropped.

## Calls from other threads

A module may call the gateway from a thread it started. TempLuator runs its
template inside SciView's window, and HiewLua reads the file for it from that
window's thread with TempLuator's handle. The gateway state therefore belongs
to the helper process, not to the thread that called the module. One thread at
a time holds it for a whole call, so a request to the editor and its reply never
mix with another thread's; the thread that holds it may call again, as a menu's
line function does. A call from another thread waits while a call is in
progress, including one that waits for the user. The helper reads the editor's
next message the same way, so a call from a module's thread after the module
returned waits for that message. Once unloading has begun, the editor answers
such a call's questions with an error.

## Names and colors

Modules that parse a file label what they find: kiewtai comments each field and
colors its bytes. HIEW adds such labels to its names list at once. hiewbie shows
them at once too, but as marks of the run, and stores nothing in the annotation
sidecar without the user, the same rule as for
[extension findings](0008-wasm-plugin-runtime.md).

A global offset is a file offset. A local one goes through the same map as
Local2Global, so in an executable it is a virtual address (or an RVA, below the
image base) and in a raw file it is the offset. Each byte has at most one name and one comment; a new one replaces
the module's earlier one. Lookups (get, count and find) see the module's own
entries first, then the user's names and comments that are not stale. A module
can delete or clear only its own entries; a request to delete one of the user's
gets an error status and a note. Text follows the annotation limits: at most 160
bytes, no control characters, trailing spaces removed. A run keeps at most
16,384 names and comments and 1,024 colors, the limits of the sidecar.

ColorMarker gives an offset, a length up to 0xFFFFFF and a console attribute
byte; a length of 0 removes the color that starts at the offset. Ranges past the
end of the file are refused. hiewbie marks bytes in four colors, so the
background nibble picks one: blue and cyan backgrounds become cyan, green stays
green, red and magenta become magenta, and black, brown, gray and white become
yellow, the default highlight. The report keeps the byte the module gave.

`--run-hem` loads the sidecar so that lookups see the user's names; a sidecar
for another revision is skipped with a note. The report lists what the module
proposes only when it returns without an error.

In F11 the results of a completed run become extension marks of the owner
`hem:` and the module's short name, bound to the revision the module saw. A
colored range is a mark without a label and a name or comment one at its byte, so
a view takes the color of the shortest colored mark and the label of the shortest
labeled mark over a byte: a name inside a field does not hide the field's color.
Marks never change the document. They go when the document changes, when another
extension shows marks, or when F3 hides them, and only one run's marks show at a
time. A run that fails, crashes or is stopped shows nothing.

F4 keeps the results as annotations of the same owner: names and comments at
their byte, colors over their range. They go into the sidecar with the user's
next save, and leaving asks first, as for other unsaved annotations. F4 on the
same results removes them; F4 on other results of the same module replaces
them. The user's entries and those of other extensions stay: a byte with
another name or comment keeps it, and the user's colors come before the
module's, whatever their order. Keeping is all or nothing: a result past the
limits, or a document that changed after the run, leaves the annotations as they
were and says why. The owner is checked when the sidecar loads: `hem:` and 1 to
15 printable ASCII characters, other characters of a short name becoming `_`.
One run shows at most 16,384 names and comments and 1,024 colors, so the editor
holds up to 17,408 marks for one extension.

An edit and colors from one run work together when the results are kept first:
F5 applies the edit as one undo step, which changes the revision, so the marks
hide and F4 refuses afterward. Undo and Redo do not touch kept annotations.

The shared core takes the colors as an `ExtensionMark` with an empty label and a
color, so the portable HEM runtime of #517 can use the same marks and keeping.

## Data execution prevention

Modules written for HIEW's 32-bit process often predate DEP. Before this rule,
PeVerify, Names PE (map) and WhereComesFrom failed in DllMain (error 1114): ASPack
leaves none of their sections executable and starts them from its own. PE
Sniffer reported that it could not find `PESniffer.dll`, whose entry point is in
its data section. They are published as HIEW modules; that HIEW runs them only
without DEP follows from their headers and was not observed.

The helper is linked without the DEP-compatible mark, so DEP is not yet fixed
when it starts. Before it loads anything, it reads the headers of the module and
of every peer. When all carry `IMAGE_DLLCHARACTERISTICS_NX_COMPAT`, it turns DEP
on for good, as before. Otherwise it turns DEP off for that run and sends a note
that names the file without the mark; a system policy that keeps DEP on is
reported the same way. The F11 grant dialog says it before the first run.

This follows the rule Windows applies to programs: the mark is the author's
statement that the code runs with DEP. Most published modules lack it, the HEM
SDK samples, XorBlock and PeEntryPointHere among them, so most runs are without
DEP, which is what their headers ask of HIEW's 32-bit process. Two alternatives were rejected. A
heuristic on section flags would miss companion DLLs, which a module loads after
the decision, as PE Sniffer does. Turning DEP off for every module would drop a
mitigation that marked modules ask for. DEP is not containment either way: the
module runs as native code with the user's rights.

## Long lists and heap corruption

WhereComesFrom lists every reference in a file as one menu. For the generated
PE input that is 26,717 lines or more; the helper refused menus over 4,096 lines,
and the module, which does not check the error, then crashed with an access
violation in its own code (WhereComesFrom.hem+1F18). Menus and windows now take up to 65,536 lines and 4 MiB of text, and the
frame limit grows to match. Both limits keep the editor's memory bounded.

After it fails to load a map file, LoadMapEx makes a heap call that Windows
reports as heap corruption (C0000374). Windows ends a 32-bit process on heap
corruption when the executable's major subsystem version is 6 or higher, and
the linker sets 6 by default; DLL versions do not count. The helper is therefore linked with subsystem version 5.01: the heap
call fails, and the module goes on. As with DEP, this drops a mitigation that
the module could defeat anyway, since it runs with the user's rights. The
fixture frees a pointer into the middle of a block: the old helper ended with
C0000374, the new one returns 0 from HeapFree. Windows CI runs both fixture
cases.

## F11 and the grant

The editor lists the `.hem` files of the `Hem` folder next to `hiewbie.exe`, as
HIEW scans its own folder, but loads none of them until the user picks one.
Loading runs the module's code, and HIEW's load-everything startup would run code
the user never chose. The first run of a file asks for a grant that names its
SHA-256 and says plainly what the helper does not do: it does not contain the
module, which runs with the user's rights. "Run once" lasts for that run;
"always" saves the hash, so a changed file asks again. No grant covers the
document: the edit and the names a module proposes wait for the same review as
in `--run-hem`, and the edit applies as one undo step.

## The console while a module works

In HIEW a module runs in HIEW's thread, so nothing else draws or reads keys
while it works. Some modules depend on that: Map and Jump 1.00 opens `CONIN$`
and `CONOUT$`, draws a map of the file with WriteConsoleOutputA and reads arrow
keys and Enter with ReadConsoleInputA. An editor that went on drawing a running
dialog and reading keys would paint over the map and take the keys.

So while a module works and asks nothing, the editor lends it the console: it
neither draws nor reads input, and it turns VT input off, because a module asks
for virtual-key codes and VT input would queue escape sequences instead. The
loan starts before the module loads, so the module cannot draw before the
editor has stopped. When the module asks something, the editor keeps the
module's console modes and the visible screen, takes the console back, shows
the dialog, and restores both before it sends the answer; HIEW likewise restores
what its dialogs covered. A wait message from MessageWaitOpen is still drawn.
When the module ends, the editor restores its own modes and redraws.

In Windows Terminal the queue can still contain the encoded release of
the key that granted the loan. After changing input modes, the editor
hands back the queued win32-input-mode sequences as native records, using
the same bounded conversion as at exit. A release whose press the editor
already consumed stays out of the module's input. This happens before the
helper starts and again before each answer that resumes the loan.
[The Windows Terminal regression](../evidence/terminal-acceptance.md#first-hem-key-in-windows-terminal)
exercises both transfers.

The editor cannot watch for Escape without taking keys from a module that reads
them. It looks at the queue without reading it instead. IsKeyBreak reports an
Escape that waits there and consumes it, as HIEW's check of the keyboard does.
An Escape that no one reads for half a second is the editor's: the module is
not reading keys, so the editor asks it to stop and shows the run, and a second
Escape ends the helper. The editor sets no time limit, because a module may wait
in a window of its own that the user is looking at.

`windows_hem_module_has_the_console_while_it_works` checks this in ConPTY on
Windows CI with fixture item 16, which draws on every row, reads a key from the
console, asks through the host and checks that its drawing came back. The
same test stops a silent module with an unread Escape and lets IsKeyBreak see
one. Before the loan, the fixture reported its drawing lost. With Map and Jump
from <https://www.hiew.ru/files/MapAndJump.zip> supplied in
`HIEWBIE_HEM_MAPANDJUMP`, another test opens a 1 MiB file in code
mode and then in hex mode, waits for the map, presses Down and Enter, and sees
the editor at 0x10000 in the same mode: the map shows 64 blocks of 1 KiB a
row, and block 64 starts there. For a file under 2 KiB Map and Jump shows a
message and draws no map. A crash, a protocol error or
a stop drops the module's writes, and the next run starts a new helper.

## Consequences

- The Windows x64 and ARM64 archives carry the x86 helper next to
  `hiewbie.exe`; each manifest row names it, and packaging checks its header
  and imports and records its notices. The native ARM64 runner builds and
  executes the helper with the generated HEM fixture through the ARM64 editor.
  [Release qualification](../build-and-release.md#release-candidates) also
  runs the generated fixture from outside both final ZIPs and checks that
  each extracted editor finds its sibling helper on the minimum Windows VM.
  The [packaged replay](#packaged-windows-arm64-replay) exercises the unchanged
  XorBlock and PeEntryPointHere binaries under [#572](https://github.com/stokaro/hiewbie/issues/572).
- F11 loads a Hem2Hem peer only when a module asks for it, and only a file with
  a grant or the user's answer. Loading every granted module as a peer, as HIEW
  loads its folder, would run each one's load code on every run.
- The terminal dialogs, the review and the F11 rows serve the shared request
  types, so the portable backend in #517 can reuse them.
- Other platforms cannot load these DLLs. The portable research in
  [#159](https://github.com/stokaro/hiewbie/issues/159) can reuse the gateway
  semantics through the same request and reply types.
