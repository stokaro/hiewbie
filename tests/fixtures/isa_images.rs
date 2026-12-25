//! Generated executables around the code of an instruction set that a plugin
//! decodes.

/// Where the code starts in every image.
pub const ELF_CODE: u64 = 0x0001_0100;
pub const ELF_OFFSET: u64 = 0x100;
pub const PE_CODE: u64 = 0x0040_1000;
pub const PE_OFFSET: u64 = 0x200;
pub const TE_CODE: u64 = 0x0040_1000;
pub const TE_OFFSET: u64 = 0x80;

/// The header values of an ELF file.
#[derive(Clone, Copy)]
pub struct Header {
    pub machine: u16,
    pub wide: bool,
    pub big: bool,
    pub flags: u32,
}

/// An ELF file with one executable segment, whose code starts at the entry
/// point.
pub fn elf(header: Header, code: &[u8]) -> Vec<u8> {
    elf_at(header, ELF_CODE, code)
}

/// An ELF file with the entry point `entry`.
pub fn elf_at(header: Header, entry: u64, code: &[u8]) -> Vec<u8> {
    let Header {
        machine,
        wide,
        big,
        flags,
    } = header;
    let mut image = vec![
        0x7f,
        b'E',
        b'L',
        b'F',
        1 + u8::from(wide),
        1 + u8::from(big),
        1,
    ];
    image.resize(16, 0);
    let mut put = |size: usize, value: u64| {
        let bytes = value.to_le_bytes();
        let bytes = &bytes[..size];
        if big {
            image.extend(bytes.iter().rev());
        } else {
            image.extend(bytes);
        }
    };
    let long = if wide { 8 } else { 4 };
    let (header_size, segment_size) = if wide { (64, 56) } else { (52, 32) };
    put(2, 2);
    put(2, machine.into());
    put(4, 1);
    put(long, entry);
    put(long, header_size);
    put(long, 0);
    put(4, flags.into());
    for value in [header_size, segment_size, 1, 0, 0, 0] {
        put(2, value);
    }
    let end = ELF_OFFSET + code.len() as u64;
    put(4, 1);
    if wide {
        put(4, 5);
    }
    for value in [0, ELF_CODE - ELF_OFFSET, ELF_CODE - ELF_OFFSET, end, end] {
        put(long, value);
    }
    if !wide {
        put(4, 5);
    }
    put(long, 0x1000);
    image.resize(ELF_OFFSET as usize, 0);
    image.extend(code);
    image
}

/// A PE32 or PE32+ image with one code section.
pub fn pe(machine: u16, wide: bool, code: &[u8]) -> Vec<u8> {
    let mut image = vec![0; PE_OFFSET as usize];
    let mut put = |offset: usize, bytes: &[u8]| {
        image[offset..offset + bytes.len()].copy_from_slice(bytes);
    };
    put(0, b"MZ");
    put(0x3c, &[0x40]);
    put(0x40, b"PE\0\0");
    let optional: u16 = if wide { 0xf0 } else { 0xe0 };
    for (offset, value) in [
        (0x44, machine),
        (0x46, 1),
        (0x54, optional),
        (0x56, 0x0102),
        (0x58, if wide { 0x020b } else { 0x010b }),
        (0x88, 4),
        (0x9c, 3),
    ] {
        put(offset, &value.to_le_bytes());
    }
    for (offset, value) in [
        (0x68, 0x1000u32),
        (0x6c, 0x1000),
        (0x78, 0x1000),
        (0x7c, 0x200),
        (0x90, 0x2000),
        (0x94, 0x200),
        (if wide { 0xc4 } else { 0xb4 }, 16),
    ] {
        put(offset, &value.to_le_bytes());
    }
    // The image base: 8 bytes at 70h in PE32+, 4 bytes at 74h in PE32.
    put(
        if wide { 0x70 } else { 0x74 },
        &0x0040_0000u32.to_le_bytes(),
    );
    let section = 0x58 + usize::from(optional);
    put(section, b".text\0\0\0");
    for (offset, value) in [
        (8, code.len() as u32),
        (12, 0x1000),
        (16, 0x200),
        (20, PE_OFFSET as u32),
        (36, 0x6000_0020),
    ] {
        put(section + offset, &value.to_le_bytes());
    }
    image.extend(code);
    image.resize(0x400, 0);
    image
}

/// A TE image with one code section.
pub fn te(machine: u16, code: &[u8]) -> Vec<u8> {
    // The TE header replaces the PE headers, so that the code at RVA 1000h
    // follows the section table.
    const STRIPPED: u32 = 0x1000 - TE_OFFSET as u32 + 40;
    let mut image = vec![0; TE_OFFSET as usize];
    let mut put = |offset: usize, bytes: &[u8]| {
        image[offset..offset + bytes.len()].copy_from_slice(bytes);
    };
    put(0, b"VZ");
    put(2, &machine.to_le_bytes());
    put(4, &[1, 11]);
    put(6, &(STRIPPED as u16).to_le_bytes());
    put(8, &0x1000u32.to_le_bytes());
    put(12, &0x1000u32.to_le_bytes());
    put(16, &0x0040_0000u64.to_le_bytes());
    put(40, b".text\0\0\0");
    for (offset, value) in [
        (48, code.len() as u32),
        (52, 0x1000),
        (56, 0x200),
        // The place in the PE file that the TE image was made from.
        (60, 0x1000),
        (76, 0x6000_0020),
    ] {
        put(offset, &value.to_le_bytes());
    }
    image.extend(code);
    image.resize(TE_OFFSET as usize + 0x200, 0);
    image
}

/// RV64GC code. RV32 has no `ld`, and without C the third and fourth
/// instruction are unknown.
#[rustfmt::skip]
pub const RISCV: [u8; 28] = [
    0xef, 0x00, 0xc0, 0x00, // 00 jal 0c
    0xe3, 0x0e, 0x05, 0xfe, // 04 beqz a0,00
    0x15, 0x45,             // 08 c.li a0,5
    0x82, 0x80,             // 0a c.jr ra
    0x13, 0x01, 0x01, 0xff, // 0c addi sp,sp,-16
    0x83, 0x37, 0x81, 0x00, // 10 ld a5,8(sp)
    0x73, 0x00, 0x00, 0x00, // 14 ecall
    0x6f, 0xf0, 0x9f, 0xfe, // 18 j 00
];
pub const EM_RISCV: u16 = 243;
pub const PE_RISCV32: u16 = 0x5032;
pub const PE_RISCV64: u16 = 0x5064;

/// LoongArch code, assembled with GNU as 2.44. LA32 has no `add.d`.
#[rustfmt::skip]
pub const LOONGARCH: [u8; 48] = [
    0x00, 0x18, 0x00, 0x54, // 00 bl 18
    0x9f, 0xfc, 0xff, 0x43, // 04 beqz a0,00
    0x84, 0x14, 0x80, 0x02, // 08 addi.w a0,a0,5
    0x65, 0x20, 0x80, 0x28, // 0c ld.w a1,sp,8
    0x84, 0x94, 0x10, 0x00, // 10 add.d a0,a0,a1
    0x20, 0x00, 0x00, 0x4c, // 14 ret
    0x63, 0xc0, 0xbf, 0x02, // 18 addi.w sp,sp,-16
    0x61, 0x30, 0x80, 0x29, // 1c st.w ra,sp,12
    0x85, 0xe0, 0xff, 0x5f, // 20 bne a0,a1,00
    0xac, 0x68, 0x24, 0x14, // 24 lu12i.w t0,74565
    0x81, 0x79, 0x06, 0x4c, // 28 jirl ra,t0,1656
    0xff, 0xd7, 0xff, 0x53, // 2c b 00
];
/// Where the function starts in [`LOONGARCH`].
pub const LOONGARCH_FUNCTION: u64 = 0x18;
pub const EM_LOONGARCH: u16 = 258;
pub const PE_LOONGARCH32: u16 = 0x6232;
pub const PE_LOONGARCH64: u16 = 0x6264;

/// SPARC code, assembled with GNU as 2.44. A taken `bne,a` executes its delay
/// slot and `b,a` never does. V8 has no `mulx`.
#[rustfmt::skip]
pub const SPARC: [u8; 64] = [
    0x40, 0x00, 0x00, 0x0a, // 00 call 28
    0x90, 0x10, 0x20, 0x05, // 04 mov 5,%o0
    0x80, 0xa2, 0x00, 0x10, // 08 cmp %o0,%l0
    0x32, 0xbf, 0xff, 0xfd, // 0c bne,a 00
    0x90, 0x02, 0x20, 0x01, // 10 inc %o0
    0x02, 0x80, 0x00, 0x05, // 14 be 28
    0x01, 0x00, 0x00, 0x00, // 18 nop
    0x30, 0xbf, 0xff, 0xf9, // 1c b,a 00
    0x03, 0x04, 0x8d, 0x15, // 20 sethi %hi(0x12345400),%g1
    0xd2, 0x00, 0x62, 0x78, // 24 ld [ %g1 + 0x278 ],%o1
    0x9d, 0xe3, 0xbf, 0xa0, // 28 save %sp,-96,%sp
    0xf0, 0x27, 0xbf, 0xfc, // 2c st %i0,[ %fp + -4 ]
    0x85, 0xa0, 0x08, 0x21, // 30 fadds %f0,%f1,%f2
    0xb0, 0x4e, 0x00, 0x19, // 34 mulx %i0,%i1,%i0
    0x81, 0xc7, 0xe0, 0x08, // 38 ret
    0x81, 0xe8, 0x00, 0x00, // 3c restore
];
/// Where the function starts in [`SPARC`].
pub const SPARC_FUNCTION: u64 = 0x28;
pub const EM_SPARC: u16 = 2;
pub const EM_SPARC32PLUS: u16 = 18;
pub const EM_SPARCV9: u16 = 43;
pub const CPU_TYPE_SPARC: u32 = 14;

/// S/390 code with instructions of 2, 4 and 6 bytes, assembled with GNU as
/// 2.44. ESA/390 has no `lgr` and no `lg`.
#[rustfmt::skip]
pub const S390: [u8; 60] = [
    0xa7, 0x28, 0x00, 0x0a,             // 00 lhi %r2,10
    0xc0, 0xe5, 0x00, 0x00, 0x00, 0x10, // 04 brasl %r14,24
    0x12, 0x22,                         // 0a ltr %r2,%r2
    0xa7, 0x84, 0x00, 0x0c,             // 0c je 24
    0xa7, 0x74, 0xff, 0xf8,             // 10 jne 00
    0xb9, 0x04, 0x00, 0x32,             // 14 lgr %r3,%r2
    0x41, 0x12, 0x30, 0x08,             // 18 la %r1,8(%r2,%r3)
    0x0d, 0xe1,                         // 1c basr %r14,%r1
    0xa7, 0xf4, 0xff, 0xf1,             // 1e j 00
    0x07, 0x07,                         // 22 nopr %r7
    0x90, 0x6f, 0xf0, 0x18,             // 24 stm %r6,%r15,24(%r15)
    0xe3, 0x40, 0xf0, 0xa0, 0x00, 0x04, // 28 lg %r4,160(%r15)
    0xd2, 0x0f, 0x20, 0x00, 0x40, 0x08, // 2e mvc 0(16,%r2),8(%r4)
    0x1a, 0x23,                         // 34 ar %r2,%r3
    0xa7, 0x46, 0xff, 0xff,             // 36 brct %r4,34
    0x07, 0xfe,                         // 3a br %r14
];
/// Where the function starts in [`S390`].
pub const S390_FUNCTION: u64 = 0x24;
pub const EM_S390: u16 = 22;

/// Big-endian MIPS III code, assembled with GNU as 2.44 for [`ELF_CODE`]. The
/// `ld` needs a 64-bit profile.
#[rustfmt::skip]
pub const MIPS: [u8; 40] = [
    0x0c, 0x00, 0x40, 0x47, // 00 jal 1c
    0x24, 0x04, 0x00, 0x05, // 04 li a0,5
    0x10, 0x40, 0xff, 0xfd, // 08 beqz v0,00
    0x8f, 0xa5, 0x00, 0x08, // 0c lw a1,8(sp)
    0xdf, 0xa6, 0x00, 0x10, // 10 ld a2,16(sp)
    0x03, 0xe0, 0x00, 0x08, // 14 jr ra
    0x00, 0x00, 0x00, 0x00, // 18 nop
    0x27, 0xbd, 0xff, 0xe0, // 1c addiu sp,sp,-32
    0x08, 0x00, 0x40, 0x40, // 20 j 00
    0xaf, 0xbf, 0x00, 0x1c, // 24 sw ra,28(sp)
];
/// Big-endian MIPS32 code that calls a MIPS16e function at 10h, which calls
/// itself and the MIPS32 code. From the same assembler.
#[rustfmt::skip]
pub const MIPS16: [u8; 38] = [
    0x74, 0x00, 0x40, 0x44, // 00 jalx 10
    0x00, 0x00, 0x00, 0x00, // 04 nop
    0x10, 0x40, 0xff, 0xfd, // 08 beqz v0,00
    0x00, 0x00, 0x00, 0x00, // 0c nop
    0x63, 0xfc,             // 10 addiu sp,-32
    0x22, 0xfe,             // 12 beqz v0,10
    0x94, 0x02,             // 14 lw a0,8(sp)
    0x18, 0x00, 0x40, 0x44, // 16 jal 10
    0x65, 0x00,             // 1a nop
    0x1c, 0x00, 0x40, 0x40, // 1c jalx 00
    0x65, 0x00,             // 20 nop
    0xe8, 0x20,             // 22 jr ra
    0x65, 0x00,             // 24 nop
];
/// Where the MIPS16e function starts in [`MIPS16`].
pub const MIPS16_FUNCTION: u64 = 0x10;
/// Big-endian microMIPS code, whose entry point is odd.
#[rustfmt::skip]
pub const MICROMIPS: [u8; 22] = [
    0x4f, 0xf1,             // 00 addiu sp,sp,-32
    0x8d, 0x7e,             // 02 beqz v0,00
    0x0c, 0x00,             // 04 nop
    0xf4, 0x00, 0x80, 0x80, // 06 jal 00
    0x00, 0x00, 0x00, 0x00, // 0a nop
    0x40, 0xa4, 0xff, 0xf7, // 0e bnezc a0,00
    0x45, 0x9f,             // 12 jr ra
    0x0c, 0x00,             // 14 nop
];
pub const EM_MIPS: u16 = 8;
pub const EM_MIPS_RS3_LE: u16 = 10;
/// The PE machines of MIPS and the CPU profile of each.
pub const PE_MIPS: [(u16, &str); 7] = [
    (0x162, "mips1"),
    (0x166, "mips3o32"),
    (0x168, "mips4o32"),
    (0x169, "mips3o32"),
    (0x266, "mips3o32"),
    (0x366, "mips4o32"),
    (0x466, "mips4o32"),
];

/// Big-endian PowerPC code, assembled with GNU as 2.44. `ld` needs a 64-bit
/// profile, `vxor` a vector unit and `pli` POWER10.
#[rustfmt::skip]
pub const PPC: [u8; 44] = [
    0x48, 0x00, 0x00, 0x15, // 00 bl 14
    0x2c, 0x03, 0x00, 0x00, // 04 cmpwi r3,0
    0x41, 0x82, 0xff, 0xf8, // 08 beq 00
    0xe8, 0x81, 0x00, 0x08, // 0c ld r4,8(r1)
    0x4e, 0x80, 0x00, 0x20, // 10 blr
    0x94, 0x21, 0xff, 0xf0, // 14 stwu r1,-16(r1)
    0x7c, 0x08, 0x02, 0xa6, // 18 mflr r0
    0x10, 0x42, 0x14, 0xc4, // 1c vxor v2,v2,v2
    0x4b, 0xff, 0xff, 0xe0, // 20 b 00
    0x06, 0x00, 0x00, 0x00, // 24 pli r3,1
    0x38, 0x60, 0x00, 0x01,
];
/// Where the function starts in [`PPC`].
pub const PPC_FUNCTION: u64 = 0x14;
pub const EM_PPC: u16 = 20;
pub const EM_PPC64: u16 = 21;
/// The PE machines of PowerPC, without and with floating-point support.
pub const PE_PPC: [u16; 2] = [0x1f0, 0x1f1];
pub const CPU_TYPE_PPC: u32 = 18;
pub const CPU_TYPE_PPC64: u32 = 0x0100_0012;

/// The code in the other byte order, for instruction units of `unit` bytes.
pub fn swapped(code: &[u8], unit: usize) -> Vec<u8> {
    let units = code.chunks(unit);
    units.flat_map(|unit| unit.iter().rev().copied()).collect()
}

/// An eBPF program and a function, assembled with LLVM 19.1. The second row
/// refers to a map and has 16 bytes.
#[rustfmt::skip]
pub const EBPF: [u8; 128] = [
    0xbf, 0x16, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // 00 r6 = r1
    0x18, 0x11, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, // 08 r1 = map_by_fd(0x3)
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x61, 0x62, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, // 18 w2 = *(u32 *)(r6 + 0x4)
    0x15, 0x02, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, // 20 if r2 == 0x0 goto 48
    0x85, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, // 28 call 0x1
    0x85, 0x10, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, // 30 call 58
    0x37, 0x00, 0x01, 0x00, 0x03, 0x00, 0x00, 0x00, // 38 r0 s/= 0x3
    0x05, 0x00, 0xfa, 0xff, 0x00, 0x00, 0x00, 0x00, // 40 goto 18
    0xb7, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // 48 r0 = 0x0
    0x95, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // 50 exit
    0x18, 0x00, 0x00, 0x00, 0x88, 0x77, 0x66, 0x55, // 58 r0 = 0x1122334455667788 ll
    0x00, 0x00, 0x00, 0x00, 0x44, 0x33, 0x22, 0x11,
    0x7b, 0x0a, 0xf8, 0xff, 0x00, 0x00, 0x00, 0x00, // 68 *(u64 *)(r10 - 0x8) = r0
    0xdb, 0x0a, 0xf8, 0xff, 0x01, 0x00, 0x00, 0x00, // 70 r0 = atomic_fetch_add(...)
    0x95, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // 78 exit
];
/// Where the function starts in [`EBPF`].
pub const EBPF_FUNCTION: u64 = 0x58;
pub const EM_BPF: u16 = 247;

/// One eBPF instruction, or both halves of a long one, for a big-endian
/// machine.
pub fn ebpf_big(code: &[u8]) -> Vec<u8> {
    let mut big = code.to_vec();
    let mut second = false;
    for slot in big.as_chunks_mut::<8>().0 {
        slot[2..4].reverse();
        slot[4..].reverse();
        if !second {
            slot[1] = slot[1].rotate_left(4);
        }
        second = !second && slot[0] == 0x18;
    }
    big
}

/// DEC Alpha code with instructions of three extensions, assembled with GNU as
/// 2.44.
#[rustfmt::skip]
pub const ALPHA: [u8; 80] = [
    0xf0, 0xff, 0xde, 0x23, // 00 lda sp,-16(sp)
    0x00, 0x00, 0x5e, 0xb7, // 04 stq ra,0(sp)
    0x09, 0x00, 0x40, 0xd3, // 08 bsr ra,30
    0xfc, 0xff, 0x1f, 0xe4, // 0c beq v0,00
    0x01, 0xb0, 0x00, 0x40, // 10 addl v0,0x5,t0
    0x02, 0x00, 0xe1, 0x73, // 14 sextb t0,t1
    0x03, 0x06, 0xe2, 0x73, // 18 ctpop t1,t2
    0x62, 0x15, 0xe1, 0x53, // 1c sqrtt $f1,$f2
    0xf7, 0x7f, 0x5b, 0x6b, // 20 jsr ra,(t12),00
    0xf6, 0xff, 0xff, 0xc3, // 24 br 00
    0x83, 0x00, 0x00, 0x00, // 28 callsys
    0x00, 0x00, 0xfe, 0x2f, // 2c unop
    0x00, 0x10, 0xbb, 0x27, // 30 ldah gp,4096(t12)
    0x08, 0x00, 0x50, 0x8d, // 34 ldt $f10,8(a0)
    0x00, 0xb4, 0x4b, 0x59, // 38 addt/su $f10,$f11,$f0
    0xfc, 0xff, 0x1f, 0xd4, // 3c fbne $f0,30
    0xc0, 0x04, 0x22, 0x44, // 40 cmovne t0,t1,v0
    0x00, 0x40, 0x00, 0x60, // 44 mb
    0x01, 0x80, 0xfa, 0x6b, // 48 ret
    0x1f, 0x04, 0xff, 0x47, // 4c nop
];
/// Where the function starts in [`ALPHA`].
pub const ALPHA_FUNCTION: u64 = 0x30;
/// The machine value that the Linux and BSD tools write, and the assigned one.
pub const EM_ALPHA: u16 = 0x9026;
pub const EM_ALPHA_ASSIGNED: u16 = 41;
pub const PE_ALPHA: u16 = 0x184;
pub const PE_ALPHA64: u16 = 0x284;

/// SH-4A code in little-endian order, assembled with GNU as 2.44.
#[rustfmt::skip]
pub const SUPERH: [u8; 52] = [
    0x22, 0x4f, // 00 sts.l pr,@-r15
    0x08, 0xd1, // 02 mov.l 24,r1
    0x0b, 0x41, // 04 jsr @r1
    0x05, 0xe4, // 06 mov #5,r4
    0x08, 0x20, // 08 tst r0,r0
    0x07, 0x8d, // 0a bt.s 1c
    0xfc, 0x7f, // 0c add #-4,r15
    0x0b, 0xb0, // 0e bsr 28
    0x03, 0x64, // 10 mov r0,r4
    0x49, 0xf2, // 12 fmov @r4+,fr2
    0xfd, 0xf4, // 14 fsca fpul,dr4
    0xe9, 0x44, // 16 movua.l @r4+,r0
    0xf2, 0xaf, // 18 bra 00
    0xb3, 0x42, // 1a stc.l r3_bank,@-r2
    0x26, 0x4f, // 1c lds.l @r15+,pr
    0x0b, 0x00, // 1e rts
    0x04, 0x7f, // 20 add #4,r15
    0x09, 0x00, // 22 nop
    0x00, 0x00, 0x00, 0x00, // 24 the address of a function
    0x43, 0x50, // 28 mov.l @(12,r4),r0
    0x5c, 0x40, // 2a shad r5,r0
    0x56, 0x30, // 2c cmp/hi r5,r0
    0xfb, 0x8b, // 2e bf 28
    0x0b, 0x00, // 30 rts
    0x04, 0xc5, // 32 mov.w @(8,gbr),r0
];
/// Where the function and its address are in [`SUPERH`].
pub const SUPERH_FUNCTION: u64 = 0x28;
pub const SUPERH_LITERAL: u64 = 0x24;
/// SH-2A code with instructions of 4 bytes, in big-endian order.
#[rustfmt::skip]
pub const SUPERH_2A: [u8; 24] = [
    0x01, 0xe0, 0xdc, 0xbb, // 00 movi20 #-74565,r1
    0x3f, 0x11, 0x23, 0xff, // 04 mov.l r1,@(4092,r15)
    0x32, 0x39, 0x30, 0x11, // 08 bld.b #3,@(17,r2)
    0x41, 0x4b, // 0c jsr/n @r1
    0x43, 0x84, // 0e divu r0,r3
    0xaf, 0xf6, // 10 bra 00
    0x86, 0x37, // 12 bclr #7,r3
    0x4e, 0xf1, // 14 movml.l r14,@-r15
    0x00, 0x09, // 16 nop
];
/// SH3-DSP code with a loop, in little-endian order.
#[rustfmt::skip]
pub const SUPERH_DSP: [u8; 20] = [
    0x01, 0x8c, // 00 ldrs 06
    0x02, 0x8e, // 02 ldre 0a
    0x10, 0x82, // 04 setrc #16
    0x4b, 0xf8, 0x22, 0x75, // 06 padd pmuls movx.w movy.w
    0x00, 0xf8, 0x85, 0x82, // 0a dct pshl a0,y0,a1
    0x7b, 0xf6, // 0e movs.l a0,@r2+
    0x0b, 0x00, // 10 rts
    0x00, 0xf0, // 12 nopx nopy
];
pub const EM_SH: u16 = 42;
/// The processors in the ELF flags.
pub const EF_SH3_DSP: u32 = 5;
pub const EF_SH4: u32 = 9;
pub const EF_SH5: u32 = 10;
pub const EF_SH4A: u32 = 12;
pub const EF_SH2A: u32 = 13;
pub const PE_SH4: u16 = 0x1a6;
/// EFI Byte Code for an image at 400000h with the code at 401000h.
#[rustfmt::skip]
pub const EBC: [u8; 68] = [
    0x60, 0x00, 0x02, 0x92, // 00 MOVqw R0,R0(-2,-128)
    0x79, 0x01, 0x38, 0x00, // 04 MOVRELw R1,40
    0x83, 0x10, 0x1e, 0x00, 0x00, 0x00, // 08 CALL32 2c
    0x6d, 0x07, 0x00, 0x00, // 0e CMPI64weq R7,0
    0xc2, 0x0a, // 12 JMP8cs 28
    0xe8, 0xa9, // 14 MOVqq @R1(+1,+8),@R2(-1,-16)
    0x01, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10,
    0x01, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x90,
    0x04, 0x00, // 26 RET
    0x02, 0xfe, // 28 JMP8 26
    0x00, 0x03, // 2a BREAK 3
    0xcc, 0x17, 0x10, 0x00, // 2c ADD64 R7,R1(+16)
    0x83, 0x29, 0x83, 0x01, 0x00, 0x10, // 30 CALL32EXa @R1(+3,+24)
    0x81, 0x00, 0x00, 0x10, 0x40, 0x00, // 36 JMP32a 401000
    0x04, 0x00, // 3c RET
    0x27, 0x00, // 3e a reserved opcode
    0x48, 0x00, 0x69, 0x00, // 40 "Hi"
];
/// Where the function and the string are in [`EBC`].
pub const EBC_FUNCTION: u64 = 0x2c;
pub const EBC_STRING: u64 = 0x40;
pub const PE_EBC: u16 = 0x0ebc;

/// IA-64 code, assembled with GNU as 2.40. A bundle has three rows, or two
/// with a long instruction.
#[rustfmt::skip]
pub const IA64: [u8; 144] = [
    0x01, 0x00, 0x19, 0x0a, 0x80, 0x05, // 00 MII alloc r32=ar.pfs,6,5,0
    0x10, 0x02, 0x00, 0x62, 0x00, 0x80, // 06     mov r33=b0
    0x01, 0x67, 0xfc, 0x8c,             // 0c     adds r12=-16,r12 ;;
    0x05, 0x70, 0x20, 0x18, 0x18, 0x94, // 10 MLX ld8 r14=[r12],8
    0x9a, 0x78, 0x56, 0x34, 0x12, 0x40, // 16     movl r2=0x123456789abcdef0 ;;
    0x00, 0x97, 0xf7, 0x66,
    0x0a, 0x30, 0x28, 0x1c, 0x07, 0xb9, // 20 MMI cmp.eq p6,p7=10,r14 ;;
    0x81, 0x77, 0x3c, 0x72, 0xaf, 0x03, // 26     (p06) st8.rel [r15]=r14,-8
    0xe1, 0x10, 0x48, 0x80,             // 2c     (p07) shladd r8=r14,3,r2
    0x1c, 0x48, 0x18, 0x00, 0xe1, 0x10, // 30 MFB getf.sig r9=f6
    0x80, 0x58, 0x24, 0x14, 0x48, 0x03, // 36     fma.d.s0 f8=f9,f10,f11
    0xd0, 0xff, 0xff, 0x4a,             // 3c     (p06) br.cond.dptk.few 00
    0x11, 0x08, 0x38, 0x00, 0x40, 0x04, // 40 MIB chk.s.m r14,50
    0xa0, 0x40, 0x38, 0x0e, 0x29, 0x00, // 46     extr.u r10=r14,4,8
    0x28, 0x00, 0x00, 0x50,             // 4c     br.call.sptk.many b0=60 ;;
    0xf7, 0x00, 0xee, 0xff, 0x7f, 0x12, // 50 BBB (p07) br.cond.spnt.many 00
    0x00, 0x00, 0x00, 0x00, 0x10, 0x80, // 56     nop.b 0
    0x08, 0x00, 0x84, 0x00,             // 5c     br.ret.sptk.many b0 ;;
    0x0e, 0x00, 0x00, 0x1c, 0x62, 0x19, // 60 MMF lfetch.nt1 [r14]
    0xb0, 0x00, 0xb0, 0x44, 0x08, 0xe0, // 66     mov.m r11=ar.itc
    0xa0, 0x40, 0x24, 0xe8,             // 6c     xma.l f7=f8,f9,f10
    0x13, 0x00, 0x00, 0x00, 0x00, 0x02, // 70 MBB break.m 0x100000
    0xe0, 0x07, 0x00, 0xa2, 0x11, 0x00, // 76     brp.ret.sptk b0,50
    0x90, 0xff, 0xff, 0x48,             // 7c     br.few 00 ;;
    0x06, 0x00, 0x00, 0x00, 0x01, 0x00, // 80 a template without slots
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00,
];
/// Where the function and the last bundle in front of it are in [`IA64`].
pub const IA64_FUNCTION: u64 = 0x60;
pub const IA64_LAST: u64 = 0x50;
pub const EM_IA_64: u16 = 50;
pub const PE_IA64: u16 = 0x0200;

/// 68000 code for an image that has it at 10100h: a routine that copies a
/// string and calls two others, with a loop, PC-relative operands, a call into
/// a ROM outside the image, the string and a call that the end of the file cuts.
#[rustfmt::skip]
pub const M68K: [u8; 92] = [
    0x48, 0xe7, 0xe0, 0xc0,             // 00 movem.l d0-d2/a0-a1,-(a7)
    0x41, 0xfa, 0x00, 0x4a,             // 04 lea ($10150,pc),a0
    0x43, 0xf9, 0x00, 0xff, 0x00, 0x00, // 08 lea ($ff0000).l,a1
    0x70, 0x07,                         // 0e moveq #$7,d0
    0x12, 0xd8,                         // 10 move.b (a0)+,(a1)+
    0x51, 0xc8, 0xff, 0xfc,             // 12 dbf d0,$10110
    0x61, 0x00, 0x00, 0x10,             // 16 bsr.w $10128
    0x4e, 0xb9, 0x00, 0x01, 0x01, 0x40, // 1a jsr ($10140).l
    0x4c, 0xdf, 0x03, 0x07,             // 20 movem.l (a7)+,d0-d2/a0-a1
    0x4e, 0x75,                         // 24 rts
    0x4e, 0x71,                         // 26 nop
    0x41, 0xfa, 0x00, 0x26,             // 28 lea ($10150,pc),a0
    0x72, 0x00,                         // 2c moveq #$0,d1
    0x74, 0x07,                         // 2e moveq #$7,d2
    0xd2, 0x18,                         // 30 add.b (a0)+,d1
    0x51, 0xca, 0xff, 0xfc,             // 32 dbf d2,$10130
    0x0c, 0x01, 0x00, 0xb6,             // 36 cmpi.b #$b6,d1
    0x67, 0x02,                         // 3a beq.s $1013e
    0x44, 0x01,                         // 3c neg.b d1
    0x4e, 0x75,                         // 3e rts
    0x46, 0xfc, 0x27, 0x00,             // 40 move.w #$2700,sr
    0x36, 0x3b, 0x00, 0x0a,             // 44 move.w ($10150,pc,d0.w),d3
    0x4e, 0xb9, 0x00, 0xfc, 0x00, 0x00, // 48 jsr ($fc0000).l
    0x4e, 0xd0,                         // 4e jmp (a0)
    b'H', b'E', b'L', b'L', b'O', b'!', b'!', 0,     // 50 "HELLO!!"
    0x4e, 0xb9, 0x00, 0x01,             // 58 jsr, cut
];
/// Where the two routines, the string and the cut call are in [`M68K`].
pub const M68K_SUM: u64 = 0x28;
pub const M68K_SETUP: u64 = 0x40;
pub const M68K_STRING: u64 = 0x50;
pub const M68K_CUT: u64 = 0x58;
/// Instructions with each kind of target, and a jump through a table, which has
/// none. Raw at 1000h on the 68020, they name the `rts` at the end.
#[rustfmt::skip]
pub const M68K_TARGETS: [u8; 58] = [
    0x60, 0x00, 0x00, 0x36,                         // 00 bra.w $1038
    0x4e, 0xf9, 0x00, 0x00, 0x10, 0x38,             // 04 jmp ($1038).l
    0x4e, 0xfa, 0x00, 0x2c,                         // 0a jmp ($1038,pc)
    0x4e, 0xfb, 0x00, 0x00,                         // 0e jmp ($1010,pc,d0.w)
    0x23, 0xfc, 0x00, 0x00, 0x00, 0x01,             // 12 move.l #$1,($1038).l
    0x00, 0x00, 0x10, 0x38,
    0x41, 0xf9, 0x00, 0x00, 0x10, 0x38,             // 1c lea ($1038).l,a0
    0x4e, 0xf0, 0x01, 0xf1, 0x00, 0x00, 0x10, 0x38, // 22 jmp ([$1038])
    0xf2, 0x81, 0x00, 0x0c,                         // 2a fbeq.w $1038
    0xf0, 0x80, 0x00, 0x08,                         // 2e pbbs.w $1038
    0x4e, 0xbb, 0x01, 0x61, 0x00, 0x04,             // 32 jsr ([$1038,pc])
    0x4e, 0x75,                                     // 38 rts
];
/// Where the `rts` is in [`M68K_TARGETS`].
pub const M68K_TARGET: u64 = 0x38;
pub const EM_68K: u16 = 4;
/// The flags of the GNU tools for the 68000 alone, CPU32, Fido and ColdFire
/// ISA B.
pub const EF_M68K_M68000: u32 = 0x0100_0000;
pub const EF_M68K_CPU32: u32 = 0x0081_0000;
pub const EF_M68K_FIDO: u32 = 0x0200_0000;
pub const EF_M68K_CF_ISA_B: u32 = 0x05;
pub const CPU_TYPE_MC680X0: u32 = 6;
