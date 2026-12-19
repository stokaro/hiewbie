//! The DLLs a 32-bit PE image imports, read from its bytes.
//!
//! When Windows cannot load a module because a dependency is missing, it
//! reports error 126 without naming the DLL. The helper reads the module's
//! import table with this parser and names what it cannot find. The input is
//! an untrusted file: every offset is checked, and the work is bounded.

use std::fmt;

/// The COFF machine of 32-bit x86 images.
pub const MACHINE_I386: u16 = 0x014C;
/// The optional-header magic of PE32 images.
pub const PE32: u16 = 0x010B;

const MAX_SECTIONS: usize = 96;
const MAX_IMPORTS: usize = 256;
const MAX_NAME: usize = 256;

/// Why an image could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageError {
    NotPe,
    NotPe32,
    Truncated,
    TooManySections,
    TooManyImports,
    OutsideSections,
    BadName,
}

impl fmt::Display for ImageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotPe => "the file is not a PE image",
            Self::NotPe32 => "the image is not a 32-bit PE32 image",
            Self::Truncated => "the image is truncated",
            Self::TooManySections => "the image has too many sections",
            Self::TooManyImports => "the image imports too many DLLs",
            Self::OutsideSections => "the import table points outside the image's sections",
            Self::BadName => "the image has an invalid DLL name",
        })
    }
}

impl std::error::Error for ImageError {}

/// The parts of a PE32 header that decide how Windows loads the image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub machine: u16,
    pub characteristics: u16,
    /// `DllCharacteristics` of the optional header.
    pub dll_characteristics: u16,
    /// `ImageBase` of the optional header: where the image prefers to load.
    pub image_base: u32,
    /// `SizeOfImage` of the optional header: the bytes the loaded image spans.
    pub size_of_image: u32,
    /// The DLL names of the import directory, in table order.
    pub imports: Vec<String>,
}

impl Image {
    pub fn is_dll(&self) -> bool {
        self.characteristics & 0x2000 != 0
    }

    pub fn is_executable(&self) -> bool {
        self.characteristics & 0x0002 != 0
    }

    /// Whether the image says it runs with data execution prevention
    /// (`IMAGE_DLLCHARACTERISTICS_NX_COMPAT`). Linkers set it by default
    /// since Visual C++ 2008; older modules and packed ones lack it.
    pub fn is_nx_compatible(&self) -> bool {
        self.dll_characteristics & 0x0100 != 0
    }
}

struct Section {
    address: u32,
    raw_offset: u32,
    raw_size: u32,
}

/// Read a PE32 image's machine, characteristics and imported DLL names.
pub fn read(bytes: &[u8]) -> Result<Image, ImageError> {
    parse(bytes, true)
}

/// Read only the header fields of a PE32 image, leaving `imports` empty.
/// A packed image whose import table is unusual still has a header.
pub fn header(bytes: &[u8]) -> Result<Image, ImageError> {
    parse(bytes, false)
}

fn parse(bytes: &[u8], with_imports: bool) -> Result<Image, ImageError> {
    if bytes.get(..2) != Some(b"MZ") {
        return Err(ImageError::NotPe);
    }
    // An offset that leaves no room for the signature is not a PE header,
    // whatever the width of usize.
    let header = usize::try_from(u32_at(bytes, 0x3C)?).map_err(|_| ImageError::NotPe)?;
    let signature = header.checked_add(4).ok_or(ImageError::NotPe)?;
    if bytes.get(header..signature) != Some(b"PE\0\0") {
        return Err(ImageError::NotPe);
    }
    let coff = signature;
    let machine = u16_at(bytes, coff)?;
    let characteristics = u16_at(bytes, coff + 18)?;
    let optional = coff + 20;
    if u16_at(bytes, optional)? != PE32 {
        return Err(ImageError::NotPe32);
    }
    let image_base = u32_at(bytes, optional + 28)?;
    let size_of_image = u32_at(bytes, optional + 56)?;
    let dll_characteristics = u16_at(bytes, optional + 70)?;
    let directories = u32_at(bytes, optional + 92)?;
    let (address, size) = if directories > 1 {
        (
            u32_at(bytes, optional + 104)?,
            u32_at(bytes, optional + 108)?,
        )
    } else {
        (0, 0)
    };
    let count = usize::from(u16_at(bytes, coff + 2)?);
    if count > MAX_SECTIONS {
        return Err(ImageError::TooManySections);
    }
    let table = optional + usize::from(u16_at(bytes, coff + 16)?);
    let sections = (0..count)
        .map(|index| {
            let entry = table + index * 40;
            Ok(Section {
                address: u32_at(bytes, entry + 12)?,
                raw_size: u32_at(bytes, entry + 16)?,
                raw_offset: u32_at(bytes, entry + 20)?,
            })
        })
        .collect::<Result<Vec<_>, ImageError>>()?;
    let imports = if !with_imports || address == 0 || size == 0 {
        Vec::new()
    } else {
        names(bytes, &sections, address)?
    };
    Ok(Image {
        machine,
        characteristics,
        dll_characteristics,
        image_base,
        size_of_image,
        imports,
    })
}

fn names(bytes: &[u8], sections: &[Section], address: u32) -> Result<Vec<String>, ImageError> {
    let start = offset(sections, address)?;
    let mut names = Vec::new();
    for index in 0..MAX_IMPORTS {
        let entry = start + index * 20;
        let descriptor = bytes.get(entry..entry + 20).ok_or(ImageError::Truncated)?;
        if descriptor.iter().all(|byte| *byte == 0) {
            return Ok(names);
        }
        let name = offset(sections, u32_at(bytes, entry + 12)?)?;
        let text = bytes.get(name..).ok_or(ImageError::Truncated)?;
        let text = &text[..text.len().min(MAX_NAME)];
        let end = text
            .iter()
            .position(|byte| *byte == 0)
            .ok_or(ImageError::BadName)?;
        let text = std::str::from_utf8(&text[..end])
            .ok()
            .filter(|text| !text.is_empty() && text.is_ascii() && !text.contains(['/', '\\']))
            .ok_or(ImageError::BadName)?;
        names.push(text.to_owned());
    }
    Err(ImageError::TooManyImports)
}

/// The file offset of a relative virtual address that a section's raw data holds.
fn offset(sections: &[Section], address: u32) -> Result<usize, ImageError> {
    sections
        .iter()
        .find_map(|section| {
            let delta = address.checked_sub(section.address)?;
            (delta < section.raw_size)
                .then(|| section.raw_offset.checked_add(delta))
                .flatten()
        })
        .ok_or(ImageError::OutsideSections)
        .and_then(to_usize)
}

/// Whether Windows resolves the name through an API set rather than a file.
pub fn is_api_set(dll: &str) -> bool {
    let dll = dll.to_ascii_lowercase();
    dll.starts_with("api-ms-") || dll.starts_with("ext-ms-")
}

/// What usually installs a DLL that HEM modules import, for an error message.
pub fn provider(dll: &str) -> Option<&'static str> {
    let dll = dll.to_ascii_lowercase();
    let stem = dll.strip_suffix(".dll")?;
    if let Some(version) = stem
        .strip_prefix("msvcr")
        .or_else(|| stem.strip_prefix("msvcp"))
    {
        return Some(match version {
            "70" | "71" => "the Visual C++ 2002 or 2003 runtime (x86)",
            "80" => "the Visual C++ 2005 runtime (x86)",
            "90" => "the Visual C++ 2008 runtime (x86)",
            "100" => "the Visual C++ 2010 runtime (x86)",
            "110" => "the Visual C++ 2012 runtime (x86)",
            "120" => "the Visual C++ 2013 runtime (x86)",
            _ => "a Visual C++ runtime (x86)",
        });
    }
    if stem.starts_with("vcruntime140") || stem == "msvcp140" {
        return Some("the Visual C++ 2015-2022 runtime (x86)");
    }
    if stem
        .strip_prefix("python")
        .is_some_and(|version| !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()))
    {
        return Some("a 32-bit Python of the same version");
    }
    if stem == "mscoree" {
        return Some("the .NET Framework");
    }
    None
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, ImageError> {
    let end = offset.checked_add(2).ok_or(ImageError::Truncated)?;
    let value = bytes.get(offset..end).ok_or(ImageError::Truncated)?;
    Ok(u16::from_le_bytes([value[0], value[1]]))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, ImageError> {
    let end = offset.checked_add(4).ok_or(ImageError::Truncated)?;
    let value = bytes.get(offset..end).ok_or(ImageError::Truncated)?;
    Ok(u32::from_le_bytes([value[0], value[1], value[2], value[3]]))
}

fn to_usize(value: u32) -> Result<usize, ImageError> {
    usize::try_from(value).map_err(|_| ImageError::Truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal PE32 image: one section at RVA 0x1000, file offset 0x200,
    /// with an import table naming `dlls`.
    fn image(magic: u16, flags: u16, dlls: &[&str]) -> Vec<u8> {
        let mut bytes = vec![0u8; 0x400];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
        let coff = 0x84;
        bytes[coff..coff + 2].copy_from_slice(&MACHINE_I386.to_le_bytes());
        bytes[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
        bytes[coff + 16..coff + 18].copy_from_slice(&224u16.to_le_bytes());
        bytes[coff + 18..coff + 20].copy_from_slice(&flags.to_le_bytes());
        let optional = coff + 20;
        bytes[optional..optional + 2].copy_from_slice(&magic.to_le_bytes());
        bytes[optional + 92..optional + 96].copy_from_slice(&16u32.to_le_bytes());
        bytes[optional + 104..optional + 108].copy_from_slice(&0x1000u32.to_le_bytes());
        bytes[optional + 108..optional + 112].copy_from_slice(&0x100u32.to_le_bytes());
        let section = optional + 224;
        for (offset, value) in [(12, 0x1000u32), (16, 0x200), (20, 0x200)] {
            bytes[section + offset..section + offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        let mut name = 0x200 + 20 * (dlls.len() + 1);
        for (index, dll) in dlls.iter().enumerate() {
            let entry = 0x200 + index * 20;
            let rva = u32::try_from(0x1000 + name - 0x200).unwrap();
            bytes[entry + 12..entry + 16].copy_from_slice(&rva.to_le_bytes());
            bytes[name..name + dll.len()].copy_from_slice(dll.as_bytes());
            name += dll.len() + 1;
        }
        bytes
    }

    #[test]
    fn a_dll_lists_its_imports_in_order() {
        let dll = read(&image(PE32, 0x2102, &["HiewLua.dll", "MSVCRT.dll"])).unwrap();
        assert_eq!(dll.machine, MACHINE_I386);
        assert!(dll.is_dll() && dll.is_executable());
        assert_eq!(dll.imports, ["HiewLua.dll", "MSVCRT.dll"]);
        assert!(!dll.is_nx_compatible());
        let mut marked = image(PE32, 0x2102, &[]);
        marked[0x84 + 20 + 70..0x84 + 20 + 72].copy_from_slice(&0x0140u16.to_le_bytes());
        assert!(read(&marked).unwrap().is_nx_compatible());
        assert!(read(&image(PE32, 0x0102, &[])).unwrap().imports.is_empty());
        assert_eq!(dll.image_base, 0);
        let mut based = image(PE32, 0x2102, &[]);
        based[0x84 + 20 + 28..0x84 + 20 + 32].copy_from_slice(&0x1000_0000u32.to_le_bytes());
        assert_eq!(header(&based).unwrap().image_base, 0x1000_0000);
    }

    #[test]
    fn malformed_images_are_refused_without_panicking() {
        assert_eq!(read(b"MZ"), Err(ImageError::Truncated));
        assert_eq!(read(&[0; 64]), Err(ImageError::NotPe));
        assert_eq!(read(&image(0x020B, 0x2102, &[])), Err(ImageError::NotPe32));
        let mut outside = image(PE32, 0x2102, &["KERNEL32.dll"]);
        outside[0x84 + 20 + 104..0x84 + 20 + 108].copy_from_slice(&0x9000u32.to_le_bytes());
        assert_eq!(read(&outside), Err(ImageError::OutsideSections));
        let mut slash = image(PE32, 0x2102, &["..\\x.dll"]);
        assert_eq!(read(&slash), Err(ImageError::BadName));
        let bytes = image(PE32, 0x2102, &["KERNEL32.dll", "USER32.dll"]);
        for length in 0..bytes.len() {
            let _ = read(&bytes[..length]);
        }
        // A header offset past the end of the file is not a PE header.
        slash[0x3C..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(read(&slash), Err(ImageError::NotPe));
    }

    #[test]
    fn well_known_runtimes_name_their_provider() {
        assert_eq!(
            provider("MSVCR100.dll"),
            Some("the Visual C++ 2010 runtime (x86)")
        );
        assert_eq!(
            provider("python27.dll"),
            Some("a 32-bit Python of the same version")
        );
        assert_eq!(provider("mscoree.dll"), Some("the .NET Framework"));
        assert_eq!(
            provider("VCRUNTIME140_1.dll"),
            Some("the Visual C++ 2015-2022 runtime (x86)")
        );
        assert_eq!(provider("HiewLua.dll"), None);
        assert_eq!(provider("python.dll"), None);
        assert!(is_api_set("api-ms-win-core-synch-l1-2-0.dll"));
        assert!(!is_api_set("KERNEL32.dll"));
    }
}
