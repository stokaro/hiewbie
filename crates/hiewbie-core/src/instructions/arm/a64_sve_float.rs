//! SVE vector floating-point arithmetic, rounding, and conversions.

const ELEMENTS: [char; 4] = ['b', 'h', 's', 'd'];
const BFLOAT_ELEMENT: char = 'h';
const RESERVED: &str = "reserved AArch64 SVE floating-point encoding";

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    let size = ((word >> 22) & 3) as usize;
    let operation = ((word >> 16) & 31) as usize;
    let zd = word & 31;
    let zn = (word >> 5) & 31;
    let pg = (word >> 10) & 7;
    let element = ELEMENTS[size];
    let text = match word & 0xff20_e000 {
        0x6500_0000 => {
            let opcode = ((word >> 10) & 7) as usize;
            binary(size, opcode).map(|(name, element)| {
                let zm = (word >> 16) & 31;
                display(render, || {
                    format!("{name} z{zd}.{element}, z{zn}.{element}, z{zm}.{element}")
                })
            })
        }
        0x6500_8000 => match operation {
            0..16 => merging_binary(size, operation).map(|(name, element)| {
                display(render, || {
                    format!("{name} z{zd}.{element}, p{pg}/m, z{zd}.{element}, z{zn}.{element}")
                })
            }),
            16..24 if size != 0 && pg == 0 => Some(display(render, || {
                let coefficient = operation & 7;
                format!(
                    "ftmad z{zd}.{element}, z{zd}.{element}, z{zn}.{element}, #{coefficient:#x}"
                )
            })),
            24..32 if size != 0 && zn < 2 => {
                let (name, constants) = match operation & 7 {
                    0 => ("fadd", ["0.5", "1.0"]),
                    1 => ("fsub", ["0.5", "1.0"]),
                    2 => ("fmul", ["0.5", "2.0"]),
                    3 => ("fsubr", ["0.5", "1.0"]),
                    4 => ("fmaxnm", ["0.0", "1.0"]),
                    5 => ("fminnm", ["0.0", "1.0"]),
                    6 => ("fmax", ["0.0", "1.0"]),
                    _ => ("fmin", ["0.0", "1.0"]),
                };
                let constant = constants[zn as usize];
                Some(display(render, || {
                    format!("{name} z{zd}.{element}, p{pg}/m, z{zd}.{element}, #{constant}")
                }))
            }
            _ => None,
        },
        0x6500_a000 => predicated_unary(word, size, operation, false, render),
        _ if word & 0xff2e_e000 == 0x040c_a000 => (size != 0).then(|| {
            let name = if operation & 1 == 0 { "fabs" } else { "fneg" };
            let predication = if word & (1 << 20) != 0 { 'm' } else { 'z' };
            display(render, || {
                format!("{name} z{zd}.{element}, p{pg}/{predication}, z{zn}.{element}")
            })
        }),
        _ if word & 0xff3e_fc00 == 0x650e_3000 => (size != 0).then(|| {
            let name = if operation & 1 == 0 {
                "frecpe"
            } else {
                "frsqrte"
            };
            display(render, || {
                format!("{name} z{zd}.{element}, z{zn}.{element}")
            })
        }),
        _ if word & 0xff38_8000 == 0x6418_8000 => {
            // Zeroing forms pack the operation across bits [18:16] and [14:13].
            // Translate the selector to the equivalent merging operation group.
            let low = ((word >> 13) & 3) as usize;
            let merging_operation = match operation & 7 {
                0..=1 => (operation & 1) * 4 + low,
                2 => 8 + low,
                3 => 12 + low,
                4..=5 => 16 + (operation & 1) * 4 + low,
                _ => 24 + (operation & 1) * 4 + low,
            };
            predicated_unary(word, size, merging_operation, true, render)
        }
        _ => return None,
    };
    Some(text.ok_or(RESERVED))
}

fn binary(size: usize, operation: usize) -> Option<(&'static str, char)> {
    if size == 0 {
        return ["bfadd", "bfsub", "bfmul"]
            .get(operation)
            .map(|&name| (name, BFLOAT_ELEMENT));
    }
    let name = match operation {
        0 => "fadd",
        1 => "fsub",
        2 => "fmul",
        3 => "ftsmul",
        6 => "frecps",
        7 => "frsqrts",
        _ => return None,
    };
    Some((name, ELEMENTS[size]))
}

fn merging_binary(size: usize, operation: usize) -> Option<(&'static str, char)> {
    if size == 0 {
        let name = match operation {
            0 => "bfadd",
            1 => "bfsub",
            2 => "bfmul",
            4 => "bfmaxnm",
            5 => "bfminnm",
            6 => "bfmax",
            7 => "bfmin",
            9 => "bfscale",
            _ => return None,
        };
        return Some((name, BFLOAT_ELEMENT));
    }
    let name = [
        "fadd", "fsub", "fmul", "fsubr", "fmaxnm", "fminnm", "fmax", "fmin", "fabd", "fscale",
        "fmulx", "", "fdivr", "fdiv", "famax", "famin",
    ][operation];
    (!name.is_empty()).then_some((name, ELEMENTS[size]))
}

fn predicated_unary(
    word: u32,
    size: usize,
    operation: usize,
    zeroing: bool,
    render: bool,
) -> Option<String> {
    let element = ELEMENTS[size];
    let (name, destination, source) = match operation {
        0..8 if size != 0 && operation != 5 => {
            let name = [
                "frintn", "frintp", "frintm", "frintz", "frinta", "", "frintx", "frinti",
            ][operation];
            (name, element, element)
        }
        8..12 => match (size, operation) {
            (0, 10) => ("fcvtx", 's', 'd'),
            (2, 8) => ("fcvt", 'h', 's'),
            (2, 9) => ("fcvt", 's', 'h'),
            (2, 10) => ("bfcvt", 'h', 's'),
            (3, 8) => ("fcvt", 'h', 'd'),
            (3, 9) => ("fcvt", 'd', 'h'),
            (3, 10) => ("fcvt", 's', 'd'),
            (3, 11) => ("fcvt", 'd', 's'),
            _ => return None,
        },
        12 if size != 0 => ("frecpx", element, element),
        13 if size != 0 => ("fsqrt", element, element),
        16..24 if size == 0 => {
            let name = ["frint32z", "frint32x", "frint64z", "frint64x"]
                [((operation & 4) >> 1) | (operation & 1)];
            let element = if operation & 2 == 0 { 's' } else { 'd' };
            (name, element, element)
        }
        24..32 if size == 0 => {
            let width = if zeroing && operation < 28 {
                operation & 3
            } else if !zeroing && operation & 1 == 0 {
                (operation & 7) >> 1
            } else {
                return None;
            };
            if width == 0 {
                return None;
            }
            ("flogb", ELEMENTS[width], ELEMENTS[width])
        }
        16..32 => {
            let (integer, float) = integer_conversion_widths(size, (operation & 7) >> 1)?;
            match (operation >= 24, operation & 1) {
                (false, 0) => ("scvtf", float, integer),
                (false, _) => ("ucvtf", float, integer),
                (true, 0) => ("fcvtzs", integer, float),
                (true, _) => ("fcvtzu", integer, float),
            }
        }
        _ => return None,
    };
    let zd = word & 31;
    let zn = (word >> 5) & 31;
    let pg = (word >> 10) & 7;
    let predication = if zeroing { 'z' } else { 'm' };
    Some(display(render, || {
        format!("{name} z{zd}.{destination}, p{pg}/{predication}, z{zn}.{source}")
    }))
}

fn integer_conversion_widths(size: usize, selector: usize) -> Option<(char, char)> {
    match (size, selector) {
        (1, 1..=3) => Some((ELEMENTS[selector], 'h')),
        (2, 2) => Some(('s', 's')),
        (3, 0) => Some(('s', 'd')),
        (3, 2) => Some(('d', 's')),
        (3, 3) => Some(('d', 'd')),
        _ => None,
    }
}

fn display(render: bool, format: impl FnOnce() -> String) -> String {
    if render { format() } else { String::new() }
}
