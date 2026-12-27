# Native SDK example

Use Wasm for new extensions that can use the host's available services. This
example combines an editor-provided byte snapshot with the operating system's
file-mapping alignment. Windows reports allocation granularity and Unix reports
page size. The example checks the range's alignment and reports its zero-byte
count. [Choosing Wasm or native](https://docs.hiewbie.com/plugins/#when-native-code-is-appropriate)

## Build and run

From the repository root, build the editor with `cargo build --locked -p hiewbie`.
Build the example for the same OS and CPU. On Linux and FreeBSD:

```sh
cc -std=c11 -O2 -Wall -Wextra -Werror -fPIC -shared \
  -I crates/hiewbie-native-plugin/include examples/native-plugin/mapping.c \
  -o target/native-mapping.so
```

On macOS, use `-dynamiclib` in place of `-shared` and name the output
`target/native-mapping.dylib`. On Windows, use an MSVC Developer Command Prompt
for the editor's architecture:

```bat
cl /nologo /std:c11 /O2 /MT /LD /Icrates\hiewbie-native-plugin\include ^
  examples\native-plugin\mapping.c /Fotarget\native-mapping.obj /Fetarget\native-mapping.dll
```

Open a file in the editor. Press **F11**, then **F2**, and enter the library's
path. Select the **Native SDK** row with **Enter** or **F11**. Read the path
and SHA-256 in the authorization dialog and press **Y** to allow one run.
The result shows the sampled bytes, their file offset, and the OS alignment.
**Esc** closes the result or stops a running invocation.

## ABI 1

- Export both functions in [hiewbie_native.h](../../crates/hiewbie-native-plugin/include/hiewbie_native.h).
  They use the target's C calling convention and natural struct alignment.
  Return ABI version 1 from `hiewbie_native_abi_version`. The loader checks
  for it before calling `hiewbie_native_analyze`.
- `document_length` and `offset` are 64-bit byte counts. The host supplies
  up to 64 KiB starting at the marked block's first byte, or at the cursor
  when there is no block. The snapshot includes pending edits. An empty
  view has length zero.
- Return the positive number of UTF-8 bytes in the result, excluding a
  terminator, or a negative error status. Result capacity is 4 KiB.
  Both buffers live until the call returns. The SDK supplies a read-only
  snapshot and a report buffer. The worker uses standard output for its
  report protocol. Libraries can send diagnostic messages to standard error.
- Each invocation loads the approved copy in a fresh worker, calls the ABI,
  and unloads the library when the call returns. Use system libraries or
  dependencies the OS loader can resolve from the worker. Libraries beside
  the original plugin file need their own installation or loader settings.
  Missing dependencies and incompatible architectures are reported on load.
- The worker runs with your OS permissions. It can use OS services directly,
  including services outside the Hiewbie API. The separate process gives the
  editor a way to report a crash or end a run after the ten-second deadline.
  Approval applies to a single invocation of the displayed library copy.

On Unix, replay the example and the approval, ABI mismatch and crash cases
through the terminal:

```sh
python3 scripts/replay_native_plugin_f11.py --binary target/debug/hiewbie
```
