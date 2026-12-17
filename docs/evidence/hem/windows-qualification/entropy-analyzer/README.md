# EntropyAnalyzer 1.02 on a Windows desktop

Issue [#574](https://github.com/stokaro/hiewbie/issues/574). Status: **passed**: 2 of 2 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs EntropyAnalyzer, which opens its .NET viewer over the console: a graph of the entropy and a gray strip of the same values. A double click goes to that place of the file.

| | |
| --- | --- |
| Module | `Entropy.hem`, SHA-256 `06350e948a24594530c96b5235f22fc6ec707239d31bc8b6c71606bde4d18540` |
| Archive | [EntropyAnalyzer102.zip](https://www.hiew.ru/files/EntropyAnalyzer102.zip), SHA-256 `6ab6951c66cc2abd1f20ef965ed6ef9951c28660cbcfecf7d7a0f73254591cb0` |
| Companion | `EntropyViewer.dll`, SHA-256 `056004d9de99c1c6bc8b9588a12f615691a51e4b50ff0d6d59fcc0eea8225bf4` |
| Companion | `EntropyViewer.cfg`, SHA-256 `ce5d98d8ce25dcb49615399cc976484a15aafe51f78e85a54a239254e86a469c` |
| Runtime | `Hem/MSVCR100.dll` from [vcredist_x86.exe](https://download.microsoft.com/download/C/6/D/C6D0FD4E-9E53-4897-9B91-836EBA2AACD3/vcredist_x86.exe) (`F_CENTRAL_msvcr100_x86`), SHA-256 `60c06e0fa4449314da3a0a87c1a9d9577df99226f943637e06f61188e5862efa` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## entropy-analyzer: passed

4 KiB of four kinds of data; a double click goes to block 10; Escape closes a second run.

Input `entropy.bin` (4096 bytes, SHA-256 `775af2bc56024e90586fbc3b98ec3e9a08b80526216ae9c21ccfa48962f1d718`): 4 KiB in 256-byte blocks: four of zeros, four of text, four byte ramps, four of a SHA-256 stream.
Command: `hiewbie.exe --mode hex entropy.bin`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the module ends without results, and the status line says so (04-review) | `Entropy Analyzer: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (04-review) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (entropy.bin) | `775af2bc56024e90586fbc3b98ec3e9a08b80526216ae9c21ccfa48962f1d718` | `775af2bc56024e90586fbc3b98ec3e9a08b80526216ae9c21ccfa48962f1d718` | pass |
| a second run in the same session ends without results (06-review) | `Entropy Analyzer: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (06-review) | `Extensions` | `not seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| 256-byte block entropies computed here, as gray levels (03-result.png) | `0,0,0,0,80,80,80,80,255,255,255,255,228,228,227,230` | `0,0,0,0,80,80,80,80,255,255,255,255,228,228,227,230` | pass |
| a double click on block 10 goes into it, A00 to AFF (04-review) | `00000A` | `▲    entropy.bin      ↓FRO --------                  00000A00│hiewbie 0.1.0` | pass |

![F11 asks for consent before the module runs](entropy-analyzer-01-consent.png)

*F11 asks for consent before the module runs.*

![The graph and the strip of block entropies](entropy-analyzer-03-result.png)

*The graph and the strip of block entropies.*

![The editor after the module returns, with the outcome in the status line](entropy-analyzer-04-review.png)

*The editor after the module returns, with the outcome in the status line.*

Screencast of the whole session (19 frames, 17.0 s; pauses are shortened to 1.5 s):

![Screencast](entropy-analyzer.gif)

## entropy-analyzer-small: passed

A 256-byte file.

Input `data.bin` (256 bytes, SHA-256 `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880`): bytes 00 to FF.
Command: `hiewbie.exe --mode hex data.bin`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| 256 bytes are too few (03-result) | `Size of data available for analysis is too small` | `seen` | pass |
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
▓ 00000090:                                                      [x]ûùÿÖÜ¢£¥₧ƒ
▓ 000000A0:   ╔═════════════ Entropy Analyzer Error ═════════════╗    ¿⌐¬½¼¡«»
▓ 000000B0:   ║ Size of data available for analysis is too small ║    ╕╣║╗╝╜╛┐
▓ 000000C0:   ╚══════════════════════════════════════════════════╝    ╚╔╩╦╠═╬╧
▓ 000000D0:                                                           ╪┘┌█▄▌▐▀
▓ 000000E0:  E                                                        ΦΘΩδ∞φε∩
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

![Too little data](entropy-analyzer-small-03-result.png)

*Too little data.*

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
