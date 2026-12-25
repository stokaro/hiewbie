//! Records as rows of Decode, for the decoder of the microcode plugin.

use hiewbie_decoder_guest::{Instruction, Kind, MAX_TEXT, Record as Bytes, Role as Span};

use crate::{Profile, Role, Status, TargetKind};

/// What stands behind the text of a row that is cut.
const CUT: &str = "...";

impl Profile {
    /// Write the record as an instruction. Its text is the text of the
    /// listing, then the logical address as a comment when the profile knows
    /// it and the row has room.
    pub fn instruction(&self, bytes: &Bytes<'_>, out: &mut Instruction) {
        let size = bytes.bytes.len();
        let Some(record) = self.decode(bytes.number, bytes.bytes) else {
            return;
        };
        let word = record.word.unwrap_or(0);
        match record.status {
            Status::Decoded => {}
            Status::Truncated => return out.truncated(record.length),
            Status::Unknown => {
                out.unknown(size);
                return out.reason(&format!("word 0x{word:X}"));
            }
            Status::Padding => {
                out.unknown(size);
                return out.reason(&format!("padding is not zero, word 0x{word:X}"));
            }
        }
        let (text, parts) = record.text();
        let end = if text.len() <= MAX_TEXT {
            text.len()
        } else {
            MAX_TEXT - CUT.len()
        };
        out.start_with(size, &[]);
        let mut at = 0;
        for part in &parts {
            if part.range.end > end {
                break;
            }
            let role = match part.role {
                Role::Name => Span::Mnemonic,
                Role::Symbol => Span::Register,
                // The number or the name of a destination is not an address in
                // the file, so the editor must not change it.
                Role::Number | Role::Target => Span::Immediate,
            };
            out.push(&text[at..part.range.start]);
            out.part(role, |out| out.push(&text[part.range.clone()]));
            at = part.range.end;
        }
        // The text is ASCII, so every byte is a character.
        out.push(&text[at..end]);
        if end < text.len() {
            out.push(CUT);
        } else if let (Some(address), Some(width)) = (record.address, self.address_digits()) {
            let comment = format!(" ; {address:0width$X}");
            if end + comment.len() <= MAX_TEXT {
                out.push(&comment);
            }
        }
        for target in parts.iter().filter_map(|part| part.target) {
            let kind = match target.kind {
                TargetKind::Jump => Kind::Jump,
                TargetKind::Branch => Kind::Branch,
                TargetKind::Call => Kind::Call,
            };
            out.target(kind, bytes.address_of(target.record));
        }
    }
}
