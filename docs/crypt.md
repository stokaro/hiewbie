# Crypt programs

hiewbie implements the register-based Crypt language documented for HIEW 8.63.
The interpreter reads a bounded snapshot of logical file bytes, including
pending edits. It decodes its own instruction types and produces a byte buffer.
See the [H14 reference inventory and Windows observations](reference/hiew-8.63.md#h14-crypt-programs).

## Run a program

- In Hex or Code view, finish a block mark and press **Alt+F3 CryBlk**. The
  completed mark is the input range.
- In Hex or Code edit mode, **F7 Crypt** opens the window when no program is
  set. With a program, F7 previews one value of the selected width at the
  cursor. **Ctrl+F7 CrySet** opens the same window without a run.
- All three commands open the HIEW window: 60 columns wide and as tall as the
  screen allows, titled with the unit and direction such as `[ Byte/Forward ]`.
  The left column numbers the program lines, followed by an empty line for the
  next instruction. An arrow marks the line where the next run starts. The
  right column shows RAX to R15 as the last applied run left them.
- Select a line with the arrow keys, **Home**, **End**, **PgUp** and **PgDn**.
  Typing a character or pressing **Enter** opens a one-line instruction field
  over the list. Enter in the field stores the line and moves to the next one,
  and Esc closes the field. **Insert** adds a line after the selected one and
  **Delete** removes it. Plus and Minus do nothing yet; HIEW moves the start
  line with them and traces one instruction with F11
  ([#937](https://github.com/stokaro/hiewbie/issues/937)).
- Program paste in the list accepts up to 16 KiB of UTF-8, normalizes CRLF to
  LF, allows tabs, and inserts the lines before the selected one. The field
  accepts one line. Paste preserves the program on rejection.
- **F2** cycles Byte, Word, Dword, and Qword. **F3** switches between forward and
  backward traversal. **F4** clears the program and interpreter state. **F5**
  clears the registers. **F6 GoErr** selects the line of the last syntax or
  execution error for the current program. Blank lines and comments stay in
  place. Editing the program or changing the parameters clears the previous
  instruction diagnostic. **F7 Exit** keeps the program and closes Crypt and
  CrySet. In CryBlk it previews the block.
- The window has no offset or length field. Crypt reads the unit at the cursor
  and CryBlk the marked block. For another range, mark it and press Alt+F3.
- **F1** opens Help for the current Crypt page. Select a command with the
  arrow keys and press **Space** to run its function-key action. In the
  program list, F9 opens Store. In a preview, F9 opens Export. Esc dismisses
  Help and keeps the selection, field, or preview. Clipboard data is ignored
  while Help is open.
- Use **F9 Store** to write the program to a new file, and **F10 Load** to
  restore it. The program, width, and direction also carry across Crypt windows
  and file switches in the same hiewbie session.
- Press **Esc** during progress to cancel, or from the completed preview to
  return to the program. The preview shows the beginning of the output in
  file order. **F9 Export** writes the complete output to a new destination.
  The source path, its aliases, and other existing paths cannot be replaced
  with Store or Export.
- Press **Enter Apply** on a completed preview to stage the entire result as
  one edit. Use **Ctrl+Z** and **Ctrl+Y** to undo and redo it. The ordinary
  **F9 Update** command persists pending edits. Read-only sessions can preview
  and export a marked block. Apply requires a writable editor session.

## Language inventory

One case-insensitive instruction occupies a line, with comma-separated
operands. Blank lines and comments starting with `;` are ignored, including
when numbering instructions. Operands are registers and integer immediates.
Integers use hex by default. hiewbie also accepts a hex `0x` prefix or `h`
suffix, a decimal `t` suffix, and an optional minus sign. `LOOP` targets are
positive decimal instruction numbers.

| Family | Forms and effects |
| --- | --- |
| Transfer and exchange | `MOV r,r` and `MOV r,imm` replace the destination. `XCHG r,r` swaps both register values. |
| Arithmetic | `ADD r,r/imm`, `SUB r,r/imm`, and `NEG r` wrap at the destination width. |
| Bit operations | `XOR r,r/imm`, `AND r,r/imm`, and `OR r,r/imm` operate at the destination width. |
| Rotations | `ROL r,r/imm` and `ROR r,r/imm` reduce the count modulo the width in bits. |
| Unsigned multiply and divide | `MUL r/imm` multiplies full RAX and keeps the low 64 bits in RAX. `DIV r/imm` divides full RAX, stores the quotient in RAX, and stores the remainder in RDX. |
| Unit loop | `LOOP line` emits the selected accumulator width, advances one input unit, and resumes at that instruction. Reaching the end of the program has the same effect as `LOOP 1`. |

Two-register forms require equal operand widths. The 16 virtual registers
offer the following aliases. Partial writes preserve the other bits of the
underlying register, including the upper half after a 32-bit write.

| Width | Aliases |
| --- | --- |
| 8 | AL, CL, DL, BL, AH, CH, DH, BH, SPL, BPL, SIL, DIL, R8B–R15B |
| 16 | AX, CX, DX, BX, SP, BP, SI, DI, R8W–R15W |
| 32 | EAX, ECX, EDX, EBX, ESP, EBP, ESI, EDI, R8D–R15D |
| 64 | RAX, RCX, RDX, RBX, RSP, RBP, RSI, RDI, R8–R15 |

Each little-endian input unit is loaded into AL, AX, EAX, or RAX. Its output
comes from the same alias. Backward traversal starts at the last complete unit
and writes each output at its original offset. Register state carries between
units and successful Apply operations in the current document. A repeat of the
same program resumes at the loop target. A different program starts at line 1.
Preview, cancel, and errors do not advance the committed interpreter state.
Edit-mode Crypt moves to the next unit in the chosen direction after Apply.

For example, the following Byte program turns input `00 55 AA 15` into
`BA 10 0F 90`.

```text
XOR AL,55
ROL AL,1
ADD AL,10
LOOP 1
```

Store writes the observed `[HiewCrypt 7.40]` header with width and direction
directives and CRLF line endings. Load accepts this format, the older
`[HiewCrypt 6.70]` header, and plain UTF-8 Crypt source with default parameters.
It validates the entire program before replacing the draft.

## Bounds and diagnostics

A job accepts 1 byte to 64 KiB of input and produces the same number of output
bytes. The range must fit the current logical file and contain an integral
number of input units. Source is limited to 16 KiB and 256 instructions.
Execution is limited to 1,048,576 virtual instructions per job, with a
cancellation boundary at least every 1,024 virtual instructions. Every legal
`LOOP` consumes an input unit, so programs have no unbounded jump.

Malformed instructions, mismatched widths, unknown opcodes, invalid loop
targets, and memory operands report a checked error. Divide by zero and budget
exhaustion also identify the instruction and input offset. A stale document
revision invalidates Apply. Failed, canceled, or unapplied jobs preserve source
bytes, pending edits, and undo/redo history. A successful export creates a new
file without changing the open document.

Apply, cancel, and progress are hiewbie transaction controls. The original
workflow applies the transform directly. The shared editor owns the bounded
execution and transaction. Each frontend owns file selection and prompts.

## Browser workflow

The browser exposes **Edit → Transform selected block** in Hex and Decode view
with a completed mark. In edit mode, **Edit → Transform value at cursor**
previews the configured value at the cursor. **Edit → Crypt settings** opens
the program, width, and direction controls. The F7, Ctrl+F7, and Alt+F3 routes
are available when the browser delivers those keys.

The worker processes the same interpreter in bounded steps. Cancel returns to
the draft with the transaction unchanged. Apply stages one undoable overwrite.
Load selects a local UTF-8 Crypt program. Program and preview exports create
separate downloads. Save or download a patched copy through the editor's
normal action after applying a preview.

## Verification

- [Known vectors and transaction tests](../crates/hiewbie-core/src/transform/tests.rs)
  cover the inventory, both directions, repeated edit-mode runs, the saved
  format, revision changes, limits, and unchanged bytes on failure.
- The [Crypt fuzz handler](../fuzz/replay/src/crypt.rs) exercises arbitrary
  programs and settings, bounded output, and a generated XOR round trip on the
  same core used by the native and WebAssembly replay harnesses.
- [Native PTY smoke](../scripts/pty_smoke.py) covers key dispatch, entry, load
  and store, preview, cancel, Apply, undo/redo, save, reopen, and read-only export.
