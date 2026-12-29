use std::fs;

use super::*;

fn state_bytes(documents: &[(&[u8], u32, u64, u64)]) -> Vec<u8> {
    let mut session = vec![0; SESSION_SIZE];
    session[4..8].copy_from_slice(&(documents.len() as u32).to_le_bytes());
    let (records, _) = session[FIRST_RECORD..].as_chunks_mut::<RECORD_SIZE>();
    for (record, &(path, mode, top, cursor)) in records.iter_mut().zip(documents) {
        record[..path.len()].copy_from_slice(path);
        record[FILE_SIZE..][..8].copy_from_slice(&0x4000_u64.to_le_bytes());
        record[VIEWPORT_TOP..][..8].copy_from_slice(&top.to_le_bytes());
        record[CURSOR..][..8].copy_from_slice(&cursor.to_le_bytes());
        record[VIEW_MODE..][..4].copy_from_slice(&mode.to_le_bytes());
    }
    pack(&session)
}

fn pack(session: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; HEADER_SIZE + brieflz::max_packed_size(session.len())];
    bytes[..MAGIC.len()].copy_from_slice(MAGIC);
    bytes[MAGIC.len()..16].copy_from_slice(FORMAT_863);
    bytes[16..20].copy_from_slice(PACKED_MAGIC);
    let mut work = vec![0; brieflz::workmem_size() / 4];
    let size = brieflz::pack(session, &mut bytes[HEADER_SIZE..], &mut work);
    bytes[20..24].copy_from_slice(&(session.len() as u32).to_le_bytes());
    bytes[24..28].copy_from_slice(&(size as u32).to_le_bytes());
    bytes.truncate(HEADER_SIZE + size);
    bytes
}

fn request(source: &Path, destination: &Path, map_root: &Path) -> Import {
    Import::parse(
        [
            source.as_os_str(),
            destination.as_os_str(),
            "--map".as_ref(),
            r"c:\TOOLS".as_ref(),
            map_root.as_os_str(),
            "--encoding".as_ref(),
            "windows-1252".as_ref(),
        ]
        .into_iter()
        .map(OsString::from),
    )
    .unwrap()
}

#[test]
fn converts_recent_visits_in_order_into_native_state() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("hiew.sav");
    let destination = dir.path().join("hiewbie.sav");
    let before = state_bytes(&[
        (br"C:\Tools\newest.bin", 3, 0x1234, 0x1236),
        (b"C:\\Tools\\caf\xe9.bin", 2, 0x1231, 0x1235),
        (br"C:\Tools\oldest.txt", 1, 0x3ff0, 0x4000),
    ]);
    fs::write(&source, &before).unwrap();

    request(&source, &destination, dir.path()).run().unwrap();

    let visits = super::super::read(&destination).unwrap();
    assert_eq!(visits.len(), 3);
    assert_eq!(visits[0].path, dir.path().join("newest.bin"));
    assert_eq!(visits[0].mode, StartupView::Code);
    assert_eq!((visits[0].offset, visits[0].top), (0x1236, 0x1234));
    assert_eq!(visits[1].path, dir.path().join("café.bin"));
    assert_eq!(visits[1].mode, StartupView::Hex);
    assert!(visits[1].hex_unaligned);
    assert_eq!(visits[2].mode, StartupView::Text);
    assert!(visits[2].at_eof);
    assert_eq!(fs::read(&source).unwrap(), before);
    let written = fs::read(&destination).unwrap();
    assert!(request(&source, &destination, dir.path()).run().is_err());
    assert_eq!(fs::read(&destination).unwrap(), written);
    assert!(request(&source, &source, dir.path()).run().is_err());
    assert_eq!(fs::read(&source).unwrap(), before);
    assert!(
        super::super::read(&source)
            .unwrap_err()
            .contains("--import-hiew-state")
    );
}

#[test]
fn fails_before_publishing_invalid_unsupported_or_misdirected_input() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("hiew.sav");
    let destination = dir.path().join("hiewbie.sav");
    let valid = state_bytes(&[(br"C:\Tools\document.bin", 2, 0x1230, 0x1235)]);
    let mut other_version = valid.clone();
    other_version[15] = 0x90;
    let mut bad_payload = valid.clone();
    bad_payload[HEADER_SIZE..].fill(0xff);
    let mut bad_count = unpack(&valid).unwrap();
    bad_count[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    for bad in [
        other_version,
        valid[..valid.len() - 1].to_vec(),
        bad_payload,
        pack(&bad_count),
        state_bytes(&[(br"C:\Tools\..\document.bin", 2, 0, 0)]),
        state_bytes(&[(br"C:\Tools\document.bin", 0x20, 0, 0)]),
        state_bytes(&[(br"C:\Tools\document.bin", 2, 4, 2)]),
        state_bytes(&[(br"C:\Tools\hiewbie.sav", 2, 0, 0)]),
    ] {
        fs::write(&source, &bad).unwrap();
        assert!(request(&source, &destination, dir.path()).run().is_err());
        assert!(!destination.exists());
        assert_eq!(fs::read(&source).unwrap(), bad);
    }
}

#[test]
fn matches_the_most_specific_windows_root_at_a_component_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let broad = dir.path().join("broad");
    let specific = dir.path().join("specific");
    let share = dir.path().join("share");
    let request = Import::parse(
        [
            "hiew.sav".as_ref(),
            "hiewbie.sav".as_ref(),
            "--map".as_ref(),
            r"C:\".as_ref(),
            broad.as_os_str(),
            "--map".as_ref(),
            r"c:\tools".as_ref(),
            specific.as_os_str(),
            "--map".as_ref(),
            r"\\server\share".as_ref(),
            share.as_os_str(),
        ]
        .into_iter()
        .map(OsString::from),
    )
    .unwrap();
    assert_eq!(
        request.document_path(r"C:\TOOLS\data\file").unwrap(),
        specific.join("data").join("file"),
    );
    assert_eq!(
        request.document_path(r"C:\ToolsOld\file").unwrap(),
        broad.join("ToolsOld").join("file"),
    );
    assert_eq!(
        request.document_path(r"\\SERVER\Share\file").unwrap(),
        share.join("file"),
    );
    assert!(request.document_path(r"\\?\C:\device").is_err());
    assert!(request.document_path(r"C:relative").is_err());
    #[cfg(not(windows))]
    assert!(
        request
            .document_path(r"D:\missing\file")
            .unwrap_err()
            .contains("No --map matches")
    );
}
