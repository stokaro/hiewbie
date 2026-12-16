# Extension host acceptance

The packaging descriptions below predate the binary HXE replacement. See the
[single-file HXE acceptance](single-file-hxe.md) for the new format, current
artifact identities and separately identified execution evidence. The [packaged editor matrix](portable-extension-runs.md)
records separate runs of all 25 schema 4 examples across the required targets.

This is the evidence for issue [#82](https://github.com/stokaro/hiewbie/issues/82): the
interface that WebAssembly modules use, what they may do, and who decides about it. The
interface itself is described in [ADR 0008](../adr/0008-wasm-plugin-runtime.md). How the
user finds and runs a module is in the [interface acceptance](extension-ui-acceptance.md)
of #83. [Extension coverage](../extension-coverage.md) maps each need of the HEM modules in
#250 to what is there and what is missing. Nothing here says that an original HEM file
runs.

## Where the evidence runs

| Part | File | Where |
| --- | --- | --- |
| Plugin host | `crates/hiewbie-plugin/src/tests.rs` | Native jobs: macOS, Linux and Windows on x86_64 and ARM64 |
| Manifests and decisions | `crates/hiewbie-core/src/extensions.rs` and `extensions/grants.rs` | Native jobs |
| Terminal editor | `crates/hiewbie/src/terminal/extensions_tests.rs` | Native jobs |
| Requests and programs | `crates/hiewbie/src/extension_http.rs`, `network.rs` and `extension_program.rs` | Native jobs; the tests in `extension_program.rs` use shell scripts and run on macOS and Linux |
| Command line | `crates/hiewbie/tests/extension_cli.rs` | Native jobs |
| Terminal session | The extension scenarios of `scripts/pty_smoke.py` | The macOS and Linux jobs |
| Devices | `scripts/linux_device_fixture.py`, `scripts/macos_device_fixture.py` | The Linux and macOS jobs, on a disk image of their own |
| Browser session | `crates/hiewbie-web/src/session.rs` | Native jobs |
| Browser page | `scripts/web_smoke.mjs` | Packaged archive in Chromium |
| Module files | `build/extension-check.sh` | Native jobs, and the Ubuntu, RISC-V and FreeBSD guests |
| Hostile modules | `fuzz/replay/src/extensions.rs` | Native jobs, and libFuzzer in the fuzz job |

## Criteria

| Criterion | Evidence |
| --- | --- |
| A module that only analyzes needs no permission, and reaches nothing else | The analysis tests never open a question. `imports_must_match_the_manifest_and_the_abi` refuses every import that the manifest does not declare, and there is no import that names a file. Another file is read only after the user names it (`an_extension_gets_the_content_of_the_file_the_user_names`) |
| What the manifest does not declare fails without an effect and without a question. Once, session, saved and refused decisions work through the real loader | `a_request_that_the_manifest_does_not_cover_ends_the_run`, `a_program_that_the_manifest_does_not_have_ends_the_run`, `a_row_offers_only_what_the_manifest_declares`, `proposals_outside_the_published_feature_list_are_rejected`; `a_request_waits_for_a_decision_of_the_user`, `a_program_waits_for_a_decision_of_the_user`, `a_session_decision_applies_or_discards_later_proposals_until_unload`, `browser_session_decisions_apply_or_discard_later_proposals` |
| A decision is about one module file and one effect. It ends with unload or Forget, and one decision is enough for an operation with many parts | `a_decision_belongs_to_one_artifact_and_one_effect`, `a_changed_program_asks_again`, `saved_decisions_survive_unload_round_trip_and_are_forgotten_explicitly`, `a_saved_decision_survives_restart_and_unload_until_f6_forgets_it`, `a_redirect_to_another_server_asks_again`. An answer in many parts needs one decision (`a_guest_gets_every_part_of_an_answer_once`). A proposal is bound to the document revision it read (`an_edit_extension_asks_before_it_stages_one_undoable_change`) |
| The command line and services have the same limits. Without a terminal the result is a refusal and not a wait | `an_edit_leaves_the_process_only_with_a_saved_decision`, `a_request_needs_a_decision_about_its_server`, `a_program_needs_a_decision_too`, `nobody_is_asked_without_a_terminal`, `a_service_can_do_nothing_but_answer`. A module with servers or programs cannot call a service at all. hiewbie has no MCP server; `--run-extension` is the only way around the editor |
| Other names of a file, redirects and a replaced program do not get around a decision | `derived_output_is_written_only_to_the_named_new_file` (hard and symbolic links to the open file and to an existing one), `a_redirect_is_reported_and_not_followed`, `a_redirect_to_another_server_asks_again`, `nothing_runs_without_a_decision_about_this_program` (other content under the same name, and the same content in another directory), `a_program_comes_from_an_absolute_directory_of_path`. The question about a program says that it has all rights of the user; no sandbox is claimed |
| The same module sends requests in the native editor and in the browser | Native: `a_request_and_its_answer_arrive_whole`, `nothing_is_sent_without_a_decision`, `a_broken_or_silent_server_is_a_failure`, `a_server_on_this_computer_needs_no_proxy`, and the terminal scenario with `known-file`. Chromium, with the same file: Ask, once, session and never, an answer in two parts, a redirect, status 503, a server that does not allow the site, and a silent server that Escape ends |
| Examples use commands, names and comments, views, formats and changes, and one module does all of it | `examples/plugins`, run by `build/extension-check.sh`. `one_module_shows_marks_visits_and_corrects_a_field` takes `pe-checksum` from the fields to marks and comments, to the bytes, to a correction and its undo; Chromium does the same with the packaged page |
| Each module is built once, and the same file runs everywhere | CI builds the examples from source and compares them with the files in the repository. `build/extension-check.sh` runs 23 of them with the release binaries and prints their SHA-256. The browser smoke compares the bytes that it loads with the same files and prints the same list, with two modules more: `base64-decoder`, which runs only as the service of another example, and `names-to-header`, which needs names that the user saved and has tests of its own |
| Each need in #250 has a row with its state | [Extension coverage](../extension-coverage.md), with the test or example for what works and the reason for what does not |
| A refused edit changes nothing. A run reads staged bytes, and an old result cannot move, mark or change anything | `a_rejected_extension_edit_leaves_bytes_history_and_state_alone`, `denied_and_over_limit_extension_edits_preserve_generation_and_edit_state`, `a_discarded_or_read_only_proposal_leaves_the_document_unchanged`, `a_document_module_reads_the_whole_file_with_its_pending_edits`, `a_document_module_reads_the_bytes_it_has_replaced`, `a_failed_canceled_or_late_analysis_keeps_editor_state_and_a_later_run_succeeds`. A change of up to 256 ranges is one undo step (`a_resize_proposal_says_what_moves_and_one_undo_restores_the_length`) |
| Work on large files reads bounded parts, also above 4 GiB. Derived data and changes of the length are apart from a change in place | `the_zip_example_lists_entries_past_4_gib_and_pages`, `document_reads_cost_fuel_and_small_ones_share_a_step`, `a_large_file_is_read_in_parts`, the run over 4 GiB in Chromium; `derived_output_is_complete_or_absent`, `replaced_ranges_come_back_in_order_from_a_call_that_succeeded` |
| Forms and a view of the module work with the keyboard, the mouse and a resize. What stays active can be taken away | `an_extension_asks_for_its_values_and_remembers_them`, `a_function_key_asks_for_a_value_over_the_view`, `a_view_that_asks_for_its_size_fills_the_dialog_after_a_resize`, `the_parts_of_a_row_are_selected_with_the_keys_and_the_mouse`; `an_extension_follows_the_cursor_until_it_is_stopped_or_unloaded`, `a_key_map_changes_typed_text_until_it_is_turned_off_or_unloaded` |
| One module uses the service of another one | `services_match_by_name_and_version`, `a_caller_shows_one_reply_while_it_waits_for_the_next`, `a_service_runs_in_slices_on_the_limits_of_its_caller`, `a_failed_service_ends_the_run_and_is_named`, `a_follower_stops_when_its_service_is_unloaded`, `an_extension_calls_the_service_of_another_one_while_it_is_loaded`. The two exchange bytes through the host |
| Clipboard, private data, files, programs and this computer | The user gives the clipboard to a module and copies its output; a module has no import for either (`derived_output_goes_to_a_new_file_the_user_names`, `file-diff` in the browser smoke). `private_data_returns_in_the_next_session_until_f6_removes_it`, `each_extension_has_one_bounded_file_of_its_own`, `a_row_changes_the_file_time_only_after_a_question`, `a_program_gets_its_arguments_its_input_and_a_copy_of_the_open_file`, `a_program_ends_with_its_run`, `output_and_copies_have_limits`, `a_server_on_this_computer_needs_no_proxy`. A module reads a loop device on Linux and a disk image device on macOS |
| Failures say what is wrong, and the editor goes on | `modules_without_the_abi_contract_are_rejected_at_load`, `guest_failures_and_malformed_reports_are_rejected`, `the_instruction_budget_stops_a_spinning_guest`, `the_wall_clock_deadline_stops_a_guest_between_fuel_slices`, `a_module_that_does_not_match_its_manifest_is_not_registered`, `browser_cancels_or_times_out_an_analysis_and_verifies_the_module`. The fuzz target runs arbitrary modules and manifests |
| No HEM adapter is needed, and the three kinds of compatibility stay apart | Nothing in this table uses a HEM file. [ADR 0007](../adr/0007-extension-boundary.md) keeps portable modules, rebuilt HEM sources and original HEM files apart |
| The ADR names the boundary and its limits | [ADR 0008](../adr/0008-wasm-plugin-runtime.md): validation of the module, fuel, memory and time, the decisions of the user, and what a program or a server can do after a decision |

## Not covered

- The memory of other processes belongs to #253, and a module cannot ask for more rights
  than the editor has.
- A module speaks HTTP and no other protocol, and it cannot wait for a connection.
- A module cannot open an editor for text of more than one line.
- A browser runs no programs and opens no devices. It hides where a redirect leads, so a
  redirect always fails there.
- On Windows one test runs a program, `a_program_waits_for_a_decision_of_the_user` with
  `sort`. The tests with scripts, such as the one for a program that does not end, run on
  macOS and Linux only.
- No test runs a module on a Windows device.
