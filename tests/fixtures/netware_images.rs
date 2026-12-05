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

/// Counted loader tables with independent section-relative targets and raw records.
#[allow(dead_code)] // Some fixture consumers only inspect the fixed header.
pub fn with_loader(module_type: u32) -> Vec<u8> {
    let mut bytes = netware(module_type);
    bytes.resize(0x210, 0);
    for (field, start, count) in [
        (70, 0x160, 2),
        (78, 0x180, 2),
        (86, 0x198, 1),
        (94, 0x1c0, 2),
        (102, 0x1e0, 2),
    ] {
        put32(&mut bytes, field, start);
        put32(&mut bytes, field + 4, count);
    }
    let dependencies = b"\x07TESTLIB\x04DEMO";
    bytes[0x160..0x160 + dependencies.len()].copy_from_slice(dependencies);
    put32(&mut bytes, 0x180, 0x40000014); // Code word relative to data.
    put32(&mut bytes, 0x184, 0x80000004); // Data word relative to code.
    put32(&mut bytes, CODE + 0x14, 1);
    put32(&mut bytes, DATA + 4, 4);
    bytes[0x198..0x19f].copy_from_slice(b"\x06Import");
    put32(&mut bytes, 0x19f, 2);
    put32(&mut bytes, 0x1a3, 0x4000001c); // PC-relative code site.
    put32(&mut bytes, 0x1a7, 0x8000000c); // Absolute data site.
    bytes[0x1c0..0x1c6].copy_from_slice(b"\x05Start");
    put32(&mut bytes, 0x1c6, 0x80000004);
    bytes[0x1ca..0x1cf].copy_from_slice(b"\x04Data");
    put32(&mut bytes, 0x1cf, 4);
    bytes[0x1e0] = 0;
    put32(&mut bytes, 0x1e1, 8);
    bytes[0x1e5..0x1e9].copy_from_slice(b"\x03Var");
    bytes[0x1e9] = 1;
    put32(&mut bytes, 0x1ea, 0x10);
    bytes[0x1ee..0x1f3].copy_from_slice(b"\x04Quit");
    bytes
}

#[allow(dead_code)]
pub fn with_code_references(module_type: u32) -> Vec<u8> {
    let mut bytes = with_loader(module_type);
    bytes[CODE..CODE + 0x20].fill(0x90);
    bytes[ENTRY] = 0xc3;
    // Both calls appear to reach the entry on disk. The second operand is
    // actually written by the loader when it binds the external import.
    bytes[CODE + 0xc..CODE + 0x11].copy_from_slice(&[0xe8, 0xf3, 0xff, 0xff, 0xff]);
    bytes[CODE + 0x1b..CODE + 0x20].copy_from_slice(&[0xe8, 0xe4, 0xff, 0xff, 0xff]);
    put32(&mut bytes, 0x180, 0xc0000014);
    put32(&mut bytes, CODE + 0x14, 4);
    bytes
}

#[allow(dead_code)]
pub const AUXILIARY_START: usize = 0xa6;

#[allow(dead_code)]
pub fn with_product_version(module_type: u32, version: [u32; 6], notice: bool) -> Vec<u8> {
    let mut bytes = with_loader(module_type);
    let at = AUXILIARY_START;
    bytes[at..at + 8].copy_from_slice(b"VeRsIoN#");
    for (index, value) in version.into_iter().enumerate() {
        put32(&mut bytes, at + 8 + index * 4, value);
    }
    if notice {
        bytes[at + 32..at + 60].copy_from_slice(b"CoPyRiGhT=\x10generated notice\0");
    }
    bytes
}

#[allow(dead_code)]
pub fn with_auxiliary(module_type: u32) -> Vec<u8> {
    let mut bytes = with_product_version(module_type, [12, 34, 56, 2026, 12, 2], true);
    bytes.splice(CODE..CODE, [0; 0x100]);
    for field in [42, 50, 62, 70, 78, 86, 94, 102] {
        let start = u32::from_le_bytes(bytes[field..field + 4].try_into().unwrap());
        put32(&mut bytes, field, start + 0x100);
    }
    let extended = AUXILIARY_START + 60;
    bytes[extended..extended + 8].copy_from_slice(b"MeSsAgEs");
    put32(&mut bytes, extended + 8, 0x409);
    put32(&mut bytes, extended + 12, 0x2f0);
    put32(&mut bytes, extended + 16, 5);
    put32(&mut bytes, extended + 96, 12345);

    let custom = extended + 124;
    bytes[custom..custom + 8].copy_from_slice(b"CuStHeAd");
    put32(&mut bytes, custom + 8, 16);
    put32(&mut bytes, custom + 12, 0x2f5);
    put32(&mut bytes, custom + 16, 4);
    bytes[custom + 20..custom + 28].copy_from_slice(b"TestMeta");
    bytes
}

#[allow(dead_code)]
pub const SHARED_DESCRIPTOR: usize = AUXILIARY_START + 60 + 40;
#[allow(dead_code)]
pub const SHARED_START: usize = 0x310;

#[allow(dead_code)]
pub fn with_shared(module_type: u32, embedded_header: bool) -> (Vec<u8>, usize) {
    let mut host = with_auxiliary(module_type);
    let mut shared = with_loader(0);
    shared[0x199..0x19f].copy_from_slice(b"Extern");
    shared[0x1c1..0x1c6].copy_from_slice(b"Child");
    let skip = if embedded_header { 0 } else { CODE };
    assert_eq!(host.len(), SHARED_START);
    let base = SHARED_START - skip;
    for (index, field) in [42, 50, 78, 86, 94, 102].into_iter().enumerate() {
        let word = |at| u32::from_le_bytes(shared[at..at + 4].try_into().unwrap());
        put32(
            &mut host,
            SHARED_DESCRIPTOR + index * 8,
            base as u32 + word(field),
        );
        put32(
            &mut host,
            SHARED_DESCRIPTOR + index * 8 + 4,
            word(field + 4),
        );
    }
    put32(&mut host, SHARED_DESCRIPTOR + 48, 4);
    put32(&mut host, SHARED_DESCRIPTOR + 52, (EXIT - CODE) as u32);
    host.extend_from_slice(&shared[skip..]);
    (host, base)
}
