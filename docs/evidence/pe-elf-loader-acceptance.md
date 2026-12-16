# PE/COFF and ELF loader inspection

This evidence covers the static inspection and navigation criteria of
[#218](https://github.com/stokaro/hiewbie/issues/218). The fixtures are
generated. File offsets below are hexadecimal.

| Criterion | Checked behavior | Fixture and tests |
| --- | --- | --- |
| COFF auxiliary ownership and provenance | In both PE classes, the file name spans three 18-byte records under its primary symbol. Function, section, weak-external, and function-boundary records show their stored fields. An unknown layout stays raw. A damaged owner retains its checked record. An overrun keeps the final definition at `280h` and only the complete auxiliary records at `A20h` and `A32h`. The string table begins at `A44h`. Auxiliaries never become independent symbol rows. The native dialog rejects a stale selection after a byte edit. | [Fixture](../../tests/fixtures/pe_coff_auxiliary.rs) · [Core ownership and overrun tests](../../crates/hiewbie-core/src/symbols/pe_tests.rs#L593) · [Native navigation and stale selection](../../crates/hiewbie/src/terminal/symbol_tests.rs#L10) · [CLI grouping](../../crates/hiewbie/tests/symbol_cli.rs#L18) |
| PE directory interpretation and raw fallback | Both PE classes expose the file-only certificate payload and the unknown directory descriptor. The raw suffix reaches the section table when declared directories exceed the record budget. An incomplete descriptor preserves the independent entry, section, and COFF definitions. Native F5 follows a checked payload and R follows its descriptor. An over-budget suffix can be followed only as raw metadata. Reopening after two raw edits preserves all other bytes, including the overlay and certificate. | [Finite directory inventory](../format-records.md#pe32-and-pe32) · [Directory fixtures](../../tests/fixtures/pe_directories.rs) · [Native navigation and page budget](../../crates/hiewbie/src/terminal/structure_tests.rs#L1344) · [CLI paging and byte preservation](../../crates/hiewbie/tests/structures_cli.rs#L1956) |
| AArch64 ILP32 ELF slots | The linked and sectionless ELF32 cases agree in both data byte orders for REL and RELA. The sectionless frontend fixture reports symbol records at `1D0h` and `1E0h`, relocation records at `2B0h` and `2A0h`, and four-byte slots at `300h` and `2FCh`. Truncated, unaligned, overlapping, and competing slots lose the target while preserving checked records. Dependencies remain visible and runtime binding stays unresolved. | [Fixture](../../tests/fixtures/aarch64_ilp32_imports.rs) · [Core REL/RELA and rejection tests](../../crates/hiewbie-core/src/symbols/elf_dynamic_tests.rs#L1536) · [Native and CLI tests](../../crates/hiewbie/src/terminal/symbol_tests.rs#L393) · [CLI offsets](../../crates/hiewbie/tests/symbol_cli.rs#L252) |

## Windows H21 workflows

Registered HIEW 8.63 and Windows x64 hiewbie
[`c741782e`](https://github.com/stokaro/hiewbie/commit/c741782eaa603f87f5070a12a8672452331b0919)
opened the same [generated PE32 and PE32+ fixtures](../../tests/fixtures/pe_workflows.rs)
through Windows Server Core ConPTY at 80×25 and 100×35. Those runs check
the selected row, visible fields, key actions, and the resulting document
address in each size and PE class.

| Action | Registered HIEW 8.63 | hiewbie | Checked destination or state |
| --- | --- | --- | --- |
| F10 Dir, select Exception, Enter, Esc | Directory name, RVA, and size. The missing entry remains selected before Esc. | Directory index, name, address domain, and size. A missing target leaves the selected row available. | Esc returns to the PE header at the original address. |
| F10 Dir, select Bound Import, F5 | `Bound Import` with RVA `1350h` and size `60h`. | `BoundImport` with the same stored values. | Hex starts at file offset `550h` with the same first 16 descriptor bytes. |
| F7 Imports, F4, select the named delay import, Enter | Ordinal, import name, and DLL name. | The row includes the import name and DLL, and identifies the checked slot. | Both land on the call at file offset `240h`. Hiewbie also exposes the IAT slot at `450h` and the lookup record at `420h`. |
| F9 Exports, select ordinal 2, Enter | Ordinal, forwarder address, and stored name. | Ordinal, checked forwarder file offset, and stored name. | Hex starts at `B90h` on the stored string. Hiewbie retains the address-table record at `B44h`. The forwarded function remains external. |
| F12 Resources, Down, Enter | Type, size, ID and name columns, with language 1033 on the selected row. | Type, byte count, language, and resource name. | The selected two-byte resource opens at `D04h`. Esc from the unopened resource list returns to the PE header. |

The applications used different panel positions, row styles, and column labels.
[Current H21 evidence](header-navigation-acceptance.md) covers the F6 layout
and both physical record and target navigation.
This comparison verifies the listed actions and stored values.
The prior [directory and forwarder replay](hiew-8.63-windows-pe-hex-navigation.json),
[DLL picker replay](hiew-8.63-windows-pe-dll-pickers.json),
[import reference replay](hiew-8.63-windows-pe-import-enter.json), and
[resource sort and export replay](hiew-8.63-windows-pe-resource-store.json)
cover additional actions.
[Alt+F6 string table](hiew-8.63-windows-pe-resource-strings.json) covers the list
and UTF-16 filter in both PE classes at both window sizes.

## Replay

The same source revision passed the macOS Arm64 workspace gate
with 1,714 tests and two existing ignores. Native and Node WASM each ran
671,920 deterministic cases, including exact expected records for malformed
PE forwarders and imports, COFF auxiliary overruns, and conflicting ELF
import slots. The PE directory regressions cover the extended PE32+ page
budget and raw navigation scenarios in the revision containing this report.
