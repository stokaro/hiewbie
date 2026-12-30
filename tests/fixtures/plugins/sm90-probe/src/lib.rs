//! Test guest for the sm_90 study. Only observations on our generated
//! kernels. The test driver owns image identity and section qualification.
//! There is intentionally no machine probe or registration.
#![no_std]

use hiewbie_decoder_guest::{Code, Instruction, Kind, Role};

#[cfg(target_arch = "wasm32")]
mod exports {
    hiewbie_decoder_guest::decoder_exports!(crate::decode);
}

const SLOT: usize = 16;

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
        out.branch(Kind::Branch, target);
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
    // This experiment leaves reuse annotations and unfamiliar control
    // bits unresolved. It never interprets the schedule as operands.
    if control & !0x01ff_fe00 != 0 {
        return;
    }
    let opcode = a & 0xfff;
    let predicate = match (a >> 12) & 15 {
        0 if opcode == 0x947 => "@P0 ",
        1 if opcode == 0x947 => "@P1 ",
        7 => "",
        8 if matches!(opcode, 0x947 | 0xb82 | 0x986) => "@!P0 ",
        9 if opcode == 0x947 => "@!P1 ",
        _ => return,
    };
    let (dst, left, right, extra) = (raw[2], raw[3], raw[4], raw[8]);
    match (opcode, b, c) {
        (0x918, 0, 0) if a == 0x7918 => out.start(SLOT, "NOP"),
        (0x94d, 0, 0x0380_0000) if a == 0x794d => out.start(SLOT, "EXIT"),
        (0x947, _, _) if left == 0 => branch(code, out, predicate, dst, b, c),
        (0x919, 0, 0x2100) if left == 0 && dst < 255 => {
            out.start(SLOT, "S2R");
            registers(out, &[dst]);
            out.register("SR_TID.X");
        }
        (0xb82 | 0xab9, 0xa00 | 0x8200 | 0x8400 | 0x8600, 0x800 | 0xa00) => {
            let uniform = opcode == 0xab9;
            let name = match (uniform, c, b) {
                (false, 0x800, 0xa00 | 0x8600)
                    if left == 255 && dst < 255 && predicate.is_empty() =>
                {
                    "LDC"
                }
                (false, 0xa00, 0x8400) if left == 255 && dst < 254 && dst & 1 == 0 => "LDC.64",
                (true, 0x800, 0x8600) if left == 0 && dst < 63 => "ULDC",
                (true, 0xa00, 0x8200) if left == 0 && dst < 62 && dst & 1 == 0 => "ULDC.64",
                _ => return,
            };
            out.start_with(SLOT, &[predicate, name]);
            out.separate();
            register(out, dst, uniform);
            out.separate();
            out.push("c[0x0][");
            out.part(Role::Immediate, |out| out.push_hex((b >> 6).into()));
            out.push("]");
        }
        (0x981, _, _)
            if matches!(left, 2 | 4) && matches!(right, 4 | 6) && b < 0x0080_0000 && dst < 255 =>
        {
            let name = match c {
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
            if dst == 0 && matches!(left, 2 | 4) && b < 0x0080_0000 && matches!(extra, 4 | 6) =>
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
            out.separate();
            register(out, right, true);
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
