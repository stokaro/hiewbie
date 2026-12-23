//! The 16-bit instructions of microMIPS up to Release 5.

use super::{Known, bits, names, signed, wrap};
use hiewbie_decoder_guest::{Instruction, Kind, Role};

/// Whether an instruction that starts with `half` has 16 bits.
pub fn is_short(half: u32) -> bool {
    matches!(half >> 10 & 7, 1..=3)
}

/// Whether the 16-bit instruction `half` has a delay slot.
pub fn delays(half: u32) -> bool {
    match half >> 10 {
        // jr, jalr and jalrs; jrc and jraddiusp have none.
        0x11 => matches!(bits(half, 5, 5), 0x0c | 0x0e | 0x0f),
        0x23 | 0x2b | 0x33 => true,
        _ => false,
    }
}

/// The general register behind a 3-bit field.
pub fn register(field: u32) -> u32 {
    if field < 2 { field + 16 } else { field }
}

/// The registers that `lwm` and `swm` transfer: `s0-s3,ra`.
pub fn saved(out: &mut Instruction, count: u32, link: bool) {
    const LAST: [&str; 9] = ["", "s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7"];
    if count > 0 {
        out.register("s0");
    }
    if count > 1 {
        out.push("-");
        let last = LAST[count.min(8) as usize];
        out.part(Role::Register, |text| text.push(last));
    }
    if count > 8 {
        out.register("s8");
    }
    if link {
        out.register("ra");
    }
}

struct Short<'a> {
    half: u32,
    address: u64,
    wide: bool,
    out: &'a mut Instruction,
}

pub fn decode(half: u32, address: u64, wide: bool, out: &mut Instruction) -> Known {
    Short {
        half,
        address,
        wide,
        out,
    }
    .decode()
}

impl Short<'_> {
    fn name(&mut self, name: &str) {
        self.out.start(2, name);
    }

    fn general(&mut self, number: u32) {
        self.out.register(names::general(number, self.wide));
    }

    /// The register of the 3-bit field at `low`.
    fn small(&mut self, low: u32) {
        self.general(register(bits(self.half, low, 3)));
    }

    fn transfer(&mut self, name: &str, register: u32, offset: i64, base: u32) -> Known {
        self.name(name);
        self.general(register);
        let base = names::general(base, self.wide);
        self.out.memory(offset, base);
        Some(())
    }

    fn branch(&mut self, kind: Kind, bits: u32) -> Known {
        let distance = signed(self.half, bits) << 1;
        let address = self.address.wrapping_add(2).wrapping_add_signed(distance);
        let address = wrap(address, self.wide);
        self.out.separate();
        self.out.part(Role::Address, |text| text.push_hex(address));
        self.out.target(kind, address | 1);
        Some(())
    }

    fn decode(&mut self) -> Known {
        let half = self.half;
        let high = register(bits(half, 7, 3));
        let base = register(bits(half, 4, 3));
        let offset = i64::from(bits(half, 0, 4));
        // A store has the zero register where a load has s0.
        let stored = if bits(half, 7, 3) == 0 { 0 } else { high };
        match half >> 10 {
            0x01 => {
                self.name(if half & 1 == 0 { "addu" } else { "subu" });
                self.small(7);
                self.small(1);
                self.small(4);
            }
            0x02 => {
                let offset = if offset == 15 { -1 } else { offset };
                return self.transfer("lbu", high, offset, base);
            }
            0x03 if half & 0x3ff == 0 => self.name("nop"),
            0x03 => {
                self.name("move");
                self.general(bits(half, 5, 5));
                self.general(bits(half, 0, 5));
            }
            0x09 => {
                self.name(if half & 1 == 0 { "sll" } else { "srl" });
                self.small(7);
                self.small(4);
                let amount = bits(half, 1, 3);
                self.out
                    .decimal(if amount == 0 { 8 } else { amount.into() });
            }
            0x0a => return self.transfer("lhu", high, offset << 1, base),
            0x0b => {
                const MASKS: [u16; 16] = [
                    128, 1, 2, 3, 4, 7, 8, 15, 16, 31, 32, 63, 64, 255, 32768, 65535,
                ];
                self.name("andi");
                self.small(7);
                self.small(4);
                self.out.hex(MASKS[bits(half, 0, 4) as usize].into());
            }
            0x11 => return self.pool_c(),
            0x12 => return self.transfer("lw", bits(half, 5, 5), slot(half), 29),
            0x13 if half & 1 == 0 => {
                self.name("addiu");
                self.general(bits(half, 5, 5));
                self.general(bits(half, 5, 5));
                self.out.decimal(signed(half >> 1, 4));
            }
            0x13 => {
                // The four values around zero mean larger ones.
                let value = match signed(half >> 1, 9) {
                    value @ 0..=1 => value + 256,
                    value @ -2..=-1 => value - 256,
                    value => value,
                };
                self.name("addiu");
                self.general(29);
                self.general(29);
                self.out.decimal(value << 2);
            }
            0x19 => return self.transfer("lw", high, signed(half, 7) << 2, 28),
            0x1a => return self.transfer("lw", high, offset << 2, base),
            0x1b if half & 1 == 0 => {
                const VALUES: [i64; 8] = [1, 4, 8, 12, 16, 20, 24, -1];
                self.name("addiu");
                self.small(7);
                self.small(4);
                self.out.decimal(VALUES[bits(half, 1, 3) as usize]);
            }
            0x1b => {
                self.name("addiu");
                self.small(7);
                self.general(29);
                self.out.decimal(i64::from(bits(half, 1, 6)) << 2);
            }
            0x21 if half & 1 == 0 => {
                const FIRST: [u32; 8] = [5, 5, 6, 4, 4, 4, 4, 4];
                const SECOND: [u32; 8] = [6, 7, 7, 21, 22, 5, 6, 7];
                const SOURCE: [u32; 8] = [0, 17, 2, 3, 16, 18, 19, 20];
                self.name("movep");
                self.general(FIRST[bits(half, 7, 3) as usize]);
                self.general(SECOND[bits(half, 7, 3) as usize]);
                self.general(SOURCE[bits(half, 1, 3) as usize]);
                self.general(SOURCE[bits(half, 4, 3) as usize]);
            }
            0x22 => return self.transfer("sb", stored, offset, base),
            0x2a => return self.transfer("sh", stored, offset << 1, base),
            0x3a => return self.transfer("sw", stored, offset << 2, base),
            0x23 | 0x2b => {
                self.name(if half >> 10 == 0x23 { "beqz" } else { "bnez" });
                self.small(7);
                return self.branch(Kind::Branch, 7);
            }
            0x32 => return self.transfer("sw", bits(half, 5, 5), slot(half), 29),
            0x33 => {
                self.name("b");
                return self.branch(Kind::Jump, 10);
            }
            0x3b => {
                self.name("li");
                self.small(7);
                let value = i64::from(bits(half, 0, 7));
                self.out.decimal(if value == 127 { -1 } else { value });
            }
            _ => return None,
        }
        Some(())
    }

    fn pool_c(&mut self) -> Known {
        let half = self.half;
        match bits(half, 6, 4) {
            0 => {
                self.name("not");
                self.small(3);
                self.small(0);
                return Some(());
            }
            at @ 1..=3 => {
                self.name(["xor", "and", "or"][at as usize - 1]);
                self.small(3);
                self.small(3);
                self.small(0);
                return Some(());
            }
            at @ 4..=5 => {
                self.name(if at == 4 { "lwm" } else { "swm" });
                saved(self.out, bits(half, 4, 2) + 1, true);
                let base = names::general(29, self.wide);
                self.out.memory(i64::from(bits(half, 0, 4)) << 2, base);
                return Some(());
            }
            _ => {}
        }
        let name = match bits(half, 5, 5) {
            0x0c => "jr",
            0x0d => "jrc",
            0x0e => "jalr",
            0x0f => "jalrs",
            0x10 => "mfhi",
            0x12 => "mflo",
            0x18 => {
                self.name("jraddiusp");
                self.out.decimal(i64::from(bits(half, 0, 5)) << 2);
                return Some(());
            }
            0x14 | 0x16 if bits(half, 4, 1) == 0 => {
                let code = bits(half, 0, 4);
                self.name(if bits(half, 5, 5) == 0x14 {
                    "break"
                } else {
                    "sdbbp"
                });
                if code != 0 {
                    self.out.hex(code.into());
                }
                return Some(());
            }
            _ => return None,
        };
        self.name(name);
        self.general(bits(half, 0, 5));
        Some(())
    }
}

/// The offset of a transfer relative to sp.
fn slot(half: u32) -> i64 {
    i64::from(bits(half, 0, 5)) << 2
}
