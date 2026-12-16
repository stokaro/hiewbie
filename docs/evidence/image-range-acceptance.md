# Physical and virtual range acceptance

[FMT-014](../compatibility.md) under [#687](https://github.com/stokaro/hiewbie/issues/687),
H21 and UX-FMT-04 uses the [range map contract](../format-records.md#inspecting-file-and-virtual-ranges).
The [shared inputs](../../tests/fixtures/image_range_cases.rs) use original,
generated integer fields. All coordinates below are hexadecimal, except row
indices. Each interval excludes its end.

## Independent expectations

| Image | File bytes and coordinates | Navigation or refusal |
| --- | --- | --- |
| PE32 and PE32+ | Section FO 200, RVA 1000, base 400000, virtual size 480 and stored size 500. FO 67F maps to VA 40147F. Padding 680..700, overlay 764..780, certificate 780..7A0 and tail 7CE..800 have no VA. | Each physical row opens and exports its exact bytes. The embedded MZ signature leaves the tail in the PE file domain. |
| PE with a damaged COFF string length | The size field at 7C2 is readable. 7C6..800 remains outside the load map. | Keep the certificate and raw export. Report incomplete coverage and suppress the overlay claim. |
| ELF64 | PT_LOAD stores 300 bytes at 400000 with memory size 1000. The TLS NOBITS section at 400900..400940 has a declared file offset of 900 beyond EOF. | VA 400300..401000 has no file bytes. FO 780..840 is the unclaimed tail after the section table. |
| Mach-O SG_HIGHVM | Memory size 300 less stored size 100 leaves a prefix at VA 1000..1200. FO 400..500 maps to VA 1200..1300. | The prefix refuses navigation. The file-backed suffix opens at 400. |
| Mach-O fileset and universal members | An outer payload at 7B0..7C0 precedes a raw suffix with a nested header at 800. For either universal member, FO 200..300 and 400..40B belong to the container. | Unknown optional commands and nested filesets leave the inventory incomplete. Raw bytes remain available. No inner mapping or inferred member address is assigned. |
| MZ | The load starts at 40 and ends at 140. FO 13F maps to load offset FF. The overlay spans 140..150. | The 30 extra paragraphs at load offset 100 have no file backing. The overlay remains selectable. |
| TE64 | The translation bias is 120 less 28. FO 1F08..2108 maps to VA 140002000..140002200. | The last 40 bytes of memory have no file backing. |
| NE | The iterated input 320..32B expands to ten bytes. FO 32B..400 is the raw tail. | The stored stream can be exported. Logical segment 4 has no synthetic file offset. |
| LE | The reordered third page retains 20 bytes from FO 400. The first page starts at FO 1400. | 420..1400 is padding between VA 1201F and VA 10000 in file order. |
| LX | Packed page bytes occupy 1400..140A. | Keep the stored stream separate from the expanded page and its logical entry at 10010. |
| NetWare | FO 142..14A is declared file data. The uninitialized data allocation starts at data offset 10 and has length 30. | Only the stored span opens or exports. |

## Checks and results

At `3360bcabdec4448847126c9ab11d68077354a743` the five focused tests passed on
native macOS arm64. The [terminal tests](../../crates/hiewbie/src/terminal/structure_tests.rs)
and [CLI tests](../../crates/hiewbie/tests/structures_cli.rs) check 14 cases
with 25 physical and five memory-only rows.

- `range_browser_navigates_only_the_stored_intervals` and
  `range_inventory_matches_generated_file_and_memory_intervals` compare the
  rendered label and length, the first and last stored byte and both neighbors.
  Check the inverse mapping for every mapped position. Enter selects the
  exact file offset. A memory-only row leaves cursor, history and block intact
  and produces no CLI output bytes.
- `virtual_range_boundaries_refuse_navigation_without_consuming_history`
  checks both ends of each ELF, Mach-O and TE zero-fill range and its
  immediate neighbors. Refused Goto leaves navigation history unchanged.
- `next_page_commands_keep_the_selected_macho_member` and
  `range_browser_refreshes_a_paged_member_after_insert_undo_and_switch`
  cross CLI rows 63 and 64 at FO 14F4 and 14F8. In the terminal, five
  Page Downs and four Downs select the same segment. Appending six bytes
  adds a container tail at 1800. Undo removes it. Stale rows cannot jump
  after a member switch. Refresh restores the selected member's offsets.
- The [NE](../../crates/hiewbie-core/src/formats/ne_tests.rs) and
  [LE/LX](../../crates/hiewbie-core/src/formats/linear_tests.rs) expansion
  tests check logical bytes, backing and packed spans separately.
  The [packaged Chromium replay](../../scripts/web_smoke.mjs) passed on
  macOS arm64 with the same production sources, including ELF, NE, LE and LX
  logical bytes, raw provenance and zero-fill isolation. The complete G map
  is a native terminal and CLI surface. These results cover the implemented
  browser equivalents and leave release qualification to #98.

```sh
cargo test --locked -p hiewbie --test structures_cli --bin hiewbie -- range_browser_navigates_only range_inventory_matches range_browser_refreshes virtual_range_boundaries next_page_commands_keep
cargo xtask check
python3 scripts/check_parity_inventory.py
```
