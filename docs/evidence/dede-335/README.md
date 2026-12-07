# DeDe MAP interchange evidence

This directory covers both directions required by
[#335](https://github.com/stokaro/hiewbie/issues/335). The small generated
fixture qualifies a hiewbie export with an independent reader. The populated
reference report records the original DeDe 3.50.02 exporter and replays its
output through the native hiewbie Names panel.

## Independent reader for a hiewbie export

The generated fixture was exported by the native hiewbie Names panel on macOS
with the same source tree as
[hiewbie 293f8504](https://github.com/stokaro/hiewbie/commit/293f8504a6e281a78a2680c4947d2b125a24e21c)
(tree `6def90b7e35b31599b510eb5ff404672cb913d29`). The PTY replay asserts that
the NAMET export matches the input and that the input annotations and PE retain
their bytes and modification times.

[`dede-fixture.zip`](dede-fixture.zip) contains the authored PE32, the input NAMET, and the MAP exported by hiewbie. The PE is `coff-pe32/probe.exe` from the [linker fixture kit](https://github.com/stokaro/hiewbie/tree/df50a07e07794fd48797def4c9ee61aa5c7710d0/docs/evidence/loadmapex-336), linked with LLD from the probe source included in that kit. Its `CODE` section starts at VA `0x00401000` and file offset `0x200`.

The Windows evidence workflow builds the unchanged [ida-pro-loadmap MAP reader](https://github.com/mefistotelis/ida-pro-loadmap/tree/8433b8e961f045db5af3e42a5d808e1ae0b5f2a8/src) (GPL-2.0-or-later) with the authored driver. It checks that the reader selects the Borland Publics by Value section and reads these records:

| Section offset | VA | Reader name |
| --- | --- | --- |
| `0x1` | `0x00401001` | `<-Probe@Open` |
| `0x1` | `0x00401001` | `->Notify` |
| `0x2` | `0x00401002` | `->Caller` |
| `0x3` | `0x00401003` | `*Button` |

The read check covers syntax and section-relative addresses. The pinned plugin
source assigns `<-` to function names, `->` to VCL method comments, and `*` to
VCL control comments. Running those callbacks in IDA remains outside this
check; the native original-export replay below checks the same three record
kinds without an IDA dependency.

## Original DeDe 3.50.02 populated export

The manual [Windows desktop run](https://github.com/stokaro/hiewbie/actions/runs/47831840348)
used DeDe 3.50.02 Build 1619 on a visible Windows Server 2025 x64 session. The
authorized run accepted the displayed DeDe license agreement, disabled target
memory reads through `ObjPropRef=0`, blocked outbound network access for both
programs, and declined the optional extended analysis. It opened **File →
Process**, then **Exports → MAP/SYM File for IDA/SoftIce**, and selected the IDA
MAP route. The input executable retained its exact bytes.

The input was `AntLoupe.exe` from the pinned public
[`antloupe.zip`](https://update.antp.be/misc/antloupe.zip) archive. The archive
checksum is `ac0ce85f812b9467814d45123094cc50993d309347c944251d018fce72f4e192`.
Its included `license.txt` identifies the program as GPL-2.0. The executable is
not stored here. The committed
[`original-3.50.02-antloupe.map`](original-3.50.02-antloupe.map) is the exact
ASCII, CRLF-terminated exporter output; no DeDe executable, installation
archive, HIEW file, license file, local path, or private-file fingerprint is
retained.

Independent PE field checks found image base `0x00400000`, first section
`CODE` at RVA `0x1000`, virtual size `0x6ED30`, raw position `0x400`, and entry
RVA `0x6FCC4`. They match the MAP segment start `0x00401000`, length `0x6ED30`,
and flat entry `0x0046FCC4`. All 145 records have backed bytes in that section:
14 handlers, 73 method references, and 58 controls at 144 addresses.

| MAP offset | Virtual address | Raw offset | Original record |
| --- | --- | --- | --- |
| `0x6C344` | `0x0046D344` | `0x6C744` | `<-TBaseDlg@FormShow` |
| `0x6C373` | `0x0046D373` | `0x6C773` | `->Forms.TScreen.SetCursor(TScreen;TCursor);` |
| `0x6CE48` | `0x0046DE48` | `0x6D248` | `*lblVersion:TLabel` |
| `0x6E9F4` | `0x0046F9F4` | `0x6EDF4` | handler and control reference at the same address |

[`replay_original.py`](replay_original.py) derives the expected NAMET bytes
from the original MAP, independently reads the relevant PE fields, imports the
145 rows through the native Names dialog, and re-exports both formats. The
captured report round-trips byte for byte. The handler and control at
`0x0046F9F4` remain separate annotation kinds. The PE and source MAP retain
their bytes and modification times. No code-page difference was observed:
this populated 3.50.02 report is printable ASCII and uses the same marker and
layout grammar as the archived 3.11 evidence.

```sh
python3 replay_original.py \
  --project /path/to/hiewbie \
  --binary /path/to/hiewbie-binary \
  --fixture /path/to/extracted/AntLoupe.exe \
  --map original-3.50.02-antloupe.map \
  --output /path/to/new-output-directory
```

The successful replay printed:

```text
PASS: imported and re-exported 145 original DeDe records at 144 addresses
```

For comparison, registered HIEW 8.63 with LoadMapEx 1.00 parsed this exact
report but exported only 67 of the 145 rows: all 14 handlers, 38 of 73 methods,
and 15 of 58 controls. It retained the handler and dropped the control at the
shared `0x0046F9F4` address, then reported a recoverable `C0000005`. The exact
sanitized output and independently recomputed inventory are retained in the
[LoadMapEx observation matrix](../loadmapex-336/README.md#hiew-863-and-loadmapex-100-results).
Those losses are reference shortcomings; hiewbie's checked import preserves all
145 rows and both same-address kinds.

## Regenerate the hiewbie export fixture

To regenerate the fixture from a built native hiewbie and an extracted PE, run:

```sh
python3 replay.py --project path/to/hiewbie --binary path/to/hiewbie-binary \
  --fixture path/to/probe.exe --output path/to/new-output-directory
```
