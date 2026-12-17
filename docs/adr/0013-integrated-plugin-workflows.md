# 0013. Integrated plugin commands and resident views

> Packaging update: [ADR 0014](0014-single-file-hxe.md) supersedes this record's
> schema-version compatibility clauses. Current loaders accept only schema 4
> embedded in a single `.hxe`. Operations, key maps, commands, views and plugin
> ABI 1/2 retain their behavior. The old schema 1–3 files are no longer accepted.

**Status: Accepted by #503.** This ADR defines the portable extension contract
proved by the shared implementation, the complete example migration, and the
native and browser acceptance evidence. It extends, rather than replaces, the
version 2 analysis ABI from [ADR 0008](0008-wasm-plugin-runtime.md). Original
Windows HEM compatibility is outside this contract.

## Decision

Introduce version 3 extension manifests and plugin ABI 2 for contributions to
ordinary editor workflows. A version 3 manifest may declare namespaced commands
and nonmodal host-rendered views. The shared core owns declaration validation,
identity, applicability, event snapshots and resource ownership. Native and
browser frontends present the same contributions and dispatch the same command
identity. Frontends do not branch on an example or plugin ID.

Version 1 data extensions and version 2 analysis modules remain valid and keep
their F11, F8 and result-view behavior. A version 3 manifest with one command
may initially use ABI 1 when that command is only another entry point for the
same analysis. Multiple commands, resident views and subscriptions require ABI
2, because the guest must know why it was invoked and which context snapshot it
is reading. A host that does not implement version 3 rejects the manifest with
an actionable version diagnostic; it must not reinterpret new declarations as
version 2 fields.

## Identity and declarations

The installed plugin ID remains the owner of all contributed resources. A local
command or view ID follows the same lowercase ASCII rules as a plugin ID. The
host forms the stable public identities `extension.<plugin>.<local>` for
commands and `extension-view.<plugin>.<local>` for views. Duplicate plugin IDs
are already rejected. Duplicate local IDs, a command/view local-ID collision,
or a collision with a built-in command rejects the manifest before any guest
code runs.

The version 3 manifest retains every version 2 line and adds these ordered
declarations before `writes=` and `capability=`:

```text
command=checksum:sum:Checksum block:Compute a checksum of the marked block
placement=checksum:index,main,context
applies=checksum:document,block,ready
shortcut=checksum:Ctrl+Shift+S
view=map:map:File map:map
subscribe=map:cursor,selection,revision,mode,focus,size
```

`command=` has a local ID, a comma-separated list of existing `argument=` IDs
or `-`, a printable name, and a printable description. A command has one
`placement=` and one `applies=` line. `shortcut=` is an optional suggestion,
not an override. A manifest can declare at most eight commands.

Placement tokens are:

| Token | Meaning |
| --- | --- |
| `index` | The shared command catalog and help |
| `main` | The Extensions section of the ordinary command menu |
| `context` | The applicable byte/block/result context menu |

Every command is in `index`, whether or not the manifest repeats that token.
The other placements are additive. F11 remains an explicit invocation and
management route, not a prerequisite for native installed-command discovery.
Browser contributions appear as soon as the module is loaded in that browser
session.

Applicability tokens are conjunctive:

| Token | Required state |
| --- | --- |
| `document` | An active document owned by this session |
| `block` / `no-block` | A completed block exists / does not exist |
| `text`, `hex`, `code` | The current mode is one of the listed modes |
| `format` | At least one signature in this manifest recognizes the document |
| `writable` / `read-only` | The document has that effective access state |
| `idle` | No edit, dialog, plugin invocation or protected effect is pending |
| `ready` | All declared service dependencies are loaded and compatible |

Omitting both members of a pair means either state. Multiple mode tokens mean
any named mode. Contradictory tokens reject the manifest. The host derives a
disabled reason from the first unmet condition in the order above. It checks
the conditions again at dispatch against the current document identity,
revision and operation state; menu visibility is not authorization.

`shortcut=` accepts one normalized terminal-independent chord. Built-in
bindings always win. Two enabled plugin suggestions for the same chord remain
unbound and produce a conflict diagnostic. A user binding is a separate,
explicit setting keyed by the full command ID; it can replace another plugin
binding but cannot silently replace a built-in binding. The command index is
the keyboard fallback on terminals and browsers that reserve the chord.

`view=` has a local ID, the local command that opens or focuses it, a printable
name and one host-rendered type: `list`, `structure`, or `map`, or `pixels`
with `contributes=pixels@1` of ADR 0015. The opening
command must take no protected edit effect merely by opening the view. A plugin
can declare at most four resident views. Existing modal report rows remain the
task-specific form/result and navigable-list model; this declaration is only
for a true nonmodal companion to the editor.

`subscribe=` names the view and any of `cursor`, `selection`, `revision`,
`mode`, `focus`, and `size`. The host always supplies one initial snapshot and
document-close/unload lifecycle events, whether or not those names appear.
Pointer motion is not a subscription. Pointer selection and view actions are
host interactions and become a single action event.

## Command dispatch and ABI 2

The shared registry combines built-in and contributed command metadata but
does not convert a plugin command into a built-in `Command` enum variant. A
contributed dispatch contains the full command ID, plugin generation, module
hash, document identity, document revision and normalized argument values. The
frontend asks for values using the existing argument widgets and then hands the
same checked dispatch to the plugin runner. Menu, command-index, assigned-key
and automation routes therefore execute one handler.

ABI 2 retains ABI 1 memory, input, report and bounded host services. It adds a
read-only invocation/context interface:

| Import or export | Meaning |
| --- | --- |
| `hiewbie.invocation(to, len) -> i32` | Copies the full command or view ID, or returns its required UTF-8 length |
| `hiewbie.context(kind) -> i64` | Reads the current snapshot field: sequence, revision, cursor, document selection bounds, mode, focus, view size, resident row/column or action key |
| `hiewbie_update(events) -> i32` | Optional export that updates a resident view and returns a complete replacement report |

The exact numeric context and event constants live in the public SDK and have
an independent conformance test. A single-command ABI 1 module cannot import
these functions and receives the same input and arguments as its version 2 F11
run. An ABI 2 module sees the same invocation ID during analysis, view actions
and updates. Existing `hiewbie_event` remains the action route for modal result
views; resident views use `hiewbie_update` so an update cannot be mistaken for
a user key. During an `EVENT_ACTION` update, the context exposes the selected
resident row and column plus the printable byte or host action code. Outside
that update the action field is -1. The host clears it before any later context
update.

## Resident view model

The host renders bounded report rows, row parts, checked ranges and styles from
ADR 0008. `list` is a scrollable set of rows, `structure` additionally preserves
expanded row identities, and `map` preserves the selected row/part while using
the current view geometry. Text remains selectable and copyable. The guest does
not receive a terminal cell buffer, DOM node, arbitrary canvas or pointer.

The smallest native layout is a focusable companion region beside or below the
main byte view. At 80x25 it becomes a full-area companion page with a visible
focus/return hint; a command switches between the byte page and the companion
without closing either. Wider layouts may show both. The browser uses the same
logical regions and focus commands. The host, not the guest, owns clipping,
scroll bars, keyboard/pointer hit testing, range navigation and focus transfer.
Escape first returns focus to the byte view; a second close command closes the
companion. A view can always be closed even if its guest is trapped or failed.

Stable row IDs in ABI 2 reports preserve selection, expansion and scroll
anchors. When an ID disappears, the host selects the nearest surviving row.
Filters and zoom values are guest state inside the view instance. Persisted
settings remain the existing 64 KiB private store and commit only after a
successful invocation; runtime memory is never silently persisted.

## Context snapshots, ordering and stale work

Each open document has a monotonically increasing context sequence. One
immutable snapshot contains document identity, logical revision, cursor,
completed selection, mode, effective access, recognized format, focus and view
geometry. Pending editor bytes are part of reads for that revision.

The host sends the initial snapshot before activation. It preserves revision
events in order. Consecutive cursor, selection, mode, focus and size changes may
be coalesced to the newest snapshot while one update is running. An update gets
an event bitset describing all coalesced changes. An action event is never
coalesced with another action. Navigation caused by a view action updates the
main editor first and produces the ordinary later context event.

Every run has a plugin generation, document identity, context sequence and
revision token. A newer update supersedes older non-action work. A late result
cannot replace a newer view, navigate another document, apply an old edit,
recreate a closed view or commit settings. Protected effects still use existing
grants and revision-bound review; subscriptions do not expand permissions or
prompt on every update. Long updates retain progress and cancellation. Failure
leaves the last valid view visible with a stopped diagnostic; reopen starts a
fresh instance.

## Ownership and lifecycle

Resources have explicit scopes:

| Scope | Examples | Released when |
| --- | --- | --- |
| invocation | arguments, report, edit proposal | invocation completes or is canceled |
| view | instance memory, rows, filter, jobs | view closes or plugin reloads/unloads |
| document | subscriptions, marks, names, view bindings | document closes or plugin unloads |
| plugin | declarations, diagnostics, private settings | plugin unloads; settings remain until explicitly removed |

Installed native manifests are discovered and validated before the first
document command catalog is shown. Load registers contributions atomically.
Reload builds and validates a new generation, cancels old jobs, closes old view
instances, swaps declarations, and only then removes the old generation.
Failure leaves the old generation working and reports the new diagnostic.
Unload first removes commands from dispatch, then cancels jobs, closes views,
removes document-scoped owned UI state and releases services. A dependency loss
disables consumers with a reason; it does not call stale code. Reappearing
compatible dependencies reenables them without duplicating registrations.

Closing F11 or a modal result does not stop a resident view. Closing a document
does. Reopening a view creates new runtime state and may read persisted private
settings explicitly. Neither settings nor a previously accepted grant imply
that a new document is the old document.

## Compatibility, diagnostics and rollout

- Version 1 and 2 manifests parse exactly as before. Their installed command is
  still the existing explicit invocation and their modal result behavior is
  unchanged.
- Version 3 is rejected before module loading when declarations are malformed,
  unsupported by the frontend, or require ABI 2 from an ABI 1 module. The
  diagnostic names the declaration, required manifest/ABI version and surface.
- Native-only services such as programs and modification-time effects keep
  their current implementation. Browser commands remain visible but disabled
  with the existing availability reason when that protected effect is required.
- F8 format dispatch, owned marks/Names, follow-cursor, outputs, services,
  storage and reviewed edit/resize proposals remain available. Follow-cursor is
  migrated onto the context snapshot scheduler; it does not by itself prove a
  resident stateful view.

The first acceptance slices were:

1. `block-sum` and `copy-as-c` as selection-aware one-shot commands, proving
   task-specific result actions and the empty-result behavior from #498.
2. `byte-map` (then `entropy-map`) as a resident map that updates while the
   user continues navigation and editing.
3. `same-bytes` as a discoverable enable/disable document-scoped resident
   tool, including cursor/revision updates and cleanup.
4. `command-menu` with a genuinely contributed command reached through the
   shared catalog/menu/binding dispatch.

Those slices validated the contract but did not by themselves close #503.
Final acceptance also required migration, documentation, fresh native
recordings, and automated inventory evidence for every example named by that
issue.

The implementation proves all four initial slices in native and browser
regressions. ABI 2 supplies invocation and context imports plus
bounded replacement updates. `byte-map`, `entropy-map`, and `same-bytes`
exercise map, size, cursor and revision subscriptions without plugin-specific
frontend branches. `command-menu` contributes
`extension.command-menu.open` through the same shared command index and then
uses the existing checked row-command dispatch. The `hex-to-bytes`,
`int3-to-nop`, and `pe-checksum` migrations additionally prove the shared
command route for resize, same-length edits, an argument form, read-only
inspection, review, undo, and explicit save. A plain Escape also preserves its
close action when it cancels an unfocused resident redraw (#538); Ctrl+C
remains cancellation only. `dwords-in-range`, `int3-runs`, and `pattern-list`
add ordinary analysis commands with no argument, two numeric arguments, and a
bounded file argument while retaining findings, marks, navigation, remembered
values, and validation. A contributed command's top-level form and results
close directly to the editor; only a run opened through F11 returns to the
legacy Extensions catalog (#549). `mz-header`, `pe-time`, `png-chunks`,
`section-entropy`, and `zip-entries` then put structured views, private state,
protected row actions, format readers, image metadata, paging, and long-running
analysis behind the same ordinary command route while retaining F8 recognition
where declared. `base64-text`, `file-diff`, `file-type`, `known-file`,
`library-symbols`, `names-to-header`, and `nm-names` complete the one-shot
migrations; `base64-decoder` deliberately remains a service reached through its
consumer. Browser `main` and `context` placements now reach the Tools and
byte/instruction menus instead of being parsed-only metadata. `command-menu`
additionally proves one suggested shortcut and the duplicate-suggestion
diagnostic without bypassing the shared dispatch. The machine-readable
25-example inventory, regenerated native recording sets, and native and browser
frontend checks complete the acceptance evidence for #503. The Linux x86_64
recordings are workflow evidence, not complete release-platform qualification
or original HEM compatibility.
