use super::*;
use crate::{
    Command, Document, Editor, Error, FileOffset, MemorySource, TransformAction, formats::FileRange,
};

fn bytes(execution: &mut TransformExecution) -> Result<Vec<u8>, TransformError> {
    for _ in 0..=MAX_TRANSFORM_STEPS / STEPS_PER_SLICE {
        if execution.advance()? {
            return Ok(execution.output().unwrap().to_vec());
        }
    }
    panic!("execution outlived its budget");
}

fn execute(
    source: &str,
    width: TransformWidth,
    direction: TransformDirection,
    input: &[u8],
) -> Vec<u8> {
    let program = TransformProgram::parse(source).unwrap();
    let mut execution = TransformExecution::new(program, width, direction, input.to_vec()).unwrap();
    bytes(&mut execution).unwrap()
}

#[test]
fn golden_crypt_operations() {
    use TransformDirection::Forward;
    use TransformWidth::{Byte, Dword, Qword, Word};

    for (source, width, input, expected) in [
        (
            "XOR AL,55\nROL AL,1\nADD AL,10\nLOOP 1",
            Byte,
            &[0x00, 0x55, 0xAA, 0x15][..],
            &[0xBA, 0x10, 0x0F, 0x90][..],
        ),
        (
            "MOV CX,4\nROR AX,CX\nSUB AX,1\nLOOP 1",
            Word,
            &[0x01, 0x80],
            &[0xFF, 0x17],
        ),
        (
            "MOV ECX,0FFFF0000\nAND EAX,ECX\nOR EAX,0000005A\nLOOP 1",
            Dword,
            &[0xEF, 0xCD, 0xAB, 0x89],
            &[0x5A, 0, 0xAB, 0x89],
        ),
        (
            "MOV R8,RAX\nXCHG R8,R9\nXCHG RAX,R9\nNEG RAX",
            Qword,
            &[1, 0, 0, 0, 0, 0, 0, 0],
            &[0xFF; 8],
        ),
        (
            "MOV AX,101\nMUL 2\nDIV 3\nXCHG AL,DL\nNEG AL\nLOOP 1",
            Byte,
            &[0],
            &[0xFF],
        ),
        (
            "MOV RCX,3\nMUL RCX\nDIV RCX",
            Qword,
            &[2, 0, 0, 0, 0, 0, 0, 0],
            &[2, 0, 0, 0, 0, 0, 0, 0],
        ),
        ("MOV AH,AA\nXOR AL,AH\nXCHG AL,AH", Byte, &[0x11], &[0xAA]),
        ("MOV R8B,11\nMOV AL,R8B\nLOOP 1", Byte, &[0], &[0x11]),
        (
            "MOV EAX,FFFFFFFF\nADD EAX,1",
            Dword,
            &[1, 2, 3, 4],
            &[0, 0, 0, 0],
        ),
    ] {
        assert_eq!(execute(source, width, Forward, input), expected, "{source}");
    }
}

#[test]
fn loops_restart_at_one_based_target_and_carry_registers_in_both_directions() {
    let source = "MOV BL,20\nADD BL,1\nMOV AL,BL\nLOOP 2";
    assert_eq!(
        execute(
            source,
            TransformWidth::Byte,
            TransformDirection::Forward,
            &[0; 4]
        ),
        [0x21, 0x22, 0x23, 0x24]
    );
    assert_eq!(
        execute(
            source,
            TransformWidth::Byte,
            TransformDirection::Backward,
            &[0; 4]
        ),
        [0x24, 0x23, 0x22, 0x21]
    );
    assert_eq!(
        execute(
            "ADD AL,1",
            TransformWidth::Byte,
            TransformDirection::Forward,
            &[0, 1, 2]
        ),
        [1, 2, 3]
    );
    assert_eq!(
        execute(
            "LOOP 1",
            TransformWidth::Word,
            TransformDirection::Forward,
            &[1, 2, 3, 4]
        ),
        [1, 2, 3, 4]
    );
}

#[test]
fn reference_file_format_round_trips_width_and_direction() {
    let text = "[HiewCrypt 7.40]\r\n.Word\r\n.Backward\r\nXOR AL,55\r\nLOOP 1\r\n";
    let settings = TransformSource::load(text).unwrap();
    assert_eq!(settings.width, TransformWidth::Word);
    assert_eq!(settings.direction, TransformDirection::Backward);
    assert_eq!(settings.source, "XOR AL,55\nLOOP 1");
    assert_eq!(settings.store().unwrap(), text);
    assert!(TransformSource::load("[HiewCrypt 7.40]\n.Byte\n.Word\nNEG AL").is_err());
    assert!(TransformSource::load("[HiewCrypt 9.99]\nNEG AL").is_err());
}

#[test]
fn resource_and_program_errors_never_expose_partial_output() {
    for (source, diagnostic) in [
        ("JMP 1", "Unsupported Crypt opcode"),
        ("MOV AL,[RAX]", "Memory operands are unavailable"),
        ("MOV [RAX],AL", "Expected a Crypt register"),
        ("ROL RAX,CL", "Register widths must match"),
        ("XCHG AL,42", "requires two registers"),
        ("LOOP 0", "positive decimal line number"),
        ("LOOP 2", "outside the program"),
        ("LOOP 184467440737095516160", "positive decimal line number"),
    ] {
        assert!(
            TransformProgram::parse(source)
                .unwrap_err()
                .to_string()
                .contains(diagnostic),
            "{source}"
        );
    }
    assert!(TransformProgram::parse(&"NEG AL\n".repeat(257)).is_err());
    assert!(TransformProgram::parse(&" ".repeat(MAX_TRANSFORM_SOURCE + 1)).is_err());
    let mut divides = TransformExecution::new(
        TransformProgram::parse("MOV BL,AL\nDIV BL\nLOOP 1").unwrap(),
        TransformWidth::Byte,
        TransformDirection::Forward,
        vec![1, 0],
    )
    .unwrap();
    let failure = bytes(&mut divides).unwrap_err().to_string();
    assert!(failure.contains("Line 2: Input +0x1: Division by 0"));
    assert!(divides.output().is_none());
    assert!(divides.advance().is_err());

    let program = TransformProgram::parse(&format!("{}LOOP 1", "ADD AL,1\n".repeat(17))).unwrap();
    let mut costly = TransformExecution::new(
        program.clone(),
        TransformWidth::Byte,
        TransformDirection::Forward,
        vec![0; MAX_TRANSFORM_BYTES],
    )
    .unwrap();
    assert!(
        bytes(&mut costly)
            .unwrap_err()
            .to_string()
            .contains("instruction budget")
    );
    assert!(costly.output().is_none());
    assert!(
        TransformExecution::new(
            program.clone(),
            TransformWidth::Byte,
            TransformDirection::Forward,
            vec![0; MAX_TRANSFORM_BYTES + 1]
        )
        .is_err()
    );
    assert!(
        TransformExecution::new(
            program,
            TransformWidth::Qword,
            TransformDirection::Forward,
            vec![0; 7]
        )
        .is_err()
    );
}

fn contents(editor: &mut Editor<MemorySource>) -> [u8; 4] {
    let mut bytes = [0; 4];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut bytes)
        .unwrap();
    bytes
}

#[test]
fn editor_preview_failures_cancel_stale_and_read_only_preserve_transactions() {
    let range = FileRange {
        offset: FileOffset::new(1),
        len: 2,
    };
    let width = TransformWidth::Byte;
    let direction = TransformDirection::Forward;
    let program = TransformProgram::parse("ADD AL,1\nLOOP 1").unwrap();
    let mut editor = Editor::new(
        Document::new(MemorySource::new(vec![10, 20, 30, 40])),
        false,
    );
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::WriteByte(99)).unwrap();
    let generation = editor.document().generation();
    editor
        .start_transform(
            TransformAction::Value,
            range,
            program.clone(),
            width,
            direction,
        )
        .unwrap();
    assert!(editor.apply_transform().is_err());
    assert!(editor.advance_transform().unwrap());
    assert_eq!(editor.transform_output(), Some(&[21, 31][..]));
    assert_eq!(contents(&mut editor), [99, 20, 30, 40]);
    editor.cancel_transform();
    editor
        .start_transform(
            TransformAction::Value,
            range,
            TransformProgram::parse("DIV 0").unwrap(),
            width,
            direction,
        )
        .unwrap();
    assert!(editor.advance_transform().is_err());
    assert_eq!(editor.document().generation(), generation);
    assert_eq!(contents(&mut editor), [99, 20, 30, 40]);

    editor
        .start_transform(
            TransformAction::Value,
            range,
            program.clone(),
            width,
            direction,
        )
        .unwrap();
    assert!(editor.advance_transform().unwrap());
    editor.dispatch(Command::Undo).unwrap();
    assert!(editor.transform_output().is_none());
    assert!(editor.apply_transform().is_err());
    editor.dispatch(Command::Redo).unwrap();
    editor.cancel_transform();

    editor
        .start_transform(
            TransformAction::Value,
            range,
            program.clone(),
            width,
            direction,
        )
        .unwrap();
    assert!(editor.advance_transform().unwrap());
    editor.apply_transform().unwrap();
    assert_eq!(contents(&mut editor), [99, 21, 31, 40]);
    assert_eq!(editor.document().source().as_slice(), [10, 20, 30, 40]);
    editor.dispatch(Command::Undo).unwrap();
    assert_eq!(contents(&mut editor), [99, 20, 30, 40]);
    editor.dispatch(Command::Redo).unwrap();
    assert_eq!(contents(&mut editor), [99, 21, 31, 40]);

    let mut read_only = Editor::new(Document::new(MemorySource::new(vec![10, 20, 30, 40])), true);
    read_only.dispatch(Command::SelectFileBlock(range)).unwrap();
    read_only
        .start_transform(TransformAction::Block, range, program, width, direction)
        .unwrap();
    assert!(read_only.advance_transform().unwrap());
    assert_eq!(read_only.transform_output(), Some(&[21, 31][..]));
    assert!(matches!(read_only.apply_transform(), Err(Error::ReadOnly)));
    assert_eq!(contents(&mut read_only), [10, 20, 30, 40]);
}

#[test]
fn sequential_crypt_applies_commit_registers_and_advance_the_cursor() {
    let mut editor = Editor::new(Document::new(MemorySource::new(vec![0; 4])), false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let program = TransformProgram::parse("ADD BL,1\nMOV AL,BL\nLOOP 1").unwrap();
    let width = TransformWidth::Byte;
    for expected in [1, 2, 3] {
        let range = editor
            .transform_range(TransformAction::Value, width)
            .unwrap()
            .unwrap();
        editor
            .start_transform(
                TransformAction::Value,
                range,
                program.clone(),
                width,
                TransformDirection::Forward,
            )
            .unwrap();
        assert!(editor.advance_transform().unwrap());
        assert_eq!(editor.transform_output(), Some(&[expected][..]));
        editor.cancel_transform();
        editor
            .start_transform(
                TransformAction::Value,
                range,
                program.clone(),
                width,
                TransformDirection::Forward,
            )
            .unwrap();
        assert!(editor.advance_transform().unwrap());
        assert_eq!(editor.transform_output(), Some(&[expected][..]));
        editor.apply_transform().unwrap();
    }
    assert_eq!(contents(&mut editor), [1, 2, 3, 0]);
    assert_eq!(editor.cursor(), FileOffset::new(3));
}

#[test]
fn edit_crypt_resumes_the_same_loop_after_committing_one_unit() {
    let mut editor = Editor::new(Document::new(MemorySource::new(vec![0, 0, 0, 9])), false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let width = TransformWidth::Byte;
    let program = TransformProgram::parse("ADD BL,1\nMOV AL,BL\nLOOP 2").unwrap();
    for _ in 0..3 {
        let range = editor
            .transform_range(TransformAction::Value, width)
            .unwrap()
            .unwrap();
        editor
            .start_transform(
                TransformAction::Value,
                range,
                program.clone(),
                width,
                TransformDirection::Forward,
            )
            .unwrap();
        assert!(editor.advance_transform().unwrap());
        editor.apply_transform().unwrap();
    }
    assert_eq!(contents(&mut editor), [1, 1, 1, 9]);
}

#[test]
fn applied_crypt_reports_its_registers_and_the_next_start_line() {
    let mut editor = Editor::new(Document::new(MemorySource::new(vec![0; 4])), false);
    editor.dispatch(Command::BeginEdit).unwrap();
    let source = "; counter\nADD BL,1\n\nMOV AL,BL\nLOOP 2";
    assert_eq!(editor.transform_registers(), [0; 16]);
    assert_eq!(editor.transform_start_line(source), 1);
    assert_eq!(editor.transform_start_line(""), 0);
    let width = TransformWidth::Byte;
    let program = TransformProgram::parse(source).unwrap();
    for _ in 0..2 {
        let range = editor
            .transform_range(TransformAction::Value, width)
            .unwrap()
            .unwrap();
        editor
            .start_transform(
                TransformAction::Value,
                range,
                program.clone(),
                width,
                TransformDirection::Forward,
            )
            .unwrap();
        assert!(editor.advance_transform().unwrap());
        editor.apply_transform().unwrap();
    }
    let mut registers = [0; 16];
    // The first run adds 1 to BL; the second resumes at MOV AL,BL.
    registers[0] = 1;
    registers[3] = 1;
    assert_eq!(editor.transform_registers(), registers);
    assert_eq!(editor.transform_start(), 1);
    assert_eq!(editor.transform_start_line(source), 3);
    // As in HIEW 8.63 the start is a position in the program, so another
    // program keeps it. Comments hold no instruction and move with it.
    assert_eq!(
        editor.transform_start_line("ADD BL,1\nMOV AL,BL\nLOOP 2"),
        1
    );
    assert_eq!(
        editor.transform_start_line("ADD BL,2\n; two\nMOV AL,BL\nLOOP 2"),
        2
    );
    editor.reset_transform();
    assert_eq!(editor.transform_registers(), [0; 16]);
    assert_eq!(editor.transform_start(), 0);
    assert_eq!(editor.transform_start_line(source), 1);
}

/// Trace `source` once and return the registers that the window shows:
/// RAX, RBX, and the start line.
fn trace(editor: &mut Editor<MemorySource>, source: &str) -> (u64, u64, usize) {
    editor
        .trace_transform(&TransformProgram::parse(source).unwrap())
        .unwrap();
    let registers = editor.transform_registers();
    (
        registers[0],
        registers[3],
        editor.transform_start_line(source),
    )
}

/// HIEW 8.63 F11 runs one instruction on the registers. It neither loads the
/// unit at the cursor into AL nor stores AL, and LOOP only moves the start.
/// The 80x25 replay of `ADD BL,1`, `XOR AL,55`, `LOOP 2` at offset 1 showed
/// these registers and arrows, and the file and cursor stayed as they were.
#[test]
fn trace_runs_one_instruction_on_the_registers_without_the_file() {
    let source = "ADD BL,1\nXOR AL,55\nLOOP 2";
    let mut editor = Editor::new(Document::new(MemorySource::new(vec![0, 1, 2, 3])), false);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor.dispatch(Command::Goto(FileOffset::new(1))).unwrap();
    let steps: Vec<_> = (0..6).map(|_| trace(&mut editor, source)).collect();
    assert_eq!(
        steps,
        [
            (0, 1, 1),
            (0x55, 1, 2),
            (0x55, 1, 1),
            (0, 1, 2),
            (0, 1, 1),
            (0x55, 1, 2),
        ]
    );
    assert_eq!(contents(&mut editor), [0, 1, 2, 3]);
    assert!(!editor.document().is_dirty());
    assert_eq!(editor.cursor(), FileOffset::new(1));

    // F7 then continues from the traced start with the traced registers:
    // it loads the unit, runs LOOP 2 and stores it unchanged.
    let width = TransformWidth::Byte;
    let range = editor
        .transform_range(TransformAction::Value, width)
        .unwrap()
        .unwrap();
    let program = TransformProgram::parse(source).unwrap();
    editor
        .start_transform(
            TransformAction::Value,
            range,
            program,
            width,
            TransformDirection::Forward,
        )
        .unwrap();
    assert!(editor.advance_transform().unwrap());
    editor.apply_transform().unwrap();
    assert_eq!(contents(&mut editor), [0, 1, 2, 3]);
    assert_eq!(editor.cursor(), FileOffset::new(2));
    let registers = editor.transform_registers();
    assert_eq!((registers[0], registers[3]), (1, 1));
    assert_eq!(editor.transform_start_line(source), 1);
}

/// After the last instruction without a LOOP the start stays there; a
/// division by zero leaves the registers and the start; and past the
/// program, after a deletion, Trace does nothing.
#[test]
fn trace_stops_at_the_last_instruction_and_on_an_error() {
    let mut editor = Editor::new(Document::new(MemorySource::new(vec![0; 4])), false);
    let source = "ADD BL,1\nXOR AL,55";
    assert_eq!(trace(&mut editor, source), (0, 1, 1));
    assert_eq!(trace(&mut editor, source), (0x55, 1, 1));
    assert_eq!(trace(&mut editor, source), (0, 1, 1));

    editor.reset_transform();
    let source = "MOV AL,7\nMOV BL,0\nDIV BL\nLOOP 1";
    let divide = TransformProgram::parse(source).unwrap();
    assert_eq!(trace(&mut editor, source), (7, 0, 1));
    assert_eq!(trace(&mut editor, source), (7, 0, 2));
    for _ in 0..2 {
        let error = editor.trace_transform(&divide).unwrap_err();
        let Error::Transform(error) = error else {
            panic!("{error:?}");
        };
        assert_eq!(error.reason(), "Division by 0");
        assert_eq!(error.to_string(), "Line 3: Division by 0");
        assert_eq!(error.source_line(source), Some(2));
        assert_eq!(editor.transform_registers()[0], 7);
        assert_eq!(editor.transform_start(), 2);
    }

    // Delete the last line while the start is on it.
    let source = "ADD BL,1\nXOR AL,55\nLOOP 2";
    editor.reset_transform();
    editor.next_transform_start(source);
    editor.next_transform_start(source);
    let shorter = "ADD BL,1\nXOR AL,55";
    assert_eq!(editor.transform_start_line(shorter), 2);
    assert_eq!(trace(&mut editor, shorter), (0, 0, 2));
    // A run from there stores the unit unchanged and starts over.
    let width = TransformWidth::Byte;
    editor.dispatch(Command::BeginEdit).unwrap();
    let range = editor
        .transform_range(TransformAction::Value, width)
        .unwrap()
        .unwrap();
    editor
        .document_mut()
        .overwrite(FileOffset::new(0), &[9])
        .unwrap();
    editor
        .start_transform(
            TransformAction::Value,
            range,
            TransformProgram::parse(shorter).unwrap(),
            width,
            TransformDirection::Forward,
        )
        .unwrap();
    assert!(editor.advance_transform().unwrap());
    assert_eq!(editor.transform_output(), Some(&[9][..]));
    editor.apply_transform().unwrap();
    assert_eq!(editor.transform_registers()[0], 9);
    assert_eq!(editor.transform_start(), 0);
}

/// Plus and Minus move the start one instruction and stop at the first and
/// the last; Minus from past the end returns to the last. Blank and comment
/// lines hold no instruction, so the arrow skips them, and LOOP n counts
/// instructions.
#[test]
fn moving_the_start_skips_comments_and_stops_at_the_ends() {
    let mut editor = Editor::new(Document::new(MemorySource::new(vec![0; 4])), false);
    let source = "; counter\nADD BL,1\n\nXOR AL,55 ; mask\nLOOP 2";
    let mut lines = vec![editor.transform_start_line(source)];
    for _ in 0..3 {
        editor.next_transform_start(source);
        lines.push(editor.transform_start_line(source));
    }
    for _ in 0..3 {
        editor.previous_transform_start(source);
        lines.push(editor.transform_start_line(source));
    }
    assert_eq!(lines, [1, 3, 4, 4, 3, 1, 1]);

    // LOOP 2 goes to the second instruction, not to the comment on line 2.
    editor.next_transform_start(source);
    editor.next_transform_start(source);
    assert_eq!(trace(&mut editor, source), (0, 0, 3));
    assert_eq!(trace(&mut editor, source), (0x55, 0, 4));

    // An empty program keeps the arrow on its first line.
    editor.reset_transform();
    editor.next_transform_start("; only a comment");
    assert_eq!(editor.transform_start(), 0);
    editor.previous_transform_start("");
    assert_eq!(editor.transform_start_line(""), 0);

    // Past the end Plus stays and Minus returns to the last instruction.
    for _ in 0..3 {
        editor.next_transform_start("NEG AL\nNEG AL\nNEG AL\nNEG AL");
    }
    let shorter = "ADD BL,1\nXOR AL,55";
    assert_eq!(editor.transform_start_line(shorter), 3);
    editor.next_transform_start(shorter);
    assert_eq!(editor.transform_start(), 3);
    editor.previous_transform_start(shorter);
    assert_eq!(editor.transform_start(), 1);

    // Clearing the registers keeps the start; Clear returns it to line 1.
    editor.clear_transform_registers();
    assert_eq!(editor.transform_start(), 1);
    editor.reset_transform();
    assert_eq!(editor.transform_start(), 0);
}

/// Enter checks one line as HIEW 8.63 does. Blank and comment lines hold no
/// instruction and stay valid (CRY-01); a LOOP target is checked when the
/// program runs.
#[test]
fn check_line_accepts_instructions_comments_and_blank_lines() {
    for valid in ["", "   ", "; note", "add bl,1 ; inc", "XOR AL,55", "loop 9"] {
        assert!(check_line(valid).is_ok(), "{valid}");
    }
    for invalid in ["foo", "loop 0", "mov al,[bx]", "add al,bl,cl", "xchg al,1"] {
        assert!(check_line(invalid).is_err(), "{invalid}");
    }
    assert!(check_line(&"a".repeat(MAX_TRANSFORM_SOURCE + 1)).is_err());
}
