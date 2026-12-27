# Portable HEM frontend qualification

The original-module cases use PeEntryPointHere 1.05 and XorBlock 1.00. The browser
archive verifier pins their SHA-256 digests and uses the same generated input as
the terminal replays. The PE entry point moves to RVA `0x1100` from file offset
`0x500`. XorBlock applies mask `FF` to the half-open range `0x10..0x20`.

| Frontend | Execution evidence |
| --- | --- |
| macOS ARM64 and x86-64 | Both hosted jobs at `5a1b3186` passed the original-module F11 checks and the tracked portable replays. See the [ARM64 job](https://github.com/stokaro/hiewbie/actions/runs/52111365745/job/161140304027) and [x86-64 job](https://github.com/stokaro/hiewbie/actions/runs/52111365745/job/161140304050). |
| Linux x86-64 | The verified v0.1.0 release package ran both modules from F11 with its adjacent helper on Linux 6.18.64 and glibc 2.41. Apply, Undo and Redo copies matched the independent byte expectations. Both source files were unchanged. |
| FreeBSD amd64 | The verified v0.1.0 release package produced the same F11 results on FreeBSD 14.5 in an offline QEMU 8.2.2 TCG VM. The editor ran as an unprivileged user with the packaged helper. |
| Chromium | The opt-in package runs the original DLLs through the dedicated worker. The packaged replays cover exact bytes, review and Undo/Redo, cancellation, a discarded proposal, a switch to another file, a stall and worker recovery. The standard package completed its Chromium 156 replay without the HEM worker. |

The two terminal runs produced these copy digests. Undo copies had the source
digests. Redo copies had the Apply digests.

| Input | Source SHA-256 | Apply SHA-256 |
| --- | --- | --- |
| Generated PE32 | `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829` | `3810114827cf61c32a0aa81c3a14bf959c6c99e21ed36aaa4e6584ad2c48101e` |
| Bytes 00 through FF | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | `54692e6048b75b345a1ee51b9d8b5cafb2788d3f48a33a55bdfe94fd25cbfdb7` |

The [browser smoke replay](../../../scripts/hem_browser_smoke.mjs) exercises
the hosted response headers and checks that the original HEM Wasm imports
only the copied gateway exchange and notification. The
[browser workflow](../../../.github/workflows/web.yml) builds the
[question fixture](../../../tests/fixtures/hem_browser_questions.rs). Its
menu line requires a nested GetData call to observe the 256-byte document.
The host then accepts the first question and cancels the second question.

The [browser session tests](../../../crates/hiewbie-web/src/session/hem.rs)
cover overlapping writes, read-your-writes, read-only refusal, no-op output,
discarded and invalid output, and stale replies after reopening a document.
The shared [portable runtime tests](../../../crates/hiewbie-hem-portable/src/lib.rs)
cover malformed images, unsupported imports and operations, execution and
allocation limits, partial staged work, and a clean successor.

The [metrics record](browser-frontend-metrics-517.json) pins the archive, Wasm
module, build and Chromium version. It measures initialization, warm prompt
latency, cancellation, process-tree RSS, linear memory and gateway traffic.
Set `HIEWBIE_HEM_BROWSER_METRICS` to a report path when running the browser
smoke script directly to reproduce those measurements. The instrumentation
is used only for the metrics run.

The complete original-module corpus has its own
[per-variant platform records](../../hem-corpus-results.md). The Unix terminal
replay above covers the two reference DLLs.
