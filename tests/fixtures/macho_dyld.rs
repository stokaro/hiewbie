//! Independently generated Mach-O dyld records. No external binary inputs.

#![allow(dead_code)]

pub const BASE: u64 = 0x1_0000_0000;
pub const CODE: usize = 0x400;
pub const SLOT: usize = 0x800;
pub const EXPORT: usize = 0x0a00;
pub const CHAIN: usize = 0x0b00;
pub const BIND: usize = 0x0c00;
pub const LAZY: usize = 0x0c40;
pub const WEAK: usize = 0x0c80;
pub const REBASE: usize = 0x0cc0;
pub const INDIRECT: usize = 0x0d40;
pub const NLIST: usize = 0x0d00;
pub const STRINGS: usize = 0x0d20;
pub const POOL: usize = CHAIN + 68;
pub const CHAIN_COMMAND: usize = 32 + 72 + 48 + 16;

pub fn opaque_names(encoding: u32) -> Vec<u8> {
    // zlib.compress(b"_target\0") generated independently with Python.
    const ZLIB: [u8; 16] = [
        0x78, 0x9c, 0x8b, 0x2f, 0x49, 0x2c, 0x4a, 0x4f, 0x2d, 0x61, 0, 0, 0x0e, 0x5f, 2, 0xe7,
    ];
    let mut bytes = modern(6);
    put32(&mut bytes, CHAIN + 24, encoding);
    put32(&mut bytes, CHAIN_COMMAND + 12, 68 + ZLIB.len() as u32);
    bytes[POOL..POOL + ZLIB.len()].copy_from_slice(&ZLIB);
    bytes
}

pub fn modern(pointer_format: u16) -> Vec<u8> {
    let mut bytes = image(
        if pointer_format == 3 {
            7
        } else if matches!(pointer_format, 1 | 9 | 12) {
            0x0100_000c
        } else {
            0x0100_0007
        },
        &[
            payload(0x8000_0033, EXPORT, 41),
            payload(0x8000_0034, CHAIN, 76),
        ],
        false,
    );
    exports(&mut bytes);
    put32(&mut bytes, CHAIN + 4, 32);
    put32(&mut bytes, CHAIN + 8, 64);
    put32(&mut bytes, CHAIN + 12, 68);
    put32(&mut bytes, CHAIN + 16, 1);
    put32(&mut bytes, CHAIN + 20, 1);
    put32(&mut bytes, CHAIN + 32, 1);
    put32(&mut bytes, CHAIN + 36, 8);
    put32(&mut bytes, CHAIN + 40, 24);
    put16(&mut bytes, CHAIN + 44, 0x1000);
    put16(&mut bytes, CHAIN + 46, pointer_format);
    put16(&mut bytes, CHAIN + 60, 1);
    put16(&mut bytes, CHAIN + 62, SLOT as u16);
    put32(&mut bytes, CHAIN + 64, 1 | 0x100);
    bytes[CHAIN + 68..CHAIN + 76].copy_from_slice(b"_target\0");
    if pointer_format == 3 {
        put32(&mut bytes, CHAIN + 56, 0x4000);
        put32(&mut bytes, SLOT, (1 << 31) | (1 << 26) | (63 << 20));
        put32(&mut bytes, SLOT + 4, 0x1000 + CODE as u32);
        return bytes;
    }
    let (bind, rebase) = if matches!(pointer_format, 1 | 9 | 12) {
        (
            (3 << 62) | (1 << 51) | (2 << 49) | (1 << 48) | (0x1234 << 32),
            (1 << 63) | CODE as u64,
        )
    } else {
        (
            (1 << 63) | (2 << 51),
            if pointer_format == 2 {
                BASE + CODE as u64
            } else {
                CODE as u64
            },
        )
    };
    put64(&mut bytes, SLOT, bind);
    put64(&mut bytes, SLOT + 8, rebase);
    bytes
}

pub fn classic() -> Vec<u8> {
    let mut info = command(0x8000_0022, 48);
    for (field, offset, length) in [
        (8, REBASE, 6),
        (16, BIND, 18),
        (24, WEAK, 13),
        (32, LAZY, 14),
        (40, EXPORT, 41),
    ] {
        put32(&mut info, field, offset as u32);
        put32(&mut info, field + 4, length);
    }
    let mut symtab = command(2, 24);
    put32(&mut symtab, 8, NLIST as u32);
    put32(&mut symtab, 12, 2);
    put32(&mut symtab, 16, STRINGS as u32);
    put32(&mut symtab, 20, 29);
    let mut dysymtab = command(0xb, 80);
    put32(&mut dysymtab, 24, 0);
    put32(&mut dysymtab, 28, 1);
    put32(&mut dysymtab, 56, INDIRECT as u32);
    put32(&mut dysymtab, 60, 2);
    let mut bytes = image(0x0100_0007, &[info, symtab, dysymtab], true);
    exports(&mut bytes);
    bytes[BIND..BIND + 18].copy_from_slice(b"\x11\x40_normal\0\x51\x60\x7E\x70\x80\x10\x90\0");
    bytes[WEAK..WEAK + 13].copy_from_slice(b"\x41_weak\0\x51\x70\x90\x10\x90\0");
    bytes[LAZY..LAZY + 14].copy_from_slice(b"\x11\x40_lazy\0\x70\x88\x10\x90\0\0");
    bytes[REBASE..REBASE + 6].copy_from_slice(&[0x11, 0x20, 0x98, 0x10, 0x51, 0]);
    put64(&mut bytes, SLOT, BASE + CODE as u64);
    put64(&mut bytes, SLOT + 24, BASE + CODE as u64);
    put32(&mut bytes, NLIST, 1);
    bytes[NLIST + 4] = 1;
    bytes[NLIST + 7] = 1;
    bytes[STRINGS..STRINGS + 9].copy_from_slice(b"\0_indr\0\0\0");
    put32(&mut bytes, NLIST + 16, 9);
    bytes[NLIST + 20] = 0x0f;
    bytes[NLIST + 21] = 1;
    put16(&mut bytes, NLIST + 22, 0x10);
    put64(&mut bytes, NLIST + 24, BASE);
    bytes[STRINGS + 9..STRINGS + 29].copy_from_slice(b"__mh_execute_header\0");
    put32(&mut bytes, INDIRECT + 4, 0xc000_0000);
    bytes
}

pub fn arm32_classic_literal(thumb_source: bool) -> Vec<u8> {
    let mut info = command(0x8000_0022, 48);
    let bind = b"\x11\x40_normal\0\x51\x60\x7E\x70\x80\x10\x90\0";
    // As with Apple ld streams that end on the final opcode, there is no DONE.
    let rebase = [0x11, 0x20, 0x84, 0x10, 0x51];
    put32(&mut info, 8, REBASE as u32);
    put32(&mut info, 12, rebase.len() as u32);
    put32(&mut info, 16, BIND as u32);
    put32(&mut info, 20, bind.len() as u32);
    let mut bytes = image(12, &[info], false);
    put32(&mut bytes, 8, 9); // CPU_SUBTYPE_ARM_V7
    bytes[BIND..BIND + bind.len()].copy_from_slice(bind);
    bytes[REBASE..REBASE + rebase.len()].copy_from_slice(&rebase);
    // Both LDR PC instructions address SLOT + 4. The adjacent word is bound.
    // LLVM MC 23.1.6, armv7-apple-ios7.0: A32 [pc, #1020], T32 [pc, #1024].
    let load_pc = if thumb_source {
        0xf400_f8df
    } else {
        0xe59f_f3fc
    };
    put32(&mut bytes, CODE, load_pc);
    let target = CODE + 0x40;
    let pointer = 0x1000 + target as u32 + u32::from(!thumb_source);
    put32(&mut bytes, SLOT, pointer);
    put32(&mut bytes, SLOT + 4, pointer);
    if thumb_source {
        put32(&mut bytes, target, 0xe320_f000);
    } else {
        put16(&mut bytes, target, 0xbf00);
    }
    bytes
}

fn exports(bytes: &mut [u8]) {
    // Root edges name the child with no common prefix. Child offsets are
    // relative to the root. Terminals start one byte after their node.
    let trie = b"\0\x03_def\0\x16_fwd\0\x1B_res\0\x22\0\0\x03\0\x80\x08\0\x05\x08\x01_x\0\0\x05\x10\x80\x08\x90\x08\0";
    bytes[EXPORT..EXPORT + trie.len()].copy_from_slice(trie);
}

fn image(cpu: u32, extra: &[Vec<u8>], indirect: bool) -> Vec<u8> {
    let mut bytes = vec![0; 0x1000];
    let wide = cpu & 0x0100_0000 != 0;
    let header = if wide { 32 } else { 28 };
    put32(&mut bytes, 0, if wide { 0xfeed_facf } else { 0xfeed_face });
    put32(&mut bytes, 4, cpu);
    put32(&mut bytes, 8, if cpu == 0x0100_0007 { 3 } else { 0 });
    put32(&mut bytes, 12, 2);
    put32(&mut bytes, 16, (extra.len() + 2) as u32);
    put32(&mut bytes, 24, 0x80);
    let segment_size = if indirect {
        152
    } else if wide {
        72
    } else {
        56
    };
    let mut segment = command(if wide { 0x19 } else { 1 }, segment_size);
    segment[8..14].copy_from_slice(b"__TEXT");
    if wide {
        put64(&mut segment, 24, BASE);
        put64(&mut segment, 32, bytes.len() as u64);
        put64(&mut segment, 48, bytes.len() as u64);
        put32(&mut segment, 56, 7);
        put32(&mut segment, 60, 5);
    } else {
        put32(&mut segment, 24, 0x1000);
        put32(&mut segment, 28, bytes.len() as u32);
        put32(&mut segment, 36, bytes.len() as u32);
        put32(&mut segment, 40, 7);
        put32(&mut segment, 44, 5);
    }
    if indirect {
        put32(&mut segment, 64, 1);
        segment[72..80].copy_from_slice(b"__la_ptr");
        segment[88..94].copy_from_slice(b"__TEXT");
        put64(&mut segment, 104, BASE + SLOT as u64);
        put64(&mut segment, 112, 16);
        put32(&mut segment, 120, SLOT as u32);
        put32(&mut segment, 136, 7);
    }
    let mut library = command(0xc, 48);
    put32(&mut library, 8, 24);
    library[24..42].copy_from_slice(b"/usr/lib/libDemo.d");
    let mut at = header;
    for command in [&segment, &library].into_iter().chain(extra) {
        bytes[at..at + command.len()].copy_from_slice(command);
        at += command.len();
    }
    put32(&mut bytes, 20, (at - header) as u32);
    // x86-64 call qword ptr [rip + SLOT - (CODE + 6)]
    bytes[CODE..CODE + 2].copy_from_slice(&[0xff, 0x15]);
    put32(&mut bytes, CODE + 2, (SLOT - CODE - 6) as u32);
    bytes[CODE + 6] = 0xc3;
    bytes
}

fn command(kind: u32, size: usize) -> Vec<u8> {
    let mut bytes = vec![0; size];
    put32(&mut bytes, 0, kind);
    put32(&mut bytes, 4, size as u32);
    bytes
}

fn payload(kind: u32, offset: usize, size: u32) -> Vec<u8> {
    let mut bytes = command(kind, 16);
    put32(&mut bytes, 8, offset as u32);
    put32(&mut bytes, 12, size);
    bytes
}

pub fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

pub fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

pub fn put64(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}
