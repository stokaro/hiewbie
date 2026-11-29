# 0007. Portable manifests and the Windows HEM ABI

The portable extension interface starts with a declarative version 1 manifest.
The host parses an explicitly selected local file and resolves one operation
from a closed list. The operation uses the active editor's normal command
and document APIs. The manifest supplies labels and an operation enum only.
A manifest cannot introduce code, request an OS capability, create a new
operation, or name a file for an operation to open.

Registration is capped at 16 local entries per opened document, each at most
1,024 bytes. Labels are printable ASCII and IDs must be unique. Invert reads
and stages at most 64 KiB in one overwrite. Its CPU work and temporary
allocations grow linearly up to that limit. Core transaction and read-only
validation still apply. Once dispatched, the small operation runs to
completion or returns an error. Closing the catalog or load prompt before
execution cancels without a document change. There is no separate plugin
process or cancellation protocol for this data-only interface. Annotation,
view and format hooks remain open under #82.

## Windows HEM decision

The HIEW author documents a native Windows DLL initialized with a host gateway
callback and module handle. Supporting that API would also require the
gateway's layouts, calling conventions, capability/lifecycle behavior, and
inter-module calls. A portable source adaptation requires a rewrite to the
portable operation contract. It confers no original DLL ABI compatibility.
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
