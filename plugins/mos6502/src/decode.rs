//! The profiles of the plugin. `mos6502-decoder` has the instructions.

use hiewbie_decoder_guest::{Code, Instruction};
use hiewbie_mos6502_decoder::Chip;

/// In the order of the `cpu=` lines of the manifest.
const PROFILES: [Chip; 5] = [
    Chip::Nmos,
    Chip::NmosUndocumented,
    Chip::Cmos,
    Chip::Rockwell,
    Chip::Wdc,
];

pub fn decode(code: &Code<'_>, out: &mut Instruction) {
    let chip = code
        .profile
        .and_then(|profile| PROFILES.get(profile))
        .copied()
        .unwrap_or_default();
    hiewbie_mos6502_decoder::decode(chip, code, out);
}
