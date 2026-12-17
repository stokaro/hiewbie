# MSVC Demangler/Undecorator 1.00 on a Windows desktop

Issue [#853](https://github.com/stokaro/hiewbie/issues/853). Status: **passed**: 1 of 1 scenarios passed their checks. The module was executed from F11 in hiewbie on an interactive desktop, and the checks compare what it showed with values computed from the generated inputs.

F11 runs the demangler with the cursor on a decorated name. Its dialog shows the name and what it means.

| | |
| --- | --- |
| Module | `MSVCUndec.hem`, SHA-256 `f193901a9266a4188dcae7f0bb95ee688e3b6fe76de78ad8b200bba0e485c74f` |
| Archive | [MSVCUndec10.zip](https://www.hiew.ru/files/MSVCUndec10.zip), SHA-256 `abbd4aaa74bc2126d0f0ddcbf4e50ae308d631a1370fe5940d7a9c1d51b1489a` |
| hiewbie | source `eec8ebf5`; `hiewbie.exe` SHA-256 `6a4516027b421aedb4f14da72377b0324eff9150f28c27fba6b7170d6f874aee`; `hiewbie-hem-host.exe` SHA-256 `a28e71701f96daa441585582fe23f7895dde63cff460547bb35273d11fcde97f` |
| Windows | Windows 10 IoT Enterprise LTSC 2021 21H2, build 19044.7943, AMD64; .NET Framework release 528372; a standard user, not elevated; screen 2560x1080 |
| Console | 80x25 characters, a console window of its own |

## msvc-demangler: passed

Two decorated names at the cursor, in two runs.

Input `undec.bin` (256 bytes, SHA-256 `dd478cec63753edfaa49e57fc5b80cb70e062ce8cd6f768d78e1a74f61c099e9`): four MSVC decorated names, each at a multiple of 40h.
Command: `hiewbie.exe --mode hex --offset 0x40 undec.bin`.

| Check | Expected | Observed | |
| --- | --- | --- | --- |
| the consent dialog names the module and its hash (01-consent) | `SHA-256` | `seen` | pass |
| Escape in the consent dialog cancels (02-canceled) | `Run the HEM module` | `not seen` | pass |
| no helper runs after the cancel (driver log) | `helpers canceled: 0` | `in the log` | pass |
| the module ends without results, and the status line says so (04-review) | `MSVC Demangler/Undecorator: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (04-review) | `Extensions` | `not seen` | pass |
| the helper ends with the module (driver log) | `helpers closed: 0` | `in the log` | pass |
| the module leaves the file as it was (undec.bin) | `dd478cec63753edfaa49e57fc5b80cb70e062ce8cd6f768d78e1a74f61c099e9` | `dd478cec63753edfaa49e57fc5b80cb70e062ce8cd6f768d78e1a74f61c099e9` | pass |
| a second run in the same session ends without results (06-review) | `MSVC Demangler/Undecorator: completed; the document is unchanged` | `seen` | pass |
| with nothing to review, the catalog closes (06-review) | `Extensions` | `not seen` | pass |
| the helper of the second run ends too (driver log) | `helpers end: 0` | `in the log` | pass |
| the name at the cursor, offset 40 (03-result.txt) | `??0Widget@hiewbie@@QAE@XZ` | `seen` | pass |
| llvm-undname gives the same name, spaces aside (03-result.txt) | `public: __thiscall hiewbie::Widget::Widget(void)` | `public: __thiscall hiewbie::Widget::Widget(void)` | pass |
| the name at offset 80 after the cursor moved (06-again.txt) | `?Get@Widget@hiewbie@@QBEHXZ` | `seen` | pass |
| llvm-undname gives the same name, spaces aside (06-again.txt) | `public: int __thiscall hiewbie::Widget::Get(void) const` | `public: int __thiscall hiewbie::Widget::Get(void)const ` | pass |

![F11 asks for consent before the module runs](msvc-demangler-01-consent.png)

*F11 asks for consent before the module runs.*

![The undecorated name](msvc-demangler-03-result.png)

*The undecorated name.*

![The next name in a second run](msvc-demangler-06-again.png)

*The next name in a second run.*

![The editor after the module returns, with the outcome in the status line](msvc-demangler-04-review.png)

*The editor after the module returns, with the outcome in the status line.*

Screencast of the whole session (19 frames, 13.5 s; pauses are shortened to 1.5 s):

![Screencast](msvc-demangler.gif)

## Reproduce

The modules, runtimes and third-party files are not in the repository. With the pinned archives in one folder and a Windows x64 package of hiewbie:

```sh
python3 scripts/hem_desktop_qualification.py kit --package hiewbie-x86_64-pc-windows-msvc.zip \
    --archives ARCHIVES --output KIT
```

Copy `KIT` to `C:\probe` on the desktop and run `powershell -NoProfile -ExecutionPolicy Bypass -File C:\probe\run.ps1`, then bring back `C:\probe\out` and run `hem_desktop_qualification.py reduce`. `result.json` keeps every step, the driver's log and each screen.
