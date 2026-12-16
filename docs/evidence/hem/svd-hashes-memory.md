# Hashes 1.02 file buffer on the portable backend

The public `.SVD.` rebuild of Fernando Mercês's Hashes 1.02 is the
[`svd-hashes` corpus variant](corpus.json). Its exact `hashes.hem` bytes are
identified by the manifest, not by a name or version string. The Windows x64
Hyper-V helper [passed the block and complete-file scenarios](corpus-results/windows-x64-hyperv.json)
on the corpus-generated inputs. Before this correction, both macOS portable
backends passed the 16-byte block but showed `Memory allocation error` when
hashing the complete generated PE32 file.

A diagnostic-only gateway note measured that the file path calls HEM
`GetMemory` with `4,194,304` bytes. The old 64 KiB gateway heap cannot serve
that request. The portable runtime now reserves a separate, zeroed guest
mapping of at most 8 MiB and at most one quarter of the selected guest-memory
budget. A generated runtime test checks the four-megabyte allocation and the
smallest valid guest-memory budget. The restricted Win32 and HEM admission sets
are unchanged.

The [macOS arm64](corpus-results/macos-arm64.json) and
[x86-64 Rosetta 2](corpus-results/macos-x86_64.json) runs pass both corpus
scenarios: CRC-32, MD5, SHA-1, and SHA-256 match values independently computed
from the inputs, the module shows its result menu, and the source stays
unchanged. The native helper and portable results use the same public module
and generated inputs.

A [licensed HIEW 8.63 replay](svd-hashes-hiew-863.json) on an interactive
Windows 10 desktop used that exact public artifact and both generated inputs.
It displayed all four expected digests for the complete 3,584-byte PE32 file
and the marked 16-byte block at offsets `0x10..0x1F`. Neither input changed.
The versioned record retains the action sequence, input identity, and digest
values; raw console frames, licensed HIEW media, and private configuration
remain outside the repository. The exact artifact now has a qualified
portable replay and a reached-operation baseline. This qualification does not
expand the restricted runtime's permissions.

The public HIEW 8.83 [Hashes 2.00 screencast](hashes-public-ui.md) remains the
UI target for that later module. It does not replace the 8.63 observation of
this distinct 1.02 rebuild or establish clipboard behavior for it.
