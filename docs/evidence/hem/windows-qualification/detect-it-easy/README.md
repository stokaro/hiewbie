# Detect It Easy HEM 1.0 on a Windows desktop

Issue [#856](https://github.com/stokaro/hiewbie/issues/856). Status: **passed**: 4 of 4 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs DIE_Hem.hem, which starts die\diec.exe on the open file, waits for its output and shows it in a window.

| | |
| --- | --- |
| Module | `DIE_Hem.hem`, SHA-256 `493d5fbe0bd1bb21f5aaa5997964f160eceef998b43249a065a6a626cf3ad2b4` |
| Archive | [DetectItEasy.zip](https://www.hiew.ru/files/DetectItEasy.zip), SHA-256 `b075778526ec445774176d8c737e81a897d6dc7ddb1c152e6f871b3a8a68fd63` |
| Taken from | https://web.archive.org/web/20250415001224id_/https://hiew.ru/files/DetectItEasy.zip (the official URL serves an empty file; see below) |
| Folder | `Hem/die` from `DIE_Hem/die/` of DetectItEasy.zip |
| Runtime | `Hem/die/MSVCR100.dll` from [vcredist_x86.exe](https://download.microsoft.com/download/C/6/D/C6D0FD4E-9E53-4897-9B91-836EBA2AACD3/vcredist_x86.exe) (`F_CENTRAL_msvcr100_x86`), SHA-256 `60c06e0fa4449314da3a0a87c1a9d9577df99226f943637e06f61188e5862efa` |
| Runtime | `Hem/die/MSVCP100.dll` from [vcredist_x86.exe](https://download.microsoft.com/download/C/6/D/C6D0FD4E-9E53-4897-9B91-836EBA2AACD3/vcredist_x86.exe) (`F_CENTRAL_msvcp100_x86`), SHA-256 `d769fafa2b3232de9fa7153212ba287f68e745257f1c00fafb511e7a02de7adf` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

The official archive URL answered with an empty body on 2026-12-17. The Internet Archive holds captures of it from 2015 to 2025 that share one SHA-1 digest; the copy used here matches it, and the project owner accepted it as the source. The project keeps it in its private mirror. DIE prints Shannon entropy plus log2(e)/size, because it starts its sum at 1/ln 2; the expected values below follow that.

## detect-it-easy: passed

A generated ZIP; a second run in the same session.

Input `files.zip` (263 bytes, SHA-256 `074665aca251e71fba267e6e5861d806ed97bdc4ba4d0bd5495d9dedd0148fed`): hem_windows_reference.zip_input(): a ZIP with a stored and a deflated file.
Command: `hiewbie.exe --mode hex files.zip`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the review shows how the module ended (04-review) | `Detect It Easy: Completed` | `seen` | pass |
| closing the review returns to the catalog, which notes the outcome (05-catalog) | `Detect It Easy: the document is unchanged` | `seen` | pass |
| Escape closes the catalog (05-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (files.zip) | `074665aca251e71fba267e6e5861d806ed97bdc4ba4d0bd5495d9dedd0148fed` | `074665aca251e71fba267e6e5861d806ed97bdc4ba4d0bd5495d9dedd0148fed` | pass |
| a second run in the same session ends (06-review) | `Detect It Easy: Completed` | `seen` | pass |
| the catalog notes the second outcome (07-catalog) | `Detect It Easy: the document is unchanged` | `seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| zip.sg of DIE's database matches PK at offset 0 (03-result) | `Binary: archive: ZIP` | `seen` | pass |
| computed here; DIE's sum differs in the sixth decimal (03-result) | `Entropy: 4.366537 ± 0.00001` | `4.366539` | pass |
| the second run gives the same (06-again) | `Binary: archive: ZIP` | `seen` | pass |

Screen `03-result`:

```text
▲    files.zip        ↓FRO --------                  00000000│hiewbie 0.1.0
↑ 00000000:  50 4B 03 04-14 00 00 00-00 00 00 00-21 5C A2 E0  PK♥♦¶       !\óα
▓ 00000010:  9E 9A 19 00-00 00 19 00-00 00 0B 00-00 00 68 69  ₧Ü↓   ↓   ♂   hi
▓ 00000020:  65 77 62 69-65 2E 74 78-74 68 69 65-77 62 69 65  ewbie.txthiewbie
▓ 00000030:  20 46 69 6C-65 57 61 6C-6B 65 72 20-63 68 65 63   FileWalker chec
▓ 00000040:  6B 0A 50 4B-03 04 14 00-00 00 08 00-00 00 21 5C  k◙PK♥♦¶   ◘   !\
▓ 00000050:  01 DA 77 37-18 00 00 00-20 02 00 00-09 00 00 00  ☺┌w7↑    ☻  ○
▓ 00000060:  6C 69 6E 65-73 2E 74 78-74 CB CF 4B-55 C8 C9 04  lines.txt╦╧KU╚╔♦
▓ 00000070:  12 F9 69 0A-25 A9 15 25-5C F9 A3 02-A3 02 08 01  ↕∙i◙%⌐§%\∙ú☻ú☻◘☺
▓                                                                          [x]
▓   ╔═══════════════════════════════ Result ═══════════════════════════════╗
▓   ║ Binary: archive: ZIP                                                 ║
▓   ║ Entropy: 4.366539                                                    ║
▓   ║ Esc closes                                                           ║
▓   ╚══════════════════════════════════════════════════════════════════════╝
▓
▓ 00
▓ 00000100:  00 81 00 00-00 00 00   -           -              ü
▓
▓
▓
▓
↓
▼
 1       2       3       4       5       6       7       8       9      10
```

![F11 asks for consent before the module runs](detect-it-easy-01-consent.png)

*F11 asks for consent before the module runs.*

![DIE's result](detect-it-easy-03-result.png)

*DIE's result.*

![The review after the module returns](detect-it-easy-04-review.png)

*The review after the module returns.*

Screencast of the whole session (23 frames, 15.1 s; pauses are shortened to 1.5 s):

![Screencast](detect-it-easy.gif)

## detect-it-easy-png: passed

A 2 by 2 pixel RGB PNG.

Input `image.png` (73 bytes, SHA-256 `92bb850c13d8940734415c52a9f2b45d2e73ccb6e5a5b8368253068a540ceef8`): a 2 by 2 pixel RGB PNG.
Command: `hiewbie.exe --mode hex image.png`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| png.sg matches the PNG signature (03-result) | `Binary: image: PNG` | `seen` | pass |
| computed here; DIE's sum differs in the sixth decimal (03-result) | `Entropy: 4.541801 ± 0.00001` | `4.541799` | pass |
| the module ends (04-review) | `Detect It Easy: Completed` | `seen` | pass |
| the file stays as it was (image.png) | `92bb850c13d8940734415c52a9f2b45d2e73ccb6e5a5b8368253068a540ceef8` | `92bb850c13d8940734415c52a9f2b45d2e73ccb6e5a5b8368253068a540ceef8` | pass |

Screen `03-result`:

```text
▲    image.png        ↓FRO --------                  00000000│hiewbie 0.1.0
↑ 00000000:  89 50 4E 47-0D 0A 1A 0A-00 00 00 0D-49 48 44 52  ëPNG♪◙→◙   ♪IHDR
▓ 00000010:  00 00 00 02-00 00 00 02-08 02 00 00-00 FD D4 9A     ☻   ☻◘☻   ²╘Ü
▓ 00000020:  73 00 00 00-10 49 44 41-54 78 DA 63-50 70 68 00  s   ►IDATx┌cPph
▓ 00000030:  22 06 08 05-00 17 0E 03-81 49 B6 DA-8E 00 00 00  "♠◘♣ ↨♫♥üI╢┌Ä
▓ 00000040:  00 49 45 4E-44 AE 42 60-82         -              IEND«B`é
▓
▓
▓
▓                                                                          [x]
▓   ╔═══════════════════════════════ Result ═══════════════════════════════╗
▓   ║ Binary: image: PNG                                                   ║
▓   ║ Entropy: 4.541799                                                    ║
▓   ║ Esc closes                                                           ║
▓   ╚══════════════════════════════════════════════════════════════════════╝
▓
▓
▓
▓
▓
▓
▓
↓
▼
 1       2       3       4       5       6       7       8       9      10
```

![DIE on image.png](detect-it-easy-png-03-result.png)

*DIE on image.png.*

## detect-it-easy-text: passed

16 lines of ASCII text.

Input `text.txt` (448 bytes, SHA-256 `a31f9b5eb6a9c962c7a82967fdb0b8a0c9a98c0cbd345756931e81d1a786711a`): 16 lines of ASCII text.
Command: `hiewbie.exe --mode hex text.txt`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the file is ASCII text (03-result) | `Binary: format: plain text` | `seen` | pass |
| computed here; DIE's sum differs in the sixth decimal (03-result) | `Entropy: 3.828083 ± 0.00001` | `3.828084` | pass |
| the module ends (04-review) | `Detect It Easy: Completed` | `seen` | pass |
| the file stays as it was (text.txt) | `a31f9b5eb6a9c962c7a82967fdb0b8a0c9a98c0cbd345756931e81d1a786711a` | `a31f9b5eb6a9c962c7a82967fdb0b8a0c9a98c0cbd345756931e81d1a786711a` | pass |

Screen `03-result`:

```text
▲    text.txt         ↓FRO --------                  00000000│hiewbie 0.1.0
↑ 00000000:  68 69 65 77-62 69 65 20-70 6C 61 69-6E 20 74 65  hiewbie plain te
▓ 00000010:  78 74 20 66-69 78 74 75-72 65 0D 0A-68 69 65 77  xt fixture♪◙hiew
▓ 00000020:  62 69 65 20-70 6C 61 69-6E 20 74 65-78 74 20 66  bie plain text f
▓ 00000030:  69 78 74 75-72 65 0D 0A-68 69 65 77-62 69 65 20  ixture♪◙hiewbie
▓ 00000040:  70 6C 61 69-6E 20 74 65-78 74 20 66-69 78 74 75  plain text fixtu
▓ 00000050:  72 65 0D 0A-68 69 65 77-62 69 65 20-70 6C 61 69  re♪◙hiewbie plai
▓ 00000060:  6E 20 74 65-78 74 20 66-69 78 74 75-72 65 0D 0A  n text fixture♪◙
▓ 00000070:  68 69 65 77-62 69 65 20-70 6C 61 69-6E 20 74 65  hiewbie plain te
▓                                                                          [x]
▓   ╔═══════════════════════════════ Result ═══════════════════════════════╗
▓   ║ Binary: format: plain text                                           ║
▓   ║ Entropy: 3.828084                                                    ║
▓   ║ Esc closes                                                           ║
▓   ╚══════════════════════════════════════════════════════════════════════╝
▓
▓ 00
▓ 00000100:  62 69 65 20-70 6C 61 69-6E 20 74 65-78 74 20 66  bie plain text f
▓ 00000110:  69 78 74 75-72 65 0D 0A-68 69 65 77-62 69 65 20  ixture♪◙hiewbie
▓ 00000120:  70 6C 61 69-6E 20 74 65-78 74 20 66-69 78 74 75  plain text fixtu
░ 00000130:  72 65 0D 0A-68 69 65 77-62 69 65 20-70 6C 61 69  re♪◙hiewbie plai
░ 00000140:  6E 20 74 65-78 74 20 66-69 78 74 75-72 65 0D 0A  n text fixture♪◙
↓ 00000150:  68 69 65 77-62 69 65 20-70 6C 61 69-6E 20 74 65  hiewbie plain te
▼ 00000160:  78 74 20 66-69 78 74 75-72 65 0D 0A-68 69 65 77  xt fixture♪◙hiew
 1       2       3       4       5       6       7       8       9      10
```

![DIE on text.txt](detect-it-easy-text-03-result.png)

*DIE on text.txt.*

## detect-it-easy-pe: passed

Hem_windows_reference.pe_input(): a PE32 console program with two imports and relocations.

Input `pe.exe` (3584 bytes, SHA-256 `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829`): hem_windows_reference.pe_input(): a PE32 console program with two imports and relocations.
Command: `hiewbie.exe --mode hex pe.exe`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| DIE reads the file as PE (03-result) | `PE: ` | `seen` | pass |
| computed here; DIE's sum differs in the sixth decimal (03-result) | `Entropy: 1.611370 ± 0.00001` | `1.611370` | pass |
| the module ends (04-review) | `Detect It Easy: Completed` | `seen` | pass |
| the file stays as it was (pe.exe) | `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829` | `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829` | pass |

Screen `03-result`:

```text
▲    pe.exe           ↓FRO --------              PE .00400000│hiewbie 0.1.0
↑.00400000:  4D 5A 90 00-03 00 00 00-04 00 00 00-FF FF 00 00  MZÉ ♥   ♦
░.00400010:  B8 00 00 00-00 00 00 00-40 00 00 00-00 00 00 00  ╕       @
░.00400020:  00 00 00 00-00 00 00 00-00 00 00 00-00 00 00 00
░.00400030:  00 00 00 00-00 00 00 00-00 00 00 00-80 00 00 00              Ç
░.00400040:  0E 1F BA 0E-00 B4 09 CD-21 B8 01 4C-CD 21 68 69  ♫▼║♫ ┤○═!╕☺L═!hi
░.00400050:  65 77 62 69-65 20 74 65-73 74 20 69-6E 70 75 74  ewbie test input
░.00400060:  3A 20 6E 6F-74 20 61 20-44 4F 53 20-70 72 6F 67  : not a DOS prog
░.00400070:  72 61 6D 2E-0D 0A 24 00-00 00 00 00-00 00 00 00  ram.♪◙$
░.                                                                         [x]
░.  ╔═══════════════════════════════ Result ═══════════════════════════════╗
░.  ║ PE: Nothing found                                                    ║
░.  ║ Entropy: 1.611370                                                    ║
░.  ║ Esc closes                                                           ║
░.  ╚══════════════════════════════════════════════════════════════════════╝
░.
░.00
░.00400100:  10 20 00 00-28 00 00 00-00 00 00 00-00 00 00 00  ►   (
░.00400110:  00 00 00 00-00 00 00 00-00 00 00 00-00 00 00 00
░.00400120:  00 40 00 00-20 00 00 00-00 00 00 00-00 00 00 00   @
░.00400130:  00 00 00 00-00 00 00 00-00 00 00 00-00 00 00 00
░.00400140:  00 00 00 00-00 00 00 00-00 00 00 00-00 00 00 00
↓.00400150:  00 00 00 00-00 00 00 00-00 20 00 00-0C 00 00 00              ♀
▼.00400160:  00 00 00 00-00 00 00 00-00 00 00 00-00 00 00 00
 1       2       3       4       5       6       7       8       9      10
```

![DIE on pe.exe](detect-it-easy-pe-03-result.png)

*DIE on pe.exe.*

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
