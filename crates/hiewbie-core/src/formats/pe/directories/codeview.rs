use super::{FileRange, Reader, StructureStatus, relative};
use crate::ByteSource;
use crate::Document;
use crate::formats::{Endian, Executable, FormatError, u16_at, u32_at};

const MAX_PATH_BYTES: usize = 512;
const MAX_DISPLAY_BYTES: usize = 512;

/// The PDB file that belongs to an image.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CodeView {
    build: Build,
    pub age: u32,
    /// The path that the linker stored, cut to its display size.
    pub path: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Build {
    Guid(String),
    Signature { offset: u32, signature: u32 },
}

impl CodeView {
    /// The identifier that a debugger compares with that of the PDB file.
    pub(crate) fn identifier(&self) -> String {
        match &self.build {
            Build::Guid(guid) => guid.clone(),
            Build::Signature { signature, .. } => format!("{signature:08X}"),
        }
    }
}

impl Executable {
    /// Reads the reference to a PDB file, if the debug directory has one.
    pub(crate) fn pdb<S: ByteSource>(
        &self,
        document: &mut Document<S>,
    ) -> Result<Option<CodeView>, FormatError> {
        let mut reader = self.detail_reader(document)?;
        for entry in &self.debug_entries {
            if entry.kind == crate::formats::DebugEntry::CODE_VIEW
                && let Some(payload) = entry.payload
                && let Ok(found) = read(&mut reader, payload)?
            {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }
}

/// The inner error says what is wrong with the stored bytes.
fn read<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    span: FileRange,
) -> Result<Result<CodeView, String>, FormatError> {
    let start = relative(reader, span);
    if span.len < 4 {
        return Ok(Err("truncated CodeView signature".into()));
    }
    let signature = reader.read::<4>(start)?;
    let prefix = match &signature {
        b"RSDS" => 24,
        b"NB10" => 16,
        _ => return Ok(Err(format!("unknown CodeView signature {signature:02X?}"))),
    };
    if span.len <= prefix {
        return Ok(Err("truncated CodeView reference or missing path".into()));
    }
    let mut fields = [0; 24];
    reader.read_into(start, &mut fields[..prefix as usize])?;
    let length = (span.len - prefix).min((MAX_PATH_BYTES + 1) as u64) as usize;
    let mut path = [0; MAX_PATH_BYTES + 1];
    reader.read_into(start + prefix, &mut path[..length])?;
    let Some(end) = path[..length].iter().position(|byte| *byte == 0) else {
        return Ok(Err(
            "unterminated CodeView path or path exceeds 512 bytes".into()
        ));
    };
    if end == 0 {
        return Ok(Err("empty CodeView path".into()));
    }
    let mut path = String::from_utf8_lossy(&path[..end]).into_owned();
    let mut end = path.len().min(MAX_DISPLAY_BYTES);
    while !path.is_char_boundary(end) {
        end -= 1;
    }
    if end < path.len() {
        path.truncate(end);
        path.push('…');
    }
    let word = |at| u32_at(&fields, at, Endian::Little);
    let half = |at| u16_at(&fields, at, Endian::Little);
    let (build, age) = if prefix == 24 {
        let guid = format!(
            "{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
            word(4),
            half(8),
            half(10),
            fields[12],
            fields[13],
            fields[14],
            fields[15],
            fields[16],
            fields[17],
            fields[18],
            fields[19],
        );
        (Build::Guid(guid), word(20))
    } else {
        let build = Build::Signature {
            offset: word(4),
            signature: word(8),
        };
        (build, word(12))
    };
    Ok(Ok(CodeView { build, age, path }))
}

pub(super) fn describe<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    span: FileRange,
    detail: &mut String,
) -> Result<StructureStatus, FormatError> {
    let CodeView { build, age, path } = match read(reader, span)? {
        Ok(found) => found,
        Err(problem) => {
            detail.push_str("; ");
            detail.push_str(&problem);
            return Ok(StructureStatus::Unsupported);
        }
    };
    detail.push_str(&match build {
        Build::Guid(guid) => format!("; CodeView RSDS GUID {guid}; age {age}"),
        Build::Signature { offset, signature } => {
            format!("; CodeView NB10 offset 0x{offset:X}; signature 0x{signature:08X}; age {age}")
        }
    });
    detail.push_str(&format!(
        "; external PDB path {path}; external symbols not loaded"
    ));
    Ok(StructureStatus::Interpreted)
}
