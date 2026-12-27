use std::fs;
use std::io::Write;

use hiewbie_archive::MAX_DEPTH;

use super::*;

#[path = "../../../tests/fixtures/archive_images.rs"]
mod archive_images;
use archive_images::Archives;

const PROGRAM: &[u8] = include_bytes!("../../../tests/fixtures/hiew_names/pe.bin");
const README: &[u8] = b"A text in a folder.\n";
const INNER: &[u8] = b"A text in an archive inside an archive.\n";

fn run(opening: &mut Opening) -> Result<Opened, Error> {
    opening.run(&AtomicBool::new(false))
}

fn inside(path: &Path, purpose: Purpose) -> Result<Opened, Error> {
    run(&mut Opening::inside(path, purpose).expect("the path leads into an archive"))
}

fn bytes(source: &mut FileSource) -> Vec<u8> {
    let mut bytes = vec![0; source.len() as usize];
    assert_eq!(
        source.read_at(FileOffset::new(0), &mut bytes).unwrap(),
        bytes.len()
    );
    bytes
}

/// The password of the encrypted archives.
fn password(archives: &Archives) -> String {
    fs::read_to_string(archives.path("password.txt")).unwrap()
}

fn member(opened: Result<Opened, Error>) -> (PathBuf, Vec<u8>) {
    match opened {
        Ok(Opened::Member(mut source)) => (source.path().to_owned(), bytes(&mut source)),
        other => panic!("no member: {other:?}"),
    }
}

fn shelf(opened: Result<Opened, Error>) -> Shelf {
    match opened {
        Ok(Opened::Folder(shelf)) => shelf,
        other => panic!("no folder: {other:?}"),
    }
}

fn names(shelf: &Shelf) -> Vec<(String, RowKind)> {
    let mut names: Vec<_> = shelf
        .rows()
        .into_iter()
        .map(|row| (row.name, row.kind))
        .collect();
    names.sort_by(|a, b| a.0.cmp(&b.0));
    names
}

/// A ZIP with stored members, without a dependency on the reader.
fn stored(members: &[(&str, &[u8])]) -> Vec<u8> {
    stored_with(members, 0)
}

fn stored_with(members: &[(&str, &[u8])], method: u16) -> Vec<u8> {
    fn crc(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |mut crc, byte| {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 0 {
                    crc >> 1
                } else {
                    crc >> 1 ^ 0xedb8_8320
                };
            }
            crc
        })
    }
    let mut file = Vec::new();
    let mut directory = Vec::new();
    for (name, bytes) in members {
        let offset = file.len() as u32;
        let mut fields = Vec::new();
        for value in [20, 0, method, 0x628f, 0x5c91] {
            fields.extend_from_slice(&u16::to_le_bytes(value));
        }
        fields.extend_from_slice(&crc(bytes).to_le_bytes());
        for value in [bytes.len(), bytes.len()] {
            fields.extend_from_slice(&(value as u32).to_le_bytes());
        }
        fields.extend_from_slice(&(name.len() as u16).to_le_bytes());
        fields.extend_from_slice(&[0, 0]);
        file.extend_from_slice(b"PK\x03\x04");
        file.extend_from_slice(&fields);
        file.extend_from_slice(name.as_bytes());
        file.extend_from_slice(bytes);
        directory.extend_from_slice(b"PK\x01\x02\x14\0");
        directory.extend_from_slice(&fields);
        directory.extend_from_slice(&[0; 10]);
        directory.extend_from_slice(&offset.to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
    }
    let start = file.len() as u32;
    let size = directory.len() as u32;
    let count = members.len() as u16;
    file.extend_from_slice(&directory);
    file.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    file.extend_from_slice(&count.to_le_bytes());
    file.extend_from_slice(&count.to_le_bytes());
    file.extend_from_slice(&size.to_le_bytes());
    file.extend_from_slice(&start.to_le_bytes());
    file.extend_from_slice(&[0, 0]);
    file
}

fn write(directory: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = directory.path().canonicalize().unwrap().join(name);
    fs::File::create(&path).unwrap().write_all(bytes).unwrap();
    path
}

#[test]
fn members_of_every_fixture_have_the_original_bytes() {
    let archives = Archives::new();
    for archive in ["tools.zip", "tools.7z", "tools.tar.gz"] {
        let archive = archives.path(archive);
        for (name, expected) in [
            ("HELLO.EXE", PROGRAM),
            ("docs/readme.txt", README),
            ("inner.zip/deep/inner.txt", INNER),
        ] {
            let path = archive.join(name);
            assert!(FileSource::open(&path).is_err_and(|error| leads_nowhere(&error)));
            let (found, bytes) = member(inside(&path, Purpose::Browse));
            assert_eq!(found, path);
            assert!(bytes == expected, "{}", path.display());
            assert!(bytes == super::tests::bytes(&mut open_source(&path).unwrap()));
        }
        let list = shelf(run(&mut Opening::file(archive.clone(), Purpose::Browse)));
        assert_eq!(list.path(), archive);
        assert_eq!(
            names(&list),
            [
                ("HELLO.EXE".into(), RowKind::File),
                ("docs".into(), RowKind::Folder),
                ("inner.zip".into(), RowKind::File),
            ]
        );
        let program = list
            .rows()
            .into_iter()
            .find(|row| row.name == "HELLO.EXE")
            .unwrap();
        assert_eq!(program.size, Some(PROGRAM.len() as u64));
        assert_eq!(program.modified.unwrap().seconds(), 1_776_428_430);
    }
}

#[test]
fn a_compressed_stream_lists_its_one_file() {
    let archives = Archives::new();
    let archive = archives.path("readme.txt.gz");
    let list = shelf(run(&mut Opening::file(archive.clone(), Purpose::Browse)));
    assert_eq!(names(&list), [("readme.txt".into(), RowKind::File)]);
    let (path, bytes) = member(run(&mut list.open("readme.txt", Purpose::Browse)));
    assert_eq!(path, archive.join("readme.txt"));
    assert_eq!(bytes, README);
}

#[test]
fn an_lz4_stream_lists_its_one_file() {
    // The frame header without optional fields, one block that is stored as it is,
    // and the end mark.
    let stream = [
        b"\x04\x22\x4d\x18\x60\x40\x82".as_slice(),
        &(README.len() as u32 | 1 << 31).to_le_bytes(),
        README,
        &[0; 4],
    ]
    .concat();
    let directory = tempfile::tempdir().unwrap();
    let archive = write(&directory, "readme.txt.lz4", &stream);
    assert_eq!(holder_at(&archive).unwrap(), Some(Holder::Archive));
    let list = shelf(run(&mut Opening::file(archive.clone(), Purpose::Browse)));
    assert_eq!(names(&list), [("readme.txt".into(), RowKind::File)]);
    let (path, bytes) = member(run(&mut list.open("readme.txt", Purpose::Browse)));
    assert_eq!(path, archive.join("readme.txt"));
    assert_eq!(bytes, README);
}

#[test]
fn a_shelf_walks_folders_and_nested_archives_and_back() {
    let archives = Archives::new();
    let archive = archives.path("tools.zip");
    let mut list = shelf(run(&mut Opening::file(archive.clone(), Purpose::Browse)));
    list.enter("docs");
    assert_eq!(list.path(), archive.join("docs"));
    assert_eq!(
        names(&list),
        [
            ("empty".into(), RowKind::Folder),
            ("readme.txt".into(), RowKind::File),
        ]
    );
    list.enter("empty");
    assert_eq!(names(&list), []);
    assert_eq!(list.leave().as_deref(), Some("empty"));
    assert_eq!(list.leave().as_deref(), Some("docs"));

    let mut inner = shelf(run(&mut list.open("inner.zip", Purpose::Browse)));
    assert_eq!(inner.path(), archive.join("inner.zip"));
    assert_eq!(names(&inner), [("deep".into(), RowKind::Folder)]);
    inner.enter("deep");
    let same = shelf(inside(&inner.path(), Purpose::Browse));
    assert_eq!(names(&same), names(&inner));
    assert_eq!(same.path(), inner.path());
    assert_eq!(inner.leave().as_deref(), Some("deep"));
    assert_eq!(inner.leave().as_deref(), Some("inner.zip"));
    assert_eq!(names(&inner), names(&list));
    assert_eq!(inner.leave(), None);

    // The bytes of the inner archive stay within reach.
    let (_, bytes) = member(run(&mut list.open("inner.zip", Purpose::Bytes)));
    assert!(bytes.starts_with(b"PK\x03\x04"));
}

#[test]
fn a_document_and_a_program_open_for_their_bytes_unless_asked() {
    let archives = Archives::new();
    for name in ["tools.jar", "setup.exe"] {
        let path = archives.path(name);
        assert!(matches!(
            run(&mut Opening::file(path.clone(), Purpose::Browse)),
            Ok(Opened::File(file)) if file == path
        ));
        let list = shelf(run(&mut Opening::file(path, Purpose::List)));
        assert!(!list.rows().is_empty());
    }
    // A program without an archive has the views of its own format.
    let directory = tempfile::tempdir().unwrap();
    let program = write(&directory, "pe.bin", PROGRAM);
    assert!(matches!(
        run(&mut Opening::file(program, Purpose::List)),
        Err(Error::NotArchive)
    ));
    let zip = archives.path("tools.zip");
    assert!(matches!(
        run(&mut Opening::file(zip, Purpose::Bytes)),
        Ok(Opened::File(_))
    ));
    let (_, text) = member(inside(
        &archives.path("setup.exe").join("deep/inner.txt"),
        Purpose::Browse,
    ));
    assert_eq!(text, INNER);

    // Inside an archive the same rule holds.
    let jar = fs::read(archives.path("tools.jar")).unwrap();
    let setup = fs::read(archives.path("setup.exe")).unwrap();
    let outer = write(
        &directory,
        "outer.zip",
        &stored(&[("lib/tools.jar", &jar), ("lib/setup.exe", &setup)]),
    );
    let list = shelf(inside(&outer.join("lib"), Purpose::Browse));
    assert!(matches!(
        run(&mut list.open("tools.jar", Purpose::Browse)),
        Ok(Opened::Member(_))
    ));
    let program = shelf(run(&mut list.open("setup.exe", Purpose::List)));
    assert_eq!(names(&program), [("deep".into(), RowKind::Folder)]);
    let jar = shelf(run(&mut list.open("tools.jar", Purpose::List)));
    assert_eq!(jar.path(), outer.join("lib/tools.jar"));
}

/// `image` with `tail` behind it, and a certificate table when `signed`.
fn attached(image: &[u8], tail: &[u8], signed: bool) -> Vec<u8> {
    let mut file = [image, tail].concat();
    if signed {
        file.resize(file.len().next_multiple_of(8), 0);
        let at = file.len() as u32;
        file.extend_from_slice(&[16, 0, 0, 0, 0, 2, 2, 0]);
        file.extend_from_slice(&[0x30, 0x82, 0, 0, 0, 0, 0, 0]);
        let header = u32::from_le_bytes(file[0x3c..0x40].try_into().unwrap()) as usize;
        let wide = file[header + 24..header + 26] == [0x0b, 0x02];
        let directory = header + 24 + if wide { 112 } else { 96 } + 4 * 8;
        file[directory..directory + 4].copy_from_slice(&at.to_le_bytes());
        file[directory + 4..directory + 8].copy_from_slice(&16u32.to_le_bytes());
    }
    file
}

/// An ELF program for x86-64 with one segment that holds the whole file.
fn elf() -> Vec<u8> {
    const SIZE: u64 = 0x80;
    let mut file = b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0".to_vec();
    file.extend_from_slice(&[2, 0, 62, 0, 1, 0, 0, 0]);
    // The entry, the offsets of the program and section headers, the flags.
    for value in [0x40_0078u64, 0x40, 0] {
        file.extend_from_slice(&value.to_le_bytes());
    }
    file.extend_from_slice(&[0; 4]);
    for value in [0x40u16, 0x38, 1, 0x40, 0, 0] {
        file.extend_from_slice(&value.to_le_bytes());
    }
    // PT_LOAD, readable and executable.
    file.extend_from_slice(&[1, 0, 0, 0, 5, 0, 0, 0]);
    for value in [0, 0x40_0000, 0x40_0000, SIZE, SIZE, 0x1000] {
        file.extend_from_slice(&value.to_le_bytes());
    }
    file.resize(SIZE as usize, 0xc3);
    file
}

/// #1563: a program with an archive behind it leaves the choice to the user, and
/// other bytes there do not.
#[test]
fn a_program_with_an_archive_behind_it_is_recognized() {
    let archives = Archives::new();
    let directory = tempfile::tempdir().unwrap();
    let zip = stored(&[("readme.txt", README)]);
    let seven = fs::read(archives.path("tools.7z")).unwrap();
    let settings = b";!@Install@!UTF-8!\r\nTitle=\"Tools\"\r\n;!@InstallEnd@!\r\n";
    let configured = [&settings[..], &seven].concat();
    for (name, tail, signed, format, member) in [
        ("zip.exe", &zip, false, "ZIP", "readme.txt"),
        ("7z.exe", &seven, false, "7z", "HELLO.EXE"),
        ("signed.exe", &seven, true, "7z", "HELLO.EXE"),
        ("configured.exe", &configured, false, "7z", "HELLO.EXE"),
    ] {
        let program = Holder::Program(format);
        let path = write(&directory, name, &attached(PROGRAM, tail, signed));
        assert_eq!(holder_at(&path).unwrap(), Some(program), "{name}");
        let mut opening = Opening::file(path.clone(), Purpose::Ask);
        assert!(matches!(
            run(&mut opening),
            Ok(Opened::Archive(holder)) if holder == program
        ));
        // Both answers lead on from the question.
        opening.choose(Purpose::Bytes);
        assert!(matches!(run(&mut opening), Ok(Opened::File(file)) if file == path));
        opening.choose(Purpose::List);
        let list = shelf(run(&mut opening));
        assert!(names(&list).iter().any(|row| row.0 == member), "{name}");
        // The setting `list` keeps a program a program.
        assert!(matches!(
            run(&mut Opening::file(path, Purpose::Browse)),
            Ok(Opened::File(_))
        ));
    }
    for (name, tail, signed) in [
        ("plain.exe", &b""[..], false),
        (
            "data.exe",
            b"settings of the program, no PK\x03\x04 at the start",
            false,
        ),
        ("certificate.exe", b"", true),
        // ArcForge finds a ZIP only where it ends the file.
        ("signed-zip.exe", &zip, true),
    ] {
        let path = write(&directory, name, &attached(PROGRAM, tail, signed));
        assert_eq!(holder_at(&path).unwrap(), None, "{name}");
        assert!(matches!(
            run(&mut Opening::file(path, Purpose::Ask)),
            Ok(Opened::File(_))
        ));
    }
    // ArcForge finds a RAR and a ZIP behind any program, and a 7z only behind one
    // for DOS or Windows.
    let rar = b"Rar!\x1a\x07\x01\0";
    for (name, image, tail, holder) in [
        ("rar.exe", PROGRAM, &rar[..], Some(Holder::Program("RAR"))),
        ("rar", &elf(), rar, Some(Holder::Program("RAR"))),
        ("zip", &elf(), &zip, Some(Holder::Program("ZIP"))),
        ("7z", &elf(), &seven, None),
    ] {
        let path = write(&directory, name, &attached(image, tail, false));
        assert_eq!(holder_at(&path).unwrap(), holder, "{name}");
    }
    let list = shelf(run(&mut Opening::file(
        directory.path().join("zip"),
        Purpose::List,
    )));
    assert_eq!(names(&list)[0].0, "readme.txt");
    // The mark of a program without a readable header is no program.
    let broken = write(&directory, "broken.exe", &[b"MZ", &zip[..]].concat());
    assert_eq!(holder_at(&broken).unwrap(), None);

    // The question comes for a member too, and its bytes stay readable.
    let setup = attached(PROGRAM, &zip, false);
    let outer = write(&directory, "outer.zip", &stored(&[("setup.exe", &setup)]));
    let mut opening = Opening::inside(&outer.join("setup.exe"), Purpose::Ask).unwrap();
    assert!(matches!(
        run(&mut opening),
        Ok(Opened::Archive(Holder::Program("ZIP")))
    ));
    opening.choose(Purpose::Bytes);
    assert_eq!(member(run(&mut opening)).1, setup);
}

#[test]
fn a_password_opens_data_and_names() {
    let archives = Archives::new();
    let mut opening = Opening::inside(
        &archives.path("locked.zip").join("HELLO.EXE"),
        Purpose::Browse,
    )
    .unwrap();
    assert!(matches!(run(&mut opening), Err(Error::PasswordRequired)));
    assert_eq!(opening.archive_path(), archives.path("locked.zip"));
    opening.set_password(password(&archives).to_uppercase());
    assert!(!format!("{opening:?}").contains("OPEN"));
    assert!(matches!(run(&mut opening), Err(Error::WrongPassword)));
    opening.set_password(password(&archives));
    assert_eq!(member(run(&mut opening)).1, PROGRAM);

    // The names of the ZIP are readable, and one password serves the list.
    let list = shelf(run(&mut Opening::file(
        archives.path("locked.zip"),
        Purpose::Browse,
    )));
    let mut first = list.open("HELLO.EXE", Purpose::Browse);
    assert!(matches!(run(&mut first), Err(Error::PasswordRequired)));
    first.set_password(password(&archives));
    assert_eq!(member(run(&mut first)).1, PROGRAM);
    let mut docs = list.clone();
    docs.enter("docs");
    assert_eq!(
        member(run(&mut docs.open("readme.txt", Purpose::Browse))).1,
        README
    );

    let mut sealed = Opening::file(archives.path("sealed.7z"), Purpose::Browse);
    assert!(matches!(run(&mut sealed), Err(Error::PasswordRequired)));
    sealed.set_password(password(&archives).to_uppercase());
    assert!(matches!(run(&mut sealed), Err(Error::WrongPassword)));
    sealed.set_password(password(&archives));
    let list = shelf(run(&mut sealed));
    assert_eq!(names(&list), [("HELLO.EXE".into(), RowKind::File)]);
    assert_eq!(
        member(run(&mut list.open("HELLO.EXE", Purpose::Browse))).1,
        PROGRAM
    );
    let error = open_source(&archives.path("sealed.7z").join("HELLO.EXE")).unwrap_err();
    assert_eq!(error.to_string(), "the archive needs a password");
}

#[test]
fn a_nested_archive_asks_for_its_own_password() {
    let archives = Archives::new();
    let directory = tempfile::tempdir().unwrap();
    let locked = fs::read(archives.path("locked.zip")).unwrap();
    let outer = write(&directory, "outer.zip", &stored(&[("locked.zip", &locked)]));
    let path = outer.join("locked.zip/docs/readme.txt");
    let mut opening = Opening::inside(&path, Purpose::Browse).unwrap();
    assert!(matches!(run(&mut opening), Err(Error::PasswordRequired)));
    assert_eq!(opening.archive_path(), outer.join("locked.zip"));
    opening.set_password(password(&archives));
    assert_eq!(member(run(&mut opening)), (path, README.to_vec()));
}

#[test]
fn damage_and_an_unknown_method_give_no_bytes() {
    let archives = Archives::new();
    let directory = tempfile::tempdir().unwrap();
    let mut damaged = fs::read(archives.path("tools.zip")).unwrap();
    let place = damaged
        .windows(README.len())
        .position(|bytes| bytes == README)
        .unwrap();
    damaged[place] ^= 1;
    let damaged = write(&directory, "damaged.zip", &damaged);
    let error = inside(&damaged.join("docs/readme.txt"), Purpose::Browse).unwrap_err();
    assert!(matches!(&error, Error::Failed(_)), "{error:?}");
    // Another member of the same archive is not damaged.
    assert_eq!(
        member(inside(&damaged.join("HELLO.EXE"), Purpose::Browse)).1,
        PROGRAM
    );

    let unknown = write(
        &directory,
        "unknown.zip",
        &stored_with(&[("a.txt", b"text")], 77),
    );
    let error = inside(&unknown.join("a.txt"), Purpose::Browse).unwrap_err();
    assert!(
        matches!(&error, Error::Failed(message) if message.contains("77")),
        "{error:?}"
    );

    for end in [3, 30, 400, 900] {
        let cut = &fs::read(archives.path("tools.zip")).unwrap()[..end];
        let cut = write(&directory, "cut.zip", cut);
        match run(&mut Opening::file(cut.clone(), Purpose::Browse)) {
            Ok(Opened::File(file)) => assert_eq!(file, cut),
            Err(Error::Failed(_)) => {}
            other => panic!("{end}: {other:?}"),
        }
    }
}

#[test]
fn archives_inside_each_other_stop_at_the_limit() {
    let directory = tempfile::tempdir().unwrap();
    let mut archive = stored(&[("end.txt", INNER)]);
    for _ in 1..MAX_DEPTH {
        archive = stored(&[("next.zip", &archive)]);
    }
    let path = |file: &Path, count: usize| {
        let mut path = file.to_owned();
        path.extend(vec!["next.zip"; count]);
        path.join("end.txt")
    };
    let deep = write(&directory, "deep.zip", &archive);
    assert_eq!(
        member(inside(&path(&deep, MAX_DEPTH - 1), Purpose::Browse)).1,
        INNER
    );
    let deeper = write(&directory, "deeper.zip", &stored(&[("next.zip", &archive)]));
    assert!(matches!(
        inside(&path(&deeper, MAX_DEPTH), Purpose::Browse),
        Err(Error::TooDeep)
    ));
}

#[test]
fn a_path_that_names_nothing_says_so() {
    let archives = Archives::new();
    let directory = tempfile::tempdir().unwrap();
    let text = write(&directory, "text.sh", b"#!/bin/sh\n");
    let archive = archives.path("tools.zip");
    let error = inside(&archive.join("docs/absent.txt"), Purpose::Browse).unwrap_err();
    assert_eq!(
        error,
        Error::Failed("the archive has no docs/absent.txt".into())
    );
    assert!(Opening::inside(&archive.with_file_name("absent.zip"), Purpose::Browse).is_none());
    assert!(
        Opening::inside(
            &archive.with_file_name("absent.zip").join("a"),
            Purpose::Browse
        )
        .is_none()
    );
    assert!(matches!(
        inside(&text.join("a"), Purpose::Browse),
        Err(Error::NotArchive)
    ));
    let canceled = AtomicBool::new(true);
    assert!(matches!(
        Opening::file(archive, Purpose::Browse).run(&canceled),
        Err(Error::Canceled)
    ));
}

#[test]
fn a_name_that_leads_out_of_the_archive_stays_inside() {
    let directory = tempfile::tempdir().unwrap();
    let file = write(
        &directory,
        "names.zip",
        &stored(&[
            ("../../escape.txt", b"1"),
            ("/root.txt", b"2"),
            ("same.txt", b"old"),
            ("same.txt", b"new"),
            ("same.txt/below.txt", b"3"),
        ]),
    );
    let list = shelf(run(&mut Opening::file(file.clone(), Purpose::Browse)));
    assert_eq!(
        names(&list),
        [
            ("%2E%2E".into(), RowKind::Folder),
            ("root.txt".into(), RowKind::File),
            ("same.txt".into(), RowKind::File),
            ("same.txt".into(), RowKind::Folder),
        ]
    );
    let read = |name: &str| member(inside(&file.join(name), Purpose::Browse)).1;
    assert_eq!(read("%2E%2E/%2E%2E/escape.txt"), b"1");
    assert_eq!(read("same.txt"), b"new");
    assert_eq!(read("same.txt/below.txt"), b"3");
}
