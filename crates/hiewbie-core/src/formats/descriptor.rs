//! Entry points that name a function descriptor instead of code.

use super::{Endian, Executable, FormatError, Reader, VirtualAddress};
use crate::{ByteSource, FileOffset};

impl Executable {
    /// The code address in the descriptor that the entry point names, or why
    /// the descriptor leads to no code of the file. `None` without a
    /// descriptor. A 64-bit PowerPC ELF file of the first ABI and an IA-64 PE
    /// or TE image have one.
    #[must_use]
    pub const fn entry_descriptor(&self) -> Option<Result<VirtualAddress, &'static str>> {
        self.entry_descriptor
    }

    /// Whether the entry point names a descriptor and is at this offset.
    pub(crate) fn is_entry_descriptor(&self, offset: FileOffset) -> bool {
        self.entry_descriptor.is_some() && self.entry_place() == Some(offset)
    }

    fn entry_place(&self) -> Option<FileOffset> {
        self.unique_va_to_file(self.entry?).ok()
    }
}

fn is_code(image: &Executable, offset: FileOffset) -> bool {
    image
        .regions
        .iter()
        .any(|region| region.executable && region.file.contains(offset))
}

/// Read the descriptor of the entry point. Its first 8 bytes hold the address
/// of the code in the byte order of the file. A linker stores the preferred
/// address there, also where the loader relocates it.
///
/// The ABI of IA-64 images names a descriptor in every section. In a section
/// with code the bytes at the entry point decide: a descriptor names code, and
/// other bytes are the code of an image that breaks this rule.
pub(super) fn read_entry_descriptor<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &mut Executable,
) -> Result<(), FormatError> {
    let Some(offset) = image.entry_place() else {
        return Ok(());
    };
    let certain = image.is_function_descriptor(offset);
    if !certain && !image.is_ia64_image() {
        return Ok(());
    }
    let stored = image
        .regions
        .iter()
        .find(|region| region.file.contains(offset))
        .and_then(|region| region.file.end().ok())
        .map_or(0, |end| {
            let end = end.get().min(reader.document.len());
            end.saturating_sub(offset.get())
        });
    let code = if stored < 8 {
        Err("the function descriptor of the entry point is cut")
    } else {
        let relative = offset.get() - reader.slice.offset.get();
        let bytes = match reader.read::<8>(relative) {
            Ok(bytes) => bytes,
            Err(error @ FormatError::Document(_)) => return Err(error),
            // The rest of the image stays available past the read budget.
            Err(_) => {
                if certain {
                    image.entry_descriptor = Some(Err(
                        "the function descriptor of the entry point cannot be read",
                    ));
                }
                return Ok(());
            }
        };
        let address = VirtualAddress::new(match image.endian {
            Endian::Little => u64::from_le_bytes(bytes),
            Endian::Big => u64::from_be_bytes(bytes),
        });
        match image.unique_va_to_file(address) {
            Err(_) => Err("the function descriptor of the entry point names no byte of the file"),
            Ok(code) if is_code(image, code) => Ok(address),
            Ok(_) => Err("the function descriptor of the entry point names data"),
        }
    };
    if certain || code.is_ok() {
        image.entry_descriptor = Some(code);
    }
    Ok(())
}
