# WhereComesFrom 2.02 on a Windows desktop

Issue [#847](https://github.com/stokaro/hiewbie/issues/847). Status: **passed**: 2 of 2 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs WhereComesFrom on pe.exe. It lists every place that refers to an address of the file. Enter on a row moves the cursor to that place; Escape leaves it where it was.

| | |
| --- | --- |
| Module | `WhereComesFrom.hem`, SHA-256 `07abae769ab2f4915a9b57bf8e63f5e2459c54dfa491a2e8e6ee775c73b01af6` |
| Archive | [WhereComesFrom202.zip](https://www.hiew.ru/files/WhereComesFrom202.zip), SHA-256 `919f47b89a6df40c3aee71ba3cb25a7b99a3f9288449944747afb5b1862f7983` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## wherecomesfrom: passed

References of the generated PE; Enter goes to one, a second run is left with Escape.

Input `pe.exe` (3584 bytes, SHA-256 `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829`): hem_windows_reference.pe_input(): a PE32 console program with two imports and relocations.
Command: `hiewbie.exe --mode decode pe.exe`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the review shows how the module ended (04-review) | `WhereComesFrom 2.02: Completed` | `seen` | pass |
| closing the review returns to the catalog, which notes the outcome (05-catalog) | `WhereComesFrom 2.02: the document is unchanged` | `seen` | pass |
| Escape closes the catalog (05-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (pe.exe) | `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829` | `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829` | pass |
| a second run in the same session ends (06-review) | `WhereComesFrom 2.02: Completed` | `seen` | pass |
| the catalog notes the second outcome (07-catalog) | `WhereComesFrom 2.02: the document is unchanged` | `seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| the module counts the references of pe.exe (03-result) | `Total references: 14` | `seen` | pass |
| pe_input() builds this reference (03-result) | `00401040 <- 00401015: call` | `seen` | pass |
| pe_input() builds this reference (03-result) | `00401040 <- 0040110E: call` | `seen` | pass |
| pe_input() builds this reference (03-result) | `00401100 <- 00401010: call` | `seen` | pass |
| pe_input() builds this reference (03-result) | `00402000 <- 0040101C: call` | `seen` | pass |
| pe_input() builds this reference (03-result) | `00402004 <- 00401005: call` | `seen` | pass |
| pe_input() builds this reference (03-result) | `0040300C <- 00401108: call` | `seen` | pass |
| pe_input() builds this reference (03-result) | `00403000 <- 0040100B: mov` | `seen` | pass |
| pe_input() builds this reference (03-result) | `00403004 <- 00401040: mov` | `seen` | pass |
| pe_input() builds this reference (03-result) | `0040104A <- 0040104B: jnz` | `seen` | pass |
| pe_input() builds this reference (03-result) | `0040104D <- 00401048: jz` | `seen` | pass |
| pe_input() builds this reference (03-result) | `00401100 <- 00403008: dw` | `seen` | pass |
| pe_input() builds this reference (03-result) | `00401040 <- 0040300C: dw` | `seen` | pass |
| Enter on the third row goes to its source, the call at 40110E (05-editor) | `.0040110E` | `▲    pe.exe           ↓FRO --------          a32 PE .0040110E│hiewbie 0.1.0` | pass |
| the cursor stands on the call to 401040 (05-editor) | `.0040110E: E82DFFFFFF` | `seen` | pass |
| the second run lists the same references (06-again) | `Total references: 14` | `seen` | pass |
| Escape in the list leaves the cursor where it was (07-editor) | `.0040110E` | `▲    pe.exe           ↓FRO --------          a32 PE .0040110E│hiewbie 0.1.0` | pass |

Screen `03-result`:

```text
▲    pe.exe           ↓FRO --------          a32 PE .00400000│hiewbie 0.1.0
↑.00400000: 4D                             dec          ebp
░.00400001: 5A                             pop          edx
░.00400002: 90                                              [x]
░.00400003: 0003  ╔════════  Total references: 14  ═════════╗
░.00400005: 0000  ║ 00401013 <- 00401011: jmps    +2        ║
░.00400007: 0004  ║ 00401040 <- 00401015: call    +43       ║    ],al
░.0040000A: 0000  ║ 00401040 <- 0040110E: call    -206      ║
░.0040000C: FFFF  ║ 00401040 <- 0040300C: dw      -8140     ║
░.0040000E: 0000  ║ 0040104A <- 0040104B: jnz     -1        ║
░.00400010: B800  ║ 0040104D <- 00401048: jz      +5        ║
░.00400015: 0000  ║ 00401100 <- 00401010: call    +240      ║
░.00400017: 0040  ║ 00401100 <- 00403008: dw      -7944     ║    al
░.0040001A: 0000  ║ 00402000 <- 0040101C: call    +4068     ║
░.0040001C: 0000  ║ 00402004 <- 00401005: call    +4095     ║
░.0040001E: 0000  ║ 00403000 <- 0040100A: add     +8182     ║
░.00400020: 0000  ║ 00403000 <- 0040100B: mov     +8181     ║
░.00400022: 0000  ║ 00403004 <- 00401040: mov     +8132     ║
░.00400024: 0000  ║ 0040300C <- 00401108: call    +7940     ║
░.00400026: 0000  ╚═════════════════════════════════════════╝
░.00400028: 0000
░.0040002A: 0000
↓.0040002C: 0000                           add          [eax],al
▼.0040002E: 0000                           add          [eax],al
 1       2       3       4Remake 5Source 6Target 7       8       9      10
```

![F11 asks for consent before the module runs](wherecomesfrom-01-consent.png)

*F11 asks for consent before the module runs.*

![The module's list of references](wherecomesfrom-03-result.png)

*The module's list of references.*

![The review after the module returns](wherecomesfrom-04-review.png)

*The review after the module returns.*

Screencast of the whole session (20 frames, 10.6 s; pauses are shortened to 1.5 s):

![Screencast](wherecomesfrom.gif)

## wherecomesfrom-long: passed

A list of 85 references that scrolls.

Input `where-long.exe` (3584 bytes, SHA-256 `c133e4d5e5e1994bee1504817e3e90a6bc1779228e0a6708d817112c6f4ab4bd`): pe.exe with 64 more calls to a function at 401300.
Command: `hiewbie.exe --mode decode where-long.exe`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| 64 more calls make the list longer than the window (03-result) | `Total references: 85` | `seen` | pass |
| the first of the 64 added calls (03-result) | `00401300 <- 00401180: call` | `seen` | pass |
| End shows the last row (03-end) | `0040300C <- 00401108: call` | `seen` | pass |
| Escape in the list ends the module (04-review) | `WhereComesFrom 2.02: Completed` | `seen` | pass |
| the module leaves the file as it was (where-long.exe) | `c133e4d5e5e1994bee1504817e3e90a6bc1779228e0a6708d817112c6f4ab4bd` | `c133e4d5e5e1994bee1504817e3e90a6bc1779228e0a6708d817112c6f4ab4bd` | pass |

Screen `03-result`:

```text
▲    where-long.exe   ↓FRO --------          a32 PE .00400000│hiewbie 0.1.0
↑.00400000: 4D                             dec          ebp
░.00400001: 5A                                              [x]
░.00400002: 90    ╔════════  Total references: 85  ═════════╗
░.00400003: 0003  ║ 00401013 <- 00401011: jmps    +2        ║
░.00400005: 0000  ║ 00401040 <- 00401015: call    +43       ║
░.00400007: 0004  ║ 00401040 <- 0040110E: call    -206      ║    ],al
░.0040000A: 0000  ║ 00401040 <- 0040300C: dw      -8140     ║
░.0040000C: FFFF  ║ 0040104A <- 0040104B: jnz     -1        ║
░.0040000E: 0000  ║ 0040104D <- 00401048: jz      +5        ║
░.00400010: B800  ║ 00401100 <- 00401010: call    +240      ║
░.00400015: 0000  ║ 00401100 <- 00403008: dw      -7944     ║
░.00400017: 0040  ║ 00401184 <- 00401181: jnp     +3        ║    al
░.0040001A: 0000  ║ 00401189 <- 00401186: jbe     +3        ║
░.0040001C: 0000  ║ 0040118E <- 0040118B: jno     +3        ║
░.0040001E: 0000  ║ 0040121E <- 0040121C: loopne  +2        ║
░.00400020: 0000  ║ 00401282 <- 00401280: jl      +2        ║
░.00400022: 0000  ║ 00401287 <- 00401285: ja      +2        ║
░.00400024: 0000  ║ 0040128C <- 0040128A: jc      +2        ║
░.00400026: 0000  ║ 00401300 <- 00401180: call    +384      ║
░.00400028: 0000  ║ 00401300 <- 00401185: call    +379      ║
░.0040002A: 0000  ╚═════════════════════════════════════════╝
↓.0040002C: 0000
▼.0040002E: 0000
 1       2       3       4Remake 5Source 6Target 7       8       9      10
```

![End in a long list](wherecomesfrom-long-03-end.png)

*End in a long list.*

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
