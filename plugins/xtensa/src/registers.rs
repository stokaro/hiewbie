//! The names of the special registers of `RSR`, `WSR` and `XSR`, and of the user
//! registers of `RUR` and `WUR`.

use super::Feature;

/// How an instruction uses a special register.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Access {
    Read,
    Write,
    Exchange,
}

impl Access {
    pub const fn instruction(self) -> &'static str {
        match self {
            Self::Read => "rsr.",
            Self::Write => "wsr.",
            Self::Exchange => "xsr.",
        }
    }
}

/// The special register with a number, and what a chip needs to have it. `None`
/// for a number without a register, or one that the access cannot use.
pub fn special(number: u32, access: Access) -> Option<(&'static str, Option<Feature>)> {
    use Access::{Read, Write};
    use Feature::{Boolean, ConditionalStore, Loop, Lx6, Lx7, Mac16, Windowed};
    Some(match (number, access) {
        (0, _) => ("lbeg", Some(Loop)),
        (1, _) => ("lend", Some(Loop)),
        (2, _) => ("lcount", Some(Loop)),
        (3, _) => ("sar", None),
        (4, _) => ("br", Some(Boolean)),
        (5, _) => ("litbase", None),
        (12, _) => ("scompare1", Some(ConditionalStore)),
        (16, _) => ("acclo", Some(Mac16)),
        (17, _) => ("acchi", Some(Mac16)),
        (32, _) => ("m0", Some(Mac16)),
        (33, _) => ("m1", Some(Mac16)),
        (34, _) => ("m2", Some(Mac16)),
        (35, _) => ("m3", Some(Mac16)),
        (72, _) => ("windowbase", Some(Windowed)),
        (73, _) => ("windowstart", Some(Windowed)),
        (89, Write) => ("mmid", None),
        (95, _) => ("eraccess", Some(Lx7)),
        (96, _) => ("ibreakenable", None),
        (97, _) => ("memctl", Some(Lx6)),
        (99, _) => ("atomctl", Some(ConditionalStore)),
        (104, _) => ("ddr", None),
        (128, _) => ("ibreaka0", None),
        (129, _) => ("ibreaka1", Some(Lx6)),
        (144, _) => ("dbreaka0", None),
        (145, _) => ("dbreaka1", Some(Lx6)),
        (160, _) => ("dbreakc0", None),
        (161, _) => ("dbreakc1", Some(Lx6)),
        (176, Read | Write) => ("configid0", None),
        (177, _) => ("epc1", None),
        (178, _) => ("epc2", None),
        (179, _) => ("epc3", None),
        // The interrupt levels above 3.
        (180, _) => ("epc4", Some(Lx6)),
        (181, _) => ("epc5", Some(Lx6)),
        (182, _) => ("epc6", Some(Lx6)),
        (183, _) => ("epc7", Some(Lx6)),
        (192, _) => ("depc", None),
        (194, _) => ("eps2", None),
        (195, _) => ("eps3", None),
        (196, _) => ("eps4", Some(Lx6)),
        (197, _) => ("eps5", Some(Lx6)),
        (198, _) => ("eps6", Some(Lx6)),
        (199, _) => ("eps7", Some(Lx6)),
        (208, Read) => ("configid1", None),
        (209, _) => ("excsave1", None),
        (210, _) => ("excsave2", None),
        (211, _) => ("excsave3", None),
        (212, _) => ("excsave4", Some(Lx6)),
        (213, _) => ("excsave5", Some(Lx6)),
        (214, _) => ("excsave6", Some(Lx6)),
        (215, _) => ("excsave7", Some(Lx6)),
        (224, _) => ("cpenable", Some(Lx6)),
        // A read gives the pending interrupts, and a write sets some.
        (226, Read) => ("interrupt", None),
        (226, Write) => ("intset", None),
        (227, Write) => ("intclear", None),
        (228, _) => ("intenable", None),
        (230, _) => ("ps", None),
        (231, _) => ("vecbase", None),
        (232, _) => ("exccause", None),
        (233, _) => ("debugcause", None),
        (234, _) => ("ccount", None),
        (235, Read) => ("prid", None),
        (236, _) => ("icount", None),
        (237, _) => ("icountlevel", None),
        (238, _) => ("excvaddr", None),
        (240, _) => ("ccompare0", None),
        (241, _) => ("ccompare1", Some(Lx6)),
        (242, _) => ("ccompare2", Some(Lx6)),
        (244, _) => ("misc0", Some(Lx6)),
        (245, _) => ("misc1", Some(Lx6)),
        (246, _) => ("misc2", Some(Lx6)),
        (247, _) => ("misc3", Some(Lx6)),
        _ => return None,
    })
}

/// The user register with a number, and what a chip needs to have it. The
/// decoder handles the number 0 of the ESP32-S2 itself.
pub fn user(number: u32) -> Option<(&'static str, Feature)> {
    /// The state of the vector instructions.
    const VECTOR: [&str; 19] = [
        "accx_0",
        "accx_1",
        "qacc_h_0",
        "qacc_h_1",
        "qacc_h_2",
        "qacc_h_3",
        "qacc_h_4",
        "qacc_l_0",
        "qacc_l_1",
        "qacc_l_2",
        "qacc_l_3",
        "qacc_l_4",
        "gpio_out",
        "sar_byte",
        "fft_bit_width",
        "ua_state_0",
        "ua_state_1",
        "ua_state_2",
        "ua_state_3",
    ];
    Some(match number {
        0..=18 => (super::name(&VECTOR, number), Feature::Esp32S3),
        230 => ("expstate", Feature::Esp32),
        231 => ("threadptr", Feature::ThreadPointer),
        232 => ("fcr", Feature::Float),
        233 => ("fsr", Feature::Float),
        234 => ("f64r_lo", Feature::Esp32),
        235 => ("f64r_hi", Feature::Esp32),
        236 => ("f64s", Feature::Esp32),
        _ => return None,
    })
}
