# Portable HEM self-modifying code at DLL detach

The public PE_RWE 1.00, PE_TAILS 1.00, and PE_HINTS 1.00 modules pinned in the
[corpus](corpus.json) completed their requested edit but sometimes reported a
guest out-of-bounds error during `DLL_PROCESS_DETACH`. The earlier
[bounded-block change](portable-unload-711.md) made that error visible instead
of spending five seconds decoding zero-filled memory. The failing stage was
separate from the verified output bytes.

A local macOS arm64 diagnostic run traced PE_TAILS. Its packed DLL entry starts
with `EB 06`, a jump over a direct call to the original DLL entry. During
`DLL_PROCESS_ATTACH`, the unpacker replaces the jump with `90 90` and converts
saved relative addresses to absolute addresses. On detach, guest memory had
`90 90` at the entry, but retrowin32 reused the block decoded from `EB 06`.
That ran the unpacker again. With the module loaded at `0x00210000`, a pointer
at `0x00215900` changed from `0x002170B4` to `0x004270B4`; the following
indirect call targeted unmapped memory. Loading at the preferred
`0x10000000` base without loader relocation reproduced the same error: the
pointer changed from `0x100070B4` to `0x200070B4`. The second addition of the
image base came from the stale decoded entry jump, rather than a missing
initial PE relocation.

The [retrowin32 fix](https://github.com/stokaro/retrowin32/pull/18) is pinned
at `24c759f14e7c25ffb24bc3e6a78824d69d8ff795`. It revalidates every
cached basic block against the guest bytes before reuse. Its
redistributable x86 tests change both an entry jump and a later instruction
inside a cached block. The fix is general to self-modifying x86 code; it does
not identify or special-case HEM files.

A local debug build using that pin and the normal 64 MiB guest-memory
policy ran each of the three exact public modules on the generated PE32 input:

| Module | Initial Escape | Read-only denial | Accepted edit |
| --- | --- | --- | --- |
| PE_RWE | Returned, no teardown note | Returned, no teardown note | Returned, no teardown note |
| PE_TAILS | Returned, no teardown note | Returned, no teardown note | Returned, no teardown note |
| PE_HINTS | Returned, no teardown note | Returned, no teardown note | Returned, no teardown note |

All nine local source files remained unchanged. The accepted runs returned
result `0`; the denied runs returned result `-1`. The qualification replay
also requires no teardown notes on these paths, so a later decoder regression
cannot be mistaken for a successful module result. The paired output-byte and
dialog comparisons remain in the individual module records. The full
nineteen-profile replay at the merged engine pin passed on macOS arm64, and
the reached-operation record changed only its engine revision. This local run
does not establish the behavior on other host architectures or operating
systems.
