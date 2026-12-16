# HIEW 8.63 requirement replay

This is a regression sample for [#664](https://github.com/stokaro/hiewbie/issues/664)
on native macOS arm64, December 16, 2026. Each row names one passing
probe and its input. The [ledger](../compatibility-status.md) defines
the full requirement and its other evidence. **Pass** covers the named
probe only. The final column records the scope still open for Partial
requirements at this revision.

The [product revision](https://github.com/stokaro/hiewbie/commit/3a644db67e37cf6611ba2aab4ce05732823a89e3)
has 138 Implemented, one Verified and 18 Partial requirements. The starting
ledger for #664 had 96 Implemented, one Verified and 60 Partial.
The share Implemented or Verified rose from 97/157 (61.8%) to 139/157 (88.5%).
The [replay revision](https://github.com/stokaro/hiewbie/commit/e36d0a8682b5a4ba29011deb817b01043977eae9)
adds the harness and validator only. No status changed because of this run.

## Reading the results

- The workspace gate ran 2,849 Rust tests and 695,499 deterministic cases.
  Seven tests were ignored there. The two large sparse tests below ran
  separately in release mode. The other five need external HEM fixtures
  or a generated cross-target fixture and have no result from this run.
- 95 distinct Rust tests and 31 [PTY scenarios](../../scripts/pty_smoke.py)
  supply the 157 rows. Multiple requirements can share a check.
  `pty_smoke::` means a real native executable in a pseudoterminal.
  Its input, including Kitty and legacy control sequences, was injected.
  Other names are exact Rust harness names. Terminal buffer tests inspect
  cells, the browser worker runs as native Rust, device tests use simulated
  media and package tests use generated manifests. No release artifact
  or physical keyboard is qualified by this run.
- The [settings inventory](../../scripts/check_hiew_settings_inventory.py)
  classified 98 key names. Five inventory tests and 16 synthetic
  [pairing tests](../../scripts/test_hem_oracle_pair.py) passed. This checks
  the comparison setup from [#626](https://github.com/stokaro/hiewbie/issues/626).
  [#638](https://github.com/stokaro/hiewbie/issues/638) records the remaining
  [INI dispositions](../settings.md#ini-import-and-typeahead).
  `explicit_profile_wins_over_ini_values_but_keeps_name_only_notices`
  and `state_round_trip_is_versioned_and_keeps_paths_separate` also passed.
  No private INI or proprietary module was used here.
- ISA-005 through ISA-008 cover evaluation and explicit availability.
  EXT-007 credits the [loader investigation](../adr/0011-portable-hem-runtime.md)
  already in the ledger. These rows grant no new decoder or module support.
- Follow the [replay instructions](../development-workflow.md#replaying-the-requirement-report)
  for a fresh revision. A dash means the ledger had no remaining Partial
  case for that ID. [#98](https://github.com/stokaro/hiewbie/issues/98)
  still owns release qualification across all ten targets, including both
  universal macOS slices, minimum runtimes and downloaded published assets.

## [UI](../compatibility-status.md#ui)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| UI-001 | **PTY** · Text, Hex and Code on one open document | `pty_smoke::edit_save` | Pass | — |
| UI-002 | **Native UI** · Function keys in the active table | `terminal::modal_keys::tests::plain_function_keys_resolve_only_the_active_table` | Pass | [#665](https://github.com/stokaro/hiewbie/issues/665) Physical modifier delivery and interception |
| UI-003 | **PTY** · Base list, edit and address transitions | `pty_smoke::display_base_workflow` | Pass | — |
| UI-004 | **PTY** · Nested jumps and return to the saved viewport | `pty_smoke::navigation_return` | Pass | — |
| UI-005 | **Native UI** · Commands with state-dependent meanings | `terminal::tests::plain_commands_route_context_collisions_and_keep_unavailable_rows_visible` | Pass | [#665](https://github.com/stokaro/hiewbie/issues/665) Focus loss while holding Ctrl or Shift |
| UI-006 | **Native UI** · Active document and modifier bindings | `terminal::tests::document_help_and_modifier_menu_use_the_active_function_bindings` | Pass | — |
| UI-007 | **Native UI** · Command index versus document shortcuts | `terminal::tests::command_index_runs_the_same_document_controls_as_function_keys` | Pass | — |
| UI-008 | **Native UI** · Assembly prompt geometry, caret and alternatives | `terminal::tests::assembly_tests::assembler_matches_observed_prompt_geometry_caret_and_candidate_rows` | Pass | [#667](https://github.com/stokaro/hiewbie/issues/667) Matching terminal fonts, frames and caret shapes |
| UI-009 | **Native UI** · Accessible palette glyphs and contrast | `terminal::palette::tests::accessible_roles_preserve_glyphs_and_measured_contrast` | Pass | — |
| UI-010 | **PTY** · Command lookup without a physical function key | `pty_smoke::named_command_index` | Pass | — |
| UI-011 | **Native UI** · Nested Help routes with a pending edit | `terminal::tests::contextual_help_routes_keep_the_same_prompt_and_pending_edit` | Pass | [#667](https://github.com/stokaro/hiewbie/issues/667) Owner review of recorded visual differences |
| UI-012 | **PTY** · Native key diagnostics | `pty_smoke::terminal_key_report` | Pass | — |
| UI-013 | **Native UI** · Large sparse offset and bounded viewport | `terminal::tests::large_offsets_and_large_windows_only_read_a_bounded_viewport` | Pass | — |
| UI-014 | **PTY** · Local file opened and edited without a service | `pty_smoke::edit_save` | Pass | — |
| UI-015 | **PTY** · Inherited terminal modes on exit | `pty_smoke::inherited_private_modes` | Pass | — |
| UI-016 | **PTY** · Profile alias, CLI override and separate session state | `pty_smoke::settings_profiles` | Pass | — |

## [KEY](../compatibility-status.md#key)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| KEY-001 | **Core** · Stable IDs across command argument schemas | `command::catalog::tests::each_schema_decodes_a_request_with_the_same_stable_id` | Pass | — |
| KEY-002 | **Native UI** · Editor commands versus headless replay | `terminal::key_hints::inventory::document_editor_commands_match_headless_replay` | Pass | — |
| KEY-003 | **Core** · Hex, decimal, relative and empty-file Goto | `tests::goto_supports_hex_decimal_relative_and_empty_file_zero` | Pass | — |
| KEY-004 | **Core** · Code bookmarks with independent decoder mode | `tests::code_bookmarks_restore_decoder_mode_without_changing_the_raw_base` | Pass | — |
| KEY-005 | **PTY** · Hex insert, F10 truncation and Help over F9 | `pty_smoke::structural_edit` | Pass | — |
| KEY-006 | **Native UI** · Modifier release and default bindings | `terminal::tests::key_release_and_modifier_collisions_do_not_trigger_default_bindings` | Pass | [#665](https://github.com/stokaro/hiewbie/issues/665) Physical F2, F3 and F9 collisions in modal contexts |
| KEY-007 | **Native UI** · Escape during final checks before publication | `terminal::tests::escape_during_final_checks_aborts_publication_and_preserves_the_edit` | Pass | — |
| KEY-008 | **Core** · Recorded outer commands and changed input | `command::script::tests::records_outer_commands_and_rejects_a_changed_input_before_replay` | Pass | — |

## [EDIT](../compatibility-status.md#edit)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| EDIT-001 | **PTY** · Malformed Unicode with explicit raw repair | `pty_smoke::malformed_text_raw_edit` | Pass | — |
| EDIT-002 | **PTY** · Pending insertion before commit | `pty_smoke::structural_edit` | Pass | — |
| EDIT-003 | **PTY** · Dirty bytes followed by discard and resize | `pty_smoke::discard_resize` | Pass | — |
| EDIT-004 | **Native storage** · Backup cancellation after a prior commit | `file::replacement::tests::cancellation_after_backup_preserves_prior_commits_and_reuses_the_backup_on_retry` | Pass | — |
| EDIT-005 | **Core** · Short x86 patch and a single undo boundary | `command::assembly_patch::tests::x86_short_patch_writes_only_its_prefix_and_has_one_undo_boundary` | Pass | — |
| EDIT-006 | **PTY** · Marked copy, redo, cancellation and save | `pty_smoke::block_transfer` | Pass | — |
| EDIT-007 | **Core** · Copy and move overlap classes with sparse input | `document::patch::tests::all_copy_and_move_overlap_relations_round_trip_with_sparse_edits` | Pass | — |
| EDIT-008 | **Core** · Invalid ranges and arithmetic overflow | `tests::invalid_and_overflowing_ranges_leave_bytes_and_history_unchanged` | Pass | — |
| EDIT-009 | **Native storage** · Failure after a recovery record is published | `file::save_faults::failures_with_a_published_record_preserve_recoverable_contents` | Pass | — |
| EDIT-010 | **PTY** · Visible insert mode and a truncated document | `pty_smoke::structural_edit` | Pass | — |
| EDIT-011 | **Core** · Edited header mappings through undo and discard | `analysis_tests::edited_header_mapping_is_invalidated_for_undo_discard_and_save` | Pass | — |
| EDIT-012 | **Native storage** · Untouched bytes across copy boundaries | `save_preserves_untouched_bytes_across_copy_boundaries` | Pass | — |
| EDIT-013 | **CLI** · Checksum preview and signed Mach-O content | `checksum_preview_is_read_only_and_macho_save_preserves_signature_bytes` | Pass | — |
| EDIT-014 | **Native storage** · PE checksum preview beyond 4 GiB and stale-revision refusal | `checksum_scans_a_sparse_pe_past_four_gib` | Pass | — |
| EDIT-015 | **Native UI** · Read-only session across the key map | `terminal::tests::contract_bindings::no_key_edits_or_saves_in_a_read_only_session` | Pass | — |
| EDIT-016 | **Native storage** · Same-length external write with restored time | `save_refuses_a_same_length_external_write_with_saved_mtime` | Pass | — |
| EDIT-017 | **PTY** · Recovery into a separate file | `pty_smoke::recovery_copy` | Pass | [#678](https://github.com/stokaro/hiewbie/issues/678) Interrupted recovery on non-ext4 filesystems |
| EDIT-018 | **Native storage** · Symbolic and hard link aliases | `unix::symlink_and_hardlink_saves_leave_all_aliases_unchanged` | Pass | [#677](https://github.com/stokaro/hiewbie/issues/677) Undetectable system attributes and audit ACL policy |
| EDIT-019 | **Native storage** · Executable mode after replacement | `unix::executable_mode_is_preserved` | Pass | — |
| EDIT-020 | **Native storage** · Portable patch bytes and pending edits | `native_patch_contains_exact_portable_bytes_and_keeps_pending_edits` | Pass | — |
| EDIT-021 | **PTY** · Byte insertion, truncation and block deletion | `pty_smoke::structural_edit` | Pass | — |
| EDIT-022 | **PTY** · Invalid UTF-8 and UTF-16LE source units | `pty_smoke::malformed_text_raw_edit` | Pass | — |

## [ADDR](../compatibility-status.md#addr)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| ADDR-001 | **CLI** · PE declared mode and file versus virtual addresses | `pe_headers_and_disassembly_use_file_va_and_declared_x86_profile` | Pass | — |
| ADDR-002 | **Core** · Overflow of the raw address origin | `analysis_tests::raw_address_overflow_is_reported_without_wrapping_file_offsets` | Pass | — |
| ADDR-003 | **Core** · CP437 names with retained address domains | `annotations::name_transfer::tests::binary_names_round_trip_retains_cp437_address_domains_and_existing_color` | Pass | — |
| ADDR-004 | **Native UI** · Unmapped virtual Goto with unchanged cursor | `terminal::tests::virtual_goto_refuses_unmapped_addresses_without_moving` | Pass | — |
| ADDR-005 | **Core** · Interior overlap, zero-fill and wrapped symbols | `symbols::tests::symbol_va_ranges_reject_interior_overlaps_zero_fill_and_wraparound` | Pass | — |
| ADDR-006 | **Core** · Equal virtual addresses in two fat members | `formats::tests::fat_reference_lists_belong_to_one_member_even_at_the_same_virtual_address` | Pass | — |
| ADDR-007 | **Native UI** · Raw origin, byte order and malformed headers | `terminal::tests::raw_base_endian_and_malformed_headers_remain_explicit` | Pass | — |
| ADDR-008 | **Native UI** · Raw base prompt and decoder selection | `terminal::tests::raw_base_prompt_returns_to_the_same_decoder_selection` | Pass | — |

## [IO](../compatibility-status.md#io)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| IO-001 | **Native storage** · Sparse file above the 32-bit boundary | `unix::sparse_file_offsets_beyond_four_gib_are_read_without_a_full_file_buffer` | Pass | — |
| IO-002 | **Core** · Parser budget across varying read sizes | `formats::tests::reader_enforces_total_budget_independently_of_read_size` | Pass | — |
| IO-003 | **Native storage** · Sparse source above 4 GiB | `a_sparse_source_above_four_gib_can_start_and_cancel_with_bounded_steps` | Pass | — |
| IO-004 | **Native storage** · External truncation during an edit | `external_truncation_is_not_overwritten_and_undo_survives` | Pass | — |
| IO-005 | **PTY** · Query spanning two source chunks | `pty_smoke::search_chunk_boundaries` | Pass | — |
| IO-006 | **Native UI** · Progress and cancellation of reference work | `terminal::tests::long_reference_scan_progresses_in_full_size_steps_and_can_be_canceled` | Pass | — |
| IO-007 | **Core** · Instrumented reads at a large search offset | `tests::search_at_large_offsets_and_budget_cap_never_reads_whole_file` | Pass | — |

## [ISA](../compatibility-status.md#isa)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| ISA-001 | **Core** · Three x86 widths on the compiled decoder | `capabilities::tests::decoder_descriptions_match_actual_compiled_backends_and_orders` | Pass | [#681](https://github.com/stokaro/hiewbie/issues/681) 16-bit VEX address-size prefix |
| ISA-002 | **Native UI** · Registered AVX arithmetic rows | `terminal::tests::decode_avx_arithmetic_rows_match_observed_instruction_cells` | Pass | [#681](https://github.com/stokaro/hiewbie/issues/681) Explicit 32-bit effective address in 16-bit VEX input |
| ISA-003 | **PTY** · ARM and Thumb mode exchange | `pty_smoke::arm_thumb_mode_exchange` | Pass | — |
| ISA-004 | **Core** · Independent LLVM A64 assembly words | `aarch64_assembly_reproduces_independent_llvm_words` | Pass | — |
| ISA-005 | **Core** · MIPS32/64 capability refusal | `capabilities::tests::optional_backends_and_research_assembly_remain_explicitly_unavailable` | Pass | — |
| ISA-006 | **Core** · PowerPC32/64 capability refusal | `capabilities::tests::optional_backends_and_research_assembly_remain_explicitly_unavailable` | Pass | — |
| ISA-007 | **Core** · RISC-V32/64 capability refusal | `capabilities::tests::optional_backends_and_research_assembly_remain_explicitly_unavailable` | Pass | — |
| ISA-008 | **Core** · Registry order and uniqueness for additional entries | `capabilities::tests::compiled_catalog_has_unique_valid_descriptions_in_stable_order` | Pass | — |
| ISA-009 | **Core** · Decoder identity, byte orders and available modes | `capabilities::tests::decoder_descriptions_match_actual_compiled_backends_and_orders` | Pass | — |
| ISA-010 | **Core** · Unsupported instruction byte order | `instructions::tests::unsupported_instruction_endianness_is_visible` | Pass | — |
| ISA-011 | **Core** · Unknown and truncated x86 instructions | `instructions::tests::unknown_and_truncated_x86_keep_raw_bytes_and_progress` | Pass | — |
| ISA-012 | **Native UI** · Branch traversal, return and instruction steps | `terminal::tests::code_branch_follow_return_and_instruction_steps_use_shared_commands` | Pass | — |
| ISA-013 | **Native UI** · Canceled, empty and incomplete reference scans | `terminal::tests::reference_browser_distinguishes_cancellation_empty_and_incomplete_results` | Pass | — |
| ISA-014 | **Core** · Pending edits and re-decoding after undo | `analysis_tests::branch_targets_are_redecoded_after_pending_edits_and_undo` | Pass | — |
| ISA-015 | **Core** · Manual resynchronization of numbered windows | `analysis_tests::profile_changes_and_resync_drop_numbered_windows` | Pass | — |

## [ASM](../compatibility-status.md#asm)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| ASM-001 | **Native UI** · x86 aliases and VEX text over one selected span | `terminal::tests::assembly_tests::h20_x86_aliases_and_vex_patch_exactly_one_selected_span` | Pass | [#681](https://github.com/stokaro/hiewbie/issues/681) F4 ordering of short and long alternatives |
| ASM-002 | **Native UI** · A64 assembly at the selected address | `terminal::tests::assembly_tests::assembler_uses_aarch64_actual_address_and_alt_f2_preserves_marked_block` | Pass | — |
| ASM-003 | **Native UI** · Explicit padding preview | `terminal::tests::assembly_tests::explicit_padding_reviews_the_same_patch_with_or_without_a_mark` | Pass | — |
| ASM-004 | **Core** · Explicit x86 span enlargement and adjacent bytes | `command::assembly_patch::tests::x86_widening_and_padding_are_explicit_and_preserve_neighboring_bytes` | Pass | — |
| ASM-005 | **Native UI** · Padding with and without a mark | `terminal::tests::assembly_tests::explicit_padding_reviews_the_same_patch_with_or_without_a_mark` | Pass | — |
| ASM-006 | **Native UI** · Invalid x86 source retaining the transaction | `terminal::tests::assembly_tests::h20_x86_source_errors_and_quoted_patches_preserve_the_transaction` | Pass | — |
| ASM-007 | **Native UI** · Quoted x86 values and syntax errors | `terminal::tests::assembly_tests::h20_x86_source_errors_and_quoted_patches_preserve_the_transaction` | Pass | [#681](https://github.com/stokaro/hiewbie/issues/681) Ordering and address-size policy in the syntax table |
| ASM-008 | **Core** · Relative branch distances at the reviewed PC | `command::assembly_patch::tests::relative_patch_boundaries_use_the_reviewed_pc` | Pass | — |

## [FMT](../compatibility-status.md#fmt)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| FMT-001 | **CLI** · DOS COM override and backing offsets | `dos_com_requires_an_override_and_keeps_backing_offsets_on_save` | Pass | — |
| FMT-002 | **PTY** · MZ entry, relocation and overlay | `pty_smoke::dos_navigation` | Pass | — |
| FMT-003 | **PTY** · PE summary and linked commands | `pty_smoke::pe_header_commands` | Pass | — |
| FMT-004 | **PTY** · ELF structures and raw records | `pty_smoke::elf_structures_edit_save` | Pass | — |
| FMT-005 | **Native UI** · Mach-O header, load commands and segments | `terminal::tests::header_reference::macho_header_keys_reach_the_header_load_commands_and_segments` | Pass | — |
| FMT-006 | **Core** · Two fat members with the same virtual address | `formats::tests::fat_reference_lists_belong_to_one_member_even_at_the_same_virtual_address` | Pass | — |
| FMT-007 | **CLI** · LE iterated pages and LX selection | `le_iterated_page_cli_uses_the_checked_map_and_keeps_lx_selection_separate` | Pass | — |
| FMT-008 | **CLI** · TE header, structures and entry point | `te_headers_structures_entry_decode_and_native_save_preserve_stripped_header` | Pass | — |
| FMT-009 | **Native UI** · NetWare entry, exit and autoload | `terminal::tests::structures::legacy_workflow_tests::h21_netware_entry_exit_autoload_and_shared_payloads` | Pass | — |
| FMT-010 | **Native UI** · ZIP header discovery and unload | `terminal::tests::extensions_tests::zip_header_discovery_unload_and_restart_preserve_raw_access` | Pass | — |
| FMT-011 | **Native UI** · NE iterated segment with stored and logical addresses | `terminal::tests::structures::ne_iterated_segment_keeps_hiew_hex_jumps_separate_from_logical_navigation` | Pass | — |
| FMT-012 | **Native UI** · Unsupported and truncated NetWare headers | `terminal::tests::structures::truncated_and_unsupported_netware_headers_remain_raw` | Pass | — |
| FMT-013 | **Native UI** · PE section name byte offsets | `terminal::tests::structures::pe_header_field_list_reaches_the_last_section_name_bytes_and_returns` | Pass | — |
| FMT-014 | **CLI** · Generated mapped and memory-only ranges | `range_inventory_matches_generated_file_and_memory_intervals` | Pass | — |
| FMT-015 | **Core** · Bounded table work and retained records | `formats::te_tests::table_work_and_retained_records_have_independent_bounds` | Pass | — |
| FMT-016 | **Native UI** · DOS field preview, cancellation and reversible change | `terminal::tests::structures::dos_header_field_edit_previews_cancels_and_commits_one_reversible_word` | Pass | — |
| FMT-017 | **CLI** · Signature bytes during a raw save | `checksum_preview_is_read_only_and_macho_save_preserves_signature_bytes` | Pass | — |
| FMT-018 | **CLI** · Generated file and memory interval corpus | `range_inventory_matches_generated_file_and_memory_intervals` | Pass | — |

## [SEARCH](../compatibility-status.md#search)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| SEARCH-001 | **Browser worker** · Selected Text profile and masked Hex across pages | `session::tests::browser_search_crosses_pages_with_selected_text_and_masked_hex_profiles` | Pass | — |
| SEARCH-002 | **Core** · Direction and budget over a scoped literal | `tests::scoped_literal_search_matches_reference_windows_at_each_budget_and_direction` | Pass | [#671](https://github.com/stokaro/hiewbie/issues/671) Direction and Text header after canceling F7 |
| SEARCH-003 | **PTY** · Filtered strings and result navigation | `pty_smoke::string_browser` | Pass | — |
| SEARCH-004 | **PTY** · Reviewed replacement of matching files | `pty_smoke::native_replacement` | Pass | — |

## [META](../compatibility-status.md#meta)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| META-001 | **PTY** · Revision-bound names and marks | `pty_smoke::revision_bound_annotations` | Pass | — |
| META-002 | **Native storage** · Sidecar bound to exact file content | `file::annotations::tests::portable_metadata_binds_to_exact_content_then_saves_with_native_identity` | Pass | — |
| META-003 | **PTY** · Native HIEW Names transfer | `pty_smoke::names_transfer` | Pass | — |

## [CALC](../compatibility-status.md#calc)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| CALC-001 | **Core** · Calculator reads at mapped and file positions | `analysis_tests::calculator_reads_virtual_and_file_positions_from_current_metadata` | Pass | — |
| CALC-002 | **Core** · Explicit cursor widths, signs and byte orders | `calculator::tests::all_cursor_value_widths_and_signs_have_explicit_byte_order` | Pass | — |

## [CRYPT](../compatibility-status.md#crypt)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| CRYPT-001 | **PTY** · Transform interpreter workflow in Hex | `pty_smoke::crypt_transform` | Pass | — |
| CRYPT-002 | **Core** · Golden transform instructions | `transform::tests::golden_crypt_operations` | Pass | — |
| CRYPT-003 | **Native UI** · Cancellation after capturing input | `terminal::scan_io::tests::crypt_cancel_after_input_capture_does_not_publish` | Pass | — |

## [MACRO](../compatibility-status.md#macro)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| MACRO-001 | **PTY** · Record and replay in the terminal | `pty_smoke::macro_recording` | Pass | — |
| MACRO-002 | **Core** · Reject changes to recorded input | `command::script::tests::records_outer_commands_and_rejects_a_changed_input_before_replay` | Pass | — |

## [TERM](../compatibility-status.md#term)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| TERM-001 | **xtask** · Missing or duplicate required host targets | `manifest::tests::missing_duplicate_or_optional_required_targets_fail` | Pass | [#98](https://github.com/stokaro/hiewbie/issues/98) Launch every package at the release revision |
| TERM-002 | **PTY** · Enhanced modifier sequence in a PTY | `pty_smoke::kitty_modifier_help` | Pass | — |
| TERM-003 | **PTY** · Application key sequences in a Unix PTY | `pty_smoke::terminal_application_keys` | Pass | — |
| TERM-004 | **PTY** · Delivered modifier events and nested Help | `pty_smoke::modifier_help` | Pass | — |
| TERM-005 | **PTY** · Negotiated terminal modes and restoration | `pty_smoke::inherited_private_modes` | Pass | — |
| TERM-006 | **PTY** · Legacy Esc prefix | `pty_smoke::unix_legacy_escape` | Pass | — |
| TERM-007 | **PTY** · Report of delivered keys | `pty_smoke::terminal_key_report` | Pass | — |
| TERM-008 | **PTY** · Command menu instead of intercepted chords | `pty_smoke::named_command_index` | Pass | — |
| TERM-009 | **PTY** · Bracketed paste and ordinary byte entry | `pty_smoke::edit_save` | Pass | — |
| TERM-010 | **PTY** · Wide text, mixed delimiters and resize | `pty_smoke::unicode_text_lines` | Pass | [#674](https://github.com/stokaro/hiewbie/issues/674) Third system OEM and ANSI pair in both editors |
| TERM-011 | **PTY** · Small viewport and canceled edit | `pty_smoke::discard_resize` | Pass | — |
| TERM-012 | **PTY** · Cursor restoration after exit | `pty_smoke::inherited_cursor` | Pass | — |
| TERM-013 | **PTY** · Reproducible diagnostic key reports | `pty_smoke::terminal_key_report` | Pass | — |

## [DEV](../compatibility-status.md#dev)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| DEV-001 | **Core** · Explicit raw-device capability boundary | `capabilities::tests::optional_backends_and_research_assembly_remain_explicitly_unavailable` | Pass | — |
| DEV-002 | **Simulated device** · Simulated aligned transfers above 4 GiB | `device::tests::document_reads_and_edits_cross_aligned_transfers_above_four_gib` | Pass | — |
| DEV-003 | **Simulated device** · Removal, flush failure and verified retry | `device::tests::removal_and_flush_failure_keep_recovery_and_retry_skips_verified_bytes` | Pass | — |
| DEV-004 | **PTY** · Ordinary file without device selection | `pty_smoke::edit_save` | Pass | — |
| DEV-005 | **Simulated device** · Denied, changed and canceled device operations | `device::tests::denied_invalid_changed_and_canceled_operations_leave_the_medium_untouched` | Pass | — |
| DEV-006 | **Native UI** · Device review and explicit confirmation | `terminal::file_picker::device::tests::device_review_help_requires_a_separate_enter_to_adopt_the_handle` | Pass | — |

## [EXT](../compatibility-status.md#ext)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| EXT-001 | **Core** · Namespaced plugin declarations | `extensions::tests::plugin_declarations_include_namespaced_commands_and_resident_views` | Pass | — |
| EXT-002 | **Core** · Denied and over-limit edit proposals | `extensions::tests::denied_and_over_limit_extension_edits_preserve_generation_and_edit_state` | Pass | — |
| EXT-003 | **Core** · Checked row commands before navigation | `extensions::tests::row_commands_are_checked_before_anything_moves` | Pass | — |
| EXT-004 | **Native UI** · Header module discovery, unload and restart | `terminal::tests::extensions_tests::zip_header_discovery_unload_and_restart_preserve_raw_access` | Pass | — |
| EXT-005 | **Native UI** · Unqualified HEM module in F11 | `terminal::tests::hem_tests::unqualified_module_is_unavailable_in_f11_before_any_grant` | Pass | — |
| EXT-006 | **Native CLI** · Binary artifacts and supported ABIs | `capability_output::tests::the_portable_entry_describes_binary_artifacts_and_supported_abis` | Pass | — |
| EXT-007 | **Native HEM host** · Block bounds in the HEM gateway | `hem_run::tests::get_data_reports_the_block_as_first_and_last_offset` | Pass | — |
| EXT-008 | **Native UI** · ZIP discovery and restart independent of HEM | `terminal::tests::extensions_tests::zip_header_discovery_unload_and_restart_preserve_raw_access` | Pass | — |

## [TEST](../compatibility-status.md#test)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| TEST-001 | **PTY** · PE branch, return, virtual Goto and byte save | `pty_smoke::analyze_edit_save` | Pass | — |
| TEST-002 | **PTY** · Discard with original modification time | `pty_smoke::discard_resize` | Pass | — |
| TEST-003 | **CLI** · ELF target patch and exact reopen | `elf_target_patch_undo_redo_save_and_reopen_preserve_every_other_byte` | Pass | — |
| TEST-004 | **PTY** · Rejected assembly and reviewed replacement | `pty_smoke::instruction_patch` | Pass | — |
| TEST-005 | **Core** · Relative distances at distinct program counters | `command::assembly_patch::tests::relative_patch_boundaries_use_the_reviewed_pc` | Pass | — |
| TEST-006 | **CLI** · ARM64 Mach-O and ELF decode versus raw mode | `arm64_macho_elf_and_raw_mode_share_scalable_vector_decoding` | Pass | [#98](https://github.com/stokaro/hiewbie/issues/98) Same PE, ELF and Mach-O files on all hosts |
| TEST-007 | **Native storage** · Sparse source above 4 GiB with a 16 MiB insertion | `unix::sparse_save_streams_a_sixteen_mib_insert_above_four_gib` | Pass | — |
| TEST-008 | **PTY** · Boundary-spanning queries | `pty_smoke::search_chunk_boundaries` | Pass | — |
| TEST-009 | **Core** · Sparse overlapping copy and move | `document::patch::tests::all_copy_and_move_overlap_relations_round_trip_with_sparse_edits` | Pass | — |
| TEST-010 | **Core** · Interior overlap, zero-fill and wrapped symbols | `symbols::tests::symbol_va_ranges_reject_interior_overlaps_zero_fill_and_wraparound` | Pass | — |
| TEST-011 | **PTY** · Modified keys and Help | `pty_smoke::modifier_help` | Pass | [#665](https://github.com/stokaro/hiewbie/issues/665) Physical terminal chords and post-exit state |
| TEST-012 | **Core** · Unknown and truncated x86 instructions | `instructions::tests::unknown_and_truncated_x86_keep_raw_bytes_and_progress` | Pass | — |
| TEST-013 | **Native storage** · External change after staging | `source_change_after_staging_prevents_replacement` | Pass | [#678](https://github.com/stokaro/hiewbie/issues/678) Restart after a save interruption beyond ext4 |
| TEST-014 | **xtask** · Notice inventory completeness | `package::notices::tests::notice_sets_must_match_their_inventory` | Pass | [#98](https://github.com/stokaro/hiewbie/issues/98) Candidate and published package verification |

## UX scenarios and reference evidence

Each link opens the pinned matrix or the reference row with its observations,
prior builds and remaining comparisons. The 49 UX rows cover H01–H25 and
the additional qualification cases. The linked observations retain their own
dates and hosts. Open comparisons are listed in the [reference questions](../reference/hiew-8.63.md#unresolved-reference-questions)
and the [UX decision register](../ux-deviations.md).

| Scenario | Priority | Requirements | Evidence and observations |
| --- | --- | --- | --- |
| [UX-FRM-01](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L44) | P0 | UI-003, UI-011 | [Additional case](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2128) |
| [UX-FRM-02](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L45) | P0 | UI-002, UI-005, UI-006 | [H10](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2101) |
| [UX-FRM-03](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L46) | P1 | UI-008, TERM-011, TEST-011 | [H25](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2116) |
| [UX-FRM-04](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L47) | P1 | UI-009 | [Additional case](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2129) |
| [UX-FRM-05](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L48) | P1 | UI-006, UI-010, TERM-005, TERM-006, TERM-008 | [Additional case](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2130) |
| [UX-FRM-06](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L49) | P1 | UI-012, TERM-009, TERM-013 | [H10](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2101), [H13](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2104) |
| [UX-FRM-07](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L50) | P2 | UI-015, TERM-012, TEST-011 | [Additional case](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2131) |
| [UX-FRM-08](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L51) | P2 | TERM-002..006, TERM-010 | [Additional case](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2132) |
| [UX-FRM-09](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L52) | P0 | UI-008, UI-009, UI-011 | [Additional case](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2133) |
| [UX-NAV-01](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L58) | P0 | UI-001, UI-004 | [H01](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2092) |
| [UX-NAV-02](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L59) | P0 | KEY-003, ADDR-001..005 | [H16](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2107) |
| [UX-NAV-03](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L60) | P1 | UI-004, KEY-004 | [H11](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2102) |
| [UX-NAV-04](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L61) | P1 | KEY-004, KEY-007 | [H07](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2098), [H11](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2102), [H18](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2109), [H22](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2113) |
| [UX-NAV-05](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L62) | P1 | UI-005, UI-008, UI-016, KEY-004, KEY-006 | [H04](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2095), [H10](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2101), [H15](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2106) |
| [UX-NAV-06](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L63) | P2 | UI-003, KEY-004, ADDR-007, ADDR-008 | [H17](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2108) |
| [UX-SRCH-01](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L69) | P0 | SEARCH-001, UI-005 | [H06](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2097), [H09](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2100), [H10](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2101) |
| [UX-SRCH-02](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L70) | P0 | SEARCH-001, TERM-010 | [H06](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2097) |
| [UX-SRCH-03](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L71) | P0 | SEARCH-002, KEY-004 | [H07](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2098) |
| [UX-SRCH-04](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L72) | P1 | SEARCH-001, SEARCH-002 | [H08](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2099), [H09](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2100) |
| [UX-SRCH-05](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L73) | P1 | SEARCH-002, IO-005, IO-006, TEST-008 | [H08](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2099) |
| [UX-SRCH-06](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L74) | P1 | SEARCH-003, IO-002, IO-006 | [H22](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2113) |
| [UX-TEXT-01](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L75) | P1 | UI-004, EDIT-022, TERM-010 | [H25](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2116) |
| [UX-TEXT-02](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L76) | P1 | EDIT-002..006, EDIT-022, TERM-010 | [Additional case](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2136) |
| [UX-EDIT-01](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L82) | P0 | KEY-005, TEST-002, TEST-003 | [H03](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2094), [H04](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2095) |
| [UX-EDIT-02](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L83) | P0 | KEY-007, TEST-002 | [H02](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2093) |
| [UX-EDIT-03](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L84) | P0 | KEY-005, TEST-003, TEST-013 | [H05](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2096) |
| [UX-EDIT-04](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L85) | P1 | KEY-005, ASM-001..006, ASM-008, TEST-004, TEST-005 | [H20](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2111) |
| [UX-EDIT-05](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L86) | P1 | KEY-005 | [H05](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2096) |
| [UX-EDIT-06](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L87) | P1 | KEY-005, TEST-002, TEST-003 | [H05](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2096) |
| [UX-EDIT-07](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L88) | P1 | EDIT-003, EDIT-016..018, TEST-013 | [H05](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2096) |
| [UX-BLK-01](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L89) | P0 | UI-005, TEST-009 | [H12](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2103) |
| [UX-BLK-02](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L90) | P1 | EDIT-005..009, TEST-009 | [H14](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2105) |
| [UX-BLK-03](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L91) | P1 | EDIT-006, EDIT-008, EDIT-012, EDIT-015, TEST-013 | [H13](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2104) |
| [UX-BLK-04](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L92) | P2 | UI-005, EDIT-006, IO-006, CRYPT-001..003 | [H14](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2105) |
| [UX-FMT-01](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L98) | P0 | UI-005, FMT-003, FMT-013, TEST-006 | [H16](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2107), [H21](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2112) |
| [UX-FMT-02](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L99) | P1 | ADDR-006, FMT-004..006, TEST-006 | [H21](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2112) |
| [UX-FMT-03](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L100) | P2 | FMT-002, FMT-007..009, FMT-011, UI-011 | [H21](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2112) |
| [UX-FMT-04](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L101) | P1 | FMT-012, FMT-015, TEST-010, TEST-012 | [H21](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2112) |
| [UX-CODE-01](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L102) | P1 | ISA-012, ISA-013, KEY-004 | [H18](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2109) |
| [UX-CODE-02](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L103) | P2 | SEARCH-001, SEARCH-002, ASM-001, ASM-002, ASM-007, ISA-010, ISA-011 | [H19](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2110) |
| [UX-ADV-01](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L104) | P1 | META-001..003, ADDR-003 | [H22](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2113) |
| [UX-ADV-02](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L105) | P1 | UI-005, CALC-001, CALC-002 | [H23](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2114) |
| [UX-ADV-03](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L106) | P2 | KEY-008, MACRO-001..002 | [H24](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2115) |
| [UX-ADV-04](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L107) | P2 | EXT-001..008, DEV-001..006 | [Additional case](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2127) |
| [UX-OPS-01](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L113) | P1 | UI-011, UI-014, UI-016 | [H01](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2092), [H15](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2106), [H24](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2115) |
| [UX-OPS-02](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L114) | P1 | UI-009, UI-016, TERM-010 | [Additional case](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2134) |
| [UX-OPS-03](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L115) | P1 | UI-013, IO-001, IO-003, TEST-007 | [H25](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2116) |
| [UX-OPS-04](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L116) | P2 | KEY-002, TEST-001, TEST-011 | [H24](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2115) |
| [UX-OPS-05](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/.agents/skills/hiew-ux/references/acceptance-matrix.md#L117) | P2 | TEST-014 | [Additional case](https://github.com/stokaro/hiewbie/blob/3a644db67e37cf6611ba2aab4ce05732823a89e3/docs/reference/hiew-8.63.md#L2135) |
