//! The names of the special function registers and of their bits, as the Intel
//! MCS-51 manual gives them. `CPRL2` and `CT2` are its `CP/RL2` and `C/T2`: in an
//! operand, `/` is the complement of a bit.

/// The processor whose registers have names.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Chip {
    I8051,
    /// The 8051 with Timer 2.
    I8052,
}

impl Chip {
    /// The chip of a `cpu=` line of the manifest, or the first one.
    pub const fn of(profile: Option<usize>) -> Self {
        match profile {
            Some(1) => Self::I8052,
            _ => Self::I8051,
        }
    }
}

/// The register at a direct address from 80h on.
pub fn register(chip: Chip, address: u8) -> Option<&'static str> {
    Some(match (address, chip) {
        (0x80, _) => "P0",
        (0x81, _) => "SP",
        (0x82, _) => "DPL",
        (0x83, _) => "DPH",
        (0x87, _) => "PCON",
        (0x88, _) => "TCON",
        (0x89, _) => "TMOD",
        (0x8a, _) => "TL0",
        (0x8b, _) => "TL1",
        (0x8c, _) => "TH0",
        (0x8d, _) => "TH1",
        (0x90, _) => "P1",
        (0x98, _) => "SCON",
        (0x99, _) => "SBUF",
        (0xa0, _) => "P2",
        (0xa8, _) => "IE",
        (0xb0, _) => "P3",
        (0xb8, _) => "IP",
        (0xc8, Chip::I8052) => "T2CON",
        (0xca, Chip::I8052) => "RCAP2L",
        (0xcb, Chip::I8052) => "RCAP2H",
        (0xcc, Chip::I8052) => "TL2",
        (0xcd, Chip::I8052) => "TH2",
        (0xd0, _) => "PSW",
        (0xe0, _) => "ACC",
        (0xf0, _) => "B",
        _ => return None,
    })
}

const TCON: [&str; 8] = ["IT0", "IE0", "IT1", "IE1", "TR0", "TF0", "TR1", "TF1"];
const SCON: [&str; 8] = ["RI", "TI", "RB8", "TB8", "REN", "SM2", "SM1", "SM0"];
/// An empty name is a bit that only its register and number name.
const IE: [&str; 8] = ["EX0", "ET0", "EX1", "ET1", "ES", "", "", "EA"];
const IP: [&str; 8] = ["PX0", "PT0", "PX1", "PT1", "PS", "", "", ""];
const PSW: [&str; 8] = ["P", "", "OV", "RS0", "RS1", "F0", "AC", "CY"];
const T2CON: [&str; 8] = [
    "CPRL2", "CT2", "TR2", "EXEN2", "TCLK", "RCLK", "EXF2", "TF2",
];

/// The own name of a bit from bit address 80h on. The other bits have the name
/// of their register and their number.
pub fn bit(chip: Chip, address: u8) -> Option<&'static str> {
    // The sixth bits of IE and IP belong to Timer 2.
    match (address, chip) {
        (0xad, Chip::I8052) => return Some("ET2"),
        (0xbd, Chip::I8052) => return Some("PT2"),
        _ => {}
    }
    let names = match (address & 0xf8, chip) {
        (0x88, _) => &TCON,
        (0x98, _) => &SCON,
        (0xa8, _) => &IE,
        (0xb8, _) => &IP,
        (0xc8, Chip::I8052) => &T2CON,
        (0xd0, _) => &PSW,
        _ => return None,
    };
    names
        .get(usize::from(address & 7))
        .copied()
        .filter(|name| !name.is_empty())
}
