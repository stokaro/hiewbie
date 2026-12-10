# Crypt programs

hiewbie implements the register-based Crypt language documented for HIEW 8.63.
The interpreter reads a bounded snapshot of logical file bytes, including
pending edits. It decodes its own instruction types and produces a byte buffer.
See the [H14 reference inventory and Windows observations](reference/hiew-8.63.md#h14-crypt-programs).

## Run a program

- In Hex or Code view, finish a block mark and press **Alt+F3 CryBlk**. The
  completed mark supplies the initial file offset and length.
- In Hex or Code edit mode, **F7 Crypt** starts at the cursor with one value
  of the selected width and immediately previews it when a program is set.
  **Ctrl+F7 CrySet** edits the same program and parameters
  without starting a preview.
- Type or paste a program. **Enter** adds a program line. **Tab** cycles the
  program, file offset, and length in CryBlk and Crypt. Those fields use hex
  by default and accept a trailing `t` for decimal. Offsets refer to file bytes.
- Program paste accepts up to 16 KiB of UTF-8, normalizes CRLF to LF, and
  allows line feeds and tabs. A pasted offset or length is limited to 24 ASCII
  bytes. Paste preserves the draft on rejection and leaves Preview and Apply
  to their explicit controls.
- **F2** cycles Byte, Word, Dword, and Qword. **F3** switches between forward and
  backward traversal. **F4** clears the program and interpreter state. **F5**
  clears the registers. **F6 GoErr** moves the program caret to the last
  syntax or execution error for the current draft. Blank lines and comments
  stay in place. Editing the input or changing the parameters clears the
  previous instruction diagnostic. **F7** closes CrySet or starts a preview
  in CryBlk and Crypt.
- **F1** opens Help for the current Crypt form. Select a command with the
  arrow keys and press **Space** to run its function-key action. In a draft,
  F9 opens Store. In a preview, F9 opens Export. Esc dismisses Help and keeps
  the focused field, draft, or preview. Clipboard data is ignored while Help
  is open.
- Use **F9 Store** to write the program to a new file, and **F10 Load** to
  restore it. The program, width, and direction also carry across Crypt forms
  and file switches in the same hiewbie session. Each new form derives its
  default range from the current cursor or mark.
- Press **Esc** during progress to cancel, or from the completed preview to
  return to the draft. The preview shows the beginning of the output in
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
