# Development workflow

The compatibility, architecture, release, and reuse specifications remain
authoritative. This guide bounds routine development work without reducing their
acceptance requirements.

## Scope and current commands

Identify changed behavior and requirement IDs. Read existing code and nearby
tests first. Use `rg` and bounded reads; follow dependencies when relevant. Avoid
unrelated refactors, speculative abstractions, and repeated context dumps.

The workspace pins Rust 1.101.0 for development and release builds and declares
a minimum supported Rust version of 1.101. `cargo xtask check` validates the
target manifest, rejects tracked files named like HIEW distribution files, and
runs `cargo fmt --all -- --check`, Clippy with warnings denied,
and locked workspace tests, including the portable fuzz corpus replay.
`rust.yml` runs native and compile-only jobs derived from `build/targets.json`;
native jobs retain artifact inspection and compiled-capability JSON. Inspect
the identified commit's runs and report status for actual results; a retained
inspection with unsupported metadata is not successful ABI verification.
The separate `agent-tooling.yml` workflow runs the CI helper's offline
regressions when that helper or its workflow changes.

When a native document or dialog binding changes, or the contract's
[initial binding inventory](compatibility.md#21-initial-binding-inventory)
changes, generate and review the affected tables before rerunning the tests
without the update flag. The document flag also writes the
[contract binding results](reference/native-contract-bindings.md), and the dialog
flag also writes the [Escape and Backspace inventory](reference/native-dialog-ordinary-keys.md).
The contract test fails when a contract key does nothing in its probed state.

```sh
HIEWBIE_UPDATE_FUNCTION_INVENTORY=1 cargo test --locked -p hiewbie --bin hiewbie native_document_function_inventory_matches_resolver
HIEWBIE_UPDATE_FUNCTION_INVENTORY=1 cargo test --locked -p hiewbie --bin hiewbie every_contract_binding_acts_in_its_context
HIEWBIE_UPDATE_DIALOG_INVENTORY=1 cargo test --locked -p hiewbie --bin hiewbie native_dialog_
cargo test --locked -p hiewbie --bin hiewbie inventory
cargo test --locked -p hiewbie --bin hiewbie every_contract_binding_acts_in_its_context
```

<a id="native-dialog-resize"></a>

**Native dialog resize** (UX-FRM-03 and UX-FRM-04)

```sh
cargo test --locked -p hiewbie --bin hiewbie dialog_resize_and_palettes_preserve_every_context
```

The [test](../crates/hiewbie/src/terminal/dialog_resize_tests.rs) keeps a
single terminal open for each row in the [dialog inventory](reference/native-dialog-functions.md).
It starts at 80×25, visits 335×35 and 132×50, crosses the 23×5 minimum on
each axis, shrinks to 0×0 and returns to 80×25. Each resized screen must match a clean
draw, including styled spaces and the visible caret. The original screen must
return. Editor walks also compare bytes, generation, selection, cursor,
pending nibble, mode, edit state and the 100×30 frame before and after the
round trip. The same Classic cells go through all alternate palettes.
Adding a Help or standalone panel row without exercising its renderer fails
the test. This checks Ratatui cells. Use the native terminal replays below
for host input, resize events and terminal restoration.

When changing the advertised native CLI options, update the
[startup inventory](reference/native-startup-commands.md). The
`startup_inventory_covers_every_advertised_native_option_once` test checks
the option list and aliases.

Ordinary workspace builds treat Rust compiler warnings as errors in project
crates. The Apple Silicon native CI job also runs `cargo +stable check
--workspace --all-targets --locked` to catch diagnostics introduced after the
pinned release. Use the same command locally when upgrading Rust.

Run the full PE checksum scan on a Unix filesystem with sparse-file support:

```sh
cargo test --release --locked -p hiewbie --test pe_checksum -- --ignored
```

The x64 Linux native CI job also runs this test. The fixture stores less than
1 MiB and scans more than 4 GiB of logical data. It checks every progress step,
an independent expected checksum, cancellation, and rejection of a preview
after the document changes.

The x64 Linux job also exercises structural history and exact replacement on a
sparse source beyond 4 GiB. It inserts and deletes 16 MiB ranges, overwrites
shifted source bytes, checks undo, redo, and discard, and verifies the final
file's allocated size. Run it on a Unix filesystem that supports sparse files:

```sh
cargo test --release --locked -p hiewbie --test persistence -- --ignored --exact unix::sparse_save_streams_a_sixteen_mib_insert_above_four_gib
```

The x64 Linux job also drives successful block copy and move through a native
PTY. The generated source range crosses 4 GiB and contains 16 MiB of known
bytes. The replay verifies the staged length, Undo/Redo, pre-save file
contents, full destination bytes, sentinels, and sparse allocation after
save and reopen. It prints elapsed time and the peak resident memory across
the editor and its supervisor for comparison with the large-file work in #47.

```sh
cargo build --package hiewbie --locked --release
python3 scripts/pty_smoke.py --binary target/release/hiewbie --high-offset-transfers
```

The separate `large-file-resources.yml` gate turns those checks into explicit
latency, source-read, memory, cancellation, and sparse-allocation budgets. Pull
requests and `main` run the fast 64 MiB dense / 4 GiB sparse tier; the weekly
schedule runs the 512 MiB dense / 16 GiB sparse tier. Reproduce the fast tier
and retain its machine-readable result with:

```sh
mkdir -p target/evidence
cargo run --locked --release --package hiewbie-core \
  --example large_file_resources > target/evidence/large-file-core.json
python3 scripts/large_file_benchmark.py \
  --binary target/release/hiewbie \
  --core-report target/evidence/large-file-core.json \
  --tier fast \
  --output target/evidence/large-file-fast.json
```

The [budget contract](evidence/large-file-resource-budgets.md) lists the exact
limits and evidence fields. Do not compare results across an unrecorded machine,
operating system, filesystem, binary, or commit.

The x64 Windows job also saves a sparse file beyond 4 GiB and checks its bytes
and physical allocation. Run this fixture on an NTFS volume with:

```sh
cargo test --locked -p hiewbie --test persistence -- --ignored --exact windows::windows_sparse_save_keeps_holes_beyond_four_gib
```

For documentation changes, review affected links, requirement references, and
status claims; run `git diff --check` in a Git checkout. Do not create tooling
merely to validate a documentation edit.

Run the same helper checks locally with Python 3.10+:

```sh
python3 -m unittest discover -s .agents/skills/gh-fix-ci/scripts -p 'test_*.py'
```

`cargo xtask build --target TRIPLE` builds the declared application in release
mode with locked dependencies; the WebAssembly row builds only the core.
`cargo xtask targets` prints the validated manifest. `package` assembles a
native Unix tarball or Windows ZIP from matching inspected evidence. `verify-package` also
requires minimum-runtime evidence and verifies the entire deterministic archive.
`verify-release` checks a complete candidate from a clean checkout of its
commit; [build and release section 10](build-and-release.md#10-delivery-phases-and-release-gates)
lists the asset and evidence layout.

`cargo xtask inspect --target TRIPLE --artifact PATH --commit FULL_SHA`
records binary metadata without executing the artifact. It reports target/ABI
mismatches, missing inspection tools and unavailable metadata explicitly.
`cargo xtask validate-evidence --target TRIPLE --artifact PATH --commit FULL_SHA
--evidence JSON` checks a producer's build/inspection/runtime bundle against
the exact bytes, commit and selected baseline. The [build contract](build-and-release.md)
defines the schema, packaging workflow, and remaining platform gates.

`hiewbie --capabilities` and `hiewbie --capabilities --json` report the compiled
implementation catalog without opening a file or terminal. Runtime evidence
and optional research probes remain separate from this report.

## Minimum Linux GNU runtime replay

The [Linux GNU workflow](../.github/workflows/linux-release.yml) runs this replay for
changes to the packager or the guest, and for every release candidate. To run it by
hand, use the [Jammy builder](../build/linux/Dockerfile) on a Linux x64 Docker
context. Copy the tracked source for the requested commit into the builder.
From that source directory run both targets into a fresh output directory.

```sh
HIEWBIE_QEMU_ACCEL=kvm bash build/linux/qualify.sh "$commit" "$output_dir" x86_64-unknown-linux-gnu
bash build/linux/qualify.sh "$commit" "$output_dir" aarch64-unknown-linux-gnu
```

The builder uses a Jammy GNU sysroot for each target, including the GNU ARM64
cross linker. Each replay boots the corresponding Linux 5.15.0-203 kernel
with an Ubuntu Base 22.04.5 root and glibc 2.35, with networking disabled.
The x64 guest needs KVM: start the builder with `--device /dev/kvm` on an x64
host. The x64 minimum accepts only a virtual machine or a native run, so a TCG
result fails `xtask validate-evidence`. GitHub's ARM64 runners have no KVM, so
the ARM64 guest uses full-system TCG. Before the replay, `xtask inspect` checks the
executable and `xtask package` records it in the archive. The guest checks
the extracted executable's SHA-256, exercises startup and native PTY edit,
save, reopen, cancel, and cleanup, then reports its exact runtime versions.
`xtask validate-evidence` and `xtask verify-package` validate the result
against the executable and archive.

Copy the entire output directory to artifact storage before removing the
builder. It contains the signed APT release index hashes, installed builder
package versions, guest input hashes, executable inspection, runtime log,
and archive verification. `accel.txt` names the accelerator, and the report
records KVM as the virtual-machine class and TCG as the emulated class.

The workflow then runs the qualified ARM64 archive on an `ubuntu-22.04-arm`
runner with `python3 build/linux/hardware_replay.py DIST OUT --runner
ubuntu-22.04-arm`. The same guest checks run on the runner's CPU, with its
Ubuntu 22.04 and glibc 2.35 and a newer kernel. `systemd-detect-virt` decides
the class: the hosted runner is a virtual machine, and a container or a QEMU
guest without KVM is refused.
Use the separate terminal application and transport replays for physical
keyboard evidence.

## Bounded fuzz campaigns and portable replay

Routine workspace tests execute the deterministic corpus against the same
handlers used by libFuzzer. The separate `fuzz.yml` workflow runs bounded
coverage-guided smoke campaigns for pull requests and longer scheduled campaigns.
It preserves target, corpus, source and resource-limit metadata. Run the stable
corpus directly with:

```sh
cargo run --locked --package hiewbie-fuzz-replay --bin replay
```

The [fuzzing guide](fuzzing.md) gives the pinned nightly/engine, exact reproduction
and minimization commands, native/WASM replay, corpus provenance and budgets.
LibFuzzer remains outside the application workspace dependency graph. WASM
execution in Node exercises the portable handlers, not browser file/terminal
integration. A campaign with no findings establishes only its recorded bounded
run; retain a minimized generated regression for each discovered defect.

## Native terminal regression checks

Run the real Unix terminal scenarios after building the CLI:

```sh
cargo build --locked --package hiewbie
python3 -m unittest discover -s scripts -p 'test_pty_smoke.py' -v
python3 scripts/pty_smoke.py --binary target/debug/hiewbie
python3 -m unittest discover -s scripts -p 'test_p0_replay.py'
python3 scripts/p0_replay.py --binary target/debug/hiewbie --pty
cargo test --locked -p hiewbie-core --test p0_search
```

`pty_smoke.py --jobs 2` splits the scenarios between two processes, as CI does.
Each process prints the name and the time of its scenarios, and a failure in one
of them fails the command. `--shard 0/2` runs one of the parts alone.

The [shared P0 checks](evidence/shared-p0.md) exercise the same input bytes
and edit expectations in the packaged browser and the Windows prompt job.
For the full Windows profile, run
`python scripts/p0_replay.py --binary target/release/hiewbie.exe --output target/shared-p0`
and pass the absolute path of that new directory as `-SharedP0Directory`
to `windows_prompt_smoke.ps1`. Its working files live in the isolated
console's temporary directory. Reopen checks reuse the editor's output.

The focused Text and Hex qualification covers the viewport, edit boundaries,
encodings, mapped navigation, Files, History, and byte search in #213.

```sh
python3 scripts/pty_smoke.py --binary target/debug/hiewbie --only-native-text-hex
```

Run the window-based replay on a desktop with Kitty and `kitten` installed:

```sh
python3 scripts/kitty_terminal_smoke.py --binary target/debug/hiewbie \
  --commit "$(git rev-parse HEAD)"
```

The replay creates an isolated Kitty window with a private control socket. It
asserts visible cells at narrow and wide sizes, synthetic key delivery through
Kitty, exact saved bytes, and keyboard report redaction. Both sessions exercise
a screen export whose existing destination changes during confirmation. The
replay checks the bytes and timestamps of both output files, the restored
draft and caret, and the last successful path in history. The default-mode
session compares tty and the reported cursor, screen, and DEC input modes
before launch, after exit, and after the key report. Its job-control session
also checks nondefault state while suspended. The JSON report identifies the
executable, terminal version, architecture, observed modes, and measured
viewport sizes. Physical keys and OS shortcut interception require their own
observations.

`scripts/macos_terminal_smoke.py` runs the same scenario in Terminal.app or iTerm2 on
macOS. It types into the window in front and replaces the clipboard, so leave the
keyboard alone while it runs. macOS asks once whether the calling terminal may control
the application and the keyboard:

```sh
python3 scripts/macos_terminal_smoke.py --binary target/debug/hiewbie \
  --commit "$(git rev-parse HEAD)" --application terminal --report target/terminal.json
```

Run the transport replay in a disposable Linux container with Python 3.11 or
newer, tmux, and the OpenSSH client and server. Provide the editor built for the
container architecture. Use a container user allowed to run the test server
and provision its root-owned `/run/sshd` directory with mode 0755.

```sh
python3 scripts/ssh_tmux_smoke.py --binary target/debug/hiewbie \
  --commit "$(git rev-parse HEAD)"
```

The test uses temporary keys, a listener bound to loopback, and private tmux
sockets. It also works with external container networking disabled. The same
fixture runs through tmux, SSH, and SSH into tmux. The replay verifies the
ordinary-key Help path, modified keys, exact saved bytes, tty restoration,
and diagnostic redaction. Add `--extended` to resize the active Search and
screen export dialogs, verify the retained search draft and pending Hex digit,
and check restoration from a nondefault tty with echo disabled and Ctrl+H as
the erase key. Keep the JSON result with its editor revision, runtime versions,
and architecture.

After F9 the direct SSH session checks the terminal backend's redraw.
tmux can combine progress frames and replace style resets. In a tmux
session the driver reads the inner pane until it shows FUO, the edited
bytes and the Quit key, with no pending edit or publication notice.
Each transport must show a replaced file before F10. The driver checks
the exact bytes then and again after returning to the shell. Run
`python3 -m unittest discover -s scripts -p 'test_ssh_tmux_smoke.py'`
to check that a delayed redraw or an unchanged file cannot pass.
SSH and tmux import the PTY driver. Changes to `scripts/pty_smoke.py`
therefore trigger the terminal application matrix on pull requests
and on pushes to main.

For UX-FRM-08 the [terminal jobs](../.github/workflows/terminal-applications.yml)
run the same [P0 sessions](evidence/shared-p0.md) in Terminal.app, iTerm2,
Kitty, Windows Terminal and each Linux transport. Give the Windows Terminal
host script the directory generated by `python scripts/p0_replay.py --output DIR`
as `-SharedP0Directory DIR`. The Unix drivers generate private temporary
inputs before opening the window. Run
`python3 -m unittest discover -s scripts -p 'test_terminal_p0.py'`
to check the driver without a desktop. The Linux transport jobs use a
disposable Debian 12 container on each architecture. Its Rust Bookworm image
is pinned to one multi-architecture digest. The official image follows a Rust
release later, so the job installs the pinned toolchain itself. The test server
accepts only local connections with temporary keys. Neither the image
nor the server is part of an editor package.

To record the generated universal Mach-O signature-review scenario separately,
use:

```sh
python3 scripts/pty_smoke.py --binary target/debug/hiewbie \
  --only-universal-signature \
  --record-universal-signature docs/evidence/native-universal-signature.cast
```

The scenario stages a covered-byte edit in one generated member, reviews every
affected member independently of the selected slice, saves through the ordinary
path, and reopens the exact bytes. The recording is sanitized before publication.

The sparse save scenario waits for checkpoint-sync feedback and partial
full-image staging, then requires Escape to report completed cancellation
within one second, including PTY settling. It verifies the source entry,
bytes, length, and mtime, and retries the retained edit. The stalled checkpoint
worker test separately checks that the terminal acknowledges cancellation and
redraws before the filesystem call returns. The staged save tests also cancel
during final checks and immediately before rename. They check the original
entry, pending transaction, journal cleanup, and exact retry. A separate test
asserts that a cancellation request after publication waits for verification.
The staging worker test stalls a chunk and checks cancellation and resize
before releasing it. It verifies that no later chunk starts and that retry
produces exact bytes. The import test sends Escape after the worker stages
all bytes and checks that the undo history is preserved. The save preparation
test applies Escape while the worker is waiting and verifies that its eventual
temporary output is discarded. The import test rejects a verified snapshot
applied to another open document with the same generation.
Sparse block fill, copy, and move use the same one-second cancellation
budget. They check that the original entry, length, allocation, timestamp,
and sampled bytes remain intact. A blocked-read test verifies resize and
Escape before the last validation read returns. It also checks that a ready
operation can be canceled without losing its prior redo history.
The interrupted-save scenario
kills only the editor that it launched and requires a SIGKILL exit status.
The ordinary session checks still require exact terminal restoration.
The recovery replay uses a generated sparse file and the shipped CLI, then
reopens the verified copy in a fresh PTY. The harness waits for the settled
frame after finishing and any interim publication notice before sending another
command to a completed file write.

Patch export also has an independent, standard-library format verifier. Its
malformed-input, source-precondition and publication regressions run in every
native CI job:

```sh
python3 -m unittest discover -s scripts -p 'test_patch_verify.py' -v
```

The [HEM corpus](hem-corpus.md) of original modules is downloaded only on
request; its manifest and commands are checked offline in every native CI job:

```sh
python3 -m unittest discover -s scripts -p 'test_hem_corpus.py' -v
python3 -m unittest discover -s scripts -p 'test_hem_corpus_run.py' -v
python3 scripts/hem_corpus_run.py report --check
```

Running the corpus itself needs the downloaded modules and a disposable
Windows container; see [Run the corpus](hem-corpus.md#run-the-corpus).

If `CARGO_TARGET_DIR` is set, pass the executable from that directory. The PTY
script uses Python's standard library and generated temporary fixtures.
It sets `XDG_CONFIG_HOME` and `XDG_STATE_HOME` to separate paths in the
temporary directory. This keeps locally installed extensions out of the
F11 menu and isolates recovery drafts. To replay the unmodified v0.1.0
harness, set `XDG_CONFIG_HOME` to an empty temporary directory before
running it.

Use `--record PATH` to capture a successful edit in asciinema v2 format.
`--record-analysis PATH` records the generated PE header/entry/Code/branch/return
workflow followed by dotted-VA navigation and an exact one-byte save. The
`--record-symbols PATH` option records generated PE import-slot, export-target
and forwarded-export record navigation with exact byte-save assertions.
`--record-structures PATH` records TE entry, section target, exact metadata and
unsupported-relocation record navigation with byte-save assertions. The same
scenario also checks file-global record navigation in a second fat Mach-O member.
`--record-elf PATH` records ELF affected-byte and symbol-record navigation,
unknown-target rejection with an unchanged cursor, raw-record navigation, and
exact full-file comparisons after each save.
`--record-search PATH` records the two-field dialog and backward repeat after
cursor movement and Goto, followed by an exact one-byte save.
`--record-structural PATH` records explicit insert mode, truncation confirmation,
fixed-block deletion and discard, and an exact EOF append.
`--record-block-transfer PATH` records overlapping copy, cancellation, undo,
redo, and exact persistence. The same PTY run also validates an insertion move.
`--record-block PATH` records reverse block marking, scoped search, an exact
edit, export cancellation, raw export, and confirmed append.
`--record-cursor PATH` records native Hex and ASCII caret coordinates and
shapes, restoration of pending Hex and Search input after Help, and the mode chooser.
`--record-calculator PATH` records wrapping and checked expression evaluation,
explicit and mixed LE/BE reads, Help, invalid-order and arithmetic diagnostics,
logical overlay reads, and restoration of a pending Hex digit.
`--record-screen PATH` records exact HIEW screen body exports before resize
and in the three views, explicit full-frame UTF-8, mode chooser capture,
cancellation, and confirmed replacement.
`--record-patches PATH` records byte and structural patch review/export, nested
Help, pending Hex input, cancellation, resize and navigation return. The scenario
reproduces both exported files with the independent verifier before separately
saving the source. See [the patch recording](evidence/native-patches.cast).
`--record-files PATH` records startup Files, the mask dialog, a directory
change, reopening and canceling F9, and an exact byte save to the selected file.
This recording uses a generated demo path before rendering. Its terminal
output retains the original cursor positions and cell widths.
`--record-history PATH` records command-line selection, Tab cycling, and
restoration of a file at its previous Hex offset. It uses the same synthetic
fixtures and preserves the original terminal output.
`--record-bookmarks PATH` records storing and restoring separate screen
bookmarks in a synthetic fixture and verifies that the file remains unchanged.
`--record-decode PATH` records automatic raw x86, lettered branch follow and
return, and bitness switching.
`--record-jump-table PATH` records a custom INI, Cyrillic destination input,
the configured return key, and keeping the table across files.
`--record-navigation-return PATH` captures nested Goto and Search return,
including the previous viewport after a view switch and a canceled prompt.
`--record-strings-mouse PATH` captures result selection, double-click navigation,
wheel movement, Type staging and cancellation, nested Help and filter history,
and a stale close release after resize. It checks unchanged source bytes and
mtime before an explicit one-byte save at the mouse-selected string. The same
scenario runs in the full native Unix PTY suite without recording.
The full PTY suite runs in the existing native Unix CI jobs even without
recording options. The fixtures are generated. The terminal recordings cover
[editing](evidence/native-editor.cast),
[nested navigation return](evidence/native-navigation-return.cast),
[analysis](evidence/executable-analysis.cast),
[symbol navigation](evidence/symbol-navigation.cast),
[format structures](evidence/format-structures.cast),
[search repeat](evidence/search-repeat.cast),
[block workflow](evidence/block-workflow.cast),
[structural edits](evidence/structural-edits.cast),
[native cursor](evidence/native-cursor.cast),
[configured Decode keys](evidence/native-jump-table.cast),
[integer editing](evidence/integer-edit.cast),
[calculator](evidence/calculator.cast),
[file selection](evidence/files.cast), [file history](evidence/file-history.cast),
[screen bookmarks](evidence/bookmarks.cast), [x86 Decode](evidence/decode.cast),
and [screen export](evidence/native-screen.cast).
Byte assertions, state assertions, and cleanup checks are the regression gate.

`--record-integers PATH` records Hex bit and typed value editing, nested Help,
overflow rejection, undo/redo, and exact saves. Native Unix CI also runs this
scenario when no recording is requested.

`--record-pe-directories PATH` records resource and certificate navigation and
the exact payload save. Native Unix CI runs the scenario without recording.

The export scenario waits for the new destination to appear or for an
existing destination to be atomically replaced, then checks every byte.
The PTY harness keeps draining output during the same action deadline.
An action that names its committed file gets a longer deadline than an
ordinary key, because the recovery checkpoint flush and atomic replacement
depend on host I/O. A staging update can precede the file commit even when
output goes quiet. Scenario checks for expected screen text wait for each
marker within the action deadline instead of reading only the output before
the first quiet window. After a file switch, for example, the cooperative
Analyze frame can be drawn and go quiet before the new file title arrives.
The Windows prompt replay waits for the `FUO` title marker before reading a
saved fixture. The replacement can briefly hold the original path exclusively.

Run the cursor-height check from an attached Windows console:

```powershell
cargo test --locked --package hiewbie --bin hiewbie -- --ignored --exact terminal::windows_cursor::tests::restores_the_previous_console_cursor_height
```

This verifies the heights of the overwrite, insert and byte editing cursor, a
named shape without a height, and the restoration of both console buffers.
Pair it with cell comparisons to verify the focus location and emulator
rendering.

From an attached Windows console, run the lifecycle failure regression to
check inherited echo, VT output, cursor height and visibility, and the error
diagnostic after the editor releases its modes.

```powershell
cargo test --locked --package hiewbie --bin hiewbie -- --ignored --exact terminal::lifecycle::tests::an_error_restores_the_inherited_windows_console
```

Run the end-to-end fault regression in a disposable Windows console or
ConPTY session. It uses the active screen and a generated temporary file.
It checks raw input and output flags after a failed activation, interrupted
rendering, input and replacement errors, and a console loan and return.

```powershell
cargo test --locked --package hiewbie --bin hiewbie -- --ignored --exact terminal::windows_session_tests::windows_editor_restores_console_after_frame_input_and_replacement_failures
```

In a disposable Windows console of at least 80 by 25 cells, run the
[Quick Edit replay](../scripts/windows_quick_edit_replay.ps1). It changes
the input mode of that console, writes a marker to the primary screen and
injects Win32 mouse and key records. It never sends desktop input. CI also
runs the replay in a fresh 80 by 25 ConPTY.

```powershell
./scripts/windows_quick_edit_replay.ps1 -Binary target/release/hiewbie.exe -IsolatedConsole
```

Run the prompt regression inside a dedicated 80 by 25 Windows test console or
ConPTY. The script replaces the clipboard with generated input and deletes its
temporary fixtures after the run. Inspect the exact candidate first, then pass
the target, source commit, inspection, and report path explicitly. The suite
rejects an emulated process and an inspection that does not identify the same
bytes.

```powershell
$commit = git rev-parse HEAD
cargo build --locked --package hiewbie --release
cargo xtask inspect --target x86_64-pc-windows-msvc --artifact target/release/hiewbie.exe --commit $commit > target/evidence/inspection.json
powershell.exe -NoProfile -File scripts/windows_prompt_smoke.ps1 `
    -Binary target/release/hiewbie.exe -Inspection target/evidence/inspection.json `
    -Commit $commit -ExpectedTarget x86_64-pc-windows-msvc -ExpectedMachine x86_64 `
    -Report target/evidence/windows-console.json -IsolatedConsole
```

The script reads the active console cells and sends native Windows key records.
It uses Ctrl+V, Alt+V, and Shift+Insert and checks rejected clipboard controls,
Help and history cancellation, and the restored primary screen. The scenarios
cover the startup Files picker and History with a Unicode path, Text/Hex/Code,
Goto, branch follow and return, edit/discard/save/reload, read-only refusal,
Search direction through Help, catalog filter and argument recall, return to
the decoder after Raw base entry, CodePg, the string filter, manifest loading
through Help, Dword edits, and HIEW and UTF-8 screen export. They check unchanged
fixture bytes and modification times where no save was requested and exact bytes
after edits.
The terminal runner must drain output while the test is active. The Windows
CI jobs record every named scenario plus exact-commit candidate, OS, CPU,
terminal, and linked-DLL metadata for the native x64 and ARM64 targets.

To run the same regression from a Windows CI process with redirected streams,
start the checked-in ConPTY host. Use a dedicated Windows test session because
the prompt scenario replaces the clipboard.

```powershell
New-Item -ItemType Directory -Force target/evidence | Out-Null
$commit = git rev-parse HEAD
$inputDirectory = New-Item -ItemType Directory target/evidence/conpty-input
$resizeDirectory = New-Item -ItemType Directory target/evidence/conpty-resize
$inputFiles = @(0..12 | ForEach-Object { Join-Path $inputDirectory.FullName "input-${_}.bin" })
$resizeFiles = @(0..2 | ForEach-Object { Join-Path $resizeDirectory.FullName "resize-${_}.txt" })
$argv = @('-NoProfile', '-File', (Resolve-Path scripts/windows_prompt_smoke.ps1).Path,
    '-Binary', (Resolve-Path target/release/hiewbie.exe).Path, '-IsolatedConsole',
    '-ExpectedTarget', 'x86_64-pc-windows-msvc', '-ExpectedMachine', 'x86_64',
    '-Commit', $commit, '-Inspection', (Resolve-Path target/evidence/inspection.json).Path,
    '-Report', (Join-Path (Resolve-Path target/evidence).Path 'windows-conpty.json'),
    '-VtInputDirectory', $inputDirectory.FullName,
    '-ResizeRequestDirectory', $resizeDirectory.FullName)
./scripts/run_conpty.ps1 -Executable (Join-Path $PSHOME powershell.exe) `
    -Arguments $argv -InputFiles $inputFiles -ResizeRequests $resizeFiles `
    -Trace target/evidence/prompt.vt -RequireText 'WINDOWS PROMPT SMOKE PASSED' `
    -RejectTerminalQueries -TimeoutSeconds 90
```

The full Windows CI step supplies thirteen generated input files and a
`-VtInputDirectory` for Search, edit Help, key-report, raw base, and Crypt scenarios.
The child publishes
each file when its field is ready. The host writes the bytes into the ConPTY
input pipe, exercising actual terminal delivery. The scenario uses mouse
capture and checks accepted text, rejection of Enter and F10 inside the
payload, rejection above the 32,768-unit transport cap, ordinary F1, and
restoration of the inherited console input flags. The edit Help scenario
sends a paste containing Enter, F9, and Escape, then verifies the pending
Hex digit by completing the byte and saving it explicitly. The key-report
scenario checks the bytes for Alt+F3 and Alt+P, confirms
that typing and paste contents are omitted, and checks restoration of console
input flags. The raw base scenario covers Shift+Insert and Ctrl+V clipboard
activation, bracketed paste, preserved drafts and carets on rejection, and
the separately confirmed address. The Crypt scenario uses the clipboard to
stage a multiline program. It rejects pasted controls and an oversized length,
keeps the automatic value width, and checks exact bytes after Preview and Apply.
The Windows MSVC jobs record their own results.

The file-set search and replacement scenario uses the Windows clipboard and
console key records in both profiles. It runs commands through contextual Help,
rejects control input and clipboard reads under Help, and verifies that Enter
in Help cannot confirm the write. A subsequent Enter publishes the included
match and exact recovery copy. The excluded file retains its bytes and timestamp.

Windows 10 1809 ConPTY consumes bracketed-paste delimiters before the attached
application can read them: the same `ESC [ 200 ~` frame delivered as VT input
on build 20348 becomes ordinary character, Enter, and function-key records on
build 17763. The minimum x64 qualification therefore uses the explicit
`Windows1809Minimum` profile. It runs the non-VT-injection scenarios,
including the selected baseline's startup, open, navigation, edit, save,
reopen, cancel, and cleanup checks, while the full native CI profiles retain
the raw bracketed-paste and key-report coverage. The profile rejects any OS
other than build 17763, any backend other than raw ConPTY, and any supplied VT
input directory so that it cannot silently weaken an ordinary CI run.

[`scripts/windows_minimum_replay.ps1`](../scripts/windows_minimum_replay.ps1) runs this
profile. Before copying the probe, generate the
[three TEST-006 images](build-and-release.md#identical-images-on-every-host)
on the build host with `python build/host_inspection.py host-inspection`.
Place the generated directory alongside `scripts`, or supply its path
with `-HostInspectionDirectory`. The replay needs no Python in the guest,
so a Hyper-V isolated container of
`mcr.microsoft.com/windows/servercore:ltsc2019` can run it on a newer host. The
[release candidate workflow](build-and-release.md#release-candidates) does the same.
ConPTY on build 17763 reports console code page 0 until a program sets one; the
screen-copy scenario then restores the OEM page.

```powershell
./scripts/windows_minimum_replay.ps1 -Binary target/release/hiewbie.exe `
    -Inspection target/evidence/inspection.json -Commit $commit `
    -Report target/evidence/windows-1809.json
```

Promote the matching inspected CI envelope only after the minimum report has
passed, including `host_inspection`. The promoter binds the same target, source commit, digest, size, native
machine, selected OS/build, profile, scenario count, and three resize requests;
it rejects nonnumeric Windows SDK provenance and removes transient runner paths
from the durable build and inspection records while retaining their parseable
versions and recomputing the inspection digest;
`xtask` then validates the resulting `runtime-verified` record against the
binary and manifest.

```powershell
./scripts/promote_windows_minimum_evidence.ps1 `
    -Binary target/release/hiewbie.exe `
    -BaseEvidence target/evidence/artifact-evidence.json `
    -PromptReport target/evidence/windows-1809.json `
    -Output target/evidence/windows-1809-minimum.json `
    -LogRef docs/evidence/windows-1809-prompt.json
cargo xtask validate-evidence --target x86_64-pc-windows-msvc `
    --artifact target/release/hiewbie.exe --commit $commit `
    --evidence target/evidence/windows-1809-minimum.json
```

For the [final Windows ZIPs](build-and-release.md#release-candidates),
the packaging host runs `python3 build/release_candidate.py windows` with
the full `--commit`, the promoted artifact directories under `--downloads`
and a new `--out` directory. Generate the TEST-006 and shared P0 inputs on
the build host. Pass them to the isolated Windows VM alongside the ZIP,
promoted evidence and the Rust run's separate test DLL. In that VM, with
`$archive` set to the absolute path of the ZIP, run

```powershell
./scripts/windows_archive_replay.ps1 -Archive $archive -Evidence runtime-verified.json `
    -Commit $commit -Fixture .\hiewbie_hem_fixture.dll -HostInspectionDirectory images `
    -SharedP0Directory p0 -Report archive-replay.json
```

The command runs the extracted editor and helper, uses the VM's
clipboard and removes its temporary files. It writes the report after
the console checks and cleanup succeed. Keep the report with the tested
ZIP and the minimum report for `verify-release`.

The native Windows job also runs
`./scripts/windows_wide_layout_replay.ps1 -Binary target/release/hiewbie.exe`.
It opens two separate 160×35 ConPTY sessions, checks both row limits, changes
the setting during a Hex edit and verifies the caret and every saved byte.
Each console also compares End before and after F3 on a 16-byte file,
enters two Unicode OEM characters, and removes an explicit append after
overwriting an unpaired byte.
A `Caret=<column>:<row>` step waits until the caret is visible at that cell,
because a key that only moves the caret leaves the text unchanged. The error
names the expected and the found position.
The Unix PTY suite repeats the layout check with a live resize, stored
preferences and command-line overrides.

For the [display table and byte regressions](evidence/binary-table-editing.md),
run the following supplemental check from Windows PowerShell. Use the
extracted editor in place of the local binary to verify a downloaded ZIP.

```powershell
./scripts/windows_tables_replay.ps1 -Binary target/release/hiewbie.exe
```

Each of the 80×25, 100×35 and 160×35 consoles runs eight cases. The
script creates its own XLT tables and checks the screen cells, caret
and complete file contents. A canceled or read-only case must also keep
the original modification time. The cases cover Unicode OEM byte order,
an incomplete word, a split UTF-8 character, XLT selection during
editing and two controls for Text repeat after a table change.
The traces stay in memory. This replay exercises hiewbie alone.

Run `./scripts/windows_pending_replay.ps1 -Binary target/release/hiewbie.exe`
for the pre-save crash check. Six isolated 80×25 consoles stage an
overwrite, an insertion and an append, exercise early N and Y followed
by F9, skip recovery, restore the draft and check ordinary startup input.
Only the first child is killed. After recovery, Backspace retracts the
last typed byte. The check compares the caret, Undo and Redo, the source
bytes and time before F9, the five saved bytes and the empty journal
directory. The Unix PTY suite also exercises rejection, discard, opt-out
and retraction of a Unicode OEM word on a return through History.

The resize handshake changes the same ConPTY from 80×25 to 100×35, then 64×20,
and back to 80×25 while Search retains its field and caret. A successful full host
run consumes all thirteen input fixtures and all three resize requests. The host
regression separately proves nonzero-exit propagation, bounded trace draining,
missing-marker rejection, unconsumed-input rejection, terminal-query rejection,
timeout, and descendant cleanup:

```powershell
./scripts/test_run_conpty.ps1
```

The shared Windows prompt suite includes `asm-mask.bin` for H19. It enters
`*ret*` one key at a time in x86-16 Decode, checks the six selected offsets
in the title, repeats at EOF, reopens Asm, cancels a new draft, checks
the backward results from 08h and verifies the entire file. The Unix PTY
equivalent is `instruction_mask_search` in [`pty_smoke.py`](../scripts/pty_smoke.py).

For the [113 forward searches](evidence/code-assembly-search-acceptance.md#forward-mask-observations),
run the core regression and supply the editor extracted from the package
to the independent CLI replay. On Unix, add `--pty` to exercise the same
inputs in Decode at 80×25 and 100×35. The PTY replay reads the selected
offset from the title, checks for a missing-target alert on each miss and
reopens Asm after a stationary repeat at EOF.

```sh
cargo test --locked -p hiewbie-core --lib h19_forward_replay
python3 scripts/replay_h19_masks.py --binary /path/to/hiewbie
```

The prompt suite also replays x86-32 instruction search at 80×25. It enters a
slash sequence, repeats through branches with different relative displacements,
cancels a scan of a 128 MiB generated file, and checks that repeat and history
retain the accepted query. It reverses direction through Alt+F7 and checks the
exact displayed offset after Shift+F7. The runner verifies the input mode,
primary screen buffer, fixture bytes, and modification time after exit.

The host opens an 80 by 25 ConPTY, reads output continuously, and starts the test
with the active console devices as its standard streams. See Microsoft's
[ConPTY session setup](https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session)
and [console handle rules](https://learn.microsoft.com/en-us/windows/console/console-handles). It requires the
explicit success marker for the smoke test, propagates nonzero exit codes, and
closes a dedicated job to stop all descendants on timeout. The trace keeps at
most 4 MiB. It also rejects unconsumed input or resize requests and known terminal
query sequences. The native MSVC jobs schedule the prompt and lifecycle replays
and retain per-target traces, the tested executable, and structured run metadata.

Raw ConPTY transport is not Windows Terminal host evidence. The
[terminal application jobs](../.github/workflows/terminal-applications.yml) get it on
hosted runners, where `windows_terminal_host.ps1` opens the window. To do it by hand,
open an 80×25 Windows Terminal pane and run the wrapper below. It requires a live
`WT_SESSION`, runs the architecture and scenario checks through that pane, and
labels the resulting report `WindowsTerminal` rather than `RawConPTY`. Keep the
pane in the foreground: the additional host-input scenarios use `SendInput` so
Windows Terminal itself translates physical Alt+F3 and Ctrl+V. They check the
reported modified key, accepted bracketed text, rejection of pasted Enter/F10,
unchanged bytes, and restored input mode and primary screen. One sends F10 and x
together and expects cmd.exe to read only `x`. The wrapper also
records the installed Windows Terminal package and version; the remaining
deterministic scenarios continue to use explicit Win32 console records.
With `-SessionTests`, the wrapper also runs the console session test that
needs Windows Terminal's console host; the inbox host of Windows 10 does not
encode key records for win32-input-mode. Pass the editor's test program, which
`cargo test --locked --release --package hiewbie --bin hiewbie --no-run` builds.
The Windows Terminal jobs also pass `-HemHost` and `-FirstKeyFixture`
for the [HEM console loan](evidence/terminal-acceptance.md#first-hem-key-in-windows-terminal).
Build both for `i686-pc-windows-msvc` with
`cargo build --locked --release --target i686-pc-windows-msvc -p hiewbie-hem-host -p hiewbie-hem-fixture --features hiewbie-hem-fixture/read-first-key`.
Use this special fixture only for the loan test.

```powershell
./scripts/windows_terminal_smoke.ps1 -Binary target/release/hiewbie.exe `
    -Inspection target/evidence/inspection.json -Commit $commit `
    -Target x86_64-pc-windows-msvc -Machine x86_64 `
    -Report target/evidence/windows-terminal.json -SessionTests $sessionTests
```

The PTY harness keeps a supervisor alive as the controlling session leader
while the editor exits. It checks the editor's exact exit status, restored
termios attributes, and terminal cleanup sequences before releasing that
supervisor. An exit key has the ordinary two seconds to produce an exit
status or leave the alternate screen. In the latter case the harness waits
up to five seconds for the status while answering terminal queries. This
covers the editor's two-second drain when a terminal stops replying after
startup. Only a fresh screen restoration starts this wait, and only once.
Explicit action limits and the session deadline still apply. The terminal
must remain available for cleanup checks on both macOS and Linux.
The lifecycle rule is documented in the inspected
[Darwin session-leader exit implementation](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/bsd/kern/kern_exit.c).

The parent passes its remaining session time to the supervisor. The
supervisor ends the editor only five seconds after that deadline, so a session
that allows a long save, such as the 4 GiB transfers, keeps its editor.

That exit path also waits for terminal output to drain. The parent therefore
keeps consuming master output while reaping the supervisor on both successful
completion and cancellation, with bounded deadlines and cleanup escalation.
Before comparing every termios field, one nonblocking slave read lets Darwin
process its transient `PENDIN` state after returning to canonical input, as
described in the inspected
[terminal read implementation](https://github.com/apple-oss-distributions/xnu/blob/43a90889846e00bfb5cf1d255cdc0a701a1e05a4/bsd/kern/tty.c).
The read rejects any returned input and does not reset, mask, or flush terminal
attributes; the descriptor's original file-status flags are restored afterwards.
The harness regressions use real child processes to check supervisor lifetime,
nonzero/signal exit status, missing raw-mode restoration, unexpected queued input,
timeout cleanup, and screen text that arrives after a quiet window.

On macOS and Linux, use the native compiler to build the PTY fault injector
and run it against the built editor.

```sh
python3 scripts/pty_lifecycle_faults.py --binary target/debug/hiewbie
```

The injector is loaded only into the test editor. It covers render and
publication failures, resize during a gated replacement, and a subsequent
shell command. On macOS it also injects read failure and EOF through libc.
A slow-read case delays every `read` of the viewed file by 100 ms while five
paging keys are queued. It requires the final Hex offset, at least the injected
delay, and at most two file reads per key. A reservation case refuses the
entry exchange and holds the publishing link of a real F9, stops the editor
there, and takes the Recovery offer for the empty path from the command line,
Files and History. It lives here rather than in `pty_smoke.py` because only
the injector can stop the shipped binary between setting the original aside
and linking the edit.

## Select meaningful checks

| Change | Relevant evidence |
| --- | --- |
| Core behavior | Focused unit or command scenarios; a defect-reproducing regression for fixes |
| Editing or storage | Expected bytes and state; applicable discard, undo, failed-save, external-change, boundary, and large-offset cases |
| Save syncs, publication, or recovery | The [restart qualification](adr/0001-document-storage.md#restart-qualification): `bash build/linux/restart.sh <new-output-dir> --filesystem ext4\|xfs\|btrfs --publication exchange --publication fallback` as root in the `build/linux/Dockerfile` image, and `bash build/freebsd/restart.sh <new-output-dir> --filesystem ufs\|zfs` in the `build/freebsd/Dockerfile` image built for `x86_64-unknown-freebsd`. Run both with AppArmor unconfined so the driver can kill QEMU; pass `--device /dev/kvm` when the host has it. `python3 -m unittest discover -s build -p 'test_power_cut.py'` tests the shared driver. CI runs each filesystem on file-layer changes |
| Formats or instructions | Redistributable fixtures, malformed inputs, address mapping, raw fallback; relative-address and patch-span assembly cases |
| Commands, keys, rendering | Headless scenarios, deterministic cell snapshots, appropriate PTY/ConPTY cases, terminal cleanup |
| Documentation site | `npm test`, `npm run check:keys`, `npm run check:plugins`, `npm run build`, `npm run check:links` and `npm run check:browser` in [`docs/site`](site/README.md). A changed key binding or a changed key table of the README also needs `npm run keys`, and a changed example plugin or plugin interface `npm run plugins`. The [README](site/README.md) of the site has the checks that run the program |
| Browser adapter | Actual browser import, navigation, edit, export, and key translation |
| Dependencies or toolchains | Affected consumers, supported feature combinations, license review, implicated target checks |
| Wasm plugin runtime or ABI | `cargo test -p hiewbie-plugin` with hand-encoded rejection cases; `examples/plugins/build.sh --check` after changing an example; `sh plugins/test.sh` after changing a crate that plugins share; notices in `data/notices` for any crate archive without a license file |
| Packaging or release | Artifact inspection and launch/edit/save evidence; mandatory release gates |

Select concrete scenarios from `compatibility.md`. Mode/keymap changes need
terminal snapshots. Editor workflow changes need the specified screenshot or recording;
manual evidence supplements automated regression coverage. Assert observable
behavior, not implementation structure.

Use the repository's formatter, linter, focused tests, and
required gates with its pinned toolchain and locked dependency resolution. Do not
assume package names or blindly enable all features. Tests provide compilation
evidence only for the code and configuration they build; additional checks need
a configuration, target, or gate to justify them.

Bound fuzzing and performance experiments to a stated purpose, inputs, limits,
and environment. Expand checks for concrete remaining risks. Rerun affected checks
after changes; stop optional repetition once evidence is sufficient. A timeout,
missing runner, or skipped mandatory check is never a pass.

## Sources and tooling

Use repository code, manifests, tests, and pinned references first. Consult
upstream primary sources for unresolved API, capability, or license decisions.
Distinguish observed HIEW behavior, upstream capability, planned requirements,
implementation, and verification. HIEW comparisons need the reference version,
terminal, fixture, and date.
The [Hiew 8.63 scenario inventory](reference/hiew-8.63.md) identifies documented
expectations and original-side observations still needed. Cite its scenario ID
for affected commands; passing hiewbie tests does not promote a documented
expectation into observed reference behavior. Do not retry an environment-blocked
reference launch as part of routine code checks.

Keep the [UI-005, UI-008 and UI-011 rows](compatibility-status.md#ui),
[ISA-002](compatibility-status.md#isa-002-x86-extensions) and
[EXT-005](compatibility-status.md#ext-005-original-hem-workflows)
as links to their evidence sections. Give each independent workflow or
instruction family a distinct heading. Keep any gaps next to the evidence. Change the
table only when a requirement changes status. This lets independent changes
to Names, Crypt, replacement and file headers merge without editing a shared
line. The Windows helper, portable runtime, module comparisons and browser
also have separate subsections. Put new terminal cases in the matching
test module when one exists.

### Keeping related parity changes separate

Give each workflow its own heading in the [ledger](compatibility-status.md)
and link it from the requirement row. Put a new observation beside the
workflow it tests. Keep the table row stable while the status and its scope
stay the same. This lets two changes to different parts of a broad
requirement land independently.

For dependent pull requests, target the lower branch until it merges.
Record both heads before merging. GitHub's
[asynchronous merge](https://docs.github.com/en/rest/pulls/pulls#merge-a-pull-request-asynchronously)
includes open requests below the selected one, so select the bottom
request first and supply its tested head SHA. After a squash, fetch the
updated branch and check its new base before attempting a manual merge.
Merging the old branch into the squash can replay the lower change.

For example, after [#1138](https://github.com/stokaro/hiewbie/pull/1138)
merged, GitHub moved [#1140](https://github.com/stokaro/hiewbie/pull/1140)
to `main`. Both file trees and the complete change from lower to upper
head stayed identical. With all four commits available locally, check
that case with

```sh
set -e
git merge-base --is-ancestor "$new_base" "$new_head"
git diff --exit-code "$old_base" "$new_base"
git diff --exit-code "$old_head" "$new_head"
git diff --check "$new_base" "$new_head"
```

If either tree changed, review the differences against the new base and
rerun affected tests. In all cases check the issue links and wait for CI
on the updated head. Keep historical evidence pinned to its original commit.

### Checking the parity inventory

Run `python3 scripts/check_parity_inventory.py` after changing the compatibility
contract, status ledger, UX matrix, HIEW scenario inventory, or native dialog
inventory. It checks unique
IDs, ledger coverage of the contract, and UX requirement references.
The [current totals](compatibility-status.md#implementation-coverage) come from
the status rows in that file. The table at the top of the
[replay](evidence/requirement-replay.md) describes the measured revision.
Use `--verify-replay-links` to check that table against its own ledger in
Git. A mismatch prints the expected table, including all four status counts.
Keep each requirement and replay row under a table header and separator.
A blank line ends the table and an unescaped pipe can hide evidence.
All 157 baseline requirements and 49 UX scenarios must remain present by ID,
including UI-016 and UX-SRCH-06. Each of these rows and each of H01–H25 needs
an input, a named automated check, its result and the limits of the check.
Each UX case also keeps its priority, requirement group and all its
reference links at the measured revision. Generated
[Markdown line links](https://docs.github.com/en/get-started/writing-on-github/working-with-advanced-formatting/creating-a-permanent-link-to-a-code-snippet#linking-to-markdown)
open the source text so the line numbers identify the exact rows.
The owner index must include
the original stories, their two added children, the settings work and
the 25 follow-ups, with at least one owner for every requirement and
scenario. A completed story links its commit or its own acceptance comment.
The [owner index](evidence/requirement-owners.md) must cite the same
revision as the replay. Keep the eight broader obligations and all
54 detailed items from #1 in order. Each item must link to local evidence.
Every H01–H25 entry links to an existing UX row, an implementation issue, and local
evidence or an open reference case. Every UX row must appear in H01–H25 or in
an additional qualification case with a scope, an issue owner, and evidence.
Each unresolved reference question links one of those scenarios to an
observable procedure, a current issue owner, and the existing evidence boundary.
The checker resolves local files and headings and checks the spelling and
destination of each GitHub issue link. Every native dialog context links to
one or more existing HIEW scenarios. The contextual Help audit accounts for
the labels in both pinned Help baselines and checks each group's scenario and
issue ownership. The [capture index](reference/hiew-8.63-capture-index.json)
lists every `docs/evidence/hiew-8.63-*.json` file and points to where it
records the candidate revision, HIEW version, environment, console size,
fixture, expected state, and the document heading with its differences. It
also names the Rust tests, PTY smoke scenarios, or smoke scripts that check the
candidate without the reference. Those checks together must read the resulting
cursor, viewport, document bytes, and transaction state; an `unobserved` entry
gives the reason when one does not apply. The checker resolves each JSON
pointer, heading, test, and scenario, looks for calls that read each result,
and prints the fields recorded as gaps. It cannot tell whether an expected
value is right: review that against the capture. A capture
that names no candidate revision gives the commit that added it. Add an entry
with each new capture.
When changing ownership, verify issue scope and status against GitHub. Include
both open and closed issues to check that each issue exists. Include an open
issue index to verify that each unresolved question still has an active owner.
The open list also checks completion claims in the owner index. Include
`state` and `state_reason` from the GitHub REST API to verify that the
closed stories were completed. An issue number alone checks existence.
Review replacement evidence separately for a duplicate or an issue closed
as unplanned. The release gate in #98 can remain open until the
published archives pass verification.
Pass the Markdown bodies of #1 and #664 with `--owner-sources` to check
each ID against all its assigned stories. This also compares all eight
unnumbered obligations and their owners with #1. It checks the number and
order of the detailed items in each section, whether checked or unchecked.
Review the wording against the linked evidence before marking a task done.
The checker allows additional stories for an ID and can use previously
exported files offline.

```sh
set -eo pipefail
gh api --paginate 'repos/stokaro/hiewbie/issues?state=all&per_page=100' --jq '.[] | select(.pull_request == null) | {number, state, state_reason}' | jq -s '.' > issues.json
gh api --paginate 'repos/stokaro/hiewbie/issues?state=open&per_page=100' --jq '.[] | select(.pull_request == null) | {number}' | jq -s '.' > open-issues.json
gh issue view 1 -R stokaro/hiewbie --json body --jq .body > epic.md
gh issue view 664 -R stokaro/hiewbie --json body --jq .body > follow-ups.md
python3 scripts/check_parity_inventory.py --issue-index issues.json \
    --open-issue-index open-issues.json --owner-sources epic.md follow-ups.md
```

Run `python3 -m unittest discover -s scripts -p 'test_check_parity_inventory.py'`
to exercise the checker with invalid links, missing owners, and duplicate rows.

### Replaying the requirement report

The offline inventory checks each `pty_smoke::` name against the functions
selected by `--only-requirements`. Each must occur exactly once in that
selection, even when several report rows name the same probe.
The macOS arm64 job checks that every Rust probe in the report still has
exactly one matching test. Run `cargo test --workspace --locked --tests -- --list`
and pass its stdout to `python3 scripts/check_parity_inventory.py --rust-list FILE`.
This checks discovery only. With the measured commit in local history, add
`--verify-replay-links` to check every scenario line number against that
commit and confirm that all cited story commits belong to its history.
Every owner link in the eight unnumbered obligations must identify
a distinct story in the index for that obligation. The checker also
requires the 54 detailed acceptance rows and their local evidence links.
The checker prints progress from the current ledger. The remaining evidence
column instead describes the ledger at the measured revision. Use a dash
(`—`) for Implemented and Verified rows and explain each Partial or
Planned row. The history check compares these sets by ID.
The macOS arm64 job checks out history for this check. Plain offline
validation works in a source archive or a shallow checkout.

Completed TERM-001, TEST-006 and TEST-014 rows link to separate sections
in the ledger. For each of these rows the inventory checks the measured
revision, the linked evidence and the candidate's archive list. The
printed checksums must match the [verifier output](evidence/main-candidate.json)
and cover every required target and supplemental package exactly once.
Keep the complete output and its SHA-256 in the [report](evidence/main-candidate.md).
The inventory checks the output digest, native targets, minimum runtime
classes and versions. It checks each Windows ZIP on the selected build,
the separate ARM64 Linux hardware replay, each universal macOS input
and distinct current and minimum Google Chrome results. With
`--verify-replay-links` it uses the manifest and checks the `Cargo.lock`
digest at the measured revision. Offline it uses the local manifest.

To compare a fresh result, run [`verify-release`](build-and-release.md#10-delivery-phases-and-release-gates)
on the [same candidate](evidence/main-candidate.md) in a clean checkout
of its source commit. Redirect stdout to a file outside that checkout.
In the checkout containing the report, pass the file to
`python3 scripts/check_parity_inventory.py --verify-replay-links --candidate-report FILE`.
The full JSON result must match. This comparison checks the evidence
record. Only `verify-release` checks the actual archives.
For a published version, [download and verify the release](build-and-release.md#checking-the-published-release).
Pass the result, the GitHub release metadata and the independently resolved
tag commit to the inventory. Keep the candidate and release downloads in
separate directories so that a missing upload cannot pass by accident.

Test [tag publication](build-and-release.md#automatic-publication-on-a-version-tag)
with `python3 -m unittest discover -s scripts -p 'test_publish_release.py' -v`.
These tests use generated files and a local stand-in for the GitHub CLI.
They exercise a partial upload, a changed draft or tag, repeated runs and
the independent read-only download. They require no release credentials.

The portable HEM job also checks for a passing
result for each of its four exact Kiewtai filters with the fixture and host
present. After a test rename, update the caller and rerun the report before
changing its recorded revision.

The [per-ID report](evidence/requirement-replay.md) samples each requirement,
UX scenario and reference workflow
on a named revision. On a Unix host with a sparse filesystem, run from
a clean checkout. The PTY subset uses temporary generated files and the
native debug executable. The two large-file tests run in release mode.
The local log can include build paths. Keep it outside the repository.

```sh
log=$(mktemp)
(
    set -e
    git rev-parse HEAD
    cargo build --locked -p hiewbie --bin hiewbie
    cargo xtask check
    cargo test --release --locked -p hiewbie --test pe_checksum -- --ignored
    cargo test --release --locked -p hiewbie --test persistence -- --ignored --exact unix::sparse_save_streams_a_sixteen_mib_insert_above_four_gib
    python3 scripts/pty_smoke.py --binary target/debug/hiewbie --only-requirements
    git rev-parse HEAD
) > "$log" 2>&1
python3 scripts/check_parity_inventory.py --replay-log "$log"
```

The [measured replay](evidence/requirement-replay.md#reading-the-results)
also accounts for the tests that the ordinary suite skipped. On macOS ARM64,
the two sparse tests above and seven HEM checks accounted for all nine.
Use the [generated DLL and module checks](dependencies.md#selected-portable-hem-dependency)
and the native [live transaction replay](../experiments/hem-loader/README.md#live-document-and-transaction-replay)
to reproduce the seven. Capture these additional runs in a separate log
with `git rev-parse HEAD` as its first and last lines, just as above.
Keep private inputs and logs outside the checkout.

```sh
python3 scripts/check_parity_inventory.py --replay-log "$log" --ignored-log "$extra"
```

The checker matches the ignored names to the Cargo summaries in the
workspace log. Each needs exactly one pass across the two logs.
The revisions must agree. Add `--verify-replay-links` to require the
revision named in the published report.

For a new published snapshot, use the full commit from the passing log for
the measured revision. Run `python3 scripts/replay_scenarios.py FULL_COMMIT`
to print the 49 Markdown rows for the UX section. Review them against the
matrix and reference, update the [owners](evidence/requirement-owners.md)
and results, and rerun with both `--verify-replay-links` and
`--replay-log "$log"`. Together these options require the log revision to
match the measured revision in the report. Later edits can move lines
in the working tree without moving the links in the published snapshot.

The optional check requires matching revision lines, a row for every ID,
and exactly one passing result for each distinct named check. A shared
test can cover more than one requirement. Keep the Cargo test output in
its default format. The validator reports the rerun revision without
changing the historical results. It cannot verify a clean checkout, infer
that a test covers the full contract, or qualify another platform.

### Provenance

Record reused material's repository, path, exact commit, license, retained notice,
destination, and changes. Record fixture provenance. GridCraft's MIT option does
not license `craft-common-actions`. Keystone is not MIT; iced-x86's assembler API
is not a textual parser. Native engine licenses require separate review. See
`references-and-reuse.md` for the complete policy.

RTK is optional developer tooling, not an application dependency. See
[agent tools](agent-tools.md) for setup, raw-log retention, and exit-status checks.
Preserve complete diagnostics when reducing output.

## Completion

Report changed behavior, requirements, actual checks and results, and unverified
capabilities. Distinguish native, VM, emulated, cross-built-only, and browser
evidence. Focused checks do not reduce the full release matrix, runtime evidence,
checksums, notices, or published-asset verification required for release claims.
