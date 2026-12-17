# PE Verify 0.43 on a Windows desktop

Issue [#848](https://github.com/stokaro/hiewbie/issues/848). Status: **passed**: 3 of 3 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs PE Verify on the open PE. It shows a window with what it finds wrong in the headers and sections, or an empty window when it finds nothing.

| | |
| --- | --- |
| Module | `PeVerify.hem`, SHA-256 `921681e852ce8b04f6e1fb7de5b9bcd9b21ea7ee4f5159874fd7a090788e2be6` |
| Archive | [PeVerify043.zip](https://www.hiew.ru/files/PeVerify043.zip), SHA-256 `c5264cbf372fcc4048d87bd19b6178038130caa4a79f9b44107b29febb60fbb3` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## peverify: passed

A PE whose last section runs past the end of the file.

Input `pe-bad-section.exe` (3584 bytes, SHA-256 `5fe5a19c63341e4c3096938894e066a04d3e6f8d6bfea5daa4282838bbcda4a6`): pe.exe whose .reloc section claims 400h bytes of raw data where the file has 200h.
Command: `hiewbie.exe --mode decode pe-bad-section.exe`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the review shows how the module ended (04-review) | `PE Verify 0.43: Completed` | `seen` | pass |
| closing the review returns to the catalog, which notes the outcome (05-catalog) | `PE Verify 0.43: the document is unchanged` | `seen` | pass |
| Escape closes the catalog (05-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (pe-bad-section.exe) | `5fe5a19c63341e4c3096938894e066a04d3e6f8d6bfea5daa4282838bbcda4a6` | `5fe5a19c63341e4c3096938894e066a04d3e6f8d6bfea5daa4282838bbcda4a6` | pass |
| a second run in the same session ends (06-review) | `PE Verify 0.43: Completed` | `seen` | pass |
| the catalog notes the second outcome (07-catalog) | `PE Verify 0.43: the document is unchanged` | `seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| the CheckSum field is zero; the value is the checksum computed here (03-result) | `HDR: Checksum is zero (0000A247)` | `seen` | pass |
| the generator made .reloc claim more bytes than the file has (03-result) | `SEC: #4: Section (00000C00-00001000) is outside the file (00000E00)` | `seen` | pass |
| the file lacks 200h bytes of the section (03-result) | `OVR: Tail shortage size 00000200/512 before 00001000` | `seen` | pass |
| the second run finds the same problem (06-again) | `SEC: #4: Section (00000C00-00001000) is outside the file (00000E00)` | `seen` | pass |

Screen `03-result`:

```text
▲    pe-bad-section.ex↓FRO --------          a32 PE .00400000│hiewbie 0.1.0
↑.00400000: 4D                             dec          ebp
░.00400001: 5A                             pop          edx
░.00400002: 90                             nop
░.00400003: 0003                           add          [ebx],al
░.00400005: 0000                           add          [eax],al
░.00400007: 000400                         add          [eax][eax],al
░.0040000A: 0000                           add          [eax],al
░.                                                                         [x]
░.  ╔══════════════════════════════════  ══════════════════════════════════╗
░.  ║ HDR: Checksum is zero (0000A247)                                     ║
░.  ║ SEC: #4: Section (00000C00-00001000) is outside the file (00000E00)  ║
░.  ║ OVR: Tail shortage size 00000200/512 before 00001000                 ║
░.  ║ Esc closes                                                           ║
░.  ╚══════════════════════════════════════════════════════════════════════╝
░.
░.00
░.00400022: 0000                           add          [eax],al
░.00400024: 0000                           add          [eax],al
░.00400026: 0000                           add          [eax],al
░.00400028: 0000                           add          [eax],al
░.0040002A: 0000                           add          [eax],al
↓.0040002C: 0000                           add          [eax],al
▼.0040002E: 0000                           add          [eax],al
 1       2       3       4       5       6       7       8       9      10
```

![F11 asks for consent before the module runs](peverify-01-consent.png)

*F11 asks for consent before the module runs.*

![PE Verify's findings](peverify-03-result.png)

*PE Verify's findings.*

![The review after the module returns](peverify-04-review.png)

*The review after the module returns.*

Screencast of the whole session (21 frames, 10.3 s; pauses are shortened to 1.5 s):

![Screencast](peverify.gif)

## peverify-zero-checksum: passed

The generated PE has no checksum; the value is the checksum computed here.

Input `pe.exe` (3584 bytes, SHA-256 `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829`): hem_windows_reference.pe_input(): a PE32 console program with two imports and relocations.
Command: `hiewbie.exe --mode decode pe.exe`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the generated PE has no checksum; the value is the checksum computed here (03-result) | `HDR: Checksum is zero (0000A047)` | `seen` | pass |
| the module ends (04-review) | `PE Verify 0.43: Completed` | `seen` | pass |
| the file stays as it was (pe.exe) | `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829` | `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829` | pass |

Screen `03-result`:

```text
▲    pe.exe           ↓FRO --------          a32 PE .00400000│hiewbie 0.1.0
↑.00400000: 4D                             dec          ebp
░.00400001: 5A                             pop          edx
░.00400002: 90                             nop
░.00400003: 0003                           add          [ebx],al
░.00400005: 0000                           add          [eax],al
░.00400007: 000400                         add          [eax][eax],al
░.0040000A: 0000                           add          [eax],al
░.0040000C: FFFF                           #UD
░.                                                                         [x]
░.  ╔══════════════════════════════════  ══════════════════════════════════╗
░.  ║ HDR: Checksum is zero (0000A047)                                     ║
░.  ║ Esc closes                                                           ║
░.  ╚══════════════════════════════════════════════════════════════════════╝
░.
░.00
░.00400020: 0000                           add          [eax],al
░.00400022: 0000                           add          [eax],al
░.00400024: 0000                           add          [eax],al
░.00400026: 0000                           add          [eax],al
░.00400028: 0000                           add          [eax],al
░.0040002A: 0000                           add          [eax],al
↓.0040002C: 0000                           add          [eax],al
▼.0040002E: 0000                           add          [eax],al
 1       2       3       4       5       6       7       8       9      10
```

![PE Verify on pe.exe](peverify-zero-checksum-03-result.png)

*PE Verify on pe.exe.*

## peverify-valid: passed

A PE with its correct checksum has no findings.

Input `pe-checksum.exe` (3584 bytes, SHA-256 `00064cbbae33fe515834ea07d2b6b05f7ba6f86a8ba614f875b015d76447e9c2`): pe.exe with its correct CheckSum in the optional header.
Command: `hiewbie.exe --mode decode pe-checksum.exe`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| a PE with its correct checksum has no findings (03-result) | `HDR:` | `not seen` | pass |
| a PE with its correct checksum has no findings (03-result) | `SEC:` | `not seen` | pass |
| the module ends (04-review) | `PE Verify 0.43: Completed` | `seen` | pass |
| the file stays as it was (pe-checksum.exe) | `00064cbbae33fe515834ea07d2b6b05f7ba6f86a8ba614f875b015d76447e9c2` | `00064cbbae33fe515834ea07d2b6b05f7ba6f86a8ba614f875b015d76447e9c2` | pass |

Screen `03-result`:

```text
▲    pe-checksum.exe  ↓FRO --------          a32 PE .00400000│hiewbie 0.1.0
↑.00400000: 4D                             dec          ebp
░.00400001: 5A                             pop          edx
░.00400002: 90                             nop
░.00400003: 0003                           add          [ebx],al
░.00400005: 0000                           add          [eax],al
░.00400007: 000400                         add          [eax][eax],al
░.0040000A: 0000                           add          [eax],al
░.0040000C: FFFF                           #UD
░.0040000E: 0000                           add          [eax],al
░.                                                                         [x]
░.  ╔══════════════════════════════════  ══════════════════════════════════╗
░.  ║ Esc closes                                                           ║
░.  ╚══════════════════════════════════════════════════════════════════════╝
░.
░.00
░.00400020: 0000                           add          [eax],al
░.00400022: 0000                           add          [eax],al
░.00400024: 0000                           add          [eax],al
░.00400026: 0000                           add          [eax],al
░.00400028: 0000                           add          [eax],al
░.0040002A: 0000                           add          [eax],al
↓.0040002C: 0000                           add          [eax],al
▼.0040002E: 0000                           add          [eax],al
 1       2       3       4       5       6       7       8       9      10
```

![PE Verify on pe-checksum.exe](peverify-valid-03-result.png)

*PE Verify on pe-checksum.exe.*

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
