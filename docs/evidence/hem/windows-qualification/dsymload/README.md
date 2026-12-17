# DSymLoad 1.05 on a Windows desktop

Issue [#851](https://github.com/stokaro/hiewbie/issues/851). Status: **passed**: 2 of 2 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs DSymLoad on a program built with clang and lld-link. Its options window comes first; F12 loads the symbols of the PDB next to the program through Windows' dbghelp.dll. The names show in the code at once; F4 in the review keeps them.

| | |
| --- | --- |
| Module | `DSymLoad.hem`, SHA-256 `e1291839697386548f55a601321b574311a0f7d2267a09a27985fd5c137fb338` |
| Archive | [DSymLoad0105.zip](https://www.hiew.ru/files/DSymLoad0105.zip), SHA-256 `45f99e1521a9def14b0a7afb965f8ba2563a279479d17215a812d3fd77447cc3` |
| Companion | `Hem/DSymLoad.ini`, SHA-256 `c8f4811af544c1f9cf6f0364da396f3274b6e698a70b84b1d8a1db0acd65cfcd` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## dsymload: passed

A program built with clang and lld-link and its PDB; F4 keeps the names.

Input `symbols.exe` (3072 bytes, SHA-256 `6b4ea8149f889d6953b301436239bed366a94f57a8e26398b7ff56a304a58995`): a small i686 program built with clang and lld-link from the source in symbols.json.
Command: `hiewbie.exe --mode decode --offset 0x400 symbols.exe`.

Next to it: `symbols.pdb` (the PDB of symbols.exe, SHA-256 `070859bcf945cb4f6c7152cc9c1f5426c02d862fd5c573b8b2d03b5cbdf34927`).

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the review shows how the module ended (04-review) | `Load debug symbols as HEIW local names: Completed` | `seen` | pass |
| closing the review returns to the catalog, which notes the outcome (05-catalog) | `Load debug symbols as HEIW local names: its results kept` | `seen` | pass |
| Escape closes the catalog (05-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (symbols.exe) | `6b4ea8149f889d6953b301436239bed366a94f57a8e26398b7ff56a304a58995` | `6b4ea8149f889d6953b301436239bed366a94f57a8e26398b7ff56a304a58995` | pass |
| a second run in the same session ends without results (06-review) | `Load debug symbols as HEIW local names: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (06-review) | `Extensions` | `not seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| the PDB has these symbols up to 160 bytes long (04-review) | `6 names` | `seen` | pass |
| hiewbie takes names up to 160 bytes; the long function is at this file offset (04-review) | `refused a name at 440` | `seen` | pass |
| the code shows names from the PDB (05-editor) | `hiewbie_label\|hiewbie_counter\|hiewbie_square\|hiewbie_sum\|add_one\|hiewbie_start` | `hiewbie_square` | pass |

![F11 asks for consent before the module runs](dsymload-01-consent.png)

*F11 asks for consent before the module runs.*

![DSymLoad's options](dsymload-03-options.png)

*DSymLoad's options.*

![The names the module gave](dsymload-04-review.png)

*The names the module gave.*

![The review after the module returns](dsymload-04-review.png)

*The review after the module returns.*

Screencast of the whole session (18 frames, 11.2 s; pauses are shortened to 1.5 s):

![Screencast](dsymload.gif)

## dsymload-no-pdb: passed

The same program without its PDB.

Input `symbols.exe` (3072 bytes, SHA-256 `6b4ea8149f889d6953b301436239bed366a94f57a8e26398b7ff56a304a58995`): a small i686 program built with clang and lld-link from the source in symbols.json.
Command: `hiewbie.exe --mode decode --offset 0x400 symbols.exe`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the PDB is missing (03-result) | `Debug symbols are not loaded` | `seen` | pass |
| the file stays as it was (symbols.exe) | `6b4ea8149f889d6953b301436239bed366a94f57a8e26398b7ff56a304a58995` | `6b4ea8149f889d6953b301436239bed366a94f57a8e26398b7ff56a304a58995` | pass |

Screen `03-result`:

```text
▲    symbols.exe      ↓FRO --------          a32 PE .00401000│hiewbie 0.1.0
↑.00401000: 55                             push         ebp
░.00401001: 89E5                           mov          ebp,esp
░.00401003: 8B4508                         mov          eax,[ebp][8]
░.00401006: 8B4508                         mov          eax,[ebp][8]
░.00401009: 0FAF4508                       imul         eax,[ebp][8]
░.0040100D: 5D                             pop          ebp
░.0040100E: C3                             retn ; -^-^-^-^-^-^-^-^-^-^-^-^-^-^-^
░.0040100F: 90                             nop
░.                                                                         [x]
░.  ╔══════════════════════════ DSymLoad: Error ═══════════════════════════╗
░.  ║ Debug symbols are not loaded                                         ║
░.  ║ Esc closes                                                           ║
░.  ╚══════════════════════════════════════════════════════════════════════╝
░.
░.00
░.00401020: E80B000000                     call        .00401030 --↓1
░.00401025: 03450C                         add          eax,[ebp][00C]
░.00401028: 83C404                         add          esp,4
░.0040102B: 5D                             pop          ebp
░.0040102C: C20800                         retn         8 ; -^-^-^-^-^-^-^-^-^-^
░.0040102F: 90                             nop
↓.00401030: 55                            1push         ebp
▼.00401031: 89E5                           mov          ebp,esp
 1       2       3       4       5       6       7       8       9      10
```

![No PDB, no symbols](dsymload-no-pdb-03-result.png)

*No PDB, no symbols.*

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
