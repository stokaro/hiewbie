//! SVE bitwise shifts with immediate, same-width, and wide register counts.

const ELEMENTS: [char; 4] = ['b', 'h', 's', 'd'];
const VECTOR_SHIFTS: [Option<&str>; 8] = [
    Some("asr"),
    Some("lsr"),
    None,
    Some("lsl"),
    Some("asrr"),
    Some("lsrr"),
    None,
    Some("lslr"),
];
const PREDICATED_IMMEDIATE_SHIFTS: [Option<&str>; 16] = [
    Some("asr"),
    Some("lsr"),
    None,
    Some("lsl"),
    Some("asrd"),
    None,
    Some("sqshl"),
    Some("uqshl"),
    None,
    None,
    None,
    None,
    Some("srshr"),
    Some("urshr"),
    None,
    Some("sqshlu"),
];

pub(super) fn decode(word: u32, render: bool) -> Option<Result<String, &'static str>> {
    match word & 0xff20_f000 {
        0x0420_8000 => Some(unpredicated_vector(word, render)),
        0x0420_9000 => Some(unpredicated_immediate(word, render)),
        0x0400_8000 | 0x0400_9000 => Some(predicated(word, render)),
        _ => None,
    }
}

fn unpredicated_vector(word: u32, render: bool) -> Result<String, &'static str> {
    let mnemonic = vector_shift(((word >> 10) & 3) as usize)?;
    let element = wide_shift_arrangement(word)?;
    if !render {
        return Ok(String::new());
    }
    let destination = word & 31;
    let input = (word >> 5) & 31;
    let counts = (word >> 16) & 31;
    Ok(format!(
        "{mnemonic} z{destination}.{element}, z{input}.{element}, z{counts}.d"
    ))
}

fn unpredicated_immediate(word: u32, render: bool) -> Result<String, &'static str> {
    let mnemonic = vector_shift(((word >> 10) & 3) as usize)?;
    let encoded = (((word >> 22) & 3) << 5) | ((word >> 16) & 31);
    let (element, amount) = shift_immediate(mnemonic, encoded)?;
    if !render {
        return Ok(String::new());
    }
    let destination = word & 31;
    let input = (word >> 5) & 31;
    Ok(format!(
        "{mnemonic} z{destination}.{element}, z{input}.{element}, #{amount}"
    ))
}

fn predicated(word: u32, render: bool) -> Result<String, &'static str> {
    let destination = word & 31;
    let predicate = (word >> 10) & 7;
    let opcode = ((word >> 16) & 31) as usize;
    if opcode < 16 {
        let mnemonic = PREDICATED_IMMEDIATE_SHIFTS[opcode]
            .ok_or("reserved predicated SVE immediate shift opcode")?;
        let encoded = (((word >> 22) & 3) << 5) | ((word >> 5) & 31);
        let (element, amount) = shift_immediate(mnemonic, encoded)?;
        if !render {
            return Ok(String::new());
        }
        return Ok(format!(
            "{mnemonic} z{destination}.{element}, p{predicate}/m, z{destination}.{element}, #{amount}"
        ));
    }
    let operation = opcode & 7;
    let (element, count_element) = if opcode < 24 {
        let element = ELEMENTS[((word >> 22) & 3) as usize];
        (element, element)
    } else {
        if operation >= 4 {
            return Err("reserved reversed SVE wide shift opcode");
        }
        (wide_shift_arrangement(word)?, 'd')
    };
    let mnemonic = vector_shift(operation)?;
    if !render {
        return Ok(String::new());
    }
    let counts = (word >> 5) & 31;
    Ok(format!(
        "{mnemonic} z{destination}.{element}, p{predicate}/m, z{destination}.{element}, z{counts}.{count_element}"
    ))
}

fn vector_shift(operation: usize) -> Result<&'static str, &'static str> {
    VECTOR_SHIFTS[operation].ok_or("reserved SVE shift opcode")
}

fn wide_shift_arrangement(word: u32) -> Result<char, &'static str> {
    let size = ((word >> 22) & 3) as usize;
    if size == 3 {
        return Err("SVE wide shift requires sub-doubleword elements");
    }
    Ok(ELEMENTS[size])
}

fn shift_immediate(mnemonic: &str, encoded: u32) -> Result<(char, u32), &'static str> {
    if encoded < 8 {
        return Err("reserved SVE immediate shift element size");
    }
    // The highest set bit selects the element width. Left and right shifts
    // use opposite offsets into that width, so only left shifts can encode zero.
    let log_width = encoded.ilog2();
    let width = 1 << log_width;
    let amount = if matches!(mnemonic, "lsl" | "sqshl" | "uqshl" | "sqshlu") {
        encoded - width
    } else {
        2 * width - encoded
    };
    Ok((ELEMENTS[(log_width - 3) as usize], amount))
}
