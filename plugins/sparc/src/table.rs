//! The opcodes of the arithmetic, floating-point and memory instructions.

/// The instruction sets of a row.
pub const V8: u8 = 1;
pub const V9: u8 = 2;
const BOTH: u8 = 3;

/// `op3` of format 3 with `op` 2, the name and the instruction sets. decode.rs
/// has the instructions with a layout of their own.
#[rustfmt::skip]
pub const ARITHMETIC: [(u32, &str, u8); 53] = [
    (0x00, "add", BOTH), (0x01, "and", BOTH), (0x02, "or", BOTH), (0x03, "xor", BOTH),
    (0x04, "sub", BOTH), (0x05, "andn", BOTH), (0x06, "orn", BOTH), (0x07, "xnor", BOTH),
    (0x08, "addx", V8), (0x08, "addc", V9), (0x09, "mulx", V9), (0x0a, "umul", BOTH),
    (0x0b, "smul", BOTH), (0x0c, "subx", V8), (0x0c, "subc", V9), (0x0d, "udivx", V9),
    (0x0e, "udiv", BOTH), (0x0f, "sdiv", BOTH),
    (0x10, "addcc", BOTH), (0x11, "andcc", BOTH), (0x12, "orcc", BOTH), (0x13, "xorcc", BOTH),
    (0x14, "subcc", BOTH), (0x15, "andncc", BOTH), (0x16, "orncc", BOTH), (0x17, "xnorcc", BOTH),
    (0x18, "addxcc", V8), (0x18, "addccc", V9), (0x1a, "umulcc", BOTH), (0x1b, "smulcc", BOTH),
    (0x1c, "subxcc", V8), (0x1c, "subccc", V9), (0x1e, "udivcc", BOTH), (0x1f, "sdivcc", BOTH),
    (0x20, "taddcc", BOTH), (0x21, "tsubcc", BOTH), (0x22, "taddcctv", BOTH),
    (0x23, "tsubcctv", BOTH), (0x24, "mulscc", BOTH), (0x2d, "sdivx", V9), (0x2e, "popc", V9),
    (0x36, "cpop1", V8), (0x36, "impdep1", V9), (0x37, "cpop2", V8), (0x37, "impdep2", V9),
    (0x39, "rett", V8), (0x39, "return", V9), (0x3b, "flush", BOTH), (0x3c, "save", BOTH),
    (0x3d, "restore", BOTH),
    // The multiply and accumulate instructions of the LEON processors.
    (0x3e, "umac", V8), (0x3f, "smac", V8),
    (0x3e, "done", V9),
];

/// `opf` of the floating-point operations, the name, the words of the two
/// sources (0 for an operation with one) and of the result, and the sets.
#[rustfmt::skip]
pub const FLOAT: [(u32, &str, u32, u32, u32, u8); 44] = [
    (0x001, "fmovs", 0, 1, 1, BOTH), (0x002, "fmovd", 0, 2, 2, V9), (0x003, "fmovq", 0, 4, 4, V9),
    (0x005, "fnegs", 0, 1, 1, BOTH), (0x006, "fnegd", 0, 2, 2, V9), (0x007, "fnegq", 0, 4, 4, V9),
    (0x009, "fabss", 0, 1, 1, BOTH), (0x00a, "fabsd", 0, 2, 2, V9), (0x00b, "fabsq", 0, 4, 4, V9),
    (0x029, "fsqrts", 0, 1, 1, BOTH), (0x02a, "fsqrtd", 0, 2, 2, BOTH),
    (0x02b, "fsqrtq", 0, 4, 4, BOTH),
    (0x041, "fadds", 1, 1, 1, BOTH), (0x042, "faddd", 2, 2, 2, BOTH), (0x043, "faddq", 4, 4, 4, BOTH),
    (0x045, "fsubs", 1, 1, 1, BOTH), (0x046, "fsubd", 2, 2, 2, BOTH), (0x047, "fsubq", 4, 4, 4, BOTH),
    (0x049, "fmuls", 1, 1, 1, BOTH), (0x04a, "fmuld", 2, 2, 2, BOTH), (0x04b, "fmulq", 4, 4, 4, BOTH),
    (0x04d, "fdivs", 1, 1, 1, BOTH), (0x04e, "fdivd", 2, 2, 2, BOTH), (0x04f, "fdivq", 4, 4, 4, BOTH),
    (0x069, "fsmuld", 1, 1, 2, BOTH), (0x06e, "fdmulq", 2, 2, 4, BOTH),
    (0x081, "fstox", 0, 1, 2, V9), (0x082, "fdtox", 0, 2, 2, V9), (0x083, "fqtox", 0, 4, 2, V9),
    (0x084, "fxtos", 0, 2, 1, V9), (0x088, "fxtod", 0, 2, 2, V9), (0x08c, "fxtoq", 0, 2, 4, V9),
    (0x0c4, "fitos", 0, 1, 1, BOTH), (0x0c6, "fdtos", 0, 2, 1, BOTH), (0x0c7, "fqtos", 0, 4, 1, BOTH),
    (0x0c8, "fitod", 0, 1, 2, BOTH), (0x0c9, "fstod", 0, 1, 2, BOTH), (0x0cb, "fqtod", 0, 4, 2, BOTH),
    (0x0cc, "fitoq", 0, 1, 4, BOTH), (0x0cd, "fstoq", 0, 1, 4, BOTH), (0x0ce, "fdtoq", 0, 2, 4, BOTH),
    (0x0d1, "fstoi", 0, 1, 1, BOTH), (0x0d2, "fdtoi", 0, 2, 1, BOTH), (0x0d3, "fqtoi", 0, 4, 1, BOTH),
];

/// `op3` of format 3 with `op` 3, the name, the operands and the instruction
/// sets. decode.rs reads the operands: `m` is the memory operand, `a` that of
/// a compare and swap, `d` a general register, `f`, `D` and `Q` a
/// floating-point register of 1, 2 and 4 words, `c` a coprocessor register,
/// `p` a prefetch function and `S` the floating-point state register.
#[rustfmt::skip]
pub const MEMORY: [(u32, &str, &str, u8); 60] = [
    (0x00, "ld", "m,d", BOTH), (0x01, "ldub", "m,d", BOTH), (0x02, "lduh", "m,d", BOTH),
    (0x03, "ldd", "m,d", V8), (0x03, "ldtw", "m,d", V9), (0x04, "st", "d,m", BOTH),
    (0x05, "stb", "d,m", BOTH), (0x06, "sth", "d,m", BOTH), (0x07, "std", "d,m", V8),
    (0x07, "sttw", "d,m", V9), (0x08, "ldsw", "m,d", V9), (0x09, "ldsb", "m,d", BOTH),
    (0x0a, "ldsh", "m,d", BOTH), (0x0b, "ldx", "m,d", V9), (0x0d, "ldstub", "m,d", BOTH),
    (0x0e, "stx", "d,m", V9), (0x0f, "swap", "m,d", BOTH),
    (0x10, "lda", "m,d", BOTH), (0x11, "lduba", "m,d", BOTH), (0x12, "lduha", "m,d", BOTH),
    (0x13, "ldda", "m,d", V8), (0x13, "ldtwa", "m,d", V9), (0x14, "sta", "d,m", BOTH),
    (0x15, "stba", "d,m", BOTH), (0x16, "stha", "d,m", BOTH), (0x17, "stda", "d,m", V8),
    (0x17, "sttwa", "d,m", V9), (0x18, "ldswa", "m,d", V9), (0x19, "ldsba", "m,d", BOTH),
    (0x1a, "ldsha", "m,d", BOTH), (0x1b, "ldxa", "m,d", V9), (0x1d, "ldstuba", "m,d", BOTH),
    (0x1e, "stxa", "d,m", V9), (0x1f, "swapa", "m,d", BOTH),
    (0x20, "ld", "m,f", BOTH), (0x21, "ld", "m,S", BOTH), (0x22, "ldq", "m,Q", V9),
    (0x23, "ldd", "m,D", BOTH), (0x24, "st", "f,m", BOTH), (0x25, "st", "S,m", BOTH),
    (0x26, "std", "%fq,m", V8), (0x26, "stq", "Q,m", V9), (0x27, "std", "D,m", BOTH),
    (0x2d, "prefetch", "m,p", V9),
    (0x30, "ld", "m,c", V8), (0x30, "lda", "m,f", V9), (0x31, "ld", "m,%csr", V8),
    (0x32, "ldqa", "m,Q", V9), (0x33, "ldd", "m,c", V8), (0x33, "ldda", "m,D", V9),
    (0x34, "st", "c,m", V8), (0x34, "sta", "f,m", V9), (0x35, "st", "%csr,m", V8),
    (0x36, "std", "%cq,m", V8), (0x36, "stqa", "Q,m", V9), (0x37, "std", "c,m", V8),
    (0x37, "stda", "D,m", V9),
    // The LEON processors have the 32-bit form of V9.
    (0x3c, "casa", "a,d", BOTH), (0x3d, "prefetcha", "m,p", V9), (0x3e, "casxa", "a,d", V9),
];
