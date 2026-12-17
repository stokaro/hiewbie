# PE Sniffer 1.04 on a Windows desktop

Issue [#845](https://github.com/stokaro/hiewbie/issues/845). Status: **passed**: 4 of 4 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs PE Sniffer on the open PE. It reads its 638 signatures from Signs.txt, calls PESniffer.dll and shows a window with the verdict, the number of matches and the signature count. Escape returns to the review. The catalog cuts long outcome notes at 58 characters; [#876](https://github.com/stokaro/hiewbie/issues/876) tracks that.

| | |
| --- | --- |
| Module | `PESniffer.hem`, SHA-256 `c1658fdbbd320e2591b8518064d080cc321d63512a125b0c1ac809b9a3fbe49f` |
| Archive | [PESniffer102.zip](https://www.hiew.ru/files/PESniffer102.zip), SHA-256 `149551cdcd9c75e789c68cc16baaeb50603faa2bd8c687bce4d25bc33b8e189c` |
| Companion | `PESniffer.dll`, SHA-256 `00521d480a1b0c4a06b7cca4b33307d6337c2ab56b7c784d7cfd2fbe712bb840` |
| Companion | `Signs.txt`, SHA-256 `a82d738687bb1d229c1411910b2cbeecafd7dde7d0f89c60c4fc71616a76ffda` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## pe-sniffer-vb: passed

A generated PE whose entry point holds the bytes of one signature.

Input `sniff-vb.exe` (3584 bytes, SHA-256 `7919c1e596c888b2227d2f2e1a0a4789e8e595ee3f15faba2b26ad9a2b89f0a6`): pe.exe with the bytes of the PE Sniffer signature "Microsoft Visual Basic v5.0 - v6.0" at its entry point, 00 for each wildcard.
Command: `hiewbie.exe --mode decode sniff-vb.exe`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the review shows the module's end (04-review) | `PE Sniffer: Completed` | `seen` | pass |
| closing the review returns to the catalog, which notes the outcome (05-catalog) | `PE Sniffer: the document is unchanged` | `seen` | pass |
| Escape closes the catalog (05-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| keys move the cursor after the module (08-down) | `` | `seen` | pass |
| the module leaves the file as it was (sniff-vb.exe) | `7919c1e596c888b2227d2f2e1a0a4789e8e595ee3f15faba2b26ad9a2b89f0a6` | `7919c1e596c888b2227d2f2e1a0a4789e8e595ee3f15faba2b26ad9a2b89f0a6` | pass |
| PE Sniffer reads all 638 signatures of Signs.txt (03-result) | `Total signatures in database: 638` | `seen` | pass |
| the verdict is a signature whose bytes stand at the entry point (03-result) | `Microsoft Visual Basic v5.0 - v6.0` | `Microsoft Visual Basic v5.0 - v6.0` | pass |
| PE Sniffer reads all 638 signatures of Signs.txt (06-again) | `Total signatures in database: 638` | `seen` | pass |
| the verdict is a signature whose bytes stand at the entry point (06-again) | `Microsoft Visual Basic v5.0 - v6.0` | `Microsoft Visual Basic v5.0 - v6.0` | pass |

Screen `03-result`:

```text
▲    sniff-vb.exe     ↓FRO --------          a32 PE .00400000│hiewbie 0.1.0
↑.00400000: 4D                             dec          ebp
░.00400001: 5A                             pop          edx
░.00400002: 90                             nop
░.00400003: 0003                           add          [ebx],al
░.00400005: 0000                           add          [eax],al
░.00400007: 000400                         add          [eax][eax],al
░.                                                                         [x]
░.  ╔═════════════════════════════ PE Sniffer ═════════════════════════════╗
░.  ║ C:\probe\run\pe-sniffer-vb\sniff-vb.exe                              ║
░.  ║                                                                      ║
░.  ║ Microsoft Visual Basic v5.0 - v6.0                                   ║
░.  ║                                                                      ║
░.  ║ Matches found: 7                                                     ║
░.  ║ Total signatures in database: 638                                    ║
░.  ║ F1 About  F2 Copy  F5 Reload  F6 DB  Shift+F10 Exit  Esc closes      ║
░.  ╚══════════════════════════════════════════════════════════════════════╝
░.
░.00
░.00400026: 0000                           add          [eax],al
░.00400028: 0000                           add          [eax],al
░.0040002A: 0000                           add          [eax],al
↓.0040002C: 0000                           add          [eax],al
▼.0040002E: 0000                           add          [eax],al
 1About  2Copy   3       4       5Reload 6DB     7       8       9      10
```

![F11 asks for consent before the module runs](pe-sniffer-vb-01-consent.png)

*F11 asks for consent before the module runs.*

![PE Sniffer's window with its verdict](pe-sniffer-vb-03-result.png)

*PE Sniffer's window with its verdict.*

![The review after the module returns](pe-sniffer-vb-04-review.png)

*The review after the module returns.*

Screencast of the whole session (20 frames, 10.9 s; pauses are shortened to 1.5 s):

![Screencast](pe-sniffer-vb.gif)

## pe-sniffer-msvc-dll: passed

A generated PE whose entry point matches four signatures.

Input `sniff-msvc-dll.exe` (3584 bytes, SHA-256 `518b5c5dc96c91adb351145ef31f6cd8a4a5de00d5f420473fbf2b424518494c`): pe.exe with the bytes of the PE Sniffer signature "Microsoft Visual C++ 6.0 DLL" at its entry point, 00 for each wildcard.
Command: `hiewbie.exe --mode decode sniff-msvc-dll.exe`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the review shows the module's end (04-review) | `PE Sniffer: Completed` | `seen` | pass |
| closing the review returns to the catalog, which notes the outcome (05-catalog) | `PE Sniffer: the document is unchanged` | `seen` | pass |
| Escape closes the catalog (05-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| keys move the cursor after the module (08-down) | `` | `seen` | pass |
| the module leaves the file as it was (sniff-msvc-dll.exe) | `518b5c5dc96c91adb351145ef31f6cd8a4a5de00d5f420473fbf2b424518494c` | `518b5c5dc96c91adb351145ef31f6cd8a4a5de00d5f420473fbf2b424518494c` | pass |
| PE Sniffer reads all 638 signatures of Signs.txt (03-result) | `Total signatures in database: 638` | `seen` | pass |
| the verdict is a signature whose bytes stand at the entry point (03-result) | `Microsoft Visual C++ vx.x\|Microsoft Visual C++ v6.0 DLL\|Microsoft Visual C++ 6.0 DLL\|Microsoft Visual C++ 6.0 DLL (Debug)` | `Microsoft Visual C++ 6.0 DLL` | pass |
| PE Sniffer reads all 638 signatures of Signs.txt (06-again) | `Total signatures in database: 638` | `seen` | pass |
| the verdict is a signature whose bytes stand at the entry point (06-again) | `Microsoft Visual C++ vx.x\|Microsoft Visual C++ v6.0 DLL\|Microsoft Visual C++ 6.0 DLL\|Microsoft Visual C++ 6.0 DLL (Debug)` | `Microsoft Visual C++ 6.0 DLL` | pass |

Screen `03-result`:

```text
▲    sniff-msvc-dll.ex↓FRO --------          a32 PE .00400000│hiewbie 0.1.0
↑.00400000: 4D                             dec          ebp
░.00400001: 5A                             pop          edx
░.00400002: 90                             nop
░.00400003: 0003                           add          [ebx],al
░.00400005: 0000                           add          [eax],al
░.00400007: 000400                         add          [eax][eax],al
░.                                                                         [x]
░.  ╔═════════════════════════════ PE Sniffer ═════════════════════════════╗
░.  ║ C:\probe\run\pe-sniffer-msvc-dll\sniff-msvc-dll.exe                  ║
░.  ║                                                                      ║
░.  ║ Microsoft Visual C++ 6.0 DLL                                         ║
░.  ║                                                                      ║
░.  ║ Matches found: 63                                                    ║
░.  ║ Total signatures in database: 638                                    ║
░.  ║ F1 About  F2 Copy  F5 Reload  F6 DB  Shift+F10 Exit  Esc closes      ║
░.  ╚══════════════════════════════════════════════════════════════════════╝
░.
░.00
░.00400026: 0000                           add          [eax],al
░.00400028: 0000                           add          [eax],al
░.0040002A: 0000                           add          [eax],al
↓.0040002C: 0000                           add          [eax],al
▼.0040002E: 0000                           add          [eax],al
 1About  2Copy   3       4       5Reload 6DB     7       8       9      10
```

![PE Sniffer's window with its verdict](pe-sniffer-msvc-dll-03-result.png)

*PE Sniffer's window with its verdict.*

## pe-sniffer-unknown: passed

The generated PE input, whose entry point matches no signature.

Input `pe.exe` (3584 bytes, SHA-256 `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829`): hem_windows_reference.pe_input(): a PE32 console program with two imports and relocations.
Command: `hiewbie.exe --mode decode pe.exe`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the review shows the module's end (04-review) | `PE Sniffer: Completed` | `seen` | pass |
| closing the review returns to the catalog, which notes the outcome (05-catalog) | `PE Sniffer: the document is unchanged` | `seen` | pass |
| Escape closes the catalog (05-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| keys move the cursor after the module (08-down) | `` | `seen` | pass |
| the module leaves the file as it was (pe.exe) | `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829` | `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829` | pass |
| PE Sniffer reads all 638 signatures of Signs.txt (03-result) | `Total signatures in database: 638` | `seen` | pass |
| no signature matches at the entry point (03-result) | `Unknown` | `seen` | pass |
| no signature matches anywhere (03-result) | `Matches found: 0` | `seen` | pass |
| PE Sniffer reads all 638 signatures of Signs.txt (06-again) | `Total signatures in database: 638` | `seen` | pass |
| no signature matches at the entry point (06-again) | `Unknown` | `seen` | pass |
| no signature matches anywhere (06-again) | `Matches found: 0` | `seen` | pass |

Screen `03-result`:

```text
▲    pe.exe           ↓FRO --------          a32 PE .00400000│hiewbie 0.1.0
↑.00400000: 4D                             dec          ebp
░.00400001: 5A                             pop          edx
░.00400002: 90                             nop
░.00400003: 0003                           add          [ebx],al
░.00400005: 0000                           add          [eax],al
░.00400007: 000400                         add          [eax][eax],al
░.                                                                         [x]
░.  ╔═════════════════════════════ PE Sniffer ═════════════════════════════╗
░.  ║ C:\probe\run\pe-sniffer-unknown\pe.exe                               ║
░.  ║                                                                      ║
░.  ║ Unknown                                                              ║
░.  ║                                                                      ║
░.  ║ Matches found: 0                                                     ║
░.  ║ Total signatures in database: 638                                    ║
░.  ║ F1 About  F2 Copy  F5 Reload  F6 DB  Shift+F10 Exit  Esc closes      ║
░.  ╚══════════════════════════════════════════════════════════════════════╝
░.
░.00
░.00400026: 0000                           add          [eax],al
░.00400028: 0000                           add          [eax],al
░.0040002A: 0000                           add          [eax],al
↓.0040002C: 0000                           add          [eax],al
▼.0040002E: 0000                           add          [eax],al
 1About  2Copy   3       4       5Reload 6DB     7       8       9      10
```

![PE Sniffer's window with its verdict](pe-sniffer-unknown-03-result.png)

*PE Sniffer's window with its verdict.*

## pe-sniffer-not-pe: passed

A file that is not a PE program.

Input `data.bin` (256 bytes, SHA-256 `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880`): bytes 00 to FF.
Command: `hiewbie.exe --mode decode data.bin`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| the module's file kinds exclude a file that is not PE, so it does not run (03-refused) | `PESniffer.hem: the module does not support this kind of f` | `seen` | pass |
| no helper is left (driver log) | `helpers refused: 0` | `in the log` | pass |
| the file stays as it was (data.bin) | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | pass |

![F11 does not run PE Sniffer on a file that is not PE](pe-sniffer-not-pe-03-refused.png)

*F11 does not run PE Sniffer on a file that is not PE.*

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
