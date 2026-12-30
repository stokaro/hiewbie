//! A decoder that needs a file of the user: its rows start at records of a
//! fixed size, and only a new file changes how they are read.

use std::sync::{Arc, Mutex};

use crate::formats::VirtualAddress;
use crate::instructions::{
    ContributedArchitecture, ContributedInstruction, ContributedName, ContributedStatus,
    DecodeMode, DecodeRequest, DecoderSetup, Decoders, StaticTarget, TargetKind,
};
use crate::{Command, Document, Editor, FileOffset, LiteralReplacement, MemorySource, ViewMode};

/// Words of the size that the file gives: `<bytes> <name>`. The first byte
/// `10h` jumps to the record with the number in the last byte.
struct Words {
    architectures: Vec<ContributedArchitecture>,
    /// What this version of the plugin puts in front of a number.
    prefix: &'static str,
    calls: Mutex<Vec<(u64, usize)>>,
}

fn name() -> ContributedName {
    ContributedName::parse_architecture("toy.words").unwrap()
}

impl Words {
    fn new(prefix: &'static str) -> Arc<Self> {
        Arc::new(Self {
            architectures: vec![ContributedArchitecture {
                name: name(),
                title: "Words".into(),
                version: 2,
                index: 0,
                longest: 8,
                alignment: 1,
                address_bits: 64,
                profiles: Vec::new(),
                machines: Vec::new(),
                odd: Vec::new(),
                elf_code: None,
                bundle: None,
                context: None,
                config: Some("Word size".into()),
                unit: 1,
                pointer_unit: 1,
                even: None,
            }],
            prefix,
            calls: Mutex::new(Vec::new()),
        })
    }
}

impl Decoders for Words {
    fn architectures(&self) -> &[ContributedArchitecture] {
        &self.architectures
    }

    fn configure(
        &self,
        _architecture: &ContributedArchitecture,
        file: &[u8],
    ) -> Result<DecoderSetup, String> {
        let text = std::str::from_utf8(file).map_err(|_| "not text")?;
        let (record, title) = text.split_once(' ').ok_or("no name")?;
        Ok(DecoderSetup {
            title: title.into(),
            record: record.parse().map_err(|_| "no number")?,
            state: format!("{}{record}", self.prefix).into_bytes(),
        })
    }

    fn decode(&self, request: &DecodeRequest<'_>) -> Result<Vec<ContributedInstruction>, String> {
        let records = request.records.ok_or("no file")?;
        let state = std::str::from_utf8(records.state).unwrap();
        let (prefix, record) = state.split_at(1);
        let record: usize = record.parse().unwrap();
        self.calls
            .lock()
            .unwrap()
            .push((records.first, request.bytes.len()));
        assert!(request.before.is_empty());
        assert_eq!(request.architecture.longest as usize, record);
        let mut rows = Vec::new();
        for (index, bytes) in request.bytes.chunks(record).take(request.count).enumerate() {
            let number = records.first + index as u64;
            let complete = bytes.len() == record;
            let mut targets = Vec::new();
            if complete && bytes[0] == 0x10 {
                let to = i64::from(bytes[record - 1]) - number as i64;
                let address = request.address.get() as i64 + (index as i64 + to) * record as i64;
                targets.push(StaticTarget {
                    kind: TargetKind::Jump,
                    address: VirtualAddress::new(address as u64),
                    odd: false,
                });
            }
            rows.push(ContributedInstruction {
                length: bytes.len(),
                status: if complete {
                    ContributedStatus::Decoded
                } else {
                    ContributedStatus::Truncated
                },
                text: if complete {
                    format!("{prefix}{number}")
                } else {
                    String::new()
                },
                delay_slot: None,
                operands: Vec::new(),
                targets,
            });
        }
        Ok(rows)
    }
}

/// Two bytes of a header, then words from offset 2.
const FILE: [u8; 12] = [
    0xaa, 0xbb, 0x01, 0x02, 0x03, 0x10, 0x00, 0x00, 0x04, 0x05, 0x06, 0x07,
];

fn editor(decoders: &Arc<Words>) -> Editor<MemorySource> {
    let mut editor = Editor::new(Document::new(MemorySource::new(FILE.to_vec())), false);
    editor.set_decoders(Some(decoders.clone()));
    editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
    editor.configure_decoder(name(), b"3 Three").unwrap();
    editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    editor
}

/// Offset, bytes and text of the rows from the cursor on.
fn rows(editor: &mut Editor<MemorySource>) -> Vec<(u64, usize, String)> {
    let rows = editor.code_rows(16).unwrap();
    rows.into_iter()
        .map(|row| {
            (
                row.offset.get(),
                row.instruction.length,
                row.instruction.text,
            )
        })
        .collect()
}

fn row(offset: u64, length: usize, text: &str) -> (u64, usize, String) {
    (offset, length, text.to_owned())
}

#[test]
fn rows_start_at_the_records_of_the_file() {
    let words = Words::new("W");
    let mut editor = editor(&words);
    let whole = [
        row(2, 3, "W0"),
        row(5, 3, "W1"),
        row(8, 3, "W2"),
        row(11, 1, "#TRUNC"),
    ];
    assert_eq!(rows(&mut editor), whole);
    let (setup, origin) = editor.decoder_setup(name()).unwrap();
    assert_eq!((setup.title.as_str(), setup.record), ("Three", 3));
    assert_eq!(origin, FileOffset::new(2));

    // Paging and seeking do not ask for the file again, and the cache serves
    // the rows that it has.
    for offset in [5, 8, 11] {
        editor
            .dispatch(Command::Goto(FileOffset::new(offset)))
            .unwrap();
        assert_eq!(rows(&mut editor)[0].0, offset);
    }
    assert_eq!(words.calls.lock().unwrap().len(), 1);

    // A place inside a record belongs to its row.
    for (offset, start) in [(0, 0), (1, 0), (2, 2), (4, 2), (6, 5), (11, 11)] {
        let start = FileOffset::new(start);
        assert_eq!(editor.bundle_row_start(FileOffset::new(offset)), start);
        assert_eq!(editor.bundle_start(FileOffset::new(offset)), start);
    }
    // A listing that starts there shows the rest of the record as bytes and
    // then goes on with the next record.
    editor.dispatch(Command::Goto(FileOffset::new(6))).unwrap();
    assert_eq!(
        rows(&mut editor),
        [
            row(6, 2, "db 0x00, 0x00 ; inside a record"),
            row(8, 3, "W2"),
            row(11, 1, "#TRUNC"),
        ]
    );
    // So do the bytes in front of record 0.
    editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
    let before = rows(&mut editor);
    assert_eq!(before[0], row(0, 2, "db 0xaa, 0xbb ; in front of record 0"));
    assert_eq!(before[1..], whole);
}

#[test]
fn stepping_goes_from_record_to_record() {
    let mut editor = editor(&Words::new("W"));
    let mut forward = vec![editor.cursor().get()];
    for _ in 0..3 {
        editor.dispatch(Command::MoveCode(1)).unwrap();
        forward.push(editor.cursor().get());
    }
    assert_eq!(forward, [2, 5, 8, 11]);
    let mut back = Vec::new();
    for _ in 0..4 {
        editor.dispatch(Command::MoveCode(-1)).unwrap();
        back.push(editor.cursor().get());
    }
    assert_eq!(back, [8, 5, 2, 0]);
}

#[test]
fn a_jump_leads_to_its_record() {
    let mut editor = editor(&Words::new("W"));
    let _ = editor.code_rows(16).unwrap();
    editor.dispatch(Command::FollowBranch(1)).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(2));
    editor.dispatch(Command::ReturnBranch).unwrap();
    assert_eq!(editor.cursor(), FileOffset::new(2));
}

#[test]
fn a_refused_file_leaves_everything_as_it_was() {
    let mut editor = editor(&Words::new("W"));
    let whole = rows(&mut editor);
    editor.dispatch(Command::Goto(FileOffset::new(5))).unwrap();
    let too_long = vec![b'1'; 60 * 1024 + 1];
    for (file, reason) in [
        (&b"three"[..], "no name"),
        (b"9 Nine", "a record has 1 byte to the declared longest"),
        (b"0 Zero", "a record has 1 byte to the declared longest"),
        (b"2 ", "a name of 1 to 60 printable characters"),
        (&too_long, "the file has more than 60 KiB"),
    ] {
        let error = editor.configure_decoder(name(), file).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
    }
    editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
    assert_eq!(rows(&mut editor), whole);

    // A decoder without a config= line takes no file.
    let other = ContributedName::parse_architecture("toy.other").unwrap();
    let error = editor.configure_decoder(other, b"3 Three").unwrap_err();
    assert!(error.to_string().contains("no loaded extension decodes"));
}

#[test]
fn another_file_starts_at_the_cursor_and_replaces_the_first_one() {
    let mut editor = editor(&Words::new("W"));
    editor.dispatch(Command::Goto(FileOffset::new(3))).unwrap();
    editor.configure_decoder(name(), b"4 Four").unwrap();
    assert_eq!(
        rows(&mut editor),
        [row(3, 4, "W0"), row(7, 4, "W1"), row(11, 1, "#TRUNC")]
    );
    // Another decoder and back needs no file.
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
        .unwrap();
    assert_ne!(rows(&mut editor)[0].2, "W0");
    let words = Some(DecodeMode::Contributed(name()));
    editor.dispatch(Command::SetDecodeMode(words)).unwrap();
    assert_eq!(rows(&mut editor)[0], row(3, 4, "W0"));
}

#[test]
fn an_edit_and_its_undo_change_the_rows() {
    let mut editor = editor(&Words::new("W"));
    let whole = rows(&mut editor);
    editor.dispatch(Command::BeginEdit).unwrap();
    editor
        .replace_many_literal(&[LiteralReplacement {
            offset: FileOffset::new(5),
            removed: 1,
            bytes: vec![0x20],
        }])
        .unwrap();
    let _ = editor.code_rows(16).unwrap();
    assert!(editor.dispatch(Command::FollowBranch(1)).is_err());
    editor.dispatch(Command::Undo).unwrap();
    editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
    assert_eq!(rows(&mut editor), whole);
    editor.dispatch(Command::FollowBranch(1)).unwrap();
}

#[test]
fn a_plugin_that_loads_again_reads_the_file_again() {
    let mut editor = editor(&Words::new("W"));
    editor.set_decoders(None);
    assert_eq!(
        rows(&mut editor)[0].2,
        "db 0x01 ; no loaded extension decodes toy.words"
    );
    editor.set_decoders(Some(Words::new("V")));
    assert_eq!(rows(&mut editor)[0], row(2, 3, "V0"));
    // A document that never had the file says what is missing.
    let mut fresh = Editor::new(Document::new(MemorySource::new(FILE.to_vec())), false);
    fresh.set_decoders(Some(Words::new("W")));
    let words = Some(DecodeMode::Contributed(name()));
    fresh.dispatch(Command::SetDecodeMode(words)).unwrap();
    fresh.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    assert_eq!(
        rows(&mut fresh)[0].2,
        "db 0xaa ; toy.words needs a file: Word size"
    );
    assert!(fresh.decoder_setup(name()).is_none());
}

#[test]
fn a_macro_does_not_edit_without_the_file_of_its_decoder() {
    // #1484: the rows had another size, and the edit went to other bytes.
    use crate::{CommandScript, PlaybackStart, ScriptPlayback};

    let decoders = Words::new("W");
    let unconfigured = || {
        let mut editor = Editor::new(Document::new(MemorySource::new(FILE.to_vec())), false);
        editor.set_decoders(Some(decoders.clone()));
        editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
        editor
    };
    let needs = "The decoder toy.words needs a file";

    // The file is no command, so a recording cannot hold it.
    let mut writer = unconfigured();
    writer.begin_recording().unwrap();
    writer.configure_decoder(name(), b"3 Three").unwrap();
    let error = writer.finish_recording().unwrap_err();
    assert!(error.contains("no portable command"), "{error}");

    // A recording that starts with such a decoder plays from a slot, when the
    // decoder has a file there too.
    let mut writer = editor(&decoders);
    writer.begin_recording().unwrap();
    writer.dispatch(Command::MoveCode(1)).unwrap();
    let script = writer.finish_recording().unwrap();
    let encoded = serde_json::to_vec(&script).unwrap();
    let script = CommandScript::decode(&encoded).unwrap();
    let mut reader = unconfigured();
    let error = script
        .start_commands(&mut reader, PlaybackStart::default())
        .unwrap_err();
    assert!(error.contains("a decoder that needs a file"), "{error}");
    reader.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
    let words = Some(DecodeMode::Contributed(name()));
    reader.dispatch(Command::SetDecodeMode(words)).unwrap();
    let error = script
        .start_commands(&mut reader, PlaybackStart::Current)
        .unwrap_err();
    assert!(error.contains(needs), "{error}");
    reader.configure_decoder(name(), b"3 Three").unwrap();
    let slot = script.start_commands(&mut reader, PlaybackStart::Current);
    assert_eq!(slot.unwrap(), []);

    // The choice of the decoder inside a macro stops it.
    let mut writer = editor(&decoders);
    writer
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
        .unwrap();
    writer.begin_recording().unwrap();
    writer.dispatch(Command::SetDecodeMode(words)).unwrap();
    writer.dispatch(Command::BeginEdit).unwrap();
    let script = writer.finish_recording().unwrap();
    let mut playback = ScriptPlayback::new(script.prepare().unwrap());
    let Err(error) = playback.step(&mut unconfigured()) else {
        panic!("the decoder has no file");
    };
    assert!(error.contains(needs), "{error}");
}
