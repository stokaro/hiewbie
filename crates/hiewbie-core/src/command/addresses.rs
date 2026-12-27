//! All numbers that name the byte at the cursor.

use super::Editor;
use crate::ByteSource;
use crate::formats::{BinaryFormat, Executable};

const NO_SECTION: &str = "none, no section has this byte";

/// Whether the headers of the format count from the start of the image.
pub(super) fn has_rvas(image: &Executable) -> bool {
    matches!(
        image.format,
        BinaryFormat::Pe32 | BinaryFormat::Pe64 | BinaryFormat::Te32 | BinaryFormat::Te64
    )
}

fn hex(value: u64) -> String {
    match u32::try_from(value) {
        Ok(value) => format!("{value:08X}"),
        Err(_) => format!("{:08X}`{:08X}", value >> 32, value as u32),
    }
}

impl<S: ByteSource> Editor<S> {
    /// The file offset, the address, the RVA and the section of the byte at the
    /// cursor. A number that does not exist has the reason in its place.
    pub fn cursor_addresses(&mut self) -> Vec<(&'static str, String)> {
        self.refresh_analysis();
        let offset = self.cursor;
        let mut rows = vec![("File offset", hex(offset.get()))];
        let base = self.display_base;
        if base.delta() != 0 {
            let shown = base.apply(offset.get());
            let digits = u64::try_from(shown.unsigned_abs()).map_or_else(|_| "?".into(), hex);
            let sign = if shown < 0 { "-" } else { "+" };
            rows.push(("With Base", format!("{sign}{digits}")));
        }
        let image = self.executable();
        let raw = image.is_none() && self.address_map().is_none();
        let address = self.analysis.address_at(offset);
        rows.push((
            "Address",
            match &address {
                Ok((address, true)) if !raw || address.get() != offset.get() => {
                    format!(".{}", hex(address.get()))
                }
                Ok((_, true)) => "none, the file has no addresses".into(),
                Ok((_, false)) => NO_SECTION.into(),
                Err(error) => format!("none, {error}"),
            },
        ));
        rows.push((
            "RVA",
            match (image.filter(|image| has_rvas(image)), &address) {
                (Some(image), Ok((address, true))) => match image.va_to_rva(*address) {
                    Ok(rva) => hex(rva.get()),
                    Err(error) => format!("none, {error}"),
                },
                (Some(_), _) => NO_SECTION.into(),
                (None, _) => "none, only PE and TE files have it".into(),
            },
        ));
        let section = image.and_then(|image| {
            image
                .regions
                .iter()
                .find(|region| region.file.contains(offset))
        });
        rows.push((
            "Section",
            match (image, section) {
                (_, Some(region)) => format!(
                    "{}, byte {:X}h of {:X}h",
                    region.name,
                    offset.get() - region.file.offset.get(),
                    region.file.len
                ),
                (Some(_), None) => "none".into(),
                (None, _) => "none, the file has no sections".into(),
            },
        ));
        rows
    }
}

#[cfg(test)]
mod tests {
    use crate::formats::VirtualAddress;
    use crate::{Command, Document, Editor, FileOffset, MemorySource};

    fn rows(editor: &mut Editor<MemorySource>, offset: u64) -> Vec<String> {
        editor
            .dispatch(Command::Goto(FileOffset::new(offset)))
            .unwrap();
        editor
            .cursor_addresses()
            .into_iter()
            .map(|(name, text)| format!("{name}: {text}"))
            .collect()
    }

    fn editor(bytes: &[u8]) -> Editor<MemorySource> {
        Editor::new(Document::new(MemorySource::new(bytes.to_vec())), false)
    }

    #[test]
    fn a_pe_byte_has_every_number_and_goto_takes_each_of_them() {
        let mut image = crate::symbol_fixtures::pe64();
        let end = image.len() as u64;
        image.extend([0; 32]);
        let mut pe = editor(&image);
        let shown = rows(&mut pe, 0x21a);
        assert_eq!(shown[0], "File offset: 0000021A");
        assert_eq!(shown[1], "Address: .00000001`4000101A");
        assert_eq!(shown[2], "RVA: 0000101A");
        assert!(
            shown[3].starts_with("Section: .text, byte 1Ah of "),
            "{shown:?}"
        );
        for input in ["21A", ".14000101A", "rva 101A", "RVA:101a", ".101A"] {
            pe.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
            pe.goto_display_expression(input).unwrap();
            assert_eq!(pe.cursor(), FileOffset::new(0x21a), "{input}");
        }
        // Bytes after the sections.
        let shown = rows(&mut pe, end + 1);
        assert_eq!(shown[1], "Address: none, no section has this byte");
        assert_eq!(shown[2], "RVA: none, no section has this byte");
        assert_eq!(shown[3], "Section: none");
        for input in ["rva 7FFFFFFF", "rva", "rva x"] {
            assert!(pe.goto_display_expression(input).is_err(), "{input}");
            assert_eq!(pe.cursor(), FileOffset::new(end + 1));
        }
    }

    #[test]
    fn a_raw_file_says_what_it_does_not_have() {
        let mut raw = editor(&[0x90; 0x40]);
        assert_eq!(
            rows(&mut raw, 0x10),
            [
                "File offset: 00000010",
                "Address: none, the file has no addresses",
                "RVA: none, only PE and TE files have it",
                "Section: none, the file has no sections",
            ]
        );
        let error = raw.goto_expression("rva 10").unwrap_err().to_string();
        assert!(
            error.contains("Only PE and TE files have an RVA"),
            "{error}"
        );
        raw.dispatch(Command::SetRawBase(VirtualAddress::new(0x8000)))
            .unwrap();
        assert_eq!(rows(&mut raw, 0x10)[1], "Address: .00008010");
        raw.dispatch(Command::SetDisplayBase(crate::DisplayBaseRequest::Add(
            0x100,
        )))
        .unwrap();
        assert_eq!(rows(&mut raw, 0x10)[1], "With Base: +00000110");
    }
}
