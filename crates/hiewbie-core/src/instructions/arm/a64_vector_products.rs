//! Vector forms of widening multiplies and dot products, and FSCALE, that are
//! absent from the bundled decoder. The forms with an element are in
//! [`super::a64_advsimd`].

pub(super) fn decode(word: u32, render: bool) -> Option<String> {
    let q = word & (1 << 30) != 0;
    let half = |bottom, top| if q { top } else { bottom };
    let singles = half("2s", "4s");
    let halves = half("4h", "8h");
    let bytes = half("8b", "16b");
    let (mnemonic, destination, source) = match word & 0xbfe0_fc00 {
        0x0e20_ec00 => ("fmlal", singles, half("2h", "4h")),
        0x0ea0_ec00 => ("fmlsl", singles, half("2h", "4h")),
        0x2e20_cc00 => ("fmlal2", singles, half("2h", "4h")),
        0x2ea0_cc00 => ("fmlsl2", singles, half("2h", "4h")),
        0x0e80_9c00 => ("usdot", singles, bytes),
        0x2e40_fc00 => ("bfdot", singles, halves),
        0x2ec0_fc00 => (half("bfmlalb", "bfmlalt"), "4s", "8h"),
        0x0e00_fc00 => ("fdot", singles, bytes),
        0x0e40_fc00 => ("fdot", halves, bytes),
        0x0ec0_fc00 => (half("fmlalb", "fmlalt"), "8h", "16b"),
        0x0e00_c400 => (half("fmlallbb", "fmlalltb"), "4s", "16b"),
        0x0e40_c400 => (half("fmlallbt", "fmlalltt"), "4s", "16b"),
        0x2ec0_3c00 => ("fscale", halves, halves),
        0x2ea0_fc00 => ("fscale", singles, singles),
        0x2ee0_fc00 if q => ("fscale", "2d", "2d"),
        _ => return None,
    };
    Some(if render {
        let [destination_register, first, second] =
            [word & 31, (word >> 5) & 31, (word >> 16) & 31];
        format!(
            "{mnemonic} v{destination_register}.{destination}, v{first}.{source}, v{second}.{source}"
        )
    } else {
        String::new()
    })
}
