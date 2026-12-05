# Record the README screencast

The [GIF](assets/hiewbie-demo.gif) captures the native Apple Silicon terminal
editor through the same Unix PTY harness used by the regression suite. It
opens two real hiewbie executables. The FreeBSD build is read as data by the
macOS editor. The recorder applies one AArch64 instruction change to a
disposable copy and checks the saved bytes.

| Chapter | Input | Recorded actions |
| --- | --- | --- |
| Open and disassemble the macOS build | ARM64 Mach-O | Start in Files, select the macOS binary, inspect its Mach-O header, and decode at entry. |
| Open and disassemble the FreeBSD build | x86-64 ELF | Open Files with F9 from the macOS binary, select the FreeBSD binary, inspect its ELF header, and decode at entry. Follow a labeled direct call and return with Backspace. |
| Inspect the Mach-O layout | ARM64 Mach-O | Open the executable index, list mapped regions with F6, and browse load commands with T. |
| Switch views and find bytes | ARM64 Mach-O | Switch from Text to Hex and search for the bytes of the Mach-O segment name `__TEXT`. |
| Filter and follow strings | Generated raw bytes | Collect printable strings with Alt+F6, filter with F9, and jump to a match. |
| Export a marked byte range | ARM64 Mach-O | Mark the first 16 bytes with `*` and write the raw selection with F2. |
| Assemble and review a patch | Writable copy of the Mach-O | Assemble and preview `nop`, review the pending patch, then save the copy. |

These scenarios demonstrate subsets of `UI-001`, `KEY-006`, `FMT-004`, `FMT-005`,
`FMT-013`, `ISA-002`, `ISA-004`, `ISA-012`, `SEARCH-001`, `SEARCH-003`,
`ASM-001`, `ASM-003`, `EDIT-006`, `EDIT-009`, and `EDIT-020` in the
[compatibility ledger](compatibility-status.md).

## Regenerate

Run on Apple Silicon macOS with the Rust toolchain from the repository, its
native linker, and Python 3.10 or later. The renderer uses the Menlo and Arial
fonts included with macOS.

Both executables in the current recording come from main at commit
`d69d451b8ca063e6517ff5732ea7159a702f0c6c`. Build the macOS executable
from that revision and use the matching FreeBSD x86-64 candidate below.

```sh
demo_dir=$(mktemp -d)
source_commit=d69d451b8ca063e6517ff5732ea7159a702f0c6c
mkdir "$demo_dir/source"
git archive "$source_commit" | tar -xf - -C "$demo_dir/source"
(cd "$demo_dir/source" && cargo build --release --locked --package hiewbie)

python3 -m venv "$demo_dir/venv"
"$demo_dir/venv/bin/python" -m pip install Pillow==12.1.1 pyte==0.8.2 wcwidth==0.2.14
```

Download the x86-64 package from the [FreeBSD qualification run](https://github.com/stokaro/hiewbie/actions/runs/47544858947).
While the workflow artifact is available, GitHub CLI can download it directly.

```sh
gh run download 47544858947 --repo stokaro/hiewbie \
  --name "hiewbie-x86_64-unknown-freebsd-$source_commit" \
  --dir "$demo_dir"

package=hiewbie-0.1.0-x86_64-unknown-freebsd
(cd "$demo_dir" && shasum -a 256 -c SHA256SUMS)
tar -xzf "$demo_dir/$package.tar.gz" -C "$demo_dir" "$package/hiewbie"

"$demo_dir/venv/bin/python" scripts/record_demo.py \
  --macos "$demo_dir/source/target/release/hiewbie" \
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
and renders the terminal cells with a fixed palette. Chapter titles and
detailed captions sit above and below the terminal. Before each demonstrated
input, the recorder takes a snapshot of the terminal. The upcoming key and
short action appear centered on that screen for 1.05 seconds and fade over
400 milliseconds. The GIF then shows the editor's response to the input
unobstructed for at least 2.3 seconds. Review the GIF at README width for
legibility and check the screens for local paths before committing a new
recording. The recorder displays the Files directory as `builds`.
