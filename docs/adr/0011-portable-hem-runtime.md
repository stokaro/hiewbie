# ADR 0011: Restricted portable execution of original HEM modules

- Status: Accepted for implementation follow-up; no production HEM runtime yet
- Tracking: [#159](https://github.com/stokaro/hiewbie/issues/159)
- Production delivery: [#253](https://github.com/stokaro/hiewbie/issues/253)
- Previous decision: [ADR 0007](0007-extension-boundary.md)

## Decision

Proceed with a **restricted portable interpreter adapter** for unchanged x86
PE32 HEM DLLs. Use the pure-Rust retrowin32 interpreter at revision
`7c9243072755da54054bcaa9e1351371af638ded` as the qualified reference backend
for the first implementation. Keep it outside the normal editor dependency
graph until #253 accepts a maintained fork or extraction, a smaller memory
model, packaging notices, and the remaining target evidence.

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

This ADR accepts a direction, not a feature claim. Native and browser hiewbie
continue to report original HEM loading as unavailable until #253 completes
the production boundary and required platform qualification.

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
| retrowin32 pure-Rust interpreter | Generated HEM ABI fixture, unchanged PeEntryPointHere and XorBlock, native hosts and Chromium worker | Reference backend for restricted implementation |
| Unicorn 2.1.4 | Unchanged PeEntryPointHere on macOS arm64 and Linux x86-64 through six gateway calls | Development oracle only |

### Original-module results

At each positive host, PeEntryPointHere changed only the generated PE entry
point from RVA `0x1000` to `0x1010` in the retrowin32 replay. XorBlock changed
the four-byte marked block with ASCII mask `A`. Decline/cancel and write-denial
cases preserved every byte. Native macOS and Linux, Windows WOW64 reference,
and Chromium worker traces agreed for the retrowin32 cases. The independent
Unicorn probe uses a separately generated document and changes only the entry
point from RVA `0x1000` to `0x1040`.

The shared-editor replay starts from a logical snapshot containing pending
edits. It accepts a PE-header write outside the current section and a bounded
marked-block write, but only within the host grant. Twenty browser fault cases
publish no proposal and retire their review tickets; a fresh worker must then
produce the validated normal result.

### Initial HEM service profile

This matrix describes only the calls exercised by the two original modules in
the research fixtures. It is not a claim that the production adapter already
implements them.

| HEM gateway service | Research behavior | Initial profile |
| --- | --- | --- |
| `GetData` | Returns the synthetic or shared-editor snapshot metadata, including 64-bit length, cursor, and block fields | Supported by both modules |
| `GetMemory` / `FreeMemory` | Allocates and releases bounded guest memory; invalid, zero, repeated, oversized, and foreign-pointer requests fail | Supported for XorBlock |
| `FileOpenForWrite` | Grants or denies staged write access without opening host storage | Supported by both modules |
| `FileRead` / `FileWrite` | Copies bounded data through the private read-your-writes view; writes outside the explicit host grant fail | Supported by both modules |
| `Message` | Suspends for a host-owned yes/no reply; cancel is distinct from failure | Supported for PeEntryPointHere |
| `GetStringDual` | Suspends for a host-owned ASCII/hex reply; cancel returns no input | Supported for XorBlock |
| `WaitOpen` / `WaitClose` | Records the bounded wait lifetime; prompt waiting uses a separate deadline | Supported for XorBlock |
| `KeyBreak` | Returns the scripted cancellation state | Supported for XorBlock |
| `Global2Local` / `Local2Global` | The generated fixture covers both directions; the original PeEntryPointHere trace reaches its required direction and rejects addresses outside the generated PE section | One original-module direction plus generated round-trip |
| Reload return flag | Recorded as a proposed effect; cancellation cannot commit it | Supported by both modules |
| Menus, windows, names, comments, colors, search, navigation, and HEM-to-HEM calls | No positive runtime evidence in this profile | Deferred to #253 |
| Arbitrary filesystem, network, processes, devices, console, GUI, dynamic DLL loading, managed runtimes, and scripting engines | Not granted by the adapter profile | Denied unless a later module profile explicitly qualifies them |

The generated ABI fixture separately covers initialization and unload, packed
structures, `_cdecl` callbacks, retained globals, relocation, and two 64-bit
gateway round trips. Static imports outside the calls dynamically reached by
these scenarios remain unqualified even when the interpreter supplied a shim.

### Host matrix

| Host | Interpreter evidence | Other evidence | Status for this decision |
| --- | --- | --- | --- |
| macOS arm64 | retrowin32 native and Chromium 159 worker passed both modules | Unicorn native passed PeEntryPointHere | Executed research |
| Linux x86-64 | retrowin32 native passed both modules | Unicorn native passed PeEntryPointHere | Executed research |
| Windows x86 under WOW64 on x64 | Generated native host passed both modules | Platform loader baseline | ABI reference only |
| Browser | Chromium 159 worker passed both modules through a JavaScript-importing Wasm artifact | Wasmi validation passed; empty instantiation failed on imports | Executed browser research |
| macOS x86-64 | None | None | Untested |
| Windows x64 portable interpreter | None | Native WOW64 result is not this route | Untested |
| Windows arm64 | None | None | Untested |
| Linux arm64 / RISC-V | None | None | Untested |
| FreeBSD x86-64 / arm64 | None | None | Untested |

An untested row remains part of #253 qualification. It is not silently removed
because a dependency or hosted runner lacks support.

## Adapter and transaction boundary

The interpreter owns 32-bit guest addresses, module globals, Win32 handles,
the PE image, stack, heap, and callbacks. No guest pointer crosses into Rust or
JavaScript as a host pointer. The adapter decodes each one-byte-packed request,
validates its version and size, then copies only bounded values or buffers.
Document offsets remain 64-bit.

Each invocation reads one immutable logical document revision, including
pending editor changes, and writes into a private read-your-writes view. The
guest can propose changes but cannot publish them. The host validates the
module identity, ticket, document identity and revision, grant, original bytes,
limits, and read-only state before presenting the review. User approval applies
all effective bytes as one ordinary editor transaction. Navigation, reload,
names, comments, colors, and UI effects need separate typed proposals; a reload
flag cannot commit a canceled write.

Interactive HEM calls suspend guest progress and ask through a host-owned
dialog. Prompt wait time is separate from active execution time. A late reply
to a retired worker or ticket is rejected. Module state normally persists only
within an explicitly retained instance; worker termination resets it. Document
rollback never pretends to roll back module globals.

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

retrowin32 at the inspected revision is Apache-2.0. The browser experiment uses
an explicit external patch and does not add its source or binary to a hiewbie
release. A production fork or extraction needs file-level provenance, retained
notices, an alteration statement, and target-specific notice inventory.

Unicorn is GPLv2 and remains an external development tool. pefile 2024.8.26 is
MIT and is used only by the opt-in inventory and Unicorn probes. ARET and
Theseus are external research inputs with their own dependency graphs; their
licenses do not transfer to hiewbie's independently written fixtures.

Original modules retain their authors' terms. Public download does not establish
redistribution permission. Replays accept user-supplied paths, verify exact
hashes, and retain only metadata and independently generated expected results.

## Production follow-up ownership

- #253 owns the maintained loader/interpreter, HEM and Win32 service profile,
  process/worker isolation, editor transaction/UI bridge, original-module
  qualification, packaging, diagnostics, and remaining host matrix.
- #83 supplies the already completed common F11 discovery and diagnostic
  workflow; #253 must add the legacy execution class without weakening it.
- #97 supplies the packaging provenance gate; any selected backend must enter
  the target-specific inventory before distribution.
- #250 remains the compatibility corpus and source/dependency inventory.
- #82 and #96 remain the portable Wasm API and browser-editor owners. A legacy
  DLL adapter does not become the version 2 plugin ABI.
- #98 remains the complete release-candidate qualification gate.

This decomposition avoids creating placeholder issues that do not reduce the
current parity backlog. #159 closes the research decision only; it does not
close or imply completion of #253.

## Consequences

- Useful unchanged original HEM execution is demonstrated without Windows,
  Wine, Rosetta, or a full guest OS on the tested macOS, Linux, and browser
  paths.
- The selected direction reuses one portable pure-Rust CPU/PE foundation and
  one host-owned transaction model. It does not reproduce original HIEW UI.
- Static conversion remains available for future reconsideration but is not a
  dependency of production HEM work.
- The initial compatibility claim stays narrow and module/service-specific.
  Unsupported modules remain visible with actionable diagnostics.
- No production capability status changes until the implementation follow-up
  passes its own acceptance and release gates.
