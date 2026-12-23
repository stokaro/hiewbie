//! The version resource: numbers and strings that a build puts into a PE file.

use crate::formats::{
    Endian, Executable, FormatError, PeResourceId, StructureRecord, u16_at, u32_at,
};
use crate::{ByteSource, Document};

const RT_VERSION: u32 = 16;
/// More of the resource stays unread.
const MAX_BYTES: u64 = 64 * 1024;
const MAX_STRINGS: usize = 256;
const FIXED_SIGNATURE: u32 = 0xfeef_04bd;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Version {
    /// The four parts of the file version and of the product version.
    pub numbers: Option<[[u16; 4]; 2]>,
    /// Name and text, from all languages in file order.
    pub strings: Vec<(String, String)>,
}

impl Version {
    /// The first text with this name.
    pub(crate) fn string(&self, name: &str) -> Option<&str> {
        self.strings
            .iter()
            .find(|(key, text)| key == name && !text.is_empty())
            .map(|(_, text)| text.as_str())
    }
}

impl Executable {
    /// Reads the first version resource of the image, if it has one.
    pub(crate) fn pe_version<S: ByteSource>(
        &self,
        document: &mut Document<S>,
    ) -> Result<Option<Version>, FormatError> {
        let Some(payload) = self
            .pe_resources
            .iter()
            .filter(|resource| resource.kind == PeResourceId::Number(RT_VERSION))
            .find_map(|resource| self.records.get(resource.record_index))
            .and_then(|record: &StructureRecord| record.target)
        else {
            return Ok(None);
        };
        let mut reader = self.detail_reader(document)?;
        let mut bytes = vec![0; payload.len.min(MAX_BYTES) as usize];
        let start = payload.offset.get() - reader.slice.offset.get();
        reader.read_into(start, &mut bytes)?;
        parse(&bytes)
            .map(Some)
            .ok_or_else(|| reader.invalid("damaged PE version resource", start))
    }
}

/// One block of the resource. All positions count from its first byte,
/// because every part is aligned to four bytes from there.
struct Block {
    key: String,
    value: usize,
    /// Declared size of the value: bytes, or characters for a text.
    value_size: usize,
    end: usize,
}

fn block(bytes: &[u8], at: usize, limit: usize) -> Option<Block> {
    let head = bytes.get(at..limit)?.get(..6)?;
    let size = usize::from(u16_at(head, 0, Endian::Little));
    if size < 6 {
        return None;
    }
    let end = (at + size).min(limit);
    let (key, after) = text(bytes, at + 6, end);
    Some(Block {
        key,
        value: after.next_multiple_of(4).min(end),
        value_size: usize::from(u16_at(head, 2, Endian::Little)),
        end,
    })
}

/// The UTF-16 text at `at` and the position after its zero.
fn text(bytes: &[u8], at: usize, end: usize) -> (String, usize) {
    let (units, _) = bytes[at.min(end)..end].as_chunks::<2>();
    let length = units.iter().position(|unit| *unit == [0, 0]);
    let units = &units[..length.unwrap_or(units.len())];
    let text = char::decode_utf16(units.iter().map(|&unit| u16::from_le_bytes(unit)))
        .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    (text, (at + units.len() * 2 + 2).min(end))
}

/// Calls `visit` for the blocks one after another until the end.
fn each_block(bytes: &[u8], start: usize, end: usize, mut visit: impl FnMut(&Block)) {
    let mut at = start;
    while let Some(block) = block(bytes, at, end) {
        visit(&block);
        at = block.end.next_multiple_of(4);
    }
}

fn parse(bytes: &[u8]) -> Option<Version> {
    let root = block(bytes, 0, bytes.len())?;
    if root.key != "VS_VERSION_INFO" {
        return None;
    }
    let mut version = Version::default();
    if let Some(fixed) = bytes[root.value..root.end].get(..24)
        && u32_at(fixed, 0, Endian::Little) == FIXED_SIGNATURE
    {
        let half = |at| u16_at(fixed, at, Endian::Little);
        version.numbers =
            Some([8, 16].map(|at| [half(at + 2), half(at), half(at + 6), half(at + 4)]));
    }
    let children = (root.value + root.value_size).next_multiple_of(4);
    each_block(bytes, children, root.end, |child| {
        if child.key != "StringFileInfo" {
            return;
        }
        each_block(bytes, child.value, child.end, |table| {
            each_block(bytes, table.value, table.end, |string| {
                if version.strings.len() < MAX_STRINGS {
                    let (value, _) = text(bytes, string.value, string.end);
                    version.strings.push((string.key.clone(), value));
                }
            });
        });
    });
    Some(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block in the way that resource compilers write it.
    fn write(key: &str, value: &[u8], text: bool, children: &[Vec<u8>]) -> Vec<u8> {
        let mut bytes = vec![0; 6];
        bytes.extend(key.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        bytes.extend(value);
        for child in children {
            bytes.resize(bytes.len().next_multiple_of(4), 0);
            bytes.extend(child);
        }
        let size = bytes.len() as u16;
        let units = value.len() as u16 / if text { 2 } else { 1 };
        bytes[..2].copy_from_slice(&size.to_le_bytes());
        bytes[2..4].copy_from_slice(&units.to_le_bytes());
        bytes[4] = u8::from(text);
        bytes
    }

    fn string(key: &str, value: &str) -> Vec<u8> {
        let value: Vec<u8> = value
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        write(key, &value, true, &[])
    }

    fn sample() -> Vec<u8> {
        let mut fixed = vec![0; 52];
        fixed[..4].copy_from_slice(&FIXED_SIGNATURE.to_le_bytes());
        for (at, value) in [(8, 2_u16), (10, 1), (12, 4), (14, 3), (16, 6), (18, 5)] {
            fixed[at..at + 2].copy_from_slice(&value.to_le_bytes());
        }
        let first = [string("CompanyName", "Zażółć"), string("Empty", "")];
        let second = [
            string("CompanyName", "second"),
            string("FileVersion", "1.2"),
        ];
        write(
            "VS_VERSION_INFO",
            &fixed,
            false,
            &[
                write(
                    "VarFileInfo",
                    &[],
                    true,
                    &[write("Translation", &[9, 4, 0xb0, 4], false, &[])],
                ),
                write(
                    "StringFileInfo",
                    &[],
                    true,
                    &[
                        write("040904b0", &[], true, &first),
                        write("041504b0", &[], true, &second),
                    ],
                ),
            ],
        )
    }

    #[test]
    fn numbers_and_strings_of_all_languages_are_read() {
        let version = parse(&sample()).unwrap();
        assert_eq!(version.numbers, Some([[1, 2, 3, 4], [5, 6, 0, 0]]));
        assert_eq!(version.string("CompanyName"), Some("Zażółć"));
        assert_eq!(version.string("FileVersion"), Some("1.2"));
        assert_eq!(version.string("Empty"), None);
        assert_eq!(version.strings.len(), 4);
    }

    #[test]
    fn a_cut_or_damaged_resource_ends_early() {
        let bytes = sample();
        for end in 0..bytes.len() {
            parse(&bytes[..end]);
        }
        for at in 0..bytes.len() {
            for value in [0, 1, 0xff] {
                let mut bytes = bytes.clone();
                bytes[at] = value;
                parse(&bytes);
            }
        }
        assert_eq!(parse(&string("Other", "text")), None);
        // The table says that it is longer than the resource.
        let version = parse(&bytes[..bytes.len() - 8]).unwrap();
        assert_eq!(version.string("CompanyName"), Some("Zażółć"));
    }
}
