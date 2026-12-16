# Single-file HXE acceptance

This record covers [#603](https://github.com/stokaro/hiewbie/issues/603) and
requirements EXT-001, EXT-003, EXT-004 and EXT-008. The format and rationale are
in [ADR 0014](../adr/0014-single-file-hxe.md). It replaces installed text manifests
and companion modules with one binary HXE; it does not qualify original HEM
compatibility or promote the broader compatibility ledger.

## Source identity

The runtime, example artifacts, packing/inspection tools, browser assets and
recording producers were built from
`1baa472866b492997113ecf93710fcbff73cbece`.
The follow-up `f3c604a8d2cefe75fb4ed593b9e94121a302a5df` updates only current
format wording and the extension-copy steps in the Linux GNU, RISC-V and
FreeBSD guest builders. The evidence follow-up adds recordings, this record,
and a corrected native doc comment; it does not change application behavior.

GitHub's first browser job built PR merge commit
`7aa7af190f99aac8a5e5484ed2d37eba1d14ce23`. Its tree and the implementation head's
tree are identical: `5f1acb5d91367f6fcd96952c0729dcb5f196543b`.
This equality was checked through the Git object API, rather than assuming that
a PR merge SHA and branch head are the same commit.

## Automated boundary checks

| Contract | Evidence |
| --- | --- |
| Complete bounded Core Wasm, exactly one manifest, legal section placement and unrelated custom sections | Core artifact tests cover valid packing, missing/duplicate/invalid UTF-8 metadata, unknown schema/kind, malformed modules and independent module/manifest/artifact limits. |
| Deterministic pack and nonexecuting inspect | Shared `extensions::pack` and `Artifact::parse`; xtask tests exercise source packing and complete JSON inspection. Annotated input modules are refused. |
| One immutable snapshot and full-file identity | Native discovery, CLI, services and browser pass the same bytes through parse/hash/prepare. Native regression deletes the installed file after registration and still reaches the prepared guest on explicit invocation. |
| No guest execution during discovery | Native/browser trap-ABI regressions register declarations successfully; actual invocation reports the trap. Plugin tests cover the deferred ABI fuel budget. |
| Permissions follow complete artifact bytes | Renaming identical bytes preserves grants; metadata-only changes require a new decision. External-program identity remains separate. |
| Data-only kinds | Three packed key maps and both host-operation kinds retain existing behavior. Non-custom sections in data-only artifacts are rejected. |
| No old installed format | Old text HXE, bare Wasm, unsupported suffixes and source metadata are refused without sidecar lookup or fallback. |

Focused local suites passed: 1,035 core unit tests plus integrations/doctests,
94 plugin tests, 796 native unit tests, 19 CLI tests, 131 browser session tests,
8 native inventory checks, 2 xtask packing/inspection tests, 5 example-inventory
tests and 8 demo-renderer tests. The browser adapter also compiled for
`wasm32-unknown-unknown`. Extension fuzz replay passed all three tests, including
2,000 model-based host-call cases. Formatting, warnings-denied workspace Clippy,
and the parity-inventory checker passed.

The full `cargo xtask check` step passed on both
[Linux x86_64](https://github.com/stokaro/hiewbie/actions/runs/49156016099/job/151213655419)
and [Linux ARM64](https://github.com/stokaro/hiewbie/actions/runs/49156016099/job/151213655291)
in GitHub Actions for the implementation tree. That step includes formatting,
Clippy, all workspace tests and offline fuzz replay. Other steps of those jobs
have their own status; a successful step is not a claim that the entire release
matrix has completed.

A local full-gate attempt separately passed formatting, Clippy, the 796 native
unit tests, CLI and preceding integration suites, then stopped at two unchanged
persistence tests while setting their POSIX ACL fixtures. `fsetxattr` returned
`EINVAL` before the application save path ran. The environment maps only UID
1000; the fixture's named UID 65534 is unmapped. No test was disabled or weakened.
The successful CI full-gate executions above provide this environment-dependent
coverage. An earlier local compilation attempt also exhausted the scratch disk;
rebuilding without debug symbols resolved that resource issue.

## Native demonstrations

All 25 examples were recorded again with the real release executable in native
Linux x86_64 Unix PTYs: **351 recorded steps/checks and 326 GIF frames**.
The editor binary SHA-256 is
`1075b9eb236b3e2142b46edba7e247c419b1d9c4a2f882858682e05a17dc67c5`;
the source commit is the implementation commit above, not the later recording
commit. The build used pinned Rust 1.100.1 and the normal release profile.

Every scenario installs the extension from one HXE in an isolated directory.
The service provider and consumer each retain their own single HXE. Recorded
scenarios exercise command registration, findings/views, arguments, outputs,
reviewed edits, Names, requests, program consent and lifecycle behavior.
All 75 current cast/GIF/JSON assets were regenerated; old captures were not
relabelled. Per-example JSON binds the exact binary, input, complete artifact,
scenario, recorder, renderer, cast and GIF. See the
[example index](../../examples/plugins/README.md) and
[recording contract](../plugin-demos.md).

The example-inventory acceptance passed against these new recordings.
`examples/plugins/build.sh --check` reproduced all 25 plugin HXE files and all
three key maps byte for byte, then passed the recording/inventory checker.
`build/extension-check.sh` ran the same release executable with an isolated
directory containing only those 28 HXE files. Its output matched the checked-in
expected report exactly and reported `HIEWBIE_EXTENSIONS=23`; the two remaining
example roles are covered by the complete demonstration and browser suites.
A visual review of representative captured frames confirms that the single HXE
path and the result are legible; the assertions remain the behavioral acceptance.

## Packaged browser execution

[Browser CI run 49156016056](https://github.com/stokaro/hiewbie/actions/runs/49156016056)
qualified the same packaged archive twice on Linux x86_64:

| Browser | Result | Replay duration | PASS markers | Published HXE identities checked |
| --- | --- | --- | --- | --- |
| Chrome 158.0.8127.88 | Passed | 120.326 s | 196 | 25/25 |
| Chrome for Testing 120.0.6099.109 | Passed | 118.465 s | 196 | 25/25 |

The replay covers the one-file chooser, renamed uppercase HXE with generic MIME,
empty MIME, malformed/legacy rejection, commands, services and all existing
example behavior. Every logged published HXE digest matches the implementation
commit. The known-file example first exercises the unchanged published artifact,
then uses a separately identified repack with a local test-server origin; those
bytes are not represented as the original artifact.

The retained application ZIP is 4,756,597 bytes, SHA-256
`5ce1db423b07dc6e035304e819ac384f7b1f6d3dc70cc87706328c6a9f398ba3`.
Its extracted editor Wasm is 10,954,616 bytes, SHA-256
`2871b2691209b88c7d1054a614a9019f7bea0735f4d8821aaefce2fb5c39506d`.
The archive identity is in both qualification records; the Wasm digest was
computed from that verified retained archive.

The [machine-readable verification](single-file-hxe-browser.json) records the
source-tree equality, all 25 complete HXE hashes, browser versions, fixture,
archive, log and screenshot identities, and the
[retained CI artifact](https://github.com/stokaro/hiewbie/actions/runs/49156016056/artifacts/16693559299).
The two retained screenshots show the editor during the full replay, not an
independent recording of the extension chooser. These are CI browser executions;
no local browser replay is claimed.

## Platform boundary

The [later execution matrix](portable-extension-runs.md) binds every
example to the native, emulated and packaged browser workflows for PR
#785. The earlier staging and recording results below retain their
original scope.

The existing macOS Intel/ARM64, Windows, Linux, RISC-V and FreeBSD matrix is
preserved. The three guest staging commands were separately executed in fresh
directories after removing their obsolete `.wasm` globs: each staged exactly the
25 expected HXE files with identical bytes and mode 0644. Shell syntax checks
passed. Actual minimum-runtime VM qualification is still reported by its own CI
jobs; staging verification does not substitute for a booted guest.

Native recordings here qualify Linux x86_64 PTY behavior. They do not establish
macOS/Windows native execution, physical-terminal behavior, signing, notarization,
or a complete release qualification. Consult the checks for the PR's current
head separately from the identified implementation-tree evidence above.
