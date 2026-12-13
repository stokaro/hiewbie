# Base64 decoder

This module provides the `base64` version 1 service to other extensions. It
decodes the bytes another module sends it and returns the decoded bytes. It does
not inspect the open file or show an analysis of its own. Use
[Base64 text](../base64-text/README.md) to find and display encoded text in a file.

## Native demonstration

![Base64 decoder in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
This service is demonstrated through its Base64 text consumer.
The GIF adds reading time between the captured actions.

## Get the files

Download [base64-decoder.hxe](base64-decoder.hxe) and
[base64-decoder.wasm](base64-decoder.wasm). On GitHub, open each file and use
**Download raw file**. Keep the filenames unchanged and take both files from the
same repository revision: the manifest names the module and checks its SHA-256.
Keep them in one directory. The Wasm module is already built; Rust is not needed
to run it.

For the example below, also download
[base64-text.hxe](../base64-text/base64-text.hxe) and
[base64-text.wasm](../base64-text/base64-text.wasm), again as a matching pair.
Save this text in a file named `encoded.txt`:

```text
SGVsbG8sIHdvcmxkIQ==
```

The service decodes it to `Hello, world!`; the Base64 text module presents that
result and its position in the file.

## Use in the browser

1. Open `encoded.txt` in [Hiewbie online](https://online.hiewbie.com/) and put the
   cursor at the start of the text.
2. Choose **Extensions → Load manifest**. In the file chooser, select
   **both** `base64-decoder.hxe` and `base64-decoder.wasm` in **one selection**.
   Use Command-click on macOS or Ctrl-click on Windows/Linux, then click **Open**.
3. Open **Extensions → Load manifest** again and select both `base64-text.hxe`
   and `base64-text.wasm` together. Load this consumer after its decoder service.
4. Open **Commands → Advanced commands**, select
   `extension.base64-text.inspect`, and click **Run**. The finding shows
   `Hello, world!`; selecting it returns to the encoded bytes. Loading the two
   modules is the one-time registration step; ordinary use goes through the
   shared command index.

Do not run **Base64 decoder** as an analyzer. Loading it makes its service
available to Base64 text. Each load needs one manifest and its named module
together; selecting either file alone does not install that pair.

## Use in the native editor

Start the editor with `hiewbie encoded.txt`. Install the service once with
**F11** or **Ctrl+N**, then **F2**: enter the path to `base64-decoder.hxe` and
press **Enter**. Keep `base64-decoder.wasm` beside that manifest. Use **F2**
again to load `base64-text.hxe`, whose module must also be beside it. Return to
the editor with **Esc**. For ordinary use press **F1**, then **/**, type
`extension.base64-text.inspect`, and press **Enter**. **Enter** on a finding
jumps to its encoded bytes. The decoder deliberately has no standalone command;
its availability enables the consumer command.

The service remains available until it is unloaded. Unloading or reloading it
through Extensions updates the consumer command immediately; an in-progress
consumer run finishes or is canceled under the same dependency lifecycle.

## Run from the command line

From the repository root, with `encoded.txt` in the current directory:

```sh
hiewbie --run-extension examples/plugins/base64-text/base64-text.hxe \
  --extension-service examples/plugins/base64-decoder/base64-decoder.hxe \
  --json encoded.txt
```

`--extension-service` supplies the provider to the consumer. Passing this service
itself to `--run-extension` is refused because it only works for other modules.
The command reports the finding and leaves the input file unchanged.

## Limits

- Requests are limited to 64 KiB. The service receives only the request, not the
  open document.
- Input uses the standard `A–Z`, `a–z`, `0–9`, `+`, `/` alphabet, with at most
  two `=` characters at the end. Its length must be a multiple of four.
- Whitespace inside a request and the URL-safe `-` and `_` alphabet are not
  accepted. Unpadded text works only when its length is already a multiple of
  four. Invalid input returns an empty reply.
- This module has no user arguments, result window, or edit operation. The
  consumer decides which replies to display; Base64 text only displays printable
  ASCII text and has its own scanning limits.

See the [source](src/lib.rs), [plugin index](../README.md), and
[build instructions](../README.md#build).
