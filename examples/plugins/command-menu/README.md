# Command menu

`command-menu` contributes `extension.command-menu.open` to the ordinary
command index and suggests **Alt+Shift+G** as a direct binding. Running it shows
a menu of 16 existing editor commands. Choosing
a row closes the plugin view and runs that command. It demonstrates both a
plugin-defined entry point and checked dispatch back into editor commands
without interpreting the open file's bytes.

Any file is suitable. The plugin itself does not propose byte changes; the
command you select has its usual editor behavior and prerequisites.

## Native demonstration

![Command menu in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [command-menu.hxe](command-menu.hxe) and
[command-menu.wasm](command-menu.wasm) using **Download raw file** on each
GitHub file page. Put both in one directory, keep their exact filenames, and
download both from the same revision so the manifest's SHA-256 matches. The
checked-in module is ready to use; compilation is optional.

## Use it in the browser

1. Open a file in [online.hiewbie.com](https://online.hiewbie.com/), or open
   the built-in sample.
2. Choose **Extensions → Load manifest**. Select **both `command-menu.hxe`
   and `command-menu.wasm` in the same file chooser**, then open them.
   Use **Command-click** on macOS or **Ctrl-click** on Windows/Linux.
   The files cannot be loaded separately.
3. Press **Alt+Shift+G**, or open **Commands → Advanced commands**, select
   `extension.command-menu.open`, and click **Run**. Loading through
   Extensions is a one-time registration step; ordinary use goes through the
   shared command index.
4. Click **Calculator**. The plugin view closes and the editor's calculator
   opens. Close it to return to the file.

## Use it in the native editor

1. Open any file, for example `hiewbie sample.bin`.
2. Press **F11** or **Ctrl+N**, then **F2**. Enter the path to
   `command-menu.hxe` and press **Enter**. Its `.wasm` must be beside it.
3. Return to the editor with **Esc** and press **Alt+Shift+G**. The searchable
   fallback is **F1**, then **/**: type `extension.command-menu.open` and press
   **Enter**. An installed manifest
   is discovered when the command index first opens, so F11 is not required in
   later sessions.
4. Select **Calculator** with the arrow keys and press **Enter**.
   The calculator opens; **Esc** returns to the editor.

## Available rows

| Group | Commands |
| --- | --- |
| File | Information about this file; Visited files; Files of the command line |
| Block | Mark the whole file; Move the end of the block to the cursor; Write the block to a file |
| Places | Go to an address; Go to the current bookmark; Names and comments; Search; Search again |
| Tools | Pending changes; Calculator; Strings; Start or stop the recording of a macro; Macros |

These are ordinary editor commands. For example, **Write the block to a file**
needs a marked block and **Search again** needs a previous search. Availability
also follows the frontend; a command related to native command-line files does
not acquire a browser filesystem through this plugin.

## Run from the command line

From the repository root, with `hiewbie` installed:

```sh
hiewbie --run-extension examples/plugins/command-menu/command-menu.hxe --json sample.bin
```

This prints the menu's report and command IDs. It does not choose or execute
a menu entry; use the interactive editor for that.

See the [source](src/lib.rs) and [build instructions](../README.md#build).
