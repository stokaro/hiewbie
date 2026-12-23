//! `der` rules: one tag, length and value of a DER structure.

const TAGS: [&str; 37] = [
    "eoc",
    "bool",
    "int",
    "bit_str",
    "octet_str",
    "null",
    "obj_id",
    "obj_desc",
    "ext",
    "real",
    "enum",
    "embed",
    "utf8_str",
    "rel_oid",
    "time",
    "res2",
    "seq",
    "set",
    "num_str",
    "prt_str",
    "t61_str",
    "vid_str",
    "ia5_str",
    "utc_time",
    "gen_time",
    "gr_str",
    "vis_str",
    "gen_str",
    "univ_str",
    "char_str",
    "bmp_str",
    "date",
    "tod",
    "datetime",
    "duration",
    "oid-iri",
    "rel-oid-iri",
];

/// Bytes that a tag and its length can take here.
pub(super) const HEADER: usize = 32;

/// The most text of a value that a rule compares or prints.
const TEXT: usize = 127;

#[derive(Clone, Copy, Debug)]
pub(super) struct Element {
    tag: u32,
    pub(super) header: usize,
    pub(super) length: u64,
}

impl Element {
    /// `available` counts the bytes from the tag to the end of the file.
    pub(super) fn read(bytes: &[u8], available: u64) -> Option<Self> {
        let mut bytes = bytes.iter().copied().take(HEADER);
        let mut header = 0;
        let mut next = || {
            header += 1;
            bytes.next()
        };
        let mut tag = u32::from(next()? & 0x1f);
        if tag == 0x1f {
            loop {
                let byte = next()?;
                if byte < 0x80 {
                    // The last byte of a long tag starts the length for
                    // `file`; no rule uses such a tag.
                    break;
                }
                tag = tag.checked_mul(128)?.checked_add(u32::from(byte & 0x7f))?;
            }
        }
        let first = next()?;
        let mut length = u64::from(first & 0x7f);
        if first & 0x80 != 0 {
            let digits = length;
            length = 0;
            for _ in 0..digits {
                length = length.checked_mul(256)? | u64::from(next()?);
            }
        }
        (header as u64)
            .checked_add(length)
            .filter(|&end| end <= available)?;
        Some(Self {
            tag,
            header,
            length,
        })
    }

    /// Bytes of the value that [`Self::matches`] needs.
    pub(super) fn sample(&self) -> usize {
        usize::try_from(self.length).map_or(TEXT, |length| length.min(TEXT))
    }

    /// Compares the element with a rule such as `int3=020103` or `seq`. The
    /// result holds the printable value when the rule names one.
    pub(super) fn matches(&self, rule: &[u8], value: &[u8]) -> Option<String> {
        let rule = std::str::from_utf8(rule).ok()?;
        let name = TAGS.get(self.tag as usize)?;
        let mut rest = rule.strip_prefix(name)?;
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            let length: u64 = rest[..digits].parse().ok()?;
            if length != self.length {
                return None;
            }
            rest = &rest[digits..];
        }
        if rest.is_empty() {
            return Some(String::new());
        }
        let wanted = rest.strip_prefix('=')?;
        let text = self.text(value);
        (wanted == "x" || wanted == text).then_some(text)
    }

    fn text(&self, value: &[u8]) -> String {
        match (TAGS[self.tag as usize], value) {
            ("prt_str" | "utf8_str" | "ia5_str", _) => super::matcher::printable(value),
            ("utc_time", [a, b, c, d, e, f, g, h, i, j, k, l, ..]) => {
                let pair = |first: &u8, second: &u8| {
                    format!("{}{}", char::from(*first), char::from(*second))
                };
                format!(
                    "20{}-{}-{} {}:{}:{} GMT",
                    pair(a, b),
                    pair(c, d),
                    pair(e, f),
                    pair(g, h),
                    pair(i, j),
                    pair(k, l)
                )
            }
            _ => value
                .iter()
                .take(TEXT / 2)
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_are_read_and_compared() {
        let integer = Element::read(&[2, 1, 5], 3).expect("integer");
        assert_eq!((integer.header, integer.length), (2, 1));
        assert_eq!(integer.matches(b"int1=05", &[5]).as_deref(), Some("05"));
        assert_eq!(integer.matches(b"int1=x", &[5]).as_deref(), Some("05"));
        assert_eq!(integer.matches(b"int", &[5]).as_deref(), Some(""));
        assert_eq!(integer.matches(b"int2", &[5]), None);
        assert_eq!(integer.matches(b"seq", &[5]), None);
        let sequence = Element::read(&[0x30, 0x82, 1, 0], 260).expect("sequence");
        assert_eq!((sequence.header, sequence.length), (4, 256));
        let time = Element::read(&[0x17, 13], 15).expect("time");
        assert_eq!(
            time.matches(b"utc_time=x", b"200102030405Z").as_deref(),
            Some("2020-01-02 03:04:05 GMT")
        );
    }

    #[test]
    fn damaged_elements_are_refused() {
        assert!(Element::read(&[], 0).is_none());
        assert!(Element::read(&[0x30], 1).is_none());
        assert!(Element::read(&[0x30, 0x82, 1, 0], 259).is_none());
        assert!(Element::read(&[0x30, 0x89, 1, 0, 0, 0, 0, 0, 0, 0, 0], u64::MAX).is_none());
        assert!(Element::read(&[0x1f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 1], 90).is_none());
    }
}
