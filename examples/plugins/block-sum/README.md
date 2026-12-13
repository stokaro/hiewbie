# Checksum of the block

Computes one checksum of a marked byte block. Choose CRC-32, CRC-16, Adler-32,
the sum of the bytes, or their XOR. It reports the value in hexadecimal and does
not change the document.

## Native demonstration

![Checksum of the block in the native Hiewbie console](native-demo.gif)

[Original terminal recording](native-demo.cast) · [How to record it again](../../../docs/plugin-demos.md)

Recorded in a native Linux x86_64 terminal session with generated input.
The GIF adds reading time between the captured actions.

## Get the files

Download [block-sum.hxe](block-sum.hxe) using **Download raw file** on GitHub.
This one file contains the compiled plugin and its metadata. Rust is only
needed to rebuild it. You can rename the file while keeping the `.hxe` suffix.

## Example

Create `checksum.txt` with exactly nine ASCII bytes and no trailing newline:

```sh
printf '123456789' > checksum.txt
```

Mark all nine bytes. These are the expected results:

| Checksum choice | Result |
| --- | --- |
| `CRC-32` | `CBF43926` |
| `CRC-16` | `BB3D` |
| `Adler-32` | `091E01DE` |
| `Sum of bytes` | `000001DD` |
| `XOR of bytes` | `31` |

The exact byte selection matters: including a line ending changes the result.

## Use in the browser

1. Open the file in [Hiewbie online](https://online.hiewbie.com/) and switch to
   **Hex** or **Code**. Mark the block with `*` at its first and last bytes.
2. Choose **Extensions → Load extension** and select `block-sum.hxe`.
   Click **Open** to load it.
3. Open **Commands → Advanced commands**, select
   `extension.block-sum.checksum`, and click **Run**. Loading through
   Extensions is a one-time registration step; ordinary use goes through the
   shared command index.
4. Choose the algorithm in the **Checksum** list and click **Run**. The results
   show, for example, `CRC-32: CBF43926`. **F1 Help** describes the algorithms;
   **Esc** closes the results.

The catalog entry needs a completed block selection outside Text mode.

## Use in the native editor

Run `hiewbie checksum.txt`, switch to Hex or Decode, and mark the first and last
bytes with `*`. Install the plugin once with **F11** or **Ctrl+N**, then **F2**:
enter the path to `block-sum.hxe` and press **Enter**. Return to the editor
with **Esc**. For ordinary use press **F1**, then **/**, type
`extension.block-sum.checksum`, and press **Enter**. Use **Left/Right** to
choose the checksum and **Enter** to run it. **F1** in the checksum form shows
the module's help. An extension in the installed-extension directory is
discovered when the command index first opens, so F11 is not required on later
sessions.

## Run from the command line

From the repository root, for the nine-byte example:

```sh
hiewbie --run-extension examples/plugins/block-sum/block-sum.hxe \
  --extension-block 0:9 --extension-argument sum=CRC-32 checksum.txt
```

`--extension-block START:END` uses hexadecimal file offsets and excludes `END`.
The argument ID is `sum`; its accepted values are exactly the five names in the
table. Quote an argument containing spaces, for example
`--extension-argument 'sum=Sum of bytes'`. Add `--json` for a structured report.

## Limits and algorithm details

- The selected block must contain 1 through 65,536 bytes; larger blocks are
  refused. This example does not stream a checksum over a larger file.
- CRC-32 uses the reflected polynomial `EDB88320`, an initial value of
  `FFFFFFFF`, and a final inversion, as used by ZIP/PNG.
- CRC-16 uses reflected polynomial `A001`, an initial value of zero, and no
  final inversion: the ARC/LHA variant.
- Adler-32 uses modulus 65,521. The byte sum is shown as a 32-bit value and the
  XOR as an 8-bit value. These are checksums, not cryptographic hashes.

See the [source](src/lib.rs), [plugin index](../README.md), and
[build instructions](../README.md#build).
