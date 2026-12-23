//! One rule for each instruction set.
//!
//! A rule combines two measures. The share of units that look like common
//! instructions rejects other data, and a few exact encodings that compilers
//! emit around functions reject other instruction sets. `docs/commands.md`
//! gives each rule in words.

use super::{Candidate, RawArchitecture};

/// The exact encodings around functions. One kind alone also occurs in data.
#[derive(Clone, Copy)]
enum Signal {
    Return = 1,
    /// Saving or restoring the return address.
    Link = 2,
    Call = 4,
    /// Moving the stack pointer.
    Stack = 8,
    /// Forming the address of a page or a literal.
    Address = 16,
}

#[derive(Default)]
struct Signals {
    kinds: u8,
    count: usize,
}

impl Signals {
    fn add(&mut self, signal: Signal) {
        self.kinds |= signal as u8;
        self.count += 1;
    }

    const fn has(&self, signal: Signal) -> bool {
        self.kinds & signal as u8 != 0
    }
}

fn candidate(architecture: RawArchitecture, fitting: usize, units: usize) -> Option<Candidate> {
    let confidence = u8::try_from(fitting * 100 / units.max(1)).unwrap_or(100);
    Some(Candidate {
        architecture,
        confidence,
    })
}

fn words(code: &[u8]) -> impl ExactSizeIterator<Item = u32> {
    code.as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word))
}

/// The halfword at `index`, counted in halfwords.
fn halfword(code: &[u8], index: usize) -> Option<u16> {
    code.as_chunks::<2>()
        .0
        .get(index)
        .map(|half| u16::from_le_bytes(*half))
}

/// Five in eight words carry the AL condition. At least two kinds of signals
/// occur, one for every 32 words.
pub(super) fn a32(code: &[u8]) -> Option<Candidate> {
    let words = words(code);
    let units = words.len();
    let mut always = 0;
    let mut signals = Signals::default();
    for word in words {
        always += usize::from(word >> 28 == 0xE);
        match word {
            // bx lr; mov pc,lr
            0xE12F_FF1E | 0xE1A0_F00E => signals.add(Signal::Return),
            // ldm sp!,{...,pc}
            _ if word & 0xFFFF_8000 == 0xE8BD_8000 => signals.add(Signal::Return),
            // stmdb sp!,{...,lr}; str lr,[sp,#-4]!
            _ if word & 0xFFFF_C000 == 0xE92D_4000 => signals.add(Signal::Link),
            0xE52D_E004 => signals.add(Signal::Link),
            // bl
            _ if word >> 24 == 0xEB => signals.add(Signal::Call),
            // sub sp,sp,#n; add sp,sp,#n
            _ if matches!(word & 0xFFFF_F000, 0xE24D_D000 | 0xE28D_D000) => {
                signals.add(Signal::Stack);
            }
            // ldr pc,[pc,#n], the usual exception vector
            _ if word & 0xFFFF_F000 == 0xE59F_F000 => signals.add(Signal::Address),
            _ => {}
        }
    }
    if always * 8 < units * 5 || signals.kinds.count_ones() < 2 || signals.count * 32 < units {
        return None;
    }
    candidate(RawArchitecture::A32, always, units)
}

/// Whether the high byte of a 16-bit Thumb instruction is one of the most
/// frequent in compiled code: moves, compares and additions of immediates and
/// registers, loads and stores, stack adjustment and branches.
const fn common_thumb(high: u8) -> bool {
    matches!(
        high,
        0x20..=0x23
            | 0x28
            | 0x2A
            | 0x2B
            | 0x30
            | 0x33
            | 0x34
            | 0x3B
            | 0x3C
            | 0x40
            | 0x42..=0x44
            | 0x46..=0x4B
            | 0x60
            | 0x61
            | 0x68..=0x69
            | 0x70
            | 0x78
            | 0xB0
            | 0xB1
            | 0xB9
            | 0xD0
            | 0xD1
            | 0xE0
            | 0xE7
    )
}

/// Three function entries and returns, with one of each, and two calls. Three
/// in eight instructions are common ones, or three in ten when an entry
/// directly follows a return.
pub(super) fn thumb(code: &[u8]) -> Option<Candidate> {
    const MIN_UNITS: usize = 32;
    /// Alignment and literals can separate a return and the next entry.
    const ADJACENT: usize = 4;

    let (mut index, mut units, mut common) = (0, 0_usize, 0_usize);
    let (mut entries, mut returns, mut calls) = (0, 0, 0);
    let mut last_return: Option<usize> = None;
    let mut adjacent = false;
    while let Some(first) = halfword(code, index) {
        let second = halfword(code, index + 1).unwrap_or_default();
        units += 1;
        let (entry, exit, length) = if first >> 11 >= 0x1D {
            if first & 0xF800 == 0xF000 && second & 0xD000 == 0xD000 {
                calls += 1;
                common += 1;
            }
            // push.w {...,lr}; str lr,[sp,#-n]!
            let entry = first == 0xE92D && second & 0x4000 != 0
                || first == 0xF84D && second & 0xFF00 == 0xED00;
            // pop.w {...,pc}; ldr pc,[sp],#n
            let exit = first == 0xE8BD && second & 0x8000 != 0
                || first == 0xF85D && second & 0xFF00 == 0xFB00;
            (entry, exit, 2)
        } else {
            let high = first.to_be_bytes()[0];
            common += usize::from(common_thumb(high));
            // push {...,lr}; pop {...,pc} or bx lr
            (high == 0xB5, high == 0xBD || first == 0x4770, 1)
        };
        if entry {
            entries += 1;
            adjacent |= last_return.is_some_and(|last| index - last <= ADJACENT);
        }
        if exit {
            returns += 1;
            last_return = Some(index + length - 1);
        }
        index += length;
    }
    let boundaries = entries >= 1 && returns >= 1 && entries + returns >= 3 && calls >= 2;
    let typical = common * 8 >= units * 3 || adjacent && common * 10 >= units * 3;
    if units < MIN_UNITS || !boundaries || !typical {
        return None;
    }
    candidate(RawArchitecture::Thumb, common, units)
}

/// Whether the top byte of a word is one of the most frequent in compiled
/// A64 code. They cover the immediate and register forms of moves, arithmetic
/// and logic, loads and stores, branches and basic floating point.
const fn common_aarch64(top: u8) -> bool {
    matches!(
        top,
        0x08 | 0x0A
            | 0x0B
            | 0x0E
            | 0x10..=0x14
            | 0x17
            | 0x1A
            | 0x1B
            | 0x1E
            | 0x28..=0x2A
            | 0x2E
            | 0x30
            | 0x32
            | 0x34..=0x39
            | 0x3D
            | 0x48
            | 0x4A
            | 0x4B
            | 0x4E
            | 0x51..=0x54
            | 0x6B
            | 0x6D
            | 0x6E
            | 0x71
            | 0x72
            | 0x78..=0x7A
            | 0x88
            | 0x8A
            | 0x8B
            | 0x90..=0x94
            | 0x97
            | 0x9A
            | 0x9B
            | 0xA8..=0xAA
            | 0xB0
            | 0xB2
            | 0xB4
            | 0xB5
            | 0xB8
            | 0xB9
            | 0xBD
            | 0xC8
            | 0xCA
            | 0xCB
            | 0xD0..=0xD3
            | 0xD5
            | 0xD6
            | 0xEB
            | 0xF0..=0xF2
            | 0xF8..=0xFA
            | 0xFD
    )
}

/// Three in four words begin with a common top byte. At least two kinds of
/// signals occur, with a return or a saved link register among them, three in
/// all and one for every 32 words.
pub(super) fn aarch64(code: &[u8]) -> Option<Candidate> {
    let words = words(code);
    let units = words.len();
    let mut common = 0;
    let mut signals = Signals::default();
    for word in words {
        common += usize::from(common_aarch64(word.to_be_bytes()[0]));
        match word {
            // ret; paciasp; autiasp; bti c
            0xD65F_03C0 | 0xD503_233F | 0xD503_23BF | 0xD503_245F => signals.add(Signal::Return),
            // stp and ldp of x29,x30 on the stack
            _ if matches!(
                word & 0xFFC0_7FFF,
                0xA980_7BFD | 0xA900_7BFD | 0xA940_7BFD | 0xA8C0_7BFD
            ) =>
            {
                signals.add(Signal::Link);
            }
            // sub sp,sp,#n; add sp,sp,#n
            _ if matches!(word & 0xFF80_03FF, 0xD100_03FF | 0x9100_03FF) => {
                signals.add(Signal::Stack);
            }
            // bl
            _ if word >> 26 == 0x25 => signals.add(Signal::Call),
            // adrp
            _ if word & 0x9F00_0000 == 0x9000_0000 => signals.add(Signal::Address),
            _ => {}
        }
    }
    let functions = signals.has(Signal::Return) || signals.has(Signal::Link);
    if common * 4 < units * 3
        || !functions
        || signals.kinds.count_ones() < 2
        || signals.count < 3
        || signals.count * 32 < units
    {
        return None;
    }
    candidate(RawArchitecture::Aarch64, common, units)
}

/// Whether a 32-bit RISC-V encoding has a major opcode of the base sets or
/// the A, F and D extensions.
const fn riscv_opcode(opcode: u32) -> bool {
    matches!(
        opcode,
        0x03 | 0x07
            | 0x0F
            | 0x13
            | 0x17
            | 0x1B
            | 0x23
            | 0x27
            | 0x2F
            | 0x33
            | 0x37
            | 0x3B
            | 0x43
            | 0x47
            | 0x4B
            | 0x4F
            | 0x53
            | 0x63
            | 0x67
            | 0x6F
            | 0x73
    )
}

/// The code falls into valid 16-bit and 32-bit units, at most one in twenty
/// excepted. Three kinds of signals occur, four in all and one for every 40
/// units. Doubleword forms against saves of a 32-bit return address choose
/// between RV64 and RV32.
pub(super) fn riscv(code: &[u8]) -> Option<Candidate> {
    const MIN_UNITS: usize = 16;

    let (mut index, mut units, mut invalid) = (0, 0_usize, 0_usize);
    let (mut wide, mut narrow) = (0, 0);
    let mut signals = Signals::default();
    while let Some(first) = halfword(code, index) {
        units += 1;
        index += 1;
        if first & 3 != 3 {
            match first {
                0 => invalid += 1,
                // c.ret
                0x8082 => signals.add(Signal::Return),
                // c.sdsp ra; c.ldsp ra
                _ if first & 0xE07F == 0xE006 || first & 0xEF83 == 0x6082 => {
                    signals.add(Signal::Link);
                    wide += 1;
                }
                // c.swsp ra; c.lwsp ra
                _ if first & 0xE07F == 0xC006 || first & 0xEF83 == 0x4082 => {
                    signals.add(Signal::Link);
                    narrow += 1;
                }
                // c.addi16sp; c.addi sp
                _ if first & 0xEF83 == 0x6101
                    || first & 0xEF83 == 0x0101 && first & 0x107C != 0 =>
                {
                    signals.add(Signal::Stack);
                }
                _ => {}
            }
            continue;
        }
        // Five one bits announce an encoding longer than 32 bits.
        let second = halfword(code, index).filter(|_| first & 0x1C != 0x1C);
        let Some(second) = second else {
            invalid += 1;
            continue;
        };
        index += 1;
        let word = u32::from(first) | u32::from(second) << 16;
        let (opcode, function) = (word & 0x7F, word >> 12 & 7);
        let (rd, rs1, rs2) = (word >> 7 & 31, word >> 15 & 31, word >> 20 & 31);
        if !riscv_opcode(opcode) {
            invalid += 1;
            continue;
        }
        match (opcode, function) {
            // The word forms of RV64 arithmetic; ld and lwu; sd
            (0x1B | 0x3B, _) | (0x03, 3 | 6) | (0x23, 3) => wide += 1,
            _ => {}
        }
        match (opcode, function) {
            _ if word == 0x0000_8067 => signals.add(Signal::Return),
            (0x6F, _) | (0x67, 0) if rd == 1 => signals.add(Signal::Call),
            // addi sp,sp,n
            _ if word & 0xF_FFFF == 0x1_0113 => signals.add(Signal::Stack),
            // sw and sd of ra on the stack
            (0x23, 2 | 3) if rs1 == 2 && rs2 == 1 => {
                signals.add(Signal::Link);
                narrow += usize::from(function == 2);
            }
            // lw and ld of ra from the stack
            (0x03, 2 | 3) if rs1 == 2 && rd == 1 => {
                signals.add(Signal::Link);
                narrow += usize::from(function == 2);
            }
            _ => {}
        }
    }
    if units < MIN_UNITS
        || invalid * 20 > units
        || signals.kinds.count_ones() < 3
        || signals.count < 4
        || signals.count * 40 < units
    {
        return None;
    }
    let architecture = if wide > narrow {
        RawArchitecture::RiscV64
    } else {
        RawArchitecture::RiscV32
    };
    candidate(architecture, units - invalid, units)
}
