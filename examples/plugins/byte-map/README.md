# Map of the file

`byte-map` draws a compact map of an open file. Each character represents a
range of bytes; select it to inspect that range or zoom in. It works with any
file and does not change its contents.

## Native demonstration

![Map of the file in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download both [byte-map.hxe](byte-map.hxe) and [byte-map.wasm](byte-map.wasm).
On each GitHub file page, use **Download raw file**. Keep the two files in one
directory with these exact names and take both from the same revision. The
manifest records the module's filename and SHA-256. The module is already built;
you do not need Rust to use it.

## Use it in the browser

1. Open a file in [online.hiewbie.com](https://online.hiewbie.com/).
2. Choose **Extensions → Load manifest**. In the file chooser, select
   **both `byte-map.hxe` and `byte-map.wasm` together**, then open them.
   Hold **Command** on macOS or **Ctrl** on Windows/Linux to select both.
   Loading them one at a time does not work.
3. Open **Commands → Advanced commands**, select
   `extension.byte-map.open`, and click **Run**. The resident **File map** stays
   beside the editor; the Extensions panel was only the registration step.
4. Click a map character to select its range. Press `+` to zoom in around it,
   `-` to zoom out, or `0` to return to the whole file.
5. Press **Enter**, or double-click the character, to go to its bytes. Click
   **← Editor** or press **Esc** to return focus without closing the map. The
   filename-bar button focuses it again; **×** closes it.

## Use it in the native editor

1. Open your file, for example `hiewbie sample.bin`.
2. Install the plugin once with **F11** or **Ctrl+N**, then **F2**. Enter the
   path to `byte-map.hxe`, keep `byte-map.wasm` beside it, and return to the
   editor with **Esc**.
3. Press **F1**, then **/**, type `extension.byte-map.open`, and press
   **Enter**. A manifest in the installed-extension directory is discovered
   when this command index first opens, without opening F11.
4. Use the arrow keys to select a character, `+`/`-` to zoom, and **Enter** to
   go to the selected range. `0` restores the whole-file map. **Tab** focuses
   the resident map from the editor. **Esc** first returns focus to the editor;
   another **Esc** closes the unfocused map, including while its redraw is
   being canceled.

At 80 columns the editor and map are focusable pages. At 96 columns or wider
they stay visible side by side; focus and close behavior is the same.

The cursor's original position and any marked block do not restrict the map.
Resizing the view redraws it to fit.

## Read the map

| Character | Meaning of the sampled bytes |
| --- | --- |
| `.` | All zero |
| `f` | All `FF` |
| `t` | ASCII printable text, tabs or line breaks |
| `:` | Other data |
| `#` | Many distinct byte values; possibly compressed or encrypted data |

The summary says how many bytes each character covers. Classification uses
only the first **256 bytes** of each range, so zoom in when you need more
detail. `#` is a heuristic, not a file-type or encryption detector. At most
120 columns and 44 rows are drawn.

For a small repeatable example, create a file with three different regions:

```sh
python3 - <<'PY'
from pathlib import Path
Path("map-demo.bin").write_bytes(b"\0" * 4096 + b"Hello!\n" * 600 + b"\xff" * 4096)
PY
```

Open `map-demo.bin` and run the plugin. Expect zero, text and `FF` regions;
characters at region boundaries can depend on the map's current scale.

## Run from the command line

From the repository root, with `hiewbie` installed:

```sh
hiewbie --run-extension examples/plugins/byte-map/byte-map.hxe --json map-demo.bin
```

This prints one report at the default view size. Zoom and selection are
interactive editor actions.

See the [source](src/lib.rs) and [build instructions](../README.md#build).
