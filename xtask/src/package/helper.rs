//! Checks a helper program that ships next to the editor.
//!
//! The editor itself goes through binary inspection and runtime evidence. A
//! helper is built in the same job from the same commit; packaging checks that
//! it is a 32-bit x86 executable and that it needs no DLL outside Windows.

use crate::{
    Result, inspection,
    manifest::{Helper, HelperKind, Target},
};

const MACHINE_I386: u16 = 0x014C;
const PE32: u16 = 0x010B;
const IMAGE_FILE_EXECUTABLE_IMAGE: u16 = 0x0002;
const IMAGE_FILE_DLL: u16 = 0x2000;
const MAX_SECTIONS: usize = 96;
const MAX_IMPORTS: usize = 256;
const MAX_NAME: usize = 256;

/// The DLLs the helper imports, after checking that it is a 32-bit x86
/// executable that needs no Visual C++ redistributable.
pub fn check(bytes: &[u8], helper: &Helper, target: &Target) -> Result<Vec<String>> {
    if helper.kind == HelperKind::PortableNative {
        inspection::validate_helper_header(bytes, target)?;
        return Ok(Vec::new());
    }
    check_windows(bytes)
}

fn check_windows(bytes: &[u8]) -> Result<Vec<String>> {
    let image = Image::parse(bytes)?;
    let imports = image.imports()?;
    if let Some(name) = imports
        .iter()
        .find(|name| inspection::is_redistributable_runtime(name))
    {
        return Err(format!(
            "the helper imports {name} from the Visual C++ redistributable; build it with the static C runtime"
        )
        .into());
    }
    Ok(imports)
}

struct Section {
    address: u32,
    raw_offset: u32,
    raw_size: u32,
}

struct Image<'a> {
    bytes: &'a [u8],
    imports: (u32, u32),
    sections: Vec<Section>,
}

impl<'a> Image<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self> {
        if bytes.get(..2) != Some(b"MZ") {
            return Err("the helper is not a Windows executable".into());
        }
        let header = to_usize(u32_at(bytes, 0x3C)?)?;
        if bytes.get(header..header.checked_add(4).ok_or(TRUNCATED)?) != Some(b"PE\0\0") {
            return Err("the helper lacks a PE signature".into());
        }
        let coff = header + 4;
        let flags = u16_at(bytes, coff + 18)?;
        if u16_at(bytes, coff)? != MACHINE_I386
            || flags & IMAGE_FILE_EXECUTABLE_IMAGE == 0
            || flags & IMAGE_FILE_DLL != 0
        {
            return Err("the helper must be a 32-bit x86 executable".into());
        }
        let optional = coff + 20;
        if u16_at(bytes, optional)? != PE32 {
            return Err("the helper must be a PE32 image".into());
        }
        let directories = u32_at(bytes, optional + 92)?;
        let imports = if directories > 1 {
            (
                u32_at(bytes, optional + 104)?,
                u32_at(bytes, optional + 108)?,
            )
        } else {
            (0, 0)
        };
        let count = usize::from(u16_at(bytes, coff + 2)?);
        if count > MAX_SECTIONS {
            return Err("the helper has too many sections".into());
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
            .collect::<Result<_>>()?;
        Ok(Self {
            bytes,
            imports,
            sections,
        })
    }

    /// The file offset of a relative virtual address, if a section holds it.
    fn offset(&self, address: u32) -> Result<usize> {
        self.sections
            .iter()
            .find_map(|section| {
                let delta = address.checked_sub(section.address)?;
                (delta < section.raw_size)
                    .then(|| section.raw_offset.checked_add(delta))
                    .flatten()
            })
            .map(to_usize)
            .ok_or("the helper's import table points outside its sections")?
    }

    fn imports(&self) -> Result<Vec<String>> {
        let (address, size) = self.imports;
        if address == 0 || size == 0 {
            return Ok(Vec::new());
        }
        let start = self.offset(address)?;
        let mut names = Vec::new();
        for index in 0..MAX_IMPORTS {
            let entry = start + index * 20;
            let descriptor = self.bytes.get(entry..entry + 20).ok_or(TRUNCATED)?;
            if descriptor.iter().all(|byte| *byte == 0) {
                return Ok(names);
            }
            let name = self.offset(u32_at(self.bytes, entry + 12)?)?;
            let text = self.bytes.get(name..).ok_or(TRUNCATED)?;
            let text = &text[..text.len().min(MAX_NAME)];
            let end = text
                .iter()
                .position(|byte| *byte == 0)
                .ok_or("the helper has an unterminated DLL name")?;
            let text = std::str::from_utf8(&text[..end])
                .ok()
                .filter(|text| !text.is_empty() && text.is_ascii())
                .ok_or("the helper has an invalid DLL name")?;
            names.push(text.to_owned());
        }
        Err("the helper imports too many DLLs".into())
    }
}

const TRUNCATED: &str = "the helper is truncated";

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16> {
    let end = offset.checked_add(2).ok_or(TRUNCATED)?;
    let value = bytes.get(offset..end).ok_or(TRUNCATED)?;
    Ok(u16::from_le_bytes([value[0], value[1]]))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32> {
    let end = offset.checked_add(4).ok_or(TRUNCATED)?;
    let value = bytes.get(offset..end).ok_or(TRUNCATED)?;
    Ok(u32::from_le_bytes([value[0], value[1], value[2], value[3]]))
}

fn to_usize(value: u32) -> Result<usize> {
    usize::try_from(value).map_err(|_| TRUNCATED.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn portable_macho(machine: u32) -> Vec<u8> {
        let mut bytes = vec![0; 64];
        bytes[..4].copy_from_slice(&[0xCF, 0xFA, 0xED, 0xFE]);
        bytes[4..8].copy_from_slice(&machine.to_le_bytes());
        bytes[12..16].copy_from_slice(&2_u32.to_le_bytes());
        bytes
    }

    #[test]
    fn portable_helper_must_match_the_package_target_header() {
        let manifest: crate::manifest::Manifest =
            serde_json::from_str(include_str!("../../../build/targets.json")).unwrap();
        let target = manifest.target("aarch64-apple-darwin").unwrap();
        let helper = &target.build.helpers[0];
        assert!(check(&portable_macho(0x0100_000C), helper, target).is_ok());
        assert!(check(&portable_macho(0x0100_0007), helper, target).is_err());
        assert!(check(b"not an executable", helper, target).is_err());
    }

    /// A minimal PE32 image: one section at RVA 0x1000, file offset 0x200,
    /// with an import table naming `dlls`.
    fn image(machine: u16, magic: u16, flags: u16, dlls: &[&str]) -> Vec<u8> {
        let mut bytes = vec![0u8; 0x400];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
        let coff = 0x84;
        bytes[coff..coff + 2].copy_from_slice(&machine.to_le_bytes());
        bytes[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
        bytes[coff + 16..coff + 18].copy_from_slice(&224u16.to_le_bytes());
        bytes[coff + 18..coff + 20].copy_from_slice(&flags.to_le_bytes());
        let optional = coff + 20;
        bytes[optional..optional + 2].copy_from_slice(&magic.to_le_bytes());
        bytes[optional + 92..optional + 96].copy_from_slice(&16u32.to_le_bytes());
        bytes[optional + 104..optional + 108].copy_from_slice(&0x1000u32.to_le_bytes());
        bytes[optional + 108..optional + 112].copy_from_slice(&0x100u32.to_le_bytes());
        let section = optional + 224;
        bytes[section..section + 5].copy_from_slice(b".data");
        for (offset, value) in [(8, 0x200u32), (12, 0x1000), (16, 0x200), (20, 0x200)] {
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
    fn a_32_bit_executable_lists_its_imports() {
        let bytes = image(MACHINE_I386, PE32, 0x0102, &["KERNEL32.dll", "ntdll.dll"]);
        assert_eq!(
            check_windows(&bytes).unwrap(),
            ["KERNEL32.dll", "ntdll.dll"]
        );
    }

    #[test]
    fn other_images_are_refused() {
        for (machine, magic, flags) in [
            (0x8664, 0x020B, 0x0022),
            (MACHINE_I386, 0x020B, 0x0102),
            (MACHINE_I386, PE32, 0x2102),
            (MACHINE_I386, PE32, 0x0100),
        ] {
            let bytes = image(machine, magic, flags, &["KERNEL32.dll"]);
            assert!(
                check_windows(&bytes).is_err(),
                "{machine:x} {magic:x} {flags:x}"
            );
        }
        assert!(check_windows(b"MZ").is_err());
        assert!(check_windows(&[0; 64]).is_err());
    }

    #[test]
    fn a_redistributable_runtime_is_refused() {
        let bytes = image(
            MACHINE_I386,
            PE32,
            0x0102,
            &["KERNEL32.dll", "VCRUNTIME140.dll"],
        );
        let error = check_windows(&bytes).unwrap_err().to_string();
        assert!(error.contains("VCRUNTIME140.dll"), "{error}");
    }

    #[test]
    fn an_import_table_outside_the_sections_is_refused() {
        let mut bytes = image(MACHINE_I386, PE32, 0x0102, &["KERNEL32.dll"]);
        let optional = 0x84 + 20;
        bytes[optional + 104..optional + 108].copy_from_slice(&0x9000u32.to_le_bytes());
        assert!(check_windows(&bytes).is_err());
        // A truncated copy fails without panicking.
        for length in [0x90, 0x150, 0x210] {
            let _ = check_windows(&bytes[..length]);
        }
    }
}
