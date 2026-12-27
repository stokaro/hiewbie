# ADR 0002: a thin native terminal and explicit legacy-key fallbacks

Status: accepted for the native byte editor and initial executable analysis. Related requirements:
UI-001..015, KEY-001..007, TERM-001..013, TEST-001/011.

## Decision

Use Ratatui 0.30.2 with the Ratatui Crossterm backend 0.1.2 and one vendored
Crossterm 0.29.0 instance. The lockfile and dependency ledger identify the
resolved components and local patch. The portable core has no terminal
dependency. The CLI preserves OS-native paths through `args_os`. File
bytes and filename/error controls are escaped before rendering. Interactive
operation requires terminal stdin and stdout. `--dump`, `--headers`, and
`--disassemble` are bounded noninteractive paths through the same logical
document and analysis commands.
Native filename bytes are forwarded to the filesystem. Filesystems such as
APFS can reject non-UTF-8 names; the CLI reports that error without interpreting
filename control bytes as terminal commands. Tests cover both accepted names
and an explicit filesystem encoding rejection instead of assuming every Unix
filesystem accepts arbitrary byte names.
[Locked dependencies](../dependencies.md)

Hex is a blue/cyan, keyboard-driven byte grid. At 80 columns it shows
16 bytes per row, their fixed-width ASCII representation, a 64-bit file offset,
mode, view/edit state, readonly capability, and dirty state. Wider panes can
fit [32 bytes per row](../commands.md#hex-viewport-movement). Narrow layouts
reduce row width. Extremely small terminals show a resize message. Text uses
line endings, optional wrapping, and the selected encoding, retaining source
byte spans for navigation and editing. Code adds bounded instruction rows with
distinct file and interpreted address domains. All three views keep the same
document and transaction. The per-view placement rules retain physical byte
positions where applicable. [Text and Hex controls](../commands.md#text-view)

Input resolves by context: active recovery state, incremental search, dialog,
then view/edit commands. The frontend dispatches portable commands for mutations
and movement; it performs native persistence only after the core returns a save
effect. See [commands.md](../commands.md) for the actual inventory.

## Keys and transaction behavior

- View F3 begins editing in Hex and Code. F9 opens Files while viewing and
  saves while editing. Edit Esc discards. In Hex and Code edit, F10 reviews
  truncation before changing the pending logical length.
- Enter cycles Text, Hex, and Code. F4 opens a chooser for all three modes and
  dispatches the shared SetMode command on confirmation; Esc leaves the mode
  unchanged. Code uses the selected executable image or explicit raw profile;
  unsupported interpretations retain raw-byte access. The paired HIEW 8.63
  observation records its F4 selector and the positions it preserves.
  [View selection observation](../reference/hiew-8.63.md#search-progress-mode-chooser-and-cursor)
- Edit F3 restores the source byte at the cursor. Backspace restores the
  preceding source byte and moves there. Hex overwrite at offset zero keeps the
  caret and digit preview. At other offsets Hex overwrite keeps the previewed
  high digit while restoring the previous source byte, as one undoable command.
  Insert and Decode still cancel a previewed first digit on Backspace. Both restore commands are available in the portable core,
  validate before mutation, and participate in hiewbie's additional undo/redo
  history. A successful save resets the source baseline.
- Overwrite applies to either digit of an existing byte. Moving the caret or
  saving applies a changed high digit with the current low digit. A directly
  entered pair remains one byte command. Insert keeps two-digit entry for a
  new byte.
- In Hex edit, Tab switches between hex and printable ASCII entry. In Decode
  edit, Tab opens the assembler with the selected instruction. The terminal
  backend flushes changed cells with the final caret position and updates
  caret visibility only when focus changes. Quick F9 saves keep the editor
  visible. After 300 ms, ongoing save progress appears over its last frame.
- Ctrl+E/G/F/S/Z/Y provide edit/goto/search/save/undo/redo alternatives. Shift+F7
  and Ctrl+Enter repeat search; Ctrl+R is an alternative because legacy terminals
  often cannot distinguish Ctrl+Enter. Context is resolved before these aliases.
- In Hex and Code, F8/Ctrl+O opens parsed headers. The PE overview has F5 Entry, F6 ObjTbl,
  F7 Import, and F9 Export. Header commands depend on the active format and
  selected slice. [Analysis contexts](../commands.md#analysis-contexts)
- Ctrl+A opens architecture/endian/raw-base settings. Shift+F1 switches Code
  between x86 and ARM at the same width. Ctrl+F1/Ctrl+B cycles the x86 or
  ARM width and then returns to the automatic one in Code. Outside edit mode, Code branch numbers follow
  direct targets, Backspace returns, and `/` resynchronizes at the selected byte.
- Esc cancels a search or dialog before discarding an edit, then exits from
  view. Search accepts exact bytes, nibble wildcards, selected character
  encodings, and supported instruction queries. It supports both directions,
  bounded block scope, and a continuation owned by the last completed query.
  Searches stop at the scope edge. [Search commands](../commands.md#search)
- Recognized bracketed paste becomes field data in prompts that expose an
  active paste target. Each field validates its data and byte limit before
  mutation. Bracketed paste never dispatches a key or confirms a prompt.
  Other native contexts reject or ignore it. A terminal that sends only
  ordinary keystrokes does not identify their origin.
  [Prompt editing and history](../commands.md#prompt-editing-and-history)
- Windows Ctrl+V, Shift+Insert, and Alt+V request Unicode clipboard text only
  when an eligible field is active. The adapter copies bounded UTF-16 while the
  clipboard-owned memory is locked and closes the clipboard before validating
  it as field input. Help, history overlays, and byte entry never read the
  clipboard. On Unix and Windows consoles with VT input, a terminal can
  also send bracketed paste through its input stream.
  [Win32 clipboard data](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclipboarddata)

The contextual bar mutes unavailable bindings. Help and the function-key
index expose active command actions and include the reason for an unavailable
action. The [native document inventory](../reference/native-document-functions.md)
records the four function-key layers for Text, Hex, and Code. The
[HIEW 8.63 reference audit](../reference/hiew-8.63.md) records the dated bundled
documentation and Windows observations. The [compatibility ledger](../compatibility-status.md)
retains the remaining behavioral and platform differences.

## Terminal lifecycle

A guard records every attempted acquisition before the terminal command. It
restores cursor height or shape, visibility, colors, bracketed paste, mouse,
focus reporting, the Kitty keyboard stack, the alternate screen, and raw mode
on normal return, propagated errors, and ordinary Rust unwinding. Cleanup
keeps trying independent releases after an error. It does not retry a keyboard
stack pop whose write may have reached the terminal. Failed setup returns its
original diagnostic. Fault tests exercise each mode in the same acquisition
and teardown path used by the editor.

Mouse input is optional. On Unix the guard owns normal button and wheel
tracking and SGR coordinates separately. `Mouse = Off` bypasses acquisition.
Before changing the screen, the Unix startup probe requests the inherited
cursor style, visibility, alternate screen, bracketed paste, focus reporting,
mouse settings, and synchronized output (DEC private mode 2026). A frame is sent as
one synchronized update when the terminal reports that mode. These queries share the keyboard negotiation deadline and
use the existing event reader. The guard reuses reported modes that already
match its configuration. If it replaces an inherited mouse tracking mode
or coordinate encoding, it restores that setting after releasing its own.
This applies to suspension as well as exit. An already-active alternate
buffer is shared with the caller, which must redraw its own contents.
Terminals that omit private-mode replies use the existing setup and cleanup
defaults. The probe preserves adjacent keyboard input.
Terminal.app does not know these queries and prints their last characters. The probe
saves the cursor position first, and without a reply it goes back and erases them.

The terminal does not know at once that a session ended. The release of the last key
can arrive after the editor turned the reports off, for example over SSH, and the shell
would print it as text. On Unix the guard therefore sends one more terminal attributes
query before it leaves raw mode and discards the input up to the reply, for at most
two seconds, as at the start. It does this only if the terminal answered the first query.

On Windows the console host itself encodes the keys. While the editor asks for
[win32-input-mode](#modifier-input-and-fallback), the host of Windows Terminal turns
each key record into the characters of a sequence when the record is written, not when
it is read. SendKeys writes the press and the release of F10 together, so the release
waited as characters, and PowerShell showed `[121;68;0;0;32;1_` after the exit
([#899](https://github.com/stokaro/hiewbie/issues/899)). The guard therefore restores the
inherited input mode first. The host keeps a record that arrives after that as a record,
so the queue then holds all that it encoded. The guard reads at most 4,096 waiting records
once, without waiting for more, and writes back what the shell would have read without
the editor: each encoded press as a key record, the release of such a press, and every
other record in its place. It drops the release of a key whose press the editor read,
and the rest of a sequence that the editor began. A key typed after the exit key
therefore still reaches the shell. Records that arrive while the guard reads and writes
the queue, and records past the first 4,096, come before the written-back keys. This
runs on normal exit, on errors and during unwinding; Windows has no suspension. The
host of Windows 10 build 19044 encodes nothing for the client, in a console window or
in ConPTY, so its queue stays as it is.

An 80×25 xterm 379 session on Linux x64 verified both states with a generated
file. The reported steady bar measured 2×12 pixels before launch and after
exit. Search showed a steady 5×2-pixel underline. With the bar initially
hidden, Search still showed the underline, and exit left the restored bar
hidden. The source bytes were unchanged in both runs.

With the alternate screen, bracketed paste, focus, and mouse reporting enabled
before launch, Linux x64 xterm 379 reported all seven tested DEC mode states
identically before launch and after exit. The second run started with
all-motion tracking and pixel coordinates. It observed the editor using
button tracking and cell coordinates while active, then restoring the
inherited pair at exit. Both runs kept the generated file unchanged.
The [Unix PTY regression](../../scripts/pty_smoke.py) supplies inherited
modes with Kitty enabled and checks the mouse state transitions at suspend,
resume, and SIGTERM, followed by an interactive shell command.

On Windows the guard captures the inherited input and output mode bits and the
primary cursor before changing the console. It enables processed and VT output
on each entry to a capable console. After releasing its modes and leaving the
alternate screen, it restores the captured bits and cursor size and visibility
independently. Windows x64 ConPTY checks with echo and VT output initially
disabled validated normal exit and startup macro failure. The macro failure
retained its diagnostic and discarded a staged edit.

The attached Windows editor tests exercise a failed frame flush, an input
error with Search open, and a real file replacement refusal from a competing
open handle. These sessions use the same render loop and mode guard as the
editor. The test checks the frame and input errors, the failure phase and
retained recovery record for the refused replacement, the primary screen and
inherited console modes, and a subsequent shell command. The original bytes
and last-write time match across all three failure scenarios.

On Unix, externally delivered SIGTSTP returns the terminal to the shell before
stopping the process. SIGCONT resumes the current view and dialog, including
uncommitted input, and redraws at the current terminal size. Use `fg` to resume
interactively. Ctrl-Z in the editor is still the Undo key. SIGHUP, SIGINT, and
SIGTERM unwind the terminal session before terminating with the signal's usual
exit status. Signal handling does not request a new save. A write already in
its final publication step completes before exit. Abort, SIGKILL, direct
SIGSTOP, and terminal disconnection cannot provide the same restoration
guarantee.

The Unix Mio reader propagates failed terminal reads and reports EOF as a
closed input stream. The editor can then restore the terminal before reporting
the error. The native PTY fault tests verify the original read and render
diagnostics, terminal restoration, and a subsequent shell command. They also
exercise a disk error before publication and a render error while the scoped
save worker is publishing. The worker finishes before the terminal unwinds.

On Windows, delivered `CTRL_C_EVENT` and `CTRL_BREAK_EVENT` request exit on
the editor thread after terminal cleanup. The process retains the Windows
control-event exit status. Ctrl+C delivered as a raw key remains an editor key.
Windows x64 ConPTY checks delivered both events with Search open and verified
the primary screen, inherited console flags and cursor, and unchanged source
bytes. Console close, logoff, shutdown, and forced termination are outside
this guarantee. [Windows console control handlers][Console control].

In a separate Windows x64 ConPTY replay, resizing from 80x25 to 100x35 and
then to 64x20 preserved the active Search text field, caret, and typed query.
Confirming the query found the expected bytes. The source bytes and last-write
time stayed the same.

The Unix PTY fault tests hold replacement in the save worker while resizing.
The progress dialog redraws, late Escape leaves publication running, and a
deferred Goto opens after the new source is adopted. A second save verifies
the exact destination byte.

Byte-grid rendering is limited to the viewport and a 64 KiB read. Executable
inspection uses the separate budgets in ADR 0004. Active search performs
one bounded step per event iteration and remains cancellable. Normal redraws
are driven by input, resizing, or search progress, not full-file scanning.
Code shows up to eight opcode bytes followed by `..` for longer instructions;
Hex remains available for their complete bytes. Unknown, truncated, and
unsupported states precede instruction text so an 80-column viewport retains
the distinction. Parser and decoder budgets are specified in
[ADR 0004](0004-analysis-backends.md).

[Console control]: https://learn.microsoft.com/en-us/windows/console/setconsolectrlhandler

## Modifier input and fallback

In registered HIEW 8.63, Windows console records select the Shift, Ctrl, and Alt
function-key bars in Text, Hex, and Decode. While Shift is also held, Ctrl and Alt
retain their respective bars and commands. Ctrl+Alt opens license information.
The [paired ConPTY replay](../evidence/hiew-8.63-windows-document-modifiers.json)
records the tested commands, release, viewport, and caret at two terminal sizes.

The native document view uses the same layer for the displayed function keys
and dispatch. A configured Alt+Shift shortcut takes priority in its own slot,
which the bar marks `Alias`. The two shifted layers apply to document view
when the terminal also sends their standalone modifier transitions. A combined
F-key event on its own can still run an explicit alias. Edit transactions and
open dialogs keep their own bindings.

hiewbie exposes the Shift, Ctrl, and Alt layers through Tab in the editor's F1
Help. The layer menu shares resolution with the editor's modified F-key
dispatch. I in Help or the layer menu opens hiewbie's own license information.
The menu uses ordinary navigation keys with no modified F-key dependency.

The attached Windows console reader checks the head of the [console input
queue][windows-input] for modifier and VT character records. It reads those
records directly and delegates the remaining native input to the locked
Crossterm 0.29 Windows reader with a zero timeout. The editor restores the
normal bar on release or a focus-loss event. Ctrl+Alt opens the
project's license in the idle editor. Enter or Esc closes the dialog. AltGr
and Alt+numpad character input retain their own interpretation.

The attached-console regression in `hiewbie-windows-input` checks queue order
and leaves ordinary function keys for the existing decoder. A Windows Server
Core console replay of the editor covered each held layer, release, focus loss,
Alt+F6 dispatch, Ctrl+Alt license display, and normal exit. The input was
injected as Win32 console records.

On ConPTY, the classic input mode translates incoming VT sequences into
ordinary keys before the editor sees them. The terminal guard enables VT input
where the attached console supports it and restores the inherited input mode
on exit. The adapter buffers UTF-16 packets to recognize bracketed paste and
uses the shared Crossterm VT decoder for ordinary escapes and keyboard chords.
ConPTY's modified F3 sequence is decoded as a key press on Windows. A lone
Escape resolves after 35 ms if no continuation arrives. Paste payloads
consume up to 32,768 UTF-16 code units and pass through the field's own UTF-8
byte limit and control rules. A rejected frame consumes its remaining input
through the closing delimiter. The Win32 clipboard shortcuts remain available.

On Unix, the editor queries keyboard support before entering the alternate
screen and pushes its keyboard mode inside that screen. A terminal supporting
the [Kitty keyboard protocol][kitty-keys] can report the left and right key
edges. The editor restores its keyboard stack and stops focus reporting before
leaving that screen. Command/Super is recognized
without a HIEW function-key layer. The macOS Kitty probe confirmed delivery
of Shift, Ctrl, Option, and Command edges. Kitty's injected Ctrl+Option
opened the license in the native macOS editor. The PTY regression covers
press, release, focus loss, and keyboard-stack restoration. A user
separately confirmed physical modifiers in their Windows console. Legacy
VT sessions use F1
then Tab for the layers.

Terminal.app 2.14 speaks legacy VT and sends Shift with a function key as another
function key, in the numbering of a VT220: Shift+F5 to Shift+F12 arrive as the codes of
F13 to F20. The editor reads them as Shift+F5 to Shift+F12 if `TERM_PROGRAM` is
`Apple_Terminal`. It sends nothing for Shift+F1 to Shift+F4, and Option with F1 to F12
sends the codes of F6 to F17, so these chords cannot be told apart. Option+P types `π`
unless the profile uses Option as the Meta key. macOS keeps F11 for itself, and most
keyboards have no Insert. The ways without these chords are the F1 and Tab layers,
Ctrl+P for the screen export, Ctrl+N for the extensions, and Ctrl+B for Insert.

iTerm2 speaks the Kitty protocol, and it writes modified function keys with one or
two empty subfields, as in `ESC [ 18:0;2 ~`. The decoder accepts them.

Windows Terminal 1.20 and later sends nothing for Shift, Ctrl or Alt alone while VT
input is on, so the held layers of the function bar did not show. The guard finds that
out with a harmless record, the release of a Shift key that nobody holds. If the console
drops it, the guard turns on [win32-input-mode][win32-input], where every key record
arrives as a sequence, and decodes the records from it. Other consoles keep VT input.
Windows Terminal removes the escape character from pasted text itself.

After Alt+Tab the release of Alt goes to the other window. Each encoded record has the
modifiers held with its key, so the editor takes them from there and not from the last
modifier it saw. With VT input it also asks for focus reports, because the console then
gives no focus record. A lost focus clears the held modifiers and their layer of the
function bar. An encoded Esc ends at once when the next key is not `[`: Alt with a key
arrives as one record, so only the frame of a paste continues an Esc.

The report about the focus can be missing. An editor that waits for input therefore
compares the modifiers it takes for held with the keyboard of the computer
(`GetAsyncKeyState`), ten times a second, and releases the ones that are up. It does so
only for a modifier that this keyboard had down. Over SSH the user has another
keyboard, and there the next record tells.

The iTerm2 3.7.9 keyboard mapper treats regular Command as a terminal modifier.
The default-profile macOS trial with Kitty flags `5`, matching Codex, did not
deliver Cmd+Up and Cmd+Down. The optional iTerm2 profile described in the README
explicitly forwards these two combinations. The editor keeps its full Kitty
key reporting for standalone modifier hints on supporting terminals.
[iTerm2 keyboard mapper](https://github.com/gnachman/iTerm2/blob/v3.7.9/sources/Keyboard/iTermModernKeyMapper.swift)

A separate iTerm2 3.7.9 trial confirmed physical Cmd-arrow navigation after the user
approved a session-local `Keyboard Map` override with **Allow Once**. The
normal startup path leaves the terminal's key bindings alone. A user can
install the optional profile once for future sessions without an approval
prompt on every launch.
[iTerm2 session profile properties](https://iterm2.com/3.7/documentation-escape-codes.html)

The [transport replay](../../scripts/ssh_tmux_smoke.py) passed through tmux,
loopback SSH, and SSH into tmux on both Linux x64 and ARM64. Each run used an
80×25 terminal in Debian 12 with glibc 2.36, tmux 3.3a, and OpenSSH 9.2p1.
F1, Tab, and Enter opened Decoder through Help without Shift+F1. Hex now
leaves Shift+F1 blank, as HIEW 8.63 does, so the replay runs Shift+F3 Insert
by the same route. That version passed all three transports, with and without
`--extended`, on Linux x64 in Debian 13 with glibc 2.41, tmux 3.5a and
OpenSSH 10.0p2. That container refused the key login in the PAM account
stack, so the test server ran with `UsePAM no`. F7 and
Shift+F7 select the second exact byte match. Alt+P opens screen export and
bare Escape dismisses it. Ctrl+B switches between Insert and Overwrite.
The test sends the default tmux prefix twice to forward one Ctrl+B to the
editor. F9 changes only the intended byte at offset eight in the file with
a Unicode name.

The key report identifies each transport and legacy VT. It decodes Shift+F7,
Alt+P, and standalone Escape while omitting ordinary typing and bracketed
paste content. Both the editor and diagnostic restore inner and outer tty
discipline. The test observes the returned primary pane contents in tmux, the
alternate-screen exit sequence over direct SSH, and usable inner and outer
shells in all cases. The report binds both executables to the same source
revision and records the fixture and runtime versions.
[Paired Linux transport results](../evidence/linux-ssh-tmux-transport.json)

Use Ctrl+T to switch typing between insertion and overwrite in native text and
pattern fields when the keyboard lacks Insert. This is a field command. In
Read block, Ctrl+B or Insert selects how the accepted source range is placed
in the document. Ctrl+T edits only the active path, offset, or length field.
Ctrl+Insert also remains available for that field. Fill Help can open the
nested assembler with Space while preserving the current pattern. Escape from
Help restores the original caret and field before Escape can cancel the draft.

[windows-input]: https://learn.microsoft.com/en-us/windows/console/low-level-console-input-functions
[kitty-keys]: https://sw.kovidgoyal.net/kitty/keyboard-protocol/#progressive-enhancement
[win32-input]: https://github.com/microsoft/terminal/blob/main/doc/specs/%234999%20-%20Improved%20keyboard%20handling%20in%20Conpty.md

## Terminal key report

Run `hiewbie --key-report` in the affected terminal, press the keys you want
to test, then press Esc twice. The diagnostic takes no document path. It
uses the editor's terminal guard, negotiation and input reader. The final
report is printed after restoring the screen and modes. It includes the
negotiated protocol, target OS and architecture, initial dimensions, known
terminal family, SSH and tmux presence, and up to 64 recent entries. Entries
omit environment values, ordinary typing, composed Windows text, and bracketed
paste contents. Non-ASCII characters remain private even when the terminal
reports Option or Alt. Explicit ASCII shortcut characters can appear with their
modifiers.
The first Esc appears in the report so that an ambiguous Esc can be diagnosed.

On an attached Windows console, each reportable key also shows the original
virtual key, scan code, repeat count, control flags, down/up flag, and control
UTF-16 unit when present. A record the decoder discards still appears with
`no decoded event`. This uses the same queue and decoder as the editor and
does not inspect global keyboard state or clipboard contents. Windows console
input reports Win32 records after terminal translation. When the console
delivers a VT shortcut as UTF-16 packets, the report pairs the decoded key with
up to 64 UTF-8 bytes reconstructed from those units. The Windows x64 input-pipe
replay checks the bytes for Alt+F3 and Alt+P and verifies redaction of typing
and bracketed paste. VT character shortcuts with Ctrl and Alt together and
non-ASCII characters are omitted because those packets lack Win32 composition
flags.
The Windows x64 ConPTY replay checks Shift+F7 press, repeat count and release,
Alt+F6, and Caps Lock with no decoded event. It checks that AltGr and Alt+numpad
input stay redacted and that the original console input mode is restored.

In Windows ConPTY, a keyed Multiply with a printable character can arrive as
a bare VT `*` even when its Win32 modifier is Ctrl. A separate native Ctrl
transition lets hiewbie identify this chord. A native key record with its own
Ctrl flag uses the ordinary Windows key decoder. Ctrl+K selects the whole
file when a terminal omits the modifier information. Bracketed paste keeps
the character as data.
[Paired block replay](../evidence/hiew-8.63-windows-block-modifiers.json)

On Unix, the vendored Crossterm reader attaches up to 64 original bytes to
each reportable shortcut when the parser completes it. Split reads therefore
produce one sequence paired with its decoded event. Plain text, paste data,
and Kitty associated-text fields are excluded. The diagnostic reader identifies
a rejected CSI or SS3 key sequence with `unknown VT sequence (content omitted)`.
It retains no payload. Windows uses the same check after VT packet assembly.
The report distinguishes a split unknown function key from the same data in
bracketed paste. The regular editor input path ignores the rejected sequence.
Incomplete packets and private negotiation replies do not count as unknown keys.
The [Option and Alt privacy replay](../evidence/native-key-report-text-privacy.json)
checks the displayed report and captured bytes over legacy VT and Kitty CSI-u.
The real Kitty session also checks inherited mode restoration after the report.
[Crossterm source and local changes](../../vendor/crossterm/UPSTREAM.md)

Both Unix event readers give a lone legacy Esc 35 milliseconds to begin
an Alt chord or VT sequence. After that window it becomes an Esc event.
An immediately repeated Esc starts its own event, so cancellation can
precede a second cancellation or a function key in the same read. The
decoder keeps a recognized but incomplete CSI sequence across reads.
A received Kitty event preserves its reported press, repeat, or release.
Unix keyboard negotiation gives the Kitty flags and terminal attributes
replies a shared two-second budget. A valid flags reply enables Kitty even
if the transport drops the attributes reply. An attributes-only reply or a
timeout with no flags leaves the terminal in legacy VT. The PTY diagnostic
replays complete, flags-only, and missing replies. The report shows the
events the editor receives and the original bytes of reportable shortcuts.

## Kitty application replay

Kitty 0.51.1 on native Apple Silicon macOS 27.2.1 ran the
[window-based replay](../../scripts/kitty_terminal_smoke.py) against the editor
built at `baeb764b808d88448b616e9b23747bcc89855b9b`. A generated fixture with
a Unicode filename opened in Hex at 80×25. The Search dialog survived resize to
96×30 and closed on bare Escape. Kitty's `send-key` delivered Option/Alt+P,
Shift+F7, and the Ctrl+N fallback. The repeated search landed at offset eight.
The next Hex edit changed just that byte, and exit restored the primary screen
and inherited terminal discipline. The replay covers input generated by Kitty
and records the terminal, OS, architecture, and viewport dimensions.

The [native suspend and resume replay](../evidence/kitty-native-suspend-resume.json)
also runs with echo disabled and Backspace configured as the erase key. A
separate foreground editor job keeps a screen-export filename draft over a
pending Hex digit. SIGTSTP restores the inherited terminal discipline and the
primary screen. After resize to 100×34 and SIGCONT, the same dialog and draft
reappear. Escape abandons the export. Entering the low digit and saving changes
only the selected byte. The replay verifies terminal discipline and a shell
command after exit.

The [extended Apple Silicon replay](../evidence/kitty-native-terminal-modes.json)
opens a generated filename containing a wide character and a combining mark.
It preserves the exact Search draft at 96×30 after resizing through 23×8
and 120×35, then recovers from a refused screen export to the open source.
The same session verifies Cmd+Up/Down, Ctrl+N, Ctrl+B without Insert, and
the exact saved byte after Shift+F7. A separate diagnostic phase in that
window checks left Shift release, Shift+F7, Option/Alt+P, F11, and Insert.
Ordinary typing and a bracketed paste produce redacted entries. Kitty's own
remote-control interface delivers the [synthetic keys][kitty-send-key].

The suspend session also starts with a hidden blinking bar and bracketed
paste enabled. Kitty reported identical cursor shape and visibility,
alternate screen, bracketed paste, focus reporting, mouse reporting, and
SGR mouse coordinates before launch, while suspended, and after exit.
The supervisor checks the tty discipline before querying those modes so
the measurement cannot substitute its own raw-mode state for the editor's.

The [default-mode and export recovery replay](../evidence/kitty-screen-publication-recovery.json)
also checks Kitty's default visible blinking block and disabled bracketed
paste. All seven reported mode and cursor fields match before launch,
after quitting the editor, and after running the key report. The same replay
repeats the nondefault suspend and resume checks on the same executable.
In both sessions, changing an existing export destination while its overwrite
confirmation is open triggers a refusal. Both output files retain their
bytes and timestamps. The editor restores the export draft, caret, history,
and the pending Hex digit. The rendered viewport and the marked byte range
survive the refusal. After canceling the export, F9 saves only the intended
byte and the shell remains usable.

[kitty-send-key]: https://sw.kovidgoyal.net/kitty/remote-control/#kitten-send-key

## Terminal applications on hosted runners

The [terminal application jobs](../../.github/workflows/terminal-applications.yml) run the
same scenario in real windows: Terminal.app and iTerm2 on Intel and Apple Silicon, Kitty
on Linux x64 and ARM64, and Windows Terminal on Windows x64 and ARM64. In a pull request
they run for a change of the main loop, the input, the typed-ahead keys, the terminal
lifecycle or the replay itself, and in `main` for each change of the terminal code. They
keep a report for each application.

On macOS, System Events types the keys and AppleScript reads the window, so macOS and the
application translate each key as for a person at the keyboard, up to the driver of the
keyboard. On Windows, `SendInput` does the same. Kitty uses its remote control.

Each replay first compares the whole first frame with the frame in a bare PTY. An
application that draws a character with another width, or prints a part of a query, fails
there. Then it checks the Search draft across three sizes, bare Escape, the screen export
with its refusal, Ctrl+N, Shift+F7, Ctrl+B, exact saved bytes, the key report, suspension
and the modes of the terminal before and after. Terminal.app does not report these modes,
so there the replay checks the primary screen, the tty settings and the next command.

The report lists the keys that the replay sent and those that the editor received.
[Terminal application acceptance](../evidence/terminal-acceptance.md) has both for each
application, with the criteria that they answer.

AppleScript gives no colors and no cursor position, so the PTY replays check these.
iTerm2 takes the next key as an answer after `clear`, because it asks whether a program
may clear the scrollback. The editor never sends this sequence. Nothing was measured with
a physical keyboard.

## Terminal application and runtime evidence

| Required runtime or transport | Recorded coverage |
| --- | --- |
| macOS Intel and Apple Silicon, native Unix PTY | Both runners verified native compiler architecture and passed the shared editing and cleanup suite at `b3ec2daa`. [Intel](https://github.com/stokaro/hiewbie/actions/runs/48106538859/job/147619822890) · [Apple Silicon](https://github.com/stokaro/hiewbie/actions/runs/48106538859/job/147619822876) |
| macOS 15, Intel and Apple Silicon | The signed and notarized universal archive from `5aa4e696` (SHA-256 `5ccd8dd9bc1e026c91e336143aa94d7e8d309fe756fb693d48d1aa65390d26a9`) passed the help, version, capability, and PTY checks natively on Intel macOS 15.7.9 and Apple Silicon macOS 15.8.2, with `--minimum-runtime` accepting each version. [Signed run](https://github.com/stokaro/hiewbie/actions/runs/48429080937) · [Signed archive verifier](../build-and-release.md#signed-macos-candidates) |
| Terminal.app 2.14 on macOS 15, Intel and Apple Silicon | The application replay passed with legacy VT. [Acceptance record](../evidence/terminal-acceptance.md) |
| iTerm2 3.7.9 on macOS 15, Intel and Apple Silicon | The application replay passed with the Kitty protocol. A person tried the Cmd arrows with a physical keyboard. [Acceptance record](../evidence/terminal-acceptance.md) · [macOS modifier observations](#modifier-input-and-fallback) |
| Kitty 0.51.1 on Apple Silicon | Application-generated key events, resizing, restoration and output refusal passed at the recorded OS and editor revisions. Physical desktop shortcuts remain pending. [Kitty replays](#kitty-application-replay) |
| Kitty 0.51.1 on Linux x64 and ARM64 | The application replay passed. [Acceptance record](../evidence/terminal-acceptance.md) |
| Windows Terminal 1.23 on Windows x64 build 26100, and 1.25 on ARM64 build 26200 | 46 scenarios passed in a window, with `SendInput` for the keys that the application translates. [Acceptance record](../evidence/terminal-acceptance.md) |
| Linux x64 and ARM64 native PTY | Shared editing and cleanup checks ran on both Linux CI runners. The matching Jammy package replays checked the minimum guest runtime. [Native jobs](https://github.com/stokaro/hiewbie/actions/runs/48106538859) · [GNU minimum replay](../evidence/linux-gnu-minimum.md) |
| Linux x64 and ARM64 tmux, OpenSSH, and SSH into tmux | Both architectures passed each transport with legacy terminal input. [Transport reports](../evidence/linux-ssh-tmux-transport.json) |

## Unresolved terminal work

Configurable bindings and context-specific actions outside the catalog remain
open. In the [Linux transport replays](../evidence/linux-ssh-tmux-transport.json),
the extended profile starts with echo disabled and Ctrl+H as the erase key.
Search keeps its draft while resizing from 80×25 through 23×8 and 120×35
and back. A pending Hex digit survives another resize and a refused screen
export to the open source. F9 publishes only the intended byte, and both
shells retain their original tty settings. The
[Jammy guest replay](../evidence/linux-gnu-minimum.md) checks both Linux GNU
architectures at the selected kernel and glibc baseline through a guest PTY.
The [Windows screen publication recovery replay](../evidence/windows-screen-publication-recovery.json)
verifies the primary screen and inherited Win32 input mode on exit after a
sharing violation and successful retry in raw ConPTY. The
[acceptance record](../evidence/terminal-acceptance.md) lists the keys that each application
delivers. It has no measurement with a physical keyboard. When macOS Fn/media keys or OS shortcuts intercept a function
key, use a documented Ctrl alternative or run the action through Help
without changing system settings.

## Evidence

[Frontend tests](../../crates/hiewbie/src/terminal/tests.rs) replay semantic key
events and compare deterministic cells, including a complete small frame.
They cover nibble atomicity, mode choice/cancellation, source-byte restoration,
state-dependent F3/F9, Shift+F7, undo/redo/discard, readonly,
search/goto, modifiers, paste rejection, Unicode labels, empty/tiny/large
viewports, and the post-replacement recovery state.
[CLI tests](../../crates/hiewbie/tests/cli.rs) exercise the built executable.
[Unix PTY scenarios](../../scripts/pty_smoke.py) supply actual encoded keys,
verify output bytes and termios restoration, and produce a
[terminal recording](../evidence/native-editor.cast). They are automated
terminal evidence, not manual validation of every terminal application.
The [analysis recording](../evidence/executable-analysis.cast) covers generated
PE headers, entry navigation, direct branch follow/return, dotted VA goto, and
an exact one-byte save. Generated parser, decoder, application, and
[analysis CLI tests](../../crates/hiewbie/tests/analysis_cli.rs) exercise the same
portable interpretation outside the terminal.
