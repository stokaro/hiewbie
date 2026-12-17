# macOS qualification of original HEM catalog modules

This record covers EXT-005 and issues #837 through #844. All eight
modules are unchanged x86 DLLs. The [manifest](corpus.json) pins download
locations, archive and module SHA-256 values, versions, and entry paths.
The AddBlock archive has two different entry points. The dosprog archive
name says 0.00a, while the BASE64 module reports 1.00.

## What ran

At `dc8b8eaff64a93dbe8275e657efb0529a77735f6`, before registration,
each original ran as **Best effort** in the production portable child. On
both targets the four reference scenarios below loaded, returned result 0
and completed without changing the source. The distinct reached operations
match the named [recorded traces](portable-qualified-traces.json), including
the Win32 services, after normalizing the case of the BASE64 file extension.
The counts cover the named scenario only. Other inputs have separate traces.

| Module | Reference trace | HEM calls | Win32 calls | ARM64 | x86-64 |
| --- | --- | ---: | ---: | --- | --- |
| SubBlock 1.00 | `hiew-sub-block` | 7 | 25 | Passed | Passed |
| AddBlock 1.00 | `hiew-add-block` | 7 | 25 | Passed | Passed |
| FileWalker 1.12 | `hiew-filewalker-zip` | 7 | 25 | Passed | Passed |
| BASE64 1.00 | `dosprog-base64-block` | 5 | 30 | Passed | Passed |

At `043c6341cbdf78c91b79be4ebf4411d63acf57ce`, both targets passed the
first 30 variants and 52 recorded scenarios. After adding mbytes2csrc at
`dff3146efa3d67c0fdde23d185e17e6d6f9e8fcd`, both targets passed 31
variants and 57 scenarios. After adding CheckSumAdjust, LibView and
ElTorito at `b97ac3f0260f46b07a754c3a4d3a16a18253e046`, the
[ARM64](corpus-results/macos-arm64.json) and
[x86-64](corpus-results/macos-x86_64.json) corpus runs passed all 34
included variants. ARM64 ran natively on Apple silicon. The x86-64 editor
and child ran under Rosetta 2 on Apple silicon. Intel Mac hardware remains
untested. SECTOR is excluded. Both target builds also replayed all 69
recorded scenarios and eight F11 tests. After adding the LibView
invalid-input case at `6c9d16eb` with the fork at `f89fe9f2`, both
targets again passed all 34 included variants, all 70 recorded scenarios
and the eight F11 tests. Qualification labels describe this
evidence. They grant no additional services or access to the host.

### Original mbytes2csrc 1.00

The official catalog release has its own pinned identity, separate from
the MBYTES2 rebuild. At the initial `dc8b8eaf` baseline on both targets,
initialization stopped at `GetTickCount` before an HEM exchange or a complete
trace. Enabling that guest service exposed further initialization calls.
The portable child now permits the existing emulations of `GetTickCount`,
`GetModuleHandleW`, `EncodePointer`, `DecodePointer`,
`InitializeCriticalSectionAndSpinCount` and `HeapSize`. The clock, loaded
modules, pointers, heap and single-processor synchronization stay in the guest.

On both targets, `hiew-mbytes2csrc-byte` reached 49 distinct Win32 calls
and five HEM services (`GetData`, `Menu`, `GetMemory`, `FileRead` and
`FreeMemory`). The Windows helper record in #548 agrees on the module,
arguments, Byte/Word/Dword menu, selection, return value and lack of an edit.
The licensed comparison records unchanged file bytes. Those records do not
contain a clipboard payload for this case. The expected text therefore comes
from an independent formatter.

### CheckSumAdjust 1.33, LibView 1.01 and ElTorito 1.00

The three official catalog modules needed services that the earlier
runtime lacked. CheckSumAdjust maps the file it checks, LibView formats
its rows with `wsprintfA` and probes pointers with `IsBadReadPtr` and
`IsBadCodePtr`. The retrowin32 fork at `c06628d4` maps unnamed views of
host-granted files as private copies, checks complete guest ranges in the
pointer probes and formats `wsprintfA` output from bounded guest reads.
The portable child allows these calls together with `GetFileAttributesA`
and `DisableThreadLibraryCalls`. A writable view needs a write grant and a
handle opened for writing. Any other request is a recorded denial.

| Module | Reference trace | HEM calls | Win32 calls |
| --- | --- | ---: | ---: |
| CheckSumAdjust 1.33 | `hiew-checksumadjust` | 5 | 15 |
| LibView 1.01 | `hiew-libview` | 2 | 49 |
| LibView 1.01, invalid input | `hiew-libview-invalid` | 2 | 51 |
| ElTorito 1.00 | `hiew-eltorito` | 2 | 1 |

On Windows the module writes the file itself, and the native helper
reports it as an outside change. In hiewbie the view is a copy. Unmapping
it turns the new bytes into a proposal that the user reviews. In read-only
mode hiewbie refuses the writable view and stops the module before it
changes anything. HIEW has no such refusal.

When the input is not a COFF library, LibView throws a C++ exception and
its own catch block reports the input. The fork at `f89fe9f2` dispatches
`RaiseException` through the guest's `fs:[0]` handler chain and unwinds
with `RtlUnwind`; the portable child allows both services for this
profile. `hiew-libview-invalid` checks that the input lacks the archive
signature, that the only exchange is the module's "LibView Error"
message and that nothing moves or changes. Licensed HIEW 8.63 shows the
same title and text for the same 256 bytes and leaves them unchanged
([record](libview-invalid-hiew-863.json)).

## Independent checks

The [scenario definitions](../../../scripts/hem_catalog_cases.py) generate the
inputs and check the full outputs. For the eight reference cases, the
[Windows helper](windows-helper-reference.json) records the same module
identity, arguments, result, exchanges, navigation and proposed edit.
The [licensed HIEW comparison](windows-hiew-comparison.json) agrees on the
recorded outcomes and resulting file bytes. Additional cases use independent
expectations. No claim is made about screen colors or geometry.

- **SubBlock and AddBlock.** The fixture contains each byte from 00 to FF
  once. A mask of 01 on the half-open hex range `10:20` subtracts or adds
  one modulo 256. The copy must match all 256 expected bytes, including
  the two untouched regions. A repeating `F9 01 7B` mask exercises wraparound.
  A zero mask and Esc produce no edit. A read-only run returns −17 and
  cannot apply. In F11, closing the review leaves the document clean.
  F5 applies one 16-byte change, Undo restores the original and Redo
  restores the proposal. The disk file stays unchanged.
- **FileWalker.** A generated ZIP contains one stored file and one deflated
  file. The independent ZIP reader locates the local headers at 0x00 and
  0x42, the central entries at 0x81 and 0xBA, and the end record at 0xF1.
  All rows, sizes and names must match. Row 2 moves to 0x42. A generated
  8×8 grayscale JPEG has a comment at 0x14. Row 3 moves there. Esc keeps
  the original position. A nine-byte JPEG stops at `<broken>`. An invalid
  starting byte reports no match and a subsequent invocation succeeds.
- **BASE64.** The clipboard must match the complete standard Base64 encoding
  of `0:40`, `82:93` and `80:92`, covering two, one and zero padding
  characters, respectively. The Windows comparison covers the completion
  dialog and file bytes. Python's standard encoder supplies the independent
  clipboard expectation. The DLL has already written its guest clipboard
  when it asks for acknowledgment. Esc at that message acknowledges it.
  Declining execution or stopping the pending invocation before it returns
  publishes nothing. A successful retry reaches a private test sink in
  place of the desktop clipboard. No source bytes change.

- **mbytes2csrc.** Byte mode over `10:20` produces 178 characters including
  CRLF line breaks. The checks compare the complete C array, including the
  declaration, indentation and hex padding. They also cover `80:91` in Byte
  mode and `10:50` as little-endian words and double words. In F11 a missing
  block prevents execution. Esc at the menu returns −1, leaves the clipboard
  sink empty and keeps the file clean. The same session can then run Byte
  mode and deliver exactly the independently generated text to the test sink.
- **CheckSumAdjust.** The input is the generated PE with CheckSum set to its
  size plus 0x1234. An independent implementation of the PE checksum
  requires the copy to differ only inside TimeDateStamp and to match the
  stored CheckSum. The three changed bytes at 0x88 to 0x8A equal the
  licensed HIEW result. Esc returns 111 without a proposal and a zero
  CheckSum needs no change. In F11, closing the review keeps the document
  clean, F5 applies the change, and Undo and Redo switch between the two
  states without touching the disk file. A read-only document stops the
  module with the denial and leaves the file clean.
- **LibView.** An independent reader of the generated archive takes each
  public symbol from the second linker member and adds the member header
  and the section's raw data offset. Both symbols lead to 0x150. Each row
  opens that offset in Decode mode, as in the Windows helper and HIEW.
  Esc keeps the position and mode. F11 shows the rows at the width the
  module asks for, which cuts the longer name.
- **ElTorito.** An independent reader of the generated ISO image derives
  the catalog sector, platform, identifier, load segment, sector count and
  boot image RBA. The rows lead to the boot record at 0x8800 and the
  catalog at 0xA000 in Hex mode, and to the boot image at 0xA800 in Decode
  mode. Esc keeps the position. An image without a boot record and the
  bytes 00 to FF both show `No bootable disk`.

## Reproduction

Use the [corpus preparation and replay instructions](../../hem-corpus.md).
Run the following on each target with the matching editor and child. Set
`target` to `aarch64-apple-darwin` or `x86_64-apple-darwin` and `cache` to
the prepared cache. The F11 replay uses the terminal's real key handling,
the original modules and the child, with an in-memory terminal backend.

```sh
cargo build --locked --target "$target" -p hiewbie --bin hiewbie \
  -p hiewbie-hem-portable --bin hiewbie-hem-portable-host
bin="target/$target/debug"
python3 scripts/replay_hem_qualification.py replay --cache "$cache" \
  --hiewbie "$bin/hiewbie" --host "$bin/hiewbie-hem-portable-host"
python3 scripts/replay_hem_catalog_f11.py --cache "$cache" \
  --target "$target" --host "$bin/hiewbie-hem-portable-host"
```
