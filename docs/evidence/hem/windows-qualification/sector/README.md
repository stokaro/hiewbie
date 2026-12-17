# SECTOR.HEM 1.00 (dosprog 0.000a) on a Windows desktop

Issue [#862](https://github.com/stokaro/hiewbie/issues/862). Status: **executed; the read was blocked by Windows**: 1 of 1 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs. hiewbie's part passed; the module's own work did not happen. Windows does not let a standard user open a drive for reading, so SECTOR reported "Error opening selected device C:" and read no sector. Reading one would need an administrator, which the qualification does not use.

SECTOR reads sectors of a physical or logical drive into a file. F11 runs it after consent; it offers PhisicalDrive or LogicalDrive and then asks for the drive, the first sector and the count. The run chose LogicalDrive, drive C, sector 0 and one sector, as a standard user on a disposable test machine, which the owner allowed. hiewbie gives no warning about raw disk access and runs the module with the user's rights.

| | |
| --- | --- |
| Module | `SECTOR.hem`, SHA-256 `77610799bd1e9b89e16f723c387f5ede1bd695731931108441cbc198acf917cc` |
| Archive | [HEM_sector.ver.0.000a.English.rar](https://old-dos.ru/dl.php?id=21246), SHA-256 `7cec7f1b7b97bf0d13af4762817e4d888aa32a926a2fbe0ace7eb39ebade1bd1` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

The [Windows helper reference](../../windows-helper-reference.json) ran SECTOR once in a Hyper-V isolated Windows container, not on a desktop (scenario `sector-logical`). Its menu offered `PhisicalDrive` and `LogicalDrive`; with `LogicalDrive`, drive C, sector 0 and one sector, the module returned -1, and the helper noted that data execution prevention was off because the module is not marked compatible with it. The desktop run shows the same path with the module's own message. A run as administrator, which would read the sector, was not made: it needs an administrator's consent on the test machine, and it would show the module's work, not more of hiewbie's.

## sector: passed

Logical drive C, sector 0, one sector, as a standard user on the test desktop.

Input `data.bin` (256 bytes, SHA-256 `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880`): bytes 00 to FF.
Command: `hiewbie.exe --mode hex data.bin`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| hiewbie offers to run it like any module (01-consent) | `Run the HEM module SECTOR.hem?` | `seen` | pass |
| the dialog shows the pinned SHA-256 of SECTOR.HEM (01-consent) | `77610799bd1e9b89e16f723c387f5ede1bd695731931108441cbc198acf917cc` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| SECTOR offers physical drives (03-menu) | `PhisicalDrive` | `seen` | pass |
| and logical drives (03-menu) | `LogicalDrive` | `seen` | pass |
| it asks for the drive, the first sector and the count (03-prompt) | `Drive: C` | `seen` | pass |
| hiewbie shows the module's own error (04-review) | `SECTOR.HEM - Reads sector(s) of drive to a file: Failed: Error` | `seen` | pass |
| Windows refused to open drive C for the standard user (04-review) | `opening selected device C:` | `seen` | pass |
| the review and the catalog close (05-editor) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| a second run in the same session shows the menu again (06-menu) | `LogicalDrive` | `seen` | pass |
| Escape in SECTOR's menu ends the module (06-review) | `SECTOR.HEM - Reads sector(s) of drive to a file: Failed: Aborted by` | `seen` | pass |
| the editor is back after the second run (07-editor) | `Extensions` | `not seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| the open file stays as it was (data.bin) | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | `40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880` | pass |
| SECTOR wrote no sector file, since it could not read one (driver log) | `no file` | `no file` | pass |

![hiewbie asks for consent to run SECTOR](sector-01-consent.png)

*hiewbie asks for consent to run SECTOR.*

![SECTOR's choice of drive kind](sector-03-menu.png)

*SECTOR's choice of drive kind.*

![Drive, first sector and count](sector-03-prompt.png)

*Drive, first sector and count.*

![How the module ended](sector-04-review.png)

*How the module ended.*

![A second run, canceled in SECTOR's menu](sector-06-review.png)

*A second run, canceled in SECTOR's menu.*

Screencast of the whole session (21 frames, 12.2 s; pauses are shortened to 1.5 s):

![Screencast](sector.gif)

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
