//! SVE2 integer width changes, accumulation, and immediate shifts.

const ELEMENTS: [char; 4] = ['b', 'h', 's', 'd'];

pub(super) fn decode(word: u32) -> Option<String> {
    match word >> 24 {
        0x44 => vector(word),
        0x45 => vector(word).or_else(|| immediate_shift(word)),
        _ => None,
    }
}

enum Widths {
    Long,
    WideLeft,
    Narrow,
    Equal,
    Carry,
}

fn vector(word: u32) -> Option<String> {
    use Widths::{Carry, Equal, Long, Narrow, WideLeft};

    let size = ((word >> 22) & 3) as usize;
    let (mnemonic, widths) = match word & 0xff20_fc00 {
        0x4500_0000 => ("saddlb", Long),
        0x4500_0400 => ("saddlt", Long),
        0x4500_0800 => ("uaddlb", Long),
        0x4500_0c00 => ("uaddlt", Long),
        0x4500_1000 => ("ssublb", Long),
        0x4500_1400 => ("ssublt", Long),
        0x4500_1800 => ("usublb", Long),
        0x4500_1c00 => ("usublt", Long),
        0x4500_3000 => ("sabdlb", Long),
        0x4500_3400 => ("sabdlt", Long),
        0x4500_3800 => ("uabdlb", Long),
        0x4500_3c00 => ("uabdlt", Long),
        0x4500_4000 => ("saddwb", WideLeft),
        0x4500_4400 => ("saddwt", WideLeft),
        0x4500_4800 => ("uaddwb", WideLeft),
        0x4500_4c00 => ("uaddwt", WideLeft),
        0x4500_5000 => ("ssubwb", WideLeft),
        0x4500_5400 => ("ssubwt", WideLeft),
        0x4500_5800 => ("usubwb", WideLeft),
        0x4500_5c00 => ("usubwt", WideLeft),
        0x4500_6000 => ("sqdmullb", Long),
        0x4500_6400 => ("sqdmullt", Long),
        0x4500_7000 => ("smullb", Long),
        0x4500_7400 => ("smullt", Long),
        0x4500_7800 => ("umullb", Long),
        0x4500_7c00 => ("umullt", Long),
        0x4500_8000 => ("saddlbt", Long),
        0x4500_8800 => ("ssublbt", Long),
        0x4500_8c00 => ("ssubltb", Long),
        0x4500_c000 => ("sabalb", Long),
        0x4500_c400 => ("sabalt", Long),
        0x4500_c800 => ("uabalb", Long),
        0x4500_cc00 => ("uabalt", Long),
        0x4500_d000 => (if size & 2 == 0 { "adclb" } else { "sbclb" }, Carry),
        0x4500_d400 => (if size & 2 == 0 { "adclt" } else { "sbclt" }, Carry),
        0x4500_f800 => ("saba", Equal),
        0x4500_fc00 => ("uaba", Equal),
        0x4400_4000 => ("smlalb", Long),
        0x4400_4400 => ("smlalt", Long),
        0x4400_4800 => ("umlalb", Long),
        0x4400_4c00 => ("umlalt", Long),
        0x4400_5000 => ("smlslb", Long),
        0x4400_5400 => ("smlslt", Long),
        0x4400_5800 => ("umlslb", Long),
        0x4400_5c00 => ("umlslt", Long),
        0x4400_6000 => ("sqdmlalb", Long),
        0x4400_6400 => ("sqdmlalt", Long),
        0x4400_6800 => ("sqdmlslb", Long),
        0x4400_6c00 => ("sqdmlslt", Long),
        0x4400_0800 => ("sqdmlalbt", Long),
        0x4400_0c00 => ("sqdmlslbt", Long),
        0x4520_6000 => ("addhnb", Narrow),
        0x4520_6400 => ("addhnt", Narrow),
        0x4520_6800 => ("raddhnb", Narrow),
        0x4520_6c00 => ("raddhnt", Narrow),
        0x4520_7000 => ("subhnb", Narrow),
        0x4520_7400 => ("subhnt", Narrow),
        0x4520_7800 => ("rsubhnb", Narrow),
        0x4520_7c00 => ("rsubhnt", Narrow),
        _ => return None,
    };
    let (dst_size, lhs_size, rhs_size) = match widths {
        Long => {
            let narrow = size.checked_sub(1)?;
            (size, narrow, narrow)
        }
        WideLeft => (size, size, size.checked_sub(1)?),
        Narrow => (size.checked_sub(1)?, size, size),
        Equal => (size, size, size),
        Carry => {
            // The high bit selects subtract or add. The other bit selects S or D.
            let element = 2 + (size & 1);
            (element, element, element)
        }
    };
    let destination = word & 31;
    let first = (word >> 5) & 31;
    let second = (word >> 16) & 31;
    Some(format!(
        "{mnemonic} z{destination}.{}, z{first}.{}, z{second}.{}",
        ELEMENTS[dst_size], ELEMENTS[lhs_size], ELEMENTS[rhs_size]
    ))
}

fn immediate_shift(word: u32) -> Option<String> {
    let encoded = ((word >> 17) & 0x60) | ((word >> 16) & 31);
    if encoded < 8 {
        return None;
    }
    let highest_bit = encoded.ilog2();
    let size = (highest_bit - 3) as usize;
    let width = 1 << highest_bit;
    let left = encoded - width;
    let right = 2 * width - encoded;
    let opcode = word & 0xff20_fc00;
    let (mnemonic, dest_size, source_size, shift) = match opcode {
        0x4500_a000..=0x4500_ac00 if size < 3 => {
            let names = ["sshllb", "sshllt", "ushllb", "ushllt"];
            let selector = ((word >> 10) & 3) as usize;
            (names[selector], size + 1, size, left)
        }
        0x4520_0000..=0x4520_3c00 if size < 3 => {
            let names = [
                "sqshrunb",
                "sqshrunt",
                "sqrshrunb",
                "sqrshrunt",
                "shrnb",
                "shrnt",
                "rshrnb",
                "rshrnt",
                "sqshrnb",
                "sqshrnt",
                "sqrshrnb",
                "sqrshrnt",
                "uqshrnb",
                "uqshrnt",
                "uqrshrnb",
                "uqrshrnt",
            ];
            let selector = ((word >> 10) & 15) as usize;
            (names[selector], size, size + 1, right)
        }
        0x4500_e000 => ("ssra", size, size, right),
        0x4500_e400 => ("usra", size, size, right),
        0x4500_e800 => ("srsra", size, size, right),
        0x4500_ec00 => ("ursra", size, size, right),
        0x4500_f000 => ("sri", size, size, right),
        0x4500_f400 => ("sli", size, size, left),
        _ => return None,
    };
    let destination = word & 31;
    let source = (word >> 5) & 31;
    Some(format!(
        "{mnemonic} z{destination}.{}, z{source}.{}, #{shift}",
        ELEMENTS[dest_size], ELEMENTS[source_size]
    ))
}
