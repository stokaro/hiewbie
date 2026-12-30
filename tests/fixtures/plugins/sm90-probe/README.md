# sm_90 instruction experiment

This test guest exercises `decoder@2` with **one explicitly selected
profile** for [#1660](https://github.com/stokaro/hiewbie/issues/1660).
It stays outside the catalog. Use it only with the measured test objects.
It has no machine claim, vendor library, file access or result window.
The driver checks the object identity. The decoder sees only an instruction
window, so it cannot distinguish an arbitrary `sm_90a` object from `sm_90`.

[Study and decision](../../../../docs/evidence/sm90-listing.md) ·
[Generated inputs](../../gpu/README.md)

## Repeat the editor tests

From the repository root with the pinned Rust toolchain and Wasm target,
run the following commands. These tests use no CUDA installation.

```sh
sh examples/plugins/build.sh --check
cargo test --locked -p hiewbie -p hiewbie-web sm90_probe
python3 scripts/check_sm90_evidence.py
```

The native test goes from the CUBIN kernel list into the editor. Ctrl+A
selects `sm90-probe.sm90` and Decode displays the branch. A browser session
tests the same navigation. The CLI test moves the code, checks the new
branch target and tests malformed, incomplete and unsupported slots.

## Repeat the optional comparison

In a fresh scratch directory, set `repo` to the checkout. The capture
step needs Linux AArch64 CUDA 13.1 Update 1 (`ptxas` and `nvdisasm`
13.1.115). Compare with an absolute path to the built editor. The two
steps can run on separate systems. Carry only the three generated files
between them.

```sh
probe="$repo/tests/fixtures/plugins/sm90-probe/replay.py"
python3 "$probe" --capture
python3 "$probe" --compare "$repo/target/debug/hiewbie"
```

Capture uses the existing two-kernel file and builds seven more kernels
with varying loop lengths. Each reference run uses the bytes of one
executable section and its file offset as the numerical base. This aligns
the comparison with the editor's file view of these relocatable objects.
It does not assign device addresses. The comparator accepts only the
measured objects and exact reference captures. It checks every slot's
bytes, location, length, reported text and branch destinations. Unknown
rows must keep their position and have no target. The HXE receives no
listing. No kernel runs.

The observed patterns are original MIT test code derived from our own
generated samples. There is no imported encoding table. Rebuild the guest
with `sh examples/plugins/build.sh` after a source change.
