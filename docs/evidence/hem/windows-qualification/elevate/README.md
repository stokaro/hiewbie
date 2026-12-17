# Elevate 1.03 on a Windows desktop

Issue [#861](https://github.com/stokaro/hiewbie/issues/861). Status: **passed**: 1 of 1 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs Elevate, which asks Windows to start the editor again as administrator with HIEW's /O option for the mode and offset. The desktop's user is a standard user, so Windows asks for an administrator's credentials; the prompt was denied, as the issue requires. Elevate shows no message of its own about the denial and returns; with nothing to review, hiewbie notes "Elevate: completed; the document is unchanged" in the status line, and no other copy of the editor starts.

| | |
| --- | --- |
| Module | `Elevate.hem`, SHA-256 `eae30a071192de53e2499ac6a1b9b94127a9d53dbce9e9560383a726243bbfda` |
| Archive | [Elevate103.zip](https://www.hiew.ru/files/Elevate103.zip), SHA-256 `a5938a827bef5993a99de0cfae51854449872a689730eee6d4980c15aa6b5554` |
| Companion | `Hem/Elevate.ini`, SHA-256 `6284a8ef2af11ccd8d95221e0668e28f9104a900f1a2648d0e8e0e49e54c6d6c` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

An earlier run on the same desktop, at 13:41 on 2026-12-17, was not denied: an administrator's credentials were entered in both prompts. Windows then started two copies of `hiewbie.exe` from the scenario folder with administrator rights (the standard user could read neither their path nor their command line), Elevate returned and hiewbie reported "Elevate: completed; the document is unchanged". The copies were closed by hand. That run is not the qualified scenario; the scenario below denies both prompts, as the issue requires.

## elevate: passed

Elevate asks Windows to start hiewbie as administrator; the UAC prompt is denied, twice.

Input `data.bin` (256 bytes, SHA-256 `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880`): bytes 00 to FF.
Command: `hiewbie.exe --mode hex data.bin`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in hiewbie's consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| Windows shows its UAC prompt when the module asks for runas (driver log) | `count consent: 1` | `in the log` | pass |
| Elevate returns after the denied prompt without a message of its own (04-review) | `Elevate: completed; the document is unchanged` | `seen` | pass |
| no elevated copy of the editor started (driver log) | `count hiewbie: 1` | `in the log` | pass |
| the review and the catalog close (04-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| a second run in the same session asks and ends the same way (06-review) | `Elevate: completed; the document is unchanged` | `seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| the module leaves the file as it was (data.bin) | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | pass |

![F11 asks for consent before the module runs](elevate-01-consent.png)

*F11 asks for consent before the module runs.*

![hiewbie after Windows' prompt was denied](elevate-04-review.png)

*hiewbie after Windows' prompt was denied.*

Screencast of the whole session (15 frames, 16.6 s; pauses are shortened to 1.5 s):

![Screencast](elevate.gif)

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
