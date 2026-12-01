//! Indexed SVE multiply, accumulate, and dot product encodings.

pub(super) fn decode(word: u32) -> Option<String> {
    if !matches!(word >> 24, 0x44 | 0x64) {
        return None;
    }

    let size = (word >> 22) & 3;
    let opcode = word & 0xff20_fc00;
    let mnemonic = match opcode {
        0x6420_0000 => "fmla",
        0x6420_0400 => "fmls",
        0x6420_2000 => "fmul",
        0x6420_0800 if size < 2 => "bfmla",
        0x6420_0c00 if size < 2 => "bfmls",
        0x6420_2800 if size < 2 => "bfmul",
        0x4420_0800 => "mla",
        0x4420_0c00 => "mls",
        0x4420_1000 => "sqrdmlah",
        0x4420_1400 => "sqrdmlsh",
        0x4420_f000 => "sqdmulh",
        0x4420_f400 => "sqrdmulh",
        0x4420_f800 => "mul",
        _ => {
            return complex(word, size)
                .or_else(|| widening(word, size))
                .or_else(|| dot(word, opcode, size));
        }
    };
    let layout = match size {
        0 | 1 => IndexLayout::Half,
        2 => IndexLayout::Word,
        _ => IndexLayout::Double,
    };
    let width = match layout {
        IndexLayout::Half => 'h',
        IndexLayout::Word => 's',
        IndexLayout::Double => 'd',
    };
    Some(render(
        word,
        mnemonic,
        (width, width),
        layout.fields(word),
        None,
    ))
}

#[derive(Clone, Copy)]
enum IndexLayout {
    Half,
    Word,
    Double,
}

impl IndexLayout {
    fn fields(self, word: u32) -> (u32, u32) {
        let field = (word >> 16) & 31;
        // The high bit of the halfword index shares the size selector.
        match self {
            Self::Half => (field & 7, ((word >> 20) & 4) | (field >> 3)),
            Self::Word => (field & 7, field >> 3),
            Self::Double => (field & 15, field >> 4),
        }
    }
}

fn complex(word: u32, size: u32) -> Option<String> {
    let (layout, float_width, dot_width, dot_source) = match size {
        2 => (IndexLayout::Word, 'h', 's', 'b'),
        3 => (IndexLayout::Double, 's', 'd', 'h'),
        _ => return None,
    };
    // Two opcode bits select a rotation of the indexed complex pair.
    let (mnemonic, widths) = match word & 0xff20_f000 {
        0x6420_1000 => ("fcmla", (float_width, float_width)),
        0x4420_6000 => ("cmla", (float_width, float_width)),
        0x4420_7000 => ("sqrdcmlah", (float_width, float_width)),
        0x4420_4000 => ("cdot", (dot_width, dot_source)),
        _ => return None,
    };
    let rotation = ((word >> 10) & 3) * 90;
    Some(render(
        word,
        mnemonic,
        widths,
        layout.fields(word),
        Some(rotation),
    ))
}

fn widening(word: u32, size: u32) -> Option<String> {
    let (layout, widths) = match size {
        2 => (IndexLayout::Word, ('s', 'h')),
        3 => (IndexLayout::Double, ('d', 's')),
        _ => return None,
    };
    let mnemonic = match (word & 0xff20_f400, size) {
        (0x4420_2000, _) => "sqdmlalb",
        (0x4420_2400, _) => "sqdmlalt",
        (0x4420_3000, _) => "sqdmlslb",
        (0x4420_3400, _) => "sqdmlslt",
        (0x4420_8000, _) => "smlalb",
        (0x4420_8400, _) => "smlalt",
        (0x4420_9000, _) => "umlalb",
        (0x4420_9400, _) => "umlalt",
        (0x4420_a000, _) => "smlslb",
        (0x4420_a400, _) => "smlslt",
        (0x4420_b000, _) => "umlslb",
        (0x4420_b400, _) => "umlslt",
        (0x4420_c000, _) => "smullb",
        (0x4420_c400, _) => "smullt",
        (0x4420_d000, _) => "umullb",
        (0x4420_d400, _) => "umullt",
        (0x4420_e000, _) => "sqdmullb",
        (0x4420_e400, _) => "sqdmullt",
        (0x6420_4000, 2) => "fmlalb",
        (0x6420_4400, 2) => "fmlalt",
        (0x6420_6000, 2) => "fmlslb",
        (0x6420_6400, 2) => "fmlslt",
        (0x6420_4000, 3) => "bfmlalb",
        (0x6420_4400, 3) => "bfmlalt",
        (0x6420_6000, 3) => "bfmlslb",
        (0x6420_6400, 3) => "bfmlslt",
        _ => return None,
    };
    let widths = if word >> 24 == 0x64 {
        ('s', 'h')
    } else {
        widths
    };
    // BF16 uses the same index layout as FP16 despite its size selector.
    let layout = if word >> 24 == 0x64 {
        IndexLayout::Word
    } else {
        layout
    };
    let (register, high_index) = layout.fields(word);
    let index = (high_index << 1) | ((word >> 11) & 1);
    Some(render(word, mnemonic, widths, (register, index), None))
}

fn dot(word: u32, opcode: u32, size: u32) -> Option<String> {
    let (mnemonic, widths, layout) = match (opcode, size) {
        (0x4420_0000, 2) => ("sdot", ('s', 'b'), IndexLayout::Word),
        (0x4420_0400, 2) => ("udot", ('s', 'b'), IndexLayout::Word),
        (0x4420_0000, 3) => ("sdot", ('d', 'h'), IndexLayout::Double),
        (0x4420_0400, 3) => ("udot", ('d', 'h'), IndexLayout::Double),
        (0x4400_c800, 2) => ("sdot", ('s', 'h'), IndexLayout::Word),
        (0x4400_cc00, 2) => ("udot", ('s', 'h'), IndexLayout::Word),
        (0x4420_1800, 2) => ("usdot", ('s', 'b'), IndexLayout::Word),
        (0x4420_1c00, 2) => ("sudot", ('s', 'b'), IndexLayout::Word),
        (0x6420_4000, 0) => ("fdot", ('s', 'h'), IndexLayout::Word),
        (0x6420_4000, 1) => ("bfdot", ('s', 'h'), IndexLayout::Word),
        _ => return None,
    };
    Some(render(word, mnemonic, widths, layout.fields(word), None))
}

fn render(
    word: u32,
    mnemonic: &str,
    (destination_width, source_width): (char, char),
    (indexed, lane): (u32, u32),
    rotation: Option<u32>,
) -> String {
    use std::fmt::Write as _;

    let destination = word & 31;
    let source = (word >> 5) & 31;
    let mut text = format!(
        "{mnemonic} z{destination}.{destination_width}, z{source}.{source_width}, z{indexed}.{source_width}[{lane}]"
    );
    if let Some(rotation) = rotation {
        let _ = write!(text, ", #{rotation}");
    }
    text
}
