//! HIEW 8.63's alerts on opening a damaged file, in the browser, for each
//! family that the core checks (UX register HDR-08 and the open alerts
//! after it). The page shows one alert at a time and closes it with any key;
//! these tests drive the worker requests as the page sends them.

use hiewbie_core::MemorySource;

use super::super::{Request, Session};

fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn request(session: &mut Session<MemorySource>, json: &str) {
    session.request(serde_json::from_str::<Request>(json).unwrap());
}

/// Open `bytes` as the worker does for a selected file.
fn opened(bytes: &[u8]) -> Session<MemorySource> {
    let mut session = Session::new(MemorySource::new(bytes.to_vec()));
    for json in [
        r#"{"action":"file_name","name":"cut.exe"}"#,
        r#"{"action":"open_alerts"}"#,
        r#"{"action":"mode","mode":"text"}"#,
        r#"{"action":"resize","columns":80,"rows":22}"#,
    ] {
        request(&mut session, json);
    }
    session
}

/// Close the alert that the page shows now, as any key does.
fn close(session: &mut Session<MemorySource>) {
    let number = session.frame().open_alert.unwrap().number;
    request(
        session,
        &format!(r#"{{"action":"open_alert_close","number":{number}}}"#),
    );
}

/// Every alert the page shows, in order, with its progress window, closing
/// each one; then the status row.
fn shown(session: &mut Session<MemorySource>) -> (Vec<(Option<&'static str>, String)>, String) {
    let mut alerts = Vec::new();
    while let Some(alert) = session.frame().open_alert {
        assert!(alerts.len() < 16, "the alerts do not end");
        // The status row stays empty while an alert shows.
        assert_eq!(session.frame().status, "");
        alerts.push((alert.progress, alert.message));
        close(session);
    }
    (alerts, session.frame().status)
}

fn messages(bytes: &[u8]) -> (Vec<String>, String) {
    let (alerts, status) = shown(&mut opened(bytes));
    (
        alerts.into_iter().map(|(_, message)| message).collect(),
        status,
    )
}

const OPTIONAL: usize = 0x98;

/// A PE32+ of 800h bytes that strict parsing accepts, with `.text` at RVA
/// 1000h stored at 200h, and its import, resource and TLS directories at
/// RVA 9000h, which no section maps.
fn damaged_pe() -> Vec<u8> {
    let mut bytes = vec![0; 0x800];
    bytes[..2].copy_from_slice(b"MZ");
    put32(&mut bytes, 0x3c, 0x80);
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    put16(&mut bytes, 0x84, 0x8664);
    put16(&mut bytes, 0x86, 1);
    put16(&mut bytes, 0x94, 0xf0);
    put16(&mut bytes, 0x96, 0x22);
    put16(&mut bytes, OPTIONAL, 0x20b);
    bytes[OPTIONAL + 24..OPTIONAL + 32].copy_from_slice(&0x1_4000_0000_u64.to_le_bytes());
    for (field, value) in [
        (16, 0x1000),
        (32, 0x1000),
        (36, 0x200),
        (40, 6),
        (48, 6),
        (56, 0x2000),
        (60, 0x200),
        (108, 16),
    ] {
        put32(&mut bytes, OPTIONAL + field, value);
    }
    put16(&mut bytes, OPTIONAL + 68, 3);
    for index in [1, 2, 9] {
        put32(&mut bytes, OPTIONAL + 112 + 8 * index, 0x9000);
        put32(&mut bytes, OPTIONAL + 116 + 8 * index, 0x28);
    }
    let section = OPTIONAL + 0xf0;
    bytes[section..section + 5].copy_from_slice(b".text");
    for (field, value) in [
        (8, 0x600),
        (12, 0x1000),
        (16, 0x500),
        (20, 0x200),
        (36, 0x6000_0020),
    ] {
        put32(&mut bytes, section + field, value);
    }
    bytes[0x200] = 0xc3;
    bytes
}

/// [`damaged_pe`] with only a resource directory at RVA 1100h (file 300h).
fn resource_pe() -> Vec<u8> {
    let mut bytes = damaged_pe();
    for index in [1, 2, 9] {
        put32(&mut bytes, OPTIONAL + 112 + 8 * index, 0);
        put32(&mut bytes, OPTIONAL + 116 + 8 * index, 0);
    }
    put32(&mut bytes, OPTIONAL + 112 + 16, 0x1100);
    put32(&mut bytes, OPTIONAL + 116 + 16, 0xa0);
    bytes
}

#[test]
fn a_file_without_damage_opens_without_an_alert() {
    let mut clean = damaged_pe();
    for index in [1, 2, 9] {
        put32(&mut clean, OPTIONAL + 112 + 8 * index, 0);
        put32(&mut clean, OPTIONAL + 116 + 8 * index, 0);
    }
    for bytes in [clean, b"plain text".to_vec(), Vec::new()] {
        let mut session = opened(&bytes);
        assert!(session.frame().open_alert.is_none());
        let json = serde_json::to_value(session.frame()).unwrap();
        assert!(json.get("open_alert").is_none());
    }
}

#[test]
fn pe_alerts_show_one_at_a_time_with_their_progress_windows() {
    let mut session = opened(&damaged_pe());
    let json = serde_json::to_value(session.frame()).unwrap();
    assert_eq!(
        json["open_alert"],
        serde_json::json!({
            "number": 1,
            "progress": "Preparing import...",
            "message": "Import: Invalid data",
        })
    );
    let (alerts, status) = shown(&mut session);
    assert_eq!(
        alerts,
        [
            (
                Some("Preparing import..."),
                "Import: Invalid data".to_owned()
            ),
            (Some("Preparing resource..."), "Read error".to_owned()),
            (None, "Tls: Read error".to_owned()),
        ]
    );
    // The parser's message about the first table an alert names.
    assert_eq!(
        status,
        "PE.Directory[1] Import: RVA 0x9000; size 0x28; RVA extent has no file-backed mapping"
    );
    // `Sections count strange` comes first.
    let mut strange = damaged_pe();
    put32(&mut strange, OPTIONAL + 60, 0x100);
    assert_eq!(
        messages(&strange).0,
        [
            "Sections count strange",
            "Import: Invalid data",
            "Read error",
            "Tls: Read error",
        ]
    );
    // An unknown optional header magic shows alone; a cut before it reads
    // as zero.
    let mut cut = damaged_pe();
    cut.truncate(OPTIONAL);
    assert_eq!(messages(&cut).0, ["Unknow header magic: 0000"]);
}

#[test]
fn closing_an_alert_changes_nothing_else_and_a_late_close_is_ignored() {
    let bytes = damaged_pe();
    let mut session = opened(&bytes);
    let first = session.frame().open_alert.unwrap().number;
    let before = (
        session.editor.cursor(),
        session.editor.mode(),
        session.dirty(),
    );
    close(&mut session);
    assert_eq!(session.frame().open_alert.unwrap().message, "Read error");
    // A second key for the first alert, sent before the page saw the next
    // one, does not close the next one.
    request(
        &mut session,
        &format!(r#"{{"action":"open_alert_close","number":{first}}}"#),
    );
    assert_eq!(session.frame().open_alert.unwrap().message, "Read error");
    assert_eq!(
        (
            session.editor.cursor(),
            session.editor.mode(),
            session.dirty()
        ),
        before
    );
    assert!(!session.frame().request_failed);
    assert_eq!(shown(&mut session).0.len(), 2);
    assert!(!session.dirty());
    assert_eq!(session.editor.document().len(), bytes.len() as u64);
}

#[test]
fn pe_resource_alerts_count_errors_and_name_an_extra_level() {
    // Three data entries past the end of the file.
    let mut errors = resource_pe();
    put16(&mut errors, 0x300 + 14, 3);
    for index in 0..3 {
        put32(&mut errors, 0x300 + 16 + 8 * index, index as u32 + 1);
        put32(&mut errors, 0x300 + 20 + 8 * index, 0x500);
    }
    let (alerts, _) = shown(&mut opened(&errors));
    assert_eq!(
        alerts,
        [
            (Some("Preparing resource..."), "Read error".to_owned()),
            (Some("Preparing resource..."), "Read errors: 3".to_owned()),
        ]
    );
    // A tree four directories deep.
    let mut deep = resource_pe();
    for level in 0..4 {
        let at = 0x300 + 0x30 * level;
        deep[at + 14] = 1;
        put32(&mut deep, at + 16, 1);
        let target = if level == 3 {
            0xf0
        } else {
            0x8000_0000 | (0x30 * (level as u32 + 1))
        };
        put32(&mut deep, at + 20, target);
    }
    put32(&mut deep, 0x3f0, 0x1200);
    put32(&mut deep, 0x3f4, 0x10);
    let (alerts, status) = shown(&mut opened(&deep));
    assert_eq!(
        alerts,
        [(Some("Preparing resource..."), "??? Extra level".to_owned())]
    );
    assert_eq!(
        status,
        "PE.Directory[2] Resource: resource directory exceeds three levels at file offset 0x374"
    );
}

/// A little-endian ELF64 relocatable file of 800h bytes whose section
/// table at 300h holds a null section, a RELA section for section 1 that
/// links the symbol table 2 at `symbols`, and the string table 3, with
/// `entry` as its section header entry size.
fn elf64(entry: u16, symbols: u64) -> Vec<u8> {
    let mut bytes = vec![0; 0x800];
    bytes[..4].copy_from_slice(b"\x7fELF");
    bytes[4] = 2;
    bytes[5] = 1;
    bytes[6] = 1;
    bytes[16] = 1;
    bytes[18] = 0x3e;
    bytes[20] = 1;
    bytes[0x34] = 0x40;
    bytes[0x28..0x30].copy_from_slice(&0x300_u64.to_le_bytes());
    put16(&mut bytes, 0x3a, entry);
    bytes[0x3c] = 4;
    for (index, kind, offset, size, link, info) in [
        (1, 4, 0x200_u64, 0x18_u64, 2, 1),
        (2, 2, symbols, 0x30, 3, 1),
        (3, 3, 0x280, 0x10, 0, 0),
    ] {
        let row = 0x300 + 0x40 * index;
        put32(&mut bytes, row + 4, kind);
        bytes[row + 0x18..row + 0x20].copy_from_slice(&offset.to_le_bytes());
        bytes[row + 0x20..row + 0x28].copy_from_slice(&size.to_le_bytes());
        put32(&mut bytes, row + 0x28, link);
        put32(&mut bytes, row + 0x2c, info);
        put32(&mut bytes, row + 0x38, [0, 0x18, 0x18, 0][index]);
    }
    bytes
}

#[test]
fn elf_alerts_leave_the_parsers_message() {
    assert_eq!(messages(&elf64(0x40, 0x240)), (Vec::new(), String::new()));
    assert_eq!(
        messages(&elf64(0x40, 0x1_0000)),
        (
            vec!["Symbol section 2 load failed".to_owned()],
            "format inspection does not yet support ELF metadata section lies outside its file"
                .to_owned()
        )
    );
    assert_eq!(
        messages(&elf64(0x28, 0x240)),
        (
            vec!["Invalid shentsize".to_owned()],
            "ELF e_shentsize is 40 (0x28), expected 64 (0x40)".to_owned()
        )
    );
}

#[test]
fn an_elf_program_entry_size_other_than_its_class_alerts_alone() {
    // Its section entry size and its symbol table would alert too.
    let mut bytes = elf64(0x80, 0x1_0000);
    put16(&mut bytes, 0x36, 0x20);
    assert_eq!(
        messages(&bytes),
        (
            vec!["Invalid phentsize".to_owned()],
            "ELF e_phentsize is 32 (0x20), expected 56 (0x38)".to_owned()
        )
    );
    // With a program header the strict parser refuses the table.
    bytes[0x20..0x28].copy_from_slice(&0x40_u64.to_le_bytes());
    put16(&mut bytes, 0x38, 1);
    assert_eq!(
        messages(&bytes),
        (
            vec!["Invalid phentsize".to_owned()],
            "ELF e_phentsize is 32, expected 56 at file offset 0x36".to_owned()
        )
    );
    // The class's size passes.
    put16(&mut bytes, 0x36, 0x38);
    assert_eq!(
        messages(&bytes),
        (
            vec!["Invalid shentsize".to_owned()],
            "ELF e_shentsize is 128 (0x80), expected 64 (0x40)".to_owned()
        )
    );
}

#[test]
fn an_ne_segment_table_past_the_end_alerts() {
    let mut bytes = vec![0; 0xc8];
    bytes[..2].copy_from_slice(b"MZ");
    put32(&mut bytes, 0x3c, 0x80);
    bytes[0x80..0x82].copy_from_slice(b"NE");
    put16(&mut bytes, 0x80 + 0x1c, 2);
    put16(&mut bytes, 0x80 + 0x22, 0x40);
    assert_eq!(messages(&bytes).0, ["Segment table: Read error"]);
    bytes.push(0);
    assert_eq!(messages(&bytes).0, Vec::<String>::new());
}

/// A little-endian 64-bit Mach-O with `count` load commands in `size`
/// bytes; the commands take their sizes from `commands`.
fn macho(count: u32, size: u32, commands: &[u32]) -> Vec<u8> {
    let mut bytes = vec![0; 0x200];
    bytes[..4].copy_from_slice(&[0xcf, 0xfa, 0xed, 0xfe]);
    put32(&mut bytes, 4, 0x0100_0007);
    put32(&mut bytes, 16, count);
    put32(&mut bytes, 20, size);
    let mut at = 0x20;
    for &command in commands {
        put32(&mut bytes, at, 0x19);
        put32(&mut bytes, at + 4, command);
        at += command as usize;
    }
    bytes
}

#[test]
fn macho_load_command_alerts_show_on_opening() {
    assert_eq!(
        messages(&macho(2, 0x30, &[0x18, 0x18])).0,
        Vec::<String>::new()
    );
    assert_eq!(
        messages(&macho(2, 0x30, &[0x18, 0x20])).0,
        ["LC index 1 out sizeofcmds"]
    );
    assert_eq!(
        messages(&macho(1, 0xff_ffff, &[0x18])).0,
        ["LoadCommands not enough memory"]
    );
}

#[test]
fn a_universal_member_table_too_large_for_hiews_buffer_alerts() {
    let universal = |count: u32| {
        let mut bytes = vec![0; 0x3000];
        bytes[..4].copy_from_slice(&[0xca, 0xfe, 0xba, 0xbe]);
        bytes[4..8].copy_from_slice(&count.to_be_bytes());
        for (index, offset) in [(0, 0x1000_u32), (1, 0x2000)] {
            let row = 8 + 20 * index;
            bytes[row..row + 4].copy_from_slice(&0x0100_0007_u32.to_be_bytes());
            bytes[row + 8..row + 12].copy_from_slice(&offset.to_be_bytes());
            bytes[row + 12..row + 16].copy_from_slice(&0x800_u32.to_be_bytes());
            bytes[row + 16..row + 20].copy_from_slice(&12_u32.to_be_bytes());
            let at = offset as usize;
            bytes[at..at + 4].copy_from_slice(&[0xcf, 0xfa, 0xed, 0xfe]);
            put32(&mut bytes, at + 4, 0x0100_0007);
        }
        bytes
    };
    assert_eq!(messages(&universal(2)).0, Vec::<String>::new());
    assert_eq!(
        messages(&universal(0xc_cccd)).0,
        ["FatArch: not enough memory"]
    );
}
