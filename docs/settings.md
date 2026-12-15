# Settings, profiles, and session state

hiewbie reads local preferences at startup and keeps document positions in a
separate file. Settings apply to the native terminal editor. Ordinary use is
offline. hiewbie leaves terminal and operating system settings alone.

## Choose a profile

| Profile | Behavior |
| --- | --- |
| `classic` | Existing blue and cyan palette, Text on ordinary startup, automatic executable detection, x86-32 for unrecognized bytes, automatic Text display settings, and typeahead preserved. |
| `high-contrast` | Classic startup and key behavior, with an explicit high-contrast RGB palette. |
| `monochrome` | Classic startup and key behavior, with a black and white palette. |
| `hiew-8.63` | Uses the observed HIEW 8.63 distribution settings for Text startup, x86-16 on unrecognized bytes, automatic Text layout, Decode numeric and memory colors, and keyboard flushing. |

The accessibility profiles use the existing cell geometry, dialogs, bindings,
and editing commands. They add bold or underlined roles for focus, selection,
marks, and modified bytes. Errors use their existing diagnostic text with
strong emphasis. The title names read-only access, marked blocks, and pending
changes. Contrast measurements use the actual foreground and background RGB
pairs. The terminal must support truecolor and may render text emphasis
differently.

```sh
hiewbie --profile high-contrast input.bin
hiewbie --profile hiew-8.63 --kbd-flush off input.bin
hiewbie --profile monochrome --write-config ./settings.json
hiewbie --config ./settings.json input.bin
```

## Load and precedence

1. A fresh launch uses built-in defaults. On Unix the default preferences file
   is `$XDG_CONFIG_HOME/hiewbie/settings.json` or
   `$HOME/.config/hiewbie/settings.json`. On Windows it is
   `%APPDATA%/hiewbie/settings.json`.
2. `--config PATH` selects a native configuration file. Without one, hiewbie
   tries the default path. If it is absent, hiewbie looks for `hiew8.ini` in
   the working directory and beside the executable. `--ini PATH` or
   `/INI=PATH` explicitly selects the legacy INI source. The two explicit
   configuration selectors are mutually exclusive.
3. The native file selects a profile through `active`. `--profile NAME` chooses
   a different saved or built-in profile. A saved profile with the same name as
   a built-in takes precedence. An explicit profile selection over an INI uses
   the named profile.
4. `--theme`, `--kbd-flush`, `--mode`, and the documented legacy startup
   options apply to the current launch. An explicit mode or position takes
   precedence over a previously saved document position. Without an explicit
   mode or position, a valid saved visit restores both. A configured startup
   mode applies to new visits. Classic preserves the existing Hex fallback
   when a command-line interpretation or position is supplied without a mode.
5. The profile's `raw_decoder` supplies the fallback for unrecognized files in
   automatic detection. A recognized executable keeps its detected
   architecture. An explicit `--arch` overrides the preference, including
   `--arch auto` to use the standard automatic policy for that launch.
   Explicit raw interpretation retains its existing `--raw` and `--arch` rules.

Invalid JSON, unknown fields or versions, and invalid settings produce a
diagnostic and leave the editor usable with built-in preferences. CLI
overrides still apply to that fallback. Correct the file and restart to reload.
The file stays available for repair. `--write-config` reports these errors
without replacing an invalid configuration.

## Native configuration version 1

The root object has `version`, `active`, and `profiles`. Each profile is
self-contained. Omitted fields use classic defaults. Profile names have up to
32 ASCII letters, digits, hyphens, underscores, or periods.

```json
{
  "version": 1,
  "active": "reading",
  "profiles": {
    "reading": {
      "theme": "high-contrast",
      "startup": "hex",
      "raw_decoder": "x86-16",
      "text": {"encoding": "utf-8", "newline": "lf", "wrap": true, "tabs": false},
      "kbd_flush": false,
      "remember_position": true,
      "hem_directory": "C:/Tools/Hiew/Hem",
      "jump_table": "ZQS",
      "aliases": [
        {"context": "hex-view", "key": "Alt+Shift+F2", "command": "navigate.open-goto"},
        {"context": "hex-edit", "key": "Alt+Shift+F2", "command": "edit.undo"}
      ]
    }
  }
}
```

- `theme` accepts `classic`, `high-contrast`, or `monochrome`. `startup`
  accepts `text`, `hex`, `code`, or `null` for standard startup behavior.
- `raw_decoder` accepts `auto`, `x86-16`, `x86-32`, `x86-64`, `arm`,
  `thumb`, or `aarch64`.
- Text `encoding` accepts every canonical ID and explicit alias from the
  [native catalog](encoding-support.md), including UTF-32 and all documented
  legacy families. The existing values `auto`, `cp437`, `cp866`, `utf-8`,
  `utf-16le`, and `utf-16be` retain their meaning. Optional `text.xlt_code_page`
  selects an explicit native single-byte target for imported XLT output bytes
  (for example `866`); unsupported or multibyte targets are rejected.
  `newline` accepts `auto`, `crlf`, `cr`, `lf`, or
  `null` as a string for NUL. Boolean `wrap` and `tabs` accept JSON
  `null` to use detection. Text's ordinary in-session controls still work.
- `mouse`, `autoload_ordinals`, and `restore_mtime` are booleans. Optional
  `code_colors` sets the DOS-byte values `number`, `memory`, and `name`.
- `hem_directory` names the folder that F11 scans for original `.hem` modules.
  Omit it to use the `Hem` folder beside the hiewbie executable. A relative
  path is resolved by the operating system when the folder is scanned.
- `jump_table` holds 1 to 36 distinct ASCII alphanumeric keys. The first
  returns from a Decode branch. Subsequent keys label the visible targets.
- `kbd_flush` and `remember_position` default to false.

Aliasing uses the extra **Alt+Shift+F1–F12** chords in any of the six
`text-view`, `hex-view`, `code-view`, `text-edit`, `hex-edit`, and
`code-edit` contexts. A chord can mean different things in different
contexts. A duplicate in the same context or an existing protected chord is a
configuration error. Aliases run the existing named command. F1 Help lists the
aliases for the current context and can run a selected alias with Space. These
are additive bindings. Help, Escape, save, and command discovery keep their
standard keys. Terminals and desktops may intercept modified function keys.
When the terminal reports standalone modifier transitions, holding Alt+Shift
in document view shows the Alt functions with any configured overrides marked
`Alias`. Unassigned slots keep their Alt action until release. Edit contexts
require an explicit alias for Alt+Shift.

Aliasable commands in all six contexts are `view.help`, `tools.calculator`,
and `patch.review`. View mode also offers `file.browse`,
`navigate.open-goto`, `search.open`, `search.repeat`, and `tools.strings`.
Edit mode offers `edit.undo` and `edit.redo`. Code edit adds
`edit.open-assembly`. Shared command validation still applies.

Files are limited to 64 KiB, 32 profiles, and 48 aliases per profile.
`--write-config PATH` materializes the active profile and terminal preference
overrides as JSON while retaining the other saved profiles. Startup position
and interpretation flags belong to one launch. Publication uses a synced,
same-directory temporary file and an atomic replacement. Explicit destinations
must be regular files. An existing recognized configuration may be replaced.
An unrelated file, INI source, or selected state destination is refused.

## INI import and typeahead

hiewbie imports the following fields under the `[HiewIni 5.03]` header.

- `StartMode`, `DefaultCodeSize`, `Wrap`, `Tab`, `LineFeed`, and `KbdFlush`.
- `JumpTable`, `Mouse`, `AutoloadOrdinals`, `RestoreMtime`, and
  `ColorCodeNumber`, `ColorCodeMemory`, `ColorCodeName`.
- `HemPath`, which becomes the profile's `hem_directory` and controls the
  original HEM module folder in F11.

To convert an INI file into a version 1 profile, run this command.

```sh
hiewbie /INI=./hiew8.ini --write-config ./settings.json
```

The migration writes a native `imported` profile and preserves the INI. A
selected INI supplies that profile only when `--profile` is absent. An explicit
profile selects that saved or built-in profile instead; the command-line
startup, mode, decoder, theme, and keyboard options still win for the current
launch as described above. `HemPath` affects only F11 discovery and does not
grant a module permission to execute.

The owner's supplied HIEW 8.63 configuration contains 98 distinct key names.
The [sanitized inventory](evidence/hiew-8.63-settings-inventory.json) retains
only those names and one of three final dispositions:

| Disposition | Meaning |
| --- | --- |
| `exact` | The value is imported and covered by behavioral tests. |
| `additive-equivalent` | Hiewbie has a related safe or accessible control. The original value has no measured one-to-one profile representation, so it remains a visible name-only migration notice. |
| `intentional-difference` | Hiewbie keeps its transaction, recovery, bounded-work, or terminal-ownership behavior instead of adopting the switch. |

The [#638 decision](https://github.com/stokaro/hiewbie/issues/638) leaves no
`unsupported` inventory row. Non-exact keys produce separate name-only startup
notices for additive equivalents and intentional differences. Unknown keys
produce a third name-only notice. None contains the value. They do not make an
otherwise valid migration fail, so the exact fields are still materialized.
Malformed values of fields that hiewbie does import remain an error. Existing
translation-table discovery remains separate. Hiewbie does not read or rewrite
proprietary state or macro files, and the repository does not retain the
owner's configuration text, values, path, file identity, or license material.

The ten formerly unsupported names have these explicit outcomes:

| Original setting | Disposition | Decision |
| --- | --- | --- |
| `ArmCodeDetection` | Additive equivalent | Checked executable metadata and explicit `--arch` selection remain available. An unmeasured legacy heuristic cannot override either. |
| `DllNameInComment` | Additive equivalent | Checked PE import names are available as Decode labels; hiewbie keeps user comments as separate annotations. |
| `MacroStopIfSearchFail` | Additive equivalent | Portable macro playback already stops at the first interactive command error, including a failed search. It does not import a weaker setting. |
| `AutoCodeSize` | Intentional difference | Recognized executables use their checked machine metadata. Raw input uses the profile decoder or explicit `--arch`; a legacy automatic-width switch cannot override those sources. |
| `MacroDelay` | Intentional difference | Macro playback advances deterministically through bounded UI steps and remains cancelable. It does not add an artificial legacy delay. |
| `PackInt3`, `PackNops` | Intentional difference | Decode preserves each instruction and its source-byte boundary instead of hiding repeated rows through legacy packing. |
| `ShortImmed`, `SignDisplacement`, `SignImmediate` | Intentional difference | Operand spelling follows the selected decoder's checked semantic value and width. A presentation switch cannot change navigation or search meaning. |

`HemPath` is imported as the original HEM discovery directory even when that
key was absent from the owner's supplied configuration. A relative value is
resolved beside the explicitly selected INI. A Windows absolute or UNC value
is preserved during cross-platform migration. Importing the directory grants
and runs no module; the ordinary per-file HEM consent remains mandatory.

`KbdFlush=On` or `--kbd-flush on` discards already queued ordinary keypresses
after processing a key, using the terminal event queue. A lone key still
works normally. Escape, Ctrl+C, key releases, mouse, focus, resize, and
bracketed paste remain available. No global keyboard state is polled.
`KbdFlush=Off` preserves typeahead and is recommended for keyboard replay.
This provides buffered-key behavior with the terminal's own event granularity.

## Per-document state

`--state PATH` or `/SAV=PATH` selects a separate version 1 JSON file for
visited paths, view mode, cursor and viewport coordinates, and History marks.
The command-line state path takes precedence over `remember_position`.
Enabling `remember_position` without an explicit path uses
`$XDG_STATE_HOME/hiewbie/session.json` or
`$HOME/.local/state/hiewbie/session.json` on Unix, and
`%LOCALAPPDATA%/hiewbie/session.json` on Windows. The default profile leaves
disk state disabled.

The editor loads the file once and writes recognized state on normal exit.
**Ctrl+F10 SavSta** checkpoints state and staged [annotation metadata](annotations.md)
from view mode. It is independent of the **F9** document save. State stores no source bytes, pending edits,
or preferences. Only bounded UTF-8 paths can be persisted. The file retains up
to 64 visits and 64 KiB, preferring recent visits.

The configuration, state, and inspected document destinations must be
distinct, including path aliases. Unrecognized or corrupt state is reported
and retained for recovery. No state is saved through that path until a later
launch with a valid or missing state file. State writes use the same local
atomic publication as configuration.

## Verification

Run the workspace gate and native PTY smoke suite from the repository root.

```sh
cargo xtask check
cargo build --locked --package hiewbie
python3 scripts/pty_smoke.py --binary target/debug/hiewbie
```

The versioned configuration, migration, and recovery cases are in
[`settings_cli.rs`](../crates/hiewbie/tests/settings_cli.rs) and the
[settings module tests](../crates/hiewbie/src/settings/tests.rs). The
[settings inventory checker](../scripts/check_hiew_settings_inventory.py)
proves that every sanitized owner key is either imported or explicitly
recognized, and can compare a private INI by key name without printing its
path or values. The
[palette tests](../crates/hiewbie/src/terminal/palette.rs) measure each
semantic role and check the glyph and emphasis. The native PTY replay applies
the same byte edit and rejected Goto under all three themes, exercises both
alias discovery and direct dispatch, and verifies state precedence and exact
source bytes.

The [Windows console smoke suite](../scripts/windows_prompt_smoke.ps1) runs
the INI and state selectors in an isolated console. It writes four Right Arrow
press/release pairs as one queued batch, verifies offsets 1 and 4 for flush on
and off, and checks that Ctrl+F10 writes the state without changing the INI or
source. Use the existing [ConPTY runner](development-workflow.md#native-terminal-regression-checks)
for Windows evidence.
