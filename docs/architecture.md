# Architecture and implementation plan

The portable core provides editing, bounded format readers, instruction
decoders and shared analysis commands for the native editor, browser and
headless commands. The [compatibility ledger](compatibility-status.md)
records implementation limits. The [test report](evidence/requirement-replay.md)
and [candidate results](build-and-release.md#release-candidates) identify
the revisions and environments exercised.

## 1. Design objective

Deliver the compact HIEW terminal workflow with a portable Rust implementation.
The first useful milestone is a real editor with predictable file semantics;
later milestones add executable analysis, textual instruction patches, advanced
compatibility, and the complete release matrix. macOS is a primary environment,
not a Wine packaging target.

The behavior contract is in [compatibility.md](compatibility.md). Host and release
requirements are in [build-and-release.md](build-and-release.md).

## 2. Shared command and document model

All input paths must use the same application commands. Keybindings, menus,
macros, a headless test driver, and a future browser terminal must not each
implement their own edit semantics.

```mermaid
flowchart TD
    Terminal["Native terminal"] --> Commands["Commands and application state"]
    Browser["Browser terminal"] --> Commands
    Tests["Scenario driver"] --> Commands
    Commands --> Document["Document and edit transactions"]
    Commands --> Analysis["Formats and instruction analysis"]
    Analysis --> Document
    Document --> Storage["Native or browser byte storage"]
```

Suggested boundaries, to become modules or crates when justified:

| Boundary | Responsibility | Must not depend on |
| --- | --- | --- |
| Document | Logical bytes, selections, patches, undo, versions | TUI widgets or browser DOM |
| Storage | Bounded reads, persistence, file identity, capabilities | Executable parsing |
| Formats | Checked metadata and address mappings | Frontend state |
| Instructions | Decode, text assembly, branch/reference analysis | Host instruction set |
| Application | Commands, modes, history, transactions, effects | A specific terminal library |
| Native terminal | Input normalization, rendering, lifecycle | Direct mutation of file bytes |
| Browser adapter | Terminal rendering and local file import/export | Native filesystem assumptions |
| xtask | Check, build, package, release verification | A particular interactive shell |

Prefer a small initial workspace with a core library, a terminal application,
and `xtask`. Add separate backends or frontend crates as actual dependency and
platform boundaries appear. Do not create empty crates merely to match this table.

Current boundaries are `crates/hiewbie-core` (document, addresses, formats,
instructions, commands and search), `crates/hiewbie` (native storage, CLI,
Ratatui frontend), `crates/hiewbie-web` and `web/` (browser worker adapter and
terminal), and `xtask` (checks and target builds).
`fuzz/replay` is a development-only portable testing boundary:
stable tests, coverage-guided fuzz targets and the isolated WASM export adapter
share its invariant handlers and generated seeds. The application does not
depend on these harnesses or libFuzzer.
Selected engines are pure Rust and enter only the portable core.
Native macro recording and playback use the same command graph. Portable
extension manifests resolve a bounded, host-defined operation to a shared command.
Each current command declares its stable ID, argument types, and execution
boundary in one portable catalog. The terminal index reads that metadata.
Version 3 analysis manifests add namespaced plugin commands to that catalog.
The shared registry validates their declarations and applicability; native and
browser frontends resolve the full ID again at dispatch before entering the
existing bounded analysis runner. ABI 1 permits one command covering all
manifest arguments and no resident view. ABI 2 adds command-specific argument
subsets, multiple entry points, the full invocation identity, immutable editor
and view context, subscribed replacement
updates and host-owned resident navigation. Native and browser frontends use
the same scheduler and report rows while owning their terminal regions or DOM
panels respectively. The 25-example inventory and its native recordings bind
the delivered command/view roles to the migrated manifests under
[ADR 0013](adr/0013-integrated-plugin-workflows.md).
The headless runner validates named requests and dispatches the same commands.
It accepts editor operations and keeps frontend effects such as saving out of
the replay path.
[ADR 0012](adr/0012-windows-hem-helper.md) records the shipped state for
original Windows HEM DLLs: the Windows x64 build hosts them in a separate
32-bit helper process, so their native code never runs in the editor process,
and the editor reviews their gateway writes as one transaction. The
[extension boundary](adr/0007-extension-boundary.md) records the earlier defer
decision. [ADR 0011](adr/0011-portable-hem-runtime.md) accepts a restricted
pure-Rust interpreter direction for other hosts. The isolated
`hiewbie-hem-portable` crate owns the selected retrowin32 fork dependency and
builds the child host carried by the macOS arm64 and x86_64 packages. It can
load, register, and invoke the generated PE32 fixture and user-supplied
original modules without placing the interpreter in the editor process. The
runtime admission policy is independent of artifact identity: every validated
PE32 x86 HEM image gets the same bounded HEM bridge, compiler-runtime Win32
shims, resource ceilings, and host-authority denials. Thirty-seven exact
public inventory identities separately carry qualification evidence. A SHA-256 match
can therefore say **Qualified**, while any other validated image says **Best
effort** and makes no parity or support claim; neither status changes what the
guest may do.
`hiewbie-hem` owns one checked packet-to-request gateway used by both the native
Windows helper and the interpreter. The normal editor does not depend on the
portable crate or retrowin32. PE32 guest addresses, callbacks, Win32 handles,
private document views, and review tickets stay outside the portable plugin
ABI. The current restricted interpreter translates checked service packets to
owned requests and copies owned replies back to guest memory. Its generated
fixture coverage includes six services, a callback-backed Menu that crosses the
Rust/guest boundary, repeated invocation, explicit unload, and a clean
successor instance. The generic policy covers checked document reads and
proposed writes plus bounded editor-owned dialogs, names, comments, colors and
HEM-to-HEM calls. It exposes the safe union of compiler-runtime shims needed by
the qualified artifacts and the generated fixture, but not arbitrary file,
network, process, device, console, GUI, unknown shim, or dynamic-dependency
authority. For a portable invocation the editor can grant a bounded copy of
the current logical document under the exact `GetData` path. The restricted
`WriteConsoleInputA` shim queues at most 256 ASCII key records in the child;
successful invocations return those records as owned protocol data for the
editor to deliver after its dialog closes. It has no direct host-console
access. Finite guest sleeps use a virtual clock, and a bounded guest-thread
pass allows delayed key writes to finish.
The copy includes
pending edits, is limited to 4 MiB, and never opens the host path. A read-only
editor grants only reads. Otherwise, a legacy module may write or truncate its
private copy; completed changes return as one revision-bound edit for review
and undo. Paths outside the grant remain denied host operations. The
portable Win32 `SetFileTime` service can also change the granted document's
modification time. The editor applies that metadata change only after a
successful invocation and a fresh file-identity and revision check; a canceled
call, a read-only grant, and other metadata fields cannot change the host file.
The change is reported separately from proposed byte edits.
`hiewbie-hem-portable-host` binary keeps the interpreter and module globals in
one child process and uses the native helper's owned request/reply wire
protocol. On macOS, normal F11 and `--run-hem` startup select the helper next
to the editor. The terminal starts registration without waiting for it, polls
the typed load events in bounded steps, and keeps a progress dialog responsive.
Canceling that dialog ends and waits for the child before returning to the
catalog, so a late load event cannot publish state. Ending that process
discards guest memory and module state. A primary module and its HEM-to-HEM
peers remain in the same guest instance until the run ends. Deterministic CI
traces record which HEM and Win32 operations each qualified scenario reaches;
they detect evidence drift after an engine change but never deny a safe call in
a user's run. Services outside the generic policy are rejected before dispatch.
External PE structure is validated
before mapping, and the known fibers API-set alias resolves internally rather
than through an external file. A failed guest call retires its instance without
running more guest code, and a new instance starts from clean machine and
gateway state. Requested
document reads and writes share a cumulative 256 MiB ceiling; exceeding it stops
before the exchange can publish bytes and retires the instance. HEM gateway
calls have an independent count ceiling and depth one; excess or recursive calls
stop before packet decoding. A runtime-wide 64 MiB work budget charges every
byte touched by x86 string instructions, including each `REP` iteration and
every guest thread, before the next byte is read or written. File reads and
metadata outside the selected module
are denied as dynamic dependencies. Guest heap exhaustion, oversized requests,
and invalid or duplicate frees return failure values without panicking; failed
reallocation preserves the source block. Process supervision, notices, and the
visible target matrix are part of the restricted runtime delivered by #516.
Editor transactions and remaining frontends stay under #517; #609 owns broader
per-module target evidence.

Native and browser Hex searches parse the same byte and nibble masks in the
core. Literal queries use the existing KMP matcher. Masked queries use a
Shift-And bit vector, which retains overlapping prefixes across reads in both
directions. At the 4,096-byte pattern limit, the matching table takes 128 KiB.
A step does at most 65,536 word updates and yields after at most 1,024 input
bytes at that width. The same document generation, range, and repeat rules
apply to both matchers.

The Text adapters encode one character using the active source profile and
check the cursor against a bounded byte window. The shared
`edit.write-character` command carries the encoded bytes and the replacement
length. The document stages one overwrite or piece-table change per character.
The browser pins the resolved encoding for the edit transaction. Its character
dialog also binds the input to the current document revision and rejects a
ticket invalidated by navigation or a session change. Native macro replay
uses the recorded byte payload.

## 3. Document and storage contracts

- Use `u64`-based checked offset/length types. Convert to `usize` only for a
  bounded buffer that has already passed size checks.
- Distinguish file offset, RVA, virtual address, and slice-relative offset.
  Translation returns a result that can represent unmapped or ambiguous ranges.
- The shared Goto handler resolves a single-dot PE expression as a full VA
  or a checked RVA. A double dot requests a current-section offset below
  the logical header's `SectionAlignment`. That route checks the current
  backed section and rejects ambiguous mappings in either direction.
- The interactive Goto prompt inverts the active display-base displacement for
  unsigned input and validates the resulting physical offset. Relative and
  explicit mapped expressions use the shared address handlers.
- Expose bounded random access through a storage abstraction. A file does not
  need to fit in memory or the host address space.
- Keep pending changes separate from persisted bytes. Text, hex, disassembly,
  structure views, and search all read the same logical document version.
- Use a bounded piece layout and sparse overwrites for insert, delete, and
  truncate without cloning the source. Marked-block fills use repeating
  pattern pieces that retain original byte provenance. A cancellable check
  reads the captured range and generation in bounded chunks before publishing
  one edit. See the [storage ADR](adr/0001-document-storage.md) for the retained
  provenance, invalidation policy, and current resource limits.
- Native regular files can keep pending overwrites beyond the 1 MiB memory
  bound in a private, integrity-checked store. A segment view maps a logical
  span to part of an immutable record. The piece layout and the ordered
  views change together on insert, delete, copy, move, fill or import.
  Undo and Redo check the referenced records before changing the transaction.
  A Ctrl+F3 run remains one command, as does each reviewed batch of writes.
  If both copies fail, a [reviewed save](adr/0017-pending-edit-spill.md#saving-the-intact-edits)
  keeps the underlying layout bytes only in the approved logical ranges.
  The read-only review leaves the pending transaction available for retry.
  Only an explicit save can change the original file
  ([ADR 0017](adr/0017-pending-edit-spill.md)).
- The native editor can [journal unsaved edits](adr/0017-pending-edit-spill.md#pre-save-journal)
  as soon as a changed document is on the screen. The core encodes the piece layout
  and both overwrite tiers. The native adapter owns the private directory,
  open-file revision, lock and atomic publication. Accepting a draft creates
  one undoable Hex edit. The command that writes the original is still F9.
  The terminal requires a visible question and fresh input for a draft
  decision or a partial save. A previous frame cannot authorize either.
- With [`save_edit_undo`](settings.md#saveeditundo) the native editor keeps two
  values of each byte that a save changes: the one before the last such save, and the
  first one. The core maps these bytes through the
  piece layout. The native adapter stores them before the save, for the file before
  it and the file after it, and uses them only for a file that still has the saved
  bytes.
- Define snapshots and generation IDs so background results cannot overwrite
  newer edits. Invalidate relevant analysis when bytes or mappings change.
- Long searches and analysis are cancellable, report progress, and have explicit
  memory/work limits. First display must not wait for whole-file analysis.
- An editor block holds a file anchor and a tracked or fixed endpoint. Both
  marked bytes belong to the range. The selection needs constant storage and
  is independent of analysis profiles and document generations. Block search
  captures the fixed range when the user confirms the query. A replacement
  takes effect when the editor fixes both endpoints of a different range.
  It restarts the Block repeat from the corresponding directional boundary.
  Clearing the selection or moving a tracking endpoint leaves repeat alone.
- The editor owns the search request and resume point. A pending scan reads a
  single document generation in bounded steps. A completed scan updates the
  resume point. On Esc, the core retains an interrupted byte or mask request
  and its origin for repeat. Canceling a repeat keeps its prior resume point.
  An internal discard or failed read keeps the earlier request.
  Frontends encode text entry and display progress. The core owns
  any immutable byte case map alongside the encoded query. Applying a
  case map to the pattern and each read preserves raw match offsets.
  Instruction search caps logical reads and decoder work per step. It
  resumes a partial instruction read, the next part of a candidate sequence,
  or x86 reverse look-behind with one instruction-sized buffer.
- String collection carries partial Unicode code units and the current run
  across bounded reads. A result records the full source span and a bounded
  preview. The editor holds one result page and a bounded set of preceding
  checkpoints for replay. Result actions revalidate the logical generation,
  image scope when applicable, and the backing source before navigating.
- The editor holds one signed display displacement per open document separately
  from its raw decoder base and executable mappings. The Base prompt resolves
  its current-position form against the physical file offset. Rendering uses
  that displacement when Base is active. Navigation, instruction decoding,
  and the document generation use unchanged coordinates.
- The editor holds eight screen bookmarks per view independently of the search
  resume point and navigation histories. Goto, byte search, and executable
  target commands retain up to 256 origins. Each origin captures the cursor,
  view, interpretation, and logical viewport supplied by the adapter. Failed and
  canceled operations add no entry. Successful jumps only retain an origin
  when they change the view position or interpretation. Startup positions set
  the initial view without an origin. General returns use the current Base
  and Global address display. Return rejects origins
  from earlier document generations. Save, file replacement, and member
  selection prevent return to a stale image. The adapter reapplies the saved
  viewport to the current terminal dimensions. Code branches and the reference
  hit cycle retain their own history and the dedicated `0` binding. Explicit
  decoder or raw mapping changes discard branch, operand, and F6 reference
  origins from both return paths. Ordinary Goto and search origins stay
  available. Returning to a reference-list query uses the new interpretation.
  A mode exchange performed by a branch keeps its origin available for return.
- External modification, truncation, replacement, and loss of permissions must
  be handled explicitly. A naive file-wide mapping can fault when another
  process truncates the file; choose paging or a controlled mapping strategy.

## 4. Persistence and editing

Specify transaction behavior before implementing UI shortcuts. The compatibility
contract distinguishes entering edit mode, committing an edit, saving, discarding
an active edit, and undoing a previous command. Hex insert mode is explicit.
Truncation and fixed-block deletion stage one reversible edit after confirmation.
F9 persists the logical document, including pending changes in length. A
verified native replacement carries the current visit's opening modification
time. View Escape can restore it through the verified saved handle before
closing. View F10 and file switches leave the saved time in place.
Block copy and move snapshot the source by sharing its pieces and capturing
its sparse overwrites. A move groups its placement and removal into one
logical edit. See the [storage ADR](adr/0001-document-storage.md#block-transfers)
for overlap, provenance, and memory bounds.

For ordinary files, provide a persistence strategy that detects conflicting
external changes, handles partial writes and disk-full failures, and preserves
intended metadata. F9 replaces a file atomically, and writes a small fixed-length
edit [into a large file](adr/0001-document-storage.md#in-place-saves-of-large-files)
with a synced record of the old and the new bytes.
No successful-save indication may precede completion of the promised write.
Logical edit transactions can be atomic even when a storage backend cannot make
persistence atomic. In-place file or device writes may partially succeed: report
written and uncertain ranges, preserve recovery information, and reconcile the
actual backing data before retrying. Do not promise rollback that the backend
cannot provide.

The device storage boundary accepts a handle with fixed media geometry and
explicit read-only, exclusive-write, or advisory-write access. It adapts arbitrary document
reads to the transfer alignment and stages only fixed-position overwrites.
Before committing, it reads each touched transfer unit and keeps the original
and intended bytes. It checks them again before the first write. The edit
overlay is limited to 1 MiB and the touched transfer units to 8 MiB total.

Cancellation ends immediately before the first in-place write. The transaction
records acknowledged ranges, the uncertain part of a failed transfer, and
whether the device flush succeeded. It verifies all intended bytes after
flushing. On retry it rechecks the same medium and compares the entire
touched spans to the two retained images before issuing any new writes.
An unexpected byte, including one outside the patch but inside a touched
transfer unit, prevents the retry.

On Linux, open a device from the Devices list in Files (Alt+F3), type its
path in Open Device (F3 in the list), or pass one explicit block-device path
with `--device`. The list opens read-only. The prompt shows geometry and
access before adoption.
`--device-write` or the prompt's F3 requests exclusive editing. The same
open device handle is used for preview, edits, verification, and
reconciliation. F9 and Y confirm an in-place write. If a partial write occurs,
the editor shows acknowledged and uncertain ranges and keeps the originating
session available for reconciliation. A device path stays out of regular-file
history, and device bytes do not use ordinary-file replacement or checkpoint
recovery.

On Windows, the same prompt accepts an explicit physical drive, drive-letter
volume, or volume GUID path. Unbuffered transfers use sector-aligned offsets,
lengths, and buffer addresses. Device writes require identified fixed media.
Physical writes require an offline disk opened without sharing. Logical
writes require a volume lock that stays with the open handle. Opening a
device never changes its online status or dismounts a mounted volume.
The [Windows device fixture](../scripts/windows_device_fixture.ps1) runs inside
the native ConPTY replay with generated fixed VHD images and checks an offline
physical disk and a locked logical volume. It checks cancel, a busy volume,
exact overwrite, and reopen through the same device picker.

On macOS, the adapter accepts explicit BSD block and raw disk nodes.
It reads sector sizes and media length through disk ioctls and reports virtual
media as logical. Writable opening requests Darwin's exclusive storage access
with `O_EXLOCK`. Transfer offsets and lengths follow the logical sector
size. Buffered writes sync the block handle before the adapter asks the disk
driver to flush its cache. A failed claim or flush is reported without
silently switching the selected device.

On FreeBSD, select a canonical character-device path in the disk-backed GEOM
topology. Whole-disk providers are physical targets. Memory disks, partitions,
and layered providers are logical targets. The adapter reports the logical
sector size and reports the physical sector size as unknown. Write access is
limited to DISK, MD, and PART. The prompt reports the advisory claim because
the kernel's raw GEOM device open does not enforce `O_EXCL`. Hiewbie holds a
devfs advisory lock and checks GEOM access counts at open and immediately
before the first write. It refuses to write when the GEOM sharing checks are
disabled. Other raw users can ignore the advisory lock, so the operator must
keep the provider inactive throughout the edit. The original handle supplies
sector-aligned I/O, identity and geometry checks, and `DIOCGFLUSH`. A changed
provider or a failed flush uses the same error and recovery paths as other
native devices.

A scoped worker checks the native save path and reads metadata. Before it
creates a private stage, an unreadable FreeBSD system namespace or Windows
audit policy returns a [metadata decision](adr/0001-document-storage.md#hidden-metadata-and-separate-output)
to the terminal. The user can cancel, save a copy or authorize a fresh
check for the same risk and document revision. The terminal accepts
cancellation while the checks run.
An F9 save to the original path holds the last editor frame and defers progress
feedback for 300 ms across all save phases. After the delay, progress
temporarily replaces the function-key bar. At the same terminal size, the
saved frame keeps the document rows and header visible.
Native save then records and syncs the pending edit ranges in a private
checkpoint. A scoped worker flushes it while the terminal handles resize and
cancellation. A cancellation request stops full-image staging after a pending
filesystem call returns. A scoped worker stages the selected document revision
in bounded chunks. Resize and cancellation remain available while a chunk is
being read or written. A scoped worker syncs the staged bytes and upgrades the
checkpoint to a complete recovery record before applying and flushing metadata
and rechecking identities. The terminal processes resize and cancellation
during these checks. The worker claims publication before exchange or reservation.
Without exchange, it moves the prior entry into a reserved directory, verifies
it and publishes by hard link into the vacant path. The path can briefly be
absent. Restoration also refuses to replace an occupied path. From the start
of publication, the terminal consumes late
cancellation keys and defers ordinary keyboard commands until successful
adoption. It can report publication while final verification is still running.
Linux and macOS snapshot bounded, visible extended attributes from the original
handle. FreeBSD snapshots attributes in the user namespace. Windows snapshots
named data streams and writes them via the staging handle. The adapter verifies
the staged metadata and revalidates the original before replacement. The Linux
snapshot includes POSIX access ACLs. macOS extended ACLs, FreeBSD POSIX.1e
and NFSv4 access ACLs, and Windows DACLs have separate descriptor-based
snapshots. On those hosts, the staged file, recovery record, and recovery copy
restrict inherited access before writing data. Windows applies the source
DACL during publication and restores private staging access on refusal.
On restart, the adapter reconciles that record with the actual file identities
and verifies staged or committed bytes before offering a recovery copy.
See the [storage ADR](adr/0001-document-storage.md#save-sequence-and-commit-point)
for sparse-file allocation and explicit dense fallback.

A recovery copy uses the same logical piece and overlay reader with a separately
verified reader for the original source object. The native adapter may proceed
after a path conflict when that object's fingerprint still matches. It publishes
only to a new path and leaves the document revision and transaction intact.
See the [storage ADR](adr/0001-document-storage.md#recovery-copy) for the
verification and reconciliation limits.

A block export carries its file range to a platform adapter as a read effect.
The native prompt captures an optional XLT output map. The adapter applies it
only to chunks read from the selected logical range, preserving their length.
It stages those bytes and any preserved destination bytes in a sibling
temporary file and commits after explicit acceptance and revalidation.
The terminal uses the same scoped finalization and input handling for block
and patch exports as for native save. It continues to accept cancellation
until the worker claims publication. Only the captured document revision can
be published.
Check the [storage ADR](adr/0001-document-storage.md#block-export)
for destination collision and cancellation behavior.

Native block import follows the existing piece layout and composite history.
The native adapter captures the source identity, stages the reviewed range
in bounded chunks on a scoped worker, and hands an immutable snapshot to the
shared editor. A worker opens, stages, and verifies the input. Canceling before
apply drops the snapshot and releases its disk reservation. The editor validates
the captured document identity and revision before publishing one splice.
Screen export checks the output path on a worker and uses the same cancellation
boundary as other native exports.
The snapshot stays available to logical reads, undo/redo, and F9 save
through a shared backing object. See the [storage ADR](adr/0001-document-storage.md#block-import).

Text assembly is a document operation with an explicit architecture, mode,
endianness, current virtual address, and allowed patch span. Preview resulting
bytes and instruction length. Report how many bytes after the current
instruction a longer one overwrites, so that a frontend can ask first. Padding
is an explicit operation. Encoding failure
must leave bytes, undo history, and dirty state unchanged.

Pending-patch review uses the portable `PatchPlan`, which pins document identity
and generation while retaining bounded source/target splice metadata. The
planner selects monotonic unchanged anchors from the source-piece layout;
sparse overwrites and structural changes become ordered replacement ranges.
`PatchEncoder` hashes and serializes the plan in bounded steps through an
arbitrary writer. Native `PatchExport` adds temporary-file staging, source and
destination identity checks, explicit replacement confirmation and publication.
Neither review nor export changes the source transaction. The versioned
[patch format](patch-format.md) defines original-byte preconditions and exact
coordinates; the independent Python verifier reproduces into a new output.

The editor core prepares a single reviewed encoding in the current Code edit
session. The default span is one decoded instruction before viewport grouping,
or the encoding when that is longer. The caller may explicitly widen it to a
contiguous file-backed span within the document overwrite limit. Short encodings preserve the remaining bytes.
Explicit NOP padding uses single-byte x86 NOPs or aligned four-byte A64 NOPs.
Before one atomic overwrite, the core rechecks the session, cursor, profile,
generation, mapping, and original bytes in the reviewed span. The native
[Decode assembler](commands.md#decode-assembler) owns its presentation and key
bindings. The browser holds the reviewed patch in its worker and applies it
only when the confirmation identifies the current preview.

A fixed-width integer edit identifies its file offset, byte width, byte order,
and value bits. Reading a field requires its full span to fit. The native bit
and value editors keep draft input in the dialog until confirmation. A
confirmed edit uses the shared document overwrite path for range validation,
source reads, a single undo entry, and generation changes. There is no
interpretation-dependent expansion of the byte range.

An arbitrary byte patch must not silently rebuild sections, move instructions,
repair checksums, alter signatures, or rewrite relocations. The [explicit PE
checksum preview](commands.md#pe-checksum-repair) reads the current logical
document in 64 KiB steps and builds a revision-bound four-byte proposal. Apply
validates that revision and the stored field before staging one overwrite.
Signature impact uses the persisted source and patch ranges so overwriting the
signature metadata cannot suppress its own warning.
The browser holds the same proposal behind a request ticket, advances the scan
in bounded worker steps, and exposes cancellation, stale rejection, and one
atomic apply without reading the whole local `File` on the main thread.

The portable editor owns revision-local annotations and optional bookmark
snapshots. The [native sidecar](annotations.md) binds them to the opened
file object and its full SHA-256. The adapter verifies the revision and
publishes metadata separately from binary F9. At successful binary adoption
the core uses surviving source-piece provenance to rebase physical anchors
and retain unresolved records for review. A virtual-only name or comment
has no physical offset to rebase. It is active only in its selected member
while its address identifies one declared zero-fill range. The [sidecar
contract](annotations.md#sidecar-contract) preserves that distinction.

### Reviewed replacement

Native replacement builds a per-file plan from a complete file-set search
with the reviewed source identity and original bytes. The preview has no
file side effects. Publication checks every included original range, stages
edits in descending offset order, and saves through the ordinary SaveJob.
The editor creates a private copy of the original bytes before replacement.
Each file has its own commit point and recovery state. A retry in the same
session skips completed publications and revalidates the remaining targets.

The browser uses the same search and document transactions without pretending
to have native path or replacement capabilities. The user first reviews an
explicit subset of the open local `File` sessions and the query. The main
thread assigns one ticket, then advances the isolated workers sequentially in
bounded shared-matcher steps with a finite retained-hit limit. A result carries
its worker identity, document generation, 64-bit file offset, and exact original
bytes. Navigation and replacement revalidate all four values. Returning from a
hit reactivates the original worker and its pending transaction.

Reviewed browser replacements are grouped per worker and applied as one shared
batch edit per file. Overlap, stale bytes, or a read failure rejects that file
before mutation; other files keep explicit independent outcomes. One Undo/Redo
therefore covers one reviewed file plan, and a ticket cannot be applied twice.
The adapter materializes a separate patched `Blob` for each successful file.
It does not overwrite or replace the browser-selected `File`, and closing or
canceling the result panel never implies publication.

## 5. Format and instruction backends

Every backend exposes capabilities; a decoder must not imply a corresponding
text assembler, symbol resolver, or reference analyzer. Format detection must
also be independent of instruction selection, with a manual override for raw
data and incorrectly labeled binaries.

Prefer owned, validated metadata or narrowly scoped borrows over references into
mutable file mappings. Malformed counts, overlapping regions, zero-fill sections,
truncated strings, unsupported relocations, and huge symbol tables must produce
bounded, actionable results while leaving raw access available.

Cache keys include document generation, instruction architecture, mode,
endianness, base address, and selected Mach-O slice. Changing any of these must
not leave stale addresses or decoded instructions visible.

Selected terminal stack and remaining dependency candidates:

| Area | Candidate | Decision to resolve |
| --- | --- | --- |
| Terminal | Ratatui 0.30.2, Ratatui Crossterm backend 0.1.2, and vendored Crossterm 0.29.0 | The [input ADR](adr/0002-terminal-input.md) records enhanced and legacy input, ConPTY replays, and the remaining terminal-application matrix. The [dependency ledger](dependencies.md) records the source revisions. |
| x86 | iced-x86 1.23.0 selected | Bounded 16/32/64 decoder; text assembly and exhaustive extension coverage remain separate |
| ARM families | yaxpeax-arm 0.5.0 / yaxpeax-arch 0.3.4 selected | Strict ARM/Thumb/AArch64 decoding; revision, extension, endian and IT-state gaps remain explicit |
| Executable parsing | Focused bounded readers selected | PE/ELF/Mach-O/TE/DOS/NE/NetWare headers and mappings with bounded structure records; remaining directories, loader metadata and legacy families stay explicit |
| Text assembly | In-tree bounded parsers, iced-x86 1.23.0 x86 encoder, and in-tree ARM, Thumb and AArch64 encoders | [ADR 0006](adr/0006-text-assembler-selection.md), [x86 core](x86-text-assembly.md), [ARM and Thumb core](arm-text-assembly.md), [AArch64 core](aarch64-text-assembly.md), and [Decode patch workflow](commands.md#decode-assembler) |

The portable [capability registry](capabilities.md) reports the compiled backend
set through one versioned schema. Native `--capabilities`, headless callers and
build tooling share it; a future browser adapter can query the same API.
Available, limited and unavailable entries remain distinct from build inspection
or runtime evidence. Optional backend registration must preserve unavailable
entries, reject conflicting claims and leave raw-byte operations usable.

Keystone has GPLv2 terms and a FOSS exception; do not call it an MIT dependency.
The exception and distribution obligations must be evaluated before choosing it.
The `object` crate documents a trusted-input scope; using it does not remove the
need to assess arbitrary-input behavior. See the source links in
[references-and-reuse.md](references-and-reuse.md).

Symbol inspection is a separate on-demand layer over the same `Document` and
selected `Executable`. It owns its metadata, validates complete table/string
spans, and has independent cumulative read, entry, name and retained-text limits.
Its cache keys are document generation and selected image; decoder overrides do
not reparse format tables. Failure retains raw bytes and usable header mappings.
The model distinguishes virtual definitions, section-relative file targets,
import pointer slots, unresolved names and exact source records. Relocatable
ARM and Thumb function targets carry an instruction mode and a checked file
offset. Following one can change automatic Decode mode without applying a
relocation. An aligned Thumb definition can anchor IT context. Frontends use
shared target/record commands. The [symbol ADR](adr/0005-symbol-navigation.md)
records current PE/ELF/Mach-O coverage and explicit loader-metadata gaps.

A branch in an ELF, COFF or Mach-O object file often holds no target yet. Decode,
the reference scan and `--disassemble` therefore ask one
[resolver](../crates/hiewbie-core/src/analysis/object_links.rs), whatever
decoder read the instruction. It reads the relocations of a section once per
document revision, at most 262,144 entries over all tables of the section, and one
symbol per branch. It keeps the last 1,024 sections with up to 1,048,576
relocations, so a page with many small sections reads no table twice. Above the
limit of a section its branches are unknown.
The answer is a target in the file, the name of a symbol from another file, or
unknown. The document keeps its bytes, and other operands are not resolved.
The type numbers come from the ABI of each machine. A type that is not in the
table gives an unknown target, never the one that the bytes suggest.
[ADR 0005](adr/0005-symbol-navigation.md) covers the symbols themselves.
PowerPC64 function descriptors in `.opd`, ARM tables with addends, and files
with 4,096 or more sections stay unknown. A COFF table has no addend, and its
branches count from the end of the field or from the program counter of the
instruction. The relocations of machines without a built-in decoder are unknown.

A COFF object has no signature, only a machine number of two bytes. The
[reader](../crates/hiewbie-core/src/formats/coff.rs) therefore accepts a file
only when its header, section table, symbol table and string table agree. A file
without symbols needs section headers that all fit. The `/bigobj` form has a
class identifier, so its damaged tables are an error and not another file.

The PE summary needs two facts before a user requests the symbol lists.
Opening the image stores directory descriptors. F8 checks for an ordinary
or delay import lookup slot and an export address in a separate, bounded
read. The [summary probe](../crates/hiewbie-core/src/formats/pe/directories/symbol_rows.rs)
checks up to 4,096 descriptors per import directory and 4,096 address slots.
It reads neither names nor external libraries. The result belongs to one
document revision and interpretation. Cancellation, edits and undo cannot
publish stale key states. A stored entry makes a list available. Navigation
still checks the selected record and target independently.

Native format and symbol inspection use a scoped worker. Opening a document
prepares the executable privately; F7, F9, and N, the name windows of F12 and
Shift+F12, and a name in F5 prepare the symbol layer on demand. The portable readers check a shared cancellation flag between bounded
reads, table entries, decompression steps, and publication. A prepared result
captures both the opaque document revision and the complete interpretation,
including the selected container member. The terminal continues to poll input,
handles resize, defers non-cancel keys in order, and performs a final input
drain before it may adopt the result. The work shows its window after 150
milliseconds. From then on Escape cancels it, even after the last source read, and
also when the key arrived before the window. When the work ends earlier, Escape is a
key for the next screen. A canceled or stale preparation cannot replace the previous executable,
symbols, cursor, selection, pending bytes, or undo history. Headless inspection
uses the same bounded readers synchronously and therefore produces the same
records without terminal state.

The [format-record model](format-records.md) adds bounded source and target spans
for ELF program/section headers and relocations, Mach-O load commands, sections
and relocations, and TE sections, relocations and debug directories. ELF uses
the existing checked extended-count layout; separate retained-record and
cumulative read/work limits bound even sparse large tables. Its
[relocation contract](elf-structures.md) keeps affected bytes, raw relocation
records and raw symbol dependencies distinct. Each record has an interpreted/unsupported status and a
precise detail. A complete target span must be validated before it is exposed;
unsupported semantics preserve raw record navigation. The two shared navigation
commands validate the originating logical generation and selected slice before
moving the cursor. Terminal and paged headless output consume the same owned
records. This does not implement structural rebuilding, relocation application
or a complete generic structure editor.

The core and the frontends contain no NES code. The
[NES plugin](../plugins/nes-cartridge/README.md) supplies the 2A03 decoder, the
CPU address map and the F8 screens through the contribution points of
[ADR 0015](adr/0015-extension-contribution-points.md), and the host keeps the
Code view, history, reviews, undo and saving. `cargo xtask check` fails when
NES names appear in the sources of `hiewbie-core`, `hiewbie`, `hiewbie-web` or
the browser page.

The [image range map](format-records.md#inspecting-file-and-virtual-ranges)
derives a partition of the selected member's physical bytes from bounded
region endpoints. It also retains declared zero-fill spans in the virtual
address domain. The native and headless views use the same rows. The
shared range snapshot checks document identity, revision, and image selection
before the terminal follows or marks a span or the CLI streams its bytes.

DOS MZ keeps the initial CS:IP and SS:SP as typed segment:offset pairs. Its
region maps only stored load-module bytes, with DOS linear addresses relative
to the load module. Code uses the declared initial CS for near branches until a
checked far jump or call establishes another CS. The immediate segment word
must have exactly one DOS relocation in a complete table, and the rest of the
instruction must be unaffected by relocations. The resulting target must map
back to a stored byte. For an absolute CS-relative indirect branch, the
instruction bytes must be free of relocations. The load module must back the
entire pointer within the current segment. A near pointer supplies an offset
untouched by relocations and uses the active CS. A far pointer requires exactly
one relocation on its selector. The fully backed slot can be opened in Hex
independently of its code target. Return restores the origin's segment and viewport.
F6 uses that same active CS and scans at most 64 KiB of its stored bytes. Near
branches use a segment-relative IP. Far branches use a checked relocated
selector and an offset. A query for the slot address identifies the instruction
that reads it even when the destination cannot be resolved statically. Each
indirect candidate requires at most one two-, four-, or six-byte pointer read
through the shared Decode resolver. A failed read propagates to the scan. A sorted list of validated selector writes
supports bounded overlap checks while the structural records retain table
order. Byte edits invalidate the inferred segment. Runtime registers, synthesized memory,
and applying relocations to the document are outside the mapping. Code
assembly checks the entire overwrite against the stored module. Within
the active CS it also checks the span and near destination against that
segment and encodes the displacement in 16-bit IP space. Elsewhere in
the module it checks the full linear displacement against the selected
encoding width. This does not infer a new CS or change branch navigation.
Assembly preview and replay require complete relocation words and allow
overwrites at those offsets. They leave the relocation table intact. Decode
and Hex mark the bytes the DOS loader will still change. Following a branch
or reporting a reference still requires an unambiguous mapping of the
original instruction and any relocated selector. A recognized PE remains
the primary internal format for PE files.

Explicit DOS COM interpretation synthesizes one backed program region at
PSP-relative offset 0100h while keeping the original document unchanged.
The 16-bit address limit bounds the region. In x86-16, Decode and F6 share
the DOS branch slot resolver for absolute CS-relative calls and jumps.
A near pointer supplies a stored 16- or 32-bit offset that fits in the same
16-bit segment. The full instruction and slot and the destination byte
must have file backing. A complete far slot remains available in Hex and
as a reference target. Following it requires a runtime segment value.
Bytes beyond the mapped region remain in the physical-file domain. A COM
override invalidates earlier branch and reference results.

NE direct branch analysis and reference scans keep the file offset and NE
segment-table ordinal distinct. A near branch retains the ordinal and wraps
within the 16-bit IP domain. The full instruction must be unaffected by
loader writes. A far immediate can use one validated internal fixup for the
whole pointer. An absolute CS-relative CALL or JMP checks the instruction
for loader writes and validates the complete pointer slot in the current
segment. A near slot uses an unchanged 16- or 32-bit offset or one exact
non-additive internal offset fixup into the same segment. A far slot uses
one complete non-additive internal pointer fixup into backed 16-bit code.
A checked slot remains separately
inspectable when the loader must resolve its contents. Decode and F6 use the
same mapping and fixup checks. The reference worker retains the instruction,
slot bytes, and physical relocation record at their independent offsets.

LE/LX analysis keeps file write spans and loader provenance. A checked
local 32-bit offset fixup can supply either an absolute indirect operand
or its pointer value. A self-relative fixup can supply the destination of
an exact trailing x86-32 rel32 operand when the instruction prefix is
untouched. Decode and F6 share that validation. A valid cross-page pair
retains both format records and publishes one source at the stored field
with the origin record. Stored fragments of a partially backed fixup
still block conflicting references.

ARM thread-state metadata retains the original PC and a separate CPSR-derived
execution state. A malformed misaligned thread PC is rejected during navigation.
ELF/PE/TE pointer-style entry metadata can carry a Thumb state bit; only that
pointer representation is normalized for file navigation.
A-profile `BX PC` is a static ARM branch from a word-aligned A32 or Thumb
source. It uses the architecture's state-specific PC bias and 32-bit
wrapping. Direct A32 and Thumb branch follow checks the destination's
alignment, minimum instruction span, and automatic mapping-symbol range
before recording return history.
An AArch64 branch checks four-byte alignment and a complete, contiguous,
unambiguous virtual-to-file destination before moving the cursor. Manual
resynchronization can still inspect an unaligned file position.
FEAT_CMPBR sign-extends the nine-bit displacement, scales it by four, and
adds it to the current instruction address using checked arithmetic.
Decode follow and reference scans share that target calculation.
ARM and Thumb literal byte, halfword, signed, and dual-register loads emit
PC-relative data addresses for the reference scan. The decoder uses the aligned
architectural PC and the encoded displacement, including T32 LDRD's word scale.
For A32 and Thumb-2 literal loads into PC, the decoder emits the PC-relative
slot as an indirect operand. Analysis checks the whole word and reads stored
values in image data order or the raw profile's byte order. It resolves the
state bit and checks the complete minimum destination instruction span and
any automatic ARM mapping-symbol boundary. Linked ARM ELF32 with PT_DYNAMIC
checks the slot's dynamic relocations on follow. A unique full-width
symbol-zero R_ARM_RELATIVE or RELR update supplies a preferred pointer. A
fixed-address executable can use its stored word when complete metadata
proves that loader writes leave the slot alone. This analysis also supports
explicitly interpreted raw files and static ARM ELF32 executables.
Loader-dependent values, including ARM FDPIC segment-relative values,
remain unresolved while the checked slot stays available for inspection.
PE and TE compare base relocation writes in the RVA domain, including
writes that extend beyond file backing. An indirect branch uses an exact
uncontested pointer relocation or a checked unchanged slot. ARM PE32 and
TE32 require `HIGHLOW` or a fixed PE that explicitly strips relocations.
Flat x86-32 permits an exact `HIGHLOW` on its absolute slot address in the
instruction. Other loader writes affecting the branch bytes prevent follow.
Thumb-only images require the state bit and a mapped executable destination.
The import spans used to reject runtime branch values also exclude those
slots from PE reference results. F6 and the reference list read ordinary and
delay import metadata within the scan's byte budget, resuming partial
descriptors and thunks at the next byte. Only a complete, validated slot
inventory is cached. A malformed TE base relocation directory
retains its descriptor, validated raw span when available, and independent
image mappings and debug records.
The ARM/Thumb decoder classifies PC writes through register operations,
multiple loads, table branches, and exception returns as control flow. The
same classification limits those instructions to the final Thumb IT slot
and leaves runtime destinations unresolved.
[Arm interworking instructions](https://developer.arm.com/community/arm-community-blogs/b/architectures-and-processors-blog/posts/branch-and-call-sequences-explained)

The instruction reference scan runs on demand against the same logical bytes, selected
image, and decoder profile. Each step considers starts within one checked mapping
span and reads up to 14 additional bytes to complete a candidate. The lookahead
may cross adjacent mappings when the file offsets and virtual addresses remain
contiguous and unique. A virtual overlap, including a zero-fill alias, splits
the scan even inside a single physical mapping. Lookahead stays within the
query, NE segment, and ELF mapping-symbol boundaries on ARM and AArch64.
A result list derives its source profiles and exclusions from the checked
mapping ranges that intersect its final scope, without reading instruction
bytes for the summary. Rejected mapping metadata limits automatic searches to
verified instruction spans and backed relocations. The scan reports this
separately from exhaustion with complete coverage. Raw reference scans also
bound reads by the last address represented
by the raw base. Any
remaining file bytes stay available for inspection in Code as data and in Hex. A direct A32, Thumb,
or AArch64 branch hit shares the follow command's destination validation.
A scan caches that result by destination mode. Mapped x86 near-indirect
slots and ARM/Thumb literal branch slots use the checked pointer extent at
the query address. A search for the final destination shares the checked
branch pointer resolver. ELF dynamic writes use a sorted, bounded index
cached by logical image. F6 and the result list share a preparation phase
that reads ELF loader records under the requested scan budget and limits
record work per step. It retains partial records and RELR bitmap state
between steps. Offset provenance and conflict checks are complete before
the scan can publish an affected slot or reuse the branch index. The final
sort and conflict pass use the existing inventory limits.
A lookup checks both largest end offsets in the
prefix of writes starting before the slot ends. This identifies overlaps
without revisiting the relocation table for each instruction.
Mach-O preparation shares the Symbols parser for load commands, classic
rebase and bind streams, chained fixups, and indirect symbols. A bounded step
can stop inside a command, a stored pointer, a repeated opcode, or a symbol
name. Chain validation retains the page's visit history across steps and
discards a failed segment's partial results. The completed inventory is
published after checking the selected member's binding slots. A missing
chained import name still leaves the encoded import index and a checked
slot for the conflict check. An ARM64 format 14 rebase uses its explicit
segment to validate the preferred target's file backing, including when
another segment starts at the same numeric address as a one-past-end target.
Each scan step probes at most 256 indirect branch candidates. It yields at
the next instruction start when the probe budget is spent, and holds back
a later data hit until the code scan reaches its offset.
The continuation stores
separate positions for the next instruction and data
candidate, along with the document generation and reference context revision.
Changing the interpretation invalidates active scans, results, and page
checkpoints even when the previous settings are restored. A relocation or
pointer may start inside a matching instruction. Its distinct offset remains
pending when the instruction hit is returned. The scan inspects operand metadata without
building a file-wide index or formatting each decoded instruction. Raw x86-32
and x86-64 queries with an explicit flat base reuse the Decode address checks
for near indirect call and jump slots. The encoded operand identifies the slot
and the scan keeps its source bytes and addressing kind. For ARM ELF, automatic
interpretation also ends each read at a mapping-symbol boundary.
The aligned Thumb continuation retains known IT state at the next contiguous
instruction address in the same ARM mapping-symbol range. Terminal adapters use the same progress and cancellation path as byte
searches. Reference queries reuse typed relocation extents from header
inspection. The first active scan step prepares Mach-O dyld and ELF
PT_DYNAMIC pointer sources within the loader metadata budgets. This work
excludes export tries and symbol inventories and is reused for the current
image revision. Selecting another Mach-O slice clears the loaded-relocation
state so the next scan reads the new member's dyld metadata. The ELF loader
check reconciles section and dynamic pointer candidates, including the write
ranges of scalar relocations, bindings, and resolvers. It checks virtual ranges
even when the competing write extends past the file-backed area. An unknown
write width prevents claiming candidates that end after its start. The scan
keeps a separate continuation for instruction starts. A full-width field or explicit ELF
addend identifies the preferred VA without applying the relocation. A hit
retains the source bytes and the record's physical extent. Thumb code
queries in ARM ELF32 use a checked, halfword-aligned executable target
and can also match its state-bearing address. The captured query keeps
this rule during continuation from a Hex hit. Ambiguous or
incomplete metadata is reported when the scan exhausts its available scope.

The terminal selects the HIEW x86 encoding rules when it creates an editor.
The editor shares the resulting instruction boundaries between Decode rows,
movement, and aligned reference scans. A rejected LOCK prefix keeps the
observed opcode span and contributes no reference target. Instruction
classification may inspect a bounded scratch copy while the resulting row
contains only bytes read from the document. The portable disassembly path
uses the backend's instruction interpretation directly.

An optional [CPU profile](cpu-encodings.md) qualifies complete rows after
either decoder has determined their bounds. The shared instruction carries
a catalog entry ID and comment separately from assembly input. Reserved
register forms can lose their mnemonic and metadata without changing
length. A model-specific store note preserves the existing checked operands.
The CPU setting participates in the interpretation revision, recorded setup
and browser inspection token. Changing it retires stale reference results.
Its scope is independent of host hardware, file metadata and HIEW spelling.

In mapped x86 Decode windows, checked memory and MOV literal operands can
also share the bounded branch-label namespace. A near indirect instruction
retains its encoded slot address. The source bytes, complete pointer span, and
destination must each map back to the same file bytes. A source split by an
overlap keeps raw inspection and reports why there is no navigable label.
Pointer and destination checks use the current image and logical bytes.
Raw x86-32 and x86-64 near indirect operands use those checks with an explicit
flat virtual base, including the x86-32 address-space limit. FS/GS-relative and
other register-dependent memory operands require runtime state. Both actions for
a Mach-O loader slot require its complete file-backed span. PE uses the same
descriptor and thunk geometry as the Imports view to check ordinary, bound,
and delay IAT extents on the first indirect follow. The parser scans only
slot geometry for this action and reuses the bounded interval inventory
for the current image interpretation. An x86 ELF indirect branch with PT_DYNAMIC
inspects bounded loader relocations on follow, including
writes that overlap only part of the slot. A full-width relative relocation
supplies a preferred destination. For a fixed-address executable, a slot with
no applicable relocation can use its stored preferred address. x86 Code outside
an edit reads these records on the first row that needs them, because the mark of
a key says whether it leads to code. Hex inspection of the slot leaves them alone. Frontends preserve the
originating viewport on return from a data operand or a checked code destination.

## 6. Frontend behavior

Represent input as semantic events and dispatch through a versioned command
registry. Context includes view, edit state, selection, active dialog, and current
backend capabilities. The same registry supplies contextual F-key help,
keybinding configuration, macro execution, and the scenario driver. A validated
JumpTable lives with the Decode state. It assigns viewport labels and maps
keystrokes to the stable branch-follow or return command. The native adapter
reads the selected INI once and supplies the table to each opened document.

The browser and native Hex views call `hiewbie_core::hex_row_bytes` with
the usable pane width. Each candidate row reserves six cells for margins
and separators, four cells per byte and the address field. Native Hex uses
the fixed eight or seventeen address cells chosen by the HIEW renderer.
The browser checks every visible mapped address against the remaining
space. Its 240-column bound limits the screen serialized by the worker.
The terminal already owns a cell buffer for the full window. It keeps Text
rows bounded at 512 columns, clips Decode to the available cells and uses
the actual width for the function bar and mouse targets.

`hiewbie_core::listing` builds the rows of Decode for the terminal, printed
blocks and the browser. It chooses the columns for a width and gives each row as
parts of text with a kind, such as a number, a name or a label key. A frontend
gives the kinds their colors and draws the bytes, because the cursor, marks and
pending edits belong to it.

Only the native session keeps an optional 16-byte ceiling. Files and History
inherit the same ceiling. A change reflows the current viewport without
dispatching an editor command or replacing a document, its pending edit,
selection, search result, navigation history or bookmarks.

For x86 Decode positioning, the editor decodes forward from a bounded
lookbehind sized by the full viewport height and maximum instruction width.
This keeps context before the retained rows, including the start of compact
padding within that window. The native viewport chooses how many rows to
retain before the cursor for a centered target or the final page.
Up first uses a preceding row in the rendered window, then a remembered
forward step. When neither exists at the top of an x86 Decode view, the
editor uses the same forward pass and retains just the last row that
starts before the top byte. The window must belong to the document's
current generation and contain the selected row. The same rule applies
in the browser, which displays the selected instruction at the top.
The lookbehind covers at most 256 × 15 bytes. Centering and Ctrl+End
retain instruction-sized reads. For Up at the top of a HIEW x86 file
view, the editor reads the logical context once, including pending edits,
and shares it across row batches. This avoids reopening the source path
for each instruction on a backward step. A decode window that extends
past the old origin still uses the normal mapping limits and document
reader. No bytes are retained for the next key. This is a positioning
heuristic for variable-length code.
An accepted x86 Decode reference also gives the native mode switch a
one-time Hex placement. It uses the current Hex row width and height, keeps
the physical cursor, and can survive an immediate Text visit through the
existing exact-byte handoff. Navigation or canceling the mode chooser
discards the pending placement.
The legacy Unicode CodePg chooser stores alias `0` (ANSI), alias `1` (OEM),
or the explicit numeric conversion page. Native Windows resolves the aliases
with the system ANSI and OEM identifiers. A separate system OEM glyph map
projects converted output bytes onto PC cells, including for explicit
conversion pages. The portable fallback is CP1252 for ANSI, CP437 for OEM,
and CP437 glyphs. A missing bundled conversion or single-byte glyph map uses
the corresponding fallback. The selected display policy also travels with
this Text profile into Strings and converted export. Raw offsets, searches,
and character edits continue to use the source UTF-16 bytes.
Text Auto uses the shared bounded statistical admission rule after deterministic
evidence abstains. The native and browser adapters cache the resolved prefix by
document revision and keep the decoder stable through a Text transaction.
Explicit detection reads the file prefix or a marked physical range and
returns advisory evidence. See [ADR 0010](adr/0010-bounded-encoding-detection.md).
Text Ctrl+End places the last page and records its position as a search anchor.
A new backward query can start at physical EOF while the visible page stays
in place until a hit. A backward hit from that anchor or from repeat is
centered, and a new forward query uses the visible origin. Vertical movement
counts from the displayed first row after a hit. Explicit navigation retires
the anchor, and the saved query owns repeat independently.

The native editor resolves plain, Shift, Ctrl, and Alt function-key bindings
against the active document state. The modifier bar, executable index, and
document Help use that resolver. Help places current labels and availability
in the established function-key rows. Space on an available row calls the
document's function-key dispatch after closing Help. The regular document bar
uses the plain layer. It records the rendered slot bounds for pointer
activation and sends clicks through the same dispatch as physical function
keys. On macOS, the native bar and Help display the Ctrl+N shortcut as
`C-n` for the plain Hem action. On macOS, the native editor maps Cmd+Up
and Cmd+Down to Ctrl+Home and Ctrl+End after modal input routing. A terminal
can report Cmd in the arrow event or as a separate held modifier.
Native Hex and Text derive PercentBar hits from the rendered track. The
outer markers and arrow cells keep separate actions. Interior clicks use the
whole-byte step from the file length and track height, then place the view
with its usual Goto context. PercentBar moves save the current physical
position and viewport through the same navigation history as keyboard Goto.
Help also opens a searchable catalog of core IDs with a bounded JSON argument
field. Named requests pass through the shared schema and application validation.
The catalog and function-key resolver use the same frontend commands for
Help, mode selection, interactive Goto and Search, headers and decoder
controls, the insert prompt, Quit, and Text presentation controls. Editor
state determines availability before the terminal performs the interaction.
Numeric editing uses the editor's transaction guard in the catalog and the
function-key resolver. A numeric field and a named integer write use the same
native dispatch. It clears a pending Hex digit only after a change to the
document generation.
Reference search and instruction editing use the editor's context checks
for catalog rows, function keys, and dispatch. The availability check uses
cached analysis. Dispatch refreshes metadata and validates file reads when
it starts a scan or opens an instruction. The results list uses the same
incremental reference scanner as F6. Each page retains at most 64 typed hits,
one lookahead hit, and 32 previous-page checkpoints. The query captures the
document generation, address domain, profile, and scan range. Frontends
advance it in background steps. During ELF, PE, and Mach-O loader preparation,
the terminal and browser display the byte count from the shared reader and
leave the document position steady. They display the scan offset once
preparation completes. Headless replay advances the same steps within its
shared 256-step background-work budget and returns the visible page.
The browser's reference-query form supplies the same explicit scope, stride,
and raw candidate policy. Shift+F6 opens it when no completed block is selected;
a completed block gives the chord its block-move meaning. Help's Reference query
action keeps that form reachable with a selected block. The Decode
branch chooser keeps a checked destination and a checked pointer slot as
separate actions and preserves the same return history.
Strings opened from Text snapshot the active encoding, including XLT output
mapping, UTF-16 file alignment, and any display code page. The shared scanner
keeps physical offsets separately from projected glyphs. The same selection
feeds rescans and filters until the user applies another Strings type.
The shared scanner also supports HIEW masks for ASCII and either absolute
UTF-16LE alignment. Each enabled encoding retains its own cursor and at most
one ready result. The smallest possible source offset determines which
encoding advances next, so a long run cannot reorder the list or grow a queue
of later results. The total read and scan work are each bounded per step.
The compatibility types project UTF-16LE with the bundled Windows OEM 437
mapping and count an in-scope, complete NUL toward the collection minimum.
Strings Store replays the captured scan independently, with 1,024 cells of
payload per row and bounded output chunks. Physical offsets and the original
document generation stay attached to the replay. The consumer stages chunks
until successful completion.
The browser also runs this scanner in ticketed worker steps for File, Selection,
or Image scope. It retains capped result pages and exact `u64` spans, rejects
stale generation or image selections, and restores the list configuration after
byte-span or checked-reference navigation. PE RT_STRING rows are projected from
shared structure records with independent length-record and UTF-16 value ranges.
Explicit UTF-8 block exports capture the same Text profile and convert the
selected range in bounded chunks. The native writer stages the converted
bytes before publication and preserves existing destination bytes outside the
emitted span.

Native text profiles now share `hiewbie-core::encoding`: a versioned registry,
strict encoders, inline decoded text with exact `u64` source spans, and a
cloneable streaming decoder. Unicode primitives handle UTF-8/16/32; generated
pinned ICU tables cover exact SBCS and stateless CJK variants; pinned
`encoding_rs` supplies explicitly named WHATWG mappings and ISO-2022-JP.
The [generated matrix](encoding-support.md) exposes per-operation support.
Aliases and BOM negotiation modes are separate from distinct decoder counts.

Malformed, incomplete, conflicting-BOM, and nonprinting state-transition spans
remain explicit. Native encode never invokes the old Windows best-fit maps.
Raw/OEM presentation and optional XLT input/output/case maps remain independent.
The native Hex adapter uses the selected As Is, XLT, UTF-8, or Unicode OEM
table for presentation. UTF-8 decoding reads up to three context bytes on
each side of the visible window within the existing maximum read. It keeps
one cell and one paint state per physical byte. Unicode OEM displays
little-endian words, with each pair's numeric spans mapped back to their own
physical bytes. The caret uses that same byte index and the current nibble
phase. Completing a byte can therefore move the caret left on screen.
For a final unpaired byte, only the numeric renderer supplies the two
leading zero digits. They have no mouse target and add no byte to the
document or to the character conversion. The EOF append position still
requires explicit input.

In the Unicode OEM character column, each cell names a little-endian word.
The [editor commands](../crates/hiewbie-core/src/command/hex_word.rs)
carry the alignment so a macro replays the same operation without the
display table. An overwrite changes at most the bytes present in the cell.
Restoring a complete word checks both source origins before staging a
single undo entry, even across a deletion or a spill boundary.

Hex overwrite distinguishes a cell typed at EOF from an explicit insertion.
The literal piece records that distinction. Restoring a final typed cell
can remove just that append, including the alignment zero when the user
typed a new word after an incomplete one. A split, shift or copy clears
this permission. F9 establishes the next source baseline.

In edit mode, the table chooser lists only single-byte tables. Confirming
an XLT switches the output map and the input map for subsequent characters
together. A mapped character goes through the existing one-byte write
command. The switch leaves the transaction, pending nibble and earlier
patches intact. Canceling the chooser leaves both maps alone. See the
[binary table decisions](ux-deviations.md#binary-display-tables).
Generic UTF-16/32 negotiate a file BOM and otherwise use big endian; explicit
profiles never switch byte order. Decoding and display selection do not mutate
the document. UTF-8 export preserves a decoded BOM and rejects malformed or
split boundary characters before the staged output is published.

Native Text character overwrite refuses malformed source units. Tab opens
the raw byte grid inside the same edit transaction. In overwrite mode, Left
and Right select individual digits there, just as in Hex and Decode. A
single digit preserves its counterpart; Save applies the staged bytes and
Escape discards them.

`decoder_at` reconstructs source context within 64 KiB, retaining a pending
character that starts before an arbitrary cursor. For contextual encodings it
shares up to 256 recently used checkpoints per document across callers. The
cache keys include the canonical encoding profile and absolute decoder offset.
A document generation change invalidates every cached state. Native Text also
keeps its generation-aware viewport checkpoints for row rendering.
`index_decoder_step` advances toward a distant offset in caller-budgeted
steps of at most 64 KiB, retaining completed steps in memory. An interrupted
step discards its partial work. When a cold native or browser Text viewport
needs context, it reports indexing progress and Escape shows raw bytes at the
requested offset. The native scan worker takes 16 KiB steps and yields to
terminal events. The browser worker takes one 16 KiB step per scheduled turn.
Each run holds a document revision. Returning to Text can reuse its completed
checkpoints. Exact CJK search retains each candidate while the decoder proves
its boundaries and yields after a rejected candidate. Strings and UTF-8 block
export prepare context before advancing the selected range. A cold context
probe for these consumers uses at most the operation's requested byte budget
and never more than 64 KiB. When the probe cannot prove the state, later worker
steps continue from verified checkpoints, with progress and Escape handled by
the operation's existing UI. Cancellation keeps completed index work and leaves
the document, search position, and destination file untouched. Unicode
searches respect code-unit alignment. ASCII case folding uses scalar meaning
for EBCDIC and single-byte tables. ISO-2022-JP Text search matches exact decoded
characters. It includes valid interior designations in the physical match span
and resets the match at malformed or incomplete units. Forward search streams
from the inclusive origin. Backward search visits bounded candidate windows
from right to left and decodes each window forward from a shared checkpoint.
Lookahead can settle unit boundaries outside the selected range. Every returned
match fits wholly inside that range. Repeat uses the actual source span.
The native view projects that span onto the [matching cells](commands.md#search).
Hex marks the first byte in each column. Text marks the overlapping glyphs.
Decode marks the matching instruction bytes, or just the first byte during
a replacement prompt. Full Unicode case folding remains incomplete.

The checked ISO-2022-JP edit form uses hexadecimal source coordinates.
The terminal and browser share a revision-bound draft and prepare it in
16 KiB steps. A review lists the actual physical splice, complete replacement
bytes, inserted decoder designations, and length change. The reviewed range
can include a preceding designation when the splice needs to reestablish the
original decoder context. The core validates exact decoded replacement text,
untouched neighboring units and the state at the end of the validation window.
Escape discards the draft and keeps completed decoder checkpoints. Accepting a
review stages one ordinary undoable transaction edit. Saving remains explicit.

File lifecycle commands require a clean view. The native adapter opens a fresh
checked source before replacing the current visit. Reread also requires the
same file identity. Reload explicitly follows the current path. Leave uses the
order in which files were last active and keeps the last document open. Tab
keeps the History order and mark filtering. A failed transition preserves the
current visit and argument. Returning through History restores the active
interpretation and address display, transient screen slots, and the accepted
physical byte query after checking the source identity and metadata revision.
Each recent visit holds at most one such in-memory snapshot. Argument opens,
refresh, and replacement start with fresh transient state. Pending scans and
decoded search plans stay tied to their open editor. Selecting a slot from
another Mach-O member changes the active member and clears image-specific
return history. The physical search can still continue from its last hit.
Text startup at END uses the same bounded last-page
layout as Ctrl+End. Legacy numeric startup and entry from Hex or Decode use the
bounded Text line lookup. The native viewport remembers the exact entry offset
and the binary viewport separately from the visible Text position. A Text
navigation command clears the saved entry. Interactive Text Goto adds preceding
context according to the current layout.
Native-only confirmation and persistence stay in the terminal adapter.
The terminal keeps the modal input boundary ahead of document dispatch.
Save confirmations and recovery use their own function bar. Device recovery
routes F9 and Ctrl+S to the same reconciliation request against the original
open medium. The initial write still requires its separate confirmation.
The mode, line-feed, search, calculator, encoding, assembler, integer, and
export dialogs supply their function slots and local key actions from the
same bindings. Files, History, Search, Strings, portable extensions, block
export, patch review, and the PE summary and section table use the current
dialog's bindings for the bar, key dispatch, and executable Help rows. DOS, NE,
and NetWare header actions use the same bindings, including modified keys
that can also run from Help. The two Text table pickers, Code assembler, and
integer editors resolve their existing Help function rows from their current
bindings in place. Space on an available Help row submits that binding to the
parent dialog. Enter and Esc close Help. A nested Help or history panel
controls its own input and suppresses the underlying field's caret and
function bar while it owns focus. Paste in a panel without an active field
leaves the covered draft and pending Hex digit intact.

Keep the startup layout and the current Hex row limit separate when
switching files. Every Help window uses the startup layout, including Help
in Files, History and the prompts that open without a document. A Hex
Help row-width action changes only the session's row limit. On each redraw the
dialog derives the title, selection, close mark and mouse targets from
the same centered frame ([WIDE-05](ux-deviations.md#wide-05)). The frame
width depends on the terminal width and the longest row of the topic, never
on the scroll position.
The Text table chooser can expose two more commands than Hex and Decode.
Recompute the [visible row count](ux-deviations.md#wide-04) before
scrolling the selection into view and updating the mouse targets.

The [Inspector](../crates/hiewbie-core/src/command/inspector.rs) is a
synchronous part of a document frame. Both frontends fit the normal row
first and skip inspection when hidden. The editor reads at most eight
logical bytes for Hex, uses only current parsed PE fields, and resolves
the selected Decode row with the branch mapping used by Follow. A local
48-byte window bounds decoding. The preview stops at the first control-flow
terminator, a known symbol or mapping boundary, or the available panel height.
It preserves the viewport and return history and uses no background scan or
plug-in decoder.
There is no queued preview or separate cache to invalidate. Each frame
contains its own result, discarded along with that frame. Browser sessions
own their worker frames and use measured dimensions when displaying them.
In wide Decode, the PE, ELF, and Mach-O parsers supply the checked ranges of
their headers and header tables. A data row ends at a header boundary before
instruction decoding resumes. An index of fields and command names is created
when the listing first reaches a header, and the same index feeds the Inspector.

The PE import name and DLL masks and the PE, NE, LE, and LX export masks use
the same native wildcard field for caret, Help, history, and bounded ASCII
paste. Their lists retain the format-specific masks and selection rules.
Native structural confirmations and macro management use informational Help.
Closing it keeps the original confirmation or step selection so the parent
dialog still receives the explicit confirmation or modification key.
The address, length, and numeric header prompts own their footer and Help
entry points. Ctrl+G reaches their F1 Help on legacy transports. Header edits
keep the reviewed value until accepted field input changes it. Rejected paste
leaves the reviewed value, draft, and caret intact.

The portable command schema also encodes the accepted command arguments for
native recording. A recorder observes successful outer dispatches and completed
background edits. The initial state contains only allowlisted semantic setup
commands: image selection, raw or DOS interpretation, raw base, decoder and
endian overrides, and address presentation, followed by mode and position.
Transient symbol-selected and DOS branch decoder state cannot start a recording.
An edit, an open block mark and a decoder with a file from the user cannot be
set up by commands. A recording that starts there carries the reason in
`slot_only` and plays only from a macro slot, at the cursor.
A key that depends on the window is recorded as `navigate.screen` with the key
and its movement in rows. The terminal presses the key again when a slot plays;
every playback from the recorded start moves by the rows.
Replay resolves the complete setup and command sequence and validates the
recorded source sample before applying any setup command. It then dispatches
through the editor and retains completed steps in the ordinary edit transaction.
Native and browser playback both use the shared background budget and yield to
input between bounded groups of steps. Browser playback preflights its supported
command set before applying the recorded context. Native startup playback uses
an explicit file after the startup configuration and position are applied.
There is no macro-call command or parameter substitution. File saving remains
an explicit action outside the script. Search plans, checksum reviews, and file
import snapshots invalidate recording with an explicit diagnostic until they
have a portable semantic argument rather than terminal or filesystem state.

The terminal adapter owns raw mode, alternate screen, cursor, mouse capture,
paste protocol, and negotiated keyboard enhancements. Restore every acquired
mode on normal exit and recoverable error/unwind paths. On Unix, the adapter
also releases modes before job-control suspension and reenters them on resume.
On supported Unix terminals, the guard honors the modes reported by the
startup probe. It leaves an inherited alternate buffer active and restores
mouse reporting or coordinate settings that it temporarily replaces.
The native input underline belongs to the displayed frame. Select it before
showing the cursor. On return to Hex view, flush the selected byte and hide
the cursor before restoring its inherited shape. A worker that leaves the
edit frame on screen also leaves its caret in place. The automatic Hex
metadata refresh drains queued events without waiting for a later key after
the worker finishes. Explicit analysis still accepts delayed cancellation.
While a file or scan worker is pending, its event loop polls through the same
guard and redraws the terminal after resume. Termination signals let the session
unwind before exiting. Never require
global keyboard monitoring to make an SSH session usable. The Windows input adapter
reads standalone modifier transitions from the attached console's input queue.
When the console supports VT input, it also reassembles paste frames from
that queue before any part of the payload can be dispatched as a key.
VT transports can open the same command layers through contextual Help.
On Windows, mouse capture requests mouse and resize records and temporarily
clears Quick Edit in the current raw input mode. Keep unrelated flags,
including Insert and automatic window positioning. With mouse handling off,
leave the caller's Quick Edit and mouse reporting bits alone. The terminal
guard restores the captured console modes after raw mode ends.
Mouse hit targets come from the byte and instruction cells of the last rendered
viewport. The native adapter translates them to the shared navigation and
entry behavior. Covered rows, modal overlays, active searches and background
edits cannot route a click to the underlying document.

The native Strings browser records result and Type rows from the last rendered
frame. Pointer activation uses the existing Enter handler, retaining the shared
string-generation and source checks, reference scan, and navigation return.
Closing a pane uses its Escape handler; Type changes stay staged until applied.
Nested Help and filter history retain modal ownership. Keyboard or paste input,
pane changes, resize, and entry to a background string scan retire pending
gestures so an old press cannot activate a new result or a covered control.

The PE overview formats bounded COFF and optional-header metadata from the
portable reader. The section table keeps presentation and file navigation tied
to the same checked section records and excludes the synthetic header mapping.
The PE file viewer and explicit dotted navigation share checked addresses
for raw section padding. Those addresses round-trip through a unique file
range within the declared image end. Loader metadata, data operands, and
assembly use the load mappings. The cursor-offset dialogs use shared
bounded integer reads and resolve the selected target before changing the
mode or recording a return position. The file-offset display setting is
independent of decoder addresses and is captured with navigation origins.

Native byte search, reference search, and string collection read on scoped
workers. The UI processes resize and acknowledges cancellation during pending
file I/O. Short slices expose accumulated string results and let buffered
commands run in order. A completed search stays provisional until those events
are handled. Cancellation preserves the cursor, last accepted hit and query
history. The repeat request can change even when Esc discards a provisional
match or miss. Search adds a query to history only after acceptance.
Reference results also require the original interpretation. The cached viewport redraws
scan progress without issuing more source reads.

Initial executable inspection and on-demand import, export, and symbol
inspection use the same event-aware worker boundary. Their complete result is
private until the final event drain and document-revision check. Cancellation
keeps the active view and edit transaction intact; retry starts a fresh bounded
inspection rather than resuming partially decoded metadata.

Native block fills, copies, and moves also check the logical bytes on scoped
workers. The editor publishes one undoable edit after it handles buffered
input and revalidates the original document, selection, and interpretation.
Cancellation preserves the prior transaction and redo history even after the
last read. Publishing a checked block operation requires no further file reads.
The read-only ELF logical section uses the same worker and discards the
decoder state and pending preview on cancellation.

Crypt uses that worker to snapshot a checked logical range and advance a bounded
register interpreter. The portable editor retains the document revision and
keeps output, registers, and the next instruction provisional until explicit
Apply. Apply uses the same bounded overwrite transaction as other editor
commands. The native adapter loads program data and offers separate file export
through new-path publication.

PE CheckSum opens its progress view before starting a scoped worker. The
worker validates and scans the logical image in bounded chunks. Resize and
cancellation remain available during a pending read. Cancellation discards
the preview even when the worker finishes during the final input drain.
The editor applies a finished proposal only after explicit confirmation
and revision validation.

The native terminal loads bounded versioned preferences before editing. The
profile supplies an unrecognized-file decoder preference below detected
metadata, and contextual additive aliases use existing command dispatch.
Raw code detection ranks between the two. `hiewbie-core` reads a bounded
prefix once when a file opens, runs one function for each instruction set over
it without allocating, and keeps only a clear result. A new instruction set
adds a function and an entry in the detector list. The terminal, the browser
and noninteractive output use the same result.
Palette translation occurs at the terminal backend without changing byte
geometry or the core command model. The isolated session-state writer
publishes visit coordinates only, using atomic local replacement.

Render only the required viewport and coalesce redraws. While a movement key is
held and the next press already waits, the editor prepares the frame for that
press and does not send it. The terminal gets a frame at least every 100 ms, and
always the last one, so the view stops with the key also in a slow terminal. A
short gap between two changed cells is written again instead of a cursor move,
which halves a page of Hex. Use deterministic cell
snapshots for UI tests, including narrow screens, resizing, Unicode width,
selection, dirty bytes, errors, and the function-key bar.

The screen-export command returns a frontend effect. The native frontend takes
the character cells from its last completed terminal frame before opening the
output prompt. Both frontends apply the shared fixed-width CP437 body encoder
to a single displayed frame. The browser rejects an outdated frame identifier
and offers a local download. The native prompt owns file confirmation and offers
a separate full-frame UTF-8 export. F2 and the export Help switch between
formats for the same captured frame. Help and overwrite confirmation keep the
underlying dialog caret hidden. The core keeps document and command state
independent of the displayed frame.

The browser editor hosts the same `Editor<Document>` behavior in a dedicated
Web Worker per retained local file. The main thread keeps at most 16 selected
`File` objects and their isolated worker identities. Each worker owns its file's
document, cursor, viewport, search, analysis, and transaction state. Session
switching changes only the rendered worker; a late frame or request response is
associated with its originating session and cannot update the active one.
The page fetches and compiles the editor WebAssembly module once and posts the
compiled module to each new worker, which only instantiates it. A starting
worker that fetched the module itself could stall in Chrome 120 (#568).
The page starts the editor independently of the single request for
`build-info.json`. The build badge and the original HEM controls share that
result. HXE remains available while the request is pending. Original HEM
requires both the explicit package flag and cross-origin isolation.
An opt-in package also carries a separate WebAssembly worker for
original PE32 x86 HEM modules. The file-session editor worker owns the shared
HEM gateway, a bounded logical-document grant, and the revision-bound review
ticket; the HEM worker owns guest memory and can block only on its own
synchronous request channel. The parent copies each checked request and reply
across the worker boundary and allows 120 seconds of active time. Questions
and edit reviews pause that budget. Cancellation or timeout retires the
worker generation. HEM tickets continue across reloads so a late answer
cannot target a replacement document. A successful direct write
returns as a proposal and follows the same Apply, Undo, and Redo path as the
native terminal; the browser never writes the selected `File`.
Dirty or browser-saved switch, reload, and close transitions require an explicit
keep, discard, or download-first decision. The download-first continuation is
claimed only by activation of the prepared link. Reload reopens the retained
original `File`; a page refresh deliberately discards the in-memory session set.

Browser F9 materializes the current `PatchPlan` as a Blob assembled from checked
source slices and bounded replacement chunks. The worker checks both the Blob
length against the plan and the new File length against that Blob before
changing the source. Cancellation or failure leaves the prior source and the
transaction available for retry. The worker promotes the checked File to
its new source and calls the core save-completion boundary, which rebases the
document, clears the edit transaction, and preserves the current view. This does
not mutate or download the user-selected `File`. The worker therefore retains a
separate browser-saved marker until the original is reloaded or the session is
closed. Later edits read from the promoted source, and the explicit Download
copy action exports either that source directly or a newly materialized dirty
transaction. The shell, session list, destructive-transition guards, and page
leave guard treat either an open dirty transaction or that browser-saved marker
as modified state.

The browser workbench adds a welcome screen, local-file session list, and
explicit toolbar actions around this terminal adapter. These controls call the
existing handlers; the core modes, contextual function keys, and transaction
semantics remain unchanged. Modern, Classic, and Forest palettes change presentation
only. The bundled demonstration is a deterministic, locally generated ELF
`File` opened through the ordinary session path with an explicit Hex-at-zero
startup policy. User-selected files and reloads use Text at offset zero. The
requested startup mode is applied in the worker before its first published
frame, so the shell cannot expose a transient default mode. Once the worker
reads the new file, it queues the core's open alerts for it (UX register
HDR-08 onward). Each frame carries the first one with a number; the page
shows it in a dialog panel, and any key closes that numbered alert only.
After the last one the parser's message stays on the status row. Neither the
demonstration nor user-selected files are uploaded. The shell reflects the
active worker's dirty
and browser-saved states and uses the same guarded switch, reload, close, and
patched-copy download flows. Terminal rows and columns are measured from the
actual monospaced viewport
after layout or font changes. The online deployment identifies its source commit.
Production accepts only an explicitly dispatched `main` build; a
same-repository pull request receives a Cloudflare Preview only while it carries
the `wasm-deploy` label and after the unprivileged browser gate succeeds for its
exact current head. A trusted default-branch `workflow_run` validates that
identity and label without loading PR code before calling Cloudflare. This is
development-build evidence, not release qualification.

The online workspace is centered and capped at 2400 CSS pixels. Browser frames
accept at most 240 character columns and 80 rows. Hex chooses a power-of-two row
width up to 32 bytes that fits both value columns and the actual rendered
address. Wide file offsets and mapped addresses reduce the available data
width instead of clipping the character column. Resize changes viewport
geometry without changing cursor, selection, or the document transaction.
These browser layout choices do not change the native terminal's layout.

For an interactive F7 query, the browser worker enables the same forward
repeat rule as the terminal. The core retains the whole source range.
Hex styles its first byte in the digits and character columns. Switching
to Text can therefore show every matching glyph without another scan.

The shared editor applies the direction and area of a dismissed Search
prompt to the saved query. Changing from File to Block reads the completed
mark. Closing the prompt without switching areas preserves the current
repeat bounds. Finishing a different mark updates them independently.
The browser worker sends those controls with each
frame. While F7 is open the page shows the current choices in the title,
including during nested Help. Options awaiting a worker reply apply only
to the originating file session.

Each page session keeps a pending pattern separate from the last completed
one. A worker step that finds a match or exhausts the query sets a completion
flag until the next frame, even when several steps run together. Only that
frame commits the pending pattern for F7. Canceling a scan, invalid input,
Other and reference scans cannot replace it. The worker's repeat command
uses the core request independently of this form prefill.

Interactive character input uses the resolved Text profile in Text
and UTF-8 in Hex and Decode. The worker advertises the encoding,
case options and alignment control for that view. Only a compatible
character draft can prefill F7. The core supplies the same CP437 and
CP866 byte maps to both editors. File-set review retains its separate
ASCII case option. UTF-16 alignment counts from absolute file offset zero.

GoLast uses the worker's existing `navigate.last-search-hit` command.
The button reflects the validity of the saved match in the current
document generation. The core checks it again on dispatch and restores
the pattern highlight. The worker places the hit without another scan.

The core records where Esc stopped a pattern scan next to the last hit and
the repeat state. The record holds the document revision, the search area and,
for an instruction query, the decode profile. A mismatch hides the position
from every frontend. The browser reaches it through the named command
`navigate.interrupted-search`. Its Search form has no button for it.

The browser sends a distinct boundary request for Ctrl+Home and Ctrl+End.
Only a successful move restarts the saved search in its direction and scope.
Text Ctrl+End fills the last page and retains the physical last byte as
the cursor. A fresh query uses the top of that page going forward and
logical EOF going backward. Navigation, editing or a new hit ends this
special placement. F5 preserves repeat even at the same offset.

The worker records the byte range of the last rendered Text page. When a
match fits on that page it keeps the top row, except for a backward repeat
or a backward search from Ctrl+End. Those hits and off-page hits are
centered. The selected byte gives the title address. Up, Down and page
movement start at the displayed first row until the next navigation.

Browser Text decodes up to 64 KiB per page. For Unicode input the worker
maps extended grapheme boundaries back to source units before wrapping.
Malformed units, control characters and delimiters interrupt joins.
The worker sends each visible glyph's column count and original hit offset
to the browser. Search and fixed blocks intersect its full byte span.
A clipped glyph uses a blank hit target and expanded tabs repeat the same
source span. Screen export uses one scalar per column with spaces for
continuation columns. Navigation uses the same row boundaries without
materializing cells or estimating the row count from the viewport width.

The browser workspace exposes File, Edit, View, Navigate, Analyze, and Tools
menus, named toolbar actions, a contextual pointer menu, and an optional
searchable action palette. Its descriptors carry labels, availability,
and a reason when unavailable; executing an action rechecks the current context
before calling the existing handler. A separate advanced catalog retains raw
command IDs and argument entry. Menus, mouse input, function keys, and supported
modifier bindings are active together. The Function keys preference controls
only visibility of the bottom F1–F12 buttons; all twelve slots are rendered,
including disabled unavailable actions. It does not hide application menus or
change keyboard routing, files, or transactions. A return with Backspace can
bring back the window that it left, so a function key pressed before the worker
answers waits for that window. The palette and bar visibility
are interface preferences; neither stores document state. The browser preserves
ordinary tab/window, refresh, history, and source-view chords. Ctrl+K retains
Calculator and Cmd+K opens the search palette. Escape closes the active menu or
dialog, or cancels active work before handling the document. Hex accepts typed
digits as soon as the user requests editing with F3, a menu action, or a
double-click. The adapter sends those keys and a subsequent F9 to the same
worker in order, even while the screen still shows the previous view. The
worker checks the actual transaction before applying input or saving. In an
idle editor, Escape matches the native command by discarding the complete edit
transaction and returning to view mode without a confirmation. Before issuing
that discard, the adapter drains pending command acknowledgements through an
ordered resize request and rechecks the active session and view context. A byte
entered immediately before Escape therefore belongs to the transaction that is
discarded rather than racing into a later transaction. Focused footer and
confirmation buttons support cyclic Left, Right, Up, and Down navigation while
ordinary field and list arrows retain their existing meaning. Browser
function-key routing resolves the exact Normal, Shift, Ctrl, or Alt layer
against the active document state; an unsupported modified key cannot fall
through to its unmodified action. Page-level command routing preserves native
button activation and text-field editing, so
using a workbench control does not strand keyboard navigation outside the
terminal. Option and shifted branch-label shortcuts can fall back to physical
key codes when the generated character no longer identifies the command;
ordinary text, composition, and AltGraph input keep their character semantics.
Explicit Command aliases cover supported browser actions without mapping all
Control shortcuts to macOS application and window commands. The visible
action palette and toolbar provide alternate routes when the
browser or operating system does not deliver a chord to the page.

Byte and instruction cells own pointer input across their full row height.
Each half of a Hex separator targets the nearest real digit for primary and
context clicks. A double-click enters Hex editing at that digit or in the ASCII
column. The left scrollbar uses row movement and physical file offsets.
Dragging marks a file block in Hex and Decode. Hex shows the proposed block
in both columns during the drag. At the vertical edges the browser advances
one row at a time through the worker and keeps the original physical anchor.
The worker commits the range on release. Shift-drag allows browser text
selection for copying.

Ordinary pointer gestures carry the worker's layout revision, which survives
cursor-only repaints and changes with hit geometry, file revision, or edit
mode. A held drag accepts a layout change from its own scroll request.

Opening a context menu captures the active worker, frame, and rendered
byte/instruction target without changing cursor, selection, or pending edits.
Block and transaction actions retain their original scope. Targeted actions use
the existing checked pointer command. Hex's **Begin editing here** validates
the exact captured frame and selects the byte, input column, and nibble as
part of the same worker request that opens the transaction. Typed input and F9
queued during opening apply only if that request opened the Hex transaction.
Other targeted actions await pointer acknowledgement before invoking the shared
handler. An outdated frame returns an explicit failure. A changed session,
rendered frame, modal, or worker failure invalidates the menu snapshot.
Menus own keyboard focus while open, provide arrow/type-ahead navigation, and
restore the invoker on Escape without dispatching Escape to the editor.
Native input and link context menus remain browser-owned. Touch has a bounded
hold gesture with movement/cancellation guards, but the menu acceptance
evidence is desktop Chromium only; mobile device qualification is not claimed.
The editor stage owns the context-menu gesture even on byte separators, blank
rows, and canvas padding or while no action model is available. These positions
do not fall through to the browser menu or invent a nearest-byte target. Hex
address cells resolve the first physical byte from the row's hit metadata,
including when the displayed address is mapped.

Each worker supplies bounded synchronous reads to the portable core. The WASM
imports read the selected source File and retained import snapshots, and
release snapshots after the last layout or history reference drops. Read
imports receive exact `u64` offsets as BigInt and bounded destination buffers.
The JS adapter validates source, snapshot, and linear-memory spans. It retains
up to eight 64 KiB source pages. File limits use JavaScript's exact integer
range and Rust's offsets remain 64-bit. Large block imports use the origin
private file system with separate snapshot byte and handle budgets.
See the [browser storage contract](adr/0001-document-storage.md#browser-block-storage).
[File API](https://www.w3.org/TR/FileAPI/#FileReaderSync), [WebAssembly JavaScript interface](https://www.w3.org/TR/wasm-js-api-2/)

The worker publishes the portable command schema with browser availability.
Requests from the browser command index and ordinary shortcuts converge on
the same editor dispatcher. Each session also publishes the commands of its
loaded version 3 extensions with the current disabled reason. The page merges
them into the same index, while the worker rechecks their full namespaced ID,
dependencies, mode, selection, access, format, and operation state before a
run. Fixed-length and structural editor commands use
the shared transaction. Confirmed truncation, block deletion, and block
copy/move use browser controls; transfer validation advances through the same
bounded core job before one edit is published. File pickers and downloads stay
separate browser effects. A screen request copies the displayed body's text
rows and width to the worker on demand. The worker encodes those cells with the
shared CP437 body encoder. A newer layout or cursor frame cannot replace the
captured body. Session and document version checks guard the resulting link.

Prompts and file selection run on the main thread. A panel stack snapshots the
covered control, value, selection, options, focus, and internal scroll position.
Each browser dialog has a viewport-bounded frame, a fixed title and action footer,
and a flexible, independently scrolling content region. A real backdrop owns
outside pointer events, preventing click-through to the covered workspace.
Clicking it dismisses only the top panel through that panel's own close command.
Changed, unapplied form fields require an explicit Keep editing or Discard draft
choice; this discards only the form draft, never the document transaction.
List navigation, palette filters, and immediately applied view options are not
drafts. Successful in-place calculations and Strings submissions advance the
submitted field baseline without accepting newer input entered while work runs.
The confirmation temporarily makes the form inert and restores its focus and
selection when canceled. Escape removes one layer;
an asynchronous response closes only the form that originated it. Paste handlers
accept bounded data for the active field and reject controls, oversized input,
or invalid syntax without dispatching editor commands.

Goto, decoding, branch destination and slot selection, scoped reference search,
bounded Strings collection, PE checksum review, overwrite, undo, and redo run
against the worker's shared
document. The main thread reuses viewport rows and updates the text and style
of changed cells from each worker frame. Resizing adjusts the row and cell
counts in place. Search yields between bounded steps for cancellation. In the
browser a scan works for 24 ms, shows its progress and pauses for 16 ms, so that Escape reaches the worker.
Patched-copy export pins a `PatchPlan` to one worker generation. It emits ordered
records for untouched source ranges and bounded current replacement bytes;
JavaScript combines source `Blob` slices and replacements without narrowing
`u64` coordinates or assuming an unchanged length. Portable-patch export
advances `PatchEncoder` one bounded step at a time and publishes only the
completed JSONL Blob. Cancellation, stale generations, and invalid source ranges
publish nothing. Export state and the resulting download stay owned by the
originating file session, so switching workers cannot adopt another document's
output. Both paths keep the original `File`, edit transaction, and input bytes
available.
Executable inspection frames carry the document generation, selected universal
member, and decoder overrides in a token. Record and target navigation rechecks
that token before changing cursor or history. PE resource strings use the same
token for separate raw-record and decoded-value navigation.
Read-only inspection and logical panels initially focus their summary or byte
content, keeping contextual shortcuts available without intercepting native
input/select editing. These content regions participate in the modal Tab loop;
explicitly focused form controls retain their own keyboard behavior.

Browser logical views do not duplicate decompression or packed-page codecs.
The worker starts and advances the shared compressed-section or linear-range
decoder in bounded steps. A review ticket binds the analysis token, document
generation, image, selected record, logical role, and exact logical focus.
Ready pages are immutable read-only snapshots. Logical offsets are never sent
to file navigation: only checked `FileRange` provenance can open raw metadata
or stored and packed payloads. Stored, packed, and zero-filled range parts stay
distinct, and zero-fill exposes no physical target. Cancellation drops the
decoder state; edits invalidate the ticket; decode errors preserve the analysis
records and raw navigation without publishing partial output. Devices
and Windows DLL extensions require separate native integrations. [Browser workflow](../web/README.md)

The [Wasm plugin runtime](adr/0008-wasm-plugin-runtime.md) keeps guest
execution in a detached runner and passes bounded snapshots and proposed bytes
across the editor boundary. The editor owns validation and commits only an
explicitly confirmed proposal through a revision-bound transaction.

## 7. Verification strategy

Use generated or permissively licensed fixtures with provenance. Store expected
bytes and addresses rather than distributing proprietary reference binaries.

| Level | Evidence |
| --- | --- |
| Core | Property tests for edit algebra, boundaries, address translation, undo and persistence |
| Backends | Known instruction encodings, invalid inputs, relative addressing, format fixtures |
| Application | Deterministic commands replayed against the same logical document |
| Terminal | PTY/ConPTY workflows and cell snapshots, including real key decoding |
| Browser | Import/edit/export and key translation tested in a browser harness |
| Performance | Sparse files beyond 4 GiB, bounded memory, first-screen timing, cancellation |
| Distribution | Unpack every required artifact, verify architecture, launch and edit a fixture |

Fuzz parsers, address arithmetic, decoder adapters, search patterns, document
operations, and the extension runtime. A panic is a failure, including in a native dependency boundary.
Compare architecture-neutral command results across hosts. Manual discovery is
useful, but repetitive validation must be automated.

The [fuzzing contract](fuzzing.md) separates routine deterministic seed replay
from bounded coverage-guided campaigns. Stateful editor cases compare against an
independent byte/history model and check rejected operations for mutation.
Parser and decoder failures retain raw access. CI records the tested source and
corpus identity, target, engine and resource budgets; a successful campaign is
bounded evidence, not a proof that arbitrary input is defect-free.

## 8. Implementation sequence and exit criteria

Each milestone is independently reviewable; it does not silently narrow the full
compatibility contract. The terminal application is the first user-facing product.

| Milestone | Deliverable | Exit evidence |
| --- | --- | --- |
| M0: executable plan | Rust workspace, command inventory, dependency ADRs, native CI and full target build feasibility | Fresh checkout checks; each target has a reproducible build strategy or an explicit blocker |
| M1: useful editor | Open, text/hex views, navigation, search, edits, discard/save, large-file access and terminal lifecycle | End-to-end edit scenario; exact output bytes; no whole-file allocation |
| M2: executable analysis | PE/ELF/Mach-O, x86 and ARM families, symbols, references, branches and headers | Shared fixture matrix, ARM64 Mac analyzing x86 PE, and the reverse |
| M3: instruction patching | Real textual ASM input, patch preview, address-aware encoding, undo/redo and block operations | Branch-encoding cases, oversized patch rejection, save/reopen round trips |
| M4: advanced parity | Remaining legacy formats, instruction-pattern search, macros, calculator, transforms, annotations and extension workflow | Every parity row has a status, tests, and documented platform exceptions |
| M5: full distribution | All required OS/CPU artifacts and functional WebAssembly terminal frontend | Complete release manifest and artifact smoke tests; no omitted mandatory leg |
| M6: improvements | Additional ISAs, richer diffs/patch export, automation and analysis features | Additive behavior with maintained compatibility scenarios |

Platform feasibility belongs in M0 even when an artifact is delivered in M5.
In particular, assembly backends, native C dependencies, FreeBSD AArch64, and WASM
must be investigated before they become expensive architectural commitments.

## 9. Early architectural decision records

The first implementation work should record concise ADRs for:

1. Text assembly engine, grammar, architecture coverage, licenses, and packaging.
2. Document storage, overwrite/insert/delete structure, persistence and recovery.
3. Input/keymap compatibility and terminal protocol fallback.
4. Format parser choice, legacy gaps, and malformed-input resource limits.
5. Full build matrix, FreeBSD ARM64 toolchain, minimum OS/libc versions, and WASM.

Use concrete experiments to settle these decisions. A dependency name alone is
not an implementation plan or proof of compatibility.

Implemented decisions: [bounded storage and saving](adr/0001-document-storage.md),
[terminal/input](adr/0002-terminal-input.md), and
[build-target strategies](adr/0003-build-targets.md). The
[analysis decision](adr/0004-analysis-backends.md) records selected readers and
decoders, concrete experiments, limits and the remaining text-assembly gate.
The [symbol decision](adr/0005-symbol-navigation.md) adds lazy bounded table
interpretation and target/record navigation without a new dependency.
The [pending-edit spill decision](adr/0017-pending-edit-spill.md) keeps the
pending overwrites beyond the memory bound and maps them across structural edits.
M0, M1 and M2 remain partial until their full exit criteria and affected platform
coverage are satisfied.
