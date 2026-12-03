//! FEAT_FP8 conversion encodings from Arm DDI0602, 2025-03.

use super::a64_sve_memory::vector_list;

const RESERVED: &str = "reserved AArch64 FP8 conversion encoding";

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    match word >> 24 {
        0x0e | 0x2e | 0x4e | 0x6e => advanced_simd(word, render),
        0x65 => scalable_vectors(word, render),
        0xc1 => streaming_vectors(word, render),
        _ => None,
    }
}

fn advanced_simd(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    let wide = word & (1 << 30) != 0;
    let size = ((word >> 22) & 3) as usize;
    let destination = word & 31;
    let source = (word >> 5) & 31;
    if word & 0xbf3f_fc00 == 0x2e21_7800 {
        let name = ["f1cvtl", "f2cvtl", "bf1cvtl", "bf2cvtl"][size];
        let (suffix, source_width) = if wide { ("2", 16) } else { ("", 8) };
        return rendered(render, || {
            format!("{name}{suffix} v{destination}.8h, v{source}.{source_width}b")
        });
    }
    if word & 0xbf20_fc00 != 0x0e00_f400 {
        return None;
    }
    let (name, destination_width, lane) = match (size, wide) {
        (0, false) => ("fcvtn", 8, "4s"),
        (0, true) => ("fcvtn2", 16, "4s"),
        (1, false) => ("fcvtn", 8, "4h"),
        (1, true) => ("fcvtn", 16, "8h"),
        _ => return Some(Err(RESERVED)),
    };
    let second = (word >> 16) & 31;
    rendered(render, || {
        format!("{name} v{destination}.{destination_width}b, v{source}.{lane}, v{second}.{lane}")
    })
}

fn scalable_vectors(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    let destination = word & 31;
    let source = (word >> 5) & 31;
    let selector = ((word >> 10) & 3) as usize;
    if word & 0xfffe_f000 == 0x6508_3000 {
        let name = ["f1cvt", "f2cvt", "bf1cvt", "bf2cvt"][selector];
        let suffix = if word & (1 << 16) != 0 { "lt" } else { "" };
        return rendered(render, || {
            format!("{name}{suffix} z{destination}.h, z{source}.b")
        });
    }
    match word & 0xffff_f000 {
        0x650a_3000 if source.is_multiple_of(2) => {
            let (name, lane) = [
                ("fcvtn", 'h'),
                ("fcvtnb", 's'),
                ("bfcvtn", 'h'),
                ("fcvtnt", 's'),
            ][selector];
            narrow_vector_group(render, name, destination, source, 2, lane)
        }
        0x650a_3000 | 0x650b_3000 => Some(Err(RESERVED)),
        _ => None,
    }
}

fn streaming_vectors(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    let destination = word & 31;
    let source = (word >> 5) & 31;
    if word & 0xff3f_fc00 == 0xc126_e000 {
        let name = ["f1cvt", "bf1cvt", "f2cvt", "bf2cvt"][((word >> 22) & 3) as usize];
        let suffix = if destination & 1 != 0 { "l" } else { "" };
        return rendered(render, || {
            let group = vector_list(destination & !1, 2, 'h');
            format!("{name}{suffix} {{ {group} }}, z{source}.b")
        });
    }
    if word & 0xffbf_fc00 == 0xc124_e000 {
        if !source.is_multiple_of(2) {
            return Some(Err(RESERVED));
        }
        let name = if word & (1 << 22) != 0 {
            "bfcvt"
        } else {
            "fcvt"
        };
        return narrow_vector_group(render, name, destination, source, 2, 'h');
    }
    if word & 0xffff_fc00 == 0xc134_e000 {
        if source & 2 != 0 {
            return Some(Err(RESERVED));
        }
        let name = if source & 1 != 0 { "fcvtn" } else { "fcvt" };
        return narrow_vector_group(render, name, destination, source & !3, 4, 's');
    }
    None
}

fn narrow_vector_group(
    render: bool,
    name: &str,
    destination: u32,
    source: u32,
    count: usize,
    lane: char,
) -> Option<Result<String, &'static str>> {
    rendered(render, || {
        let group = vector_list(source, count, lane);
        format!("{name} z{destination}.b, {{ {group} }}")
    })
}

fn rendered(render: bool, format: impl FnOnce() -> String) -> Option<Result<String, &'static str>> {
    Some(Ok(if render { format() } else { String::new() }))
}
