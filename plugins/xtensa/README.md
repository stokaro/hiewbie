# Xtensa instructions and ESP application images

[xtensa.hxe](xtensa.hxe) opens the firmware of ESP8266 and ESP32 boards: the header of
an ESP application image, its segments at their load addresses, and the Xtensa code of
its chip. Without this package a firmware file opens as ordinary bytes. HIEW 8.63 has
neither the decoder nor the format.

The plugin supplies three contribution points of
[ADR 0015](../../docs/adr/0015-extension-contribution-points.md):

| Part | What it does |
| --- | --- |
| `decoder@2` | Decodes Xtensa instructions for Code, as `xtensa.xtensa` with a profile for each chip |
| `address-map@2` | Maps the segments of an image to their addresses, as `xtensa.memory` |
| `format-view@2` | The F8 screens: the image header with its checksum, the segments, and the images of a file that holds several |

| Profile | Chip | Instructions besides the common ones |
| --- | --- | --- |
| `esp8266` | ESP8266 with the LX106 | None. `MULL` and `NSA` are common to all four |
| `esp32` | ESP32 with the LX6 | Register windows, loops, the high half of products, division, `MIN` to `CLAMPS`, Booleans, MAC16, single precision, `S32C1I`, `L32AI` and `S32RI`, `LDDR32.P`, `SDDR32.P` and `S32NB`, and the thread pointer. Only this chip has helpers for double precision, `F64ADDC` and its relatives, and output signals, `SETB_EXPSTATE` and its relatives |
| `esp32s2` | ESP32-S2 with the LX7 | Those of the ESP32 without loops, Booleans, MAC16, floating point, `S32C1I` and the two groups that only the ESP32 has. `SALT`, and GPIO instructions that only this chip has |
| `esp32s3` | ESP32-S3 with the LX7 | Those of the ESP32 without the two groups that only the ESP32 has. `SALT`, and the vector and GPIO instructions of this chip |

The ESP32-C and ESP32-H chips have RISC-V processors. The plugin shows the headers and
addresses of their images, and the [`riscv` plugin](../riscv/README.md) decodes their
code: choose `riscv.riscv` in Ctrl+A, press **C** until the CPU row shows `RV32GC`, and
press **Enter**. Without this choice that decoder reads code for 64-bit processors, and
many calls look like additions.

## Use it

1. Copy the package into the [extension directory](../../docs/commands.md#installed-extensions)
   or open **F11 → F2 Load** and select the file. In the
   [browser](https://online.hiewbie.com/) choose **Extensions → Load extension**.
2. Open an image, such as the `.bin` file that ESP-IDF or the Arduino core builds. The
   terminal editor opens it in Text, as every file: press **Enter** for Hex, or start with
   `--mode hex`. Hex shows the addresses of the segments, such as `.40080000`, and file
   offsets for the headers between them.
3. Press **F8** in Hex for the header and **F5** there to go to the entry point, then
   **Enter** to decode it. The key at the right of a call, a branch or a literal load,
   such as **2**, leads to its target, and **Backspace** returns.
4. **F8 → F6** lists the segments. **Enter** goes to the bytes of the selected one.

The first image of a file can be a boot loader: the files of the Arduino core for the
ESP8266 have one at 0 and the program at 1000h, and a copy of the flash memory has the
program at a multiple of 64 KiB. The plugin finds the images. Such a file still opens at
its first byte, but the addresses, the entry point and F8 are those of the second image.
**F8 → F7** lists the images, and **Enter** selects another one. **Shift+F8** has the
same list with the entry point. In the list of commands, **F1** and then **/**,
`analysis.select-bank` with `{"slot":0,"bank":0}` selects the first image.

A little-endian ELF file for Xtensa chooses the decoder too, but its header does not name
the chip. The decoder then knows the instructions of all four chips. Press **Ctrl+A** and
then **C** until the CPU row shows the chip. The GPIO instructions of the ESP32-S2 need
its profile, because the ESP32-S3 has others in their place.

Code without a header, such as a copy of the RAM, gives no addresses. Choose
`xtensa.xtensa` in Ctrl+A, the chip with **C**, press **F4** and type the address of the
first byte, for example `40080000`. Instructions have 2 to 4 bytes without an alignment, so
start at the first byte of one: a function starts with `entry` or, on the ESP8266, often with
`addi a1,a1,-16`.

The same file runs without a terminal:

```sh
hiewbie --run-extension plugins/xtensa/xtensa.hxe --contribution decoder --entry app.bin
hiewbie --run-extension plugins/xtensa/xtensa.hxe --contribution decoder \
  --address 400d0020 --count 40 app.bin
hiewbie --run-extension plugins/xtensa/xtensa.hxe --contribution decoder \
  --base 40080000 --cpu xtensa.xtensa.esp32 iram.bin
hiewbie --run-extension plugins/xtensa/xtensa.hxe --contribution address-map \
  --bank 0:0 firmware.bin
hiewbie --run-extension plugins/xtensa/xtensa.hxe --contribution format-view app.bin
```

## Rows

The text is that of GNU objdump in Espressif's toolchain, without the spaces behind the
commas: `l32i.n a3,a2,0`, `addi a1,a1,-16`, `ee.vld.128.ip q0,a2,16`. A number is decimal
from -255 to 255. Other numbers are hexadecimal with the 32 bits of a register, as in
`movi a2,0x123` and `movi a2,0xfffff800`.

- `j`, `call0`, `call4`, `call8`, `call12` and the branches have a target. `jx`, `callx0`
  to `callx12` and the returns have none, because the register is not known.
- The target of `loop`, `loopnez` and `loopgtz` is the address behind the last instruction
  of the loop.
- `l32r a2,0x40080000` loads the word at that address, and its key opens the word in Hex.
  objdump also prints the value of the word. It can be 256 KiB in front of the
  instruction, and a decoder gets only the bytes near it, so the rows leave the value out.
- A target without bytes in the file, such as a function in the ROM of the chip, has no key.
- An instruction that the chip lacks is `#UNK` with the name of the option that the
  manual gives it, as in `#UNK ; Windowed Register Option`, or with the processor or
  chip that has it. Its row has the length of the instruction, so the next one stays in
  step.
- Some vector instructions of the ESP32-S3 and a second form of its `nop` have 4 bytes, and
  the longest rows need more than 80 columns. The other chips read the first 3 bytes of
  them as an unknown instruction.

The words in front of a function are often literals, which Code shows as instructions.

## Images and addresses

F8 shows the number of segments, the mode, size and clock of the flash memory, the entry
point, the chip with the oldest and the newest revision that can run the image, and whether
a SHA-256 digest follows. `any` stands for a revision without a limit, and `2MB-c1` and
`4MB-c1` are the names of esptool for two layouts of the ESP8266. F8 compares the checksum
with the bytes of the segments, for images of up to 16 MB, and a `!` marks a wrong one with
the value that the bytes give. It does not compute the SHA-256 digest. A `!` also marks an
entry point outside the segments, and a segment or a digest that the end of the file or the
next image cuts. None of this blocks Code.

The table of the segments names the memory of each address, such as `IRAM` or `IROM`, from
the memory map of the chip. A segment at the address 0 fills the space up to the next one and
has no addresses. If two segments claim an address, only the first one gets its addresses.
For a chip with a RISC-V processor F8 shows no clock, and the table names no memories. The
header of the ESP8266 has no revisions and no digest.

The plugin recognizes a file by two bytes at its start or at 1000h: the magic number E9h and,
seven bytes further, 40h, the high byte of the entry point. A file for a chip with other
addresses, such as the ESP32-P4, needs a choice in the list of commands:
`analysis.set-address-map` with `{"map":"xtensa.memory"}` and `analysis.set-format-view` with
`{"view":"xtensa"}`. Another file can have the two bytes by chance, for example a DOS program
that starts with a jump. It gets no addresses when its other fields cannot be those of an
image, but F8 shows them as a header. `{"map":"none"}` and `{"view":"none"}` turn the map and
the screens off.

The plugin looks for more images at 1000h, at 2000h and at each multiple of 64 KiB up to
128 MB, and takes the first 16 whose headers have possible values. An image with impossible
lengths, or an update that stopped, ends where the next image starts. A wrong length that is
possible can hide the images behind it, and F8 then marks the checksum. An image without any
address, such as the header that is left of an erased program, is not in the list when the
file has another one.

The header of the ESP8266 has 8 bytes and does not name the chip. That of the other chips has
24 bytes and names it. Nothing says which header a file has. If the byte 0Bh is 3Fh or 40h,
the high byte of an address, the plugin reads the header of the ESP8266.

The plugin does not assemble text. It does not read partition tables, the images of the
ESP8266 that start with EAh, eFuse blocks or encrypted flash memory, and it does not apply
the relocations of object files. The manifest declares `input=document` and no capability, so
the module reads the open file and cannot propose a change.

## Sources and checks

The manuals of these processors are the Xtensa Instruction Set Architecture Reference Manual
of Cadence and, for the vector instructions, the ESP32-S3 Technical Reference Manual. Neither
was at hand while the plugin was written, so its encodings are not checked against them, and
no code ran on hardware. They are checked against Espressif's toolchain esp-15.2.0_20251204
with GNU objdump 2.45, which knows the four chips:

- [`xtensa-decode.tsv`](../../tests/fixtures/xtensa-decode.tsv) has about 10,800 rows: every
  instruction of each chip with the ends of its operands, and words that the chip lacks.
  Capstone 6.0.0a11 reads the same bytes and has to agree on the instructions that it knows.
  It refuses a return whose unused field is not 0, and there the rows follow objdump. It also
  reads instructions that a chip lacks, so only objdump says which ones a chip has.
- [`xtensa-digests.tsv`](../../tests/fixtures/xtensa-digests.tsv) has hashes of the rows of
  65,536 words of each chip, spread over all encodings, and of each instruction of the table
  with each of its bits changed but the first four, which give the length.
- Before the first release the decoder was compared once with the toolchain for all
  encodings: the text of every word of 2 and 3 bytes for each chip, and the name of every
  word of 4 bytes for the ESP32-S3. The texts differ only for 560 words of the ESP8266, for
  which objdump has no operands of `rer` and `wer` and no names of two special registers.

[`generate_xtensa_vectors.py`](../../scripts/generate_xtensa_vectors.py) writes both files
without the decoder. It finds the instructions by giving objdump the words, and lists every
place where the text of a tool changes. The encodings of the vector instructions come from
the same method: the answers of objdump to words that differ in one bit. No code or table of
binutils or Capstone is included.

The layout of an image follows the chapter
[Firmware Image Format](https://docs.espressif.com/projects/esptool/en/latest/esp32/advanced-topics/firmware-image-format.html)
of the esptool documentation, and the chip numbers, the flash modes and the limits of the
segments follow `esp_app_format.h` and the boot loader of
[ESP-IDF](https://github.com/espressif/esp-idf). The number and the addresses of the
ESP32-E22, which ESP-IDF did not know then, are those of esptool. The options and memory
ranges of the ESP32, ESP32-S2 and ESP32-S3 follow the headers of ESP-IDF. For the ESP8266,
which ESP-IDF does not support, the options are those of objdump, and the memory ranges those
of the linker scripts of the [Arduino core](https://github.com/esp8266/Arduino). The
[fixtures](../../tests/fixtures/esp_images.rs) are generated programs, and esptool 5.7.0
reads them without an error.

## Rebuild and verify

Use the repository toolchain with the `wasm32-unknown-unknown` target. The guest has a
separate lockfile.

```sh
cargo test --locked --manifest-path plugins/xtensa/Cargo.toml
sh plugins/build.sh xtensa --check
cargo test --locked -p hiewbie --bin hiewbie esp_tests
cargo test --locked -p hiewbie --test extension_cli an_esp_image
cargo test --locked -p hiewbie-plugin --lib tests::isa
```

Without `--check` the script writes the package again, after a source change. The decoder is
original code, and the [`decoder` fuzz target](../../fuzz/replay/src/isa.rs) covers it.
