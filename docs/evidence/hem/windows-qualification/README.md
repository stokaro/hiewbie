# Windows qualification of original HEM modules

Original HEM modules run from F11 in hiewbie on an interactive Windows desktop, in a console window of hiewbie's own, as a user would run them. Each module's folder has a report, a machine-readable `result.json`, screenshots and a screencast. The runs and the reports come from [`hem_desktop_qualification.py`](../../../../scripts/hem_desktop_qualification.py); the [console driver](../../../../scripts/hem_console_driver.cs) presses the keys, reads the console and photographs the module's windows.

Status words: **passed** means the module was executed and every check against values computed from the generated inputs held; **failed** means at least one did not; **blocked** means the module could not be run for a reason outside hiewbie; **explicitly excluded** means the qualification does not run it by decision. Load-only results are not counted as passes.

| Issue | Module | Status | Scenarios passed | Report |
| --- | --- | --- | --- | --- |
| [#574](https://github.com/stokaro/hiewbie/issues/574) | EntropyAnalyzer 1.02 | passed | 2 of 2 | [entropy-analyzer](entropy-analyzer/README.md) |
| [#574](https://github.com/stokaro/hiewbie/issues/574) | PInvoker 1.00 | passed | 1 of 1 | [pinvoke-viewer](pinvoke-viewer/README.md) |
| [#845](https://github.com/stokaro/hiewbie/issues/845) | PE Sniffer 1.04 | passed | 4 of 4 | [pe-sniffer](pe-sniffer/README.md) |
| [#846](https://github.com/stokaro/hiewbie/issues/846) | LoadMapEx 1.00 | passed | 2 of 2 | [loadmapex](loadmapex/README.md) |
| [#847](https://github.com/stokaro/hiewbie/issues/847) | WhereComesFrom 2.02 | passed | 2 of 2 | [wherecomesfrom](wherecomesfrom/README.md) |
| [#848](https://github.com/stokaro/hiewbie/issues/848) | PE Verify 0.43 | passed | 3 of 3 | [peverify](peverify/README.md) |
| [#849](https://github.com/stokaro/hiewbie/issues/849) | VerInfoX 1.00 (VERSIONINFO Resource Viewer, Extended Version) | passed | 2 of 2 | [verinfox](verinfox/README.md) |
| [#850](https://github.com/stokaro/hiewbie/issues/850) | Names PE (map) 1.30 | passed | 2 of 2 | [namespemap](namespemap/README.md) |
| [#851](https://github.com/stokaro/hiewbie/issues/851) | DSymLoad 1.05 | passed | 2 of 2 | [dsymload](dsymload/README.md) |
| [#852](https://github.com/stokaro/hiewbie/issues/852) | HashCalc 1.00 | passed | 1 of 1 | [hashcalc](hashcalc/README.md) |
| [#853](https://github.com/stokaro/hiewbie/issues/853) | MSVC Demangler/Undecorator 1.00 | passed | 1 of 1 | [msvc-demangler](msvc-demangler/README.md) |
| [#854](https://github.com/stokaro/hiewbie/issues/854) | CalcLuator 1.02 (with SciView 1.02 and HiewLua 1.02) | passed | 1 of 1 | [calcluator](calcluator/README.md) |
| [#855](https://github.com/stokaro/hiewbie/issues/855) | SciView 1.02 | passed, through CalcLuator and TempLuator |  | [calcluator](calcluator/README.md), [templuator](templuator/README.md) |
| [#856](https://github.com/stokaro/hiewbie/issues/856) | Detect It Easy HEM 1.0 | passed | 4 of 4 | [detect-it-easy](detect-it-easy/README.md) |
| [#857](https://github.com/stokaro/hiewbie/issues/857) | Map and Jump 1.00 | passed | 2 of 2 | [mapandjump](mapandjump/README.md) |
| [#858](https://github.com/stokaro/hiewbie/issues/858) | TempLuator 1.03 (with SciView 1.02 and HiewLua 1.02) | passed | 1 of 1 | [templuator](templuator/README.md) |
| [#859](https://github.com/stokaro/hiewbie/issues/859) | HiewLua 1.02 | passed, through CalcLuator and TempLuator |  | [calcluator](calcluator/README.md), [templuator](templuator/README.md) |
| [#860](https://github.com/stokaro/hiewbie/issues/860) | pyhiew 0.30 (Python Hiew 0.01) and 0.5.1 (Python Hiew 0.05) | passed | 3 of 3 | [pyhiew](pyhiew/README.md) |
| [#861](https://github.com/stokaro/hiewbie/issues/861) | Elevate 1.03 | passed | 1 of 1 | [elevate](elevate/README.md) |
| [#862](https://github.com/stokaro/hiewbie/issues/862) | SECTOR.HEM 1.00 (dosprog 0.000a) | executed; the read was blocked by Windows | 1 of 1 | [sector](sector/README.md) |

Every run uses fresh configuration folders, so each module asks for consent. Escape in the consent dialog is the cancellation that every main scenario checks; the main scenarios also run the module a second time in the same session and check that keys work afterward.
