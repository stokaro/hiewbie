# Contract binding results

Generated from the [initial binding inventory](../compatibility.md#21-initial-binding-inventory).
Each contract row runs in one or more native states on the generated PE32+
image of the terminal tests, starting at its entry instruction at file offset
200h. The setup keys run first; the result describes what the probed key
changed. A test fails when the contract rows change without this table, or
when a probed key has no effect in its state.

States: Hex, Code, and Text view; Hex and Code edit after F3; and a completed
block of four bytes from 200h. Text adds tab characters at 211h and 213h.
Searches run to completion after each key, except that Esc stops one after 16
bytes. For state without its own display, such as the boundaries that `/`
clears, the result compares the keys that reveal it with and without the
probed key. Detailed results for every function key and modifier
layer are in the [document function inventory](native-document-functions.md),
and dialog keys are in the [dialog function inventory](native-dialog-functions.md).

| Context | Keys | State | Setup | Key | Result |
| --- | --- | --- | --- | --- | --- |
| View | Enter | Text |  | Enter | Hex view |
| View | Enter | Hex |  | Enter | Code view |
| View | F4 | Hex |  | F4 | opens mode chooser |
| Hex / Code view | F3 | Hex |  | F3 | Hex edit |
| Hex / Code view | F3 | Code |  | F3 | Code edit |
| Edit | F9 / Esc | HexEdit | 4 1 | F9 | runs Save |
| Edit | F9 / Esc | HexEdit | 4 1 | Esc | Hex view, offset 201h → 200h, change undone |
| Hex / Code edit | F3 / Backspace | HexEdit | 4 1 Left | F3 | offset 200h → 201h, change undone |
| Hex / Code edit | F3 / Backspace | HexEdit | 4 1 | Backspace | offset 201h → 200h, change undone |
| Hex / Code edit | F3 / Backspace | CodeEdit | 4 1 Left | F3 | offset 200h → 201h, change undone |
| Hex / Code edit | F3 / Backspace | CodeEdit | 4 1 | Backspace | offset 201h → 200h, change undone |
| Hex edit | Tab | HexEdit |  | Tab | moves the caret |
| Code edit | Tab / Enter / F2 | CodeEdit |  | Tab | opens assembler |
| Code edit | Tab / Enter / F2 | CodeEdit |  | Enter | opens assembler |
| Code edit | Tab / Enter / F2 | CodeEdit |  | F2 | opens assembler |
| Hex edit | F4 / F5 / F6 | HexEdit |  | F4 | opens integer editor |
| Hex edit | F4 / F5 / F6 | HexEdit |  | F5 | opens integer editor |
| Hex edit | F4 / F5 / F6 | HexEdit |  | F6 | opens integer editor |
| Hex edit | Alt+F3 / Alt+F4 | HexEdit |  | Alt+F3 | opens integer editor |
| Hex edit | Alt+F3 / Alt+F4 | HexEdit |  | Alt+F4 | opens integer editor |
| Bit edit | F2 / F3 / F9 / Backspace | HexEdit | F4 | F2 | updates the screen |
| Bit edit | F2 / F3 / F9 / Backspace | HexEdit | F4 F2 | F3 | moves the caret |
| Bit edit | F2 / F3 / F9 / Backspace | HexEdit | F4 F2 | F9 | closes integer editor, offset 200h → 201h, bytes changed |
| Bit edit | F2 / F3 / F9 / Backspace | HexEdit | F4 1 | Backspace | moves the caret |
| View | F5 | Hex |  | F5 | opens prompt |
| Hex / Code view | Ctrl+F5 | Hex |  | Ctrl+F5 | opens display base |
| Hex / Code view | Ctrl+F5 | Code |  | Ctrl+F5 | opens display base |
| Hex view | F6 | Hex |  | F6 | opens reference notice |
| Code view | F6 / Ctrl+F6 | Code |  | F6 | opens reference notice |
| Code view | F6 / Ctrl+F6 | Code |  | Ctrl+F6 | opens search notice |
| Code view | Alt+F9 | Code |  | Alt+F9 | references scan every byte |
| Text view | F6 / Ctrl+F6 | Text |  | F6 | opens line ending chooser |
| Text view | F6 / Ctrl+F6 | Text |  | Ctrl+F6 | updates the screen |
| View | F7 / Ctrl+Enter / Shift+F7 | Hex |  | F7 | opens Search |
| View | F7 / Ctrl+Enter / Shift+F7 | Hex | F7 9 0 Enter | Ctrl+Enter | offset 202h → 203h |
| View | F7 / Ctrl+Enter / Shift+F7 | Hex | F7 9 0 Enter | Shift+F7 | offset 202h → 203h |
| Search | F2 / F4 / F5 / F6 / F7 | Hex | F7 | F2 | updates the screen |
| Search | F2 / F4 / F5 / F6 / F7 | HexBlock | F7 | F4 | updates the screen |
| Search | F2 / F4 / F5 / F6 / F7 | Hex | F7 9 0 Enter Down F7 | F5 | closes Search, offset 212h → 202h |
| Search | F2 / F4 / F5 / F6 / F7 | Text | Ctrl+F8 Down Down Enter F7 | F6 | updates the screen |
| Search | F2 / F4 / F5 / F6 / F7 | Code | F7 | F7 | updates the screen |
| Search | F8 / F9 / Alt+S / Alt+Shift+S | Hex | F7 9 0 Enter Esc Esc F7 | F8 | closes Search, offset 200h → 202h |
| Search | F8 / F9 / Alt+S / Alt+Shift+S | Hex | F7 | F9 | updates the screen |
| Search | F8 / F9 / Alt+S / Alt+Shift+S | Text | F7 | Alt+s | updates the screen |
| Search | F8 / F9 / Alt+S / Alt+Shift+S | Code | F7 | Alt+S | updates the screen |
| Hex / Code view | F8 | Hex |  | F8 | opens header panel |
| Hex / Code view | F8 | Code |  | F8 | opens header panel |
| Text view | F8 / Alt+F8 | Text |  | F8 | opens table chooser |
| Text view | F8 / Alt+F8 | Text |  | Alt+F8 | opens table chooser |
| Hex / Code view or edit | Alt+F8 | Hex |  | Alt+F8 | opens table chooser |
| Hex / Code view or edit | Alt+F8 | Code |  | Alt+F8 | opens table chooser |
| Hex / Code view or edit | Alt+F8 | HexEdit |  | Alt+F8 | opens table chooser |
| PE header | F5 / F6 / F7 / F9 | Hex | Up F8 | F5 | closes header panel, offset 1F0h → 200h |
| PE header | F5 / F6 / F7 / F9 | Hex | F8 | F6 | updates the screen |
| PE header | F5 / F6 / F7 / F9 | Hex | F8 | F7 | updates the screen |
| PE header | F5 / F6 / F7 / F9 | Hex | F8 | F9 | updates the screen |
| Code | Default labels 1–9, A–Z / 0 | Code |  | 1 | offset 200h → 206h |
| Code | Default labels 1–9, A–Z / 0 | Code | 1 | 0 | offset 206h → 200h |
| View | Backspace | Hex |  | Backspace | offset 200h → 0h |
| View | + / - | Hex |  | + | updates the screen |
| View | + / - | Hex | + Down | - | offset 210h → 200h |
| View / edit | Alt+S | Hex |  | Alt+s | opens save display |
| View / edit | Alt+S | HexEdit |  | Alt+s | opens save display |
| View | Alt+1…8 / Alt+Minus / Alt+0 | Hex | + Down | Alt+1 | offset 210h → 200h |
| View | Alt+1…8 / Alt+Minus / Alt+0 | Hex | + | Alt+- | updates the screen |
| View | Alt+1…8 / Alt+Minus / Alt+0 | Hex | + | Alt+0 | updates the screen |
| Code | Ctrl+F1 / Shift+F1 | Code |  | Ctrl+F1 | updates the screen |
| Code | Ctrl+F1 / Shift+F1 | Code |  | Shift+F1 | updates the screen |
| Code | / | Code | Down | / | changes what Up shows: offset 200h → 201h |
| Hex / Code view | * / [ / ] | Hex |  | * | marking |
| Hex / Code view | * / [ / ] | HexBlock | Right | [ | offset 204h → 200h |
| Hex / Code view | * / [ / ] | HexBlock | [ | ] | offset 200h → 203h |
| Hex / Code view | * / [ / ] | CodeBlock |  | [ | offset 203h → 200h |
| Hex / Code view | Ctrl+* or Ctrl+K / Alt+* | Hex |  | Ctrl+* | block 0h, 1024 bytes |
| Hex / Code view | Ctrl+* or Ctrl+K / Alt+* | Hex |  | Ctrl+k | block 0h, 1024 bytes |
| Hex / Code view | Ctrl+* or Ctrl+K / Alt+* | HexBlock | Right | Alt+* | block 200h, 5 bytes |
| Blocks | Insert | HexBlock |  | Insert | updates the screen |
| Blocks | F2 / Ctrl+F2 | HexBlock |  | F2 | opens Write block |
| Blocks | F2 / Ctrl+F2 | HexBlock |  | Ctrl+F2 | opens Read block |
| Blocks | Alt+F2 | HexBlock |  | Alt+F2 | opens fill pattern |
| Code, no block | Alt+F2 | CodeEdit |  | Alt+F2 | bytes changed |
| Blocks | Shift+F2/F5/F6 | HexBlock |  | Shift+F2 | opens resize confirmation |
| Blocks | Shift+F2/F5/F6 | HexBlock |  | Shift+F5 | opens block transfer confirmation |
| Blocks | Shift+F2/F5/F6 | HexBlock |  | Shift+F6 | opens block transfer confirmation |
| Hex / Decode view | F12 / Shift+F12 / ; | Hex |  | F12 | opens Names |
| Hex / Decode view | F12 / Shift+F12 / ; | Code |  | Shift+F12 | opens Names |
| Hex / Decode view | F12 / Shift+F12 / ; | Code |  | ; | opens Names |
| Hex view | Alt+M / Alt+N | Hex |  | Alt+m | opens Names |
| Hex view | Alt+M / Alt+N | Hex | Alt+m Up Up Up Up Enter Up | Alt+n | offset 1F0h → 200h |
| View | Ctrl+F10 | Hex |  | Ctrl+F10 | opens state file prompt |
| View | Alt+= | Hex |  | Alt+= | opens Calculator |
| View | Ctrl+. / Ctrl+- | Hex |  | Ctrl+. | updates the screen |
| View | Ctrl+. / Ctrl+- | Hex |  | Ctrl+- | opens macro list |
| View | F11 | Hex |  | F11 | opens Extensions |
| View | F9 / Tab | Hex |  | F9 | runs BrowseFiles |
| View | F9 / Tab | Hex |  | Tab | runs NavigateFile |
| View | Esc / F10 | Hex |  | Esc | quits, opening time |
| View | Esc / F10 | Hex |  | F10 | quits, current time |
