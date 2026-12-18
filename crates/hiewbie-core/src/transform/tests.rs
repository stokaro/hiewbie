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
    assert!(failure.contains("Line 2: Input +0x1: Division by zero"));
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
    assert_eq!(editor.transform_start_line(source), 3);
    // Comments do not change the program, another instruction does.
    assert_eq!(
        editor.transform_start_line("ADD BL,1\nMOV AL,BL\nLOOP 2"),
        1
    );
    assert_eq!(
        editor.transform_start_line("ADD BL,2\nMOV AL,BL\nLOOP 2"),
        0
    );
    editor.reset_transform();
    assert_eq!(editor.transform_registers(), [0; 16]);
    assert_eq!(editor.transform_start_line(source), 1);
}
