# Desktop host probe

The probe answers one question of [#504](https://github.com/stokaro/hiewbie/issues/504): can the browser editor be the
user interface of a desktop application? It shows the packaged page in a window of the system WebView and keeps the
file in native code. [ADR 0020](../../docs/adr/0020-desktop-application.md) has the results and the proposal.

It is research code. It has no menus, no open dialog, no settings and no recovery journal, and it is in no package.

| File | Content |
| --- | --- |
| `src/main.rs` | The window, the scheme `hiewbie:` for the page and the file, and the search of the native engine for comparison |
| `src/host_file.rs` | Ranges of the file, and a save that writes a staged file and renames it |
| `src/seams.rs` | The places in `web/worker.mjs` that have to know about a native file |
| `src/host-worker.mjs` | The worker's side of the file |
| `probe.mjs` | The scenario: open, go to the end, 200 jumps, a plugin view that follows the cursor, edit, save, reopen and search |
| `qualify.py` | Creates the files, runs the scenario, and compares the bytes on the disk |

The host changes the text of `worker.mjs` when it serves it. A test fails when `web/worker.mjs` of this checkout no longer
has these places.

## Run it

```sh
python3 scripts/build_web.py --channel release-candidate
python3 -m zipfile -e dist/hiewbie-web.zip dist/site
cd experiments/desktop-host
cargo +1.101.0 test --locked
cargo +1.101.0 build --locked --release
python3 qualify.py --probe target/release/hiewbie-desktop-host-probe --site ../../dist/site --output report.json
```

`--sandbox` repeats it in the macOS App Sandbox with an ad hoc signature. To use the editor by hand, give the program the
site and a file. **Save writes that file**, so take a copy:

```sh
target/release/hiewbie-desktop-host-probe ../../dist/site copy-of-a-file.bin
```

`--hidden` keeps the window away while a probe runs. Do not measure with it: macOS gives a hidden page little time on a busy
machine.

The workflow `desktop-host-probe.yml` runs all of this on macOS and Windows when one of these files changes.
