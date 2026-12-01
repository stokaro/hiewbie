//! A32 and T32 CRC encodings from Arm DDI 0597.

use super::armv6_media::REGISTERS;

pub(super) fn decode(
    bytes: &[u8],
    thumb: bool,
    render_text: bool,
) -> Option<Result<String, &'static str>> {
    let word = u32::from_le_bytes(bytes.try_into().ok()?);
    let (castagnoli, size, fields) = if thumb {
        // CRC shares the register data-processing space with older Thumb-2
        // instructions. It must be recognized before the legacy backend.
        if word & 0xf0c0_ffe0 != 0xf080_fac0 {
            return None;
        }
        ((word >> 4) & 1, (word >> 20) & 3, [24, 0, 16])
    } else {
        if word & 0x0f90_0df0 != 0x0100_0040 || word >> 28 == 15 {
            return None;
        }
        if word >> 28 != 14 {
            return Some(Err("invalid ARM CRC condition"));
        }
        ((word >> 9) & 1, (word >> 21) & 3, [12, 16, 0])
    };

    let table = if castagnoli == 0 {
        ["crc32b", "crc32h", "crc32w"]
    } else {
        ["crc32cb", "crc32ch", "crc32cw"]
    };
    let Some(mnemonic) = table.get(size as usize) else {
        return Some(Err("invalid ARM CRC operand width"));
    };
    let [rd, rn, rm] = fields.map(|shift| (word >> shift) as usize & 15);
    if [rd, rn, rm].contains(&15) {
        return Some(Err("invalid ARM CRC register operands"));
    }
    let text = if render_text {
        let [rd, rn, rm] = [rd, rn, rm].map(|reg| REGISTERS[reg]);
        format!("{mnemonic} {rd}, {rn}, {rm}")
    } else {
        String::new()
    };
    Some(Ok(text))
}
