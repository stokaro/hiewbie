# Record the README screencast

The [GIF](assets/hiewbie-demo.gif) captures the native Apple Silicon terminal
editor through the same Unix PTY harness used by the regression suite. It
opens two real hiewbie executables. The FreeBSD build is read as data by the
macOS editor. The recorder applies one AArch64 instruction change to a
disposable copy and checks the saved bytes.

| Chapter | Input | Recorded actions |
| --- | --- | --- |
| Disassemble hiewbie on macOS | ARM64 Mach-O | Open at entry, inspect executable headers with F8, and return to entry with F5. |
| Follow x86-64 code in the FreeBSD build | x86-64 ELF | Open at entry, follow a labeled direct call, and return with Backspace. |
| Switch views and find bytes | ARM64 Mach-O | Switch from Text to Hex and search for the bytes of the Mach-O segment name `__TEXT`. |
| Assemble and review a patch | Writable copy of the Mach-O | Assemble and preview `nop`, review the pending patch, then save the copy. |

These scenarios demonstrate subsets of `UI-001`, `FMT-004`, `FMT-005`,
`ISA-002`, `ISA-004`, `ISA-012`, `SEARCH-001`, `ASM-001`, `ASM-003`,
`EDIT-009`, and `EDIT-020` in the [compatibility ledger](compatibility-status.md).

## Regenerate

Run on Apple Silicon macOS with the Rust toolchain from the repository, its
native linker, and Python 3.10 or later. The renderer uses the Menlo and Arial
fonts included with macOS.

The current recording uses the macOS release-mode build from commit
`9a0d4874aad7192662c911f91e799a2f1d38c11a` and the FreeBSD x86-64 release
candidate from commit `bb6c99d896bb9677e60bf50abc23fc692fd338aa`.
Build the native executable from that revision for the same demonstration,
or use the current checkout when updating the GIF.

```sh
cargo build --release --locked --package hiewbie

demo_dir=$(mktemp -d)
python3 -m venv "$demo_dir/venv"
"$demo_dir/venv/bin/python" -m pip install Pillow==12.1.1 pyte==0.8.2 wcwidth==0.2.14
```

Download the x86-64 package from the [FreeBSD qualification run](https://github.com/stokaro/hiewbie/actions/runs/47544308614).
While the workflow artifact is available, GitHub CLI can download it directly.

```sh
gh run download 47544308614 --repo stokaro/hiewbie \
  --name hiewbie-x86_64-unknown-freebsd-bb6c99d896bb9677e60bf50abc23fc692fd338aa \
  --dir "$demo_dir"

package=hiewbie-0.1.0-x86_64-unknown-freebsd
(cd "$demo_dir" && shasum -a 256 -c SHA256SUMS)
tar -xzf "$demo_dir/$package.tar.gz" -C "$demo_dir" "$package/hiewbie"

"$demo_dir/venv/bin/python" scripts/record_demo.py \
  --macos target/release/hiewbie \
  --freebsd "$demo_dir/$package/hiewbie" \
  --output docs/assets/hiewbie-demo.gif
```

When the artifact expires, obtain a replacement x86-64 package using the
[FreeBSD build and qualification procedure](build-and-release.md#freebsd-release-candidates).
Update the input revision and run ID above if the recording uses a newer
artifact. Check the entry instructions and branch labels when replacing either
binary. Compiler and linker changes can shift addresses and change the
instructions around the entry point.

The script sends keys to an 80-by-25 PTY, waits for each screen to settle,
and renders the terminal cells with a fixed palette. It composites chapter
titles and key captions above and below the terminal, then writes a looping
GIF with fixed holds. Review the image at README width for legibility and
check the screens for local paths before committing a new recording.
