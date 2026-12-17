# PInvoker 1.00 on a Windows desktop

Issue [#574](https://github.com/stokaro/hiewbie/issues/574). Status: **passed**: 1 of 1 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs PInvoker on a .NET program. It warns that it will load the program for reflection; Yes opens its viewer with the program's P/Invoke entries, No ends it.

| | |
| --- | --- |
| Module | `PInvoker.hem`, SHA-256 `b4d9a70d634187f6b4a2d4caba2ef45080c3c576201182ffd33d729c7284d38d` |
| Archive | [PInvoker100.zip](https://www.hiew.ru/files/PInvoker100.zip), SHA-256 `8be8e96ed36aef127a4627a27b4f21a88e91e65aa1b81ef450c996b1c7200e00` |
| Companion | `PInvokerViewer.dll`, SHA-256 `dad67f69d3a655d550b1cb10e9e37257fa4680d8a1e326ed8ec84c19aa273bfc` |
| Companion | `PInvokerViewer.cfg`, SHA-256 `6d0559859c89179479696ab0adae6eec94068bd027ecd6dd952f4839a187be4c` |
| Runtime | `Hem/MSVCR100.dll` from [vcredist_x86.exe](https://download.microsoft.com/download/C/6/D/C6D0FD4E-9E53-4897-9B91-836EBA2AACD3/vcredist_x86.exe) (`F_CENTRAL_msvcr100_x86`), SHA-256 `60c06e0fa4449314da3a0a87c1a9d9577df99226f943637e06f61188e5862efa` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## pinvoke-viewer: passed

A .NET program with four P/Invoke declarations; a second run declines the warning.

Input `pinvoke.exe` (compiled on the desktop from `pinvoke.cs`, SHA-256 `f7f1c6759871c059e9ffb1cd97a19b2308c55e06340393947a13a0ef59924b39`): an x86 .NET program that the run compiles from pinvoke.cs with four P/Invoke declarations.
Command: `hiewbie.exe --mode hex pinvoke.exe`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the module ends without results, and the status line says so (04-review) | `PInvoke Viewer: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (04-review) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (pinvoke.exe) | `f7f1c6759871c059e9ffb1cd97a19b2308c55e06340393947a13a0ef59924b39` | `f7f1c6759871c059e9ffb1cd97a19b2308c55e06340393947a13a0ef59924b39` | pass |
| a second run in the same session ends without results (06-review) | `PInvoke Viewer: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (06-review) | `Extensions` | `not seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| pinvoke.cs declares this entry (03-result.txt) | `GetTickCount` | `seen` | pass |
| pinvoke.cs declares this entry (03-result.txt) | `GetModuleHandleW` | `seen` | pass |
| pinvoke.cs declares this entry (03-result.txt) | `MessageBoxW` | `seen` | pass |
| pinvoke.cs declares this entry (03-result.txt) | `probe_entry` | `seen` | pass |
| pinvoke.cs names this library (03-result.txt) | `kernel32.dll` | `seen` | pass |
| pinvoke.cs names this library (03-result.txt) | `user32.dll` | `seen` | pass |
| pinvoke.cs names this library (03-result.txt) | `hiewbie_probe.dll` | `seen` | pass |

![F11 asks for consent before the module runs](pinvoke-viewer-01-consent.png)

*F11 asks for consent before the module runs.*

![PInvoker's warning](pinvoke-viewer-03-warning.png)

*PInvoker's warning.*

![The P/Invoke entries](pinvoke-viewer-03-result.png)

*The P/Invoke entries.*

![The editor after the module returns, with the outcome in the status line](pinvoke-viewer-04-review.png)

*The editor after the module returns, with the outcome in the status line.*

Screencast of the whole session (21 frames, 14.3 s; pauses are shortened to 1.5 s):

![Screencast](pinvoke-viewer.gif)

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
