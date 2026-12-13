# PE link time

Read a Windows PE file's COFF `TimeDateStamp` as a UTC date, jump to the field,
and optionally use it as the file's modification time. A second action opens
Microsoft's description of the PE format after confirmation.

Use a PE `.exe`, `.dll` or `.sys`. The cursor position does not matter.
Reproducible builds can store a hash in this field, so the displayed date is
not proof of when the program was built.

## Native demonstration

![PE link time in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [pe-time.hxe](pe-time.hxe) using **Download raw file** on GitHub.
This one file contains the compiled plugin and its metadata. Rust is only
needed to rebuild it. You can rename the file while keeping the `.hxe` suffix.

## Use in the browser

1. Open [online.hiewbie.com](https://online.hiewbie.com/) and your PE file.
   The default ELF example is not suitable.
2. Choose **Extensions → Load extension** and select `pe-time.hxe`.
   Click **Open** to load it.
3. Open **Commands → Advanced commands**, select
   `extension.pe-time.inspect`, and choose **Run**.
4. Read the **Linked … UTC** row. Click it to go to the four-byte timestamp.
5. **What the field means** displays the external URL for review; choose
   **Open** to visit it, **Copy** to copy it, or **Esc Back** to stay.

**Changing the original file's modification time is unavailable in the
browser.** Use the native editor for that action. Reading the timestamp does
not change the PE contents or the file's metadata.

## Use in the native editor

1. Run `hiewbie program.exe`.
2. Press **F11** or **Ctrl+N**, then **F2**. Enter the path to `pe-time.hxe`
   and press **Enter**.
3. Return to the editor with **Esc**. Press **F1**, then **/**, type
   `extension.pe-time.inspect`, and press **Enter**.
4. Select **Linked … UTC** and press **Enter** to jump to the field.
5. To change the filesystem timestamp, select **Give the file this modification
   time**, press **Enter**, and confirm the displayed change. This changes the
   open file's modification time, not the bytes of its PE header.
6. **What the field means** asks before opening the documentation in your
   browser. Both external actions ask each time.

**Esc** closes the result. Invoke `extension.pe-time.inspect` again to read the
current header and filesystem metadata. Closing or unloading the plugin does
not revert a modification-time change that the user already confirmed.

## Run from the command line

From the repository root:

```sh
hiewbie --run-extension examples/plugins/pe-time/pe-time.hxe \
  --json program.exe
```

This prints the date and available view actions. It does not activate the
modification-time or external-link rows. Adjust the extension path if you
downloaded the plugin file elsewhere.

## Interpreting the result

The field is four bytes at `e_lfanew + 8`. A zero value is displayed as
`1970-01-01 00:00:00 UTC`; arbitrary values can produce plausible but unrelated
dates. **No PE header** means the plugin could not locate the required PE
signature and timestamp. Use [MZ and PE headers](../mz-header/README.md) to
inspect the surrounding fields.

[Source](src/lib.rs) · [Build instructions](../README.md#build) ·
[All examples](../README.md)
