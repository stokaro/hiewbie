# DeDe MAP export reader check

This fixture covers the export-reader portion of [#335](https://github.com/stokaro/hiewbie/issues/335). The fixture was exported by the native hiewbie Names panel on macOS with the same source tree as [hiewbie 293f8504](https://github.com/stokaro/hiewbie/commit/293f8504a6e281a78a2680c4947d2b125a24e21c) (tree `6def90b7e35b31599b510eb5ff404672cb913d29`). The PTY replay asserts that the NAMET export matches the input and that the input annotations and PE retain their bytes and modification times.

[`dede-fixture.zip`](dede-fixture.zip) contains the authored PE32, the input NAMET, and the MAP exported by hiewbie. The PE is `coff-pe32/probe.exe` from the [linker fixture kit](https://github.com/stokaro/hiewbie/tree/df50a07e07794fd48797def4c9ee61aa5c7710d0/docs/evidence/loadmapex-336), linked with LLD from the probe source included in that kit. Its `CODE` section starts at VA `0x00401000` and file offset `0x200`.

The Windows evidence workflow builds the unchanged [ida-pro-loadmap MAP reader](https://github.com/mefistotelis/ida-pro-loadmap/tree/8433b8e961f045db5af3e42a5d808e1ae0b5f2a8/src) (GPL-2.0-or-later) with the authored driver. It checks that the reader recognizes the Publics by Value section and reads these records. The upstream prefix check classifies the short Borland header as `MSVC_MAP`. The plugin uses the same symbol parser for that classification and both Borland classifications.

| Section offset | VA | Reader name |
| --- | --- | --- |
| `0x1` | `0x00401001` | `<-Probe@Open` |
| `0x1` | `0x00401001` | `->Notify` |
| `0x2` | `0x00401002` | `->Caller` |
| `0x3` | `0x00401003` | `*Button` |

The read check covers syntax and section-relative addresses. The pinned plugin source assigns `<-` to function names, `->` to VCL method comments, and `*` to VCL control comments. Running those callbacks in IDA and importing a populated MAP produced by the original DeDe remain outside this check.

To regenerate the fixture from a built native hiewbie and an extracted PE, run:

```sh
python3 replay.py --project path/to/hiewbie --binary path/to/hiewbie-binary \
  --fixture path/to/probe.exe --output path/to/new-output-directory
```
