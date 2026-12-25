# Example analysis plugins

Most modules use plugin ABI 1, described in
[ADR 0008](../../docs/adr/0008-wasm-plugin-runtime.md#production-analysis-abi),
and contribute ordinary editor commands. `byte-map`, `entropy-map`, and
`same-bytes` use plugin ABI 2 for resident views. `chip8-decoder` uses plugin
ABI 2 for the `decoder` contribution point of
[ADR 0015](../../docs/adr/0015-extension-contribution-points.md): it adds an
instruction set to Code view. `opcode-table` uses the same point with a file
of yours that describes the instructions. `banked-map` uses the `address-map` point of the
same ADR: it gives the editor the CPU addresses of a cartridge.
`header-fields` uses its `format-view` point: F8 shows its screens of a header,
and F3 changes a field through a reviewed edit. `tile-pixels` uses its
`pixels` point: a resident view draws tiles, and a digit changes a pixel
through a reviewed edit. The
`base64-decoder` service
has no standalone user action; its consumer contributes the command. The
integrated contract is specified by
[ADR 0013](../../docs/adr/0013-integrated-plugin-workflows.md). Each directory
holds Rust source, a schema 4 authoring `.manifest`, and one ready-to-load
binary `.hxe` containing both the compiled module and its metadata.
[Extension coverage](../../docs/extension-coverage.md) says what a module can
do and what it still cannot.

**Open a plugin's README below for its own download links, suitable input,
step-by-step native and browser instructions, and command-line examples.** The
modules are already built; you do not need Rust to try them. The browser's
initial Extensions list does not include these examples: load the ones you want.
Each of the 30 guides also includes a native terminal GIF and its original
asciicast recording. [Recording instructions](../../docs/plugin-demos.md)
describe the generated inputs, checks, and how to regenerate the complete set.

| Plugin | Input | Reports |
| --- | --- | --- |
| [banked-map](banked-map) | The whole file | The CPU addresses of BNK1, a toy cartridge format, for Goto with a leading dot, Entry, the branch targets of Code and the history: a fixed bank, a switchable slot with its banks, a mirror and the NMI, RESET and IRQ vectors. Its manifest has `contributes=address-map@2` and an `address-space=` line. Shift+F8 lists the banks and vectors; `analysis.select-bank` shows another bank. The `extension.banked-map.layout` command lists the map as rows |
| [base64-decoder](base64-decoder) | A request of another module | Nothing to you: it provides the service `base64` version 1 to other modules; its manifest has `input=request` and a `provides=` line |
| [base64-text](base64-text) | 64 KiB from the cursor | The `extension.base64-text.inspect` command lists Base64 text and what it decodes to, with the service of `base64-decoder`; `ready` applicability disables it until that dependency is loaded |
| [block-sum](block-sum) | The marked block | The `extension.block-sum.checksum` command opens a choice of CRC-32, CRC-16, Adler-32, the sum or the XOR of the bytes |
| [byte-map](byte-map) | The whole file | The `extension.byte-map.open` command opens a resident map: zeros, text, other data and dense data, such as compressed bytes. Each character goes to its own part of the file. `+` and `-` zoom at the selected character, and the ABI 2 size subscription redraws after a resize |
| [chip8-decoder](chip8-decoder) | The bytes that Code view shows | The CHIP-8 instruction set as the Code architecture `chip8-decoder.chip8`, with the COSMAC VIP and SUPER-CHIP 1.1 profiles and jump-table targets for `JP`, `CALL`, skips and `LD I`. Its manifest has `contributes=decoder@1`, `decoder=` and `cpu=` lines. The `extension.chip8-decoder.listing` command lists the instructions of the marked block |
| [command-menu](command-menu) | 64 KiB from the cursor | The `extension.command-menu.open` command opens a menu of editor commands. Each row names one in a `C - -` record, and the editor runs it after the view closes |
| [copy-as-c](copy-as-c) | The marked block | The `extension.copy-as-c.copy-as-c` command produces the block as a C array in text that you can save to a file; its manifest declares `output=text` |
| [dwords-in-range](dwords-in-range) | 64 KiB from the cursor | The `extension.dwords-in-range.find` command finds 32-bit values between two entered bounds, for example addresses that point into one section; its manifest has two `argument=` lines |
| [entropy-map](entropy-map) | The whole file | The `extension.entropy-map.open` command opens a resident entropy map whose rows recalculate after document edits or resize. Its initial `run=long` invocation reports progress and early rows |
| [file-diff](file-diff) | The whole file | The `extension.file-diff.compare` command compares another selected file at the same offsets, with navigable differences and F3 marks. The other file can have 64 MiB; its manifest has a `large-file` argument and reads both files in parts |
| [header-fields](header-fields) | The header of the whole file | F8 screens of HDF1, a toy header format: the fields with their offsets, a page of flag bits and a checksum page. F3 enters a new value for a number, bits, text or choice field; the module proposes the field and the checksum, which you review as one edit. Its manifest has `contributes=format-view@2` and `capability=edit`. The `extension.header-fields.fields` command lists the fields as rows |
| [hex-to-bytes](hex-to-bytes) | The marked block | The `extension.hex-to-bytes.decode` command proposes the bytes spelled by hexadecimal text in place of the block, making the file shorter; its manifest declares `capability=resize` |
| [int3-runs](int3-runs) | 64 KiB from the cursor | The `extension.int3-runs.find` command reports runs of four or more 0xCC bytes, which compilers use as padding between functions |
| [int3-to-nop](int3-to-nop) | The marked block | The `extension.int3-to-nop.replace` command proposes 0x90 (NOP) in place of Int3 padding runs; its manifest declares `capability=edit` |
| [known-file](known-file) | The whole file | The `extension.known-file.lookup` command asks whether a hashlookup server knows the SHA-256 of the file. The editor shows the request and sends it only after consent; F5 repeats the lookup |
| [file-type](file-type) | The whole file | The native `extension.file-type.identify` command asks `file` or Detect It Easy's `diec` to identify a temporary copy with pending changes. The editor shows the declared command before consent; browsers cannot start the tool |
| [library-symbols](library-symbols) | The whole file | The `extension.library-symbols.inspect` command lists symbols of a static library and their defining members. Its initial argument and F5 both filter the stable result view without changing the library |
| [mz-header](mz-header) | 64 KiB from the cursor | A view of the DOS header fields and, when `e_lfanew` points inside the input, the PE signature and COFF file header; Space or Enter on a section title folds the section, F5 and F6, from `key=` lines of the manifest, fold and unfold both, and the next run starts the same way because the manifest declares `storage=private`; each field row goes to its bytes, one row decodes the DOS program, and one marks the PE header as a block. The two signatures are also findings |
| [names-to-header](names-to-header) | The whole file | The `extension.names-to-header.export` command produces current Names as exact C `#define` text for copy or save; its manifest declares `reads=names` and `output=text` |
| [nm-names](nm-names) | The whole file | The `extension.nm-names.import` command maps addresses from selected `nm` output with `reads=image`; F4 explicitly keeps non-colliding suggestions in Names |
| [opcode-table](opcode-table) | The bytes that Code view shows | An instruction set that you describe in a text file, with one line for each instruction of 1 to 8 bytes, as the Code architecture `opcode-table.table`. The editor asks for the file, and the record at the cursor is number 0. Its manifest has `contributes=decoder@2` and a `config=` line. The `extension.opcode-table.usage` command counts how many records each line describes |
| [pattern-list](pattern-list) | 64 KiB from the cursor | The `extension.pattern-list.find` command reports byte patterns from a selected text file, one `name: 55 8B ?? 5D` in each line; its manifest has a `file` argument |
| [pe-checksum](pe-checksum) | The whole file | The `extension.pe-checksum.inspect` command shows whether the PE header checksum is correct or proposes the four correct bytes. Its form has a choice argument and the manifest declares `capability=resize` |
| [pe-time](pe-time) | The whole file | When the linker wrote a PE file. One row gives the file this time as its modification time, another one opens the description of the field in the web browser; the editor asks before both. Its manifest has a `link=` line and `writes=modified-time` |
| [png-chunks](png-chunks) | The whole file | The chunks of a PNG image with their size, and whether the CRC is correct. Each row goes to its chunk, and F3 shows the length, the type and the CRC of each in a color of its own; it uses `K` records. Its manifest has a `format=` line, so F8 opens it |
| [same-bytes](same-bytes) | The whole file | The `extension.same-bytes.open` command keeps a resident list of copies of the four bytes at the cursor within 32 KiB on either side, updating after cursor moves and document edits |
| [section-entropy](section-entropy) | The whole file | The sections of an executable with their address, size and entropy; each row goes to its section, and high-entropy sections also appear as findings. High entropy alone does not establish compression or encryption. The editor gives it the sections, because its manifest declares `reads=image` |
| [tile-pixels](tile-pixels) | The tiles of the whole file | The `extension.tile-pixels.tiles` command opens a resident view that draws the 1-bit and 2-bit tiles of PXT1, a toy format whose 2-bit tiles have the layout of NES CHR tiles. The arrows or a click select a pixel and Enter goes to its tile; a digit sets the pixel, and the module proposes the changed bytes, which you review as one edit. Its manifest has `contributes=pixels@1` and `capability=edit` |
| [zip-entries](zip-entries) | The whole file | The entries of a ZIP or ZIP64 archive with their size and method; each row goes to the local header, and `n` and `p` show the next and previous page. It reads archive metadata without decompressing or extracting entries. Its manifest has two `format=` lines, so F8 opens it for an archive |

## Get the plugin files

Download one `<plugin>.hxe` file from its directory. It contains the compiled
WebAssembly module and its schema 4 metadata in the `hiewbie.manifest` custom
section. No companion file is needed.

Use the link in the plugin's README, open the file's GitHub page, and choose
**Download raw file**. You can rename the download while keeping the `.hxe`
suffix. If you have cloned the repository, the file is already in
`examples/plugins/<plugin>/`. The adjacent `.manifest` is source metadata for
authors and is not loaded by the editor.

The file you want to inspect is a separate file. Open that in Hiewbie, then load
the plugin through **Extensions**. For example, `program.exe` is the input and
`mz-header.hxe` provides its header viewer.

Permissions belong to the plugin identity and the SHA-256 of the entire `.hxe`.
Renaming an unchanged file preserves its identity. Rebuilding the code or
changing embedded metadata creates a new digest and requires a new permission
decision. An old text `.hxe` or a bare `.wasm` is not an installable extension.

## Run

### Native terminal

Install an example once with F11 or Ctrl+N, F2, and its `.hxe` path. For
`int3-runs`, use `examples/plugins/int3-runs/int3-runs.hxe`. Return to the
editor, press **F1**, then
**/**, enter `extension.int3-runs.find`, and press Enter. Enter on a finding
jumps to it. Later sessions discover installed native contributions when the
normal command index first opens; F11 is still the management and explicit-run
route.

To try the view example, open a PE or DOS executable with the cursor on its
`MZ` signature, load `mz-header/mz-header.hxe`, and run **MZ and PE
headers**. Space or Enter on **DOS header** folds that section, Enter on a
field row goes to its bytes, and Tab shows the two signature findings.

To try the edit example, mark a block in Hex or Decode with `*` at both ends,
load `int3-to-nop/int3-to-nop.hxe` the same way, and run **Int3 padding to
NOP**. Enter applies the proposed bytes, F9 saves them, and Escape discards
them.

For automatic discovery, see the
[native extension directory](../../docs/commands.md#installed-extensions).
The catalog accepts up to 64 local extensions, in addition to its two bundled
entries. All examples and plugins of this repository fit in one directory.

After registration, a contributed command uses the ordinary command index:
press **F1**, then **/**, type its `extension.<plugin>.<command>` ID, and press
**Enter**. Every non-service example guide documents its exact ID and workflow;
`base64-decoder` deliberately remains a service reached through the
`base64-text` consumer. F11 remains the load, reload, unload, and explicit-run
route; it is not required for everyday command dispatch. The compact native
terminal has no separate application or pointer-context menu, so the searchable
index is the keyboard route for `main` and `context` placements. The
`command-menu` example also suggests **Alt+Shift+G**; built-in bindings keep
priority, and the command index remains the fallback.

### Browser

1. Open [online.hiewbie.com](https://online.hiewbie.com/) and use **Open local
   file** or **Open** to choose the file you want to inspect. Choose a file of
   the kind listed in the plugin's README; the built-in ELF sample, for example,
   does not contain MZ/PE headers or PNG chunks.
2. Click **Extensions**, then **Load extension**.
3. Select one `.hxe`, for example `mz-header.hxe`, and click **Open**.
4. Run the stable `extension.<plugin>.<command>` identity from the ordinary
   **Tools** menu, the byte/instruction context menu, or **Commands → Advanced
   commands**. Fill requested values when its task form appears. A result row
   navigates to its bytes. `command-menu` also demonstrates the same command
   through its **Alt+Shift+G** shortcut suggestion.

Resident views stay beside the editor; **← Editor** or Escape
returns focus, the filename-bar toggle focuses the view again, and **×** closes
it. Escape closes a one-shot result; invoking its command again starts a fresh
run with the remembered values that the manifest permits. Unloading an
extension removes its commands, views, jobs, and owned transient marks.

Load one `.hxe` per chooser operation. To use
[Base64 text](base64-text/README.md), load its
[decoder service](base64-decoder/README.md) first, then load Base64 text in a
second operation. Each extension is self-contained; the separate decoder is a
declared service dependency used by this particular example.

Block plugins need a completed block in **Hex** or **Code**: move to its first
byte, press `*`, move to its last byte, and press `*` again. Extensions are
unavailable during an edit or search. Edit plugins first show a proposal;
**Apply** stages it, F9 saves the session, and **Download copy** lets you keep the
result as a local file. Output plugins such as
[Block as a C array](copy-as-c/README.md) instead offer **F2 Save** followed by
a download link for their generated text.

[File type](file-type/README.md) needs a native external program and does not run
in the browser. The [PE linker time](pe-time/README.md) viewer works there, but
cannot change a local file's modification time. The individual guides describe
these and other plugin-specific limits.

## Demonstrations

### Native terminal

![MZ and PE headers in native Hiewbie](mz-header/native-demo.gif)

This example is one of the 30 native Linux x86_64 PTY recordings. The
application was built from
[`1baa472`](https://github.com/stokaro/hiewbie/commit/1baa472866b492997113ecf93710fcbff73cbece).
It loads `mz-header` for a generated PE sample, browses the DOS and PE/COFF
fields, folds and unfolds sections, marks both signatures, and jumps to the
PE signature at `0x80`.

The GIF renders actual terminal output with action captions and reading-time
holds. The sample file remains unchanged. The
[original terminal recording](mz-header/native-demo.cast) and
[capture metadata](mz-header/native-demo.json) are beside the plugin.
Replay it from the repository root with:

```sh
asciinema play examples/plugins/mz-header/native-demo.cast
```

### Browser engine

![MZ and PE headers Wasm plugin demonstration](hiewbie-wasm-plugin.gif)

The animation shows the real Wasm plugin running on the browser engine at
commit `ead58e9`, with its output rendered into demonstration frames.
It is not a direct screen recording of the browser UI, and it predates the
folding sections.

For the document example, open a ZIP, JAR, APK, DOCX or self-extracting archive,
load `zip-entries/zip-entries.hxe` and run **ZIP entries**. The cursor position
does not matter. Once it is loaded, or installed in the extension directory, F8 opens it
for a file that starts with a ZIP signature.

To keep a matching-byte tool open, load `same-bytes/same-bytes.hxe` and run
`extension.same-bytes.open` from the command index. Move over a pointer or
constant in Hex or Decode: the resident list updates and stays available while
the editor has focus. Close the resident view to disable it for that document.

To try the edit example, mark a block in Hex or Decode with `*` at both ends,
load `int3-to-nop/int3-to-nop.hxe` the same way, and run **Int3 padding to
NOP**. Enter applies the proposed bytes, F9 saves them, and Escape discards
them. `hex-to-bytes/hex-to-bytes.hxe` works the same way on a block of text such as
`4D 5A 90 00`, and its review also says that the bytes after the block move.

For the output example, mark a block, load `copy-as-c/copy-as-c.hxe` and run **Block
as a C array**. F2 asks where to save the text.

For the example with values, load `dwords-in-range/dwords-in-range.hxe` and run
**Dwords in a range**. Enter the lowest and the highest value, for example the
first and the last address of `.rdata`, and press Enter.

For a value from a list, mark a block, load `block-sum/block-sum.hxe` and run
**Checksum of the block**. Left and Right choose the checksum. F1 explains them with the
`help=` lines of the manifest.

To use your names outside the editor, add some with Shift+F12 in Hex, load
`names-to-header/names-to-header.hxe` and run **Names as a C header**. F2 saves the
header. From the command line the module gets the names you saved with Ctrl+F10
and Enter.

To find packed or encrypted parts of a file, load
`entropy-map/entropy-map.hxe` and run `extension.entropy-map.open`. A large file
takes a while. Each part appears when it is done; Escape stops the run and
keeps the parts so far. The resident map recalculates after edits.

To read a CHIP-8 program in Code, load `chip8-decoder/chip8-decoder.hxe`,
press Ctrl+A, choose `chip8-decoder.chip8` with **8**, press **V** and enter
`200` as the raw base, then press Enter. The architecture leaves the list when
the plugin unloads.

To read code of a machine that has no plugin, describe its instructions in a text
file as the [guide](opcode-table/README.md#write-a-table) says. Load
`opcode-table/opcode-table.hxe`, go to the first instruction, press Ctrl+A, choose
`opcode-table.table`, press Enter and enter the path of the text file.

To read a banked cartridge with its own addresses, open a BNK1 file, load
`banked-map/banked-map.hxe`, press F5 and enter `.F000`. Shift+F8 lists the
banks; Enter on one shows it at 8000. Unloading the plugin makes the file raw
again.

To change a field of a header through its plugin, open an HDF1 file, load
`header-fields/header-fields.hxe` and press F8. Enter on *Flag bits* opens that
page and Esc returns. F3 on *Load address* asks for the new value; the module
proposes the field and its checksum, and Enter stages them as one undo step.

To draw and change the tiles of a file through its plugin, open a PXT1 file,
load `tile-pixels/tile-pixels.hxe` and run `extension.tile-pixels.tiles` from
the command index. The arrows select a pixel; a digit proposes its bytes, and
Enter stages them as one undo step.

To find a packed section of a program, load `section-entropy/section-entropy.hxe` and run
**Entropy of sections**.

To bring names from another tool into the editor, run `nm program > symbols.txt` or
export a list of addresses and names, load `nm-names/nm-names.hxe`, run **Names from
nm** and enter the path of the list. F4 adds the names. One run takes the first 1,000 of
them.

To look for a function in a static library, open the library, load
`library-symbols/library-symbols.hxe`, run **Symbols of a library** and press Enter in the
form. F5 asks for a part of the name, and Enter on a row goes to the member.

To correct the checksum of a driver or a patched program, load
`pe-checksum/pe-checksum.hxe`, run **PE checksum** and choose **Correct** with Right. Enter
applies the proposed bytes.

To see one module use another, load `base64-decoder/base64-decoder.hxe` and
`base64-text/base64-text.hxe`, and run **Base64 text** on a script, a certificate or a
configuration file.

`pattern-list/pattern-list.hxe` asks for a file. Write a list such as

```text
# function starts
frame x86: 55 8B EC
call and pop: E8 ?? ?? ?? ?? 59
```

and enter its path.

`file-diff/file-diff.hxe` asks for a file as well, and compares it with the open one. Open
a program, run **Differences from a file** and enter the path of another build of it.

The same modules run without a terminal, for example in a script:

```sh
hiewbie --run-extension zip-entries/zip-entries.hxe --json archive.zip
hiewbie --run-extension copy-as-c/copy-as-c.hxe --extension-block 400:600 \
    --extension-output code.h program.exe
hiewbie --run-extension dwords-in-range/dwords-in-range.hxe \
    --extension-argument low=401000 --extension-argument high=401FFF program.exe
hiewbie --run-extension base64-text/base64-text.hxe \
    --extension-service base64-decoder/base64-decoder.hxe settings.json
hiewbie --run-extension pattern-list/pattern-list.hxe \
    --extension-argument patterns=starts.txt program.exe
hiewbie --run-extension known-file/known-file.hxe \
    --extension-allow https://hashlookup.circl.lu program.exe
hiewbie --run-extension file-type/file-type.hxe --extension-allow file program.exe
hiewbie --run-extension chip8-decoder/chip8-decoder.hxe --extension-block 0:11 demo.ch8
hiewbie --run-extension opcode-table/opcode-table.hxe --contribution decoder \
    --extension-argument table=toy16.txt --offset 4 demo.toy
hiewbie --run-extension banked-map/banked-map.hxe demo.bnk
hiewbie --run-extension header-fields/header-fields.hxe demo.hdf
hiewbie --run-extension tile-pixels/tile-pixels.hxe demo.pxt
```

## Build

To write a plugin of your own, start with the smaller project
[selected-bytes](../first-plugin/selected-bytes). The page
[Write your first plugin](../../docs/site/src/content/docs/plugins/first.mdx)
explains it. The same plugin [in other languages](../first-plugin/languages) has a
[page](../../docs/site/src/content/docs/plugins/languages.mdx) too: a module can come from
any compiler that follows the plugin ABI.

The modules here are built from source with the toolchain pinned in
`rust-toolchain.toml` and the `wasm32-unknown-unknown` target:

```sh
rustup target add wasm32-unknown-unknown
examples/plugins/build.sh
```

The script compiles each module and packages it with its adjacent `.manifest`
into the final `.hxe`. It also packages the data-only key-map examples.
`examples/plugins/build.sh --check` rebuilds without replacing the checked-in
artifacts and fails if any complete `.hxe` differs. It also rebuilds the packages of
[`plugins/`](../../plugins) and runs their tests. CI runs this check on Linux.

For a single plugin, use the same packaging command with its compiled module:

```sh
cargo xtask extension pack \
  --manifest examples/plugins/int3-runs/int3-runs.manifest \
  --module target/example-plugins/wasm32-unknown-unknown/release/hiewbie_example_int3_runs.wasm \
  --output int3-runs.hxe
```

The source metadata starts with `hiewbie-extension 4` and `kind=plugin`.
It has no module path or stored checksum: the host derives the digest from the
complete artifact it reads. Raw compiler `.wasm` files are build intermediates.
The packer validates the module and metadata together, and refuses an input
module that already contains `hiewbie.manifest`. Distribute the resulting
`.hxe` only. `cargo xtask extension inspect int3-runs.hxe` displays its embedded
metadata and computed identity.

Each plugin is a separate Cargo workspace without dependencies. It uses
`no_std`, static input and output buffers, and a panic handler that traps.
That keeps the module free of imports, apart from the ones its manifest
declares: document reads in `zip-entries`, `library-symbols`, `pe-checksum`, `png-chunks`, `file-diff`, `known-file`, `byte-map` and `same-bytes`, the size of the view in `byte-map`, private data in
`mz-header`, derived output in `copy-as-c` and `names-to-header`, arguments in
`dwords-in-range`, `pattern-list`, `file-diff`, `block-sum`, `nm-names`, `known-file`,
`library-symbols`, `pe-checksum` and `file-type`, replaced ranges in `hex-to-bytes` and
`pe-checksum`, names in `names-to-header`, requests in
`known-file`, and programs in `file-type`.
ABI 1 rejects any other import.
