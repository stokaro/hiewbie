# LoadMapEx 1.00 on a Windows desktop

Issue [#846](https://github.com/stokaro/hiewbie/issues/846). Status: **passed**: 2 of 2 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs LoadMapEx on pe.exe. It takes pe.map next to the file, asks for the kind of map file and reports that it parsed it. The names show in the code at once; F4 in the review keeps them.

| | |
| --- | --- |
| Module | `LoadMapEx.hem`, SHA-256 `944007c19d896f93427d93b48ce06426096510e05d258bcd0feb02f75bddf036` |
| Archive | [LoadMapEx100.zip](https://www.hiew.ru/files/LoadMapEx100.zip), SHA-256 `5e1a564282bedbfe42b47df838098a34ef249a4cca454dc1531e0203e5e53575` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## loadmapex: passed

A Microsoft linker map of the generated PE; F4 keeps its names; a second run is canceled.

Input `pe.exe` (3584 bytes, SHA-256 `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829`): hem_windows_reference.pe_input(): a PE32 console program with two imports and relocations.
Command: `hiewbie.exe --mode decode --offset 0x400 pe.exe`.

Next to it: `pe.map` (a map file for pe.exe in the layout of the Microsoft linker, with six public symbols, SHA-256 `3c78d757eeec02a268fe71b21ed8b1fffa6c7ddc933d521da6313ce4456a5122`).

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the review shows how the module ended (04-review) | `LoadMapEx 1.00: Completed` | `seen` | pass |
| closing the review returns to the catalog, which notes the outcome (05-catalog) | `LoadMapEx 1.00: its results kept` | `seen` | pass |
| Escape closes the catalog (05-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (pe.exe) | `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829` | `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829` | pass |
| a second run in the same session ends (06-review) | `LoadMapEx 1.00: Completed` | `seen` | pass |
| the catalog notes the second outcome (07-catalog) | `LoadMapEx 1.00: the document is unchanged` | `seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| the module asks for the kind of map file (03-type) | `Visual C/C++ or MASM` | `seen` | pass |
| the six symbols of pe.map and ___ImageBase (04-review) | `7 names` | `seen` | pass |
| F4 keeps the names (04-kept) | `F4 remove` | `seen` | pass |
| the code of pe.exe shows names from the map (05-editor) | `_hiewbie_entry\|_hiewbie_count_down\|_hiewbie_call_loop\|_hiewbie_module_handle\|_hiewbie_loop_count\|_hiewbie_code_pointers\|hiewbie_entry\|hiewbie_count_down\|hiewbie_call_loop\|hiewbie_module_handle\|hiewbie_loop_count\|hiewbie_code_pointers` | `_hiewbie_entry` | pass |

Screen `03-result`:

```text
▲    pe.exe           ↓FRO --------          a32 PE .00401000│hiewbie 0.1.0
↑.00401000: 55                             push         ebp
░.00401001: 8BEC                           mov          ebp,esp
░.00401003: 6A00                           push         0
░.00401005: FF1504204000                   call         GetModuleHandleA --↓1
░.0040100B: A300304000                     mov          [000403000],eax --↓2
░.00401010: E8EB000000                     call        .00401100 --↓3
░.00401015: E826000000                     call        .00401040 --↓4
░.0040101A: 6A00                           push         0
░.0040101C: FF1500204000                   call         ExitProcess --↓5
░.00401022: 5D                                            [x]
░.00401023: C3       ╔════════════ LoadMapEx ═════════════╗    ^-^-^-^-^-^-^-^-^
░.00401024: CCCCCCC  ║  Map file was parsed successfully! ║
░.00401033: CCCCCCC  ╚════════════════════════════════════╝
░.00401040: 8B0D043                                            0403004] --↓6
░.00401046: 85C9
░.00401048: 7403                           jz          .0040104D --↓7
░.0040104A: 49                            8dec          ecx
░.0040104B: 75FD                           jnz         .0040104A --↑8
░.0040104D: C3                            7retn ; -^-^-^-^-^-^-^-^-^-^-^-^-^-^-^
░.0040104E: CCCCCCCCCCCCCCCCCCCCCCCCCCCCCC int          3
░.0040105D: CCCCCCCCCCCCCCCCCCCCCCCCCCCCCC int          3
↓.0040106C: CCCCCCCCCCCCCCCCCCCCCCCCCCCCCC int          3
▼.0040107B: CCCCCCCCCCCCCCCCCCCCCCCCCCCCCC int          3
 1       2       3       4       5       6       7       8       9      10
```

![F11 asks for consent before the module runs](loadmapex-01-consent.png)

*F11 asks for consent before the module runs.*

![The kind of map file](loadmapex-03-type.png)

*The kind of map file.*

![The names the module gave](loadmapex-04-review.png)

*The names the module gave.*

![The review after the module returns](loadmapex-04-review.png)

*The review after the module returns.*

Screencast of the whole session (20 frames, 10.9 s; pauses are shortened to 1.5 s):

![Screencast](loadmapex.gif)

## loadmapex-not-a-map: passed

Text that is no map file.

Input `pe.exe` (3584 bytes, SHA-256 `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829`): hem_windows_reference.pe_input(): a PE32 console program with two imports and relocations.
Command: `hiewbie.exe --mode decode --offset 0x400 pe.exe`.

Next to it: `pe.map` (four lines of text that are no map file, SHA-256 `8f8b42bf2b76c70b09e1236b514c9b254842478abc1403f4aab2c3ff26c44d6e`).

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the text is no map file (03-result) | `Unknown .MAP file type!` | `seen` | pass |
| the module gives no names (04-review) | ` names,` | `not seen` | pass |
| the file stays as it was (pe.exe) | `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829` | `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829` | pass |

Screen `03-result`:

```text
▲    pe.exe           ↓FRO --------          a32 PE .00401000│hiewbie 0.1.0
↑.00401000: 55                             push         ebp
░.00401001: 8BEC                           mov          ebp,esp
░.00401003: 6A00                           push         0
░.00401005: FF1504204000                   call         GetModuleHandleA --↓1
░.0040100B: A300304000                     mov          [000403000],eax --↓2
░.00401010: E8EB000000                     call        .00401100 --↓3
░.00401015: E826000000                     call        .00401040 --↓4
░.0040101A: 6A00                           push         0
░.0040101C: FF1500204000                   call         ExitProcess --↓5
░.00401022: 5                                                  [x]
░.00401023: C  ╔══════════  Unknown .MAP file type!  ══════════╗    -^-^-^-^-^-^
░.00401024: C  ║ Is this file generated by GNU compiler? (Y/N) ║
░.00401033: C  ╚═══════════════════════════════════════════════╝
░.00401040: 8                                                       04] --↓6
░.00401046: 85C
░.00401048: 7403                           jz          .0040104D --↓7
░.0040104A: 49                            8dec          ecx
░.0040104B: 75FD                           jnz         .0040104A --↑8
░.0040104D: C3                            7retn ; -^-^-^-^-^-^-^-^-^-^-^-^-^-^-^
░.0040104E: CCCCCCCCCCCCCCCCCCCCCCCCCCCCCC int          3
░.0040105D: CCCCCCCCCCCCCCCCCCCCCCCCCCCCCC int          3
↓.0040106C: CCCCCCCCCCCCCCCCCCCCCCCCCCCCCC int          3
▼.0040107B: CCCCCCCCCCCCCCCCCCCCCCCCCCCCCC int          3
 1       2       3       4       5       6       7       8       9      10
```

![LoadMapEx does not know the file](loadmapex-not-a-map-03-result.png)

*LoadMapEx does not know the file.*

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
