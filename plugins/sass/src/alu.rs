//! Operand fields measured on sm_90 arithmetic and predicate instructions.
use super::{Instruction, Role, SLOT, register, registers, uniform};

const CONDITIONS: [&str; 8] = ["P0", "P1", "P2", "P3", "P4", "P5", "P6", "PT"];
const P_OUT: u32 = 7 << 17;
const P_IN: u32 = 7 << 23;
pub(super) const REUSE_LEFT: u32 = 1 << 26;

fn source(out: &mut Instruction, left: u8, control: u32) {
    registers(out, &[left]);
    if control & REUSE_LEFT != 0 {
        out.push(".reuse");
    }
}

// The arithmetic forms omit a discarded predicate. A comparison still
// spells out PT and an input carry is always an explicit operand.
fn optional_output(out: &mut Instruction, flags: u32) {
    if flags & P_OUT != P_OUT {
        out.register(output_predicate(flags));
    }
}

fn output_predicate(flags: u32) -> &'static str {
    CONDITIONS[((flags & P_OUT) >> 17) as usize]
}

fn input_predicate(flags: u32) -> &'static str {
    CONDITIONS[((flags & P_IN) >> 23) as usize]
}

fn float_source(out: &mut Instruction, number: u8, negative: bool, absolute: bool) {
    out.separate();
    if negative {
        out.push("-");
    }
    if absolute {
        out.push("|");
    }
    register(out, number, false);
    if absolute {
        out.push("|");
    }
}

pub(super) fn decode([a, b, c, control]: [u32; 4], predicate: &str, out: &mut Instruction) {
    let opcode = a & 0xfff;
    let (dst, left, right, extra) = ((a >> 16) as u8, (a >> 24) as u8, b as u8, c as u8);
    match (opcode, b, c) {
        (0x221, _, _) if b & 0x7fff_ff00 == 0 && c & !0x300 == 0 => {
            out.start(SLOT, "FADD");
            registers(out, &[dst]);
            float_source(out, left, c & 0x100 != 0, c & 0x200 != 0);
            float_source(out, right, b >> 31 != 0, false);
        }
        (0xc20, _, 0x0840_0000) if b < 64 => {
            out.start(SLOT, "FMUL");
            registers(out, &[dst, left]);
            uniform(out, right);
        }
        (0x23c, _, _)
            if b < 256
                && c & !255 == 0x1800
                && dst & 3 == 0
                && left & 3 == 0
                && right & 1 == 0
                && extra & 3 == 0 =>
        {
            out.start(SLOT, "HMMA.16816.F32");
            registers(out, &[dst, left, right, extra]);
        }
        (0x210, _, _) if b < 256 && c & !255 == 0x07ff_e000 => {
            out.start_with(SLOT, &[predicate, "IADD3"]);
            registers(out, &[dst]);
            source(out, left, control);
            registers(out, &[right, extra]);
        }
        (0x810, _, _) if b <= i32::MAX as u32 && c & !P_OUT == 0x07f1_e0ff => {
            out.start(SLOT, "IADD3");
            registers(out, &[dst]);
            optional_output(out, c);
            registers(out, &[left]);
            out.hex(b.into());
            registers(out, &[extra]);
        }
        (0xc10, _, _) if b < 64 => {
            let carry = c & !P_IN == 0x087f_e4ff;
            if !carry && c & !P_OUT != 0x0ff1_e0ff {
                return;
            }
            out.start_with(SLOT, &[predicate, if carry { "IADD3.X" } else { "IADD3" }]);
            registers(out, &[dst]);
            if !carry {
                optional_output(out, c);
            }
            source(out, left, control);
            uniform(out, right);
            registers(out, &[extra]);
            if carry {
                out.register(input_predicate(c));
                out.register("!PT");
            }
        }
        (0xc11, _, 0x0f80_10ff | 0x080f_14ff) if b < 64 => {
            let high = c == 0x080f_14ff;
            out.start(SLOT, if high { "LEA.HI.X" } else { "LEA" });
            registers(out, &[dst]);
            if !high {
                out.register("P0");
            }
            registers(out, &[left]);
            uniform(out, right);
            if high {
                registers(out, &[extra]);
            }
            out.hex(2);
            if high {
                out.register("P0");
            }
        }
        (0x848, _, 0x03fe_0000) if b <= i32::MAX as u32 => {
            out.start(SLOT, "VIMNMX.U32");
            registers(out, &[dst, left]);
            out.hex(b.into());
            out.register("PT");
        }
        (0xc23..=0xc25, _, _) if b < 64 => {
            let name = match (opcode, c & !255) {
                (0xc23, 0x0800_0000) => "FFMA",
                (0xc24, 0x0f8e_0200) => "IMAD",
                (0xc25, 0x0f8e_0000) if dst & 1 == 0 && extra == 255 => "IMAD.WIDE.U32",
                _ => return,
            };
            out.start(SLOT, name);
            registers(out, &[dst, left]);
            uniform(out, right);
            registers(out, &[extra]);
        }
        (0x825, 4 | 8, _) if c & !255 == 0x078e_0000 && dst & 1 == 0 && extra & 1 == 0 => {
            out.start(SLOT, "IMAD.WIDE.U32");
            registers(out, &[dst, left]);
            out.hex(b.into());
            registers(out, &[extra]);
        }
        (0x290, _, _) if b < 64 && dst < 64 && left < 64 && c & !63 == 0x0fff_e000 => {
            out.start_with(SLOT, &[predicate, "UIADD3"]);
            for number in [dst, left, right, extra] {
                uniform(out, number);
            }
        }
        (0x890, _, 0x0fff_e03f) if dst < 64 && left < 64 => {
            out.start(SLOT, "UIADD3");
            uniform(out, dst);
            uniform(out, left);
            out.separate();
            out.part(Role::Immediate, |out| {
                let signed = b as i32;
                if signed < 0 {
                    out.push("-");
                }
                out.push_hex(signed.unsigned_abs().into());
            });
            uniform(out, extra);
        }
        (0x812, _, _) if b <= i32::MAX as u32 && c & !P_OUT == 0x0780_c0ff => {
            out.start_with(SLOT, &[predicate, "LOP3.LUT"]);
            optional_output(out, c);
            registers(out, &[dst]);
            source(out, left, control);
            out.hex(b.into());
            registers(out, &[extra]);
            out.hex(0xc0);
            out.register("!PT");
        }
        (0x81c, 0, _) if a >> 16 == 0 && c & !0x1f00 == 0x03f0_e070 => {
            out.start(SLOT, "PLOP3.LUT");
            out.register("P0");
            for _ in 0..4 {
                out.register("PT");
            }
            out.hex(((c >> 5) & 0xf8).into());
            out.hex(0);
        }
        (0x819 | 0x824 | 0x827, _, _) => {
            let name = match (opcode, b, c) {
                (0x819, 1..=31, 0x6ff) => "SHF.L.U32",
                (0x824, 1, _) if c & !255 == 0x078e_0200 => "IMAD.IADD",
                (0x824, 2..=0x8000, 0x078e_00ff) if b.is_power_of_two() => "IMAD.SHL.U32",
                (0x827, 2..=0x8000, 0x078e_00ff) if b.is_power_of_two() => "IMAD.HI.U32",
                _ => return,
            };
            out.start_with(SLOT, &[predicate, name]);
            registers(out, &[dst]);
            source(out, left, control);
            out.hex(b.into());
            registers(out, &[extra]);
        }
        (0x836, 0xffff_fffc | 0xffff_fffe, 0) => {
            out.start(SLOT, "VIADD");
            registers(out, &[dst, left]);
            out.hex(b.into());
        }
        (0x224, 0xff, _) if left == 255 && c & !255 == 0x078e_0000 => {
            out.start(SLOT, "IMAD.MOV.U32");
            registers(out, &[dst, left, right, extra]);
        }
        (0x224, 0xff, _) if left == 255 && c & !(P_IN | 255) == 0x000e_0600 => {
            out.start(SLOT, "IMAD.X");
            registers(out, &[dst, left, right, extra]);
            out.register(input_predicate(c));
        }
        (0xe24, 4 | 6, 0x0f8e_00ff) if left == 255 => {
            out.start(SLOT, "IMAD.U32");
            registers(out, &[dst, left, extra]);
            uniform(out, right);
        }
        (0xc0c, _, 0x0bf0_1270 | 0x0bf0_6070) if dst == 0 && b < 64 => {
            let name = if c == 0x0bf0_1270 {
                "ISETP.LT.AND"
            } else {
                "ISETP.GE.U32.AND"
            };
            out.start(SLOT, name);
            out.register("P0");
            out.register("PT");
            registers(out, &[left]);
            uniform(out, right);
            out.register("PT");
        }
        (0x80c | 0x20c, _, _) if dst == 0 && b <= i32::MAX as u32 => {
            let name = match (opcode, c & !P_OUT) {
                (0x80c, 0x03f0_4270) => "ISETP.GT.AND",
                (0x80c, 0x03f0_6270) => "ISETP.GE.AND",
                (0x20c, 0x03f0_6070) if b < 256 => "ISETP.GE.U32.AND",
                (0x20c, 0x0070_4670) if c == 0x0070_4670 && b == 0xff => "ISETP.GT.OR",
                _ => return,
            };
            out.start(SLOT, name);
            out.register(output_predicate(c));
            out.register("PT");
            registers(out, &[left]);
            if opcode == 0x80c {
                out.hex(b.into());
            } else {
                registers(out, &[right]);
            }
            out.register(input_predicate(c));
        }
        _ => {}
    }
}
