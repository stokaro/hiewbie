# TempLuator 1.03 (with SciView 1.02 and HiewLua 1.02) on a Windows desktop

Issue [#858](https://github.com/stokaro/hiewbie/issues/858). Status: **passed**: 1 of 1 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs TempLuator on a ZIP. After consent to its two peers it lists its templates; the ZIP template parses the file and SciView shows the result.

| | |
| --- | --- |
| Module | `TempLuator.hem`, SHA-256 `ec5f149ba98ccc6fa020695cc9a61fc4e822041ce9a1f1490f81525a69ff1e8e` |
| Archive | [TempLuator103.zip](https://www.hiew.ru/files/TempLuator103.zip), SHA-256 `c05219045023b63bb0a63ae41c8da83322b9f4f709a6185379eff833f9db20f1` |
| Peer | `SciView.hem` from SciView102.zip, SHA-256 `ddf33745ecae73e7b1c4ceb0db2421b44e84cea3bb2e3f4c97536d59c1285d1d` |
| Peer | `HiewLua.hem` from HiewLua102.zip, SHA-256 `a9b738737c8a6a57ffe89718a0c4fcc92cbd0acb1e8f380e77a4241fa892a4f6` |
| Companion | `HiewLua.dll`, SHA-256 `5b059fdad2a820239fbdadbd94e6dde9e166587a4c8be634bf9df43b8f50001c` |
| Companion | `LuaScripts/CalcLuatorInit.lua`, SHA-256 `1aebf83e52167418df9b070d4cc20a588019fae1e1122b45a1a89106595fd560` |
| Folder | `LuaScripts/TempLuator` from `LuaScripts/TempLuator/` of TempLuator103.zip |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## templuator: passed

The ZIP template on a generated ZIP, through SciView and HiewLua.

Input `files.zip` (263 bytes, SHA-256 `074665aca251e71fba267e6e5861d806ed97bdc4ba4d0bd5495d9dedd0148fed`): hem_windows_reference.zip_input(): a ZIP with a stored and a deflated file.
Command: `hiewbie.exe --mode hex files.zip`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the review shows how the module ended (04-review) | `Programmable Template Viewer: Completed` | `seen` | pass |
| closing the review returns to the catalog, which notes the outcome (05-catalog) | `Programmable Template Viewer: the document is unchanged` | `seen` | pass |
| Escape closes the catalog (05-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (files.zip) | `074665aca251e71fba267e6e5861d806ed97bdc4ba4d0bd5495d9dedd0148fed` | `074665aca251e71fba267e6e5861d806ed97bdc4ba4d0bd5495d9dedd0148fed` | pass |
| TempLuator lists its templates (03-templates.txt) | `Select Template` | `seen` | pass |
| the ZIP template names the first file (03-result.txt) | `hiewbie.txt` | `seen` | pass |
| the ZIP template names the second file (03-result.txt) | `lines.txt` | `seen` | pass |

![F11 asks for consent before the module runs](templuator-01-consent.png)

*F11 asks for consent before the module runs.*

![The templates](templuator-03-select.png)

*The templates.*

![The ZIP template](templuator-03-result.png)

*The ZIP template.*

![The review after the module returns](templuator-04-review.png)

*The review after the module returns.*

Screencast of the whole session (26 frames, 14.5 s; pauses are shortened to 1.5 s):

![Screencast](templuator.gif)

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
