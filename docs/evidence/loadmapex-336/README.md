# LoadMapEx reference fixtures

This kit contains eight generated PE files and ten original linker reports for
[hiewbie issue #336](https://github.com/stokaro/hiewbie/issues/336). The PE files
serve as file viewer inputs. Open a fresh copy for each inspection.
`expected-records.tsv` lists the authored symbols, preferred virtual addresses,
and raw file offsets checked independently from the PE section headers and
the corresponding linker reports.

| Directory | Original report | Purpose |
| --- | --- | --- |
| `msvc-pe32`, `msvc-pe64` | `probe.map` | Microsoft LINK `/MAP` for the documented Visual C++ case |
| `coff-pe32`, `coff-pe64` | `probe.map` | LLD COFF `/MAP` for the known NamesPeMap control |
| `coff-pe32`, `coff-pe64` | `probe.lldmap` | LLD COFF `/LLDMAP` for a separate compatibility check |
| `gnu-pe32`, `gnu-pe64` | `probe.map` | GNU PE MAP using flat virtual addresses |
| `borland-basic` | `probe.map` | Original ILINK32 segment and public tables |
| `borland-detailed` | `probe.map` | Original ILINK32 detailed segments and public tables with preferred base `0x500000` |

## Verify the files

```sh
fixture_dir="$(mktemp -d)"
unzip -q fixture-kit.zip -d "$fixture_dir"
python3 "$fixture_dir/loadmapex-336/verify_fixtures.py" > reproduced-records.tsv
diff -u "$fixture_dir/loadmapex-336/expected-records.tsv" reproduced-records.tsv
python3 verify_observations.py
```

This checks the selected map rows, PE widths, preferred bases, and raw section
bounds. For the Borland maps it verifies both public tables and both names at
the same address. The data marker contains the little-endian integer 41.

The optional native replay uses a local hiewbie build on macOS or Linux.
The detailed Borland case reproduces [#340](https://github.com/stokaro/hiewbie/issues/340)
on hiewbie `fd85bdc4`. Use a build with that fix for a passing replay of all
ten reports.

```sh
python3 replay_hiewbie.py --project /path/to/hiewbie --binary /path/to/hiewbie-binary
```

## Use on an interactive Windows installation

Open `coff-pe32/probe.exe` and test `probe.map` in NamesPeMap and LoadMapEx in
separate clean visits. Run the Microsoft LINK control in `msvc-pe32` next, then
the other cases with LoadMapEx. Record the exact
input directory, map file, installed version, and success or diagnostic for each
attempt. Export NAMET from each successful visit. Use the virtual address when
it is present. If an address is stored as a raw file offset, compare it with the
corresponding offset column. Record any spelling changes or choices among
aliases. The PE32 COFF rows use C symbol decoration, while the GNU PE32 report
spells the authored names without the initial underscore. Each Borland map has
two authored names at the same address.

DeDe's populated original reference and native Names replay are retained in
[#335](https://github.com/stokaro/hiewbie/issues/335) and its
[evidence directory](../dede-335/README.md#original-dede-35002-populated-export).
The kit contains the project-owned inputs and reports. The registered HIEW
program, modules, and external toolchain packages belong in the Windows test
environment.

## HIEW 8.63 and LoadMapEx 1.00 results

The qualification used a registered HIEW 8.63 and the public LoadMapEx 1.00
module in a live Win32 console on Windows Server 2022 x64. The command path was
**F11 → LoadMapEx 1.00 → documented format route**. The module registered only
for PE32. It was absent from the PE32+ HEM list, matching the module's declared
flags. NamesPeMap 1.30 remained the known-working COFF control from
[PR #302](https://github.com/stokaro/hiewbie/pull/302).

| Input | Observed result |
| --- | --- |
| Microsoft LINK PE32 `/MAP` | Imported both authored names at the exact VAs and two LINK-generated names. HIEW recovered after LoadMapEx reported `C0000005`. |
| LLD PE32 COFF `/MAP` | Imported both authored decorated names at the exact VAs. HIEW recovered after the same exception class. |
| GNU ld PE32 MAP | Imported both authored names at the exact VAs without a post-confirmation diagnostic. |
| LLD PE32 `/LLDMAP` | Asked to use the GNU reader and reported parse success, but exported a zero-byte NAMET. HIEW recovered after `C0000005`; this is an unsupported false positive. |
| ILINK32 basic MAP | Reported parse success, then kept HIEW alive without returning control. No NAMET could be exported. |
| ILINK32 detailed MAP | Preserved `alias_a` at `0x501006`, dropped `alias_z`, and replaced `fixture_entry` with `c1_0` at `0x501000`. HIEW recovered after `C0000005`. |
| Original DeDe 3.50.02 empty MAP | Parsed the independently observed envelope and empty public table, then reported `C0000005`. |
| Populated DeDe-style MAP | Kept three of four rows, dropped the same-address `->Notify` row, and did not retain every handler/reference kind. HIEW recovered after `C0000005`. |
| Original DeDe 3.50.02 populated MAP | Kept 67 of 145 rows: all 14 handlers, 38 of 73 methods, and 15 of 58 controls. At `0x46F9F4`, it retained the handler and dropped the control at the same address. HIEW recovered after `C0000005`. |
| All PE32+ reports | LoadMapEx was unavailable because the module does not register for PE32+. |

The exact CP437 NAMET outputs are in [`observed`](observed). The sanitized
[observation matrix](hiew-8.63-observations.json) records the prompts,
diagnostics, responsiveness, expected-record comparison, and compatibility
decision for all 13 cases. `verify_observations.py` checks the six retained
NAMET files byte for byte, including CRLF endings, and recomputes their relation
to `expected-records.tsv` and the populated original DeDe report. The original DeDe empty MAP came from
[the pinned interactive exporter run](https://github.com/stokaro/hiewbie/actions/runs/47795139052).
The populated original came from the pinned interactive exporter run documented
in the [DeDe reader evidence](../dede-335/README.md); native Names retains and
round-trips all 145 records, including the same-address handler and control.
The smaller populated DeDe-style input was produced by native Names and
independently read by the pinned parser in the same evidence directory.

No HIEW executable, license file, HEM binary, local path, or proprietary-file
fingerprint is retained. The committed observations contain only generated or
public inputs, visible diagnostics, and derived name/address rows.

## Rebuild the fixture reports

Microsoft C/C++ 19.44.35230 and LINK 14.44.35230.0 generated the two original
Microsoft reports on Windows Server 2022. Open the x86 or x64 Developer Command
Prompt for the matching case and copy `src/msvc-probe.c` to `probe.c` in an
empty directory. Run the matching linker command after compilation.

```text
cl /c /O2 /GS- /Zl /Foprobe.obj probe.c
link /NODEFAULTLIB /SUBSYSTEM:CONSOLE /ENTRY:sample_entry /MACHINE:X86 /BASE:0x400000 /INCREMENTAL:NO /BREPRO /OUT:probe.exe /MAP:probe.map probe.obj
link /NODEFAULTLIB /SUBSYSTEM:CONSOLE /ENTRY:sample_entry /MACHINE:X64 /BASE:0x140000000 /INCREMENTAL:NO /BREPRO /OUT:probe.exe /MAP:probe.map probe.obj
```

[Original Windows build](https://github.com/stokaro/hiewbie/actions/runs/47812710208) · [Microsoft LINK map documentation](https://learn.microsoft.com/en-us/cpp/build/reference/map-generate-mapfile?view=msvc-170)

Compile `src/probe.c` to two COFF objects with clang 23.1.6.

```sh
clang --target=i686-pc-windows-msvc -c -O2 -ffreestanding -fno-stack-protector src/probe.c -o probe32.obj
clang --target=x86_64-pc-windows-msvc -c -O2 -ffreestanding -fno-stack-protector src/probe.c -o probe64.obj
```

The COFF controls used the LLD bundled with Rust 1.100.1, built against LLVM 23.1.5.
For each COFF run, copy the matching object to an empty directory as `probe.obj`.
Run the matching command in that directory. The working directory and object
basename affect the report text.

```text
lld-link /nodefaultlib /subsystem:console /entry:sample_entry /base:0x400000 /timestamp:0 /machine:x86 /safeseh:no /out:probe.exe /map:probe.map /lldmap:probe.lldmap probe.obj
lld-link /nodefaultlib /subsystem:console /entry:sample_entry /base:0x140000000 /timestamp:0 /machine:x64 /out:probe.exe /map:probe.map /lldmap:probe.lldmap probe.obj
```

The GNU reports used MinGW-w64 binutils 2.41.90.20240122 on Ubuntu 24.04. Each
command emits a PE and its matching original GNU report.

```sh
i686-w64-mingw32-ld -m i386pe -e _sample_entry --image-base 0x400000 --no-insert-timestamp -M -o probe32.exe probe32.obj > probe32.map
x86_64-w64-mingw32-ld -m i386pep -e sample_entry --image-base 0x140000000 --no-insert-timestamp -M -o probe64.exe probe64.obj > probe64.map
```

The Borland reports used NASM 2.16.03 and ILINK32 5.00 on Windows. The source
assembles to OMF and links without startup code or a runtime library. Use a copy
of the linker with its resource-linker support file available. The optional
DFM plug-in warning had no effect on these resource-free outputs. The detailed
build passes the preferred base in decimal. ILINK32 can emit the working
directory in its detailed module rows. The published fixture used `C:\FIXTURE`.

```text
nasm -f obj src/probe.asm -o probe.obj
ilink32 -Tpe -ap -m -Gn probe.obj,basic.exe,basic.map
ilink32 -Tpe -ap -m -s -Gn -B:5242880 probe.obj,detailed.exe,detailed.map
```

The source and generated fixtures are distributed under the included MIT license.
