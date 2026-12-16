//! A bounded guest program header for modules that inspect their host image.
//!
//! This is an independently generated PE32 header and import directory. It
//! contains no bytes from HIEW. The guest sees the same four console imports
//! that the native helper offers, backed by retrowin32's kernel32 exports.

use hiewbie_hem::wire;
use retrowin32::Machine;

use crate::Error;

const IMAGE_SIZE: usize = 4096;
const NT: usize = 0x80;
const OPTIONAL: usize = NT + 24;
const LOOKUP: usize = 0x280;
const SLOTS: usize = 0x300;
const IMPORTS: usize = 0x200;
const DLL_NAME: usize = 0x420;
const NAMES: usize = 0x440;
const NAME_SPACE: usize = 32;

pub(crate) struct Program {
    base: u32,
    original: [u32; wire::HOOKABLE.len()],
}

fn put_u16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

impl Program {
    pub(crate) fn install(machine: &mut Machine) -> Result<Self, Error> {
        let base = machine
            .allocate_guest_mapping(IMAGE_SIZE)
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        let mut bytes = [0u8; IMAGE_SIZE];
        bytes[..2].copy_from_slice(b"MZ");
        put_u32(&mut bytes, 0x3c, NT as u32);
        bytes[NT..NT + 4].copy_from_slice(b"PE\0\0");
        put_u16(&mut bytes, NT + 4, 0x14c); // IMAGE_FILE_MACHINE_I386
        put_u16(&mut bytes, NT + 20, 0xe0); // PE32 optional header length
        put_u16(&mut bytes, NT + 22, 0x102); // executable, 32-bit machine
        put_u16(&mut bytes, OPTIONAL, 0x10b); // PE32
        put_u32(&mut bytes, OPTIONAL + 56, IMAGE_SIZE as u32);
        put_u32(&mut bytes, OPTIONAL + 92, 16); // data directories
        put_u32(&mut bytes, OPTIONAL + 96 + 8, IMPORTS as u32);
        put_u32(&mut bytes, OPTIONAL + 96 + 12, 40); // descriptor and terminator
        put_u32(&mut bytes, IMPORTS, LOOKUP as u32);
        put_u32(&mut bytes, IMPORTS + 12, DLL_NAME as u32);
        put_u32(&mut bytes, IMPORTS + 16, SLOTS as u32);
        bytes[DLL_NAME..DLL_NAME + 13].copy_from_slice(b"KERNEL32.DLL\0");
        let mut original = [0; wire::HOOKABLE.len()];
        for (index, name) in wire::HOOKABLE.iter().enumerate() {
            let address = machine
                .export_address("kernel32.dll", name)
                .ok_or_else(|| Error::Load(format!("kernel32 export {name} is unavailable")))?;
            original[index] = address;
            put_u32(&mut bytes, SLOTS + index * 4, address);
            let hint = NAMES + index * NAME_SPACE;
            put_u32(&mut bytes, LOOKUP + index * 4, hint as u32);
            let name_bytes = name.as_bytes();
            bytes[hint + 2..hint + 2 + name_bytes.len()].copy_from_slice(name_bytes);
        }
        machine
            .write_guest_bytes(base, &bytes)
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        machine
            .set_program_image_base(base)
            .map_err(|error| Error::Lifecycle(error.to_string()))?;
        Ok(Self { base, original })
    }

    pub(crate) fn hooks(&self, machine: &Machine) -> Result<u32, Error> {
        let slots = machine
            .read_guest_bytes(self.base + SLOTS as u32, self.original.len() * 4)
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        Ok(slots
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(index, bytes)| {
                let address = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                self.original[*index] != 0 && address != self.original[*index]
            })
            .fold(0, |mask, (index, _)| mask | (1 << index)))
    }

    pub(crate) fn read_input_hook(&self, machine: &Machine) -> Result<Option<u32>, Error> {
        let bytes = machine
            .read_guest_bytes(self.base + SLOTS as u32, 4)
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        let address = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        Ok((address != 0 && address != self.original[0]).then_some(address))
    }

    pub(crate) fn write_output_hook(&self, machine: &Machine) -> Result<Option<u32>, Error> {
        let index = wire::HOOKABLE
            .iter()
            .position(|name| *name == "WriteConsoleOutputW")
            .ok_or_else(|| Error::Lifecycle("WriteConsoleOutputW import is unavailable".into()))?;
        let bytes = machine
            .read_guest_bytes(self.base + SLOTS as u32 + (index as u32) * 4, 4)
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        let address = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        Ok((address != 0 && address != self.original[index]).then_some(address))
    }
}
