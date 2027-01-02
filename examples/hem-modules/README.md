# HEM modules built from source

A HEM module is a 32-bit Windows DLL. The source of a module can also be built for the system
that hiewbie runs on: Windows, macOS, Linux or FreeBSD, on x86-64, ARM64 or RISC-V. It then runs in F11
beside the original modules, and it needs neither the 32-bit helper nor the interpreter.

Write a [WebAssembly plugin](https://docs.hiewbie.com/plugins/) for something new. It runs on
every system and in the browser, and it cannot touch your files. Build a module from source
when you have one already, or when it needs a library of the system.

- [`xor-mask.c`](xor-mask.c) changes the marked block with a mask that it asks for.
- [`copy-c.c`](copy-c.c) shows a menu and copies the block as a C array or a string.

## Build and run

Build with [`hem.h`](../../crates/hiewbie-native-plugin/include/hem.h) of this repository. On Linux and FreeBSD:

```sh
cc -std=c11 -O2 -shared -fPIC -I crates/hiewbie-native-plugin/include \
  examples/hem-modules/xor-mask.c -o xor-mask.so
```

On macOS name the result `xor-mask.dylib`. On Windows use a Developer Command Prompt for the
architecture of the editor:

```bat
cl /std:c11 /O2 /MT /LD /Icrates\hiewbie-native-plugin\include ^
  examples\hem-modules\xor-mask.c /Fexor-mask.dll
```

Put the library into the [folder for HEM modules](https://docs.hiewbie.com/hiew/modules/) and press **F11**.
The row says `HEM · Rebuilt`. Before the first run hiewbie shows the path and the SHA-256 and
asks. Without the editor:

```console
$ hiewbie --run-hem ./xor-mask.so --extension-block 0x10:0x20 --hem-answer "hex:A5 5A" \
    --extension-copy copy.bin input.bin
```

A module runs in a process of its own **with your rights**. It can read and change your files and
start programs, and the process does not contain it. What it writes through the editor waits for
your review, and an Undo takes it back.

## Change the source of a module

`hem.h` has the names of HEM SDK 0.54, so most of the source stays as it is.

| In the original | Here |
| --- | --- |
| `#include "hem.h"` of the SDK, with packed structures of a 32-bit process | The header of this repository, with the layout of your system |
| `__cdecl`, `DllMain` | Not needed. `HEM_API` is empty. Mark `Hem_Load` with `HEM_EXPORT` |
| `DWORD`, `long` or `int` that keeps a pointer | `uintptr_t` |
| Text in the code page of the console | UTF-8 |
| `OpenClipboard`, `SetClipboardData` | `HiewbieGate_Clipboard(text)` |
| Other calls of Windows, such as `CreateFile` and `MessageBox` | The calls of your system. A module has no window and no console of its own |
| `HiewGate_GetHem2HemGate` | Returns `HEM_ERR_HEM_NOTFOUND`, because these modules do not see each other |
| `HIEWINFO_TAG.HiewGate` with packets | `NULL`. Call the functions of the header |

The editor reports SDK 0.52 and HIEW 8.63, as it does for original modules.

Check the license before you share a build. The SDK does not say what may be done with its examples, and
some modules are under the GPL.
