//! Tell an archive by its first bytes.

/// How many bytes at the start of a file [`is_archive`] looks at. An ISO 9660
/// image has its mark behind 32 KiB for the system.
pub const PREFIX_BYTES: usize = 0x8006;

/// The formats whose purpose is to hold files, and the compressed streams that
/// ArcForge reads. Disk images other than ISO 9660 and formats without a
/// signature at the start are not here, because their bytes can also be
/// something else.
const SIGNATURES: [(usize, &[u8]); 23] = [
    (0, b"PK\x03\x04"),
    // An empty ZIP.
    (0, b"PK\x05\x06"),
    // A ZIP that was made for several volumes.
    (0, b"PK00PK\x03\x04"),
    (0, SEVEN_Z),
    (0, b"Rar!\x1a\x07"),
    (0, b"RE\x7e\x5e"),
    (0, b"\x1f\x8b\x08"),
    (0, b"\xfd7zXZ\0"),
    (0, b"\x28\xb5\x2f\xfd"),
    (0, b"\x04\x22\x4d\x18"),
    (0, b"LZIP"),
    (257, b"ustar"),
    (0, b"MSCF\0\0\0\0"),
    // ACE has the checksum, the size, the type and the flags of its first header in
    // front.
    (7, b"**ACE**"),
    (0, b"!<arch>\n"),
    (0, b"xar!\0\x1c"),
    (0, b"070701"),
    (0, b"070702"),
    (0, b"070707"),
    (0, b"\xed\xab\xee\xdb"),
    (0, b"MSWIM\0\0\0"),
    (0, b"ITSF"),
    (0x8001, b"CD001"),
];

/// Whether the start of a file is the start of an archive.
pub fn is_archive(prefix: &[u8]) -> bool {
    let at = |offset: usize, magic: &[u8]| {
        prefix
            .get(offset..)
            .is_some_and(|rest| rest.starts_with(magic))
    };
    SIGNATURES.iter().any(|(offset, magic)| at(*offset, magic))
        // LHA has the length and the checksum of its first header in front.
        || (at(2, b"-lh") || at(2, b"-lz")) && at(6, b"-")
        // The mark of ARJ is also x86 code. The size of the first header, the size
        // of its fixed part and the type 2 of the main header follow it.
        || at(0, b"\x60\xea")
            && at(10, b"\x02")
            && matches!(prefix.get(2..5), Some(&[low, high, fixed])
                if (30..=2600).contains(&u16::from_le_bytes([low, high]))
                    && (30..=u16::from_le_bytes([low, high])).contains(&u16::from(fixed)))
        // bzip2 has the size of its blocks and the mark of the first one.
        || at(0, b"BZh") && at(4, b"1AY&SY")
        // The third byte of compress holds the width of a code, 9 to 16 bits,
        // and two bits that are always clear.
        || at(0, b"\x1f\x9d")
            && matches!(prefix.get(2), Some(flags) if flags & 0x60 == 0 && (9..=16).contains(&(flags & 0x1f)))
}

const SEVEN_Z: &[u8] = b"7z\xbc\xaf\x27\x1c";

/// The end record of a ZIP without its comment.
const ZIP_END: usize = 22;
/// The end record of a ZIP and its comment, in one read of a document. Only the 21
/// longest comments do not fit.
pub const TAIL_BYTES: usize = 64 * 1024;

/// The format of an archive that ArcForge finds behind a program and that starts
/// here: RAR behind any program, 7z behind one for DOS or Windows, and a ZIP that
/// ends the file.
pub fn attached(program: &[u8], prefix: &[u8], tail: &[u8]) -> Option<&'static str> {
    let starts = |marks: &[&[u8]]| marks.iter().any(|mark| prefix.starts_with(mark));
    if starts(&[b"Rar!\x1a\x07", b"RE\x7e\x5e"]) {
        Some("RAR")
    } else if starts(&[b"PK\x03\x04", b"PK00PK\x03\x04"]) && ends_zip(tail) {
        Some("ZIP")
    } else if program.starts_with(b"MZ")
        && (prefix.starts_with(SEVEN_Z) || is_configured_7z(prefix))
    {
        Some("7z")
    } else {
        None
    }
}

/// Whether the end record of a ZIP and its comment end the file.
fn ends_zip(tail: &[u8]) -> bool {
    let at = |start: usize| {
        let record = &tail[start..];
        record.starts_with(b"PK\x05\x06")
            && record.len() - ZIP_END == usize::from(u16::from_le_bytes([record[20], record[21]]))
    };
    (0..(tail.len() + 1).saturating_sub(ZIP_END)).rev().any(at)
}

/// Whether the settings of a 7-Zip installer start here, with the archive
/// behind them.
fn is_configured_7z(prefix: &[u8]) -> bool {
    const END: &[u8] = b";!@InstallEnd@!";
    let Some(settings) = prefix.strip_prefix(b";!@Install@!UTF-8!") else {
        return false;
    };
    let end = settings.windows(END.len()).position(|part| part == END);
    // An empty line can follow the settings.
    end.is_some_and(|end| {
        let archive = settings[end + END.len()..].trim_ascii_start();
        archive.starts_with(SEVEN_Z)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_and_text_are_no_archives() {
        for prefix in [
            &b"MZ\x90\0"[..],
            b"\x7fELF\x02\x01\x01",
            b"\xcf\xfa\xed\xfe",
            b"\xca\xfe\xba\xbe",
            b"PK",
            b"BZhang wrote this",
            b"\x1f\x9d\xff\xff",
            b"plain text about -lh5- and ustar",
            b"a text about **ACE**",
            // pusha; jmp 0:2A
            b"\x60\xea\x2a\0\0\0\x90\x90\x90\x90\x02",
            b"",
        ] {
            assert!(!is_archive(prefix), "{prefix:02x?}");
        }
        let mut tar = vec![0; PREFIX_BYTES];
        assert!(!is_archive(&tar));
        tar[257..262].copy_from_slice(b"ustar");
        assert!(is_archive(&tar));
        let mut iso = vec![0; PREFIX_BYTES];
        iso[0x8000..0x8006].copy_from_slice(b"\x01CD001");
        assert!(is_archive(&iso));
        assert!(!is_archive(&iso[..PREFIX_BYTES - 1]));
        assert!(is_archive(b"\x1b\xf6-lh5-\x40\0"));
        assert!(is_archive(b"\x60\xea\x2a\0\x22\x0b\x01\x0b\x10\0\x02"));
        assert!(is_archive(b"MSWIM\0\0\0\xd0"));
        assert!(is_archive(b"\x04\x22\x4d\x18\x64\x40"));
        assert!(is_archive(b"\x6e\x1b\x31\0\0\0\x90**ACE**\x14"));
        assert!(is_archive(b"PK\x03\x04\x14\0"));
        assert!(is_archive(b"BZh91AY&SY\0"));
        assert!(is_archive(b"\x1f\x9d\x90a"));
    }

    #[test]
    fn the_reader_finds_these_archives_behind_a_program() {
        const ELF: &[u8] = b"\x7fELF\x02";
        const PE: &[u8] = b"MZ\x90\0";
        let end = [&b"file data PK\x05\x06"[..], &[0; 18]].concat();
        for (archive, behind_elf) in [
            (&b"PK\x03\x04\x14\0"[..], true),
            (b"Rar!\x1a\x07\x01\0", true),
            (b"Rar!\x1a\x07\0", true),
            (SEVEN_Z, false),
        ] {
            assert!(attached(PE, archive, &end).is_some(), "{archive:02x?}");
            let found = attached(ELF, archive, &end).is_some();
            assert_eq!(found, behind_elf, "{archive:02x?}");
        }
        for other in [&b"MSCF\0\0\0\0"[..], b"\x1f\x8b\x08", b"!<arch>\n", b""] {
            assert_eq!(attached(PE, other, &end), None, "{other:02x?}");
        }
    }

    #[test]
    fn a_zip_behind_a_program_ends_the_file() {
        let end = |comment: &[u8], behind: &[u8]| {
            let length = (comment.len() as u16).to_le_bytes();
            let record = [&b"PK\x05\x06"[..], &[0; 16], &length, comment, behind].concat();
            ends_zip(&record)
        };
        assert!(end(b"", b""));
        assert!(end(b"made by PK\x05\x06", b""));
        assert!(!end(b"", b"certificate"));
        assert!(!end(b"comment", b"\0"));
        assert!(!ends_zip(b""));
        assert!(!ends_zip(b"PK\x05\x06"));
    }

    #[test]
    fn settings_of_an_installer_stand_in_front_of_a_7z() {
        let settings = b";!@Install@!UTF-8!\r\nTitle=\"Tools\"\r\n;!@InstallEnd@!";
        let magic = b"7z\xbc\xaf\x27\x1c\0\x04";
        for between in [&b""[..], b"\r\n"] {
            assert!(is_configured_7z(&[settings, between, magic].concat()));
        }
        assert!(!is_configured_7z(settings));
        assert!(!is_configured_7z(&[&settings[..], b"MZ"].concat()));
        assert!(!is_configured_7z(magic));
    }
}
