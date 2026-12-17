# VerInfoX 1.00 (VERSIONINFO Resource Viewer, Extended Version) on a Windows desktop

Issue [#849](https://github.com/stokaro/hiewbie/issues/849). Status: **passed**: 2 of 2 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs VerInfoX on a PE. It shows the version resource as a resource script; F5 in its window moves the cursor to the resource data. The window shows 17 of its lines at 80x25, as in HIEW 8.63; End scrolls to the VarFileInfo block ([#877](https://github.com/stokaro/hiewbie/issues/877)).

| | |
| --- | --- |
| Module | `verinfox.hem`, SHA-256 `7b87fe9b55f20587a9f362e1b1bd2112c81e181ff5588df174812804e2f4081f` |
| Archive | [VerInfoX.zip](https://www.hiew.ru/files/VerInfoX.zip), SHA-256 `194130e9b71d37e12d6f4d6685bee40ed9a7e6d7334dd3a9183d343e5496aa85` |
| hiewbie | source `4b54accb`; `hiewbie.exe` SHA-256 `b7d8af2d1c6fd4a73fb7e65bcc4781cbbff9e4b8f834d82295fd01a208954737`; `hiewbie-hem-host.exe` SHA-256 `055516ab03fff56215d2e3720d6378078dd83ab2ecc1d3d51e09ce26734d333b` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## verinfox: passed

A PE with a generated version resource; F5 goes to it.

Input `version.exe` (4608 bytes, SHA-256 `1f28d382920ec64be9192fbadeb9cd6d3a5a618916088ec1ad821e2f21f0e7d1`): pe.exe with a .rsrc section holding one RT_VERSION resource with known fields.
Command: `hiewbie.exe --mode decode version.exe`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the review shows how the module ended (04-review) | `VERSIONINFO Resource Viewer (Extended Version): Completed` | `seen` | pass |
| closing the review returns to the catalog, which notes the outcome (05-catalog) | `VERSIONINFO Resource Viewer (Extended Version): the docume` | `seen` | pass |
| Escape closes the catalog (05-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (version.exe) | `1f28d382920ec64be9192fbadeb9cd6d3a5a618916088ec1ad821e2f21f0e7d1` | `1f28d382920ec64be9192fbadeb9cd6d3a5a618916088ec1ad821e2f21f0e7d1` | pass |
| a second run in the same session ends (06-review) | `VERSIONINFO Resource Viewer (Extended Version): Completed` | `seen` | pass |
| the catalog notes the second outcome (07-catalog) | `VERSIONINFO Resource Viewer (Extended Version): the docume` | `seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| the resource data starts at file offset E60 of the generated PE (03-result) | `Version Info Resource @ 0x00000E60` | `seen` | pass |
| the generated file version (03-result) | `FILEVERSION    1, 2, 3, 4` | `seen` | pass |
| the generated product version (03-result) | `PRODUCTVERSION 5, 6, 7, 8` | `seen` | pass |
| the generated string table (03-result) | `BLOCK "040904B0"` | `seen` | pass |
| the first generated string (03-result) | `VALUE "CompanyName", "hiewbie test fixture"` | `seen` | pass |
| the window shows its first 17 lines (03-result) | `BLOCK "VarFileInfo"` | `not seen` | pass |
| End scrolls to the last generated string (03-end) | `VALUE "ProductVersion", "5.6.7.8"` | `seen` | pass |
| and to the VarFileInfo block (03-end) | `BLOCK "VarFileInfo"` | `seen` | pass |
| with the generated translation (03-end) | `VALUE "Translation", 0x409` | `seen` | pass |
| F5 goes to the resource data, RVA 5060 (05-editor) | `.00405060` | `▲    version.exe      ↓FRO --------          a32 PE .00405060│hiewbie 0.1.0` | pass |
| Escape leaves the cursor where it was (07-editor) | `.00405060` | `▲    version.exe      ↓FRO --------          a32 PE .00405060│hiewbie 0.1.0` | pass |

Screen `03-result`:

```text
▲    version.exe      ↓FRO --------          a32 PE .00400000│hiewbie 0.1.0
↑.00400000: 4D                             dec          ebp
░.00                                                                     [x]
░.00  ╔═══════════════ Version Info Resource @ 0x00000E60 ═══════════════╗
░.00  ║ VS_VERSION_INFO VERSIONINFO                                      ║
░.00  ║  FILEVERSION    1, 2, 3, 4                                       ║
░.00  ║  PRODUCTVERSION 5, 6, 7, 8                                       ║
░.00  ║  FILEFLAGSMASK  VS_FFI_FILEFLAGSMASK /* 0x3fL */                 ║
░.00  ║  FILEFLAGS      0x0L                                             ║
░.00  ║  FILEOS         VOS_NT_WINDOWS32 /* 0x40004L */                  ║
░.00  ║  FILETYPE       VFT_APP /* 0x1L */                               ║
░.00  ║  FILESUBTYPE    0x0L                                             ║
░.00  ║ {                                                                ║
░.00  ║  BLOCK "StringFileInfo"                                          ║
░.00  ║  {                                                               ║
░.00  ║   BLOCK "040904B0" /* English (United States), 1200 */           ║
░.00  ║   {                                                              ║
░.00  ║    VALUE "CompanyName", "hiewbie test fixture"                   ║
░.00  ║    VALUE "FileDescription", "VerInfoX qualification input"       ║
░.00  ║    VALUE "FileVersion", "1.2.3.4"                                ║
░.00  ║    VALUE "InternalName", "version-probe"                         ║
░.00  ╚══════════════════════════════════════════════════════════════════╝
↓.00
▼.0040
 1       2Copy   3       4       5Goto   6       7       8       9      10
```

![F11 asks for consent before the module runs](verinfox-01-consent.png)

*F11 asks for consent before the module runs.*

![The version resource as a resource script](verinfox-03-result.png)

*The version resource as a resource script.*

![The end of the resource script after End](verinfox-03-end.png)

*The end of the resource script after End.*

![The review after the module returns](verinfox-04-review.png)

*The review after the module returns.*

Screencast of the whole session (22 frames, 11.3 s; pauses are shortened to 1.5 s):

![Screencast](verinfox.gif)

## verinfox-none: passed

A PE without resources.

Input `pe.exe` (3584 bytes, SHA-256 `e120a8339c20bfc2fc7f3b983770da778d32fcb042deaea230a747f2080ba829`): hem_windows_reference.pe_input(): a PE32 console program with two imports and relocations.
Command: `hiewbie.exe --mode decode pe.exe`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the generated PE has no resources (03-result) | `Current file does not contain any VS_VERSIONINFO resources` | `seen` | pass |
| the module ends (04-review) | `VERSIONINFO Resource Viewer (Extended Version): Completed` | `seen` | pass |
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
░.0040000E: 0000                           add          [eax],al
░.00400                                                               [x]
░.00400  ╔════════════════════ Version Info Error ════════════════════╗
░.00400  ║ Current file does not contain any VS_VERSIONINFO resources ║
░.00400  ╚════════════════════════════════════════════════════════════╝
░.00400
░.0040001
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

![No version resource](verinfox-none-03-result.png)

*No version resource.*

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
