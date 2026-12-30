//! Explicit sm_90 instruction set. Only encodings measured on our own
//! generated kernels are supported. The manifest narrows ELF decoding to
//! matching images and executable sections. Raw input relies on the user.
#![cfg_attr(target_arch = "wasm32", no_std)]

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

#[cfg(target_arch = "wasm32")]
mod exports {
    hiewbie_decoder_guest::decoder_exports!(crate::decode);
}

const SLOT: usize = 16;
const PREDICATES: [&str; 16] = [
    "@P0 ", "@P1 ", "@P2 ", "@P3 ", "@P4 ", "@P5 ", "@P6 ", "", "@!P0 ", "@!P1 ", "@!P2 ", "@!P3 ",
    "@!P4 ", "@!P5 ", "@!P6 ", "@!PT ",
];

#[cfg(test)]
mod tests;

fn register(out: &mut Instruction, number: u8, uniform: bool) {
    out.part(Role::Register, |out| {
        if uniform {
            out.push("U");
        }
        out.push("R");
        let zero = if uniform { 63 } else { 255 };
        if number == zero {
            out.push("Z");
        } else {
            out.push_decimal(number.into());
        }
    });
}

fn registers(out: &mut Instruction, numbers: &[u8]) {
    for &number in numbers {
        out.separate();
        register(out, number, false);
    }
}

fn uniform(out: &mut Instruction, number: u8) {
    out.separate();
    register(out, number, true);
}

fn descriptor(out: &mut Instruction, uniform: u8, base: u8, offset: u32) {
    out.separate();
    out.push("desc[");
    register(out, uniform, true);
    out.push("][");
    register(out, base, false);
    out.push(".64");
    if offset != 0 {
        out.push("+");
        out.part(Role::Immediate, |out| out.push_hex(offset.into()));
    }
    out.push("]");
}

// In the measured direct branches two separated fields change together.
// The low part counts groups of four bytes. The high part is a signed
// multiple of 256 bytes. Require the observed sign extension and slot
// alignment. This does not resolve relocations or indirect transfers.
fn branch(
    code: &Code<'_>,
    out: &mut Instruction,
    predicate: &str,
    low: u8,
    high: u32,
    extension: u32,
) {
    let sign = if high >> 31 == 0 {
        0x0380_0000
    } else {
        0x0383_ffff
    };
    if low & 3 != 0 || high & 3 != 0 || extension != sign {
        return;
    }
    let displacement = i64::from(high as i32) * 256 + i64::from(low) * 4;
    let Some(next) = code.address.checked_add(SLOT as u64) else {
        return;
    };
    if let Some(target) = next.checked_add_signed(displacement) {
        out.start_with(SLOT, &[predicate, "BRA"]);
        let kind = if predicate.is_empty() {
            Kind::Jump
        } else {
            Kind::Branch
        };
        out.branch(kind, target);
    }
}

/// Read the slot itself. Neither captured text nor file positions select
/// the instruction. Unmeasured forms stay unknown and keep their slot.
pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let Some(raw) = code.bytes.first_chunk::<SLOT>() else {
        return out.truncated(code.bytes.len());
    };
    out.unknown(SLOT);
    if code.big_endian || !code.address.is_multiple_of(SLOT as u64) {
        return;
    }
    let [a, b, c, control] = core::array::from_fn(|i| {
        let start = 4 * i;
        u32::from_le_bytes([raw[start], raw[start + 1], raw[start + 2], raw[start + 3]])
    });
    let opcode = a & 0xfff;
    // The observed reuse flag on IADD3 does not change its operands.
    // Do not interpret scheduler bits as part of an operand.
    let allowed = if opcode == 0x210 {
        0x03ff_fe00
    } else {
        0x01ff_fe00
    };
    if control & !allowed != 0 {
        return;
    }
    let predicate = match (opcode, (a >> 12) & 15) {
        (_, 7) => "",
        (0x947 | 0x94d, p) => PREDICATES[p as usize],
        (0xb82 | 0x986, 8) => "@!P0 ",
        (0x290, 15) => "@!UPT ",
        _ => return,
    };
    let (dst, left, right, extra) = (raw[2], raw[3], raw[4], raw[8]);
    match (opcode, b, c) {
        (0x918, 0, 0) if a == 0x7918 => out.start(SLOT, "NOP"),
        (0x94d, 0, 0x0380_0000) if a >> 16 == 0 => out.start_with(SLOT, &[predicate, "EXIT"]),
        (0x947, _, _) if left == 0 => branch(code, out, predicate, dst, b, c),
        // The raw absolute operand can be a placeholder in a relocatable
        // object. It is not a file offset. Never offer it as a static jump.
        (0x943, _, _) if left == 0 && dst & 3 == 0 && b & 3 == 0 && c & !0xffff == 0x03c0_0000 => {
            let value = (u64::from(c & 0xffff) << 40) | (u64::from(b) << 8) | (u64::from(dst) << 2);
            out.start(SLOT, "CALL.ABS.NOINC");
            out.hex(value);
        }
        (0x950, 0, 0x03e0_0000) if dst == 0 && left < 254 && left & 1 == 0 => {
            out.start(SLOT, "RET.ABS.NODEC");
            registers(out, &[left]);
            out.push(" ");
            out.part(Role::Immediate, |out| out.push("0x0"));
        }
        (0x802, _, 0xf00) if left == 0 && b <= i32::MAX as u32 => {
            out.start(SLOT, "MOV");
            registers(out, &[dst]);
            out.hex(b.into());
        }
        (0x919, 0, 0x2100) if left == 0 && dst < 255 => {
            out.start(SLOT, "S2R");
            registers(out, &[dst]);
            out.register("SR_TID.X");
        }
        (0x9c3, 0, 0x2500) if left == 0 && dst < 63 => {
            out.start(SLOT, "S2UR");
            uniform(out, dst);
            out.register("SR_CTAID.X");
        }
        (0xb82 | 0xab9, _, 0x800 | 0xa00) if b <= 0x10000 && b & 0xff == 0 => {
            let uniform = opcode == 0xab9;
            let pair = dst & 1 == 0 && b & 0x100 == 0;
            let name = match (uniform, c) {
                (false, 0x800) if left == 255 && dst < 255 && predicate.is_empty() => "LDC",
                (false, 0xa00) if left == 255 && dst < 254 && pair => "LDC.64",
                (true, 0x800) if left == 0 && dst < 63 => "ULDC",
                (true, 0xa00) if left == 0 && dst < 62 && pair => "ULDC.64",
                _ => return,
            };
            out.start_with(SLOT, &[predicate, name]);
            out.separate();
            register(out, dst, uniform);
            out.separate();
            out.push("c[0x0][");
            if b == 0 && !uniform {
                register(out, left, false);
            } else {
                out.part(Role::Immediate, |out| out.push_hex((b >> 6).into()));
            }
            out.push("]");
        }
        (0x981, _, _)
            if left < 254
                && left & 1 == 0
                && right < 62
                && right & 1 == 0
                && b < 0x0080_0000
                && dst < 255 =>
        {
            let name = match c {
                0x0c1e_1900 => "LDG.E",
                0x0c1e_1b00 if dst & 1 == 0 => "LDG.E.64",
                0x0c1e_1d00 if dst & 3 == 0 => "LDG.E.128",
                0x0c1f_5900 => "LDG.E.STRONG.SYS",
                _ => return,
            };
            out.start(SLOT, name);
            registers(out, &[dst]);
            descriptor(out, right, left, b >> 8);
        }
        (0x986, _, _)
            if dst == 0
                && left < 254
                && left & 1 == 0
                && b < 0x0080_0000
                && extra < 62
                && extra & 1 == 0 =>
        {
            let name = match c & !255 {
                0x0c10_1900 => "STG.E",
                0x0c10_1d00 if right & 3 == 0 && predicate.is_empty() => "STG.E.128",
                _ => return,
            };
            out.start_with(SLOT, &[predicate, name]);
            descriptor(out, extra, left, b >> 8);
            registers(out, &[right]);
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
            out.start(SLOT, "IADD3");
            registers(out, &[dst, left, right, extra]);
        }
        (0xc10, _, 0x0ff1_e0ff | 0x087f_e4ff) if b < 64 => {
            let carry = c == 0x087f_e4ff;
            out.start(SLOT, if carry { "IADD3.X" } else { "IADD3" });
            registers(out, &[dst]);
            if !carry {
                out.register("P0");
            }
            registers(out, &[left]);
            uniform(out, right);
            registers(out, &[extra]);
            if carry {
                out.register("P0");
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
        (0x812, _, 0x0780_c0ff) if b <= i32::MAX as u32 => {
            out.start(SLOT, "LOP3.LUT");
            out.register("P0");
            registers(out, &[dst, left]);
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
        (0x824, 1, _) if c & !255 == 0x078e_0200 => {
            out.start(SLOT, "IMAD.IADD");
            registers(out, &[dst, left]);
            out.hex(1);
            registers(out, &[extra]);
        }
        (0x836, 0xffff_fffc | 0xffff_fffe, 0) => {
            out.start(SLOT, "VIADD");
            registers(out, &[dst, left]);
            out.hex(b.into());
        }
        (0x224, 0xff, 0x078e_00ff) if left == 255 => {
            out.start(SLOT, "IMAD.MOV.U32");
            registers(out, &[dst, left, right, extra]);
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
        (0x80c, 1 | 3, 0x03f2_4270 | 0x03f0_6270) if dst == 0 => {
            let (name, condition) = if c == 0x03f2_4270 {
                ("ISETP.GT.AND", "P1")
            } else {
                ("ISETP.GE.AND", "P0")
            };
            out.start(SLOT, name);
            out.register(condition);
            out.register("PT");
            registers(out, &[left]);
            out.hex(b.into());
            out.register("PT");
        }
        (0x20c, 0xff, 0x0070_4670) if dst == 0 => {
            out.start(SLOT, "ISETP.GT.OR");
            out.register("P0");
            out.register("PT");
            registers(out, &[left, right]);
            out.register("P0");
        }
        _ => {}
    }
}
