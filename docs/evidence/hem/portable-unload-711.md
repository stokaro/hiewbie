# Portable HEM teardown after bounded x86 decoding

The public PE_RWE 1.00 and PE_TAILS 1.00 artifacts pinned in the
[corpus](corpus.json) reached a five-second portable-child unload timeout after
an initial Escape and after accepted edits on macOS arm64. The completed
module result and reviewed bytes were correct, but the child spent the full
deadline at teardown. The same generated PE32 input and exact artifacts were
used to isolate the delay.

During `DLL_PROCESS_DETACH`, the guest enters zero-filled memory. The old
retrowin32 instruction cache decoded the remaining straight-line region as
one block before returning to `Machine::run()`. While decoding, the machine
could not check its instruction limit or return to the child's deadline.
[retrowin32 PR #17](https://github.com/stokaro/retrowin32/pull/17) bounds each
decoded block to 256 instructions and has a machine-level regression that
proves a long zero-filled run can be stopped by the instruction limit. The
hiewbie pin is the merged, exact-head-tested fork commit
`c3fc0c3bd59a2c701c36bb13516fcd77eb85ab31`.

One local macOS arm64 debug-build run with that pin measured:

| Module | Escape | Read-only denial | Accepted edit | Teardown observation |
| --- | ---: | ---: | ---: | --- |
| PE_RWE | 0.206 s | 0.205 s | 0.228 s | Out-of-bounds note on denied paths; accepted edit unloaded without a note |
| PE_TAILS | 0.207 s | 0.208 s | 0.225 s | Out-of-bounds note during teardown on all three paths |
| PE_HINTS | 0.212 s | 0.212 s | 0.234 s | Out-of-bounds note during teardown on all three paths |

Each denied path left the generated source unchanged and published no output
copy. Each accepted path left the source unchanged and returned the reviewed
copy. The same child protocol, resource limits, and host authority applied.
The exact output-byte comparisons for PE_RWE and PE_TAILS remain in the
[qualification replay](portable-qualified-traces.json), and PE_HINTS is checked
by the [macOS arm64 corpus run](corpus-results/macos-arm64.json). The reported
out-of-bounds teardown errors are **not** clean unloads and are tracked by
[#714](https://github.com/stokaro/hiewbie/issues/714). This record verifies
that the generic five-second timeout is gone and the specific failing stage
is visible; it does not establish a performance guarantee on other hosts.

The later [self-modifying-code investigation](portable-self-modifying-714.md)
identified why the out-of-bounds error appeared. This table remains the
measured state of the earlier `c3fc0c3b` pin, not the current clean-unload
qualification.
