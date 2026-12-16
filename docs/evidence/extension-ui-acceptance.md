# Extension interface acceptance

The packaging descriptions below predate the binary HXE replacement. See the
[single-file HXE acceptance](single-file-hxe.md) for the new format, current
artifact identities and separately identified execution evidence. The [packaged editor matrix](portable-extension-runs.md)
records separate runs of all 25 schema 4 examples across the required targets.

This is the evidence for issue [#83](https://github.com/stokaro/hiewbie/issues/83): finding,
running and using extensions from F11 in the terminal and in the browser. It covers
hiewbie's own WebAssembly modules. Nothing here says that an original HEM file runs; see
[ADR 0007](../adr/0007-extension-boundary.md). The interface that modules use is the
subject of [ADR 0008](../adr/0008-wasm-plugin-runtime.md), and what it lacks for
particular HEM modules is in [extension coverage](../extension-coverage.md).

## Where the evidence runs

| Part | File | Where |
| --- | --- | --- |
| Terminal editor | `crates/hiewbie/src/terminal/extensions_tests.rs` | Native jobs: macOS, Linux and Windows on x86_64 and ARM64 |
| Terminal session | The Wasm scenarios of `scripts/pty_smoke.py` | The macOS and Linux jobs |
| Browser session | `browser_…extension…` in `crates/hiewbie-web/src/session.rs` | Native jobs |
| Browser page | The Wasm scenarios of `scripts/web_smoke.mjs` | Packaged archive in Chromium |
| Command line | `crates/hiewbie/tests/extension_cli.rs` | Native jobs |
| Plugin host | `crates/hiewbie-plugin/src/tests.rs` | Native jobs |
| Module files | `build/extension-check.sh` | Native jobs, and the Ubuntu, RISC-V and FreeBSD guests |

## Criteria

| Criterion | Evidence |
| --- | --- |
| F11 opens a list that the keyboard can use, and Enter runs the entry on the current file, cursor or block | `an_analysis_extension_lists_findings_and_goes_to_the_selected_one`, `a_block_input_extension_needs_a_finished_block`, `mouse_selection_in_results_picks_the_finding`. Ctrl+N and the command `extensions.open` open the same list; the terminal scenario uses Ctrl+N, and the browser has a menu entry |
| Name, version, purpose, rights, dependencies and errors are visible; empty, incompatible, denied, failed and unavailable entries differ | `the_extension_directory_loads_in_name_order_and_rescans` (a broken manifest stays in the list with its error), `a_missing_extension_directory_is_quiet_and_an_unreadable_one_is_reported`, `a_module_that_does_not_match_its_manifest_is_not_registered`, `an_extension_calls_the_service_of_another_one_while_it_is_loaded` (missing service), `a_saved_decision_survives_restart_and_unload_until_f6_forgets_it` (edits allowed or denied), `a_key_map_changes_typed_text_until_it_is_turned_off_or_unloaded` (a key map that is on) |
| Discovery, duplicates, rescan, unload and the browser loader are deterministic | `the_extension_directory_loads_in_name_order_and_rescans`: order by file name, a second manifest with the same ID is refused, a manual load stays after F5. The packaged browser loads a manifest with its module and has two built-in entries |
| Menus, forms and help keep the row, the draft and the labels of the actions | `an_extension_asks_for_its_values_and_remembers_them`, `a_choice_changes_with_the_arrows_and_takes_no_text`, `f1_starts_with_what_the_extension_says_about_itself`, `the_function_keys_of_a_view_are_in_the_bar_and_in_the_help`, `a_refused_row_command_keeps_the_view_open` |
| A custom view has keyboard, mouse and resize, goes to addresses and gives the editor back; a view folds and receives results while the module runs | `an_extension_view_lists_fields_and_goes_to_their_bytes`, `mouse_selection_in_an_extension_view_goes_to_the_row`, `a_view_that_asks_for_its_size_fills_the_dialog_after_a_resize`, `the_parts_of_a_row_are_selected_with_the_keys_and_the_mouse`, `a_view_folds_its_sections_and_still_goes_to_the_right_bytes`, `a_running_analysis_shows_its_newest_rows`, `a_stopped_analysis_keeps_what_it_showed` |
| Marks and comments of a module appear in the normal views, leave the entries of the user alone, and go when they are stale or the module unloads | `findings_marked_with_f3_underline_bytes_until_cleared_or_unloaded`, `findings_kept_with_f4_become_comments_that_f4_removes_again`, `comments_of_an_extension_stay_apart_from_the_users`, `an_extension_follows_the_cursor_until_it_is_stopped_or_unloaded` |
| Actions respect the mode and read-only files. A command of a row runs once after the view closes, and not after a cancellation or a change | `a_row_command_opens_its_dialog_once_after_the_view_closes`, `row_commands_are_checked_before_anything_moves`, `a_refused_row_command_keeps_the_view_open`, `a_discarded_or_read_only_proposal_leaves_the_document_unchanged`, `browser_runs_an_extension_row_command_once`. A command without a place works in the same way (`a_row_without_a_place_runs_a_plain_command`, `browser_passes_a_plain_row_command_to_the_page_once`). Closing the list does not stop an extension that follows the cursor |
| After a failure, a cancellation, a missing service or a late reply the editor is as before, and the next run works | `a_failed_canceled_or_late_analysis_keeps_editor_state_and_a_later_run_succeeds`, `a_failed_or_canceled_view_event_keeps_the_rows_and_stops_the_keys`, `browser_stops_the_keys_after_a_canceled_or_late_view_event`, `browser_cancels_or_times_out_an_analysis_and_verifies_the_module` |
| The same module files run in the terminal and in the browser | `build/extension-check.sh` runs the examples in the native editor and prints their SHA-256. The browser smoke runs every example, compares the bytes that it loaded with the same files, and prints the same list |

## Rights

| Criterion | Evidence |
| --- | --- |
| A module that only analyzes needs no permission, and cannot read other files or change bytes | A manifest without `capability=`, `http=` and `program=` lines never opens a question: every analysis test above. `imports_must_match_the_manifest_and_the_abi` refuses an import that the manifest does not declare. Another file is read only after the user names it (`an_extension_gets_the_content_of_the_file_the_user_names`) |
| Decisions keep to what the manifest declares, and one decision is enough for an operation | `a_request_that_the_manifest_does_not_cover_ends_the_run`, `a_program_that_the_manifest_does_not_have_ends_the_run`, `a_session_decision_applies_or_discards_later_proposals_until_unload`, `a_request_waits_for_a_decision_of_the_user`, `a_redirect_to_another_server_asks_again` |
| An edit says what it does and needs consent or a saved decision for this module | `an_edit_extension_asks_before_it_stages_one_undoable_change`, `a_resize_proposal_says_what_moves_and_one_undo_restores_the_length`, `browser_asks_before_it_stages_an_extension_edit`. Findings never replace a name or comment of the user (`names_of_an_extension_do_not_replace_a_name_of_the_user`) |
| A question can be canceled, and neither an unloaded or changed module nor a run without a terminal gets around it | `a_saved_decision_survives_restart_and_unload_until_f6_forgets_it` (a module with another SHA-256 asks again), `a_run_pauses_while_the_user_decides`, `an_edit_leaves_the_process_only_with_a_saved_decision`, `a_request_needs_a_decision_about_its_server`, `a_program_needs_a_decision_too`, `a_service_can_do_nothing_but_answer` |
| The question about a program says that it has all rights of the user | `a_program_waits_for_a_decision_of_the_user`. There is no option for a sandbox, and no manifest can ask for one |

## Not covered

- This HXE run did not measure HEM dialog geometry. The separate
  [F11 comparison](extension-discovery.md) records the catalog and Info
  measurements and identifies each helper's actual execution coverage.
- The native jobs on Windows run the unit tests and the module files. The terminal
  scenarios run on macOS and Linux.
- Lists in a view are complete reports of up to 4,096 rows. A module that has more pages
  by itself, as `zip-entries` does.
