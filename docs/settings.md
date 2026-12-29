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
| `forest` | Classic startup and key behavior, with the dark green and lime palette from the [Hex and Decode layout study](evidence/wide-inspector-1146.md). |
| `hiew-8.63` | Uses the observed HIEW 8.63 distribution settings for Text startup, x86-16 on unrecognized bytes, HIEW's ARM detection for unrecognized bytes, automatic Text layout, Decode numeric and memory colors, keyboard flushing, loading `<file>.names` on open, and no question before a longer instruction overwrites the next bytes. |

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

Classic is the native default. To try Forest with your existing settings, run
`hiewbie --theme forest input.bin` in a truecolor terminal. To keep it, set
`"theme": "forest"` in the active profile in your settings file. You can also
select the built-in profile with `--profile forest` or `"active": "forest"`.
In the browser editor, choose **Forest** under **Terminal colors**. The browser
saves that choice locally and uses Modern for new sessions without saved preferences.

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
4. `--theme`, `--wide-layout`, `--hiew-layout`, `--bar`, `--kbd-flush`,
   `--tab-size`, `--code-comment-color`, `--hex-line-width`, `--later-keys`,
   `--save-edit-undo`, `--alert-sound`, `--naked-operands`, `--mode`, and the
   documented legacy startup options apply to the current launch. An
   explicit mode or position takes precedence over a previously saved
   document position. Without an explicit mode or position, a valid saved
   visit restores both. A configured startup
   mode applies to new visits. Classic preserves the existing Hex fallback
   when a command-line interpretation or position is supplied without a mode.
5. The profile's `raw_decoder` supplies the fallback for unrecognized files in
   automatic detection. A recognized executable keeps its detected
   architecture. An explicit `--arch` overrides the preference, including
   `--arch auto` to use the standard automatic policy for that launch.
   Explicit raw interpretation retains its existing `--raw` and `--arch` rules.
   With the profile's `raw_code_detection`, an unrecognized file that looks
   like A32, Thumb or AArch64 code starts in that architecture instead
   ([rules](commands.md#raw-code-detection)). With `arm_code_detection`, a file
   whose first words look like A32 code starts in ARM, as HIEW 8.63 does with
   `ArmCodeDetection` ([RAW-01](ux-deviations.md#raw-01)). Any `--arch`,
   Shift+F1 or a decoder chosen in Ctrl+A takes precedence over both.
   Noninteractive output reads no profile and uses the standard value of
   `raw_code_detection`, on.

Invalid JSON, unknown fields or versions, and invalid settings produce a
diagnostic and leave the editor usable with built-in preferences. CLI
overrides still apply to that fallback. Correct the file and restart to reload.
The file stays available for repair. `--write-config` reports these errors
without replacing an invalid configuration.

## Native configuration version 1

The root object has `version`, `active`, `spill`, `hem` and `profiles`. Each editor
profile is self-contained. `spill` and `hem` apply across profiles. Omitted
fields use built-in defaults, including adaptive Hex rows. Profile names have
up to 32 ASCII letters, digits, hyphens, underscores, or periods.

```json
{
  "version": 1,
  "active": "reading",
  "spill": {"bytes": 1073741824, "segments": 65536, "journal": true},
  "hem": {
    "portable": {
      "module_bytes": 33554432,
      "total_module_bytes": 100663296,
      "module_count": 12,
      "memory_bytes": 134217728,
      "address_space_bytes": 536870912,
      "overrides": {
        "abababababababababababababababababababababababababababababababab": {
          "module_bytes": 50331648,
          "total_module_bytes": 167772160,
          "module_count": 20,
          "memory_bytes": 268435456,
          "address_space_bytes": 805306368
        }
      }
    }
  },
  "profiles": {
    "reading": {
      "theme": "high-contrast",
      "layout": {"wide": true, "bar": "left"},
      "startup": "hex",
      "raw_decoder": "x86-16",
      "text": {"encoding": "utf-8", "newline": "lf", "wrap": true, "tabs": false},
      "kbd_flush": false,
      "remember_position": true,
      "cursor": {"overwrite": 25, "insert": "block", "edit": 12, "keep": "never"},
      "line_edit_mode": "overwrite",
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

### Hex row width

The version 1 profile field `layout.wide` is a JSON boolean. Omitting it
or setting it to `true` lets Hex use up to 32 bytes per row when both
columns fit. Set `"layout": {"wide": false}` inside the selected profile
to cap rows at 16. Invalid values produce the standard configuration
warning and fall back to built-in preferences.

`--hiew-layout` and `--wide-layout` override the selected profile for one
run. Supply only one. To export a profile with that setting, give
`--write-config` a destination explicitly. F1, End, Space in Hex view or
edit switches only the Hex row limit without writing preferences.
The [Hex viewport](commands.md#hex-viewport-movement) describes the thresholds.

`layout.hex_line_width` is an integer from 1 to 64. When it is set, Hex starts
with fixed rows of that many bytes and uses the adaptive rows only where they
do not fit. Without it Hex starts adaptive. `--hex-line-width N` sets it for one
run, and `HexLineWidth` of an INI file is
[imported on request](#later-ini-settings).

### Inspector

The version 1 profile field `layout.inspector` defaults to `true`.
Set `"layout": {"inspector": false}` in the active profile to start with the
[Inspector](commands.md#inspector) hidden. F1 then V toggles it for the
current session. It appears in native wide Hex and Decode only when enough
space is available.

In the same profile, `layout.instruction_descriptions` starts at `true`.
Set it to `false` to hide the instruction explanations while retaining the
Inspector and the existing destination preview. This also suppresses the
optional description call to portable decoders.

### Later keys

HIEW 8.79, 8.81 and 8.89 gave new actions to keys that 8.63 uses for something
else or ignores. hiewbie keeps the 8.63 keys unless the profile has
`"later_keys": true` or the run has `--later-keys on`. `--later-keys off`
overrides the profile. The setting changes Shift+F11, `/`, Shift+Up and
Shift+Down in [Hex view](commands.md#hex-viewport-movement) and the ruler of
Shift+Ctrl+Alt in Text. The commands behind these keys are in Commands with
either setting. F1 lists the active keys.

The same startup preference controls the [width of F1 Help](ux-deviations.md#wide-05).
Above 100 columns, `true` centers an 88-column frame, or a wider one when a
row needs it. With `false` or `--hiew-layout`, the frame spans the console
with six columns on either side. In the wide layout above 100 columns, Text table Help shows
[all six commands](ux-deviations.md#wide-04) together when at least
14 rows are available. The temporary row switch leaves Help unchanged.

### Pending edits on disk

The native editor applies these limits separately to each regular file,
including files opened from Files or History. The two limits are optional
integers. For example, `"spill": {"bytes": 67108864}` limits each store to
64 MiB and keeps the default segment limit.

| Key | Default | Inclusive range | What counts |
| --- | ---: | ---: | --- |
| `spill.bytes` | 1,073,741,824 | 4,194,304–2,147,483,648 | Bytes written to the private store, including headers, both copies and superseded segments |
| `spill.segments` | 65,536 | 32–131,072 | Segments in the active index for a document |
| `spill.journal` | `true` | `true` or `false` | Keep a private [draft for crash recovery](commands.md#recovering-unsaved-edits) before saving |

Set `"spill": {"journal": false}` to avoid writing persistent copies of
pending edits. The setting applies to every profile and leaves old drafts
alone. A missing explicitly selected configuration, an unreadable file or
an invalid configuration also disables this feature for the session.
The journal is independent of remembered positions and of `--state`.
When enabled, its files can contain edited and imported bytes in plain
form, including earlier values in the same transaction. The 2 GiB limit
on each draft is separate from the two limits above. See
[storage and cleanup](adr/0017-pending-edit-spill.md#pre-save-journal).

The memory tier holds at most 1 MiB of pending entries. Ordinary overwrites,
Ctrl+F3 and reviewed edits use the same store. Large structural edits can
move entries to disk earlier to keep the history bounded. A block copy can
share a record with its source. Each logical span counts toward the segment
limit even when the record occupies no additional disk space.

If either limit is reached, the editor keeps earlier edits intact. For
Ctrl+F3 the usual final save still applies. The status row keeps the key and limit
visible after a successful write, for example
`Replacement stopped: spill.segments limit 32`. Dismiss the abort notice
to see the number of replacements. A failed save shows the save error
and keeps the edits pending.
See [ADR 0017](adr/0017-pending-edit-spill.md#bound-on-disk-size) for
what happens on write failure. Device and browser sessions have no such store.

An invalid value reports the key and its allowed range at startup. The
editor falls back to built-in settings. `--write-config` refuses to overwrite
an invalid file. Restart after correcting the file.

### Portable HEM resources

`hem.portable` controls only the restricted x86 interpreter used by native
macOS, GNU/Linux, and FreeBSD builds. It does not constrain a DLL running in
the native Windows helper, and it is not yet a browser setting. Values are
integer bytes except `module_count`.

| Field | Default | Supported range | Meaning |
| --- | ---: | ---: | --- |
| `module_bytes` | 16 MiB | 1 byte–256 MiB | Raw bytes accepted for each primary or peer `.hem` file. |
| `total_module_bytes` | 64 MiB | 1 byte–512 MiB | Combined raw bytes of the primary module and all peers in one guest. It must not be smaller than `module_bytes`. |
| `module_count` | 9 | 1–64 | Primary module plus peers in one guest. This is independent of installed files and qualified profiles. |
| `memory_bytes` | 64 MiB | 2 MiB–1 GiB, in 4096-byte increments | The guest's allocation budget: its heaps, stacks, buffers, file views, and any image that does not load at its preferred base stay below this address. It is not raw input size or process RSS. |
| `address_space_bytes` | 1 GiB | 2 MiB–1 GiB, in 4096-byte increments | The highest guest address. Above `memory_bytes`, the guest holds only the primary module and peers at their preferred bases, as Windows maps them. A value at or below `memory_bytes` keeps the guest at its budget and relocates every image into it. |

Guest memory is zero-filled on demand, so a page uses host memory only after
the module touches it. The guest grows to the end of the highest preferred
image that fits, and no further; a module that prefers `26000000` gets a guest
of about 608 MiB, while one that prefers an address below `memory_bytes` or
above `address_space_bytes` gets exactly `memory_bytes`. Guest code can read
and write any address in its guest, so the worst-case guest memory of one
session is the larger of the two values.

An `overrides` key is the lowercase or uppercase 64-digit SHA-256 identity of
the complete module file. hiewbie hashes a file through an absolute bounded
reader before selecting an override; the child hashes the received bytes again
before execution. An override's `module_bytes` applies whenever that artifact
is primary or a peer. Its `total_module_bytes`, `module_count`,
`memory_bytes`, and `address_space_bytes` apply only when the artifact is the
primary module, because one
primary owns the shared session budget. Precedence is built-in defaults, then
the global values above, then fields present in the primary or peer artifact
override. Omitted override fields inherit the global values.

The policy limits resource use; it does not grant execution or qualify a new
module, service, or Win32 import. Existing per-artifact instruction and host
call budgets, such as Kiewtai's measured profile, remain separate. F11 and
`--run-hem` snapshot one resolved policy for the session and pass its versioned
form to the child before that process opens a module. F11 shows the global
budget on a catalog row and the exact primary override in the consent dialog.
JSON `--run-hem` output includes exact effective byte and count values under
`portable_resources`.

Values outside these ranges, misaligned guest memory, duplicate artifact
identities, and an aggregate below the per-module value invalidate the whole
configuration. Startup reports the error and uses all built-in settings; it
does not clamp individual fields. The editor remains usable, the F11 catalog
retains the warning, and headless HEM output includes it in `notes`.

- `theme` accepts `classic`, `high-contrast`, `monochrome`, or `forest`. `startup`
  accepts `text`, `hex`, `code`, or `null` for standard startup behavior.
- `raw_decoder` accepts `auto`, `x86-16`, `x86-32`, `x86-64`, `arm`,
  `thumb`, or `aarch64`.
- `arm_code_detection` is a boolean, on in `hiew-8.63` and off elsewhere. It
  reproduces HIEW 8.63's `ArmCodeDetection` for unrecognized files: the file
  holds more than 64 bytes, at least half of the first sixteen 32-bit words
  carry the AL condition, and one of the first 1024 bytes is below 8.
  [RAW-01](ux-deviations.md#raw-01) records the HIEW captures behind it.
- `raw_code_detection` is a boolean, on by default and off in `hiew-8.63` and
  in an `imported` profile. It runs hiewbie's
  [detectors for raw code](commands.md#raw-code-detection) when an unrecognized
  file opens. Set it to `false` to start every such file in `raw_decoder`. When
  both settings are on and HIEW's rule finds ARM code, HIEW's rule decides.
- Text `encoding` accepts every canonical ID and explicit alias from the
  [native catalog](encoding-support.md), including UTF-32 and all documented
  legacy families. The existing values `auto`, `cp437`, `cp866`, `utf-8`,
  `utf-16le`, and `utf-16be` retain their meaning. Optional `text.xlt_code_page`
  selects an explicit native single-byte target for imported XLT output bytes
  (for example `866`); unsupported or multibyte targets are rejected.
  `newline` accepts `auto`, `crlf`, `cr`, `lf`, or
  `null` as a string for NUL. Boolean `wrap` and `tabs` accept JSON
  `null` to use detection. Text's ordinary in-session controls still work.
- `autoload_names` decides what opening a file without an annotation
  sidecar does with HIEW's `<file>.names` beside it: `ask`, the default, asks
  on every visit until the names are imported, `always` imports it without
  asking, as HIEW 8.63 does, and `never` leaves it. The `hiew-8.63` profile uses
  `always`. An import saves the names in the sidecar and leaves the `.names`
  file unchanged ([H22-17](ux-deviations.md#h22-17)).
- `autoload_map` does the same with the linker map `<file>.map` beside a PE
  file, under the
  [rules for a map beside a file](annotations.md#linker-map-beside-a-pe-file).
  The default is `ask`. The `hiew-8.63` profile uses `never`, because HIEW
  8.63 reads no map on its own ([H22-20](ux-deviations.md#h22-20)).
- `confirm_longer_instruction` is a boolean, on by default and off in
  `hiew-8.63`. When it is on, the [Decode assembler](commands.md#decode-assembler)
  asks before an instruction that is longer than the old one overwrites the
  bytes after it ([H20-03](ux-deviations.md#h20-03)).
- `archives` decides what opening an [archive](commands.md#archives) shows:
  `ask`, the default, asks each time, `list` lists the members, and `bytes` shows
  the bytes of the archive. The `hiew-8.63` profile uses `bytes`, because HIEW
  8.63 reads no archives
  ([ARC-01](ux-deviations.md#arc-01)).
- `save_edit_undo` is a boolean and defaults to false. True keeps the bytes that
  F9 replaces, for [F3 in a later edit](commands.md#undo-of-saved-edits). See
  [where they are](#saveeditundo). `--save-edit-undo on` or `off` applies to one
  launch.
- `alert_sound` is a boolean and defaults to false. True rings the bell of the
  terminal when a [red window](commands.md#sound-of-alerts) opens. `Alt+B`
  switches it for the session, and `--alert-sound on` or `off` applies to one
  launch.
- `mouse`, `autoload_ordinals`, and `restore_mtime` are booleans. Optional
  `code_colors` sets the DOS-byte values `number`, `memory`, and `name`.
- `hem_directory` names the folder that F11 scans for original `.hem` modules.
  Omit it to use the `Hem` folder beside the hiewbie executable. A relative
  path is resolved by the operating system when the folder is scanned.
- `jump_table` holds 1 to 36 distinct ASCII alphanumeric keys. The first
  returns from a Decode branch. Subsequent keys label the visible targets.
- `kbd_flush` and `remember_position` default to false.
- `cursor` and `line_edit_mode` set the [cursor](#cursor) and the mode in which
  edit fields open.
- `naked_operands` is a boolean and defaults to false. True starts Decode in
  the Alt+F11 Naked state: ARM and Thumb PC-relative operands keep their
  encoded offsets, and names and comments are hidden. `--naked-operands on` or
  `off` overrides it for one launch, and Alt+F11 still switches the state.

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
`navigate.open-goto`, `search.open`, `search.open-16-bytes`,
`search.open-48-bytes`, `search.repeat`, and `tools.strings`.
Edit mode offers `edit.undo` and `edit.redo`. Code edit adds
`edit.open-assembly`. Shared command validation still applies.

Files are limited to 64 KiB, 32 profiles, and 48 aliases per profile.
`--write-config PATH` materializes the active profile and terminal preference
overrides as JSON while retaining the other saved profiles. Startup position
and interpretation flags belong to one launch. Publication uses a synced,
same-directory temporary file and an atomic replacement. Explicit destinations
must be regular files. An existing recognized configuration may be replaced.
An unrelated file, INI source, or selected state destination is refused.

## Position bar

Hex, Text and Decode show how much of the file lies before the end of the
screen. `bar` in the profile's `layout` object chooses where, as `Bar` does in
HIEW's INI file:

| Value | Position indicator |
| --- | --- |
| `left` | A bar in the first column. This is the default. |
| `right` | A bar in the last column. |
| `percent` | A number at the start of the title row, for example ` 50%`. |

Hex and Decode rows keep their columns with every value. Text starts in the
first column unless the bar is there, so with `percent` a wrapped line has one
more cell. The mouse works on the bar in either column. With `percent` there is
no bar to click. A title row narrower than 63 columns has no room for the
number.

`--bar left`, `--bar right` or `--bar percent` overrides the profile for one
launch. The screen export leaves out the column of the bar.

### Cursor

The profile object `cursor` sets the shape of the text cursor.

| Field | Default | Where |
| --- | --- | --- |
| `overwrite` | `12` | An edit field in overwrite mode |
| `insert` | `90` | An edit field in insert mode, and insert mode of a Hex edit |
| `edit` | `12` | Byte editing in Hex, ASCII and Decode |

A number from 1 to 100 is the height in percent of the cell, which the Windows
console draws. Other terminals have no such height: they get an underline for
up to 50 and a block for more ([CUR-01](ux-deviations.md#cur-01)). Windows
Terminal is one of them. The names
`underline`, `bar` and `block` choose that shape in every terminal. The
defaults are the heights of HIEW 8.63.

`keep` leaves the cursor as the terminal has it. `never` is the default.
`windows-terminal` does so when the environment has `WT_SESSION`, which Windows
Terminal sets for the programs that it starts. A console window that Windows
hands over to Windows Terminal has no such variable. `always` never changes the
cursor. The position and the visibility of the cursor do not depend on `keep`.

`line_edit_mode` is `overwrite` or `insert`: the mode in which every edit field
opens. HIEW 8.63 has the same setting with the same default, `Overwrite`.
Insert switches one field until it closes.

## INI import and typeahead

hiewbie imports the following fields under the `[HiewIni 5.03]` header.

- `StartMode`, `DefaultCodeSize`, `Wrap`, `Tab`, `LineFeed`, and `KbdFlush`.
- `Bar`, which becomes `bar` in the profile's [`layout`](#position-bar).
- `JumpTable`, `Mouse`, `AutoloadOrdinals`, `RestoreMtime`, and
  `ColorCodeNumber`, `ColorCodeMemory`, `ColorCodeName`.
- `HemPath`, which becomes the profile's `hem_directory` and controls the
  original HEM module folder in F11.
- `LineEditMode`, which becomes `line_edit_mode`, and `CursorShapeInvert`.
  `On` exchanges the `overwrite` and `insert` heights of the
  [`cursor`](#cursor).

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
produce their own name-only notice. [Later keys](#later-ini-settings) have
separate dispositions. None of these notices contains the value. They do not make an
otherwise valid migration fail, so the exact fields are still materialized.
Malformed values of fields that hiewbie does import remain an error. Existing
translation-table discovery remains separate. Hiewbie does not read or rewrite
proprietary state or macro files, and the repository does not retain the
owner's configuration text, values, path, file identity, or license material.

`ArmCodeDetection` is imported as `On` or `Off` into the `imported` profile's
`arm_code_detection`, so an explicit `On` in the user's hiew8.ini turns the
detection on there. An INI without the key leaves it off, as other absent keys
keep hiewbie's defaults. HIEW's own default, On, is what the `hiew-8.63`
profile uses. The import turns `raw_code_detection` off, so that `Off` in the
INI leaves no ARM detection. The other nine formerly
unsupported names have these explicit outcomes:

| Original setting | Disposition | Decision |
| --- | --- | --- |
| `DllNameInComment` | Intentional difference | Checked PE import names are Decode labels rather than user comments. The PE loader replay (`decode_names_pe_import_operands_and_preserves_checked_slots`) covers those labels; user comments remain separate annotations. |
| `MacroStopIfSearchFail` | Intentional difference | Each macro slot has its own FailSr column, switched with Alt+F2 in the Ctrl+Minus list, and slot 0 starts with it on as in HIEW (`macro_fail_on_search_stops_only_when_switched_on`). The value is not imported as the default of slot 0. Playback still stops at an interactive command error or cancellation (`macro_playback_stops_at_the_interactive_error_and_cancel_boundary`); a legacy switch cannot relax that boundary. |
| `AutoCodeSize` | Intentional difference | Recognized executables use their checked machine metadata. Raw input uses the profile decoder or explicit `--arch`; a legacy automatic-width switch cannot override those sources. |
| `MacroDelay` | Intentional difference | Each macro slot has its own delay, set with F4 in the Ctrl+Minus list, and slot 0 starts with HIEW's 400 ms (`macro_slots_play_with_their_delay_and_ctrl_digits`). The value is not imported as the default of slot 0. Playback stays cancelable during the delay. |
| `PackInt3`, `PackNops` | Intentional difference | Decode always shows up to 15 equal NOP or INT3 bytes in one row. No setting gives each of them a row of its own. |
| `ShortImmed`, `SignDisplacement`, `SignImmediate` | Intentional difference | Operand spelling follows the selected decoder's checked semantic value and width. A presentation switch cannot change navigation or search meaning. |

`HemPath` is imported as the original HEM discovery directory even when that
key was absent from the owner's supplied configuration. A relative value names
a folder beside the INI file, with `\` or `/` as the separator on every system,
and the profile stores the absolute path. A Windows absolute or UNC value
is preserved during cross-platform migration. Importing the directory grants
and runs no module; the ordinary per-file HEM consent remains mandatory.

`KbdFlush=On` or `--kbd-flush on` discards the ordinary keypresses that are
queued when the frame after a key is ready, using the terminal event queue. The
terminal gets the frame after that, so a key that you press when you see it is
never discarded. A lone key still works normally. Escape, Ctrl+C, key releases, mouse, focus, resize, and
bracketed paste remain available. No global keyboard state is polled.
`KbdFlush=Off` preserves typeahead and is recommended for keyboard replay.
This provides buffered-key behavior with the terminal's own event granularity.
Keys and bracketed paste typed while the editor finishes a save or prepares
analysis, annotations, a file set or an extension run are replayed in arrival
order when that work ends. That queue keeps 32 entries and 32 KiB of pasted
text; a longer paste reaches its field as a rejection.

The [draft offer](commands.md#recovering-unsaved-edits) and the
[damaged range review](ux-deviations.md#spill-01) require a fresh
answer even with `KbdFlush=Off`. Input queued for the previous frame
cannot delete a draft, restore edits or approve a partial save. Esc can
still cancel. The ordinary typeahead setting remains in effect elsewhere.

### Later INI settings

With `--ini-mode 8.63` (the default), a mixed INI still imports `Tab`,
`Wrap` and the other baseline keys. Later names generate a separate inactive
notice. They never select a different profile or change the 98-name inventory.
To import the supported later values and keep the result, run

```sh
hiewbie --ini ./hiew8.ini --ini-mode later --write-config ./settings.json
hiewbie --config ./settings.json sample.bin
```

| INI key | Version 1 profile | Launch override | Meaning in hiewbie |
| --- | --- | --- | --- |
| `Tab` | `text.tabs` | Ctrl+F6 in Text toggles the current view | `On`, `Off`, or `Auto` for expansion. Independent of width. |
| `tabSize` | `text.tab_size` | `--tab-size N` | Decimal integer 1 through 32. The default 8 retains the [8.63 reverse scan](#tab-stops-and-decode-comments). |
| `ColorCodeComment` | `code_colors.comment` | `--code-comment-color BYTE` | DOS attribute from 0 to 255. INI and CLI accept decimal or `0xNN`. JSON uses an integer. Omission retains each original role. |
| `HexLineWidth` | `layout.hex_line_width` | `--hex-line-width N` | Decimal integer 1 through 64, the bytes of a [fixed Hex row](#hex-row-width). Omission keeps the adaptive rows. |
| `SaveEditUndo` | `save_edit_undo` | `--save-edit-undo MODE` | `On` or `Off`. Omission means `Off`. See [below](#saveeditundo). |

The import mode applies only when an INI is actually read. It does not
override native configuration discovery and cannot accompany an explicit
`--config`. Native profiles and command-line overrides support these settings
directly. A named profile supersedes the imported profile. A launch override
supersedes only its own field. In both cases displaced later values stay
inactive, even if malformed. `--write-config` writes the effective values
to the selected profile, leaves the INI alone and omits the default tab width,
an unset row width and an unset comment attribute. Reloading the native profile needs no INI.

Names are case-insensitive. Only active later fields are parsed. A duplicate
or invalid active field rejects the import and prevents migration. Inactive
fields are reported once per name. Applied, inactive and unknown names are
reported separately without their values. These ranges, defaults and
migration rules describe hiewbie. The [version notes](post-8.63-inventory.md#mixed-ini-files-and-display-settings)
identify what the author documented for each later release.

#### SaveEditUndo

The author describes this HIEW 8.73 setting in one line: it saves changed
bytes. The rest is not published, so the [rules](commands.md#undo-of-saved-edits)
are those of hiewbie.

Hiewbie writes one file for each edited path into the `undo` folder beside the
[drafts](#pending-edits-on-disk), readable only for the user. It holds two values of each
changed byte, the one before the last save that changed it and the first one, their
places, the length of the edited file and SHA-256 of its bytes at
these places. The name of the file is SHA-256 of the path, and the path is not
in it. It is written before F9 changes the edited file, so an interrupted save
does not lose the old bytes. The files of the folder take up to 256 MiB, and the oldest
ones are deleted first. The command `file.forget-saved-edits` deletes the file of the open
document. To forget the old bytes of all files, delete the folder. A damaged
file is reported and replaced by the next save.

Five mechanisms keep related data:

| Mechanism | What it keeps | How long |
| --- | --- | --- |
| [Annotation sidecar](annotations.md#sidecar-contract) | Names, comments, color marks, opted-in bookmarks and the Names file path for one file revision. No bytes of the document. | Until it is deleted. Another revision makes it stale. |
| Undo and redo | Pending edits of the open transaction | Until F9 saves, Esc discards the edits or the file is closed |
| [Draft journal](commands.md#recovering-unsaved-edits) | Pending bytes after the editor stopped before a save, and the record of an interrupted save | Until the edits are saved, discarded or declined |
| `save_edit_undo` | For each byte that a save changed, the value before the last such save and the first value | Until `file.forget-saved-edits`, or until another program changes a saved byte |
| Backspace in edit mode, and F3 without `save_edit_undo` | Nothing. They read the byte from the saved file. | After F9 the saved bytes are the new source |

#### Tab stops and Decode comments

Text counts display cells from the start of each rendered row, before
horizontal scrolling. Each expanded tab reaches the next stop or the right
edge. A partially visible tab consumes one original tab, even for UTF-16
or UTF-32 input. Selection covers every visible cell and a click resolves to
the first source byte. A resize recomputes wrapping at the current position.
With expansion off the width is dormant. At width 8 the single-byte reverse
scan still charges five columns per tab. Other widths use the rendered stops
in both directions and for Goto context. If a preceding line start is outside
the bounded read, reverse motion fits whole units back from the origin.

The low nibble of the attribute selects the foreground and the high nibble
the background. For example, `0x2E` is bright yellow on green in Classic.
Decode applies it to immediate character comments, processor notes, ARM
listing notes and the comment text at the cursor. Names, separators, extension
marks and other status messages keep their roles. Hex and Text annotations
are independent. The accessible themes still map semantic colors.

## Per-document state

`--state PATH` or `/SAV=PATH` selects a separate version 1 JSON file for
visited paths, view mode, cursor and viewport coordinates, and History marks.
The command-line state path takes precedence over `remember_position`.
Enabling `remember_position` without an explicit path uses
`$XDG_STATE_HOME/hiewbie/session.json` or
`$HOME/.local/state/hiewbie/session.json` on Unix, and
`%LOCALAPPDATA%/hiewbie/session.json` on Windows. The default profile leaves
disk state disabled.

The editor loads the file once and writes recognized state on normal exit. Several
running copies can share it. Each one keeps the files that another copy added in the
meantime, and the position of a file is the one of the copy that had it open last. A
file removed from History in one copy does not come back through another.
**Ctrl+F10 SavSta** checkpoints state and staged [annotation metadata](annotations.md)
from view mode. It is independent of the **F9** document save. Ctrl+F10 first
asks for a state file name, as HIEW 8.63 does. The field proposes the last
accepted name, the configured state file or `hiewbie.sav`, and a relative name
is resolved in the current folder shown under the field. F9 lists that folder,
and Enter in the list puts the full path into the field. Enter writes the
state there without a message and Esc cancels. A name other than the configured
file gets the list of this copy only. The configured file is still
written on exit. An existing file is replaced only when
it already holds hiewbie state. This session file stores no source bytes,
pending edits or preferences. The [draft journal](#pending-edits-on-disk)
uses its own directory. Only bounded UTF-8 paths can be persisted in
the session file. It retains up
to 64 visits and 64 KiB, preferring recent visits.

The configuration, state, and inspected document destinations must be
distinct, including path aliases. Unrecognized or corrupt state is reported
and retained for recovery. No state is saved through that path until a later
launch with a valid or missing state file. State writes use the same local
atomic publication as configuration.

### Import HIEW 8.63 session history

Convert a save-state file produced by HIEW 8.63 from the terminal.

```sh
hiewbie --import-hiew-state hiew.sav hiewbie.sav
hiewbie --state hiewbie.sav program.exe
```

The importer writes a new version 1 hiewbie state file with the recent paths
in order and the saved view, cursor and viewport for each path. The destination
must be new. For moved files or import on Unix, map each Windows root to an
absolute local path. Repeat `--map` for several roots. When roots overlap, the
most specific wins.

```sh
hiewbie --import-hiew-state hiew.sav hiewbie.sav --map 'C:\Tools' "$HOME/tools"
hiewbie --state hiewbie.sav "$HOME/tools/program.exe"
```

For non-ASCII Windows paths, pass the source code page, for example
`--encoding windows-1251`. On Windows, omission uses the host ANSI code page
when available. On Unix an encoding is required for non-ASCII paths. Run
`hiewbie --encodings` to see the available names. The importer supports HIEW
8.63 state format 4 and imports document visits. HIEW macro recordings are
separate files.

## Verification

Run the workspace gate and native PTY smoke suite from the repository root.

```sh
cargo xtask check
cargo build --locked --package hiewbie
python3 scripts/pty_smoke.py --binary target/debug/hiewbie
```

The versioned configuration, migration, and recovery cases are in
[`settings_cli.rs`](../crates/hiewbie/tests/settings_cli.rs) and the
[settings module tests](../crates/hiewbie/src/settings/tests.rs).
[Tab stops](../crates/hiewbie/src/terminal/later_settings_tests.rs) and
[comment boundaries and overlaps](../crates/hiewbie/src/terminal/annotation_view_tests.rs)
have separate rendered-cell tests. The
[settings inventory checker](../scripts/check_hiew_settings_inventory.py)
proves that every sanitized owner key is either imported or explicitly
recognized, and can compare a private INI by key name without printing its
path or values. The
[palette tests](../crates/hiewbie/src/terminal/palette.rs) measure each
semantic role and check the glyph and emphasis. The
[dialog resize test](development-workflow.md#native-dialog-resize) checks
glyphs and visibility with the alternate palettes in every dialog context
and at each viewport size. The native PTY replay applies
the same byte edit and rejected Goto under all four themes, exercises both
alias discovery and direct dispatch, and verifies state precedence and exact
source bytes.

The [Windows console smoke suite](../scripts/windows_prompt_smoke.ps1) runs
the INI and state selectors in an isolated console. It writes four Right Arrow
press/release pairs as one queued batch, verifies offsets 1 and 4 for flush on
and off, and checks that Ctrl+F10 writes the state without changing the INI or
source. Use the existing [ConPTY runner](development-workflow.md#native-terminal-regression-checks)
for Windows evidence.
