//! The header values that an extension's decoder is chosen from (ADR 0015).

use super::{BinaryFormat, Executable, Machine};
use crate::instructions::{MachineFacts, MachineFormat};

impl Executable {
    /// What the header says about a machine that has no built-in decoder.
    /// `None` for the machines that hiewbie decodes itself and for formats
    /// without a machine value.
    #[must_use]
    pub fn machine_facts(&self) -> Option<MachineFacts> {
        let Machine::Other(machine) = self.machine else {
            return None;
        };
        let (format, subtype, flags) = match self.format {
            BinaryFormat::Elf32 | BinaryFormat::Elf64 => {
                (MachineFormat::Elf, 0, self.header_number("ELF.Flags"))
            }
            BinaryFormat::Pe32
            | BinaryFormat::Pe64
            | BinaryFormat::Coff32
            | BinaryFormat::Coff64 => (
                MachineFormat::Pe,
                0,
                self.header_number("COFF.Characteristics"),
            ),
            BinaryFormat::Te32 | BinaryFormat::Te64 | BinaryFormat::TeUnknown => {
                (MachineFormat::Pe, 0, 0)
            }
            BinaryFormat::MachO32 | BinaryFormat::MachO64 => (
                MachineFormat::MachO,
                self.header_number("MachO.CpuSubtype"),
                self.header_number("MachO.Flags"),
            ),
            _ => return None,
        };
        Some(MachineFacts {
            format,
            machine,
            subtype,
            flags,
            wide: matches!(
                self.format,
                BinaryFormat::Elf64
                    | BinaryFormat::Pe64
                    | BinaryFormat::Coff64
                    | BinaryFormat::Te64
                    | BinaryFormat::MachO64
            ),
            endian: self.endian,
        })
    }

    /// A 32-bit header field, or 0 when the file does not have it.
    fn header_number(&self, name: &str) -> u32 {
        self.fields
            .iter()
            .find(|field| field.name == name)
            .and_then(|field| u32::try_from(field.value).ok())
            .unwrap_or_default()
    }
}
