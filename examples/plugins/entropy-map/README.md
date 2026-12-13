# Entropy map

`entropy-map` measures byte entropy across the whole open file and displays
one bar for each part. It helps locate regions with very repetitive bytes or
many different byte values. It works on any file and does not change it.

## Native demonstration

![Entropy map in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [entropy-map.hxe](entropy-map.hxe) using **Download raw file** on GitHub.
This one file contains the compiled plugin and its metadata. Rust is only
needed to rebuild it. You can rename the file while keeping the `.hxe` suffix.

## Try a known input

This generates two 32 KiB regions: zeros, then all possible byte values
repeated equally often.

```sh
python3 - <<'PY'
from pathlib import Path
Path("entropy-demo.bin").write_bytes(b"\0" * 32768 + bytes(range(256)) * 128)
PY
```

Expect the first half's bars to show **0.00** bits per byte and the second
half's bars **8.00**. The second half is synthetic data, illustrating that
high entropy alone does not establish compression or encryption.

## Use it in the browser

1. Open `entropy-demo.bin` or another file in
   [online.hiewbie.com](https://online.hiewbie.com/).
2. Choose **Extensions → Load extension** and select `entropy-map.hxe`.
   Click **Open** to load it.
3. Open **Commands → Advanced commands**, select
   `extension.entropy-map.open`, and click **Run**. The resident map stays
   beside the editor after the initial calculation.
4. Watch the progress and rows appear. When the run finishes, click a row
   to jump to that part of the file.
5. For a long run, **Esc Stop** cancels the remaining work and retains the
   rows already calculated. Editing the document recalculates the resident
   map. Click **← Editor** or press **Esc** to return focus, use the title-bar
   toggle to focus it again, and use **×** to close it.

## Use it in the native editor

1. Run `hiewbie entropy-demo.bin`.
2. Install it once with **F11** or **Ctrl+N**, then **F2**: enter the path to
   `entropy-map.hxe`, press **Enter**, and return with
   **Esc**.
3. Press **F1**, then **/**, type `extension.entropy-map.open`, and press
   **Enter**. Installed extensions are discovered by this command index without
   opening F11 in later sessions.
4. Select a row and press **Enter** to go to its range. **Tab** focuses the
   map from the editor. **Esc** during analysis stops it and keeps completed
   rows; with the finished map focused, **Esc** returns to the editor and a
   second **Esc** closes it. Document edits and view resizes recalculate it.

At 80 columns the map is a focusable page. At 96 columns or wider it stays
beside the byte view.

## Read the result

Each row contains the start offset, a bar, and entropy in bits per byte.
The maximum is 8.00. Values above **7.50** receive the warning color and are
counted in the summary. They are a reason to inspect the bytes, not a verdict
about what the file contains.

The plugin reads the entire file in chunks. It divides it into at most
128 parts, with part sizes rounded up to a multiple of 256 bytes; the last
part can be shorter. Cursor position and block selection do not restrict it.
Large files take proportionally longer. For entropy by executable section
instead of evenly sized ranges, use [section-entropy](../section-entropy/README.md).

## Run from the command line

From the repository root, with `hiewbie` installed:

```sh
hiewbie --run-extension examples/plugins/entropy-map/entropy-map.hxe --json entropy-demo.bin
```

See the [source](src/lib.rs) and [build instructions](../README.md#build).
