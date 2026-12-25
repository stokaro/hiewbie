//! The vector instructions of the ESP32-S3, which Espressif calls Processor
//! Instruction Extensions. They have 3 or 4 bytes.
//!
//! Each layout has the bits that its instructions have fixed and the places of
//! their operands. The bits of a register number or an immediate can be apart
//! from each other, so an operand has a list of them that starts with bit 0.

/// The vector registers.
pub const Q: [&str; 8] = ["q0", "q1", "q2", "q3", "q4", "q5", "q6", "q7"];

/// Where an instruction has an operand.
#[derive(Clone, Copy, Debug)]
pub enum Operand {
    /// A vector register.
    Q([u8; 3]),
    /// An address register, whose 4 bits start at this one.
    A(u8),
    /// A floating-point register.
    F([u8; 4]),
    /// A number in units of `1 << shift`.
    Number(&'static [u8], u8),
    /// The same with a sign.
    Offset(&'static [u8], u8),
}

use Operand::{F, Number, Offset};

/// The address registers `s` and `t` of the manual are the other way round here:
/// the pointer of a load or store is in the bits of `t`.
const AS: Operand = Operand::A(4);
const AD: Operand = Operand::A(8);

// The vector registers of the instructions of 3 bytes.
const QA: Operand = Operand::Q([15, 20, 21]);
const QB: Operand = Operand::Q([12, 13, 14]);
const QM: Operand = Operand::Q([4, 6, 7]);
const QN: Operand = Operand::Q([5, 10, 11]);
const QS: Operand = Operand::Q([4, 5, 6]);
const QU: Operand = Operand::Q([13, 15, 20]);
const QX: Operand = Operand::Q([8, 9, 10]);
const QY: Operand = Operand::Q([11, 12, 14]);

// The vector registers of the instructions of 4 bytes, which use `QX` too.
const WM: Operand = Operand::Q([16, 17, 18]);
const WU: Operand = Operand::Q([19, 24, 25]);
const WV: Operand = Operand::Q([20, 21, 22]);
const WX: Operand = Operand::Q([14, 15, 0]);
const WY: Operand = Operand::Q([23, 12, 13]);

/// The distance in an instruction of 3 bytes.
const NEAR: &[u8] = &[8, 9, 10, 11, 12, 13, 14, 22];
/// The distance of a load beside a multiplication.
const BESIDE: &[u8] = &[8, 9, 10, 11, 26, 27];

struct Layout {
    length: usize,
    mask: u32,
    operands: &'static [Operand],
    /// The fixed bits of each instruction and its name.
    instructions: &'static [(u32, &'static str)],
}

const fn layout(
    length: usize,
    mask: u32,
    operands: &'static [Operand],
    instructions: &'static [(u32, &'static str)],
) -> Layout {
    Layout {
        length,
        mask,
        operands,
        instructions,
    }
}

/// An instruction and the places of its operands.
pub struct Found {
    pub name: &'static str,
    pub operands: &'static [Operand],
}

/// The instruction of a word of `length` bytes.
pub fn find(word: u32, length: usize) -> Option<Found> {
    LAYOUTS
        .iter()
        .filter(|layout| layout.length == length)
        .find_map(|layout| {
            let fixed = word & layout.mask;
            let (_, name) = layout
                .instructions
                .iter()
                .find(|(value, _)| *value == fixed)?;
            Some(Found {
                name,
                operands: layout.operands,
            })
        })
}

/// The number whose bits are at these places of `word`.
pub fn collect(word: u32, bits: &[u8]) -> u32 {
    bits.iter()
        .rev()
        .fold(0, |number, bit| number << 1 | (word >> bit & 1))
}

const LAYOUTS: &[Layout] = &[
    layout(
        3,
        0xffffff,
        &[],
        &[(0x250804, "ee.zero.accx"), (0x250844, "ee.zero.qacc")],
    ),
    layout(3, 0xffff0f, &[AS], &[(0x650804, "ee.get_gpio_in")]),
    layout(
        3,
        0xfff00f,
        &[Number(&[4, 5, 6, 7, 8, 9, 10, 11], 0)],
        &[
            (0x754004, "ee.set_bit_gpio_out"),
            (0x764004, "ee.clr_bit_gpio_out"),
        ],
    ),
    layout(
        3,
        0xcf7fff,
        &[QA],
        &[
            (0xcd7f24, "ee.mov.s16.qacc"),
            (0xcd7f34, "ee.mov.s8.qacc"),
            (0xcd7f64, "ee.mov.u16.qacc"),
            (0xcd7f74, "ee.mov.u8.qacc"),
            (0xcd7fa4, "ee.zero.q"),
        ],
    ),
    layout(
        3,
        0xfff00f,
        &[AS, AD],
        &[
            (0x704004, "ee.ldqa.u8.128.xp"),
            (0x714004, "ee.ldqa.s8.128.xp"),
            (0x724004, "ee.wr_mask_gpio_out"),
            (0x7a4004, "ee.ldqa.u16.128.xp"),
            (0x7e4004, "ee.ldqa.s16.128.xp"),
        ],
    ),
    layout(
        3,
        0xbf800f,
        &[AS, Offset(NEAR, 2)],
        &[
            (0x120004, "ee.st.qacc_h.h.32.ip"),
            (0x160004, "ee.ld.qacc_l.h.32.ip"),
            (0x1d0004, "ee.st.qacc_l.h.32.ip"),
            (0x1e0004, "ee.ld.qacc_h.h.32.ip"),
        ],
    ),
    layout(
        3,
        0xbf800f,
        &[AS, Offset(NEAR, 3)],
        &[(0x020004, "ee.st.accx.ip"), (0x0e0004, "ee.ld.accx.ip")],
    ),
    layout(
        3,
        0xbf800f,
        &[AS, Offset(NEAR, 4)],
        &[
            (0x000004, "ee.ld.qacc_l.l.128.ip"),
            (0x010004, "ee.ldqa.s16.128.ip"),
            (0x050004, "ee.ldqa.u16.128.ip"),
            (0x060004, "ee.ld.qacc_h.l.128.ip"),
            (0x0c0004, "ee.st.qacc_l.l.128.ip"),
            (0x0d0004, "ee.st.qacc_h.l.128.ip"),
            (0x100004, "ee.ld.ua_state.ip"),
            (0x110004, "ee.ldqa.s8.128.ip"),
            (0x150004, "ee.ldqa.u8.128.ip"),
            (0x1c0004, "ee.st.ua_state.ip"),
        ],
    ),
    layout(
        3,
        0xcf7f0f,
        &[QA, AS],
        &[
            (0xcd3b04, "ee.vldbc.8"),
            (0xcd7304, "ee.vldbc.16"),
            (0xcd7704, "ee.vldbc.32"),
            (0xcd7b04, "ee.bitrev"),
        ],
    ),
    layout(3, 0xcf7f2f, &[QA, QM], &[(0xcd7f04, "ee.notq")]),
    layout(3, 0xcf73df, &[QA, QN], &[(0x8f0004, "mv.qr")]),
    layout(
        3,
        0xcf0fff,
        &[QB, QA],
        &[
            (0xcc0384, "ee.vunzip.16"),
            (0xcc0394, "ee.vunzip.32"),
            (0xcc03a4, "ee.vunzip.8"),
            (0xcc03b4, "ee.vzip.16"),
            (0xcc03c4, "ee.vzip.32"),
            (0xcc03d4, "ee.vzip.8"),
        ],
    ),
    layout(
        3,
        0xcf7f8f,
        &[QS, QA],
        &[(0xcd3f04, "ee.vsl.32"), (0xcd3f84, "ee.vsr.32")],
    ),
    layout(
        3,
        0xffa0ff,
        &[QX, QY],
        &[
            (0x0a0084, "ee.vmulas.u16.accx"),
            (0x0a00c4, "ee.vmulas.u8.accx"),
            (0x0a2084, "ee.vmulas.u16.qacc"),
            (0x0a20c4, "ee.vmulas.u8.qacc"),
            (0x1a0084, "ee.vmulas.s16.accx"),
            (0x1a00c4, "ee.vmulas.s8.accx"),
            (0x1a2084, "ee.vmulas.s16.qacc"),
            (0x1a20c4, "ee.vmulas.s8.qacc"),
        ],
    ),
    layout(
        3,
        0xffb00f,
        &[AD, AS, Number(&[14], 0)],
        &[(0x7e1004, "ee.srs.accx")],
    ),
    layout(
        3,
        0xcf700f,
        &[QA, AD, AS],
        &[(0xcd1004, "ee.vrelu.s16"), (0xcd5004, "ee.vrelu.s8")],
    ),
    layout(
        3,
        0xcf700f,
        &[QA, AS, AD],
        &[
            (0x8d0004, "ee.ld.128.usar.xp"),
            (0x8d1004, "ee.vldbc.32.xp"),
            (0x8d2004, "ee.vld.128.xp"),
            (0x8d3004, "ee.vld.l.64.xp"),
            (0x8d4004, "ee.vldbc.16.xp"),
            (0x8d5004, "ee.vldbc.8.xp"),
            (0x8d6004, "ee.vld.h.64.xp"),
            (0x8d7004, "ee.vst.128.xp"),
            (0xcd0004, "ee.vst.h.64.xp"),
            (0xcd4004, "ee.vst.l.64.xp"),
        ],
    ),
    layout(
        3,
        0xcf730f,
        &[QA, AS, Number(&[10, 11], 0)],
        &[(0xcd3204, "ee.movi.32.q"), (0xcd7104, "ee.movi.32.a")],
    ),
    layout(
        3,
        0xcf7b0f,
        &[QA, AS, Number(&[10], 0)],
        &[
            (0xcd3304, "ee.fft.vst.r32.decp"),
            (0xcd7204, "ee.srcmb.s16.qacc"),
            (0xcd7a04, "ee.srcmb.s8.qacc"),
        ],
    ),
    layout(
        3,
        0xcf000f,
        &[QA, AS, Number(&[8, 9, 10, 11, 12, 13, 14], 0)],
        &[(0xc50004, "ee.vldbc.8.ip")],
    ),
    layout(
        3,
        0xcf000f,
        &[QA, AS, Number(&[8, 9, 10, 11, 12, 13, 14], 1)],
        &[(0x850004, "ee.vldbc.16.ip")],
    ),
    layout(
        3,
        0xcf700f,
        &[QA, AS, Offset(&[8, 9, 10, 11], 4)],
        &[(0xcd2004, "ld.qr"), (0xcd6004, "st.qr")],
    ),
    layout(
        3,
        0x8f000f,
        &[QA, AS, Offset(NEAR, 2)],
        &[(0x820004, "ee.vldbc.32.ip")],
    ),
    layout(
        3,
        0x8f000f,
        &[QA, AS, Offset(NEAR, 3)],
        &[
            (0x840004, "ee.vst.l.64.ip"),
            (0x880004, "ee.vld.h.64.ip"),
            (0x890004, "ee.vld.l.64.ip"),
            (0x8b0004, "ee.vst.h.64.ip"),
        ],
    ),
    layout(
        3,
        0x8f000f,
        &[QA, AS, Offset(NEAR, 4)],
        &[
            (0x810004, "ee.ld.128.usar.ip"),
            (0x830004, "ee.vld.128.ip"),
            (0x8a0004, "ee.vst.128.ip"),
        ],
    ),
    layout(
        3,
        0xcf0f0f,
        &[QA, QB, AS],
        &[(0xcc0204, "ee.vldhbc.16.incp")],
    ),
    layout(
        3,
        0xcf0f0f,
        &[QA, QB, Number(&[4, 5, 6, 7], 0)],
        &[(0xcc0604, "ee.slci.2q"), (0xcc0a04, "ee.srci.2q")],
    ),
    layout(
        3,
        0xcf730f,
        &[QA, QM, QN],
        &[
            (0xcd3004, "ee.andq"),
            (0xcd3104, "ee.xorq"),
            (0xcd7004, "ee.orq"),
        ],
    ),
    layout(
        3,
        0xcf20ff,
        &[QA, QX, QY],
        &[
            (0x8e0064, "ee.vadds.s16"),
            (0x8e0074, "ee.vadds.s32"),
            (0x8e0084, "ee.vadds.s8"),
            (0x8e0094, "ee.vcmp.eq.s16"),
            (0x8e00a4, "ee.vcmp.eq.s32"),
            (0x8e00b4, "ee.vcmp.eq.s8"),
            (0x8e00c4, "ee.vcmp.gt.s16"),
            (0x8e00d4, "ee.vcmp.gt.s32"),
            (0x8e00e4, "ee.vcmp.gt.s8"),
            (0x8e00f4, "ee.vcmp.lt.s16"),
            (0x8e2004, "ee.vcmp.lt.s32"),
            (0x8e2014, "ee.vcmp.lt.s8"),
            (0x8e2024, "ee.vmax.s16"),
            (0x8e2034, "ee.vmax.s32"),
            (0x8e2044, "ee.vmax.s8"),
            (0x8e2054, "ee.vmin.s16"),
            (0x8e2064, "ee.vmin.s32"),
            (0x8e2074, "ee.vmin.s8"),
            (0x8e2084, "ee.vmul.s16"),
            (0x8e2094, "ee.vmul.s8"),
            (0x8e20a4, "ee.vmul.u16"),
            (0x8e20b4, "ee.vmul.u8"),
            (0x8e20d4, "ee.vsubs.s16"),
            (0x8e20e4, "ee.vsubs.s32"),
            (0x8e20f4, "ee.vsubs.s8"),
        ],
    ),
    layout(
        3,
        0xcf0f0f,
        &[QB, QA, AS],
        &[(0xcc0e04, "ee.srcq.128.st.incp")],
    ),
    layout(
        3,
        0xcf0f8f,
        &[QS, QB, QA],
        &[(0xcc0304, "ee.src.q"), (0xcc0704, "ee.src.q.qup")],
    ),
    layout(
        3,
        0xcf20ff,
        &[QX, QY, Number(&[15, 20, 21], 0)],
        &[(0x8e20c4, "ee.vsmulas.s16.qacc")],
    ),
    layout(
        3,
        0xcf20ef,
        &[QX, QY, Number(&[4, 15, 20, 21], 0)],
        &[(0x8e0044, "ee.vsmulas.s8.qacc")],
    ),
    layout(
        3,
        0x0f000f,
        &[F([12, 13, 14, 15]), F([20, 21, 22, 23]), AS, AD],
        &[(0x060000, "ee.ldf.64.xp"), (0x070000, "ee.stf.64.xp")],
    ),
    layout(
        3,
        0xcf000f,
        &[QA, QB, AS, AD],
        &[(0x860004, "ee.slcxxp.2q"), (0xc60004, "ee.srcxxp.2q")],
    ),
    layout(
        3,
        0xcf200f,
        &[QA, QX, QY, AS],
        &[(0x8c0004, "ee.vprelu.s16"), (0x8c2004, "ee.vprelu.s8")],
    ),
    layout(
        3,
        0xcf20cf,
        &[QA, QX, QY, Number(&[4, 5], 0)],
        &[(0x8e0004, "ee.cmul.s16")],
    ),
    layout(
        3,
        0xef000f,
        &[QU, AS, QX, QY],
        &[
            (0x870004, "ee.vmulas.s16.qacc.ldbc.incp"),
            (0xa70004, "ee.vmulas.s8.qacc.ldbc.incp"),
            (0xc70004, "ee.vmulas.u16.qacc.ldbc.incp"),
            (0xe70004, "ee.vmulas.u8.qacc.ldbc.incp"),
        ],
    ),
    layout(
        3,
        0xcf020f,
        &[QA, QB, QM, QN, Number(&[8], 0)],
        &[(0xcc0004, "ee.fft.r2bf.s16")],
    ),
    // The form of NOP that is as long as a vector instruction.
    layout(4, 0xffffffff, &[], &[(0xe601000e, "nop")]),
    layout(
        4,
        0xfc000e0e,
        &[
            F([12, 13, 14, 15]),
            F([20, 21, 22, 23]),
            AS,
            Offset(&[8, 0, 16, 17, 18, 19, 24, 25], 3),
        ],
        &[(0xe000040e, "ee.ldf.64.ip"), (0xe000060e, "ee.stf.64.ip")],
    ),
    layout(
        4,
        0xff88300e,
        &[WM, AS, AD, WX, WV],
        &[(0xe800000e, "ee.src.q.ld.xp")],
    ),
    layout(
        4,
        0xfc000c0e,
        &[WM, AS, Offset(&[8, 9, 23, 12, 13, 19, 24, 25], 4), WX, WV],
        &[(0xe000000e, "ee.src.q.ld.ip")],
    ),
    layout(
        4,
        0xfe700f0e,
        &[WM, WX, AS, Number(&[19, 24], 0), Number(&[23, 12, 13], 0)],
        &[(0xe0700d0e, "ee.ldxq.32")],
    ),
    layout(
        4,
        0xff082f0e,
        &[WM, WX, WV, AS, Number(&[23, 12], 0)],
        &[(0xe808040e, "ee.fft.r2bf.s16.st.incp")],
    ),
    layout(
        4,
        0xfc77000e,
        &[WU, AS, AD, WX, WY],
        &[
            (0xf010000e, "ee.vmulas.s16.accx.ld.xp"),
            (0xf011000e, "ee.vmulas.s16.qacc.ld.xp"),
            (0xf012000e, "ee.vmulas.s8.accx.ld.xp"),
            (0xf013000e, "ee.vmulas.s8.qacc.ld.xp"),
            (0xf014000e, "ee.vmulas.u16.accx.ld.xp"),
            (0xf015000e, "ee.vmulas.u16.qacc.ld.xp"),
            (0xf016000e, "ee.vmulas.u8.accx.ld.xp"),
            (0xf017000e, "ee.vmulas.u8.qacc.ld.xp"),
        ],
    ),
    layout(
        4,
        0xf077000e,
        &[WU, AS, Offset(BESIDE, 4), WX, WY],
        &[
            (0xf000000e, "ee.vmulas.s16.accx.ld.ip"),
            (0xf001000e, "ee.vmulas.s16.qacc.ld.ip"),
            (0xf002000e, "ee.vmulas.s8.accx.ld.ip"),
            (0xf003000e, "ee.vmulas.s8.qacc.ld.ip"),
            (0xf004000e, "ee.vmulas.u16.accx.ld.ip"),
            (0xf005000e, "ee.vmulas.u16.qacc.ld.ip"),
            (0xf006000e, "ee.vmulas.u8.accx.ld.ip"),
            (0xf007000e, "ee.vmulas.u8.qacc.ld.ip"),
        ],
    ),
    layout(
        4,
        0xfc700f0e,
        &[WU, AS, WM, WX, WY],
        &[
            (0xe0100c0e, "ee.vadds.s8.ld.incp"),
            (0xe0100d0e, "ee.vmax.s16.ld.incp"),
            (0xe0100e0e, "ee.vmax.s32.ld.incp"),
            (0xe0100f0e, "ee.vmax.s8.ld.incp"),
            (0xe0200d0e, "ee.vadds.s16.ld.incp"),
            (0xe0200e0e, "ee.vmin.s16.ld.incp"),
            (0xe0200f0e, "ee.vmin.s8.ld.incp"),
            (0xe0300d0e, "ee.vadds.s32.ld.incp"),
            (0xe0300e0e, "ee.vmin.s32.ld.incp"),
            (0xe0300f0e, "ee.vmul.s16.ld.incp"),
            (0xe0400c0e, "ee.vmul.s8.ld.incp"),
            (0xe0400d0e, "ee.vsubs.s16.ld.incp"),
            (0xe0500c0e, "ee.vmul.u16.ld.incp"),
            (0xe0500d0e, "ee.vsubs.s32.ld.incp"),
            (0xe0600c0e, "ee.vmul.u8.ld.incp"),
            (0xe0600d0e, "ee.vsubs.s8.ld.incp"),
        ],
    ),
    layout(
        4,
        0xfc700f0e,
        &[WU, AS, WX, WY, Number(&[16, 17, 18], 0)],
        &[(0xe0700c0e, "ee.vsmulas.s16.qacc.ld.incp")],
    ),
    layout(
        4,
        0xfc600f0e,
        &[WU, AS, WX, WY, Number(&[20, 16, 17, 18], 0)],
        &[(0xe0200c0e, "ee.vsmulas.s8.qacc.ld.incp")],
    ),
    layout(
        4,
        0xff080f0e,
        &[WV, AS, WM, WX, WY],
        &[
            (0xe408000e, "ee.vadds.s16.st.incp"),
            (0xe408010e, "ee.vadds.s32.st.incp"),
            (0xe408020e, "ee.vadds.s8.st.incp"),
            (0xe408030e, "ee.vmax.s16.st.incp"),
            (0xe500000e, "ee.vmax.s32.st.incp"),
            (0xe500010e, "ee.vmin.s16.st.incp"),
            (0xe500020e, "ee.vmin.s8.st.incp"),
            (0xe500030e, "ee.vmul.s8.st.incp"),
            (0xe508000e, "ee.vmax.s8.st.incp"),
            (0xe508010e, "ee.vmin.s32.st.incp"),
            (0xe508020e, "ee.vmul.s16.st.incp"),
            (0xe508030e, "ee.vmul.u16.st.incp"),
            (0xe808000e, "ee.vmul.u8.st.incp"),
            (0xe808010e, "ee.vsubs.s16.st.incp"),
            (0xe808020e, "ee.vsubs.s32.st.incp"),
            (0xe808030e, "ee.vsubs.s8.st.incp"),
        ],
    ),
    layout(
        4,
        0xfe070f0e,
        &[WV, WX, AS, Number(&[19, 24], 0), Number(&[23, 12, 13], 0)],
        &[(0xe600000e, "ee.stxq.32")],
    ),
    layout(
        4,
        0xf800000e,
        &[
            F([19, 24, 25, 26]),
            F([0, 16, 17, 18]),
            F([12, 13, 14, 15]),
            F([20, 21, 22, 23]),
            AS,
            AD,
        ],
        &[(0x8800000e, "ee.ldf.128.xp"), (0x9800000e, "ee.stf.128.xp")],
    ),
    layout(
        4,
        0xf800000e,
        &[
            F([19, 24, 25, 26]),
            F([0, 16, 17, 18]),
            F([12, 13, 14, 15]),
            F([20, 21, 22, 23]),
            AS,
            Offset(&[8, 9, 10, 11], 4),
        ],
        &[(0x8000000e, "ee.ldf.128.ip"), (0x9000000e, "ee.stf.128.ip")],
    ),
    layout(
        4,
        0xfc700c0e,
        &[WU, AS, WM, WX, WY, Number(&[8, 9], 0)],
        &[(0xe0000c0e, "ee.cmul.s16.ld.incp")],
    ),
    layout(
        4,
        0xfc000f0e,
        &[WU, AS, WX, WY, WV, WM],
        &[
            (0xe000080e, "ee.vmulas.s16.qacc.ldbc.incp.qup"),
            (0xe000090e, "ee.vmulas.s8.qacc.ldbc.incp.qup"),
            (0xe0000a0e, "ee.vmulas.u16.qacc.ldbc.incp.qup"),
            (0xe0000b0e, "ee.vmulas.u8.qacc.ldbc.incp.qup"),
        ],
    ),
    layout(
        4,
        0xff080c0e,
        &[WV, AS, WM, WX, WY, Number(&[8, 9], 0)],
        &[(0xe400000e, "ee.cmul.s16.st.incp")],
    ),
    layout(
        4,
        0xfc00000e,
        &[WU, AS, AD, WX, WY, WV, WM],
        &[
            (0xb000000e, "ee.vmulas.s16.accx.ld.xp.qup"),
            (0xb400000e, "ee.vmulas.s16.qacc.ld.xp.qup"),
            (0xb800000e, "ee.vmulas.s8.accx.ld.xp.qup"),
            (0xbc00000e, "ee.vmulas.s8.qacc.ld.xp.qup"),
            (0xc000000e, "ee.vmulas.u16.accx.ld.xp.qup"),
            (0xc400000e, "ee.vmulas.u16.qacc.ld.xp.qup"),
            (0xc800000e, "ee.vmulas.u8.accx.ld.xp.qup"),
            (0xcc00000e, "ee.vmulas.u8.qacc.ld.xp.qup"),
        ],
    ),
    layout(
        4,
        0xf000000e,
        &[WU, AS, Offset(BESIDE, 4), WX, WY, WV, WM],
        &[
            (0x0000000e, "ee.vmulas.s16.accx.ld.ip.qup"),
            (0x1000000e, "ee.vmulas.s16.qacc.ld.ip.qup"),
            (0x2000000e, "ee.vmulas.s8.accx.ld.ip.qup"),
            (0x3000000e, "ee.vmulas.s8.qacc.ld.ip.qup"),
            (0x4000000e, "ee.vmulas.u16.accx.ld.ip.qup"),
            (0x5000000e, "ee.vmulas.u16.qacc.ld.ip.qup"),
            (0x6000000e, "ee.vmulas.u8.accx.ld.ip.qup"),
            (0x7000000e, "ee.vmulas.u8.qacc.ld.ip.qup"),
        ],
    ),
    layout(
        4,
        0xfc00000e,
        &[WY, AS, AD, WM, WX, WV, Number(&[19, 24, 25], 0)],
        &[(0xdc00000e, "ee.fft.cmul.s16.ld.xp")],
    ),
    layout(
        4,
        0xfc00000e,
        &[
            QX,
            AS,
            WY,
            Operand::Q([11, 19, 24]),
            WX,
            WV,
            WM,
            Number(&[25], 0),
        ],
        &[
            (0xd000000e, "ee.fft.ams.s16.ld.incp"),
            (0xd400000e, "ee.fft.ams.s16.ld.incp.uaup"),
            (0xd800000e, "ee.fft.ams.s16.ld.r32.decp"),
        ],
    ),
    layout(
        4,
        0xf800000e,
        &[WV, WU, AS, AD, WM, WX, WY, Number(&[26], 0)],
        &[(0xa000000e, "ee.fft.ams.s16.st.incp")],
    ),
    layout(
        4,
        0xf800000e,
        &[
            WX,
            WV,
            WM,
            AS,
            AD,
            Number(&[23, 12, 13], 0),
            Number(&[19, 24], 0),
            Number(&[25, 26], 0),
        ],
        &[(0xa800000e, "ee.fft.cmul.s16.st.xp")],
    ),
];
