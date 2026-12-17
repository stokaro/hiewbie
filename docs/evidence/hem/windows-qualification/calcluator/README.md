# CalcLuator 1.02 (with SciView 1.02 and HiewLua 1.02) on a Windows desktop

Issue [#854](https://github.com/stokaro/hiewbie/issues/854). Status: **passed**: 1 of 1 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs CalcLuator. It asks hiewbie for SciView and HiewLua, which hiewbie loads as peers after consent. SciView opens an editor window; F5 there runs the Lua text through HiewLua.

| | |
| --- | --- |
| Module | `CalcLuator.hem`, SHA-256 `fac60d8d8272d083bc11d4a03e7c0ee5a08c1e4e8170e109107b8579de716008` |
| Archive | [CalcLuator102.zip](https://www.hiew.ru/files/CalcLuator102.zip), SHA-256 `5090fe8217e712c2cfcb78fdd98f2bbbfb345808949a6d868c43e6cb1197008f` |
| Peer | `SciView.hem` from SciView102.zip, SHA-256 `ddf33745ecae73e7b1c4ceb0db2421b44e84cea3bb2e3f4c97536d59c1285d1d` |
| Peer | `HiewLua.hem` from HiewLua102.zip, SHA-256 `a9b738737c8a6a57ffe89718a0c4fcc92cbd0acb1e8f380e77a4241fa892a4f6` |
| Companion | `HiewLua.dll`, SHA-256 `5b059fdad2a820239fbdadbd94e6dde9e166587a4c8be634bf9df43b8f50001c` |
| Companion | `LuaScripts/CalcLuatorInit.lua`, SHA-256 `1aebf83e52167418df9b070d4cc20a588019fae1e1122b45a1a89106595fd560` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## calcluator: passed

A Lua script in SciView through HiewLua: a sum, the file size, the offset and a move.

Input `data.bin` (256 bytes, SHA-256 `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880`): bytes 00 to FF.
Command: `hiewbie.exe --mode hex data.bin`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the review shows how the module ended (04-review) | `Lua Calculator: Completed` | `seen` | pass |
| closing the review returns to the catalog, which notes the outcome (05-catalog) | `Lua Calculator: the document is unchanged` | `seen` | pass |
| Escape closes the catalog (05-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (data.bin) | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | pass |
| CalcLuator asks for SciView, which hiewbie loads only with consent (03-peer) | `Load SciView.hem as a peer?` | `seen` | pass |
| Lua computed 6*7 and read the size and the offset (03-result.txt) | `42	256	0` | `seen` | pass |
| hiew.setoffset(64) moved the cursor (05-editor) | `00000040` | `▲    data.bin         ↓FRO --------                  00000040│hiewbie 0.1.0` | pass |

![F11 asks for consent before the module runs](calcluator-01-consent.png)

*F11 asks for consent before the module runs.*

![Consent to load a peer](calcluator-03-peer.png)

*Consent to load a peer.*

![The script and its output](calcluator-03-result.png)

*The script and its output.*

![The review after the module returns](calcluator-04-review.png)

*The review after the module returns.*

Screencast of the whole session (34 frames, 16.9 s; pauses are shortened to 1.5 s):

![Screencast](calcluator.gif)

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
