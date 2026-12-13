# Names from nm

Bring a symbol list into Hiewbie as suggested names, review them, and keep them
with **F4**. The input is the output of `nm`, or a text file with a hexadecimal
virtual address and a name on each line. Hiewbie maps those addresses to bytes
in the open PE, ELF or Mach-O executable.

Use the executable for which the list was produced. Addresses from a different
build or from a relocated runtime image may not identify the intended bytes.
A raw binary without address mappings is not a suitable input.

## Native demonstration

![Names from nm in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin and a symbol list

Download [nm-names.hxe](nm-names.hxe) and [nm-names.wasm](nm-names.wasm) using
**Download raw file** on GitHub. Keep their exact filenames together and use the
same revision for both, since the manifest records the module checksum. They
are ready to run without building Rust code.

For an executable that has symbols, create the list with:

```sh
nm program > symbols.txt
```

The expected text format looks like this; the one-letter symbol type is
optional:

```text
0000000000401000 T _start
0000000000402010 counter
                 U printf
```

These are illustrative addresses, not universal values to paste for any file.
An undefined symbol such as `printf` above has no address and is ignored.

## Use in the browser

1. Open [online.hiewbie.com](https://online.hiewbie.com/) and open `program`.
2. Choose **Extensions → Load manifest**. Select **both `nm-names.hxe` and
   `nm-names.wasm` together in the same chooser**. Hold **Command** on macOS or
   **Ctrl** on Windows/Linux to select both, then choose **Open**. Do not load
   the two files separately.
3. Open **Commands → Advanced commands**, select
   `extension.nm-names.import`, and click **Run**. Loading is the one-time
   registration step; ordinary imports use the shared command index.
4. In the **Output of nm** file field, select `symbols.txt`, then choose
   **Run**. This second picker is for the symbol list, not the plugin pair.
5. Review the proposed names. Click a finding to jump to it, or choose
   **F4 Keep in Names** to add the results as annotations.
6. Use **Navigate → Names and annotations → Export sidecar** if you want to
   retain those annotations outside the browser session.

## Use in the native editor

1. Run `hiewbie program`.
2. Press **F11** or **Ctrl+N**, then **F2**. Enter the path to `nm-names.hxe`
   and press **Enter**; `nm-names.wasm` must be beside the manifest.
3. Return to the editor with **Esc**. Press **F1**, then **/**, type
   `extension.nm-names.import`, and press **Enter**. Enter the path to
   `symbols.txt` in **Output of nm**, then press **Enter** to run.
4. Review the findings and press **F4** to keep them in Names. Existing names
   stay. **Ctrl+F10** saves the annotations in the sidecar for later sessions.

Keeping names does not modify the executable's bytes.
**Esc** closes the result. Invoke `extension.nm-names.import` again to review a
different list. Unloading removes the command and transient findings, but Names
already kept by the user remain ordinary annotations until changed or removed
through the Names workflow.

## Run from the command line

From the repository root:

```sh
hiewbie --run-extension examples/plugins/nm-names/nm-names.hxe \
  --extension-argument list=symbols.txt --json program
```

This prints proposed names and their file offsets. It does not perform the
interactive **F4 Keep in Names** step or save annotations. Adjust the manifest
path if the pair is outside a checkout.

## Limits and troubleshooting

- The list can be at most **1 MiB**. A run reports up to **1,000 mapped names**;
  name labels are limited to **64 characters**.
- Addresses must be hexadecimal digits without a `0x` prefix. A symbol-type
  letter may follow the address, then the name.
- The report counts addresses that **have no bytes in this file**. This includes
  zero-filled regions and unmapped addresses; check the build and address base
  if many expected names are absent.
- Hiewbie's existing annotations take precedence. The plugin does not replace
  names that you already wrote.

[Source](src/lib.rs) · [Build instructions](../README.md#build) ·
[Names and sidecars](../../../docs/annotations.md) · [All examples](../README.md)
