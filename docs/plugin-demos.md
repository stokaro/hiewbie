# Native demonstrations of the example plugins

Each of the [30 example plugins](../examples/plugins/README.md) has a native
demonstration in its README. The recorder starts the real `hiewbie` executable
in an 80-by-25 Unix PTY, sends keys, and checks the resulting terminal screens
and files. The GIF replays the captured terminal cells with captions below the
terminal and additional reading time between actions.

Each recording names the full application source commit and hashes the exact
scenario function, recorder, and renderer in its per-plugin JSON record. The
[machine-readable inventory](../examples/plugins/inventory.json) binds all 30
embedded extension IDs to roles, commands/views, surfaces, scenario identities, READMEs,
and recording assets. `scripts/check_plugin_examples.py` compares that inventory
with the current HXE metadata and bytes, so a missing example, stale scenario,
module, cast, GIF, or producer fails the acceptance gate. Every recorded binary
is a native Linux x86_64 build made with the Rust toolchain that its source
commit pins. The
records also identify its SHA-256, the host, generated input, loaded artifacts (each with one `artifact_sha256`),
screen checks, recording hash, and GIF timing. This is native Linux PTY evidence;
it does not qualify physical keyboards, terminal applications, macOS, Windows,
or the complete release matrix.

Run `python3 -m unittest discover -s scripts -p 'test_check_plugin_examples.py'`
on Unix to check the inventory and the validator together. The Linux x64
CI job runs these tests offline. Every example ID must have exactly one
`examples/plugins/ID/ID.hxe` file and one registered scenario. A second HXE
in the same directory fails the check even if its contents are identical.
The check reads existing assets without recording or rendering new ones.

The current published set's exact source commit, binary digest and host are
recorded in each `native-demo.json`. Regenerate all recordings after changing
an artifact or the producer scripts; do not relabel an old capture. Whole-HXE
hashes include embedded metadata, and the acceptance gate compares them with
the installed file. The `.manifest` sources and intermediate `.wasm` outputs
are not needed in a demonstration's isolated install directory.

## Files beside each plugin

| File | Contents |
| --- | --- |
| `native-demo.gif` | Readable animation embedded in the plugin's README. |
| `native-demo.cast` | Original asciicast v2 terminal output and action markers, including session teardown. |
| `native-demo.json` | Build/input/artifact identities, completed checks, and rendering metadata. |

The renderer feeds only recorded terminal output to `pyte`. Action captions do
not replace or edit terminal text. An explicit `[end]` marker separates the
last demonstrated result from teardown. The GIF uses 2.2-second reading holds;
its duration therefore differs from the original capture. Both timelines are
retained in the metadata.

## What the recordings demonstrate

The recordings of `header-fields` and `banked-map` start with the plugins in the
extension directory and select one in the F11 list. The other recordings load a
single `.hxe` artifact by its path. They then return to the editor and run the
everyday workflow through the ordinary command index. The service-only Base64 decoder is instead demonstrated through its
consumer command. Scenarios then exercise the useful result: navigation, an
argument choice, a filter, an output file, a permission decision, or an edit
review and save.

| Examples | Demonstrated behavior |
| --- | --- |
| `base64-decoder`, `base64-text` | Load both modules and decode readable text through the service. The decoder's own recording demonstrates its use by a consumer. |
| `block-sum`, `dwords-in-range`, `pattern-list` | Open the contributed command through the ordinary index, choose checksum/value bounds or a pattern file, and inspect known expected results. |
| `byte-map`, `entropy-map`, `section-entropy` | Navigate deterministic zero, text, and uniformly distributed byte regions; zoom the byte map. Entropy is a heuristic. |
| `int3-runs`, `same-bytes`, `file-diff` | Open the Int3 contributed command through the ordinary index, mark and visit findings, follow changing cursor bytes, or compare two generated inputs. |
| `copy-as-c`, `names-to-header`, `nm-names` | Export exact generated text or keep mapped names and save their sidecar. |
| `hex-to-bytes`, `int3-to-nop`, `pe-checksum` | Open the contributed edit/repair command through the ordinary index, review a proposed change, apply it, save it, and verify exact resulting bytes. The Int3 demo also discards its first proposal. |
| `chip8-decoder` | Choose the decoder of the plugin with Ctrl+A, set the raw base to 200h, follow the `LD I` target into Hex and back, and switch the CPU profile to SUPER-CHIP 1.1. |
| `opcode-table` | Choose the decoder of the plugin with Ctrl+A, enter the table that it needs, follow a jump to record 2 and return, and count the records that no line of the table describes. |
| `banked-map` | Go to `.F000` through the map of the plugin, decode with the 2A03 of the installed [NES plugin](../plugins/nes-cartridge/README.md) through Ctrl+A, follow `JSR $8000` into bank 0, show bank 1 with Shift+F8, return with Backspace, go to the RESET vector and show the mirror at `.E000`. |
| `header-fields` | Open the F8 screen of the plugin, open the Flag bits page and return with Esc, enter a new load address in the F3 prompt, review the proposed field and checksum, stage them and save the file. |
| `tile-pixels` | Open the pixels view of the plugin from the command index, select a pixel, propose a new value with a digit and discard it with Esc, propose it again and stage it, change a pixel of a 2-bit tile in both planes, and save the file. |
| `mz-header`, `library-symbols`, `png-chunks`, `zip-entries` | Browse headers, fold sections, filter symbols, mark a deliberately wrong PNG CRC, and page through a ZIP directory. |
| `command-menu` | Open the contributed command through the ordinary index, calculate `1+2*3`, collect generated strings, and jump to a string from editor tools opened through plugin rows. |
| `known-file` | Approve a real HTTP request to a local demonstration server with a generated reply, then repeat it. No public hashlookup result is represented. |
| `file-type` | Approve the actual installed `/usr/bin/file` program and read its response. |
| `pe-time` | Read a generated PE timestamp, review and cancel a documentation link, then confirm the fixture's filesystem timestamp change. |

All inspected files are generated by the scenarios. No proprietary executable
or user document is included. Each run has fresh configuration, extension
grants, private data, and output destinations. The scenarios check unchanged
source bytes for analysis and exact saved bytes for edits. Additional checks
cover derived output, imported Names, modification time, and request consent.

## Record all examples again

Use a native Linux x86_64 checkout and the repository's Rust toolchain. Python
3.11 or later, DejaVu Sans/DejaVu Sans Mono (the Debian
`fonts-dejavu-core` and `fonts-dejavu-extra` packages), and `/usr/bin/file` are
required for the recorded configuration. The `known-file` scenario needs local port 5000
free; its server runs only for that scenario and closes afterward.

From the repository root:

```sh
cargo build --release --locked --package hiewbie
python3 -m venv .venv-plugin-demos
.venv-plugin-demos/bin/python -m pip install -r scripts/plugin-demo-requirements.txt
.venv-plugin-demos/bin/python -m unittest discover -s scripts -p 'test_render_plugin_demo.py' -v
.venv-plugin-demos/bin/python scripts/record_plugin_demos.py \
  --binary target/release/hiewbie
```

The command records and renders all 30 examples into their own directories.
It fails if a plugin lacks a scenario, an artifact or embedded manifest is invalid, an expected
screen is absent, a file check fails, or the terminal session cannot finish
cleanly. Then run `python3 scripts/check_plugin_examples.py` to validate the
complete inventory and all current hashes. Review the animations at README
width before committing them. The recordings describe existing application
behavior; this task does not change the plugin ABI or frontend semantics.

By default, the binary's source commit is the checkout's `HEAD`. If using a
binary built from another revision, pass its actual `--source-commit SHA`.
When updating the recorded application revision, update the provenance above
and review the scenario assertions against that source. Do not label an old
binary as a new build merely because the recorder runs in a newer checkout.

Record one plugin, or record without rendering while adjusting a scenario:

```sh
.venv-plugin-demos/bin/python scripts/record_plugin_demos.py --binary target/release/hiewbie \
  --plugin mz-header
.venv-plugin-demos/bin/python scripts/record_plugin_demos.py --binary target/release/hiewbie \
  --plugin block-sum --no-render
```

The recorder stops at the first failed scenario unless `--keep-going` is set.
Failed captures are retained under `target/plugin-demo-failures/` for diagnosis;
they are not published as successful demonstrations. `--no-render` writes the
cast and capture metadata only; regenerate the GIF before publishing that run.

## Replay and review

With asciinema installed:

```sh
asciinema play examples/plugins/mz-header/native-demo.cast
```

To render an existing successful capture and create review images:

```sh
.venv-plugin-demos/bin/python scripts/render_plugin_demo.py \
  examples/plugins/mz-header/native-demo.cast \
  examples/plugins/mz-header/native-demo.gif \
  --title 'MZ and PE headers' \
  --poster target/mz-header-poster.png \
  --contact-sheet target/mz-header-contact.png
```

The renderer can use system fonts on macOS, but the committed recording set
was exercised on Linux only. Standalone rendering does not update the
per-plugin provenance JSON; use the full recorder when replacing the published
recording, GIF, and their hashes together.

## Recording dependency provenance

The original recorder, scenarios, and renderer use this repository's MIT
license. Their Python dependencies are pinned in
[`scripts/plugin-demo-requirements.txt`](../scripts/plugin-demo-requirements.txt).
The installed distribution metadata and license files were reviewed for these
exact versions:

| Dependency | Upstream source | License | Purpose |
| --- | --- | --- | --- |
| Pillow 13.0.0 | [python-pillow/Pillow](https://github.com/python-pillow/Pillow), [versioned distribution](https://pypi.org/project/pillow/13.0.0/) | MIT-CMU; wheel notices also cover its bundled image libraries. | Draw terminal cells and encode GIFs. |
| pyte 0.8.2 | [selectel/pyte](https://github.com/selectel/pyte), [versioned distribution](https://pypi.org/project/pyte/0.8.2/) | LGPL-3.0 | Interpret the captured terminal output. |
| wcwidth 0.9.6 | [jquast/wcwidth](https://github.com/jquast/wcwidth), [versioned distribution](https://pypi.org/project/wcwidth/0.9.6/) | MIT, with an additional permissive notice for the inherited width table implementation. | Character widths used by pyte. |

These are separately installed documentation tools. No dependency source or
wheel is vendored, and no new library is linked into Hiewbie or a plugin. `pyte`
is an ordinary replaceable Python import; the renderer includes no copied
`pyte` implementation. The generated images contain terminal output, not
dependency code. Keep the upstream license files with any redistributed tool
environment. DejaVu's font notices remain with the system font installation;
the GIF contains rasterized text and embeds no font file.

## Screenshots for the processor and console catalog

The documentation gives each HXE plugin its own page. The pages for example
plugins embed their existing native recordings. The processor and console
pages use screenshots from a native PTY, with the Classic palette and a
small generated input. The screenshot inventory records the editor version,
plugin digest, image digest, dimensions, and caption.

Use the same Python environment as for the example recordings. Supply a
native binary with release version and commit information. The capture
runs the installed HXE and checks for its decoded instructions or header
fields before rendering the final frame.

```sh
.venv-plugin-demos/bin/python scripts/record_ready_plugin_screens.py \
  --binary /path/to/hiewbie
```

Pass `--plugin nes-cartridge` to refresh one screenshot. The images go in
`docs/site/public/plugin-screens/` and the inventory is
`docs/site/src/data/plugin-screens.json`. The docs tests check coverage against
the catalog and check the recorded image metadata.
