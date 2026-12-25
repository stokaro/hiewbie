//! Tell an archive by its first bytes.

/// How many bytes at the start of a file [`is_archive`] looks at.
pub const PREFIX_BYTES: usize = 512;

/// The formats whose only purpose is to hold files, and the compressed
/// streams. Disk images and formats without a signature at the start are not
/// here, because their bytes can also be something else.
const SIGNATURES: [(usize, &[u8]); 19] = [
    (0, b"PK\x03\x04"),
    // An empty ZIP.
    (0, b"PK\x05\x06"),
    // A ZIP that was made for several volumes.
    (0, b"PK00PK\x03\x04"),
    (0, b"7z\xbc\xaf\x27\x1c"),
    (0, b"Rar!\x1a\x07"),
    (0, b"RE\x7e\x5e"),
    (0, b"\x1f\x8b\x08"),
    (0, b"\xfd7zXZ\0"),
    (0, b"\x28\xb5\x2f\xfd"),
    (0, b"\x04\x22\x4d\x18"),
    (0, b"LZIP"),
    (257, b"ustar"),
    (0, b"MSCF\0\0\0\0"),
    (0, b"!<arch>\n"),
    (0, b"xar!\0\x1c"),
    (0, b"070701"),
    (0, b"070702"),
    (0, b"070707"),
    (0, b"\xed\xab\xee\xdb"),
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
        // bzip2 has the size of its blocks and the mark of the first one.
        || at(0, b"BZh") && at(4, b"1AY&SY")
        // The third byte of compress holds the width of a code, 9 to 16 bits,
        // and two bits that are always clear.
        || at(0, b"\x1f\x9d")
            && matches!(prefix.get(2), Some(flags) if flags & 0x60 == 0 && (9..=16).contains(&(flags & 0x1f)))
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
            b"",
        ] {
            assert!(!is_archive(prefix), "{prefix:02x?}");
        }
        let mut tar = vec![0; PREFIX_BYTES];
        assert!(!is_archive(&tar));
        tar[257..262].copy_from_slice(b"ustar");
        assert!(is_archive(&tar));
        assert!(is_archive(b"\x1b\xf6-lh5-\x40\0"));
        assert!(is_archive(b"PK\x03\x04\x14\0"));
        assert!(is_archive(b"BZh91AY&SY\0"));
        assert!(is_archive(b"\x1f\x9d\x90a"));
    }
}
