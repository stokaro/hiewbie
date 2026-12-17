# HashCalc 1.00 on a Windows desktop

Issue [#852](https://github.com/stokaro/hiewbie/issues/852). Status: **passed**: 1 of 1 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

A block is marked first. F11 runs HashCalc, which asks for the algorithms in a dialog; OK shows the hashes of the block in a second window.

| | |
| --- | --- |
| Module | `HashCalc.hem`, SHA-256 `7ee478f9968713e145c056701e7b9916ce5784a649bae0cfd64ade3e5b367cec` |
| Archive | [HashCalc.zip](https://www.hiew.ru/files/HashCalc.zip), SHA-256 `ef9940d04b8601576502974e71433557209f2dd2a24ff5e817a1ab89d8cc9983` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## hashcalc: passed

Hashes of the block 10 to 1F of bytes 00 to FF; a second run is canceled.

Input `data.bin` (256 bytes, SHA-256 `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880`): bytes 00 to FF.
Command: `hiewbie.exe --mode hex --offset 0x10 data.bin`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the module ends without results, and the status line says so (04-review) | `Hash Calculator: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (04-review) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (data.bin) | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | pass |
| a second run in the same session ends without results (06-review) | `Hash Calculator: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (06-review) | `Extensions` | `not seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| computed here from bytes 10 to 1F (03-result.txt) | `RANGE: [0x10...0x1f]` | `seen` | pass |
| computed here from bytes 10 to 1F (03-result.txt) | `1bf42e241816ba29ff5f307bb1bc1d16` | `seen` | pass |
| computed here from bytes 10 to 1F (03-result.txt) | `ca148d05e875bcb8cce4fd2c2c720bfd2e64753b` | `seen` | pass |
| computed here from bytes 10 to 1F (03-result.txt) | `fc2e2c73072bfa2bda03ff9307472debd3cc8105028a8a9e235e35ba8d2e37f4` | `seen` | pass |
| computed here from bytes 10 to 1F (03-result.txt) | `65fe813e2f85d932e3cfcffa30c5fe7ff267c72368486240e674b8a9aa27d2fbb1dddfdc71e5d0aeb801192e23bdc1bf` | `seen` | pass |
| computed here from bytes 10 to 1F (03-result.txt) | `743ea02a3e4ce5c64fe19855f611fdc5897737c0e6ff65226126edbd97fa0b9f67f4588b85662b8b3ec267eb787442fc04b49e0c7b1fcca0200ed774975472a0` | `seen` | pass |
| computed here from bytes 10 to 1F (03-result.txt) | `CRC32: 42 4a ce 42` | `seen` | pass |
| computed here from bytes 10 to 1F (03-result.txt) | `CRC<T>: 04 f5 33 a6` | `seen` | pass |
| the second run shows the dialog, and Cancel ends it (06-again.txt) | `Select Hash Algorithms` | `seen` | pass |

![F11 asks for consent before the module runs](hashcalc-01-consent.png)

*F11 asks for consent before the module runs.*

![The algorithms](hashcalc-03-select.png)

*The algorithms.*

![The hashes](hashcalc-03-result.png)

*The hashes.*

![The editor after the module returns, with the outcome in the status line](hashcalc-04-review.png)

*The editor after the module returns, with the outcome in the status line.*

Screencast of the whole session (23 frames, 14.6 s; pauses are shortened to 1.5 s):

![Screencast](hashcalc.gif)

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
