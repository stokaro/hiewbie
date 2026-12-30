# 0007. Portable manifests and the Windows HEM ABI

> Packaging update: [ADR 0014](0014-single-file-hxe.md) supersedes this record's
> schema-version compatibility clauses. Current loaders accept only schema 4
> embedded in a single `.hxe`. Operations, key maps, commands, views and plugin
> ABI 1/2 retain their behavior. The old schema 1–3 files are no longer accepted.

> **Current state:** the defer decision below is historical.
> [ADR 0012](0012-windows-hem-helper.md) records the adapter that shipped later:
> the Windows x64 build hosts original x86 HEM DLLs in a separate 32-bit helper
> process for F11 and `--run-hem`. [ADR 0011](0011-portable-hem-runtime.md)
> accepts a narrow restricted-interpreter direction for other hosts; that
> portable runtime is not shipped yet (#516, #517). The portable plugin system
> grew past the version 1 interface described first: version 2 WebAssembly
> modules ([ADR 0008](0008-wasm-plugin-runtime.md)) and version 3 commands
> with plugin ABI 2 resident views ([ADR 0013](0013-integrated-plugin-workflows.md)).
> The rest of this record describes the state when it was decided.

The portable extension interface starts with a declarative version 1 manifest.
The host parses an explicitly selected local file and resolves one operation
from a closed list. The operation uses the active editor's normal command
and document APIs. The manifest supplies labels and an operation enum only.
A manifest cannot introduce code, request an OS capability, create a new
operation, or name a file for an operation to open.

The initial registration limit was 64 local entries per opened document,
each at most 1,024 bytes. Labels are printable ASCII and IDs must be unique. Invert reads
and stages at most 64 KiB in one overwrite. Its CPU work and temporary
allocations grow linearly up to that limit. Core transaction and read-only
validation still apply. Once dispatched, the small operation runs to
completion or returns an error. Closing the catalog or load prompt before
execution cancels without a document change. There is no separate plugin
process or cancellation protocol for this data-only interface. Annotation,
view and format hooks remain open under #82.

## Catalog capacity for portable packages

The CUBIN plugin (#1651) brought the repository to 65 portable packages,
including examples and key maps. The 65th registration failed even when
all packages were valid. The shared catalog now holds up to 80 local
entries per document. This leaves room for the other GPU tools while
keeping a fixed bound on registration and command lookup. The manifest,
Wasm, scan and per-call budgets still apply independently. The directory
test loads the full set together and the core test rejects entry 81.

## Windows HEM decision

The HIEW author documents a native Windows DLL initialized with a host gateway
callback and module handle. Supporting that API would also require the
gateway's layouts, calling conventions, capability/lifecycle behavior, and
inter-module calls. Adapting a module to the data-only manifest interface
described above requires expressing its operation as one of the built-in
operations. The investigation evaluated that route independently of the DLL ABI.
[HIEW author documentation](https://www.hiew.ru/hem.html)

Defer the HEM binary adapter and leave its capability unavailable. The
licensed HIEW copy inspected locally for this study has an x86 PE32
executable. Its bytes and any original module are excluded from the probe.
A same-architecture test pair succeeded and the two cross-width combinations
failed at the platform loader with `ERROR_BAD_EXE_FORMAT` (193). See the
[generated loader probe](../../experiments/hem-loader/README.md).
[Microsoft WOW64 documentation](https://learn.microsoft.com/en-us/windows/win32/winprog64/running-32-bit-applications)

| Host | Portable manifest | Original x86 HEM DLL |
| --- | --- | --- |
| Windows x86 process | Shared Rust semantics wherever the core builds | x86 DLL load demonstrated in WOW64 with a generated fixture. No gateway, no shipped x86 host |
| Windows x64 | Shared core | In-process x86 DLL load fails. A separate x86 host and versioned IPC would be needed |
| Windows ARM64 | Shared core | A native ARM64 process cannot serve the x86 ABI. An x86 helper would depend on OS emulation and needs its own runtime qualification |
| Unix native and browser | Shared core | Windows DLL execution has no adapter |

A future binary gateway would need explicit opt-in for specific modules and
same-architecture ABI qualification, then an isolated process with reduced
permissions, bounded IPC and an enforced runtime deadline. Gateway operations
would use validated ranges and host-owned transactions. Untrusted DLLs can run
code during load and can use OS APIs without calling the gateway, so a bounded
callback API alone cannot provide isolation. No gateway or proprietary
header, source, executable, or module is shipped. All probe C code is MIT
licensed and independently written against Win32 loader APIs.

## Follow-up direction for HEM and hiewbie plugins

The investigation in [#84](https://github.com/stokaro/hiewbie/issues/84)
deferred implementation of a Windows adapter. The later portable-runtime
research in [#159](https://github.com/stokaro/hiewbie/issues/159) accepts a
restricted interpreter direction and records its evidence and deliberately
deferred boundaries in [ADR 0011](0011-portable-hem-runtime.md). The product goal is still to run
existing Windows HEM modules without recompilation through a compatible host,
qualified for each supported architecture and gateway ABI. The loader evidence
and process boundaries above apply to that work.

A separate goal is a HEM-compatible API for rebuilding modules from source
on macOS, Linux, and FreeBSD. Preserve documented module-facing entry points,
host calls, data contracts, and behavior where possible. Platform-specific
code and build settings may need adaptation. The rebuilt module targets the
local platform and uses the compatible API. This API has yet to be designed
and implemented.

hiewbie's own cross-platform plugin system remains a separate direction.
The data-only manifests were its first supported extension workflow.
Version 2 manifests add WebAssembly analysis modules, which may propose edits
that the user reviews; ADR 0008 records their
[ABI and limits](0008-wasm-plugin-runtime.md#production-analysis-abi), and
ADR 0013 the version 3 commands and resident views.
The general-purpose API and catalog work are tracked in
[#82](https://github.com/stokaro/hiewbie/issues/82) and
[#83](https://github.com/stokaro/hiewbie/issues/83).
