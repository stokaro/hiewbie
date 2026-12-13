# Look up the file by its hash

`known-file` computes the SHA-256 of the whole open document and asks a
hashlookup server whether it recognizes that hash. It shows the hash and,
when supplied by the server, the file's name, size and source. Any file is
suitable; the plugin does not change its bytes.

The request sends the **SHA-256 in a GET URL**, not the file contents. The hash
is calculated from the editor's current document, including pending byte
changes, so it can differ from the hash of the original file on disk.

## Native demonstration

![Look up the file by its hash in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The lookup uses a local demonstration server with a generated reply.
The GIF adds reading time between the captured actions.

## Get the plugin

Download [known-file.hxe](known-file.hxe) and [known-file.wasm](known-file.wasm)
using **Download raw file** on each GitHub file page. Keep them together with
their original filenames and download both from the same revision. The
manifest binds the module to its SHA-256. The module is already built; no
Rust toolchain is required to use it.

## Choose a server

| Server choice | What it requires |
| --- | --- |
| `https://hashlookup.circl.lu` | Access to CIRCL's public hashlookup service |
| `http://127.0.0.1:5000` | A hashlookup-compatible server already running on your own computer |

The local choice does not start or install a server. Both choices use
`GET /lookup/sha256/<hash>`. The editor asks before sending, unless you have
already allowed or denied this module's requests for the selected server.

## Use it in the browser

1. Open a file in [online.hiewbie.com](https://online.hiewbie.com/).
2. Choose **Extensions → Load manifest** and select **both `known-file.hxe`
   and `known-file.wasm` in the same file chooser**. Hold **Command** on macOS
   or **Ctrl** on Windows/Linux to select both, then open them. They cannot
   be loaded one at a time.
3. Open **Commands → Advanced commands**, select
   `extension.known-file.lookup`, and click **Run**. Loading is the one-time
   registration step; ordinary lookups use the shared command index.
4. Choose **Server**, then click **Run**. Wait for hashing to finish.
5. Review the request URL. Choose **Send** to send that request once, or
   **Esc Refuse** to send nothing.
6. Read the result. **F5 Again** repeats the lookup for the calculated hash.

The server must allow requests from the web app's origin (CORS). Browser
network and local-network policies can also prevent a request, especially to
the local server. Permission in Hiewbie alone does not override those rules.

## Use it in the native editor

1. Open your file, for example `hiewbie program.exe`.
2. Press **F11** or **Ctrl+N**, then **F2**. Enter the path to `known-file.hxe`
   and press **Enter**. Keep `known-file.wasm` beside it.
3. Return to the editor with **Esc**. Press **F1**, then **/**, type
   `extension.known-file.lookup`, and press **Enter**.
4. Choose the server with **Left/Right**, then press **Enter** to run.
5. At the request prompt, **Enter** sends once; **Esc** refuses.
6. Read the report. **F5** asks the server again for the same calculated hash.

Close and run the plugin again to calculate a new hash after changing the
document. Cursor position and block selection do not restrict hashing.

## Understand the result

| Result | Meaning |
| --- | --- |
| The server knows this file | HTTP 200; matching metadata may be shown |
| The server does not know this file | HTTP 404; the hash was not found |
| The server was not asked | The request was refused |
| The server did not answer | The request failed without a usable HTTP response |
| The server answered with status … | Another HTTP status was returned |

A match is identification data, not a safety verdict. An unknown file can
still be harmless, and a known file can still be unwanted. The plugin reads
at most the first 64 KiB of the response and displays the supported metadata
fields when they are present as strings.

## Run from the command line

From the repository root, with `hiewbie` installed:

```sh
hiewbie --run-extension examples/plugins/known-file/known-file.hxe \
    --extension-argument server=https://hashlookup.circl.lu \
    --extension-allow https://hashlookup.circl.lu --json program.exe
```

`--extension-allow` explicitly permits this run's request. For a local server,
use `http://127.0.0.1:5000` in both options. The command-line mode does not
open an interactive permission dialog.

See the [source](src/lib.rs), [extension coverage](../../../docs/extension-coverage.md),
and [build instructions](../README.md#build).
