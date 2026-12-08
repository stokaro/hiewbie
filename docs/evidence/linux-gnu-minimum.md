# Linux GNU minimum-runtime replay

On 2026-12-08, packages from source revision
`52b0060ed93dadbabec5b9774136ff50fb6e3a2e` passed the selected Linux GNU
baseline on x64 and ARM64. Each full-system QEMU 6.2.0 guest booted Ubuntu
Base 22.04.5, kernel `5.15.0-203-generic`, and glibc 2.35. The x64 builder
used Rust 1.100.1, GCC 11.4.0, and the architecture-specific Jammy GNU
sysroots. The ARM64 build used the Jammy cross linker.

| Target | Executable SHA-256 | Archive SHA-256 |
| --- | --- | --- |
| `x86_64-unknown-linux-gnu` | `878b0ad8327135dea7154ba5b0f7eda1d260d676a17913210a9f5ba212521b7b` | `678d899eaa68969fd712df04d1ba027793dc31573f513c3c8a172a6dbd562d38` |
| `aarch64-unknown-linux-gnu` | `9514b458509463f05bd2776fd3e481d949f315515a7f63d11eafbc6cdf9432fa` | `abce7aa6f019e1cd3983a86d4acc89b57484488e9c27a6d0e81e8c63ded79a7e` |

Both guests ran the executable extracted from the package. The replay checked
its identity, startup, version, help, file opening, branch navigation, editing,
exact saved bytes, reopening, cancellation, terminal restoration, x86 decoding,
and a file offset beyond 4 GiB. `xtask validate-evidence` and `xtask
verify-package` accepted both results. ARM64's first attempt exceeded the PTY
startup deadline before emitting terminal output. A fresh guest with the same
package passed with the same deadlines.

This evidence covers the exact packages and guest PTY scenarios. Physical
terminal application and transport coverage is recorded in the
[terminal input ADR](../adr/0002-terminal-input.md). See the
[replay commands](../development-workflow.md#minimum-linux-gnu-runtime-replay).
