# macOS qualification of original HEM catalog modules

This record covers EXT-005 and issues #837, #838, #839 and #841. All four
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

At `043c6341cbdf78c91b79be4ebf4411d63acf57ce`, the
[ARM64](corpus-results/macos-arm64.json) and
[x86-64](corpus-results/macos-x86_64.json) corpus runs passed all 30
included variants. ARM64 ran natively on Apple silicon. The x86-64 editor
and child ran under Rosetta 2 on Apple silicon. Intel Mac hardware remains
untested. SECTOR is excluded. Both target builds also replayed all 52
recorded scenarios. Qualification labels describe this evidence. They
grant no additional services or access to the host.

## Independent checks

The [scenario definitions](../../../scripts/hem_catalog_cases.py) generate the
inputs and check the full outputs. For the four reference cases, the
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
