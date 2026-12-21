# HIEW 8.63 requirement replay

This is a regression sample for [#664](https://github.com/stokaro/hiewbie/issues/664)
on native macOS arm64, December 20, 2026. Each row names one passing
probe and its input. The [ledger](../compatibility-status.md) defines
the full requirement and its other evidence. **Pass** covers the named
probe only. The final column records the scope still open for Partial
requirements at this revision.

The [measured revision](https://github.com/stokaro/hiewbie/commit/0f484e99d9594ddadeaf4b4800e584021334b5ef)
had six Partial rows before the screen and package reviews.

| Implemented | Verified | Partial | Planned | Implemented or Verified |
| --- | --- | --- | --- | --- |
| 150 | 1 | 6 | 0 | **151/157 (96.2%)** |

The [starting ledger](https://github.com/stokaro/hiewbie/blob/e91d0dc023b3f4113d6a47c30d6401c8b66a4a07/docs/compatibility-status.md)
had 97/157 (61.8%). The [previous report](https://github.com/stokaro/hiewbie/blob/62ab66290ec6b63534874fa5e55e083a455b0baf/docs/evidence/requirement-replay.md)
records the December 16 run at 146/157 (93.0%).

The [owner index](requirement-owners.md) connects each requirement,
UX case and reference scenario to the work in #1 and #664. Its
[screen review](requirement-owners.md#contextual-commands-and-screen-review)
reconciles UI-005, UI-008 and UI-011. The [package report](main-candidate.md)
supplies the runtime evidence for TERM-001, TEST-006 and TEST-014.
The [current ledger](../compatibility-status.md#implementation-coverage)
counts these six reviews in its implementation coverage. Verification of a
published release remains with [#98](https://github.com/stokaro/hiewbie/issues/98).

## Reading the results

- The workspace gate passed 3,589 Rust tests and 695,512 deterministic cases.
  All nine tests ignored by that command passed in separate runs on the
  same revision. The two sparse tests ran in release mode. Three portable
  runtime tests used the i686 fixture DLL from the
  [ARM64 Windows job](https://github.com/stokaro/hiewbie/actions/runs/50670120963/job/156352101098).
  Three [module and helper tests](../dependencies.md) used PeEntryPointHere,
  XorBlock and the two public SDK samples. The
  [live transaction test](../../experiments/hem-loader/README.md#live-document-and-transaction-replay)
  used six generated PE32 programs with the pinned interpreter at `7c92430`.
  Each ignored test had exactly one passing result. EXT-005 samples
  declining Best effort consent for an unknown validated module, including
  the absence of a grant ([#830](https://github.com/stokaro/hiewbie/issues/830)).
- 134 distinct Rust tests and 31 [PTY scenarios](../../scripts/pty_smoke.py)
  cover the 157 requirement rows, 49 UX rows and 25 reference workflows.
  The requirement rows alone use 95 of those Rust tests. Multiple
  requirements can share a check.
  `pty_smoke::` means a real native executable in a pseudoterminal.
  Its input, including Kitty and legacy control sequences, was injected.
  Other names are exact Rust harness names. Terminal buffer tests inspect
  cells, the browser worker runs as native Rust, device tests use simulated
  media and package tests use generated manifests. For separate evidence
  from the measured commit, see the [device tests on disposable media](requirement-owners.md#device-access-on-disposable-media)
  and [P0 in terminal applications and transports](terminal-acceptance.md#p0-in-terminal-applications-and-transports).
  The local regression sample alone qualifies no release artifact or
  physical keyboard.
- UI-011 tests the approved [BAR-01 geometry](../ux-deviations.md#bar-01)
  at 80, 81, 95, 96, 127 and 160 columns. The
  [screen review](requirement-owners.md#contextual-commands-and-screen-review)
  covers separate decisions about labels, availability and command behavior.
- The [settings inventory](../../scripts/check_hiew_settings_inventory.py)
  classified 98 key names. Five inventory tests and 16 synthetic
  [pairing tests](../../scripts/test_hem_oracle_pair.py) passed. This checks
  the comparison setup from [#626](https://github.com/stokaro/hiewbie/issues/626).
  [#638](https://github.com/stokaro/hiewbie/issues/638) records the final
  [INI dispositions](../settings.md#ini-import-and-typeahead).
  `explicit_profile_wins_over_ini_values_but_keeps_name_only_notices`
  and `state_round_trip_is_versioned_and_keeps_paths_separate` also passed.
  The settings and pairing tests used no private INI or original module.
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
| UI-002 | **Native UI** · Function keys in the active table | `terminal::modal_keys::tests::plain_function_keys_resolve_only_the_active_table` | Pass | — |
| UI-003 | **PTY** · Base list, edit and address transitions | `pty_smoke::display_base_workflow` | Pass | — |
| UI-004 | **PTY** · Nested jumps and return to the saved viewport | `pty_smoke::navigation_return` | Pass | — |
| UI-005 | **Native UI** · Commands with state-dependent meanings | `terminal::tests::plain_commands_route_context_collisions_and_keep_unavailable_rows_visible` | Pass | [Review](requirement-owners.md#contextual-commands-and-screen-review) of contextual keys, command windows and PE footers |
| UI-006 | **Native UI** · Active document and modifier bindings | `terminal::tests::document_help_and_modifier_menu_use_the_active_function_bindings` | Pass | — |
| UI-007 | **Native UI** · Command index versus document shortcuts | `terminal::tests::command_index_runs_the_same_document_controls_as_function_keys` | Pass | — |
| UI-008 | **Native UI** · Assembly prompt geometry, caret and alternatives | `terminal::tests::assembly_tests::assembler_matches_observed_prompt_geometry_caret_and_candidate_rows` | Pass | [Review](requirement-owners.md#contextual-commands-and-screen-review) of frames, file names and caret appearance |
| UI-009 | **Native UI** · Accessible palette glyphs and contrast | `terminal::palette::tests::accessible_roles_preserve_glyphs_and_measured_contrast` | Pass | — |
| UI-010 | **PTY** · Command lookup without a physical function key | `pty_smoke::named_command_index` | Pass | — |
| UI-011 | **Native UI** · Approved BAR-01 geometry at six widths from 80 to 160 columns | `terminal::tests::function_bar_distributes_complete_slots_on_wide_terminals` | Pass | [Review](requirement-owners.md#contextual-commands-and-screen-review) of command differences and accepted limits |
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
| KEY-006 | **Native UI** · Modifier release and default bindings | `terminal::tests::key_release_and_modifier_collisions_do_not_trigger_default_bindings` | Pass | — |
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
| EDIT-017 | **PTY** · Recovery into a separate file | `pty_smoke::recovery_copy` | Pass | — |
| EDIT-018 | **Native storage** · Symbolic and hard link aliases | `unix::symlink_and_hardlink_saves_leave_all_aliases_unchanged` | Pass | — |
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
| ISA-001 | **Core** · Three x86 widths on the compiled decoder | `capabilities::tests::decoder_descriptions_match_actual_compiled_backends_and_orders` | Pass | — |
| ISA-002 | **Native UI** · Registered AVX arithmetic rows | `terminal::tests::decode_avx_arithmetic_rows_match_observed_instruction_cells` | Pass | — |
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
| ASM-001 | **Native UI** · x86 aliases and VEX text over one selected span | `terminal::tests::assembly_tests::h20_x86_aliases_and_vex_patch_exactly_one_selected_span` | Pass | — |
| ASM-002 | **Native UI** · A64 assembly at the selected address | `terminal::tests::assembly_tests::assembler_uses_aarch64_actual_address_and_alt_f2_preserves_marked_block` | Pass | — |
| ASM-003 | **Native UI** · Explicit padding preview | `terminal::tests::assembly_tests::explicit_padding_reviews_the_same_patch_with_or_without_a_mark` | Pass | — |
| ASM-004 | **Core** · Explicit x86 span enlargement and adjacent bytes | `command::assembly_patch::tests::x86_widening_and_padding_are_explicit_and_preserve_neighboring_bytes` | Pass | — |
| ASM-005 | **Native UI** · Padding with and without a mark | `terminal::tests::assembly_tests::explicit_padding_reviews_the_same_patch_with_or_without_a_mark` | Pass | — |
| ASM-006 | **Native UI** · Invalid x86 source retaining the transaction | `terminal::tests::assembly_tests::h20_x86_source_errors_and_quoted_patches_preserve_the_transaction` | Pass | — |
| ASM-007 | **Native UI** · Quoted x86 values and syntax errors | `terminal::tests::assembly_tests::h20_x86_source_errors_and_quoted_patches_preserve_the_transaction` | Pass | — |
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
| FMT-012 | **Native UI** · Unsupported and truncated NetWare headers | `terminal::tests::structures::truncated_and_unsupported_netware_headers_keep_the_netware_window` | Pass | — |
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
| SEARCH-002 | **Core** · Direction and budget over a scoped literal | `tests::scoped_literal_search_matches_reference_windows_at_each_budget_and_direction` | Pass | — |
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
| TERM-001 | **xtask** · Missing or duplicate required host targets | `manifest::tests::missing_duplicate_or_optional_required_targets_fail` | Pass | [#98](https://github.com/stokaro/hiewbie/issues/98) [Launch every package](main-candidate.md#execution-by-artifact) |
| TERM-002 | **PTY** · Enhanced modifier sequence in a PTY | `pty_smoke::kitty_modifier_help` | Pass | — |
| TERM-003 | **PTY** · Application key sequences in a Unix PTY | `pty_smoke::terminal_application_keys` | Pass | — |
| TERM-004 | **PTY** · Delivered modifier events and nested Help | `pty_smoke::modifier_help` | Pass | — |
| TERM-005 | **PTY** · Negotiated terminal modes and restoration | `pty_smoke::inherited_private_modes` | Pass | — |
| TERM-006 | **PTY** · Legacy Esc prefix | `pty_smoke::unix_legacy_escape` | Pass | — |
| TERM-007 | **PTY** · Report of delivered keys | `pty_smoke::terminal_key_report` | Pass | — |
| TERM-008 | **PTY** · Command menu instead of intercepted chords | `pty_smoke::named_command_index` | Pass | — |
| TERM-009 | **PTY** · Bracketed paste and ordinary byte entry | `pty_smoke::edit_save` | Pass | — |
| TERM-010 | **PTY** · Wide text, mixed delimiters and resize | `pty_smoke::unicode_text_lines` | Pass | — |
| TERM-011 | **PTY** · Small viewport and canceled edit | `pty_smoke::discard_resize` | Pass | — |
| TERM-012 | **PTY** · Cursor restoration after exit | `pty_smoke::inherited_cursor` | Pass | — |
| TERM-013 | **PTY** · Reproducible diagnostic key reports | `pty_smoke::terminal_key_report` | Pass | — |

## [DEV](../compatibility-status.md#dev)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| DEV-001 | **Native UI** · Alt+F3 and a generated Devices list at 80×25 and 100×35 | `terminal::file_picker::tests::fk_32_alt_f3_lists_devices_in_hiew_window_at_80x25_and_100x35` | Pass | — |
| DEV-002 | **Simulated device** · Simulated aligned transfers above 4 GiB | `device::tests::document_reads_and_edits_cross_aligned_transfers_above_four_gib` | Pass | — |
| DEV-003 | **Simulated device** · Removal, flush failure and verified retry | `device::tests::removal_and_flush_failure_keep_recovery_and_retry_skips_verified_bytes` | Pass | — |
| DEV-004 | **PTY** · Ordinary file without device selection | `pty_smoke::edit_save` | Pass | — |
| DEV-005 | **Simulated device** · Denied, changed and canceled device operations | `device::tests::denied_invalid_changed_and_canceled_operations_leave_the_medium_untouched` | Pass | — |
| DEV-006 | **Core** · Unavailable raw-device capability without a platform adapter | `capabilities::tests::optional_backends_and_research_assembly_remain_explicitly_unavailable` | Pass | — |

## [EXT](../compatibility-status.md#ext)

| ID | Surface and input | Automated check | Result | Remaining evidence |
| --- | --- | --- | --- | --- |
| EXT-001 | **Core** · Namespaced plugin declarations | `extensions::tests::plugin_declarations_include_namespaced_commands_and_resident_views` | Pass | — |
| EXT-002 | **Core** · Denied and over-limit edit proposals | `extensions::tests::denied_and_over_limit_extension_edits_preserve_generation_and_edit_state` | Pass | — |
| EXT-003 | **Core** · HXE schema 4 and rejection of other versions or incomplete declarations | `extensions::tests::integrated_declarations_are_versioned_and_complete` | Pass | — |
| EXT-004 | **Native UI** · Header module discovery, unload and restart | `terminal::tests::extensions_tests::zip_header_discovery_unload_and_restart_preserve_raw_access` | Pass | — |
| EXT-005 | **Native UI** · Best effort F11 prompt without a grant | `terminal::tests::hem_tests::unqualified_module_is_offered_as_best_effort_before_any_grant` | Pass | — |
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
| TEST-006 | **CLI** · ARM64 Mach-O and ELF decode versus raw mode | `arm64_macho_elf_and_raw_mode_share_scalable_vector_decoding` | Pass | [#98](https://github.com/stokaro/hiewbie/issues/98) [Same PE, ELF and Mach-O files on all hosts](main-candidate.md#identical-inputs) |
| TEST-007 | **Native storage** · Sparse source above 4 GiB with a 16 MiB insertion | `unix::sparse_save_streams_a_sixteen_mib_insert_above_four_gib` | Pass | — |
| TEST-008 | **PTY** · Boundary-spanning queries | `pty_smoke::search_chunk_boundaries` | Pass | — |
| TEST-009 | **Core** · Sparse overlapping copy and move | `document::patch::tests::all_copy_and_move_overlap_relations_round_trip_with_sparse_edits` | Pass | — |
| TEST-010 | **Core** · Interior overlap, zero-fill and wrapped symbols | `symbols::tests::symbol_va_ranges_reject_interior_overlaps_zero_fill_and_wraparound` | Pass | — |
| TEST-011 | **PTY** · Modified keys and Help | `pty_smoke::modifier_help` | Pass | — |
| TEST-012 | **Core** · Unknown and truncated x86 instructions | `instructions::tests::unknown_and_truncated_x86_keep_raw_bytes_and_progress` | Pass | — |
| TEST-013 | **Native storage** · External change after staging | `source_change_after_staging_prevents_replacement` | Pass | — |
| TEST-014 | **xtask** · Notice inventory completeness | `package::notices::tests::notice_sets_must_match_their_inventory` | Pass | [#98](https://github.com/stokaro/hiewbie/issues/98) [Candidate](main-candidate.md#notices-and-archive-integrity) and published package verification |

## UX regression sample

For each scenario below, **Pass** records the result of the named
hiewbie test on the measured host. The last column identifies the
assertion or a separate check that covers another part of the workflow.
Read this with the [reference links](#ux-scenarios-and-reference-evidence)
and [owner index](requirement-owners.md). A single local test cannot
establish a complete platform matrix or a match to the original screen.

| Scenario | Surface and input | Automated check | Result | Scope and related evidence |
| --- | --- | --- | --- | --- |
| UX-FRM-01 | **PTY** · First F3 and F9 | `pty_smoke::edit_save` | Pass | FRO, FWO EDITMODE and FUO with the expected byte at 10h |
| UX-FRM-02 | **PTY** · Help with modifier layers | `pty_smoke::modifier_help` | Pass | See the [Windows comparison](hiew-8.63-windows-screen-differences.json) for the corresponding visible states. |
| UX-FRM-03 | **Native UI** · All 272 dialog contexts | `terminal::tests::dialog_inventory::resize::dialog_resize_and_palettes_preserve_every_context` | Pass | [Resize and restore](terminal-acceptance.md#dialog-resize-and-palettes), including tiny dimensions |
| UX-FRM-04 | **Native UI** · Accessible role pairs | `terminal::palette::tests::accessible_roles_preserve_glyphs_and_measured_contrast` | Pass | Contrast, emphasis and unchanged glyphs. The [dialog walk](terminal-acceptance.md#dialog-resize-and-palettes) also checks both palettes. |
| UX-FRM-05 | **Native UI** · Held and released modifiers | `terminal::tests::held_modifier_transitions_display_contextual_bar_until_release` | Pass | [Paired function keys](hiew-8.63-windows-function-key-sweep.json) and separate [physical key checks](terminal-acceptance.md#physical-keys-on-macos) |
| UX-FRM-06 | **PTY** · Kitty and legacy diagnostic input | `pty_smoke::terminal_key_report` | Pass | [Key transport](terminal-acceptance.md#keys-that-reach-the-editor), including redaction |
| UX-FRM-07 | **Native UI** · Failed mode release | `terminal::lifecycle::tests::cleanup_failure_does_not_skip_other_releases_or_repeat_a_release` | Pass | [Fault injection](terminal-acceptance.md#recovery-with-terminal-modes-active) separately checks the editor and shell after failures. |
| UX-FRM-08 | **PTY** · Application key sequences | `pty_smoke::terminal_application_keys` | Pass | The [application and transport runs](terminal-acceptance.md#p0-in-terminal-applications-and-transports) exercise the real frontends. |
| UX-FRM-09 | **Native UI** · Caret after Help in Edit, Search and Goto | `terminal::tests::caret_returns_to_its_cell_after_help_in_edit_search_and_goto` | Pass | [Paired screen review](requirement-owners.md#contextual-commands-and-screen-review) with individual decisions |
| UX-NAV-01 | **Native UI** · Text Goto and view changes | `terminal::tests::text_goto_centers_the_requested_row_and_switches_modes_at_the_viewport_origin` | Pass | Viewport origin after the switch. [Shared modes case](shared-p0.md#p0-coverage) |
| UX-NAV-02 | **Core** · PE Goto and section addresses | `pe_navigation_tests::pe_section_goto_accepts_raw_absolute_and_current_section_coordinates` | Pass | Raw, absolute and section-relative offsets |
| UX-NAV-03 | **Native UI** · Hex bookmark and mode titles | `terminal::tests::bookmarks_restore_hex_viewport_and_show_the_active_slot_in_each_title` | Pass | Restored viewport and active slot |
| UX-NAV-04 | **PTY** · Nested jumps | `pty_smoke::navigation_return` | Pass | Return to the saved viewport |
| UX-NAV-05 | **Native UI** · Files directory and filter changes | `terminal::file_picker::tests::directory_changes_and_filter_preserve_native_names_and_selection` | Pass | Native names and selection across directory changes |
| UX-NAV-06 | **Native UI** · Preset display base | `terminal::tests::display_base_preset_cells_and_resolved_anchor_survive_mode_switches` | Pass | Base and resolved anchor across mode switches |
| UX-SRCH-01 | **Native UI** · Text translation and Search fields | `terminal::tests::text_xlt_search_preserves_raw_bytes_across_fields_and_retains_the_case_map` | Pass | Raw query bytes and selected case map |
| UX-SRCH-02 | **Core** · Mixed ASCII and CP866 bytes | `shared_p0_search_and_repeat_preserve_source_and_transaction` | Pass | [Exact match offsets](shared-p0.md#p0-coverage), no edit |
| UX-SRCH-03 | **Core** · Repeat after a Goto | `shared_p0_search_and_repeat_preserve_source_and_transaction` | Pass | The prior hit controls repeat despite cursor movement. |
| UX-SRCH-04 | **Native UI** · Repeat within a completed block | `terminal::tests::scoped_search_keeps_the_completed_block_and_its_original_bounds_for_repeat` | Pass | The initial scope and selection survive repeat. |
| UX-SRCH-05 | **PTY** · Patterns crossing 64 KiB | `pty_smoke::search_chunk_boundaries` | Pass | Matches across two chunk boundaries |
| UX-SRCH-06 | **Core** · Interleaved ASCII and UTF-16LE | `strings::tests::hiew_types_merge_ascii_and_absolute_utf16_alignments_in_source_order` | Pass | Source order at both absolute alignments |
| UX-TEXT-01 | **PTY** · Multibyte text rows | `pty_smoke::unicode_text_lines` | Pass | Line boundaries and cursor position |
| UX-TEXT-02 | **Native UI** · Cursor on a trailing byte | `terminal::tests::native_encoding_tests::native_multibyte_edit_rejects_trail_byte_cursor_and_keeps_adjacent_sequences` | Pass | Refusal with adjacent sequences preserved |
| UX-EDIT-01 | **Native UI** · Hex movement during digit entry | `terminal::tests::hex_edit_movement_preserves_digit_phase_and_writes_only_completed_bytes` | Pass | Digit phase and completed bytes |
| UX-EDIT-02 | **PTY** · Resize during overwrite, then Escape | `pty_smoke::discard_resize` | Pass | Original bytes and time. The [discard case](shared-p0.md#p0-coverage) also reopens two discarded rows. |
| UX-EDIT-03 | **PTY** · F9 followed by Ctrl+S | `pty_smoke::edit_save` | Pass | Exact bytes after both saves. The [history case](shared-p0.md#p0-coverage) reopens a discontiguous edit. |
| UX-EDIT-04 | **PTY** · Code edit and review | `pty_smoke::instruction_patch` | Pass | Invalid assembly and reviewed replacement |
| UX-EDIT-05 | **Native UI** · F10 truncation | `terminal::tests::edit_boundaries::truncation_requires_confirmation_and_preserves_a_reversible_transaction` | Pass | Confirmation and undo boundary |
| UX-EDIT-06 | **PTY** · Replace and exit | `pty_smoke::native_replacement` | Pass | Modification time after Escape and F10 under [FK-52](../ux-deviations.md#fk-52) |
| UX-EDIT-07 | **Native storage** · Same-size write with restored time | `save_refuses_a_same_length_external_write_with_saved_mtime` | Pass | Refuse to replace an externally modified source |
| UX-BLK-01 | **Core** · Reversed and crossing selection | `tests::block_tracks_reverse_and_crossing_motion_then_freezes_inclusive_boundaries` | Pass | Final inclusive endpoints |
| UX-BLK-02 | **Core** · Overlapping sparse ranges | `document::patch::tests::all_copy_and_move_overlap_relations_round_trip_with_sparse_edits` | Pass | Copy and move round trips |
| UX-BLK-03 | **PTY** · File and block transfer | `pty_smoke::block_transfer` | Pass | Output and imported bytes |
| UX-BLK-04 | **Core** · Transform preview | `transform::tests::editor_preview_failures_cancel_stale_and_read_only_preserve_transactions` | Pass | Cancel, stale revision and read-only state |
| UX-FMT-01 | **Native UI** · 46 PE32 and PE32+ images | `terminal::tests::structures::pe_summary_grays_import_and_export_without_their_directories` | Pass | [Import and export keys](../reference/hiew-8.63.md#pe-summary-keys), including empty tables |
| UX-FMT-02 | **Native UI** · Mach-O summary | `terminal::tests::header_reference::macho_header_keys_reach_the_header_load_commands_and_segments` | Pass | Header, commands and segments. The ELF workflow has its own PTY probe under FMT. |
| UX-FMT-03 | **Native UI** · H21 linear and terse headers | `terminal::tests::structures::legacy_workflow_tests::h21_linear_and_terse_headers` | Pass | Legacy header selection and navigation |
| UX-FMT-04 | **Native UI** · Malformed PE forwarder | `terminal::tests::symbols::malformed_pe_forwarder_preserves_export_selection_and_record_navigation` | Pass | Selection survives with raw record navigation |
| UX-CODE-01 | **Native UI** · Mapped operand and jump table | `terminal::tests::jump_table_can_reassign_zero_and_return_from_a_mapped_data_operand` | Pass | Jump assignment and return |
| UX-CODE-02 | **Native UI** · Slash-separated instruction search | `terminal::tests::search_assembler_history_reassembles_a_slash_sequence_after_raw_base_changes` | Pass | History reassembly at a different raw base |
| UX-ADV-01 | **PTY** · PE names and file prompts | `pty_smoke::names_transfer` | Pass | Generated reference input and annotation transfer |
| UX-ADV-02 | **Core** · Calculator expression | `calculator::tests::checked_arithmetic_keeps_signed_values_and_bit_operations` | Pass | Signed arithmetic and bit operations |
| UX-ADV-03 | **PTY** · Editor macro | `pty_smoke::macro_recording` | Pass | Recording and playback |
| UX-ADV-04 | **Native UI** · Unavailable commands | `terminal::tests::analysis_catalog_and_help_report_the_same_unavailable_commands_as_dispatch` | Pass | Catalog, Help and dispatch agree. Device access and HEM qualifications remain separate. |
| UX-OPS-01 | **Native UI** · First visit and failed open | `terminal::file_history::tests::explicit_startup_applies_on_first_visit_and_failed_open_retains_the_active_file` | Pass | Explicit startup and active document |
| UX-OPS-02 | **Settings** · Explicit profile with INI inputs | `settings::tests::explicit_profile_wins_over_ini_values_but_keeps_name_only_notices` | Pass | Profile precedence and notices for name-only values |
| UX-OPS-03 | **Native storage** · Sparse source above 4 GiB | `unix::sparse_file_offsets_beyond_four_gib_are_read_without_a_full_file_buffer` | Pass | Bounded reads at large offsets |
| UX-OPS-04 | **Core** · Shared P0 search inputs | `shared_p0_search_and_repeat_preserve_source_and_transaction` | Pass | The [cross-frontend comparison](shared-p0.md) covers native, headless and browser adapters. |
| UX-OPS-05 | **xtask** · Generated Windows archive evidence | `release::tests::both_windows_zips_need_their_own_extracted_replays` | Pass | [Package qualification](../build-and-release.md#release-candidates) uses the actual archives. This probe rejects missing ZIP replays. |

## Reference scenario regression sample

H01–H25 identify workflows in the [HIEW 8.63 reference](../reference/hiew-8.63.md).
Each row below records a hiewbie check on the measured host. The last column
limits the result to the tested action. Use the [linked observations](#ux-scenarios-and-reference-evidence)
for the original Windows behavior and the [owner index](requirement-owners.md)
for the other commands and cases in each workflow. A single probe can cover
two actions, such as a first search and a repeat after moving the cursor.

| Case | Surface and input | Automated check | Result | What the check establishes |
| --- | --- | --- | --- | --- |
| H01 | **Native UI** · Text file with long numbered lines | `terminal::tests::text_goto_centers_the_requested_row_and_switches_modes_at_the_viewport_origin` | Pass | Goto centers a row. Changing the view preserves the viewport origin. |
| H02 | **PTY** · Cancel after a resize | `pty_smoke::discard_resize` | Pass | Escape discards the pending edit and leaves the original bytes intact. |
| H03 | **Native UI** · Byte restoration in Hex and Code | `terminal::tests::edit_boundaries::previous_and_current_byte_restore_keep_distinct_digit_and_undo_boundaries` | Pass | Current and previous byte restores have different digit and undo boundaries. |
| H04 | **Native UI** · 32 bytes at 80×25 | `terminal::tests::native_caret_follows_hex_nibbles_ascii_and_focused_search_field` | Pass | The caret follows each hex digit, the text column and the search field. |
| H05 | **Native UI** · F10 in Hex and Code editing | `terminal::tests::edit_boundaries::truncation_requires_confirmation_and_preserves_a_reversible_transaction` | Pass | Truncation needs confirmation and remains reversible. |
| H06 | **Browser worker** · UTF-16 character field | `session::tests::search_encoding::utf16_search_retains_absolute_alignment_case_and_direction` | Pass | Both byte orders and both alignments preserve case and repeat offsets through reversal. |
| H07 | **Browser worker** · F5, Ctrl+Home and Ctrl+End in three modes | `session::tests::search::browser_boundaries_restart_repeat_in_the_saved_direction_and_area` | Pass | Repeat preserves its direction and bounds. Only the two boundary commands restart it. See [the Chrome replay](browser-core-parity-acceptance.md#search-after-boundary-navigation) and [Text scrolling](browser-core-parity-acceptance.md#text-scrolling-after-a-hit). |
| H08 | **Native UI** · Four separated matches | `terminal::tests::scoped_search_keeps_the_completed_block_and_its_original_bounds_for_repeat` | Pass | Repeat retains the completed block and the original search bounds. |
| H09 | **Native UI** · Alt+? between two exact bytes on `!AQA--AAAB--AZA` | `terminal::tests::hex_search_marks_only_the_selected_byte_but_repeats_the_entire_match` | Pass | Hits at 1, 6 and 12 select one byte in both Hex columns and retain a three-byte match. |
| H10 | **Native UI** · Search input, Insert and paste | `terminal::tests::search_field_edits_one_query_and_paste_never_submits_it` | Pass | Both fields edit one query. Pasting leaves the dialog open. |
| H11 | **Core** · Bookmarks in each view | `command::annotations::tests::bookmark_snapshot_round_trips_slots_and_viewport_for_each_view` | Pass | A round trip preserves slots and viewport when persistence is enabled. |
| H12 | **Core** · Cross the selection origin | `tests::block_tracks_reverse_and_crossing_motion_then_freezes_inclusive_boundaries` | Pass | The fixed block retains its inclusive bounds. |
| H13 | **PTY** · Block transfer | `pty_smoke::block_transfer` | Pass | The exported and imported bytes match the source ranges. |
| H14 | **Core** · Overlapping sparse ranges | `document::patch::tests::all_copy_and_move_overlap_relations_round_trip_with_sparse_edits` | Pass | Copy and move round-trip through the undo history. |
| H15 | **Native UI** · Two command-line inputs | `terminal::file_history::tests::reopening_plain_arguments_starts_text_at_zero_but_history_restores_the_visit` | Pass | Plain activation starts at zero in Text. History restores the previous visit. |
| H16 | **Core** · Raw and mapped PE addresses | `pe_navigation_tests::pe_section_goto_accepts_raw_absolute_and_current_section_coordinates` | Pass | Goto resolves raw, absolute and section-relative offsets. |
| H17 | **PTY** · Interactive display base | `pty_smoke::display_base_workflow` | Pass | The new base affects address presentation and navigation. |
| H18 | **Core** · Mapped nested jumps | `navigation_tests::mapped_nested_returns_keep_reference_cycle_bookmarks_and_next_byte_hit` | Pass | Return retains the reference cycle, bookmarks and next byte hit. |
| H19 | **Native UI** · Instruction search history | `terminal::tests::search_assembler_history_reassembles_a_slash_sequence_after_raw_base_changes` | Pass | Changing the base reassembles a slash-separated sequence. |
| H20 | **Native UI** · 32-bit x86 encoding choices | `terminal::tests::assembly_tests::h20_f4_lists_the_default_first_and_applies_the_next_encoding_only_on_enter` | Pass | F4 puts the default first. Enter commits the selected variant. |
| H21 | **Native UI** · Linear and terse executable headers | `terminal::tests::structures::legacy_workflow_tests::h21_linear_and_terse_headers` | Pass | Header commands exercise the generated legacy inputs. |
| H22 | **PTY** · String browser | `pty_smoke::string_browser` | Pass | Inspect the matches and navigate to a result. |
| H23 | **Core** · Little-endian typed reads | `calculator::tests::reads_little_endian_document_bytes_and_distinguishes_coordinates` | Pass | Expressions distinguish document bytes and address coordinates. |
| H24 | **PTY** · Record and play an editor macro | `pty_smoke::macro_recording` | Pass | Replay checks the effect on file content. |
| H25 | **PTY** · Multibyte text rows | `pty_smoke::unicode_text_lines` | Pass | Navigation follows the displayed lines in the generated file. |

## UX scenarios and reference evidence

Each link opens the pinned matrix or the reference row with its observations,
prior builds and comparison limits. The 49 UX rows cover H01–H25 and
the additional qualification cases. The linked observations retain their own
dates and hosts. The [reference inventory](../reference/hiew-8.63.md#unresolved-reference-questions)
had no unresolved questions. The [UX decision register](../ux-deviations.md)
distinguishes accepted differences from matching behavior.

After this pinned run, the [byte and table controls](binary-table-editing.md)
extended H03, H07 and H25 through edit, cancel, save and reopen. The
[search regressions](requirement-owners.md#what-a-passing-repeat-test-means)
cover the subsequent H07 decisions on block replacement and interrupted
scans. These later results leave the original measurements below intact.

The pinned rows preserve what was documented at the time. For the
subsequent evidence review, see [the current inventory](../reference/hiew-8.63.md#differential-scenario-inventory),
[the common P0 inputs](shared-p0.md) for H24 and UX-OPS-04,
[recovery in the terminal](terminal-acceptance.md#recovery-with-terminal-modes-active)
for UX-FRM-07, [application and transport results](terminal-acceptance.md#p0-in-terminal-applications-and-transports)
for UX-FRM-08, and the
[dialog walk](terminal-acceptance.md#dialog-resize-and-palettes)
for H25, UX-FRM-03 and UX-FRM-04.

| Scenario | Priority | Requirements | Evidence and observations |
| --- | --- | --- | --- |
| [UX-FRM-01](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L44) | P0 | UI-003, UI-011 | [Additional case](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2947) |
| [UX-FRM-02](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L45) | P0 | UI-002, UI-005, UI-006 | [H10](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2920) |
| [UX-FRM-03](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L46) | P1 | UI-008, TERM-011, TEST-011 | [H25](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2935) |
| [UX-FRM-04](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L47) | P1 | UI-009 | [Additional case](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2948) |
| [UX-FRM-05](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L48) | P1 | UI-006, UI-010, TERM-005, TERM-006, TERM-008 | [Additional case](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2949) |
| [UX-FRM-06](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L49) | P1 | UI-012, TERM-009, TERM-013 | [H10](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2920), [H13](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2923) |
| [UX-FRM-07](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L50) | P2 | UI-015, TERM-012, TEST-011 | [Additional case](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2950) |
| [UX-FRM-08](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L51) | P2 | TERM-002..006, TERM-010 | [Additional case](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2951) |
| [UX-FRM-09](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L52) | P0 | UI-008, UI-009, UI-011 | [Additional case](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2952) |
| [UX-NAV-01](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L58) | P0 | UI-001, UI-004 | [H01](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2911) |
| [UX-NAV-02](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L59) | P0 | KEY-003, ADDR-001..005 | [H16](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2926) |
| [UX-NAV-03](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L60) | P1 | UI-004, KEY-004 | [H11](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2921) |
| [UX-NAV-04](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L61) | P1 | KEY-004, KEY-007 | [H07](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2917), [H11](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2921), [H18](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2928), [H22](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2932) |
| [UX-NAV-05](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L62) | P1 | UI-005, UI-008, UI-016, KEY-004, KEY-006 | [H04](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2914), [H10](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2920), [H15](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2925) |
| [UX-NAV-06](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L63) | P2 | UI-003, KEY-004, ADDR-007, ADDR-008 | [H17](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2927) |
| [UX-SRCH-01](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L69) | P0 | SEARCH-001, UI-005 | [H06](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2916), [H09](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2919), [H10](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2920) |
| [UX-SRCH-02](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L70) | P0 | SEARCH-001, TERM-010 | [H06](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2916) |
| [UX-SRCH-03](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L71) | P0 | SEARCH-002, KEY-004 | [H07](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2917) |
| [UX-SRCH-04](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L72) | P1 | SEARCH-001, SEARCH-002 | [H08](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2918), [H09](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2919) |
| [UX-SRCH-05](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L73) | P1 | SEARCH-002, IO-005, IO-006, TEST-008 | [H08](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2918) |
| [UX-SRCH-06](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L74) | P1 | SEARCH-003, IO-002, IO-006 | [H22](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2932) |
| [UX-TEXT-01](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L75) | P1 | UI-004, EDIT-022, TERM-010 | [H25](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2935) |
| [UX-TEXT-02](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L76) | P1 | EDIT-002..006, EDIT-022, TERM-010 | [Additional case](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2955) |
| [UX-EDIT-01](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L82) | P0 | KEY-005, TEST-002, TEST-003 | [H03](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2913), [H04](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2914) |
| [UX-EDIT-02](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L83) | P0 | KEY-007, TEST-002 | [H02](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2912) |
| [UX-EDIT-03](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L84) | P0 | KEY-005, TEST-003, TEST-013 | [H05](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2915) |
| [UX-EDIT-04](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L85) | P1 | KEY-005, ASM-001..006, ASM-008, TEST-004, TEST-005 | [H20](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2930) |
| [UX-EDIT-05](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L86) | P1 | KEY-005 | [H05](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2915) |
| [UX-EDIT-06](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L87) | P1 | KEY-005, TEST-002, TEST-003 | [H05](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2915) |
| [UX-EDIT-07](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L88) | P1 | EDIT-003, EDIT-016..018, TEST-013 | [H05](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2915) |
| [UX-BLK-01](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L89) | P0 | UI-005, TEST-009 | [H12](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2922) |
| [UX-BLK-02](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L90) | P1 | EDIT-005..009, TEST-009 | [H14](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2924) |
| [UX-BLK-03](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L91) | P1 | EDIT-006, EDIT-008, EDIT-012, EDIT-015, TEST-013 | [H13](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2923) |
| [UX-BLK-04](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L92) | P2 | UI-005, EDIT-006, IO-006, CRYPT-001..003 | [H14](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2924) |
| [UX-FMT-01](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L98) | P0 | UI-005, FMT-003, FMT-013, TEST-006 | [H16](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2926), [H21](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2931) |
| [UX-FMT-02](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L99) | P1 | ADDR-006, FMT-004..006, TEST-006 | [H21](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2931) |
| [UX-FMT-03](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L100) | P2 | FMT-002, FMT-007..009, FMT-011, UI-011 | [H21](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2931) |
| [UX-FMT-04](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L101) | P1 | FMT-012, FMT-015, TEST-010, TEST-012 | [H21](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2931) |
| [UX-CODE-01](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L102) | P1 | ISA-012, ISA-013, KEY-004 | [H18](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2928) |
| [UX-CODE-02](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L103) | P2 | SEARCH-001, SEARCH-002, ASM-001, ASM-002, ASM-007, ISA-010, ISA-011 | [H19](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2929) |
| [UX-ADV-01](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L104) | P1 | META-001..003, ADDR-003 | [H22](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2932) |
| [UX-ADV-02](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L105) | P1 | UI-005, CALC-001, CALC-002 | [H23](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2933) |
| [UX-ADV-03](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L106) | P2 | KEY-008, MACRO-001..002 | [H24](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2934) |
| [UX-ADV-04](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L107) | P2 | EXT-001..008, DEV-001..006 | [Additional case](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2946) |
| [UX-OPS-01](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L113) | P1 | UI-011, UI-014, UI-016 | [H01](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2911), [H15](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2925), [H24](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2934) |
| [UX-OPS-02](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L114) | P1 | UI-009, UI-016, TERM-010 | [Additional case](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2953) |
| [UX-OPS-03](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L115) | P1 | UI-013, IO-001, IO-003, TEST-007 | [H25](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2935) |
| [UX-OPS-04](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L116) | P2 | KEY-002, TEST-001, TEST-011 | [H24](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2934) |
| [UX-OPS-05](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/.agents/skills/hiew-ux/references/acceptance-matrix.md?plain=1#L117) | P2 | TEST-014 | [Additional case](https://github.com/stokaro/hiewbie/blob/0f484e99d9594ddadeaf4b4800e584021334b5ef/docs/reference/hiew-8.63.md?plain=1#L2954) |
