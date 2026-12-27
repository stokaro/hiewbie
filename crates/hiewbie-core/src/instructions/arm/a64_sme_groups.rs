//! SME2 instructions on groups of two or four vectors and on slices of ZA.
//! Encodings and operands are from Arm DDI 0602.

use std::fmt::Write;

use super::a64_sve_memory::{immediate_address, scalar_base, signed_index, vector_list};

const ELEMENTS: [char; 4] = ['b', 'h', 's', 'd'];

pub(super) fn decode(word: u32) -> Option<String> {
    match word >> 24 {
        0xa0 | 0xa1 => memory(word),
        0xc0 => tile_move(word)
            .or_else(|| array_move(word))
            .or_else(|| array_zero(word)),
        0xc1 => array_by_vectors(word)
            .or_else(|| array_by_element(word))
            .or_else(|| array_update(word))
            .or_else(|| select(word))
            .or_else(|| three_vectors(word))
            .or_else(|| destructive(word))
            .or_else(|| narrow_shift(word))
            .or_else(|| convert(word)),
        _ => None,
    }
}

/// A field with the number of the first vector of a group. The low bits of the
/// number are zero, and an instruction can use them for something else.
fn group(word: u32, position: u32, count: u32, element: char) -> String {
    let first = (word >> position) & 31 & !(count - 1);
    format!("{{ {} }}", vector_list(first, count as usize, element))
}

/// How many slices one element of the instruction needs.
#[derive(Clone, Copy)]
enum Slices {
    One = 1,
    Two = 2,
    Four = 4,
}
use Slices::{Four, One, Two};

/// `za.T[wv, offset, vgx]`. The offset is in the lowest bits.
fn array(word: u32, element: char, slices: Slices, offset_bits: u32, count: u32) -> String {
    let step = slices as u32;
    let first = (word & ((1 << offset_bits) - 1)) * step;
    let mut text = format!("za.{element}[w{}, {first}", 8 + ((word >> 13) & 3));
    if step > 1 {
        let _ = write!(text, ":{}", first + step - 1);
    }
    if count > 1 {
        let _ = write!(text, ", vgx{count}");
    }
    text.push(']');
    text
}

/// The bits that hold the offset. A group leaves fewer of them.
const fn offset_bits(slices: Slices, count: u32) -> u32 {
    match (slices, count) {
        (One, _) => 3,
        (Two, 1) => 3,
        (Two, _) => 2,
        (Four, 1) => 2,
        (Four, _) => 1,
    }
}

/// An operation on ZA with vectors: its encodings with one vector, with a group
/// and one vector, and with two groups. Zero stands for a form that does not
/// exist. Then the mnemonic, the elements of ZA and of the vectors, and the
/// slices.
type ByVectors = (u32, u32, u32, &'static str, char, char, Slices);

const BY_VECTORS: &[ByVectors] = &[
    (
        0xc120_0400,
        0xc120_0000,
        0xc1a0_0000,
        "smlall",
        's',
        'b',
        Four,
    ),
    (
        0xc120_0404,
        0xc120_0004,
        0xc1a0_0004,
        "usmlall",
        's',
        'b',
        Four,
    ),
    (
        0xc120_0408,
        0xc120_0008,
        0xc1a0_0008,
        "smlsll",
        's',
        'b',
        Four,
    ),
    (
        0xc120_0410,
        0xc120_0010,
        0xc1a0_0010,
        "umlall",
        's',
        'b',
        Four,
    ),
    (0, 0xc120_0014, 0, "sumlall", 's', 'b', Four),
    (
        0xc120_0418,
        0xc120_0018,
        0xc1a0_0018,
        "umlsll",
        's',
        'b',
        Four,
    ),
    (
        0xc130_0400,
        0xc120_0002,
        0xc1a0_0020,
        "fmlall",
        's',
        'b',
        Four,
    ),
    (
        0xc160_0400,
        0xc160_0000,
        0xc1e0_0000,
        "smlall",
        'd',
        'h',
        Four,
    ),
    (
        0xc160_0408,
        0xc160_0008,
        0xc1e0_0008,
        "smlsll",
        'd',
        'h',
        Four,
    ),
    (
        0xc160_0410,
        0xc160_0010,
        0xc1e0_0010,
        "umlall",
        'd',
        'h',
        Four,
    ),
    (
        0xc160_0418,
        0xc160_0018,
        0xc1e0_0018,
        "umlsll",
        'd',
        'h',
        Four,
    ),
    (
        0xc120_0c00,
        0xc120_0800,
        0xc1a0_0800,
        "fmlal",
        's',
        'h',
        Two,
    ),
    (
        0xc120_0c08,
        0xc120_0808,
        0xc1a0_0808,
        "fmlsl",
        's',
        'h',
        Two,
    ),
    (
        0xc120_0c10,
        0xc120_0810,
        0xc1a0_0810,
        "bfmlal",
        's',
        'h',
        Two,
    ),
    (
        0xc120_0c18,
        0xc120_0818,
        0xc1a0_0818,
        "bfmlsl",
        's',
        'h',
        Two,
    ),
    (
        0xc130_0c00,
        0xc120_0804,
        0xc1a0_0820,
        "fmlal",
        'h',
        'b',
        Two,
    ),
    (
        0xc160_0c00,
        0xc160_0800,
        0xc1e0_0800,
        "smlal",
        's',
        'h',
        Two,
    ),
    (
        0xc160_0c08,
        0xc160_0808,
        0xc1e0_0808,
        "smlsl",
        's',
        'h',
        Two,
    ),
    (
        0xc160_0c10,
        0xc160_0810,
        0xc1e0_0810,
        "umlal",
        's',
        'h',
        Two,
    ),
    (
        0xc160_0c18,
        0xc160_0818,
        0xc1e0_0818,
        "umlsl",
        's',
        'h',
        Two,
    ),
    (0, 0xc120_1000, 0xc1a0_1000, "fdot", 's', 'h', One),
    (0, 0xc120_1008, 0xc1a0_1020, "fdot", 'h', 'b', One),
    (0, 0xc120_1010, 0xc1a0_1010, "bfdot", 's', 'h', One),
    (0, 0xc120_1018, 0xc1a0_1030, "fdot", 's', 'b', One),
    (0, 0xc120_1400, 0xc1a0_1400, "sdot", 's', 'b', One),
    (0, 0xc120_1408, 0xc1a0_1408, "usdot", 's', 'b', One),
    (0, 0xc120_1410, 0xc1a0_1410, "udot", 's', 'b', One),
    (0, 0xc120_1418, 0, "sudot", 's', 'b', One),
    (0, 0xc160_1400, 0xc1e0_1400, "sdot", 'd', 'h', One),
    (0, 0xc160_1408, 0xc1e0_1408, "sdot", 's', 'h', One),
    (0, 0xc160_1410, 0xc1e0_1410, "udot", 'd', 'h', One),
    (0, 0xc160_1418, 0xc1e0_1418, "udot", 's', 'h', One),
    (0, 0xc120_1c00, 0xc1a0_1008, "fmla", 'h', 'h', One),
    (0, 0xc120_1c08, 0xc1a0_1018, "fmls", 'h', 'h', One),
    (0, 0xc160_1c00, 0xc1e0_1008, "bfmla", 'h', 'h', One),
    (0, 0xc160_1c08, 0xc1e0_1018, "bfmls", 'h', 'h', One),
    (0, 0xc120_1800, 0xc1a0_1800, "fmla", 's', 's', One),
    (0, 0xc120_1808, 0xc1a0_1808, "fmls", 's', 's', One),
    (0, 0xc120_1810, 0xc1a0_1810, "add", 's', 's', One),
    (0, 0xc120_1818, 0xc1a0_1818, "sub", 's', 's', One),
    (0, 0xc160_1800, 0xc1e0_1800, "fmla", 'd', 'd', One),
    (0, 0xc160_1808, 0xc1e0_1808, "fmls", 'd', 'd', One),
    (0, 0xc160_1810, 0xc1e0_1810, "add", 'd', 'd', One),
    (0, 0xc160_1818, 0xc1e0_1818, "sub", 'd', 'd', One),
];

fn array_by_vectors(word: u32) -> Option<String> {
    let first = (word >> 5) & 31;
    let second = (word >> 16) & 15;
    BY_VECTORS
        .iter()
        .find_map(|&(single, shared, groups, mnemonic, to, from, slices)| {
            let offset = |count| (1 << offset_bits(slices, count)) - 1;
            // Bits 14 and 13 select the register of the slice number.
            if single != 0 && word & 0xfff0_9c1f & !offset(1) == single {
                let za = array(word, to, slices, offset_bits(slices, 1), 1);
                return Some(format!(
                    "{mnemonic} {za}, z{first}.{from}, z{second}.{from}"
                ));
            }
            if word & 0xffe0_9c1f & !offset(2) == shared {
                // This group can start at each register and goes on at z0.
                let count = if word & (1 << 20) == 0 { 2 } else { 4 };
                let za = array(word, to, slices, offset_bits(slices, count), count);
                let list = vector_list(first, count as usize, from);
                return Some(format!("{mnemonic} {za}, {{ {list} }}, z{second}.{from}"));
            }
            let count = match word & 0x0003_0040 {
                0x0000_0000 | 0x0000_0040 | 0x0002_0000 | 0x0002_0040 => 2,
                0x0001_0000 => 4,
                _ => return None,
            };
            (groups != 0 && word & 0xffe0_9c3f & !offset(2) == groups).then(|| {
                let za = array(word, to, slices, offset_bits(slices, count), count);
                let [n, m] = [5, 16].map(|position| group(word, position, count, from));
                format!("{mnemonic} {za}, {n}, {m}")
            })
        })
}

/// An operation on ZA with one element of a vector: encoding, vectors of the
/// other source, mnemonic, the elements of ZA and of the vectors, slices, and
/// the bits of the element number from the highest one.
type ByElement = (u32, u32, &'static str, char, char, Slices, &'static [u8]);

const BY_ELEMENT: &[ByElement] = &[
    (0xc100_0000, 1, "smlall", 's', 'b', Four, &[15, 12, 11, 10]),
    (0xc100_0004, 1, "usmlall", 's', 'b', Four, &[15, 12, 11, 10]),
    (0xc100_0008, 1, "smlsll", 's', 'b', Four, &[15, 12, 11, 10]),
    (0xc100_0010, 1, "umlall", 's', 'b', Four, &[15, 12, 11, 10]),
    (0xc100_0014, 1, "sumlall", 's', 'b', Four, &[15, 12, 11, 10]),
    (0xc100_0018, 1, "umlsll", 's', 'b', Four, &[15, 12, 11, 10]),
    (0xc140_0000, 1, "fmlall", 's', 'b', Four, &[15, 12, 11, 10]),
    (0xc180_0000, 1, "smlall", 'd', 'h', Four, &[15, 11, 10]),
    (0xc180_0008, 1, "smlsll", 'd', 'h', Four, &[15, 11, 10]),
    (0xc180_0010, 1, "umlall", 'd', 'h', Four, &[15, 11, 10]),
    (0xc180_0018, 1, "umlsll", 'd', 'h', Four, &[15, 11, 10]),
    (0xc180_1000, 1, "fmlal", 's', 'h', Two, &[15, 11, 10]),
    (0xc180_1008, 1, "fmlsl", 's', 'h', Two, &[15, 11, 10]),
    (0xc180_1010, 1, "bfmlal", 's', 'h', Two, &[15, 11, 10]),
    (0xc180_1018, 1, "bfmlsl", 's', 'h', Two, &[15, 11, 10]),
    (0xc1c0_0000, 1, "fmlal", 'h', 'b', Two, &[15, 11, 10, 3]),
    (0xc1c0_1000, 1, "smlal", 's', 'h', Two, &[15, 11, 10]),
    (0xc1c0_1008, 1, "smlsl", 's', 'h', Two, &[15, 11, 10]),
    (0xc1c0_1010, 1, "umlal", 's', 'h', Two, &[15, 11, 10]),
    (0xc1c0_1018, 1, "umlsl", 's', 'h', Two, &[15, 11, 10]),
    (0xc110_0000, 0, "smlall", 's', 'b', Four, &[11, 10, 2, 1]),
    (0xc110_0008, 0, "smlsll", 's', 'b', Four, &[11, 10, 2, 1]),
    (0xc110_0010, 0, "umlall", 's', 'b', Four, &[11, 10, 2, 1]),
    (0xc110_0018, 0, "umlsll", 's', 'b', Four, &[11, 10, 2, 1]),
    (0xc110_0020, 0, "usmlall", 's', 'b', Four, &[11, 10, 2, 1]),
    (0xc110_0030, 0, "sumlall", 's', 'b', Four, &[11, 10, 2, 1]),
    (0xc190_0020, 2, "fmlall", 's', 'b', Four, &[11, 10, 2, 1]),
    (0xc110_8040, 4, "fmlall", 's', 'b', Four, &[11, 10, 2, 1]),
    (0xc190_0000, 0, "smlall", 'd', 'h', Four, &[10, 2, 1]),
    (0xc190_0008, 0, "smlsll", 'd', 'h', Four, &[10, 2, 1]),
    (0xc190_0010, 0, "umlall", 'd', 'h', Four, &[10, 2, 1]),
    (0xc190_0018, 0, "umlsll", 'd', 'h', Four, &[10, 2, 1]),
    (0xc190_1000, 0, "fmlal", 's', 'h', Two, &[11, 10, 2]),
    (0xc190_1008, 0, "fmlsl", 's', 'h', Two, &[11, 10, 2]),
    (0xc190_1010, 0, "bfmlal", 's', 'h', Two, &[11, 10, 2]),
    (0xc190_1018, 0, "bfmlsl", 's', 'h', Two, &[11, 10, 2]),
    (0xc190_1030, 2, "fmlal", 'h', 'b', Two, &[11, 10, 3, 2]),
    (0xc190_9020, 4, "fmlal", 'h', 'b', Two, &[11, 10, 3, 2]),
    (0xc1d0_1000, 0, "smlal", 's', 'h', Two, &[11, 10, 2]),
    (0xc1d0_1008, 0, "smlsl", 's', 'h', Two, &[11, 10, 2]),
    (0xc1d0_1010, 0, "umlal", 's', 'h', Two, &[11, 10, 2]),
    (0xc1d0_1018, 0, "umlsl", 's', 'h', Two, &[11, 10, 2]),
    (0xc110_1000, 0, "fmla", 'h', 'h', One, &[11, 10, 3]),
    (0xc110_1010, 0, "fmls", 'h', 'h', One, &[11, 10, 3]),
    (0xc110_1020, 0, "bfmla", 'h', 'h', One, &[11, 10, 3]),
    (0xc110_1030, 0, "bfmls", 'h', 'h', One, &[11, 10, 3]),
    (0xc1d0_0020, 2, "fdot", 'h', 'b', One, &[11, 10, 3]),
    (0xc110_9040, 4, "fdot", 'h', 'b', One, &[11, 10, 3]),
    (0xc1d0_1020, 2, "fvdot", 'h', 'b', One, &[11, 10, 3]),
    (0xc150_0000, 0, "fmla", 's', 's', One, &[11, 10]),
    (0xc150_0010, 0, "fmls", 's', 's', One, &[11, 10]),
    (0xc150_0008, 2, "fvdot", 's', 'h', One, &[11, 10]),
    (0xc150_0018, 2, "bfvdot", 's', 'h', One, &[11, 10]),
    (0xc150_0020, 2, "svdot", 's', 'h', One, &[11, 10]),
    (0xc150_0030, 2, "uvdot", 's', 'h', One, &[11, 10]),
    (0xc150_0038, 2, "fdot", 's', 'b', One, &[11, 10]),
    (0xc150_8008, 4, "fdot", 's', 'b', One, &[11, 10]),
    (0xc150_8020, 4, "svdot", 's', 'b', One, &[11, 10]),
    (0xc150_8028, 4, "usvdot", 's', 'b', One, &[11, 10]),
    (0xc150_8030, 4, "uvdot", 's', 'b', One, &[11, 10]),
    (0xc150_8038, 4, "suvdot", 's', 'b', One, &[11, 10]),
    (0xc150_1000, 0, "sdot", 's', 'h', One, &[11, 10]),
    (0xc150_1008, 0, "fdot", 's', 'h', One, &[11, 10]),
    (0xc150_1010, 0, "udot", 's', 'h', One, &[11, 10]),
    (0xc150_1018, 0, "bfdot", 's', 'h', One, &[11, 10]),
    (0xc150_1020, 0, "sdot", 's', 'b', One, &[11, 10]),
    (0xc150_1028, 0, "usdot", 's', 'b', One, &[11, 10]),
    (0xc150_1030, 0, "udot", 's', 'b', One, &[11, 10]),
    (0xc150_1038, 0, "sudot", 's', 'b', One, &[11, 10]),
    (0xc1d0_0000, 0, "fmla", 'd', 'd', One, &[10]),
    (0xc1d0_0010, 0, "fmls", 'd', 'd', One, &[10]),
    (0xc1d0_0008, 0, "sdot", 'd', 'h', One, &[10]),
    (0xc1d0_0018, 0, "udot", 'd', 'h', One, &[10]),
    (0xc1d0_8808, 4, "svdot", 'd', 'h', One, &[10]),
    (0xc1d0_8818, 4, "uvdot", 'd', 'h', One, &[10]),
];

fn array_by_element(word: u32) -> Option<String> {
    let second = (word >> 16) & 15;
    let lane = |bits: &[u8]| {
        bits.iter()
            .fold(0, |lane, bit| lane << 1 | (word >> bit) & 1)
    };
    // The only forms with groups of different sizes: four slices from two vectors.
    let halves = match word & 0xfff0_9830 {
        0xc1d0_0800 => Some("fvdotb"),
        0xc1d0_0810 => Some("fvdott"),
        _ => None,
    };
    if let Some(mnemonic) = halves {
        let za = array(word, 's', One, 3, 4);
        let source = group(word, 5, 2, 'b');
        let lane = lane(&[10, 3]);
        return Some(format!("{mnemonic} {za}, {source}, z{second}.b[{lane}]"));
    }
    BY_ELEMENT
        .iter()
        .find_map(|&(encoding, vectors, mnemonic, to, from, slices, index)| {
            // Zero vectors: bit 15 selects two or four.
            let (count, encoding) = match (vectors, word & 0x8000) {
                (0, 0) => (2, encoding),
                (0, _) => (4, encoding | 0x8000),
                _ => (vectors, encoding),
            };
            let offset = offset_bits(slices, count);
            let source = 0x3e0 & !((count - 1) << 5);
            let fields = index
                .iter()
                .fold(0x000f_6000 | source | ((1 << offset) - 1), |fields, bit| {
                    fields | 1 << bit
                });
            (word & !fields == encoding).then(|| {
                let za = array(word, to, slices, offset, count);
                let source = if count == 1 {
                    format!("z{}.{from}", (word >> 5) & 31)
                } else {
                    group(word, 5, count, from)
                };
                format!(
                    "{mnemonic} {za}, {source}, z{second}.{from}[{}]",
                    lane(index)
                )
            })
        })
}

/// ZA with a group and without another source.
fn array_update(word: u32) -> Option<String> {
    let (count, clear) = match (word >> 16) & 3 {
        0 => (2, 0x20),
        1 => (4, 0x60),
        _ => return None,
    };
    if word & clear != 0 {
        return None;
    }
    let (mnemonic, element) = match word & 0xfffe_9c18 {
        0xc1a0_1c00 => ("fadd", 's'),
        0xc1a0_1c08 => ("fsub", 's'),
        0xc1a0_1c10 => ("add", 's'),
        0xc1a0_1c18 => ("sub", 's'),
        0xc1e0_1c00 => ("fadd", 'd'),
        0xc1e0_1c08 => ("fsub", 'd'),
        0xc1e0_1c10 => ("add", 'd'),
        0xc1e0_1c18 => ("sub", 'd'),
        0xc1a4_1c00 => ("fadd", 'h'),
        0xc1a4_1c08 => ("fsub", 'h'),
        0xc1e4_1c00 => ("bfadd", 'h'),
        0xc1e4_1c08 => ("bfsub", 'h'),
        _ => return None,
    };
    let za = array(word, element, One, 3, count);
    Some(format!(
        "{mnemonic} {za}, {}",
        group(word, 5, count, element)
    ))
}

/// `sel { zd }, pn, { zn }, { zm }`
fn select(word: u32) -> Option<String> {
    let count = match word {
        _ if word & 0xff21_e021 == 0xc120_8000 => 2,
        _ if word & 0xff23_e063 == 0xc121_8000 => 4,
        _ => return None,
    };
    let element = ELEMENTS[((word >> 22) & 3) as usize];
    let [d, n, m] = [0, 5, 16].map(|position| group(word, position, count, element));
    let predicate = 8 + ((word >> 10) & 7);
    Some(format!("sel {d}, pn{predicate}, {n}, {m}"))
}

/// A group from two whole vectors.
fn three_vectors(word: u32) -> Option<String> {
    let size = ((word >> 22) & 3) as usize;
    let quadwords = size == 0 && word & 0x0020_fc00 == 0x0020_d400;
    let element = if quadwords { 'q' } else { ELEMENTS[size] };
    let (count, mnemonic) = match word & 0xff20_fc03 {
        // Bit 1 belongs to a group of two.
        0xc120_c000 | 0xc120_c002 => (2, "fclamp"),
        0xc120_c400 | 0xc120_c402 => (2, "sclamp"),
        0xc120_c401 | 0xc120_c403 => (2, "uclamp"),
        0xc120_d000 | 0xc120_d002 => (2, "zip"),
        0xc120_d001 | 0xc120_d003 => (2, "uzp"),
        0xc120_d400 | 0xc120_d402 if quadwords => (2, "zip"),
        0xc120_d401 | 0xc120_d403 if quadwords => (2, "uzp"),
        0xc120_c800 => (4, "fclamp"),
        0xc120_cc00 => (4, "sclamp"),
        0xc120_cc01 => (4, "uclamp"),
        _ => return None,
    };
    let (mnemonic, element) = match (mnemonic, element) {
        // There is no floating point in bytes, and the size means bfloat16.
        ("fclamp", 'b') => ("bfclamp", 'h'),
        other => other,
    };
    let [n, m] = [(word >> 5) & 31, (word >> 16) & 31];
    let d = group(word, 0, count, element);
    Some(format!("{mnemonic} {d}, z{n}.{element}, z{m}.{element}"))
}

/// `op { zdn }, { zdn }, zm` and `op { zdn }, { zdn }, { zm }`
fn destructive(word: u32) -> Option<String> {
    let size = ((word >> 22) & 3) as usize;
    let groups = word & 0x1000 != 0;
    let count = if word & 0x800 == 0 { 2 } else { 4 };
    let fixed = match (groups, count) {
        (false, _) => 0x0010_0000,
        (true, 2) => 0x0001_0000,
        (true, _) => 0x0003_0000,
    };
    if word & 0xff20_e000 != 0xc120_a000 || word & (fixed | (count - 1) & 2) != 0 {
        return None;
    }
    let (mnemonic, bfloat, float) = match word & 0x07e1 {
        0x000 => ("smax", None, false),
        0x001 => ("umax", None, false),
        0x020 => ("smin", None, false),
        0x021 => ("umin", None, false),
        0x100 => ("fmax", Some("bfmax"), true),
        0x101 => ("fmin", Some("bfmin"), true),
        0x120 => ("fmaxnm", Some("bfmaxnm"), true),
        0x121 => ("fminnm", Some("bfminnm"), true),
        0x140 if groups => ("famax", None, true),
        0x141 if groups => ("famin", None, true),
        0x180 => ("fscale", None, true),
        0x220 => ("srshl", None, false),
        0x221 => ("urshl", None, false),
        0x300 if !groups => ("add", None, false),
        0x400 => ("sqdmulh", None, false),
        _ => return None,
    };
    let (mnemonic, element) = if float && size == 0 {
        (bfloat?, 'h')
    } else {
        (mnemonic, ELEMENTS[size])
    };
    let d = group(word, 0, count, element);
    let m = if groups {
        group(word, 16, count, element)
    } else {
        format!("z{}.{element}", (word >> 16) & 15)
    };
    Some(format!("{mnemonic} {d}, {d}, {m}"))
}

/// Shifts to the right that narrow a group to one vector.
fn narrow_shift(word: u32) -> Option<String> {
    let d = word & 31;
    if let Some(mnemonic) = match word & 0xfff0_fc20 {
        0xc1e0_d400 => Some("sqrshr"),
        0xc1e0_d420 => Some("uqrshr"),
        0xc1f0_d400 => Some("sqrshru"),
        _ => None,
    } {
        let shift = 16 - ((word >> 16) & 15);
        let source = group(word, 5, 2, 's');
        return Some(format!("{mnemonic} z{d}.h, {source}, #{shift}"));
    }
    let mnemonic = match word & 0xff20_fc60 {
        0xc120_d800 => "sqrshr",
        0xc120_d820 => "uqrshr",
        0xc120_d840 => "sqrshru",
        0xc120_dc00 => "sqrshrn",
        0xc120_dc20 => "uqrshrn",
        0xc120_dc40 => "sqrshrun",
        _ => return None,
    };
    let amount = (word >> 16) & 31;
    let (to, from, shift) = match (word >> 22) & 3 {
        0 => return None,
        1 => ('b', 's', 32 - amount),
        high => ('h', 'd', 64 - ((high & 1) << 5 | amount)),
    };
    let source = group(word, 5, 4, from);
    Some(format!("{mnemonic} z{d}.{to}, {source}, #{shift}"))
}

/// Conversions, unpacking, and ZIP and UZP of four vectors. The conversions of
/// FP8 are in `a64_fp8_conversion`.
fn convert(word: u32) -> Option<String> {
    if word & 0xff20_fc00 != 0xc120_e000 {
        return None;
    }
    let size = ((word >> 22) & 3) as usize;
    let low = |bits: u32| word & bits;
    let whole = |position: u32, element: char| format!("z{}.{element}", (word >> position) & 31);
    let list = |position, count, element| group(word, position, count, element);
    let operation = (word >> 16) & 31;

    // One vector from a group. Bit 5 selects the second mnemonic.
    if let Some((plain, second)) = match (size, operation) {
        (0, 0x00) => Some(("fcvt", "fcvtn")),
        (1, 0x00) => Some(("bfcvt", "bfcvtn")),
        (0, 0x03) => Some(("sqcvt", "uqcvt")),
        (1, 0x03) => Some(("sqcvtu", "")),
        _ => None,
    } {
        let mnemonic = if low(0x20) == 0 { plain } else { second };
        if mnemonic.is_empty() {
            return None;
        }
        return Some(format!("{mnemonic} {}, {}", whole(0, 'h'), list(5, 2, 's')));
    }
    if operation == 0x13 {
        let (to, from) = if size < 2 { ('b', 's') } else { ('h', 'd') };
        let mnemonic = match (size & 1, low(0x60)) {
            (0, 0x00) => "sqcvt",
            (0, 0x20) => "uqcvt",
            (0, 0x40) => "sqcvtn",
            (0, _) => "uqcvtn",
            (_, 0x00) => "sqcvtu",
            (_, 0x40) => "sqcvtun",
            _ => return None,
        };
        return Some(format!("{mnemonic} {}, {}", whole(0, to), list(5, 4, from)));
    }

    // A group from one vector. Bit 0 selects the second mnemonic.
    if let Some((plain, second, to, from)) = match (size, operation) {
        (2, 0x00) => Some(("fcvt", "fcvtl", 's', 'h')),
        (1.., 0x05) => Some(("sunpk", "uunpk", ELEMENTS[size], ELEMENTS[size - 1])),
        _ => None,
    } {
        let mnemonic = if low(1) == 0 { plain } else { second };
        return Some(format!("{mnemonic} {}, {}", list(0, 2, to), whole(5, from)));
    }
    if operation == 0x15 && size != 0 && low(0x22) == 0 {
        let mnemonic = if low(1) == 0 { "sunpk" } else { "uunpk" };
        let (to, from) = (ELEMENTS[size], ELEMENTS[size - 1]);
        return Some(format!(
            "{mnemonic} {}, {}",
            list(0, 4, to),
            list(5, 2, from)
        ));
    }
    if (operation == 0x16 || operation == 0x17 && size == 0) && low(0x61) == 0 {
        let mnemonic = if low(2) == 0 { "zip" } else { "uzp" };
        let element = if operation == 0x17 {
            'q'
        } else {
            ELEMENTS[size]
        };
        return Some(format!(
            "{mnemonic} {}, {}",
            list(0, 4, element),
            list(5, 4, element)
        ));
    }

    // A group from a group of the same size.
    let count = if operation & 0x10 == 0 { 2 } else { 4 };
    let second = low(0x20) != 0;
    let mnemonic = match (size, operation & 15) {
        (0, 1) if second => "fcvtzu",
        (0, 1) => "fcvtzs",
        (0, 2) if second => "ucvtf",
        (0, 2) => "scvtf",
        (2, 0x8) if !second => "frintn",
        (2, 0x9) if !second => "frintp",
        (2, 0xa) if !second => "frintm",
        (2, 0xc) if !second => "frinta",
        _ => return None,
    };
    // The low bits of both numbers are zero, without the one that selects.
    if low((count - 1) | ((count - 1) & 2) << 5) != 0 {
        return None;
    }
    Some(format!(
        "{mnemonic} {}, {}",
        list(0, count, 's'),
        list(5, count, 's')
    ))
}

/// Loads and stores of a group with a predicate as counter.
fn memory(word: u32) -> Option<String> {
    if word & 0x0080_0000 != 0 {
        return None;
    }
    let strided = word & (1 << 24) != 0;
    let immediate = word & (1 << 22) != 0;
    let count = if word & 0x8000 == 0 { 2 } else { 4 };
    let size = ((word >> 13) & 3) as usize;
    let element = ELEMENTS[size];
    let (first, stride, temporal, clear) = match (strided, count) {
        (false, _) => (word & 31 & !(count - 1), 1, word & 1 == 0, (count - 1) & 2),
        // The members are in one half of the registers, sixteen in all.
        (true, 2) => (word & 0x17, 8, word & 8 == 0, 0),
        (true, _) => (word & 0x13, 4, word & 8 == 0, 4),
    };
    if word & clear != 0 || (immediate && word & (1 << 20) != 0) {
        return None;
    }
    let operation = match (word & (1 << 21) != 0, temporal) {
        (false, true) => "ld1",
        (false, false) => "ldnt1",
        (true, true) => "st1",
        (true, false) => "stnt1",
    };
    let suffix = ['b', 'h', 'w', 'd'][size];
    let zeroing = if operation.starts_with("ld") {
        "/z"
    } else {
        ""
    };
    let list = if stride == 1 {
        vector_list(first, count as usize, element)
    } else {
        strided_list(first, count, stride, element)
    };
    let predicate = 8 + ((word >> 10) & 7);
    let base = scalar_base(word);
    let index = (word >> 16) & 31;
    let address = if immediate {
        immediate_address(&base, signed_index(index) * count as i32, ", mul vl")
    } else {
        let index = match index {
            31 => "xzr".into(),
            index => format!("x{index}"),
        };
        match size {
            0 => format!("{base}, {index}"),
            _ => format!("{base}, {index}, lsl #{size}"),
        }
    };
    Some(format!(
        "{operation}{suffix} {{ {list} }}, pn{predicate}{zeroing}, [{address}]"
    ))
}

fn strided_list(first: u32, count: u32, stride: u32, element: char) -> String {
    let mut list = format!("z{first}.{element}");
    for member in 1..count {
        let _ = write!(list, ", z{}.{element}", first + member * stride);
    }
    list
}

/// Two or four rows or columns of a tile, to or from a group.
fn tile_move(word: u32) -> Option<String> {
    if word & 0xff3d_1800 != 0xc004_0000 {
        return None;
    }
    let to_vectors = word & (1 << 17) != 0;
    let count = if word & 0x400 == 0 { 2 } else { 4 };
    let size = (word >> 22) & 3;
    let element = ELEMENTS[size as usize];
    let (slice, vectors, zeroing, clear) = if to_vectors {
        (word >> 5, 0, word & 0x200 != 0, 0x100 | (count - 1))
    } else {
        (word, 5, false, 0x18 | (count - 1) << 5)
    };
    // The tile number and the number of the first slice share a field of three
    // bits. Four slices need one bit less while there is a slice number.
    let bits = if count == 4 && size < 3 { 2 } else { 3 };
    let field = slice & 7;
    if word & clear != 0 || field >> bits != 0 {
        return None;
    }
    let index_bits = bits - size;
    let tile = field >> index_bits;
    let start = (field & ((1 << index_bits) - 1)) * count;
    let direction = if word & 0x8000 == 0 { 'h' } else { 'v' };
    let selector = 12 + ((word >> 13) & 3);
    let slices = format!(
        "za{tile}{direction}.{element}[w{selector}, {start}:{}]",
        start + count - 1
    );
    let list = group(word, vectors, count, element);
    Some(match (to_vectors, zeroing) {
        (false, _) => format!("mov {slices}, {list}"),
        (true, false) => format!("mov {list}, {slices}"),
        (true, true) => format!("movaz {list}, {slices}"),
    })
}

/// Slices of ZA as an array, to or from a group.
fn array_move(word: u32) -> Option<String> {
    let count = if word & 0x400 == 0 { 2 } else { 4 };
    // Bit 9 belongs to the vectors in one direction and clears ZA in the other.
    let (slices, vectors, mnemonic, clear) = match (word & 0xffff_9800, word & 0x200) {
        (0xc004_0800, _) => (word, 5, "mov", 0x18 | (count - 1) << 5),
        (0xc006_0800, 0) => (word >> 5, 0, "mov", 0x100 | (count - 1)),
        (0xc006_0800, _) => (word >> 5, 0, "movaz", 0x100 | (count - 1)),
        _ => return None,
    };
    if word & clear != 0 {
        return None;
    }
    let za = format!(
        "za.d[w{}, {}, vgx{count}]",
        8 + ((word >> 13) & 3),
        slices & 7
    );
    let list = group(word, vectors, count, 'd');
    Some(if vectors == 5 {
        format!("{mnemonic} {za}, {list}")
    } else {
        format!("{mnemonic} {list}, {za}")
    })
}

/// `zero` of slices of ZA in one, two or four parts of the array.
fn array_zero(word: u32) -> Option<String> {
    let (slices, count) = match word & 0xffff_9ff8 {
        0xc00c_0000 => (One, 2),
        0xc00e_0000 => (One, 4),
        0xc00c_8000 => (Two, 1),
        0xc00d_0000 => (Two, 2),
        0xc00d_8000 => (Two, 4),
        0xc00e_8000 => (Four, 1),
        0xc00f_0000 => (Four, 2),
        0xc00f_8000 => (Four, 4),
        _ => return None,
    };
    let offset = offset_bits(slices, count);
    (word & 7 < 1 << offset).then(|| format!("zero {}", array(word, 'd', slices, offset, count)))
}
