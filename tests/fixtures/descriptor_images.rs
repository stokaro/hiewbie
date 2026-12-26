//! Generated files whose entry point can name a function descriptor: a code
//! part at [`CODE`] and a data part at [`DATA`] with the bytes of the caller.

pub const EM_PPC64: u16 = 21;
pub const EM_IA_64: u16 = 50;
pub const PE_IA64: u16 = 0x0200;

pub const BASE: u64 = 0x40_0000;
/// The code and the data in the address space.
pub const CODE: u64 = BASE + 0x1000;
pub const DATA: u64 = BASE + 0x2000;
/// The same places in an ELF or PE file, and in a TE file.
pub const CODE_AT: u64 = 0x200;
pub const DATA_AT: u64 = 0x400;
pub const TE_CODE_AT: u64 = 0x100;
pub const TE_DATA_AT: u64 = 0x300;
/// The byte with the access flags of the data section in a PE and in a TE file.
pub const DATA_ACCESS_AT: usize = 0x197;
pub const TE_DATA_ACCESS_AT: usize = 0x77;
/// Read and write, and also execute.
pub const EXECUTABLE_DATA: u8 = 0xe0;
/// A TE file keeps the bytes in front of the code, so its code is at the same
/// place in the original file as in memory.
const TE_STRIPPED: u64 = CODE - BASE - TE_CODE_AT + 40;

/// The two address words of a descriptor.
pub fn descriptor(code: u64, big: bool) -> Vec<u8> {
    [code, 0x40_8000]
        .into_iter()
        .flat_map(|word| {
            if big {
                word.to_be_bytes()
            } else {
                word.to_le_bytes()
            }
        })
        .collect()
}

/// A 64-bit ELF file without section headers. The low bits of `flags` are the
/// ABI of 64-bit PowerPC.
pub fn elf((machine, flags): (u16, u32), big: bool, entry: u64, data: &[u8]) -> Vec<u8> {
    let mut image = vec![0x7f, b'E', b'L', b'F', 2, 1 + u8::from(big), 1];
    image.resize(16, 0);
    let mut put = |size: usize, value: u64| {
        if big {
            image.extend(&value.to_be_bytes()[8 - size..]);
        } else {
            image.extend(&value.to_le_bytes()[..size]);
        }
    };
    for (size, value) in [
        (2, 2),
        (2, machine.into()),
        (4, 1),
        (8, entry),
        (8, 64),
        (8, 0),
        (4, flags.into()),
        (2, 64),
        (2, 56),
        (2, 2),
        (2, 0),
        (2, 0),
        (2, 0),
    ] {
        put(size, value);
    }
    let length = data.len() as u64;
    for (flags, at, address, length) in [(5, CODE_AT, CODE, 0x100), (6, DATA_AT, DATA, length)] {
        put(4, 1);
        put(4, flags);
        for value in [at, address, address, length, length, 0x200] {
            put(8, value);
        }
    }
    image.resize(DATA_AT as usize, 0);
    image.extend(data);
    image
}

fn sections(code_at: u64, data_at: u64) -> Vec<u8> {
    let mut table = Vec::new();
    for (name, address, at, flags) in [
        (b".text\0\0\0", CODE, code_at, 0x6000_0020_u32),
        (b".sdata\0\0", DATA, data_at, 0xc000_0040),
    ] {
        table.extend(name);
        let address = (address - BASE) as u32;
        for value in [0x200, address, 0x200, at as u32, 0, 0, 0, flags] {
            table.extend(value.to_le_bytes());
        }
    }
    table
}

fn contents(image: &mut Vec<u8>, data: &[u8]) {
    image.resize(image.len() + 0x200, 0);
    image.extend(data);
    image.resize(image.len() + 0x200 - data.len(), 0);
}

/// A PE32+ image for IA-64.
pub fn pe(entry: u64, data: &[u8]) -> Vec<u8> {
    let mut image = vec![0; CODE_AT as usize];
    let mut put = |offset: usize, bytes: &[u8]| {
        image[offset..offset + bytes.len()].copy_from_slice(bytes);
    };
    put(0, b"MZ");
    put(0x3c, &[0x40]);
    put(0x40, b"PE\0\0");
    for (offset, value) in [
        (0x44, PE_IA64),
        (0x46, 2),
        (0x54, 0xf0),
        (0x56, 0x0022),
        (0x58, 0x020b),
        (0x88, 5),
        (0x9c, 3),
    ] {
        put(offset, &value.to_le_bytes());
    }
    for (offset, value) in [
        (0x68, (entry - BASE) as u32),
        (0x6c, 0x1000),
        (0x70, BASE as u32),
        (0x78, 0x1000),
        (0x7c, 0x200),
        (0x90, 0x3000),
        (0x94, 0x200),
        (0xc4, 16),
    ] {
        put(offset, &value.to_le_bytes());
    }
    put(0x148, &sections(CODE_AT, DATA_AT));
    contents(&mut image, data);
    image
}

/// The TE form of the same image.
pub fn te(entry: u64, data: &[u8]) -> Vec<u8> {
    let mut image = b"VZ".to_vec();
    image.extend(PE_IA64.to_le_bytes());
    image.extend([2, 11]);
    image.extend((TE_STRIPPED as u16).to_le_bytes());
    image.extend(((entry - BASE) as u32).to_le_bytes());
    image.extend(0x1000_u32.to_le_bytes());
    image.extend(BASE.to_le_bytes());
    image.extend([0; 16]);
    let original = CODE - BASE;
    image.extend(sections(original, original + 0x200));
    image.resize(TE_CODE_AT as usize, 0);
    contents(&mut image, data);
    image
}
