//! The integer operate instructions of Alpha, from Table C-2 of the Alpha
//! Architecture Reference Manual.

/// The extensions that a processor can have.
pub const BASE: u8 = 0;
pub const BWX: u8 = 1;
pub const FIX: u8 = 2;
pub const CIX: u8 = 4;
pub const MVI: u8 = 8;

/// The opcode and the function, the mnemonic and its extension, sorted.
pub type Row = (u8, u8, &'static str, u8);

#[rustfmt::skip]
pub static OPERATE: [Row; 87] = [
    (0x10, 0x00, "addl", BASE),
    (0x10, 0x02, "s4addl", BASE),
    (0x10, 0x09, "subl", BASE),
    (0x10, 0x0b, "s4subl", BASE),
    (0x10, 0x0f, "cmpbge", BASE),
    (0x10, 0x12, "s8addl", BASE),
    (0x10, 0x1b, "s8subl", BASE),
    (0x10, 0x1d, "cmpult", BASE),
    (0x10, 0x20, "addq", BASE),
    (0x10, 0x22, "s4addq", BASE),
    (0x10, 0x29, "subq", BASE),
    (0x10, 0x2b, "s4subq", BASE),
    (0x10, 0x2d, "cmpeq", BASE),
    (0x10, 0x32, "s8addq", BASE),
    (0x10, 0x3b, "s8subq", BASE),
    (0x10, 0x3d, "cmpule", BASE),
    (0x10, 0x40, "addl/v", BASE),
    (0x10, 0x49, "subl/v", BASE),
    (0x10, 0x4d, "cmplt", BASE),
    (0x10, 0x60, "addq/v", BASE),
    (0x10, 0x69, "subq/v", BASE),
    (0x10, 0x6d, "cmple", BASE),
    (0x11, 0x00, "and", BASE),
    (0x11, 0x08, "andnot", BASE),
    (0x11, 0x14, "cmovlbs", BASE),
    (0x11, 0x16, "cmovlbc", BASE),
    (0x11, 0x20, "or", BASE),
    (0x11, 0x24, "cmoveq", BASE),
    (0x11, 0x26, "cmovne", BASE),
    (0x11, 0x28, "ornot", BASE),
    (0x11, 0x40, "xor", BASE),
    (0x11, 0x44, "cmovlt", BASE),
    (0x11, 0x46, "cmovge", BASE),
    (0x11, 0x48, "eqv", BASE),
    (0x11, 0x61, "amask", BASE),
    (0x11, 0x64, "cmovle", BASE),
    (0x11, 0x66, "cmovgt", BASE),
    (0x11, 0x6c, "implver", BASE),
    (0x12, 0x02, "mskbl", BASE),
    (0x12, 0x06, "extbl", BASE),
    (0x12, 0x0b, "insbl", BASE),
    (0x12, 0x12, "mskwl", BASE),
    (0x12, 0x16, "extwl", BASE),
    (0x12, 0x1b, "inswl", BASE),
    (0x12, 0x22, "mskll", BASE),
    (0x12, 0x26, "extll", BASE),
    (0x12, 0x2b, "insll", BASE),
    (0x12, 0x30, "zap", BASE),
    (0x12, 0x31, "zapnot", BASE),
    (0x12, 0x32, "mskql", BASE),
    (0x12, 0x34, "srl", BASE),
    (0x12, 0x36, "extql", BASE),
    (0x12, 0x39, "sll", BASE),
    (0x12, 0x3b, "insql", BASE),
    (0x12, 0x3c, "sra", BASE),
    (0x12, 0x52, "mskwh", BASE),
    (0x12, 0x57, "inswh", BASE),
    (0x12, 0x5a, "extwh", BASE),
    (0x12, 0x62, "msklh", BASE),
    (0x12, 0x67, "inslh", BASE),
    (0x12, 0x6a, "extlh", BASE),
    (0x12, 0x72, "mskqh", BASE),
    (0x12, 0x77, "insqh", BASE),
    (0x12, 0x7a, "extqh", BASE),
    (0x13, 0x00, "mull", BASE),
    (0x13, 0x20, "mulq", BASE),
    (0x13, 0x30, "umulh", BASE),
    (0x13, 0x40, "mull/v", BASE),
    (0x13, 0x60, "mulq/v", BASE),
    (0x1c, 0x00, "sextb", BWX),
    (0x1c, 0x01, "sextw", BWX),
    (0x1c, 0x30, "ctpop", CIX),
    (0x1c, 0x31, "perr", MVI),
    (0x1c, 0x32, "ctlz", CIX),
    (0x1c, 0x33, "cttz", CIX),
    (0x1c, 0x34, "unpkbw", MVI),
    (0x1c, 0x35, "unpkbl", MVI),
    (0x1c, 0x36, "pkwb", MVI),
    (0x1c, 0x37, "pklb", MVI),
    (0x1c, 0x38, "minsb8", MVI),
    (0x1c, 0x39, "minsw4", MVI),
    (0x1c, 0x3a, "minub8", MVI),
    (0x1c, 0x3b, "minuw4", MVI),
    (0x1c, 0x3c, "maxub8", MVI),
    (0x1c, 0x3d, "maxuw4", MVI),
    (0x1c, 0x3e, "maxsb8", MVI),
    (0x1c, 0x3f, "maxsw4", MVI),
];

/// The memory instructions of the opcodes 08h to 0Fh.
pub static LOW_MEMORY: [(&str, u8); 8] = [
    ("lda", BASE),
    ("ldah", BASE),
    ("ldbu", BWX),
    ("ldq_u", BASE),
    ("ldwu", BWX),
    ("stw", BWX),
    ("stb", BWX),
    ("stq_u", BASE),
];

/// The memory instructions of the opcodes 20h to 2Fh. The first eight have a
/// floating-point register.
pub static MEMORY: [&str; 16] = [
    "ldf", "ldg", "lds", "ldt", "stf", "stg", "sts", "stt", "ldl", "ldq", "ldl_l", "ldq_l", "stl",
    "stq", "stl_c", "stq_c",
];

/// The branches, opcodes 30h to 3Fh.
pub static BRANCHES: [&str; 16] = [
    "br", "fbeq", "fblt", "fble", "bsr", "fbne", "fbge", "fbgt", "blbc", "beq", "blt", "ble",
    "blbs", "bne", "bge", "bgt",
];

/// The operations of opcode 17h with three operands, functions 20h to 2Fh.
pub static INDEPENDENT: [&str; 16] = [
    "cpys", "cpysn", "cpyse", "", "mt_fpcr", "mf_fpcr", "", "", "", "", "fcmoveq", "fcmovne",
    "fcmovlt", "fcmovge", "fcmovle", "fcmovgt",
];

/// The PALcode functions that the operating systems share.
pub static PALCODE: [(u32, &str); 9] = [
    (0x00, "halt"),
    (0x02, "draina"),
    (0x80, "bpt"),
    (0x81, "bugchk"),
    (0x83, "callsys"),
    (0x86, "imb"),
    (0x9e, "rduniq"),
    (0x9f, "wruniq"),
    (0xaa, "gentrap"),
];
