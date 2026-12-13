# Symbols of a library

Browse the symbol table of a static library (`.a` or `.lib`), find a symbol by
part of its name, and jump to the archive member that defines it. The example
reads GNU `ar`, Microsoft LIB and BSD/macOS `ar` symbol-table layouts. It does
not disassemble the member or demangle its names.

## Native demonstration

![Symbols of a library in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [library-symbols.hxe](library-symbols.hxe) using **Download raw file** on GitHub.
This one file contains the compiled plugin and its metadata. Rust is only
needed to rebuild it. You can rename the file while keeping the `.hxe` suffix.

Use a static library that contains a symbol table. If you have a C compiler and
`ar`, this creates a small example on a Unix-like system:

```sh
printf 'int demo_value(void) { return 7; }\n' > demo.c
cc -c demo.c -o demo.o
ar rcs libdemo.a demo.o
```

The result should contain a symbol named `demo_value` or `_demo_value`, depending
on the toolchain, associated with `demo.o`.

## Use in the browser

1. Open [online.hiewbie.com](https://online.hiewbie.com/) and open `libdemo.a`
   or your own static library as the file to inspect.
2. Choose **Extensions → Load extension** and select `library-symbols.hxe`.
   Click **Open** to load it.
3. Open **Commands → Advanced commands**, select
   `extension.library-symbols.inspect`, and click **Run**. Loading is the
   one-time registration step; ordinary inspection uses the command index.
4. Leave **Part of the name** empty and choose **Run** to list all available
   symbols, or enter `demo_value` to filter the sample immediately.
5. Click a symbol row to jump to its member header. In the result view,
   **F5 Filter** asks for a new substring; matching ignores ASCII letter case.
   An empty filter restores the list.

## Use in the native editor

1. Run `hiewbie libdemo.a`.
2. Press **F11** or **Ctrl+N**, then **F2**. Enter the path to
   `library-symbols.hxe` and press **Enter**.
3. Return to the editor with **Esc**. Press **F1**, then **/**, type
   `extension.library-symbols.inspect`, and press **Enter**. Enter a substring
   or leave the field empty, then press **Enter** again.
4. Select a row with the arrow keys and press **Enter** to go to its member.
   **F5** changes the filter while the results are open; **F1** explains it.

The cursor's starting position does not matter. Browsing and filtering leave
the library unchanged.
**Esc** closes the result. Invoking `extension.library-symbols.inspect` again
opens a fresh inspection with the remembered filter; unloading the plugin
removes the command and its open result.

## Run from the command line

From the repository root:

```sh
hiewbie --run-extension examples/plugins/library-symbols/library-symbols.hxe \
  --extension-argument filter=demo_value --json libdemo.a
```

Omit `--extension-argument filter=...` for the unfiltered first result. Adjust the
extension path if you downloaded the plugin elsewhere.

## Limits and troubleshooting

- **No static library with a table of symbols:** a shared library, individual
  object file, or archive without a usable symbol table is not suitable.
- The example reads up to **4 MiB** of the symbol table and **1 MiB** of long
  member names. It displays up to **2,000 rows**, also bounded by its report
  buffer. Use **F5** to narrow a large list.
- Symbol/member labels are shortened for the view. Navigation goes to the
  archive member header, not directly to the machine code of the symbol.

[Source](src/lib.rs) · [Build instructions](../README.md#build) ·
[All examples](../README.md)
