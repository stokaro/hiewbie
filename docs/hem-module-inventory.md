# HEM module inventory

The December 2026 survey in [#250](https://github.com/stokaro/hiewbie/issues/250)
records original HIEW Extension Modules (HEMs), their sources, and the inputs
available for compatibility testing. See the [reproducible corpus](hem-corpus.md)
for the pinned set of test variants and [corpus results](hem-corpus-results.md)
for its per-platform runs.

Hiewbie runs original x86 DLLs through a Windows helper or through the
[portable interpreter](adr/0011-portable-hem-runtime.md). The
[native source-rebuild probe](../experiments/hem-rebuild/README.md) checks a
library that the user builds from separately obtained source. The native
Hiewbie SDK and production source-rebuild work are tracked in
[#253](https://github.com/stokaro/hiewbie/issues/253). Wasm extensions use
[hiewbie's own API](adr/0007-extension-boundary.md).

## Inventory and counting rules

**52 named modules or functional variants identified: 10 with public implementation source, 5 advertised as source-on-request, and 37 for which implementation source was not recovered.**

| Collection | Modules | Public source found | Source on request | Source not recovered |
| --- | ---: | ---: | ---: | ---: |
| Numbered entries in the official HEM catalog | 29 | 9 | 5 | 15 |
| AddBlock and SubBlock, linked from the official XorBlock entry | 2 | 0 | 0 | 2 |
| Hiewkey / KeyHelp | 1 | 1 | 0 | 0 |
| Additional dosprog modules / named functional variants | 20 | 0 | 0 | 20 |
| **Total** | **52** | **10** | **5** | **37** |

“Public source” means module implementation code, not just SDK headers, build instructions or user scripts. “On request” records an author's offer; the source has not been obtained. “Not found” does not establish that source never existed or that a module is proprietary.

Versions, aliases and simple rebuilds are not counted again. Hiewkey/KeyHelp is one family. dosprog rebuilds of CopyAs, Hashes and KeyHelp are not extra entries. BLOCK and MBYTES2 are retained as separately published functional variants; source for an ancestor does not establish availability of the exact modified implementation. SDK demos and script collections are outside the 52-module total; scripts and templates are discussed separately below. This is the identified inventory, not a claim to enumerate every HEM ever published.

### A. Official catalog: 29 numbered modules

Primary index: [HIEW author's HEM catalog](https://www.hiew.ru/hem.html).

By January 1, 2027, the site had moved the module packages from `files/` to
`files_hem/`. 24 packages that hiewbie pins are at the new address with the same
SHA-256. Two differ: the site now serves another Map and Jump archive, with files
from 2007, and the link to TempLuator returns 404. Their pins stay unchanged.
Evidence recorded before the move keeps the old addresses.

| # | Module | Function | Implementation source | Binary / package |
| --- | --- | --- | --- | --- |
| 1 | VerInfoX | View VERSIONINFO resources | [Public ZIP](https://www.hiew.ru/files_hem/VerInfoX_src.zip) | [Package](https://www.hiew.ru/files_hem/VerInfoX.zip) |
| 2 | PeVerify | Validate PE structure | Not found | [Package](https://www.hiew.ru/files_hem/PeVerify043.zip) |
| 3 | PE Sniffer | Identify packers and compilers | Not found | [Package](https://www.hiew.ru/files_hem/PESniffer102.zip) |
| 4 | MapAndJump | Map file contents and navigate | Not found | [Package](https://www.hiew.ru/files_hem/MapAndJump.zip) |
| 5 | HiewLua | Provide Lua to other HEMs | Not found | [Package](https://www.hiew.ru/files_hem/HiewLua102.zip) |
| 6 | SciView | Provide a GUI text viewer/editor | Not found | [Package](https://www.hiew.ru/files_hem/SciView102.zip) |
| 7 | CalcLuator | Programmable Lua calculator | [Public ZIP](https://www.hiew.ru/files_hem/CalcLuator102.zip) | [Package](https://www.hiew.ru/files_hem/CalcLuator102.zip) |
| 8 | FileWalker | Walk JPG/ZIP structures | Not found | [Package](https://www.hiew.ru/files_hem/FileWalker112.zip) |
| 9 | XorBlock | XOR a selected block | [Public ZIP](https://www.hiew.ru/files_hem/XorBlock.zip) | [Package](https://www.hiew.ru/files_hem/XorBlock.zip) |
| 10 | WhereComesFrom | Find references to PE addresses | Not found | [Package](https://www.hiew.ru/files_hem/WhereComesFrom202.zip) |
| 11 | NamesPeMap | Import names from MAP files | Not found | [Package](https://www.hiew.ru/files_hem/NamesPeMap130.zip) |
| 12 | LoadMapEx [PE] | Import MAP files from multiple compilers | Not found | [Package](https://www.hiew.ru/files_hem/LoadMapEx100.zip) |
| 13 | PE CheckSum Adjuster | Preserve the original PE checksum value | Not found | [Package](https://www.hiew.ru/files_hem/CheckSumAdjust133.zip) |
| 14 | TempLuator | Interpret binary data with Lua templates | Not found | [Catalog entry](https://www.hiew.ru/hem.html); its download link is broken |
| 15 | PeEntryPointHere | Set the PE entry point to the cursor | Not found | [Package](https://www.hiew.ru/files_hem/PeEntryPointHere105.zip) |
| 16 | ElTorito | Inspect bootable CD/DVD catalogs | Not found | [Package](https://www.hiew.ru/files_hem/ElTorito100.zip) |
| 17 | mbytes2csrc | Export selected bytes as C source / clipboard text | [Public ZIP](https://www.hiew.ru/files_hem/mbytes2csrc.zip) | [Package](https://www.hiew.ru/files_hem/mbytes2csrc.zip) |
| 18 | PyHiew | Python scripting API and scripts | [Public code](https://github.com/0xeb/pyhiew/blob/afda62408973465c5c0b79b137ae30b92cdd5269/src/pyhiew.cpp) | [v0.5.1](https://github.com/0xeb/pyhiew/releases/download/v0.5.1/pyhiew-v0.5.1.zip) · [legacy v0.3.0](https://www.hiew.ru/files_hem/pyhiew030.zip) |
| 19 | DSymLoad | Load debug symbols | Not found | [Package](https://www.hiew.ru/files_hem/DSymLoad0105.zip) |
| 20 | Detect It Easy HEM | Run Detect It Easy and display results | [Public code](https://github.com/yep0/Detect-It-Easy-Hem-for-Hiew/blob/f50c62a337845732fca87855eed91cdd17f64fd8/dllmain.cpp) | [Package](https://www.hiew.ru/files_hem/DetectItEasyHem.zip) · [Archived package provenance](evidence/hem/windows-qualification/detect-it-easy/README.md) |
| 21 | Entropy Analyzer | Plot entropy | On request (FSC) | [Package](https://www.hiew.ru/files_hem/EntropyAnalyzer102.zip) |
| 22 | PInvoke Viewer | Inspect managed/unmanaged interop | On request (FSC) | [Package](https://www.hiew.ru/files_hem/PInvoker100.zip) |
| 23 | LibView | Inspect COFF .lib and other library symbols | On request (FSC) | [Package](https://www.hiew.ru/files_hem/LibView101.zip) |
| 24 | Elevate | Elevate the Windows process | Not found | [Package](https://www.hiew.ru/files_hem/Elevate103.zip) |
| 25 | MSVC Demangler/Undecorator | Demangle MSVC names | On request (FSC) | [Package](https://www.hiew.ru/files_hem/MSVCUndec10.zip) |
| 26 | Kiewtai | Apply Kaitai parsers and mark field ranges | [Public code](https://github.com/taviso/kiewtai/blob/a2a450dd9ccbfb7225cf24cb8b0539b1fed612db/kiewtai.c) | [Package](https://github.com/taviso/kiewtai/releases/download/v0.5/kiewtai-0.5.zip) |
| 27 | Hashes | Calculate CRC32, MD5, SHA-1 and SHA-256 | [Public code](https://github.com/merces/hem-hashes/blob/6fb255efcd79361d5d4bb4b2506eb9fa922631fa/Hashes/HiewModule.c) | [Package](https://github.com/merces/hem-hashes/releases/download/v2.00/hem-hashes_v2.00.zip) |
| 28 | CopyAs | Export selected bytes in text representations | [Public code](https://github.com/merces/hem-copyas/blob/4a9a9492bf1b020385e0b817bfcd0bc0f9a484f1/CopyAs/HiewModule.c) | [Package](https://github.com/merces/hem-copyas/releases/download/v2.00/hem-copyas-v2.00.zip) |
| 29 | Hash Calculator | Calculate hashes and configurable CRCs | On request (FSC) | [Package](https://www.hiew.ru/files_hem/HashCalc.zip) |

### B. Additional official / GitHub modules: 3

AddBlock and SubBlock share one official archive. Hiewkey and its KeyHelp module name refer to the same family.

| # | Module | Function | Implementation source | Binary / package |
| --- | --- | --- | --- | --- |
| 30 | AddBlock | Add a value over a selected block | Not found | [Package](https://www.hiew.ru/files_hem/AddBlock.zip) |
| 31 | SubBlock | Subtract a value over a selected block | Not found | [Package](https://www.hiew.ru/files_hem/AddBlock.zip) |
| 32 | Hiewkey / KeyHelp | Invoke hard-to-send keys through a menu | [Public code](https://github.com/taviso/hiewkey/blob/3a8698baf90cf6cfb8de12e23c99f5072edd98c0/keyhelp.c) | [Package](https://github.com/taviso/hiewkey/releases/download/v0.1/hiewkey.zip) |

### C. dosprog modules and functional variants: 20

Primary descriptions: [author's EXETOOLS thread](https://forum.exetools.com/showthread.php?t=18736), including [page 2](https://forum.exetools.com/showthread.php?t=18736&page=2), [page 3](https://forum.exetools.com/showthread.php?t=18736&page=3) and [page 4](https://forum.exetools.com/showthread.php?t=18736&page=4).

The initial survey found no exact implementation source for these 20 entries. It listed the members of eleven individual archives. The original combined download returned HTTP 403. The [pinned corpus manifest](evidence/hem/corpus.json) now records individual archived binaries for all 20 entries. The pins identify the recovered packages. Identity with the EXETOOLS attachments remains unverified.

| # | Module | Function | Implementation source | Binary / package |
| --- | --- | --- | --- | --- |
| 33 | CRACK | Export file differences as CRK with HIEW names/comments | Not found | [Archive; members listed](https://old-dos.ru/dl.php?id=44328) |
| 34 | GOTO | Navigate MZ/PE structures | Not found | [Pinned package](https://old-dos.ru/dl.php?id=18061) |
| 35 | PE_RWE | Change PE section attributes | Not found | [Pinned package](https://old-dos.ru/dl.php?id=18034) |
| 36 | PE_TAILS | Adjust PE section tail sizes | Not found | [Pinned package](https://old-dos.ru/dl.php?id=18038) |
| 37 | PE_TAIL! | Classify the cursor location: section, tail or overlay | Not found | [Archive; members listed](https://old-dos.ru/dl.php?id=25428) |
| 38 | PE_HINTS | Correct PE32 import hints | Not found | [Pinned package](https://old-dos.ru/dl.php?id=18036) |
| 39 | PE_OVL | Operate on the PE overlay | Not found | [Pinned package](https://old-dos.ru/dl.php?id=18037) |
| 40 | PE_ASLR | Change the PE RelocationsStripped flag | Not found | [Pinned package](https://old-dos.ru/dl.php?id=18035) |
| 41 | BLOCK | XOR/add/subtract over a selected block | Not found | [Pinned package](https://old-dos.ru/dl.php?id=15990) |
| 42 | BL_MD5 | Calculate MD5 of a selected block | Not found | [Pinned package](https://old-dos.ru/dl.php?id=16019) |
| 43 | MBYTES2 | Export bytes as C / ASM DB, DW or DD | Not found | [Archive; members listed](https://old-dos.ru/dl.php?id=22300) |
| 44 | KBD_CYR | Russian/Ukrainian keyboard mappings and pseudographics | Not found | [Pinned package](https://old-dos.ru/dl.php?id=17502) |
| 45 | SECTOR | Save disk sectors to a file | Not found | [Archive; members listed](https://old-dos.ru/dl.php?id=21246) |
| 46 | PE_SPLIT | Split/join PE32 files | Not found | [Archive; members listed](https://old-dos.ru/dl.php?id=21271) |
| 47 | BL_FILE | Save a block to a file named with its address | Not found | [Archive; members listed](https://old-dos.ru/dl.php?id=21283) |
| 48 | PE_TIME | Convert PE LinkTime / FileTime | Not found | [Archive; members listed](https://old-dos.ru/dl.php?id=21269) |
| 49 | PE_Win9x | Change PE32 OSVer / SubSys fields | Not found | [Archive; members listed](https://old-dos.ru/dl.php?id=22653) |
| 50 | Locate | Export address/comment as Raw, VA or RVA | Not found | [Archive; members listed](https://old-dos.ru/dl.php?id=25653) |
| 51 | cursor | Highlight the current line | Not found | [Archive; members listed](https://old-dos.ru/dl.php?id=33688) |
| 52 | BASE64 | Encode a selected block as Base64 | Not found | [Archive; members listed](https://old-dos.ru/dl.php?id=21237) |

PE_Win9x edits the inspected file's metadata. Its presence does not imply support for running hiewbie on Windows 9x.

## Availability and dependency findings

### Source availability

- The five source-on-request modules are **Entropy Analyzer, PInvoke Viewer, LibView, MSVC Demangler/Undecorator and Hash Calculator**, all by FSC. LibView's offer is in its packaged readme, even though the catalog does not highlight it.
- **HiewLua and SciView:** published SDKs are interfaces for clients, not the native provider implementations. Do not count them as source-available hosts.
- **TempLuator:** the archive contains Lua templates/helper files, but its native HEM implementation was not found. **CalcLuator** does include its native source, but depends on HiewLua and SciView.
- **DSymLoad:** the [author's page](https://kitere.github.io/tools/DSymLoad.html) points to historical CodePlex source; that implementation was not recovered. Keep it as a source-recovery candidate rather than asserting it was never public.
- **Detect It Easy HEM:** wrapper source was found in the linked repository. The official ZIP at the old address returned an empty body, so the qualification used an Internet Archive copy. The new address serves the same bytes as that copy.
- **PyHiew:** the current v0.5.1 release uses 32-bit Python 3.10+ and its stable ABI. The official catalog's legacy Python 2.7 description should not be used as the current version requirement.
- **Kiewtai:** the inspected source identifies 0.6, while the published binary release inspected is 0.5. Source and binary qualification must retain their exact versions.

### Binary evidence from the initial survey

| Evidence obtained | Module families |
| --- | ---: |
| PE payloads inspected | 31 |
| Archive downloaded and members listed; payload not inspected | 11 |
| Published in the author thread; package not retrieved | 9 |
| Official download returned an empty body | 1 |
| **Total** | **52** |

The 31 PE-inspected families account for **34 inspected binaries** because some packages contain variants. Every inspected binary is **PE32 / x86 (machine 0x014c)**. The initial count omitted the uninspected dosprog payloads. The pinned corpus manifest records PE inspection of the later recovered artifacts.

An x64 or ARM64 editor therefore cannot simply load these x86 DLLs in-process. ADR 0007 records the Windows loader boundary and the need to qualify a matching x86 host/helper arrangement. File offsets in the HEM API can still be 64-bit; module architecture and inspected file architecture are independent.

### Public source is a starting point for a native port

| Module | Main adaptation / qualification concern | License evidence in inspected implementation |
| --- | --- | --- |
| VerInfoX | Reopens/maps the filename through Windows APIs; resource access and document-snapshot semantics need adaptation. | No explicit license found. |
| CalcLuator | Depends on HiewLua and SciView providers; a source rebuild of the client alone is insufficient. | Custom broad permission. |
| XorBlock | Small gateway-based implementation; useful first read/edit/UI/lifecycle fixture. | No explicit license found. |
| mbytes2csrc | Windows clipboard integration. | No explicit license found. |
| PyHiew | Python embedding, ABI/architecture, Windows-dependent helpers and scripts. | README says MIT; LICENSE says GPLv3. Resolve the discrepancy before source reuse/distribution. |
| Detect It Easy HEM | Windows process/pipe code around external diec; path/snapshot semantics. | No explicit license found for the wrapper. |
| Kiewtai | Parser runtime, build/OS glue and host field/color integration. | No explicit wrapper license found; third-party notices do not establish the wrapper's license. |
| Hashes | Windows bcrypt and runtime dependencies. | GPL-3.0-or-later in implementation headers. |
| CopyAs | Windows clipboard and runtime dependencies. | GPL-3.0-or-later in implementation headers. |
| Hiewkey / KeyHelp | Windows console input queue, thread and USER32 APIs; the keyboard mechanism needs platform adaptation. | No explicit wrapper license found. |

Keep source visibility, technical portability and redistribution permission as separate fields. Retain hiewbie's existing [reuse/provenance policy](references-and-reuse.md) when selecting fixtures or distributing a port.

Other significant runtime groups are **HiewLua + SciView + CalcLuator/TempLuator** (inter-module calls and GUI services), **Entropy Analyzer/PInvoke Viewer** (.NET/Windows GUI dependencies, plus an IE HTML viewer for PInvoke Viewer), and **Elevate** (Windows elevation behavior). They exercise more than file reads and writes.

## Scripts and templates: additional reuse, outside the module count

The [PyHiew repository](https://github.com/0xeb/pyhiew) includes or documents ClipText, Decompress, EntropyView, Strings, PEiD, IDA names transfer and fsPlus integration. These have their own dependencies: examples include zlib, PyQt5, strings.exe, PEiD databases and Windows helper DLLs. Repository files and release bundles are not identical, so verify the complete dependency set per script.

An additional [vt_check.py](https://github.com/matrosov/pyHiew/blob/master/vt_check.py) is a legacy Python/service-API integration candidate, not an already qualified current script. TempLuator's package contains 20 Lua template/helper files; CalcLuator's UsersScripts collection contains five Lua files. File counts are not counts of supported formats.

These are reasons to qualify the scripting providers, but should not inflate the native HEM count.

## Recorded original-module qualification

This inventory snapshot uses the evidence at
[`5a1b3186`](https://github.com/stokaro/hiewbie/commit/5a1b3186222bb638c70c9aecda6836d1d54401a2).
Each result applies to the recorded artifact, input, and backend.

- Windows desktop scenarios are in the [desktop ledger][hem-desktop]. Helper
  scenarios are in the [native helper record][hem-helper].
- Corpus variant IDs are in the [manifest][hem-manifest] and [results][hem-results].
  The macOS runs passed all 34 included corpus variants on ARM64 and x86-64
  under Rosetta 2. That count includes SDK samples and alternate builds.
  Portable trace names are in the [qualification registry][hem-traces].
  A dash means this inventory has no recorded macOS result for that module.
  See the [macOS evidence][hem-macos].
- The [HIEW 8.63 comparison][hem-hiew] applies to its listed scenarios.
  PyHiew interpreter dependencies and script results are documented in the
  [Windows runtime record][hem-runtimes].

| # | Module | Windows x64 original DLL | macOS original DLL via emulation |
| --- | --- | --- | --- |
| 1 | VerInfoX | Desktop: version resource | — |
| 2 | PeVerify | Desktop: validation on generated PE inputs | — |
| 3 | PE Sniffer | Desktop: classification and signature results | — |
| 4 | MapAndJump | Desktop: map and navigation | — |
| 5 | HiewLua | Desktop: provider exercised by CalcLuator and TempLuator | — |
| 6 | SciView | Desktop: provider exercised by CalcLuator and TempLuator | — |
| 7 | CalcLuator | Desktop: calculator with both providers | — |
| 8 | FileWalker | Helper: `filewalker-zip` | Corpus: `hiew-filewalker` |
| 9 | XorBlock | Helper: `xor`, `xor-cancel` | Trace: `hiew-xor-block` |
| 10 | WhereComesFrom | Desktop: PE reference results | — |
| 11 | NamesPeMap | Desktop: MAP import | — |
| 12 | LoadMapEx [PE] | Desktop: MAP import | — |
| 13 | PE CheckSum Adjuster | Helper: `checksum-adjust` | Corpus: `hiew-checksumadjust` |
| 14 | TempLuator | Desktop: template parsing with both providers | — |
| 15 | PeEntryPointHere | Helper: `pe-entry`, `pe-entry-declined` | Trace: `hiew-pe-entry-point-here` |
| 16 | ElTorito | Helper: `eltorito-iso` | Corpus: `hiew-eltorito` |
| 17 | mbytes2csrc | Helper: `mbytes2csrc` | Corpus: `hiew-mbytes2csrc` |
| 18 | PyHiew | Desktop and runtime record: 0.30 and 0.5.1 | — |
| 19 | DSymLoad | Desktop: PDB symbol import | — |
| 20 | Detect It Easy HEM | Desktop: 1.0, four scenarios | — |
| 21 | Entropy Analyzer | Desktop: two viewer scenarios | — |
| 22 | PInvoke Viewer | Desktop: interop viewer | — |
| 23 | LibView | Helper: `libview-lib` | Corpus: `hiew-libview` |
| 24 | Elevate | Desktop: editor restart request and UAC refusal | — |
| 25 | MSVC Demangler/Undecorator | Desktop: demangling result | — |
| 26 | Kiewtai | Helper: `kiewtai-pe` | Corpus: `taviso-kiewtai` |
| 27 | Hashes | Corpus: `merces-hashes`, `svd-hashes` | Same corpus variants |
| 28 | CopyAs | Corpus: `merces-copyas`, `svd-copyas` | Same corpus variants |
| 29 | Hash Calculator | Desktop: hash calculation | — |
| 30 | AddBlock | Helper: `add-block` | Corpus: `hiew-add-block` |
| 31 | SubBlock | Helper: `sub-block` | Corpus: `hiew-sub-block` |
| 32 | Hiewkey / KeyHelp | Corpus: `taviso-hiewkey`, `svd-keyhelp` | Same corpus variants |
| 33 | CRACK | Corpus: `dosprog-crack` | Same corpus variant |
| 34 | GOTO | Corpus: `dosprog-goto` | Same corpus variant |
| 35 | PE_RWE | Corpus: `dosprog-pe-rwe` | Same corpus variant |
| 36 | PE_TAILS | Corpus: `dosprog-pe-tails` | Same corpus variant |
| 37 | PE_TAIL! | Corpus: `dosprog-pe-tail` | Same corpus variant |
| 38 | PE_HINTS | Corpus: `dosprog-pe-hints` | Same corpus variant |
| 39 | PE_OVL | Corpus: `dosprog-pe-ovl` | Same corpus variant |
| 40 | PE_ASLR | Corpus: `dosprog-pe-aslr` | Same corpus variant |
| 41 | BLOCK | Corpus: `dosprog-block` | Same corpus variant |
| 42 | BL_MD5 | Corpus: `dosprog-bl-md5` | Same corpus variant |
| 43 | MBYTES2 | Corpus: `dosprog-mbytes2` | Same corpus variant |
| 44 | KBD_CYR | Corpus: `dosprog-kbd-cyr` | Same corpus variant |
| 45 | SECTOR | Desktop: admin read passed; standard-user access denied | Excluded: raw disk access |
| 46 | PE_SPLIT | Corpus: `dosprog-pe-split` | Same corpus variant |
| 47 | BL_FILE | Corpus: `dosprog-bl-file` | Same corpus variant |
| 48 | PE_TIME | Corpus: `dosprog-pe-time` | Same corpus variant |
| 49 | PE_Win9x | Corpus: `dosprog-pe-win9x` | Same corpus variant |
| 50 | Locate | Corpus: `dosprog-locate` | Same corpus variant |
| 51 | cursor | Corpus: `dosprog-cursor`; console-hook record | Same corpus variant |
| 52 | BASE64 | Helper: `base64` | Corpus: `dosprog-base64` |

## Further qualification

- [Portable frontend replays](evidence/hem/frontend-qualification-517.md)
  cover XorBlock and PeEntryPointHere on Linux x86-64, FreeBSD amd64, and
  the opt-in Chromium package. The
  [Windows ARM64 helper replay](adr/0012-windows-hem-helper.md#packaged-windows-arm64-replay)
  covers the same two modules. The broad corpus report retains its own counts.
- [Native rebuild instructions and evidence](../experiments/hem-rebuild/README.md)
  cover XorBlock from source. [#253](https://github.com/stokaro/hiewbie/issues/253)
  tracks production use of rebuilt libraries, the CopyAs rebuild and clipboard
  path, and the native SDK.
- The [CopyAs 2.00 Linux x86-64 replay](https://github.com/stokaro/hiewbie/issues/250#copyas-200-on-linux-x86-64)
  used the original x86 DLL in the portable interpreter. It matched six clipboard
  formats on two fixtures and checked F11 output, cancellation, and missing selection.
- The [capability survey in #250](https://github.com/stokaro/hiewbie/issues/250#capability-survey-for-the-wasm-plugin-api--2026-12-06)
  and [extension coverage](extension-coverage.md) document which HEM use cases
  can also be implemented with the Wasm API. Kaitai fields, Python operations,
  and portable Detect It Easy analysis have their own delivery issues.
  [#254](https://github.com/stokaro/hiewbie/issues/254) ·
  [#255](https://github.com/stokaro/hiewbie/issues/255) ·
  [#258](https://github.com/stokaro/hiewbie/issues/258)

[hem-desktop]: https://github.com/stokaro/hiewbie/blob/5a1b3186222bb638c70c9aecda6836d1d54401a2/docs/evidence/hem/windows-qualification/README.md
[hem-helper]: https://github.com/stokaro/hiewbie/blob/5a1b3186222bb638c70c9aecda6836d1d54401a2/docs/evidence/hem/windows-helper-reference.json
[hem-manifest]: https://github.com/stokaro/hiewbie/blob/5a1b3186222bb638c70c9aecda6836d1d54401a2/docs/evidence/hem/corpus.json
[hem-results]: https://github.com/stokaro/hiewbie/blob/5a1b3186222bb638c70c9aecda6836d1d54401a2/docs/hem-corpus-results.md
[hem-traces]: https://github.com/stokaro/hiewbie/blob/5a1b3186222bb638c70c9aecda6836d1d54401a2/docs/evidence/hem/portable-qualified-traces.json
[hem-macos]: https://github.com/stokaro/hiewbie/blob/5a1b3186222bb638c70c9aecda6836d1d54401a2/docs/evidence/hem/macos-catalog.md
[hem-hiew]: https://github.com/stokaro/hiewbie/blob/5a1b3186222bb638c70c9aecda6836d1d54401a2/docs/evidence/hem/windows-hiew-comparison.json
[hem-runtimes]: https://github.com/stokaro/hiewbie/blob/5a1b3186222bb638c70c9aecda6836d1d54401a2/docs/evidence/hem/windows-helper-runtimes.json
