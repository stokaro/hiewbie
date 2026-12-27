# Terminal application acceptance

This is the evidence for issues [#40](https://github.com/stokaro/hiewbie/issues/40) and
[#216](https://github.com/stokaro/hiewbie/issues/216): hiewbie in real terminal
applications, and the keys that reach it there. The contract is
[ADR 0002](../adr/0002-terminal-input.md).

## Measured applications

All of these passed in one run of the
[terminal application jobs](../../.github/workflows/terminal-applications.yml) at
`db613b5952d3a92ba88d062ef63678d7537c1720`,
[run 48822255853](https://github.com/stokaro/hiewbie/actions/runs/48822255853). The jobs run
again for each change of the terminal code.

| Application | System | Machine | Report |
| --- | --- | --- | --- |
| Terminal.app 2.14 | macOS 15.8.3 | x86_64 | [report](terminal-applications/terminal-app-x86_64.json) |
| Terminal.app 2.14 | macOS 15.8.2 | arm64 | [report](terminal-applications/terminal-app-arm64.json) |
| iTerm2 3.7.9 | macOS 15.8.3 | x86_64 | [report](terminal-applications/iterm2-x86_64.json) |
| iTerm2 3.7.9 | macOS 15.8.2 | arm64 | [report](terminal-applications/iterm2-arm64.json) |
| Kitty 0.51.1 | Linux | x86_64 | [report](terminal-applications/kitty-linux-x86_64.json) |
| Kitty 0.51.1 | Linux | aarch64 | [report](terminal-applications/kitty-linux-aarch64.json) |
| Windows Terminal 1.23.20211.0 | Windows build 26100 | x86_64 | [report](terminal-applications/windows-terminal-x86_64.json) |
| Windows Terminal 1.25.3131.0 | Windows build 26200 | ARM64 | [report](terminal-applications/windows-terminal-aarch64.json) |

Other paths have records of their own: tmux, OpenSSH and SSH into tmux on
[Linux x64 and ARM64](linux-ssh-tmux-transport.json), the
[minimum Linux system](linux-gnu-minimum.md), xterm 379 in
[ADR 0002](../adr/0002-terminal-input.md), and Kitty on
[Apple Silicon](kitty-screen-publication-recovery.json). The signed macOS archive passed
its PTY checks on both architectures of [macOS 15](../adr/0002-terminal-input.md#terminal-application-and-runtime-evidence).

## P0 in terminal applications and transports

The [shared P0 inputs](shared-p0.md) cover 13 UX cases. UX-FRM-08 applies
them to the [terminal application jobs](../../.github/workflows/terminal-applications.yml).
A passing `shared_p0` report requires 21 editor launches in each terminal.
These include a read-only refusal, seven saved files reopened from disk
and an unchanged file reopened after discard. The two interactive searches
check each cursor position, including repeat after an intervening Goto.

The [Unix driver](../../scripts/terminal_p0.py) keeps a single window
or connection open across launches. A supervisor checks the terminal
discipline after each exit. The controller reads the title, access state,
Help and search markers from the terminal, checks bytes and modification
times before F9, then compares the whole file and checks the new view.
It waits for a distinct return marker before the next process can start.
The [Windows driver](../../scripts/windows_p0_replay.ps1) checks the
same inputs in Windows Terminal through the isolated console suite.
The reports identify the revision, architecture and covered cases.
Input comes from System Events, Kitty's control socket, the Windows
console driver or a PTY. Physical keys have their own results below.

On December 20, 2026 the x64 [Linux package](https://github.com/stokaro/hiewbie/commit/62ab66290ec6b63534874fa5e55e083a455b0baf)
passed the 21 launches through each of tmux, loopback SSH and SSH to
tmux on Debian 12 with tmux 3.3a and OpenSSH 9.2p1. The extended transport
checks passed too. The Help fallback now checks the one-line Insert field
with its default count and byte unit. The old check looked for the word
Insert in the top border after the prompt had moved to the field row.
The earlier application reports above predate these shared checks.

The [eight jobs in the first complete replay](https://github.com/stokaro/hiewbie/actions/runs/50634152192)
passed at `433440dd`, the test merge of [#1104](https://github.com/stokaro/hiewbie/pull/1104).
It has the same Git tree as `88486535`. The reports identify 294 successful
launches across 14 application or transport and CPU combinations. On both
architectures, the 21 launches covered the same 13 P0 cases in Terminal.app
2.14, iTerm2 3.7.10, Kitty 0.51.1, tmux 3.3a, OpenSSH 9.2p1 and SSH to tmux.
Windows Terminal 1.23.20211.0 on x64 and 1.25.3131.0 on ARM64 each passed
74 console scenarios, including those 21 launches, plus both HEM key checks.

At [`0f484e99`](https://github.com/stokaro/hiewbie/commit/0f484e99d9594ddadeaf4b4800e584021334b5ef), all eight
[Terminal applications](https://github.com/stokaro/hiewbie/actions/runs/50670193071) jobs passed. The reports accounted for the
same 294 P0 launches. The [release run](https://github.com/stokaro/hiewbie/actions/runs/50880198795)
at [`8026a710`](https://github.com/stokaro/hiewbie/commit/8026a7105601316471c00008841a01293283a4ad) repeated all 294.
The [candidate workflow](main-candidate.md#producer-runs) requires a
[terminal run](../build-and-release.md#release-candidates) for each revision.

## Dialog resize and palettes

The [inventory walk](../../crates/hiewbie/src/terminal/dialog_resize_tests.rs)
in [#1106](https://github.com/stokaro/hiewbie/pull/1106) passed on macOS ARM64
at `f13e91e1`. All 272 rows reached the renderer, including four macro Help
rows, five executable header Help rows and four standalone Files and History
Help rows. Before those separate routes were connected, the observer reached
259 rows. The [test procedure](../development-workflow.md#native-dialog-resize)
lists the size transitions, restoration checks and document assertions.

The later [damaged-edit review](../ux-deviations.md#spill-01) adds three
contexts for the range list and both destinations. On macOS ARM64 the
same resize and palette walk passed all 275 contexts. The [save replay](../../crates/hiewbie/src/terminal/salvage_tests.rs)
also verifies that the final page fits at 54×13 and that a smaller
window cannot authorize a partial write.

The [pre-save recovery offer](../ux-deviations.md#spill-02) raises the
native total to 276 contexts. The macOS ARM64 resize and palette walk
passed all 276. At 54×10 the [review tests](../../crates/hiewbie/src/terminal/pending_tests.rs)
check the last instruction and the accepted keys. Narrower windows block
both recovery and deletion. The [PTY test](../../scripts/pty_smoke.py)
kills a real editor before F9, reopens the unchanged file, skips or
discards the draft and separately saves and reopens the exact five bytes.
The [Windows replay](../../scripts/windows_pending_replay.ps1) passed
on x64 in a Windows Server 2022 Hyper-V container. It uses three separate
80×25 ConPTY sessions, with a forced exit only before F9, followed by
skip, explicit acceptance, Undo, Redo and save. Both terminal replays
use generated data. They measure hiewbie's recovery behavior.

The comparison uses actual Ratatui cells after each resize. It includes
styles, spaces and visible caret coordinates. Every Classic cell goes
through both accessible palettes to check glyphs and visibility. The
[role tests](../../crates/hiewbie/src/terminal/palette.rs) measure contrast
and check emphasis for focus, selection, the marked block, pending bytes,
unavailable commands and errors. The [native PTY](../settings.md#verification)
uses actual theme settings and compares saved bytes. These are hiewbie checks
for UX-FRM-03 and UX-FRM-04. The [Windows observation](hiew-8.63-windows-observation.json)
covers representative HIEW cells.

## Recovery with terminal modes active

For UX-FRM-07, the [fault replay](../../scripts/pty_lifecycle_faults.py)
runs the editor inside a disposable Unix PTY. It checks the diagnostic,
termios, cursor, screen buffer, bracketed paste, focus, mouse tracking,
Kitty keyboard mode and a shell command after exit. Failed replacement
must preserve bytes and modification time. A render failure during the
last write must let the worker finish. The [Windows regression](../../crates/hiewbie/src/terminal/windows_session_tests.rs)
checks frame, input and replacement failures with an attached console
and a subsequent shell command.

The [native jobs](../../.github/workflows/rust.yml) run the PTY faults on
macOS ARM64 and Linux x64, with read failure and EOF on macOS. The Windows
jobs use raw ConPTY on x64 and ARM64. The
[lifecycle contract](../adr/0002-terminal-input.md#terminal-lifecycle)
describes signal handling and the limits of recovery after a forced exit.

## Windows Quick Edit and Far 3

[Hiew 8.68](https://eugenys.blogspot.com/2019/08/868.html) mentions turning
off Quick Edit. [Hiew 8.73](https://eugenys.blogspot.com/2021/04/873-30.html)
separately mentions Far 3 on Windows 10 in legacy console mode. Neither
announcement identifies what a hiewbie session inherits. No later Hiew
binary was used here.

On Windows Server 2022 x64 in Hyper-V isolation, the old editor dropped
Insert and automatic window positioning during capture. Starting with
input mode `0x1E7`, the active mode was `0x298`. The
[Windows input adapter](../../crates/hiewbie-windows-input/src/state.rs)
now retains both bits, giving `0x3B8` with VT input. It applies the
[SetConsoleMode contract](https://learn.microsoft.com/en-us/windows/console/setconsolemode)
to the current raw mode. It leaves global preferences alone.

The [parent replay](../../scripts/windows_quick_edit_replay.ps1) passed
separately in an attached 99×45 console and a fresh 80×25 ConPTY. The
parent starts with mouse reporting off. It sends a backward drag on the
first Hex row, then `]`, `[`, F3, Esc and F10.

| Inherited Quick Edit | INI Mouse | During editing | Result in both hosts |
| --- | --- | --- | --- |
| On | On | Editor requests mouse input and clears Quick Edit | Select 03h through 05h, visit both ends, cancel at 03h |
| Off | On | Editor requests mouse input, Quick Edit stays off | Same selection and cancellation |
| On | Off | Host retains Quick Edit, editor ignores mouse records | No selection, cancel at 00h |
| Off | Off | Neither Quick Edit nor editor selection | No selection, cancel at 00h |

In each case the parent recovered its input and output flags, cursor
position, size and visibility, and primary screen. No editor key remained
for the prompt. The [lifecycle test](../../crates/hiewbie/src/terminal/windows_session_tests.rs)
also passed in each host. It checks raw modes after failed activation,
frame, input and replacement errors, and through lending, reclaiming,
lending again and releasing the console. Both tests used x64 binaries
built with cargo-xwin and executed on Windows.

### Far 3 launch

[Far 3.0.6768.5086 x64](https://github.com/FarGroup/FarManager/releases/tag/ci/v3.0.6768.5086)
ran in the attached console with no plugins, macros or saved profile
(`-p -m -ro -s` with temporary profile paths). From its command line,
launch `hiewbie.exe --mode=hex --offset=0 --ini=m.ini view.bin` with a
generated 64-byte file. Repeat the drag and key sequence above with
`Mouse=On` and `Mouse=Off` in the `[HiewIni 5.03]` section. The first
selected 03h through 05h, the second stayed at 00h. After each F10, Far
displayed both panels and its prompt, with the original input (`0x1B8`)
and output (`0x17`) modes and the same visible cursor at column 5, row 43
(zero based), size 15. Far accepted the next typed character and exited
normally after its own confirmation.

The drag uses console input records. It tests editor routing and observed
mode flags. A GUI host's physical selection gesture, Windows Terminal and
the historical Windows 10 legacy console were outside this run. No
support requirement or shared cause follows from the historical note.

## Keys that reach the editor

Each replay sends these keys and reads them back from `hiewbie --key-report`. An empty cell
means that the replay does not send the key to that application.

| Key | Terminal.app | iTerm2 | Kitty | Windows Terminal |
| --- | --- | --- | --- | --- |
| Shift+F7 | Yes | Yes | Yes | Yes |
| Shift+F5, Shift+F12 | Yes | Yes | | |
| Shift+F3 | Nothing arrives | | | |
| Option or Alt+F3 | Arrives as F8 | Yes | | Yes |
| Option or Alt+P | macOS types `π` | Yes | Yes | Yes |
| Ctrl+F7 | | Yes | | Yes |
| Insert | Nothing arrives | Only the release | Yes | Yes |
| F11 | macOS takes it | macOS takes it | Yes | The application takes it |
| A modifier alone | Has no code for it | Not sent | Shift, with its release | Alt |
| Release of a key | Has no code for it | Yes | Yes | |
| Esc | Yes | Yes | Yes | Yes |

System Events changes the state of a modifier without naming a key, so the replay cannot
send one alone to iTerm2. By its source, iTerm2 sends the codes of the Kitty protocol for
a real one. Windows Terminal drops a modifier alone in its usual mode, so the editor asks for
the mode with every key record; see
[ADR 0002](../adr/0002-terminal-input.md#modifier-input-and-fallback).

Where a key does not arrive, another way needs only ordinary keys, and the replays use it:
Ctrl+N for F11, Ctrl+B for Insert, Ctrl+P for Alt+P, and F1 with Tab for each layer of the
function keys.

## Criteria of #216

| Criterion | Evidence |
| --- | --- |
| Which Option, Alt and modified function keys arrive, with Shift+F7, F11 and Insert | The table above. Shift+F7 repeats a search in the macOS and Linux replays, and the next edit changes the byte that it found |
| Normalized actions, and the release or repeat of a modifier | `received_keys` of the reports. Kitty reports the press and the release of Shift, and Windows Terminal the press of Alt; the PTY scenarios send repeats |
| Bare Escape cancels a prompt | Each replay closes Search with one Escape and goes on in the same view |
| An ordinary key when a chord is taken | Ctrl+N, Ctrl+B and Ctrl+P in the replays; F1 and Tab in the Linux transport replays and the PTY scenarios |
| The arrow fallback of macOS | Ctrl+Home and Ctrl+End go where Cmd+Up and Cmd+Down go. Kitty on macOS delivers Cmd with the arrows; iTerm2 needs the optional profile. [Observations](../adr/0002-terminal-input.md#modifier-input-and-fallback) |
| The key report names the transport and the key, and no typed or pasted text | The macOS and Linux replays type and paste into the report and look for the text. On Windows `vt-key-report-redaction` does this in ConPTY. [Privacy of Option and Alt text](native-key-report-text-privacy.json) |
| The state before the start comes back after an exit and after a failure that the user can correct | `default_terminal_modes` and `inherited_terminal_modes`: cursor shape and visibility, alternate screen, bracketed paste, focus, mouse and mouse coordinates are equal before and after. Between them the replay refuses a screen export, whose draft stays |
| Suspend and resume with another size | The second session of each macOS and Linux replay: the terminal has its own state while the editor is suspended, and the same dialog and pending digit come back at 100×34. Windows has no suspend |
| Default and other states at the start | The first session has the defaults of the application. The second one starts with echo off, another erase key, a hidden bar cursor and bracketed paste |
| What a terminal cannot answer | Terminal.app answers no query about its modes, so `reports_terminal_modes` is false there. The replay then checks the primary screen, the tty settings and the next command. The editor resets what it has set itself |
| The shell works afterward | Each macOS and Linux replay runs a command in the same window. On Windows the input mode and the primary screen are compared after each scenario, and no key press that a shell would read may wait in the console. In Windows Terminal cmd.exe then reads the key typed after the exit key; see [input after exit](#input-after-exit-in-windows-terminal) |

## Criteria of #40

| Criterion | Evidence |
| --- | --- |
| Function keys, modifiers, Option and Alt, Escape and a keyboard without Insert | The table above, with the other ways |
| Unicode, combining and wide characters in a path | Each macOS and Linux replay opens a file with a wide character and a combining mark in its name. Windows opens one in `files-history-unicode-path` |
| Tiny and large windows and a resize | Search keeps its draft at 80×25, 96×30, 23×8, 120×35 and 96×30 (`dimensions`). The [minimum Windows replay](../compatibility-status.md) has three resizes; a Windows Terminal window keeps its size in these jobs |
| The first look at the layout of the reference | The first frame of Terminal.app, iTerm2 and Kitty has the same characters as the one in a bare PTY, and all six frames are the same. The [paired comparisons](../reference/hiew-8.63.md#x86-decode-viewport) check these cells against HIEW 8.63 at 80×25 |
| Deliberate differences on narrow screens | [ADR 0002](../adr/0002-terminal-input.md) (shorter rows, and a message when nothing fits) and [commands](../commands.md) (the slots of the function bar) |
| A versioned record for each cell of the matrix | The reports above and the [matrix](../adr/0002-terminal-input.md#terminal-application-and-runtime-evidence). A report names the application and its version, the system, the machine, the commit and the SHA-256 of the editor |
| A replay instead of steps by hand | `scripts/macos_terminal_smoke.py`, `scripts/kitty_terminal_smoke.py` and `scripts/windows_terminal_smoke.ps1`, run by the jobs |

## Contextual key checks for #665

At [698d2c45](https://github.com/stokaro/hiewbie/commit/698d2c45c2397be11735afe4a608049396917d42),
the following checks passed on macOS arm64 with generated input. These are
candidate results. The [8.63 observations](../reference/hiew-8.63.md#differential-scenario-inventory)
and the [physical-input question](../reference/hiew-8.63.md#unresolved-reference-questions)
remain separate.

The [document table](../reference/native-document-functions.md) gives every
modifier layer, command ID or native action, and availability reason. The
[contract replay](../reference/native-contract-bindings.md) exercises the
initial bindings on a generated PE32+ image starting at 200h. The
[dialog table](../reference/native-dialog-functions.md) identifies the
local handler and Help alias. In the table below a dash means there is no
binding in that layer. The file is writable.

| Receiving state | F2 | F3 | F9 |
| --- | --- | --- | --- |
| Text view | Wrap toggle | — | Files |
| Hex or Code view, no mark or still marking | Export unavailable | Begin edit | Files |
| Hex or Code view, mark complete | Export block | Begin edit | Files |
| Text or Hex edit | — | Restore current byte | Save |
| Code edit | Assembler | Restore current byte | Save |
| Text Search | Direction | Case | — |
| Base list, Base value or Goto draft | — | — | — |
| Integer bits | Invert | Undo local change | Apply to pending edit |
| Names list | Save annotations | Bookmark | — |
| Pending patch review | Export patch | — | — |
| Save Copy As, checkpoint, staging or replacement | — | — | — |
| Device write recovery | — | — | Retry reconciliation |

- `document_help_runs_the_same_action_as_each_function_key` compares direct
  input with the layer menu and applicable Help rows, including the resulting
  screen, action, cursor, selection, editing state, generation, dirty flag and
  bytes. `document_editor_commands_match_headless_replay` checks portable editor
  commands with the same fixture. Dialog-local operations stay in the dialog.
- `native_dialog_function_inventory_matches_rendered_bindings` checks Ctrl in
  the Base list and value field, and Shift in Search Files, Names and patch
  review at 100×30. Modified F9 leaves the entire state intact. Both release
  and focus reset restore the ordinary footer. F1 opens contextual Help and
  Escape restores the original cells and caret. The [ordinary-key replay](../reference/native-dialog-ordinary-keys.md)
  also checks Escape and Backspace with the modifier down, then plain Escape
  after release. `device_save_panels_own_commands_and_keep_reconciliation_explicit`
  covers Retry independently of ordinary document Save.
- `kitty_modal_modifiers` in [the PTY suite](../../scripts/pty_smoke.py)
  sends the corresponding enhanced key and focus reports at 80×25. It
  opens Help after each reset, checks the draft and caret, and checks that
  the original 1,024 bytes and modification time survive through patch
  review. The one document save changes the first two bytes from
  `00 01` to `44 A1`. The next shell command must run after exit.
  The same run passed `kitty_modified_dialog_escape`, `kitty_modifier_help`,
  `modifier_help`, `terminal_application_keys`, `terminal_key_report` and
  `inherited_private_modes`.

### Physical keys on macOS

On December 17, 2026 the owner pressed the chords on the built-in keyboard of
an arm64 Mac with macOS 27.2.1, in Terminal.app 488.9 at 80×25 and in iTerm2
3.7.10. The candidate was a debug build of
[`4b54accb`](https://github.com/stokaro/hiewbie/commit/4b54accb2b59567203342a73341033018f28920f),
merged as `77319c3e`, on a generated 4,096-byte file. `script -r` recorded the
terminal input and output. The [record](macos-physical-keys-665.json) lists
each chord, the bytes that arrived and the result.

| Case | Terminal.app 488.9 | iTerm2 3.7.10 |
| --- | --- | --- |
| F2, F3, F9, F10 | Delivered | Delivered, with release events |
| Shift, Ctrl or Option held alone | Not reported; the footer stays plain | The footer shows that layer until release |
| Shift+F7 | NextSr | NextSr |
| Ctrl+F5 | Kept by macOS; Base does not open | Base opens; Ctrl held in Base shows its layer |
| Option+F8 | Arrives as Shift+F5 (`ESC [25~`) | Select table |
| Command+Up and Command+Down | Kept by Terminal.app for its marks | Not observed |
| Focus lost with Ctrl held, then Right | No focus report; Right moves one byte | The footer returns to plain on focus loss; Right moves one byte |
| Edit, restore and save | Exact bytes on disk | Exact bytes on disk |
| Exit | Modes restored | Modes and Kitty flags restored; no release reaches the shell |

The owner's Command and Control keys are swapped, so Command+arrows in iTerm2
reached macOS as Control+arrows, which Mission Control keeps. The earlier
iTerm2 3.7.9 trial in [ADR 0002](../adr/0002-terminal-input.md) covers
Command+arrows with the forwarding profile. Windows Terminal is recorded
[below](#physical-keys-in-windows-terminal). [Issue #666](https://github.com/stokaro/hiewbie/issues/666)
tracks the remaining comparison of intercepted shortcuts with menu, catalog
and macro routes.

### Physical keys in Windows Terminal

On December 18, 2026 the owner pressed the chords in Windows Terminal
1.25.3131.0 at 80×25 on Windows 10 IoT Enterprise LTSC 2021, build 19044.7943,
x64, as a standard user. The keyboard was the owner's Mac keyboard in a Remote
Desktop session, so Windows received the keys from the session and not from
`SendInput`. The candidate was the x86_64 release package that CI built from
[`96f22686`](https://github.com/stokaro/hiewbie/commit/96f22686c514fe53f240cf4f95fb43db2d34970b)
(#872, merged as `eec8ebf5`). Its sources differ from the macOS candidate only
in the HEM loader. The file was the same generated 4,096 bytes. A guide
script named each step and took a screenshot after it; the screenshots are not
kept. The [record](windows-terminal-keys-885.json) lists each case.

| Case | Windows Terminal 1.25 |
| --- | --- |
| F2, F3, F9, F10 | Delivered |
| Shift, Ctrl or Alt held alone | The footer shows that layer until release |
| Shift+F7 | NextSr |
| Ctrl+F5 | Base opens; Ctrl held in Base shows its layer |
| Alt+F8 | Select table |
| Focus lost with Ctrl held | Not observed |
| Click on the title bar, then Right | The footer is plain; Right moves one byte |
| Edit, restore and save | Exact bytes on disk |
| Exit | PowerShell prompt; the next command runs with a visible cursor |

Neither Windows Terminal nor Windows kept any tested chord. F11, which Windows
Terminal binds to full screen by default, was not observed because macOS keeps
F11 before the Remote Desktop client. The Shift screenshots show the plain
footer after release. For Ctrl and Alt the release comes from the owner's
observation: the screenshot two seconds after the release signal still shows
the layer, so it does not fix the release time.

Focus loss with Ctrl held was not observed. On the Mac, Ctrl with a click is a
secondary click and did not move the focus through Remote Desktop, and the
next Enter reached hiewbie and switched Hex to Decode. The owner removed this
case from [#885](https://github.com/stokaro/hiewbie/issues/885) on
December 18, 2026. iTerm2 covers it [above](#physical-keys-on-macos).

F9 showed the [hidden metadata](../adr/0001-document-storage.md#hidden-metadata-and-separate-output)
warning, because a standard user cannot read the file's audit policy. Y
replaced the file; it starts with `00 41 02 03` and keeps 4,096 bytes. The
first attempt drew without colors: the automation service that started the
guide had set `NO_COLOR`, which the terminal library honors. The recorded run
removed the variable.

## Input after exit in Windows Terminal

After F10 from SendKeys, PowerShell in Windows Terminal showed `[121;68;0;0;32;1_`
([#899](https://github.com/stokaro/hiewbie/issues/899)). The cause and the fix are in
[ADR 0002](../adr/0002-terminal-input.md#terminal-lifecycle).

On December 18, 2026 the checks ran in Windows Terminal 1.25.3131.0 at 80×25 on the
Windows 10 machine of [the physical keys](#physical-keys-in-windows-terminal), build
19044, x64, as a standard user. The editor before the fix was the x86_64 release
package that CI built from
[`8b35b903`](https://github.com/stokaro/hiewbie/commit/8b35b90371562917aa5366bc755684107a0487dd)
(#892); the terminal code of main has not changed since. The editor after the fix was a
release build of this change, cross-compiled with cargo-xwin. The two checks with
`SendInput` and SendKeys were then repeated with the x86_64 package that CI built from
the merge of this change, `fd4fb6f2` (executable sha256 `19d79754…7185`). The results
were the same as with the cross-compiled build.

| Check | Before the fix | After the fix |
| --- | --- | --- |
| F10 from SendKeys; then the waiting input is read without waiting | In 2 of 3 runs, 18 character records spelled `ESC [121;68;0;0;32;1_`. In the third the release came after the exit as a key record | In 3 of 3 runs no character waited. Two runs kept the release of F10 as a key record, which a shell ignores |
| F10 and x in one `SendInput` call; then `set /p` in cmd.exe | 3 of 3 runs read the encoded release of F10, and x as an encoded press | 3 of 3 runs read `x` |
| The console session test `no_win32_input_mode_record_reaches_the_shell_after_exit` | Without the write-back 53 character records waited: the release of F10, and the press and release of x | Passed |

The size record of the console buffer also waited each time; a shell does not read it
as a key.

The session test writes F10 and x to the console with one call while the editor runs,
so the host encodes them, and the test checks that it did. Then the editor exits once
normally and once by a panic after it has read the first three characters of the
release. Each time cmd.exe reads `x`. In a console window and in raw ConPTY of build
19044 the test stops at that check, because the host encoded nothing. The editor does
not ask for win32-input-mode in the raw ConPTY jobs of CI either, so the test runs in
the Windows Terminal jobs of the [terminal application workflow](../../.github/workflows/terminal-applications.yml).

Every Windows replay scenario now fails if a key press waits in the console after the
editor or the key report has exited. The Windows Terminal replay adds two scenarios:
`windows-terminal-exit-key-typeahead` sends F10 and x with one `SendInput` call and
expects cmd.exe to read `x`, and `windows-terminal-encoded-keys-after-exit` runs the
session test in the replay window. Both passed in
[run 50270763489](https://github.com/stokaro/hiewbie/actions/runs/50270763489) with
Windows Terminal 1.23.20211.0 on build 26100 x64 and 1.25.3131.0 on build 26200 ARM64,
together with the other 51 scenarios of each replay.

### Alt+Tab in Windows Terminal

For [#1229](https://github.com/stokaro/hiewbie/issues/1229) the scenario `alt-tab.bin`
presses Alt in Windows Terminal with `SendInput`, brings another window to the front,
and releases Alt there. The function bar must return to its plain layer without another
key. Then the same happens with the Search dialog open, and one Escape must close it.

The replay failed once on ARM64: the Alt layer stayed after Alt was up
([#1627](https://github.com/stokaro/hiewbie/issues/1627)). The editor then had only the
focus report to go by. Now it also looks at the keyboard. The tests of `LostRelease` in
[`windows_vt.rs`](../../crates/hiewbie/src/terminal/input/windows_vt.rs) cover a
missing report, one of two modifiers that goes up, and a keyboard behind SSH.

### First HEM key in Windows Terminal

For [#909](https://github.com/stokaro/hiewbie/issues/909), the x64
[reproduction at `d80be919`](https://github.com/stokaro/hiewbie/actions/runs/50613190489/job/156173991518)
recorded virtual key 0 and byte 1Bh from the module's first
`ReadConsoleInputA`. This was the leading Escape of an encoded record.
The ARM64 run stopped at the earlier keyboard flush scenario.

`windows_terminal_lends_a_native_key_to_the_hem_module` writes F5 down
and up followed by x down and up as one batch of console records. It
requires the editor to see the encoded F5 press. The original Rust test
module in `hiewbie-hem-fixture` opens console input and reads a key
before its first gateway call. The test expects virtual key 58h and byte
78h. The module displays the result and waits for the editor to answer.
A second batch closes the message with Enter and queues y. The module
must read 59h and 79h on its next loan. The session also checks the
original file bytes and both console modes. The numeric first result is
in `windows-terminal.hem-key.txt` alongside the terminal report.

## Return from Hex edit

On December 21, 2026, the reference probe sent console key records to
HIEW 8.63 on Windows x64 under Hyper-V at 80×25 and 100×35. The generated
128-byte input starts with `6F 01 41 42` and ends with 124 copies of `21`.
Start in Hex at offset zero. Run these steps in order. Columns are
zero-based on the first data row.

| Keys | Last edit column | First two bytes in view | Highlight |
| --- | ---: | --- | --- |
| F3, Esc | 13 | `6F 01` | `6F` |
| F3, 5, Esc | 14 | `6F 01` | `6F` |
| F3, 5, 2, F9 | 16 | `52 01` | `01` |
| F3, 4, F9 | 17 | `52 41` | `41` |

Each return had 20 console samples over 300 ms. The edit cursor occupied
12% of the cell height. The first observed change hid it and applied
attribute `71h` to both selected digits together. No sample showed a block
over one digit. Sampling can miss shorter states and cannot measure how a
desktop terminal draws the cursor.

On native macOS arm64, [the PTY replay](../../scripts/pty_smoke.py)
(`hex_exit_caret` in `inherited_cursor`) checks the same sequence and
both layouts at 160×25. It supplies a terminal with a steady block cursor.
On [8942eacd](https://github.com/stokaro/hiewbie/commit/8942eacd966ebc5b7ea66809330ece9906f355ce)
the block returned before the byte and the cursor hide command. The replay
checks the order in the output stream even if a single read contains the
entire transition. It also checks the caret on reentry, both discarded
edits against the original bytes and timestamp, both saves against all
128 bytes and the final file after exit. See #30 and #667.

## Caret in Windows Terminal and conhost

On December 18, 2026 the x86_64 package that CI built from
[`8b35b903`](https://github.com/stokaro/hiewbie/commit/8b35b90371562917aa5366bc755684107a0487dd)
ran `--mode hex` on a generated 4,096-byte file at 80×25 on Windows 10 IoT
Enterprise LTSC 2021, build 19044.7943, x64. It ran once in Windows Terminal
1.25.3131.0 and once in the conhost window of Windows PowerShell 5.1. A script
sent the keys with `SendKeys` and captured the window twice per state, 330 ms
apart. The screenshots are not kept.

| State | Windows Terminal 1.25 and conhost |
| --- | --- |
| Hex or Decode view | No caret; the current byte is highlighted |
| Hex edit, Decode edit | A thin underline below the first digit of the current byte |
| Search opened from Decode | A thin underline at the start of the Hex field |
| Goto | A thin underline at the start of the field, cell (1,1) |
| Help over any of these | No caret |
| Escape from Help | The underline returns to the same cell |

The caret cells were identical in both captures of every state in both
terminals, so neither terminal blinked the caret at that sampling. The cells
agree with the console reports in the
[unresolved reference question](../reference/hiew-8.63.md#unresolved-reference-questions).
After F10 the conhost prompt showed the console's default caret. In Windows
Terminal the prompt also received the win32-input-mode record of the F10
release, which [#899](https://github.com/stokaro/hiewbie/issues/899) tracks.
[Terminal.app and iTerm2](#caret-in-terminalapp-and-iterm2) and
[xterm in an emulated desktop](#caret-in-xterm-under-xvfb) are recorded below.

## Caret in Terminal.app and iTerm2

On December 18, 2026 a release build of
[`b0cca84c`](https://github.com/stokaro/hiewbie/commit/b0cca84ce01632ceb148cc901847a5ed1350c407) ran
`--mode=hex` on a generated 4,096-byte x86 file on macOS 27.2.1 (26B131),
arm64, in Terminal.app 2.15 (488.9) and in iTerm2 3.7.10. A launcher asked
each window for 80×25 before starting the editor. The owner pressed the keys
on the physical keyboard and reported what each terminal drew; no screenshot
was taken.

| State | Terminal.app 2.15 and iTerm2 3.7.10 |
| --- | --- |
| Hex edit (F3) | A thin underline |
| Decode edit (Enter, then F3) | A thin underline |
| Search (F7) | A thin underline in the field |
| Goto (F5) | A thin underline in the field |
| Shell prompt after F10 | The terminal's own cursor again |

The report does not cover blinking, Help over these states, or the font and
cursor settings of the two profiles. The
[virtual-machine record](#help-and-blinking-in-a-macos-virtual-machine) below
covers them.

### Help and blinking in a macOS virtual machine

This is virtual-machine evidence. On December 19, 2026 a release build of
[`25577ef7`](https://github.com/stokaro/hiewbie/commit/25577ef7) for
aarch64-apple-darwin ran in a Tart 2.42.0 virtual machine with macOS 26.6.2
(25G83), on an Apple silicon host with macOS 27.2.1. The display was the
virtual machine's 1920×1080 framebuffer at scale 1.
[`scripts/caret_tour.py`](../../scripts/caret_tour.py) ran once in
Terminal.app 2.15 (470.2) and once in iTerm2 3.7.9:

- Terminal.app used its default profile, Clear Dark. The profile sets no
  cursor keys, so its cursor is a block and does not blink.
- iTerm2 used a profile that only adds the tour as its command and inherits
  the rest from the default profile: Monaco 12, a block cursor, no blinking.

The tour read its keys from a separate pseudo-terminal, so no key events were
posted to either terminal, and each terminal drew hiewbie's output unchanged.
The virtual machine captured the window eight times per state, about 0.4 s
apart. The screenshots are not kept.

| State | Terminal.app 2.15 and iTerm2 3.7.9 |
| --- | --- |
| Hex view | No caret; the current byte is highlighted |
| Hex edit (F3) | A thin underline below the first digit, cell (13,1) |
| Decode edit (Esc, Enter, F3) | A thin underline at (12,1) |
| Search (Esc, F7) from Decode | A thin underline at the start of the Hex field, (13,13) |
| Goto (Esc, F5) | A thin underline at (1,1) |
| Help (F1) over Hex edit, Decode edit or Search | No caret |
| Help (F1) over Goto | Help opens, as [H01-03](../ux-deviations.md#h01-03) approves; no caret |
| Escape from Help | The underline returns to the same cell |
| Shell prompt after F10 | The profile's own block cursor |

The cells are the cells of the Windows console reports. Once the window title
named a state, all eight frames of that state were identical in both
terminals, so neither drew a blinking caret or cursor during about three
seconds. The underline took the profile's cursor color: orange in Clear Dark,
black in iTerm2's default profile.

This run found two defects in the tour, and both are fixed. Terminal.app
reports the new size only after its resize animation, so the tour now waits
up to 3 s for 80×25. When Esc and the next key were written together, the
editor read them as Alt plus that key, so the tour now writes each key
separately, 0.3 s apart.

## Caret in xterm under Xvfb

This is emulated-desktop evidence, not a native Linux desktop. The owner
accepted on December 19, 2026 that a native Linux desktop stays unmeasured,
so this is the only Linux caret record. On December
18, 2026 a release build of
[`f0105bdc`](https://github.com/stokaro/hiewbie/commit/f0105bdc2edf9930e31b1aa608c4ca515e29ba2f)
for x86_64 Linux ran `--mode=hex` on a generated 4,096-byte file of 90h bytes
in XTerm(398) on Xvfb 21.1.16 in a Debian 13 container. The xterm window had
80×25 cells of the 9×15 `fixed` font, a distinct cursor color, and no
cursor resources other than `cursorUnderLine: false`, so its own cursor is
a block. `xdotool` 3.20160805 sent the keys through XTEST. ImageMagick took
a screenshot 1.5 s after each key, and the cursor-colored pixels were
counted. The screenshots are not kept.

| State | Cursor-colored pixels | Cell |
| --- | --- | --- |
| Hex or Decode view | None | |
| Hex edit (F3) | 8×2, bottom rows of the cell | (13,1) |
| Decode edit (Enter, then F3) | 8×2, bottom rows of the cell | (12,1) |
| Search (F7) | 8×2, bottom rows of the cell | (13,13) |
| Goto (F5) | 8×2, bottom rows of the cell | (1,1) |
| Help (F1) over any of these | None | |
| Escape from Help | 8×2 again | the same cell |
| Shell prompt after F10 | 9×15, the whole cell | the prompt |

The underline cells are the cells of the Windows console reports. A second
Hex edit sample about 2 s after the first showed the same pixels; blinking
was not measured further. Only 80×25 was recorded.

## Recording the caret in a desktop terminal

[`scripts/caret_tour.py`](../../scripts/caret_tour.py) drives a release build
through the caret states in the terminal that runs it, for a terminal that
has no automated record yet. Terminal.app and iTerm2 are recorded
[above](#help-and-blinking-in-a-macos-virtual-machine); the script also runs
on a Linux desktop, which is not required. It asks the window for 80×25,
waits up to 3 s for the terminal to apply it, and stops at any other size. It generates a 4,096-byte file, starts hiewbie with `--mode=hex`
on a pseudo-terminal and copies the output unchanged, so the terminal under
test draws the caret from hiewbie's own cursor sequences. It then sends the
keys for 13 states: Hex view, Hex edit, Decode edit, Search and Goto, each
edit or dialog also with Help over it and after Escape. It waits at each
state with the state's name and HIEW's console result in the window title.
Keys pressed while it waits never reach hiewbie.

At each state the person running it takes a screenshot of the window, watches
the caret for a few seconds and presses Space. After the last state the
script leaves through F10, so the last screenshot shows the terminal's own
cursor. Record for each terminal: the application and system versions, the
profile's font and cursor settings including blinking, and for each state the
caret shape, its cell, whether it is visible and whether it blinks. Keep the
facts here and do not keep the screenshots.

## Not covered

- The CI replays use no physical keyboard. System Events and `SendInput` put keys
  into the system below the application; Kitty generates its own. Physical keys
  are recorded separately for Terminal.app, iTerm2 and Windows Terminal above.
- AppleScript gives neither colors nor the place of the cursor, so the PTY scenarios check
  these.
- Each application has one version per system. The runner image decides about
  Terminal.app and Windows Terminal, iTerm2 is the current one of Homebrew, and the
  workflow names the version of Kitty.
