//! Descriptive load commands whose payload is stored entirely inside the command.

use crate::file_text;
use std::fmt::Write as _;

use super::super::{
    Endian, Executable, FileRange, FormatError, MAX_FORMAT_READ_BYTES, Reader, StructureStatus,
    u32_at, u64_at,
};
use crate::ByteSource;

const MAX_INLINE_READ_BYTES: usize = 128 * 1024;
// Each browsable numeric value occupies at least one stored 32-bit word.
pub(super) const MAX_FIELDS: usize = MAX_INLINE_READ_BYTES / size_of::<u32>();
const MAX_STRING_BYTES: usize = 1024;
const MAX_PREVIEW_CHARS: usize = 80;
const MAX_BUILD_TOOLS: usize = 16;
const DYLIB_USE_MARKER: u32 = 0x1a74_1800;

#[derive(Clone, Copy)]
enum Payload {
    String,
    Dylib,
    Uuid,
    MinimumVersion,
    SourceVersion,
    BuildVersion,
}

pub(super) struct Command {
    ordinal: usize,
    record: usize,
    start: u64,
    kind: u32,
    name: &'static str,
    payload: Payload,
}

impl Command {
    pub(super) fn new(kind: u32, record: usize, ordinal: usize, start: u64) -> Option<Self> {
        use Payload::*;
        let (name, payload) = match kind {
            0xc => ("LC_LOAD_DYLIB", Dylib),
            0xd => ("LC_ID_DYLIB", Dylib),
            0xe => ("LC_LOAD_DYLINKER", String),
            0xf => ("LC_ID_DYLINKER", String),
            0x12 => ("LC_SUB_FRAMEWORK", String),
            0x13 => ("LC_SUB_UMBRELLA", String),
            0x14 => ("LC_SUB_CLIENT", String),
            0x15 => ("LC_SUB_LIBRARY", String),
            0x8000_0018 => ("LC_LOAD_WEAK_DYLIB", Dylib),
            0x1b => ("LC_UUID", Uuid),
            0x8000_001c => ("LC_RPATH", String),
            0x8000_001f => ("LC_REEXPORT_DYLIB", Dylib),
            0x20 => ("LC_LAZY_LOAD_DYLIB", Dylib),
            0x8000_0023 => ("LC_LOAD_UPWARD_DYLIB", Dylib),
            0x24 => ("LC_VERSION_MIN_MACOSX", MinimumVersion),
            0x25 => ("LC_VERSION_MIN_IPHONEOS", MinimumVersion),
            0x27 => ("LC_DYLD_ENVIRONMENT", String),
            0x2a => ("LC_SOURCE_VERSION", SourceVersion),
            0x2f => ("LC_VERSION_MIN_TVOS", MinimumVersion),
            0x30 => ("LC_VERSION_MIN_WATCHOS", MinimumVersion),
            0x32 => ("LC_BUILD_VERSION", BuildVersion),
            _ => return None,
        };
        Some(Self {
            ordinal,
            record,
            start,
            kind,
            name,
            payload,
        })
    }
}

type Fields = Vec<(String, u64, u64, u64)>;

pub(super) fn inspect<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
    commands: &[Command],
) -> Result<(), FormatError> {
    // Let mappings, relocation tables, and other required records use their
    // existing budget before reading optional descriptive metadata.
    let limit = (reader.read_bytes + MAX_INLINE_READ_BYTES).min(MAX_FORMAT_READ_BYTES);
    let mut field_room = MAX_FIELDS;
    for command in commands {
        let size = image.records[command.record].record.len;
        image.records[command.record].name =
            format!("Command[{}] {}", command.ordinal, command.name);
        let mut fields = Vec::new();
        let decoded = decode(reader, command, size, image.endian, limit, &mut fields);
        let fields_kept = fields.len().min(field_room);
        let fields_capped = fields.len() > fields_kept;
        for (name, value, offset, width) in fields.into_iter().take(fields_kept) {
            reader.field(
                image,
                format!("Command[{}].{name}", command.ordinal),
                value,
                offset,
                width,
            )?;
        }
        field_room -= fields_kept;
        let record = &mut image.records[command.record];
        match decoded {
            Ok((detail, target)) => {
                record.status = StructureStatus::Interpreted;
                record.detail = detail;
                record.target = Some(target);
            }
            Err(error @ FormatError::Document(_)) => return Err(error),
            Err(error) => record.detail = format!("{error}. Command bytes remain available."),
        }
        if fields_capped {
            record.detail.push_str(" Numeric header fields capped.");
        }
    }
    Ok(())
}

fn decode<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    command: &Command,
    size: u64,
    endian: Endian,
    limit: usize,
    fields: &mut Fields,
) -> Result<(String, FileRange), FormatError> {
    let at = command.start;
    let width: usize = match command.payload {
        Payload::String => 12,
        Payload::Dylib | Payload::Uuid | Payload::BuildVersion => 24,
        Payload::MinimumVersion | Payload::SourceVersion => 16,
    };
    if size < width as u64
        || matches!(
            command.payload,
            Payload::Uuid | Payload::MinimumVersion | Payload::SourceVersion
        ) && size != width as u64
    {
        return Err(reader.invalid("invalid Mach-O inline load-command size", at + 4));
    }
    let mut bytes = [0; 24];
    reader.read_into_with_limit(at, &mut bytes[..width], limit)?;
    let word = |offset| u32_at(&bytes, offset, endian);
    let mut field = |name: &str, relative, value: u32| {
        fields.push((name.into(), u64::from(value), at + relative, 4));
    };
    match command.payload {
        Payload::String | Payload::Dylib => {
            let offset = u64::from(word(8));
            field("StringOffset", 8, word(8));
            let mut minimum = width as u64;
            let mut detail = String::new();
            if matches!(command.payload, Payload::Dylib) {
                let marker = word(12);
                if matches!(command.kind, 0xc | 0x8000_0018)
                    && offset == 28
                    && marker == DYLIB_USE_MARKER
                {
                    minimum = 28;
                    if size < minimum {
                        return Err(reader.invalid("Mach-O dylib-use flags are truncated", at + 24));
                    }
                    let mut flags = [0; 4];
                    reader.read_into_with_limit(at + 24, &mut flags, limit)?;
                    let flags = u32_at(&flags, 0, endian);
                    field("UseMarker", 12, marker);
                    field("UseFlags", 24, flags);
                    let _ = write!(detail, "use flags 0x{flags:X}; ");
                } else {
                    field("Timestamp", 12, marker);
                    let _ = write!(detail, "timestamp 0x{marker:X}; ");
                }
                field("CurrentVersion", 16, word(16));
                field("CompatibilityVersion", 20, word(20));
                let _ = write!(
                    detail,
                    "current version {}; compatibility version {}; ",
                    version(word(16)),
                    version(word(20))
                );
            }
            if offset < minimum || offset >= size {
                return Err(reader.invalid("Mach-O string is outside its load command", at + 8));
            }
            let mut string = [0; MAX_STRING_BYTES];
            let available = (size - offset).min(MAX_STRING_BYTES as u64) as usize;
            reader.read_into_with_limit(at + offset, &mut string[..available], limit)?;
            let end = string[..available]
                .iter()
                .position(|&byte| byte == 0)
                .ok_or_else(|| {
                    reader.invalid(
                        "Mach-O string is unterminated or exceeds the 1024-byte inspection limit",
                        at + offset,
                    )
                })?;
            if end == 0 {
                return Err(reader.invalid("Mach-O inline string is empty", at + offset));
            }
            let value = file_text(&string[..end]);
            let preview = value
                .char_indices()
                .nth(MAX_PREVIEW_CHARS)
                .map_or(value.len(), |(at, _)| at);
            let _ = write!(detail, "string \"{}\"", &value[..preview]);
            if preview < value.len() {
                detail.push_str(" [preview capped]");
            }
            Ok((detail, reader.range(at + offset, (end + 1) as u64)?))
        }
        Payload::Uuid => {
            let mut detail = String::from("UUID ");
            for (index, byte) in bytes[8..24].iter().enumerate() {
                if matches!(index, 4 | 6 | 8 | 10) {
                    detail.push('-');
                }
                let _ = write!(detail, "{byte:02x}");
            }
            Ok((detail, reader.range(at + 8, 16)?))
        }
        Payload::MinimumVersion => {
            field("MinimumOS", 8, word(8));
            field("SDK", 12, word(12));
            let detail = format!("minimum OS {}; SDK {}", version(word(8)), version(word(12)));
            Ok((detail, reader.range(at + 8, 8)?))
        }
        Payload::SourceVersion => {
            let value = u64_at(&bytes, 8, endian);
            fields.push(("SourceVersion".into(), value, at + 8, 8));
            let detail = format!(
                "source version {}.{}.{}.{}.{}",
                value >> 40,
                (value >> 30) & 1023,
                (value >> 20) & 1023,
                (value >> 10) & 1023,
                value & 1023
            );
            Ok((detail, reader.range(at + 8, 8)?))
        }
        Payload::BuildVersion => {
            let platform = word(8);
            let count = u64::from(word(20));
            field("Platform", 8, platform);
            field("MinimumOS", 12, word(12));
            field("SDK", 16, word(16));
            field("ToolCount", 20, word(20));
            if size != 24 + count * 8 {
                return Err(reader.invalid(
                    "Mach-O build tool table does not fit its declared command size",
                    at + 20,
                ));
            }
            let mut detail = format!(
                "platform {platform}; minimum OS {}; SDK {}; {count} build tools",
                version(word(12)),
                version(word(16))
            );
            for index in 0..count.min(MAX_BUILD_TOOLS as u64) {
                let offset = at + 24 + index * 8;
                let mut tool = [0; 8];
                reader.read_into_with_limit(offset, &mut tool, limit)?;
                let kind = u32_at(&tool, 0, endian);
                let value = u32_at(&tool, 4, endian);
                let tool_name = match kind {
                    1 => "clang".into(),
                    2 => "swift".into(),
                    3 => "ld".into(),
                    _ => format!("tool {kind}"),
                };
                let _ = write!(detail, "; {tool_name} {}", version(value));
                fields.push((format!("Tool[{index}].Kind"), u64::from(kind), offset, 4));
                fields.push((
                    format!("Tool[{index}].Version"),
                    u64::from(value),
                    offset + 4,
                    4,
                ));
            }
            if count > MAX_BUILD_TOOLS as u64 {
                detail.push_str("; build tool preview capped at 16 entries");
            }
            let target = if count == 0 {
                reader.range(at + 8, 16)?
            } else {
                reader.range(at + 24, count * 8)?
            };
            Ok((detail, target))
        }
    }
}

pub(super) fn version(value: u32) -> String {
    format!("{}.{}.{}", value >> 16, (value >> 8) & 255, value & 255)
}
