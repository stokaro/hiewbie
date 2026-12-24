//! The width of an immediate operand of the 65C816.
//!
//! The flags M and X make the accumulator and the index registers 8 or 16 bits
//! wide, and the bytes of an instruction do not say which. REP and SEP set the
//! flags, so the decoder looks at the code in front of the row. It follows them
//! in a straight run: up to a jump or a return, because the instruction behind
//! that is reached from elsewhere. Without them the profile has the widths.
//!
//! A row depends on the bytes in front of it alone, and not on the rows that the
//! user has seen. An instruction can start at each of these bytes, so all
//! sequences of instructions compete for the row. One with instructions that
//! programs use a lot wins, because data and operands rarely look like that.

/// As many bytes as the `context=` line of the manifest. The module also has the
/// rows of the same call in front, and has to ignore what is further away.
const CONTEXT: usize = 512;

const PLP: u8 = 0x28;
const REP: u8 = 0xc2;
const SEP: u8 = 0xe2;
/// The bits of M and X in the operand of REP and SEP.
const M: u8 = 0x20;
const X: u8 = 0x10;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Flag {
    M,
    X,
}

/// The assumed width of an immediate operand.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Width {
    flag: Flag,
    /// 16 bits.
    pub wide: bool,
    /// REP or SEP said so, and not the profile.
    followed: bool,
}

impl Width {
    /// The comment of the row.
    pub const fn note(self) -> &'static str {
        match (self.flag, self.wide, self.followed) {
            (Flag::M, false, false) => "M8",
            (Flag::M, true, false) => "M16",
            (Flag::M, false, true) => "M8 by SEP",
            (Flag::M, true, true) => "M16 by REP",
            (Flag::X, false, false) => "X8",
            (Flag::X, true, false) => "X16",
            (Flag::X, false, true) => "X8 by SEP",
            (Flag::X, true, true) => "X16 by REP",
        }
    }
}

/// The width that `flag` gives an instruction behind `before`. The profiles are
/// in the order of the manifest: M8 X8, M8 X16, M16 X8 and M16 X16.
pub fn width(flag: Flag, before: &[u8], profile: Option<usize>) -> Width {
    let assumed = match profile {
        Some(1) => X,
        Some(2) => M,
        Some(3) => M | X,
        _ => 0,
    };
    let before = before
        .get(before.len().saturating_sub(CONTEXT)..)
        .unwrap_or_default();
    let known = follow(before, assumed);
    let bit = match flag {
        Flag::M => M,
        Flag::X => X,
    };
    Width {
        flag,
        wide: known.wide(assumed) & bit != 0,
        followed: known.set & bit != 0,
    }
}

/// What REP and SEP said about the flags, in the bits [`M`] and [`X`].
#[derive(Clone, Copy, Default)]
struct Known {
    /// The flags that they set.
    set: u8,
    /// Those of them that are 0, for 16 bits.
    clear: u8,
}

impl Known {
    /// The flags that select 16 bits, with the profile for the others.
    const fn wide(self, assumed: u8) -> u8 {
        self.clear | assumed & !self.set
    }

    /// What is known behind an instruction.
    const fn after(self, opcode: u8, operand: u8) -> Self {
        let bits = operand & (M | X);
        match opcode {
            REP => Self {
                set: self.set | bits,
                clear: self.clear | bits,
            },
            SEP => Self {
                set: self.set | bits,
                clear: self.clear & !bits,
            },
            // The flags come from the stack.
            PLP => Self { set: 0, clear: 0 },
            _ => self,
        }
    }
}

/// A sequence of instructions that ends in front of a byte.
#[derive(Clone, Copy, Default)]
struct Run {
    /// How much it looks like code, up to [`CERTAIN`].
    score: i8,
    known: Known,
}

const CERTAIN: i8 = 8;

/// What the best run in front of the next instruction knows.
fn follow(before: &[u8], assumed: u8) -> Known {
    if !before.iter().any(|byte| matches!(*byte, REP | SEP)) {
        return Known::default();
    }
    // The best run up to each byte. A new one can start everywhere.
    let mut runs = [Run::default(); CONTEXT + 1];
    for (at, &opcode) in before.iter().enumerate() {
        let entry = OPCODES
            .get(usize::from(opcode))
            .copied()
            .unwrap_or(Opcode::OTHER);
        if entry.ends {
            continue;
        }
        let Some(&run) = runs.get(at) else {
            break;
        };
        let operand = before.get(at + 1).copied().unwrap_or_default();
        let score = match opcode {
            REP | SEP => evidence(operand),
            _ => entry.score,
        };
        let score = (run.score + score).min(CERTAIN);
        let wide = run.known.wide(assumed) & entry.sized != 0;
        if let Some(there) = runs.get_mut(at + usize::from(entry.length) + usize::from(wide))
            && score > there.score
        {
            *there = Run {
                score,
                known: run.known.after(opcode, operand),
            };
        }
    }
    runs.get(before.len()).copied().unwrap_or_default().known
}

/// How much REP and SEP with an operand look like code.
const fn evidence(operand: u8) -> i8 {
    match operand {
        // Hardly anything else has these two bytes.
        0x10 | 0x20 | 0x30 => CERTAIN,
        // The carry, D or I too. Hardly any code sets N, V or Z like this.
        _ if operand & (M | X) != 0 && operand & 0xc2 == 0 => 1,
        _ => -1,
    }
}

/// What the search needs to know about an opcode. Most of the work of a call is
/// there, so this is a table and not the decoder.
#[derive(Clone, Copy)]
struct Opcode {
    /// Bytes of the instruction, without the second byte of a wide immediate.
    length: u8,
    /// The bit of the flag that gives the immediate operand its second byte.
    sized: u8,
    /// The next instruction is another one than the one behind it.
    ends: bool,
    /// 1 for an instruction that programs use a lot, and -1 for another one.
    score: i8,
}

impl Opcode {
    const OTHER: Self = Self {
        length: 2,
        sized: 0,
        ends: false,
        score: -1,
    };
}

/// The lengths of the 256 instructions, with `M` and `X` for an immediate
/// operand of 8 or 16 bits.
const LENGTHS: [&[u8; 16]; 16] = [
    b"222222221M113334",
    b"2222222213113334",
    b"324222221M113334",
    b"2222222213113334",
    b"122232221M113334",
    b"2222322213114334",
    b"123222221M113334",
    b"2222222213113334",
    b"223222221M113334",
    b"2222222213113334",
    b"X2X222221M113334",
    b"2222222213113334",
    b"X22222221M113334",
    b"2222222213113334",
    b"X22222221M113334",
    b"2222322213113334",
];

/// `|` ends a run: RTI, RTS, RTL, STP and the unconditional jumps. `+` is
/// frequent in code for the SNES. The README says how the choice was checked.
const USE: [&[u8; 16]; 16] = [
    b"--------++++----",
    b"+-------+-+-----",
    b"+-+-+---++-++---",
    b"+-------+-+-----",
    b"|-------+-++|---",
    b"----------+-|---",
    b"|---++--++-||---",
    b"----------++|---",
    b"|-|-+++-++++++++",
    b"+-------+++-++-+",
    b"+-+-+++-++++-+++",
    b"+------+++---+-+",
    b"+-----+-+++--++-",
    b"+---------+||---",
    b"+----++-+++++-+-",
    b"+---------+-----",
];

const OPCODES: [Opcode; 256] = {
    let mut table = [Opcode::OTHER; 256];
    let mut opcode = 0;
    while opcode < table.len() {
        let (row, column) = (opcode >> 4, opcode & 15);
        match LENGTHS[row][column] {
            b'M' => table[opcode].sized = M,
            b'X' => table[opcode].sized = X,
            digit => table[opcode].length = digit - b'0',
        }
        match USE[row][column] {
            b'|' => table[opcode].ends = true,
            b'+' => table[opcode].score = 1,
            _ => {}
        }
        opcode += 1;
    }
    table
};

#[cfg(test)]
mod tests {
    use hiewbie_decoder_guest::{Code, Instruction, Status};

    use super::super::w65816;
    use super::*;

    #[test]
    fn the_search_has_the_lengths_of_the_decoder() {
        for opcode in 0..=u8::MAX {
            for profile in 0..4 {
                let code = Code {
                    bytes: &[opcode, 1, 2, 3],
                    before: &[],
                    previous: None,
                    address: 0,
                    profile: Some(profile),
                    big_endian: false,
                };
                let mut row = Instruction::new();
                w65816(&code, &mut row);
                assert_eq!(row.status(), Status::Ok);
                let entry = OPCODES[usize::from(opcode)];
                let assumed = [0, X, M, M | X][profile];
                let wide = usize::from(assumed & entry.sized != 0);
                let length = usize::from(entry.length) + wide;
                assert_eq!(row.length(), length, "{opcode:02x} {profile}");
            }
        }
    }

    #[test]
    fn a_run_ends_where_the_next_instruction_is_another_one() {
        let ends = |opcode: &u8| OPCODES[usize::from(*opcode)].ends;
        let expected = [
            0x40, 0x4c, 0x5c, 0x60, 0x6b, 0x6c, 0x7c, 0x80, 0x82, 0xdb, 0xdc,
        ];
        assert!((0..=u8::MAX).filter(ends).eq(expected));
    }

    #[test]
    fn data_in_front_of_a_routine_does_not_hide_its_flags() {
        // LDA $C23F would take the first byte of the routine.
        let image = [
            0x60, 0x12, 0xff, 0x7f, 0x00, 0x3f, 0xad, 0x3f, // the table
            0xc2, 0x30, 0x48, 0xda, // REP #$30, PHA, PHX
        ];
        let width = width(Flag::M, &image, None);
        assert_eq!(width.note(), "M16 by REP");
        // And its own bytes are not flags.
        assert_eq!(super::width(Flag::X, &image[..8], None).note(), "X8");
    }
}
