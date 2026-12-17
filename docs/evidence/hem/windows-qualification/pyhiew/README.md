# pyhiew 0.30 (Python Hiew 0.01) and 0.5.1 (Python Hiew 0.05) on a Windows desktop

Issue [#860](https://github.com/stokaro/hiewbie/issues/860). Status: **passed**: 3 of 3 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs pyhiew. Python starts in the helper and pyhiew's script browser lists the scripts of its folder; Enter runs one. Each run has pyhiew's own runtime files (hiew.py, init.py and scriptbrowser.py) and one script written for the qualification; none of pyhiew's sample scripts run. Python 2 comes from its MSI through an administrative install (`msiexec /a`) with `PYTHONHOME` set to it, Python 3 from the embeddable package next to `hiewbie.exe`. `PYTHONDONTWRITEBYTECODE` is set so that Python's bytecode cache stays out of the list of written files.

| | |
| --- | --- |
| Module | `pyhiew.hem`, SHA-256 `92e94fbc920f5f6e8b5405751bca8ea2fcd2fdb8c6291d96d66192e2afd1ec0d` |
| Archive | [pyhiew030.zip](https://www.hiew.ru/files/pyhiew030.zip), SHA-256 `39eac30142872470e3601498caf9f7ef78b6cccf00f36e4b594afbaf99ed7686` |
| Python | python-2.7.18.msi |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## pyhiew-python27: passed

pyhiew with python-2.7.18.msi: the script browser runs a script written for the qualification.

Input `data.bin` (256 bytes, SHA-256 `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880`): bytes 00 to FF.
Command: `hiewbie.exe --mode hex data.bin`.

Next to it: `PyHiew/hiewbie_probe.py` (a PyHiew script written for the qualification, SHA-256 `cccfa0f8aa1453d7b23ded2f12898749412030807956609784d67045e09328db`).

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the module ends without results, and the status line says so (04-review) | `Python Hiew: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (04-review) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (data.bin) | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | pass |
| a second run in the same session ends without results (06-review) | `Python Hiew: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (06-review) | `Extensions` | `not seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| the script browser lists the one script of the run (03-browser) | `hiewbie_probe` | `seen` | pass |
| bytes 20 to 2F of data.bin and their sum, computed here (03-result) | `20 21 22 23 24 25 26 27 28 29 2A 2B 2C 2D 2E 2F sum 632` | `seen` | pass |
| the script's ReturnOffset(0x40) moved the cursor (04-review) | `00000040` | `▲    data.bin         ↓FRO --------                  00000040│hiewbie 0.1.0` | pass |
| a second run shows the browser again (06-again) | `hiewbie_probe` | `seen` | pass |
| Escape in the browser runs nothing (06-review) | `00000040` | `▲    data.bin         ↓FRO --------                  00000040│hiewbie 0.1.0` | pass |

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
▓ 000000                                                            [x]ÖÜ¢£¥₧ƒ
▓ 000000  ╔═════════════════════ hiewbie probe ═════════════════════╗    ½¼¡«»
▓ 000000  ║ 20 21 22 23 24 25 26 27 28 29 2A 2B 2C 2D 2E 2F sum 632 ║    ╗╝╜╛┐
▓ 000000  ╚═════════════════════════════════════════════════════════╝    ╦╠═╬╧
▓ 000000                                                                 █▄▌▐▀
▓ 000000E0                                                               δ∞φε∩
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

![F11 asks for consent before the module runs](pyhiew-python27-01-consent.png)

*F11 asks for consent before the module runs.*

![pyhiew's script browser](pyhiew-python27-03-browser.png)

*pyhiew's script browser.*

![The script's message](pyhiew-python27-03-result.png)

*The script's message.*

![The editor after the module returns, with the outcome in the status line](pyhiew-python27-04-review.png)

*The editor after the module returns, with the outcome in the status line.*

Screencast of the whole session (16 frames, 10.0 s; pauses are shortened to 1.5 s):

![Screencast](pyhiew-python27.gif)

## pyhiew-python25: passed

pyhiew with python-2.5.4.msi: the script browser runs a script written for the qualification.

Input `data.bin` (256 bytes, SHA-256 `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880`): bytes 00 to FF.
Command: `hiewbie.exe --mode hex data.bin`.

Next to it: `PyHiew/hiewbie_probe.py` (a PyHiew script written for the qualification, SHA-256 `cccfa0f8aa1453d7b23ded2f12898749412030807956609784d67045e09328db`).

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the module ends without results, and the status line says so (04-review) | `Python Hiew: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (04-review) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (data.bin) | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | pass |
| a second run in the same session ends without results (06-review) | `Python Hiew: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (06-review) | `Extensions` | `not seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| the script browser lists the one script of the run (03-browser) | `hiewbie_probe` | `seen` | pass |
| bytes 20 to 2F of data.bin and their sum, computed here (03-result) | `20 21 22 23 24 25 26 27 28 29 2A 2B 2C 2D 2E 2F sum 632` | `seen` | pass |
| the script's ReturnOffset(0x40) moved the cursor (04-review) | `00000040` | `▲    data.bin         ↓FRO --------                  00000040│hiewbie 0.1.0` | pass |
| a second run shows the browser again (06-again) | `hiewbie_probe` | `seen` | pass |
| Escape in the browser runs nothing (06-review) | `00000040` | `▲    data.bin         ↓FRO --------                  00000040│hiewbie 0.1.0` | pass |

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
▓ 000000                                                            [x]ÖÜ¢£¥₧ƒ
▓ 000000  ╔═════════════════════ hiewbie probe ═════════════════════╗    ½¼¡«»
▓ 000000  ║ 20 21 22 23 24 25 26 27 28 29 2A 2B 2C 2D 2E 2F sum 632 ║    ╗╝╜╛┐
▓ 000000  ╚═════════════════════════════════════════════════════════╝    ╦╠═╬╧
▓ 000000                                                                 █▄▌▐▀
▓ 000000E0                                                               δ∞φε∩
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

![F11 asks for consent before the module runs](pyhiew-python25-01-consent.png)

*F11 asks for consent before the module runs.*

![pyhiew's script browser](pyhiew-python25-03-browser.png)

*pyhiew's script browser.*

![The script's message](pyhiew-python25-03-result.png)

*The script's message.*

![The editor after the module returns, with the outcome in the status line](pyhiew-python25-04-review.png)

*The editor after the module returns, with the outcome in the status line.*

## pyhiew-python3: passed

pyhiew with python-3.15.3-embed-win32.zip: the script browser runs a script written for the qualification.

Input `data.bin` (256 bytes, SHA-256 `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880`): bytes 00 to FF.
Command: `hiewbie.exe --mode hex data.bin`.

Next to it: `pyhiew/hiewbie_probe.py` (a PyHiew script written for the qualification, SHA-256 `cccfa0f8aa1453d7b23ded2f12898749412030807956609784d67045e09328db`).

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the module ends without results, and the status line says so (04-review) | `Python Hiew: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (04-review) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (data.bin) | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | pass |
| a second run in the same session ends without results (06-review) | `Python Hiew: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (06-review) | `Extensions` | `not seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| the script browser lists the one script of the run (03-browser) | `hiewbie_probe` | `seen` | pass |
| bytes 20 to 2F of data.bin and their sum, computed here (03-result) | `20 21 22 23 24 25 26 27 28 29 2A 2B 2C 2D 2E 2F sum 632` | `seen` | pass |
| the script's ReturnOffset(0x40) moved the cursor (04-review) | `00000040` | `▲    data.bin         ↓FRO --------                  00000040│hiewbie 0.1.0` | pass |
| a second run shows the browser again (06-again) | `hiewbie_probe` | `seen` | pass |
| Escape in the browser runs nothing (06-review) | `00000040` | `▲    data.bin         ↓FRO --------                  00000040│hiewbie 0.1.0` | pass |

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
▓ 000000                                                            [x]ÖÜ¢£¥₧ƒ
▓ 000000  ╔═════════════════════ hiewbie probe ═════════════════════╗    ½¼¡«»
▓ 000000  ║ 20 21 22 23 24 25 26 27 28 29 2A 2B 2C 2D 2E 2F sum 632 ║    ╗╝╜╛┐
▓ 000000  ╚═════════════════════════════════════════════════════════╝    ╦╠═╬╧
▓ 000000                                                                 █▄▌▐▀
▓ 000000E0                                                               δ∞φε∩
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

![F11 asks for consent before the module runs](pyhiew-python3-01-consent.png)

*F11 asks for consent before the module runs.*

![pyhiew's script browser](pyhiew-python3-03-browser.png)

*pyhiew's script browser.*

![The script's message](pyhiew-python3-03-result.png)

*The script's message.*

![The editor after the module returns, with the outcome in the status line](pyhiew-python3-04-review.png)

*The editor after the module returns, with the outcome in the status line.*

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
