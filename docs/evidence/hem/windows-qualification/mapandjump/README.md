# Map and Jump 1.00 on a Windows desktop

Issue [#857](https://github.com/stokaro/hiewbie/issues/857). Status: **passed**: 2 of 2 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs Map and Jump. It shows the file as a map of 64-byte blocks; the arrows choose a block and Enter moves the cursor to its first byte.

| | |
| --- | --- |
| Module | `MapAndJump.hem`, SHA-256 `72722c1b59bb6ad2a37c0315db3a9154cbbd0d0fbded7309926860de5ebe302a` |
| Archive | [MapAndJump.zip](https://www.hiew.ru/files/MapAndJump.zip), SHA-256 `48ef98f36b6f61c27961e1b96849e8317849b9faba5bd185d4c3fd8231de9d7f` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## mapandjump: passed

A 64 KiB file of four kinds of data; the map goes to block 67.

Input `map.bin` (65536 bytes, SHA-256 `33141c8916e746e48cd2dd4fa43a521ed5633f5e551659b5195b07d72237947c`): 64 KiB: 16 KiB of zeros, of FF bytes, of a SHA-256 stream and of text.
Command: `hiewbie.exe --mode hex map.bin`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the review shows how the module ended (04-review) | `Map and Jump: Completed` | `seen` | pass |
| closing the review returns to the catalog, which notes the outcome (05-catalog) | `Map and Jump: the document is unchanged` | `seen` | pass |
| Escape closes the catalog (05-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (map.bin) | `33141c8916e746e48cd2dd4fa43a521ed5633f5e551659b5195b07d72237947c` | `33141c8916e746e48cd2dd4fa43a521ed5633f5e551659b5195b07d72237947c` | pass |
| a second run in the same session ends (06-review) | `Map and Jump: Completed` | `seen` | pass |
| the catalog notes the second outcome (07-catalog) | `Map and Jump: the document is unchanged` | `seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| the map starts at the first block (03-result) | `Block #0: 0x00000000...0x0000003F` | `seen` | pass |
| three blocks right and one row of 64 blocks down (03-moved) | `Block #67: 0x000010C0...0x000010FF` | `seen` | pass |
| Enter goes to the block (05-editor) | `000010C0` | `▲    map.bin          ↓FRO --------                  000010C0│hiewbie 0.1.0` | pass |
| Escape leaves the cursor where it was (07-editor) | `000010C0` | `▲    map.bin          ↓FRO --------                  000010C0│hiewbie 0.1.0` | pass |

Screen `03-result`:

```text
▲    map.bin          ↓FRO --------                  00000000│hiewbie 0.1.0
↑ 00000000:  00 00 00 00-00 00 00 00-00 00 00 00-00 00 00 00
░ 000
░ 000  ╔═ Block #0: 0x00000000...0x0000003F ════════════════════════════╗
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ║▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓║
░ 000  ╚════════════════════════════════════════════════════════════════╝
░ 000    ▓ - Data     ▓ - Zeros     ▓ - Constant (!0)    ▓ - Read Error
↓ 000
▼ 00000160:  00 00 00 00-00 00 00 00-00 00 00 00-00 00 00 00
 1       2       3       4       5       6       7       8       9      10
```

![F11 asks for consent before the module runs](mapandjump-01-consent.png)

*F11 asks for consent before the module runs.*

![The map with block 67 selected](mapandjump-03-moved.png)

*The map with block 67 selected.*

![The review after the module returns](mapandjump-04-review.png)

*The review after the module returns.*

Screencast of the whole session (23 frames, 11.5 s; pauses are shortened to 1.5 s):

![Screencast](mapandjump.gif)

## mapandjump-small: passed

A 256-byte file.

Input `data.bin` (256 bytes, SHA-256 `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880`): bytes 00 to FF.
Command: `hiewbie.exe --mode hex data.bin`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the module needs a bigger file (03-result) | `refreshingly small` | `seen` | pass |
| the file stays as it was (data.bin) | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | pass |

Screen `03-result`:

```text
▲    data.bin         ↓FRO --------                  00000000│hiewbie 0.1.0
↑ 00000000:  00 01 02 03-04 05 06 07-08 09 0A 0B-0C 0D 0E 0F   ☺☻♥♦♣♠•◘○◙♂♀♪♫☼
▓ 00000010:  10 11 12 13-14 15 16 17-18 19 1A 1B-1C 1D 1E 1F  ►◄↕‼¶§▬↨↑↓→←∟↔▲▼
▓ 00000020:  20 21 22 23-24 25 26 27-28 29 2A 2B-2C 2D 2E 2F   !"#$%&'()*+,-./
▓ 00000030:  30 31 32 33-34 35 36 37-38 39 3A 3B-3C 3D 3E 3F  0123456789:;<=>?
▓ 00000040:  40 41 42 43-44 45 46 47-48 49 4A 4B-4C 4D 4E 4F  @ABCDEFGHIJKLMNO
▓ 00000050:  50 51 52 53-54 55 56 57-58 59 5A 5B-5C 5D 5E 5F  PQRSTUVWXYZ[\]^_
▓ 00000060:  60 61 62 63-64 65 66 67-68 69 6A 6B-6C 6D 6E 6F  `abcdefghijklmno
▓ 00000070:  70 71 72 73-74 75 76 77-78 79 7A 7B-7C 7D 7E 7F  pqrstuvwxyz{|}~⌂
▓ 00000080:  80 81 82 83-84 85 86 87-88 89 8A 8B-8C 8D 8E 8F  ÇüéâäàåçêëèïîìÄÅ
▓ 00                                                                     [x]₧ƒ
▓ 00  ╔════════════════════════ MapAndJump Error ════════════════════════╗
▓ 00  ║ Your file is refreshingly small. Anything else equally small?... ║
▓ 00  ╚══════════════════════════════════════════════════════════════════╝
▓ 00
▓ 0000
▓ 000000F0:  F0 F1 F2 F3-F4 F5 F6 F7-F8 F9 FA FB-FC FD FE FF  ≡±≥≤⌠⌡÷≈°∙·√ⁿ²■
▓
▓
▓
▓
▓
↓
▼
 1       2       3       4       5       6       7       8       9      10
```

![The module refuses a small file](mapandjump-small-03-result.png)

*The module refuses a small file.*

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
