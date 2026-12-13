# Ask a program for the file type

This example asks an installed `file` or `diec` program to identify the open
file, then displays its text response. `diec` is the command-line program from
Detect It Easy. The program receives a temporary copy that includes any pending
edits in Hiewbie.

**This example requires the native editor.** The browser cannot start programs
on your computer, even if you have installed `file` or Detect It Easy.

## Native demonstration

![Ask a program for the file type in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download both [file-type.hxe](file-type.hxe) and
[file-type.wasm](file-type.wasm) from this directory. On each GitHub file page,
use **Download raw file**. Keep the two files together, with these exact names,
and download them from the same revision. The manifest contains the module's
checksum. The module is already built; Rust is needed only if you want to
[rebuild it](../README.md#build).

Install either `file` or `diec` separately and make sure its executable is in
`PATH`. Check the chosen program from the same terminal in which you launch
Hiewbie. The plugin does not include either program.

## Browser availability

Loading the manifest in [Hiewbie online](https://online.hiewbie.com/) registers
`extension.file-type.identify`, but a browser cannot start a native `file` or
`diec` process. Running it there produces the existing unavailable response and
does not upload the document or start an external tool. Use the native editor
for the identification action.

## Use in the native editor

1. Open a file, for example `hiewbie hello.txt`. A text file, image or executable
   is suitable; the cursor position does not matter.
2. Press **F11** or **Ctrl+N**, then **F2**. Enter the path to `file-type.hxe`
   and press **Enter**. Hiewbie reads the adjacent `file-type.wasm` itself.
3. Return to the editor with **Esc**. Press **F1**, then **/**, type
   `extension.file-type.identify`, and press **Enter**. Installation is a
   one-time step; everyday use goes through this shared command index.
4. In **Program**, choose **file** or **diec** with **Left/Right**, then press
   **Enter**.
5. Review and approve the displayed command. The manifest permits
   `file --brief {document}` and `diec {document}`; `{document}` is the temporary
   copy. Refusing leaves the program unstarted.
6. Read the resulting text. For an ordinary ASCII text file, `file` should
   identify text. Exact descriptions depend on the installed program/version.

The result does not change the open file. The external program runs with your
user account's permissions; the Wasm module's restrictions do not sandbox that
program.

**Esc** closes the result. Invoke `extension.file-type.identify` again to run a
new identification; each external-program request is checked against the
current module, program file, and permission decision. Unloading the plugin
removes the command.

## Run from the command line

From the repository root, with Hiewbie and `file` installed:

```sh
printf 'Hello from Hiewbie\n' > hello.txt
hiewbie --run-extension examples/plugins/file-type/file-type.hxe \
  --extension-argument program=file --extension-allow file --json hello.txt
```

For Detect It Easy:

```sh
hiewbie --run-extension examples/plugins/file-type/file-type.hxe \
  --extension-argument program=diec --extension-allow diec --json program.exe
```

`--extension-allow` approves that program for this run. Choosing `program=diec`
alone does not approve it. Replace the manifest path if you downloaded the pair
outside a checkout.

## Limits and troubleshooting

- **Program not found:** check its installation and `PATH`; the loader looks in
  absolute directories in `PATH`.
- **Was not run:** the request was refused or has no permission. In a script,
  supply the matching `--extension-allow` value.
- The native adapter copies files up to **1 GiB** for an external program. This
  example displays up to **8 KiB** of the program's response.
- Browser loading cannot make this native feature available; use the terminal
  version for this example.

[Source](src/lib.rs) · [All examples](../README.md) ·
[Extension capabilities](../../../docs/extension-coverage.md)
