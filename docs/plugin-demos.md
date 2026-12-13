# Native demonstrations of the example plugins

Each of the [25 example plugins](../examples/plugins/README.md) has a native
demonstration in its README. The recorder starts the real `hiewbie` executable
in an 80-by-25 Unix PTY, sends keys, and checks the resulting terminal screens
and files. The GIF replays the captured terminal cells with captions below the
terminal and additional reading time between actions.

Each recording names the full application source commit and hashes the exact
scenario function, recorder, and renderer in its per-plugin JSON record. The
[machine-readable inventory](../examples/plugins/inventory.json) binds all 25
manifest IDs to roles, commands/views, surfaces, scenario identities, READMEs,
and recording assets. `scripts/check_plugin_examples.py` compares that inventory
with the current manifests and bytes, so a missing example, stale scenario,
module, cast, GIF, or producer fails the acceptance gate. Every recorded binary
is a native Linux x86_64 build made with the pinned Rust 1.100.1 toolchain. The
records also identify its SHA-256, the host, generated input, loaded modules,
screen checks, recording hash, and GIF timing. This is native Linux PTY evidence;
it does not qualify physical keyboards, terminal applications, macOS, Windows,
or the complete release matrix.

The current published set records source commit
`3729872df2a6e69b7ef5d0dc3b04fc222b03447e`. Its native binary was built with
Rust 1.100.1 in the repository's pinned
`ubuntu:22.04@sha256:b000e69a50ff940390233025e7a337fb8469b509e2334fa4d018ac30f3e18cdb`
builder. An exact-source rebuild produced the recorded binary SHA-256
`872b3e071dbbdb50548566e99b73180aa6e81185ae4ef5521c33b58f658c250b`.
The PTY scenarios and renderer ran in
`python:3.13.11-slim-bookworm@sha256:20080e807bfc404f8450b185cf0fc95d553462673598549613735f70a5b4d5d0`
with the pinned Python dependencies below and `file` 5.44. Separating the
oldest-glibc build image from the documentation runtime does not change the
executable bytes under test.

## Files beside each plugin

| File | Contents |
| --- | --- |
| `native-demo.gif` | Readable animation embedded in the plugin's README. |
| `native-demo.cast` | Original asciicast v2 terminal output and action markers, including session teardown. |
| `native-demo.json` | Build/input/module identities, completed checks, and rendering metadata. |

The renderer feeds only recorded terminal output to `pyte`. Action captions do
not replace or edit terminal text. An explicit `[end]` marker separates the
last demonstrated result from teardown. The GIF uses 2.2-second reading holds;
its duration therefore differs from the original capture. Both timelines are
retained in the metadata.

## What the recordings demonstrate

Every recording shows one-time loading from the manifest, then returns to the
editor and runs the migrated everyday workflow through the ordinary command
index. The service-only Base64 decoder is instead demonstrated through its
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

The command records and renders all 25 examples into their own directories.
It fails if a plugin lacks a scenario, a manifest hash is wrong, an expected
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
