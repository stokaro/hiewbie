# ZIP entries

Browse the directory of a ZIP or ZIP64 archive inside Hiewbie. Each row shows
an entry's uncompressed size, compression method and name; selecting it goes
to its local ZIP header. JAR, APK and DOCX files are suitable too because they
use ZIP containers. Self-extracting archives can be inspected without running
their executable prefix.

This is an archive **directory viewer**. It does not create archives, extract
files, decompress data, or validate the CRC of each entry. You do not need an
external archiver to run it.

## Native demonstration

![ZIP entries in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin and a test archive

Download [zip-entries.hxe](zip-entries.hxe) and
[zip-entries.wasm](zip-entries.wasm) using GitHub's **Download raw file** button.
Save both in one directory with their exact filenames, from the same revision,
so the manifest checksum matches. The module is prebuilt; Rust is optional.

Use an existing ZIP, or create a small one with Python 3's standard library:

```sh
python3 - <<'PY'
from zipfile import ZipFile, ZIP_STORED

with ZipFile("demo.zip", "w", compression=ZIP_STORED) as archive:
    archive.writestr("hello.txt", "Hello from Hiewbie\n")
    archive.writestr("notes/readme.txt", "A second entry\n")
PY
```

The plugin should list those two entries with the `stored` method.

## Use in the browser

1. Open [online.hiewbie.com](https://online.hiewbie.com/) and open `demo.zip`
   or your own archive. The cursor position does not matter.
2. Choose **Extensions → Load manifest**. Select **both** `zip-entries.hxe`
   and `zip-entries.wasm` **in the same file chooser**: hold **Command** on
   macOS or **Ctrl** on Windows/Linux while clicking the second file. Choose
   **Open**. Uploading the two files separately does not work.
3. Open **Commands → Advanced commands**, select
   `extension.zip-entries.browse`, and choose **Run**.
4. Click `hello.txt` to go to its local header, which begins with `50 4B 03 04`.
   This opens the container bytes at that entry, not its decompressed content.
5. For a large archive, focus the plugin's result view and press lowercase
   **n** for the next page or **p** for the previous page.

After loading the plugin, **F8** opens it for a file starting with the ordinary
ZIP signatures. For a self-extracting archive with an executable prefix, run
**ZIP entries** explicitly from **Extensions**.

## Use in the native editor

1. Run `hiewbie demo.zip`.
2. Press **F11** or **Ctrl+N**, then **F2**. Enter the path to `zip-entries.hxe`
   and press **Enter**; the `.wasm` must be beside the manifest.
3. Return to the editor with **Esc**. Press **F1**, then **/**, type
   `extension.zip-entries.browse`, and press **Enter**.
4. Use the arrows and **Enter** to go to an entry's local header. While the
   result view has focus, **n** and **p** change pages. **F3** marks the end
   record and the beginning of the central directory as findings.

Running the viewer and navigating its results leave the archive unchanged.
**Esc** closes the current page. Invoke `extension.zip-entries.browse` again to
start at the first page; unloading removes the command and any open result. Page
selection belongs to the current invocation and is not persisted as a setting.

## Run from the command line

From the repository root:

```sh
hiewbie --run-extension examples/plugins/zip-entries/zip-entries.hxe \
  --json demo.zip
```

This prints the first page of entries and the directory/end-record findings.
Use the interactive view for subsequent pages; this example has no CLI page
argument. Adjust the manifest path for a pair downloaded elsewhere.

## Limits and troubleshooting

- **No ZIP end record at the end of the file:** check that you opened the whole
  archive and that it is not truncated. This viewer needs its central directory
  and end records; it does not recover an archive from orphaned local headers.
- Each page holds at most **250 entries**, often fewer because its text report
  is limited to **16 KiB**. A run can visit at most **512 pages**.
- Displayed filenames are shortened after **80 bytes**; non-ASCII bytes appear
  as `?`. This affects labels, not the underlying archive bytes.
- It reads directory metadata rather than every compressed entry. A listed
  entry is not evidence that its compressed payload can be extracted intact.

[Source](src/lib.rs) · [Build instructions](../README.md#build) ·
[All examples](../README.md)
