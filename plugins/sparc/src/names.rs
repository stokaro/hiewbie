//! The names of registers, conditions and other operands.

pub const GENERAL: [&str; 32] = [
    "%g0", "%g1", "%g2", "%g3", "%g4", "%g5", "%g6", "%g7", "%o0", "%o1", "%o2", "%o3", "%o4",
    "%o5", "%sp", "%o7", "%l0", "%l1", "%l2", "%l3", "%l4", "%l5", "%l6", "%l7", "%i0", "%i1",
    "%i2", "%i3", "%i4", "%i5", "%fp", "%i7",
];

/// The conditions of the integer, floating-point and coprocessor branches.
pub const INTEGER: [&str; 16] = [
    "n", "e", "le", "l", "leu", "cs", "neg", "vs", "", "ne", "g", "ge", "gu", "cc", "pos", "vc",
];
pub const FLOAT: [&str; 16] = [
    "n", "ne", "lg", "ul", "l", "ug", "g", "u", "", "e", "ue", "ge", "uge", "le", "ule", "o",
];
pub const COPROCESSOR: [&str; 16] = [
    "n", "123", "12", "13", "1", "23", "2", "3", "", "0", "03", "02", "023", "01", "013", "012",
];
/// The comparisons of a register with zero.
pub const REGISTER: [&str; 8] = ["", "z", "lez", "lz", "", "nz", "gz", "gez"];

/// The condition codes: `cc2`, `cc1` and `cc0`.
pub const CODES: [&str; 8] = ["%fcc0", "%fcc1", "%fcc2", "%fcc3", "%icc", "", "%xcc", ""];

/// The privileged registers of V9.
pub const PRIVILEGED: [&str; 32] = [
    "%tpc",
    "%tnpc",
    "%tstate",
    "%tt",
    "%tick",
    "%tba",
    "%pstate",
    "%tl",
    "%pil",
    "%cwp",
    "%cansave",
    "%canrestore",
    "%cleanwin",
    "%otherwin",
    "%wstate",
    "%fq",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "%ver",
];
/// The ancillary state registers of V9.
pub const STATE: [&str; 7] = ["%y", "", "%ccr", "%asi", "%tick", "%pc", "%fprs"];

/// The functions of `prefetch`.
pub const PREFETCH: [&str; 5] = ["#n_reads", "#one_read", "#n_writes", "#one_write", "#page"];

/// The bits of `membar`, the highest first.
pub const BARRIERS: [&str; 7] = [
    "#Sync",
    "#MemIssue",
    "#Lookaside",
    "#StoreStore",
    "#LoadStore",
    "#StoreLoad",
    "#LoadLoad",
];

/// The address spaces of V9 with a name.
pub const SPACES: [(u32, &str); 14] = [
    (0x04, "#ASI_N"),
    (0x0c, "#ASI_N_L"),
    (0x10, "#ASI_AIUP"),
    (0x11, "#ASI_AIUS"),
    (0x18, "#ASI_AIUP_L"),
    (0x19, "#ASI_AIUS_L"),
    (0x80, "#ASI_P"),
    (0x81, "#ASI_S"),
    (0x82, "#ASI_PNF"),
    (0x83, "#ASI_SNF"),
    (0x88, "#ASI_P_L"),
    (0x89, "#ASI_S_L"),
    (0x8a, "#ASI_PNF_L"),
    (0x8b, "#ASI_SNF_L"),
];
