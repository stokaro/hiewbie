//! Independently generated version 4 NetWare/x86 modules. Their payloads are
//! ordinary analysis fixture bytes and are never loaded as drivers.

pub const CODE: usize = 0x100;
pub const ENTRY: usize = CODE + 4;
pub const EXIT: usize = CODE + 0x10;
pub const DATA: usize = 0x130;
pub const CUSTOM: usize = 0x142;

pub fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

pub fn netware(module_type: u32) -> Vec<u8> {
    let mut bytes = vec![0; 0x160];
    bytes[..24].copy_from_slice(b"NetWare Loadable Module\x1a");
    let name: &[u8] = match module_type {
        1 => b"FIXTURE.LAN",
        2 => b"FIXTURE.DSK",
        _ => b"FIXTURE.NLM",
    };
    bytes[28] = name.len() as u8;
    bytes[29..29 + name.len()].copy_from_slice(name);
    for (at, value) in [
        (24, 4),
        (42, CODE as u32),
        (46, 0x20),
        (50, DATA as u32),
        (54, 0x10),
        (58, 0x30),
        (62, CUSTOM as u32),
        (66, 8),
        (110, 4),
        (114, (EXIT - CODE) as u32),
        (118, 0x18),
        (122, module_type),
    ] {
        put32(&mut bytes, at, value);
    }
    let description = b"Generated example";
    bytes[130] = description.len() as u8;
    bytes[131..131 + description.len()].copy_from_slice(description);
    let stack = 132 + description.len();
    put32(&mut bytes, stack, 0x1000);
    bytes[stack + 8..stack + 13].copy_from_slice(b" LONG");
    bytes[ENTRY..ENTRY + 2].copy_from_slice(&[0xeb, 4]);
    bytes[CODE + 0x0a] = 0xc3;
    bytes[EXIT] = 0xc3;
    bytes[DATA] = 0x42;
    bytes[CUSTOM..CUSTOM + 8].copy_from_slice(b"METADATA");
    bytes
}
