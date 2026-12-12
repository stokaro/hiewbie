# ADR 0011: Restricted portable execution of original HEM modules

- Status: Proposed; completion blockers remain under #159
- Tracking: [#159](https://github.com/stokaro/hiewbie/issues/159)
- Production delivery: [#253](https://github.com/stokaro/hiewbie/issues/253)
- Previous decision: [ADR 0007](0007-extension-boundary.md)

## Candidate decision

The current candidate is a **restricted portable interpreter adapter** for
unchanged x86 PE32 HEM DLLs. The research uses the pure-Rust retrowin32
interpreter at revision
`7c9243072755da54054bcaa9e1351371af638ded` as a comparison candidate. That
revision is the upstream project's abandonment commit, not a maintained or
qualified production dependency. A final decision still needs the
service/import trace, static fixture boundary, selected-backend measurements,
dependency audit, and open implementation ownership listed below. Keep it
outside the normal editor dependency graph.

The first profile is explicitly limited to PeEntryPointHere 1.05 and XorBlock
1.00 and the HEM/Win32 services their recorded scenarios exercised. Adding a
module requires an identified artifact, a declared service profile, original
module replay, transaction and failure tests, and target-specific evidence.
Unknown services fail visibly. The adapter does not grant arbitrary files,
network, processes, devices, console, GUI, dynamic libraries, HEM-to-HEM calls,
managed runtimes, or scripting engines merely because a DLL requests them.

Defer static x86-to-Wasm translation. The pinned ARET route failed at its
shared WASI runtime before producing a Wasm artifact. The pinned Theseus
browser example ran, but it did not translate a HEM DLL or exercise the HEM
callback ABI. Reconsider translation only when a pinned tool can run the
generated ABI fixture and one original module through the same review and
failure contract without binary-specific patches.

Retain Unicorn 2.1.4 only as a development oracle. Its independent probe shows
that batching ordinary host calls is effective, but Unicorn is GPLv2, uses a
native library, has no qualified browser path here, and trapped when the test
sandbox denied its macOS cache-line query. It is not selected for an MIT
hiewbie distribution.

This ADR does not yet accept a direction or make a feature claim. Native and
browser hiewbie continue to report original HEM loading as unavailable.

## Evidence

The experiment separates four claims:

1. Independently generated PE32 hosts and DLLs validate lifecycle, packed
   structures, `_cdecl` callbacks, 64-bit document offsets, relocation, and
   retained guest state.
2. The unchanged original PeEntryPointHere and XorBlock DLLs perform useful
   operations through the fixture gateway. Accepted, canceled, and read-only
   cases have independently expected complete byte results.
3. The shared editor consumes only a reviewed proposal bound to document
   identity, revision, original bytes, and granted ranges. Approval is one
   Undo/Redo command; rejection, cancellation, stale replies, failure, and
   read-only mode change nothing.
4. Native and browser execution are separate. A native interpreter result is
   not a browser result, and a Wasm artifact that requires JavaScript imports
   is not an import-free Wasmi plugin.

The exact probe commands, source revisions, hashes, traces, and limitations are
in the [HEM experiment](../../experiments/hem-loader/README.md). Original HIEW
and HEM binaries are not stored in the repository or CI artifacts.

### Route outcomes

| Route | Executed evidence | Decision |
| --- | --- | --- |
| ARET static translation | All seven upstream fixtures reached C compilation and failed at the pinned shared WASI runtime (`pwd.h` and `popen` boundary); no Wasm module was produced | Defer |
| Theseus static translation | Its previously translated WinAPI example printed `hello` in Chromium 159; no HEM DLL translation or callback ABI result | Defer |
| retrowin32 pure-Rust interpreter | Generated HEM ABI fixture, unchanged PeEntryPointHere and XorBlock, native hosts and Chromium worker | Comparison candidate; production qualification remains open |
| Unicorn 2.1.4 | Unchanged PeEntryPointHere on macOS arm64 and Linux x86-64 through six implemented gateway operations; an accepted run makes seven calls | Development oracle only |

### Original-module results

At each positive host, PeEntryPointHere changed only the generated PE entry
point from RVA `0x1000` to `0x1010` in the retrowin32 replay. XorBlock changed
the four-byte marked block with ASCII mask `A`. Decline/cancel and write-denial
cases preserved every byte. Machine-readable native macOS, Linux, and Chromium
worker records agreed for the retrowin32 cases. The experiment README also
records a Windows WOW64 reference run, but its raw output was not retained, so
this ADR does not use it as cross-host agreement evidence. The independent
Unicorn probe uses a separately generated document and changes only the entry
point from RVA `0x1000` to `0x1040`.

The shared-editor replay starts from a logical snapshot containing pending
edits. It accepts a PE-header write outside the current section and a bounded
marked-block write, but only within the host grant. Twenty browser fault cases
publish no proposal and retire their review tickets; a fresh worker must then
produce the validated normal result.

### Experimental HEM service matrix

This matrix covers all 24 meaningful gateway services in SDK 0.54 plus the
reserved null service. “Fixture exact” means exact only within the generated,
bounded document model. “Scripted” or “no-op” is an emulation difference, not
compatibility. Unlisted behavior is never inferred from a zero return value.

| ID | HEM gateway service | Experimental behavior | Evidence status |
| ---: | --- | --- | --- |
| 0 | `Null` | Fixture rejects it with `-1` | Denied by code; not dynamically reached |
| 1 | `GetData` | Returns bounded synthetic or shared-editor snapshot metadata with 64-bit fields | Fixture exact; both original modules reached it |
| 2 | `GetHem2HemGate` | Fixture rejects it with `-1` | Deferred; no inter-module runtime evidence |
| 3 | `GetMemory` | Returns one bounded 256-byte guest buffer; zero, repeated, and oversized requests fail with `-1` | Fixture-limited; XorBlock reached it |
| 4 | `FreeMemory` | Releases only that exact buffer; foreign pointers fail with `-1` | Fixture-limited; XorBlock reached it |
| 5 | `FileOpenForWrite` | Grants staged writes or returns `-17` in the read-only case | Fixture exact; both original modules reached it |
| 6 | `FileRead` | Copies only a checked range from the private staged document; bad ranges and pointers return `-1` | Fixture exact; both original modules reached it |
| 7 | `FileWrite` | Updates only the private staged document and returns zero; bad range, pointer, or grant returns `-1` | Fixture exact; both original modules reached it |
| 8 | `Message` | Native fixtures use a compile-time reply; the browser suspends one worker prompt for a scripted host reply | Emulated with a documented difference; PeEntryPointHere reached it |
| 9 | `Window` | Fixture rejects it with `-1` | Deferred; not dynamically reached |
| 10 | `Menu` | Fixture rejects it with `-1` | Deferred; not dynamically reached |
| 11 | `GetString` | Fixture rejects it with `-1` | Deferred; not dynamically reached |
| 12 | `MessageWaitOpen` | Fixture returns zero without opening or updating a wait UI | Simulated success; XorBlock reached it |
| 13 | `MessageWaitClose` | Fixture returns zero without closing or updating a wait UI | Simulated success; XorBlock reached it |
| 14 | `IsKeyBreak` | Fixture always returns zero instead of polling host input | Simulated success; XorBlock reached it |
| 15 | `SetErrorMsg` | Fixture rejects it with `-1` | Deferred; not dynamically reached |
| 16 | `GetStringDual` | Native fixtures use compile-time ASCII `A` or cancellation; the browser suspends one scripted prompt | Emulated with a documented difference; XorBlock reached it |
| 17 | `GetFilename` | Fixture rejects it with `-1` | Deferred; not dynamically reached |
| 18 | `ReallocMemory` | Fixture rejects it with `-1` | Deferred; not dynamically reached |
| 19 | `MarkBlock` | Fixture rejects it with `-1` | Deferred; not dynamically reached |
| 20 | `Names` | Fixture rejects it with `-1` | Deferred; not dynamically reached |
| 21 | `Global2Local` | Maps only the generated PE section range; outside addresses fail | One direction reached by PeEntryPointHere; generated round-trip only |
| 22 | `Local2Global` | Maps only the generated PE section range; outside addresses fail | Generated round-trip only |
| 23 | `Find` | Fixture rejects it with `-1` | Deferred; not dynamically reached |
| 24 | `ColorMarker` | Fixture rejects it with `-1` | Deferred; not dynamically reached |

The generated ABI fixture separately covers initialization and unload, packed
structures, `_cdecl` callbacks, retained globals, relocation, and two 64-bit
gateway round trips. The original modules also set a reload return flag. The
fixture records it, but only the shared-editor test scaffolding proves that a
canceled or rejected review does not apply the staged bytes. Static Win32
imports outside the calls dynamically reached by these scenarios remain
unqualified even when the interpreter supplies a shim.

### Static Win32 import classification

XorBlock imports 50 named `KERNEL32.dll` symbols. Inspection of the exact
retrowin32 revision finds ordinary, non-`todo!` handlers for 43 names and seven
handlers that still panic through `todo!()`:

| Panic-stub import | Consequence |
| --- | --- |
| `TerminateProcess` | A guest call can terminate the interpreter path through an unhandled stub |
| `GetOEMCP` | Locale initialization may reach an unimplemented code-page query |
| `RtlUnwind` | Exception unwinding is unimplemented |
| `LCMapStringA`, `LCMapStringW` | Locale string mapping is unimplemented |
| `GetStringTypeA`, `GetStringTypeW` | Locale character classification is unimplemented |

This is a static source classification, not a dynamic call trace. The complete
import names remain in `inventory-observed.json`; none of the 50 are called
dynamically qualified until the original-module replay records which imports
were actually reached and proves that every reached handler returns without a
panic or unsupported shortcut.

### Host matrix

| Host | Interpreter evidence | Other evidence | Status for this decision |
| --- | --- | --- | --- |
| macOS arm64 | retrowin32 native and Chromium 159 worker passed both modules | Unicorn native passed PeEntryPointHere | Executed research |
| Linux x86-64 | retrowin32 native passed both modules | Unicorn native passed PeEntryPointHere | Executed research |
| Windows x86 under WOW64 on x64 | README reports that the generated native host passed both modules; machine-readable output was not retained | Platform loader baseline | Provisional ABI reference only |
| Browser | Chromium 159 worker passed both modules through a JavaScript-importing Wasm artifact | Wasmi validation passed; empty instantiation failed on imports | Executed browser research |
| macOS x86-64 | None | None | Untested |
| Windows x64 portable interpreter | None | Native WOW64 result is not this route | Untested |
| Windows arm64 | None | None | Untested |
| Linux arm64 / RISC-V | None | None | Untested |
| FreeBSD x86-64 / arm64 | None | None | Untested |

An untested row remains part of #253 qualification. It is not silently removed
because a dependency or hosted runner lacks support.

## Required production adapter and transaction boundary

The current shared-editor replay is test scaffolding for the contract below,
not an implemented product adapter. In particular, it checks document
identity, revision, original bytes, grants, limits, and read-only state, but it
does not yet authenticate or bind a module identity. The following paragraphs
are production requirements rather than present-tense capability claims.

The interpreter must own 32-bit guest addresses, module globals, Win32 handles,
the PE image, stack, heap, and callbacks. No guest pointer crosses into Rust or
JavaScript as a host pointer. The adapter decodes each one-byte-packed request,
validates its version and size, then copies only bounded values or buffers.
Document offsets remain 64-bit.

Each invocation must read one immutable logical document revision, including
pending editor changes, and writes into a private read-your-writes view. The
guest can propose changes but cannot publish them. The host validates the
module identity, ticket, document identity and revision, grant, original bytes,
limits, and read-only state before presenting the review. User approval applies
all effective bytes as one ordinary editor transaction. Navigation, reload,
names, comments, colors, and UI effects need separate typed proposals; a reload
flag cannot commit a canceled write.

The browser fixture demonstrates one scripted interactive prompt by suspending
guest progress in a worker and asking through a host-owned dialog. Native
fixtures use compile-time replies instead of an interactive suspension. Nested
callbacks and multiple prompts within one invocation remain untested. A
production adapter must separate prompt wait time from active execution time,
reject a late reply to a retired worker or ticket, and retain module state only
within an explicit instance. Worker termination must reset it. Document
rollback must not pretend to roll back module globals.

## Decision blockers

The portable runtime decision remains open until all of these are recorded:

- Run the generated HEM ABI DLL through the pinned ARET and Theseus translators
  and retain the first tool-owned failure for each route. Upstream example
  failures do not establish the HEM-specific boundary.
- Classify every original-module Win32 import against the exact interpreter
  revision, then retain a dynamic call trace. A supplied shim is not qualified
  merely because it links, and a panic stub must be reported as unsupported.
- Retain machine-readable Windows WOW64 output before using Windows in an
  agreement claim.
- Measure the retrowin32 candidate's cold initialization, warm p50/p95, peak
  RSS, build time, and browser memory on the tested platforms.
- Audit the exact Cargo feature and license graph, including the implications
  of building from an abandoned upstream revision.
- Generate the compact checked-in evidence from retained raw reports or a
  deterministic reducer instead of manually condensing it.
- Assign open implementation ownership for the portable backend and browser
  worker; the native Windows host issue alone is not that ownership.
- Exercise nested callbacks and more than one interactive prompt before
  claiming the suspension contract is complete.

## Enforced experimental limits

The native fixture supervisor uses a 15-second process deadline, 500,000 guest
steps, and 64 KiB of combined output. The browser worker separates an eight-
second initialization budget, 15 seconds of active execution, five seconds of
prompt wait, 500,000 guest instructions, 64 KiB of combined output/logging,
4 KiB of returned diagnostics, 64 KiB per virtual file, 192 KiB of aggregate
reads, and 32 open callbacks. Its Wasm memory maximum is 320 MiB.

These are experiment limits, not automatically sufficient production limits.
The browser artifact is 2,075,504 bytes and used about 258 MiB of Wasm linear
memory in the six original-module cases. A 2 MiB `REP STOSB` also demonstrates
that an instruction counter does not bound host work. #253 must add aggregate
memory/copy/work accounting, smaller guest memory, malformed relocation/import
coverage, callback depth, teardown, browser process measurements, and target
packaging before enabling the adapter.

The Unicorn oracle maps 144 KiB of guest memory. With ordinary gateway calls
handled inside the callback, 200 warm PeEntryPointHere operations at each base
had p50 0.434–0.437 ms on macOS and 0.416–0.449 ms on Linux. Peak process RSS
was 34.3 MB and 35.7 MB. These measurements include Python and the emulator,
exclude real UI and disk I/O, and have no native Windows timing baseline.

## Licensing and provenance

retrowin32's top-level repository at the inspected revision declares
Apache-2.0. That revision is the upstream abandonment commit, and this research
has not yet audited the exact enabled Cargo feature graph and every transitive
license. The browser experiment uses an explicit external patch and does not
add its source or binary to a hiewbie release. A production fork or extraction
needs the exact dependency audit, file-level provenance, retained notices, an
alteration statement, and target-specific notice inventory.

Unicorn is GPLv2 and remains an external development tool. pefile 2024.8.26 is
MIT and is used only by the opt-in inventory and Unicorn probes. ARET and
Theseus are external research inputs with their own dependency graphs; their
licenses do not transfer to hiewbie's independently written fixtures.

Original modules retain their authors' terms. Public download does not establish
redistribution permission. Replays accept user-supplied paths, verify exact
hashes, and retain only metadata and independently generated expected results.

## Production follow-up ownership

- #253 currently owns the native Windows host and shared request/reply protocol.
  It does not own a portable interpreter backend or a browser worker.
- #83, #97, #250, #82, #96, and #98 are already closed and therefore cannot be
  cited as open implementation owners. Their completed contracts remain inputs
  that any future runtime must preserve.
- Open portable-backend and browser-worker owners must be linked before this
  ADR can be accepted. Creating placeholder issues without active, testable
  implementation scope would not satisfy that requirement.

#159 remains open for the research decision. It does not close or imply
completion of #253 or any future portable/browser implementation issue.

## Consequences

- Useful unchanged original HEM execution is demonstrated without Windows,
  Wine, Rosetta, or a full guest OS on the tested macOS, Linux, and browser
  paths.
- The candidate direction would reuse one portable pure-Rust CPU/PE foundation
  and one host-owned transaction model. It would not reproduce original HIEW
  UI.
- Static conversion remains available for future reconsideration but is not a
  dependency of production HEM work.
- The initial compatibility claim stays narrow and module/service-specific.
  Unsupported modules remain visible with actionable diagnostics.
- No production capability status changes until the implementation follow-up
  passes its own acceptance and release gates.
