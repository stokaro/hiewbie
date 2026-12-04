use super::{AssemblyError, Gpr, gpr, operand_count};

const UPDATE_OPERATIONS: [&str; 8] = ["add", "clr", "eor", "set", "smax", "smin", "umax", "umin"];

pub(super) fn encode(mnemonic: &str, operands: &[&str]) -> Option<Result<u32, AssemblyError>> {
    if let Some((suffix, pair)) = strip_compare(mnemonic) {
        let (suffix, narrow) = strip_size(suffix);
        let (ordering, unprivileged) = suffix
            .strip_suffix('t')
            .map_or((suffix, false), |ordering| (ordering, true));
        if narrow.is_some() && (pair || unprivileged) {
            return None;
        }
        let order = ordering_bits(ordering)?;
        return Some(compare_swap(operands, pair, unprivileged, narrow, order));
    }

    let (operation, mode, store, suffix) = update_operation(mnemonic)?;
    let (ordering, narrow) = strip_size(suffix);
    if narrow.is_some() && mode != UpdateMode::Lse {
        return None;
    }
    let order = ordering_bits(ordering)?;
    if store && order & 2 != 0 {
        // Store-only aliases exist for relaxed and release orderings.
        return None;
    }
    Some(update(operands, operation, mode, store, narrow, order))
}

fn strip_compare(mnemonic: &str) -> Option<(&str, bool)> {
    if let Some(suffix) = mnemonic.strip_prefix("casp") {
        Some((suffix, true))
    } else {
        mnemonic.strip_prefix("cas").map(|suffix| (suffix, false))
    }
}

fn strip_size(suffix: &str) -> (&str, Option<u32>) {
    if let Some(order) = suffix.strip_suffix('b') {
        (order, Some(0))
    } else if let Some(order) = suffix.strip_suffix('h') {
        (order, Some(1))
    } else {
        (suffix, None)
    }
}

fn ordering_bits(suffix: &str) -> Option<u32> {
    match suffix {
        "" => Some(0),
        "l" => Some(1),
        "a" => Some(2),
        "al" => Some(3),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UpdateMode {
    Lse,
    Unprivileged,
    Quadword,
}

fn update_operation(mnemonic: &str) -> Option<(u32, UpdateMode, bool, &str)> {
    for (name, operation) in [("ldclrp", 1), ("ldsetp", 3), ("swpp", 8)] {
        if let Some(suffix) = mnemonic.strip_prefix(name) {
            return Some((operation, UpdateMode::Quadword, false, suffix));
        }
    }
    if let Some(suffix) = mnemonic.strip_prefix("swpt") {
        return Some((8, UpdateMode::Unprivileged, false, suffix));
    }
    if let Some(suffix) = mnemonic.strip_prefix("swp") {
        return Some((8, UpdateMode::Lse, false, suffix));
    }
    let (stem, mode, store) = if let Some(stem) = mnemonic.strip_prefix("ldt") {
        (stem, UpdateMode::Unprivileged, false)
    } else if let Some(stem) = mnemonic.strip_prefix("stt") {
        (stem, UpdateMode::Unprivileged, true)
    } else if let Some(stem) = mnemonic.strip_prefix("ld") {
        (stem, UpdateMode::Lse, false)
    } else {
        (mnemonic.strip_prefix("st")?, UpdateMode::Lse, true)
    };
    let (operation, suffix) = UPDATE_OPERATIONS
        .iter()
        .enumerate()
        .find_map(|(index, name)| stem.strip_prefix(name).map(|suffix| (index as u32, suffix)))?;
    if mode == UpdateMode::Unprivileged && !matches!(operation, 0 | 1 | 3) {
        return None;
    }
    Some((operation, mode, store, suffix))
}

fn update(
    operands: &[&str],
    operation: u32,
    mode: UpdateMode,
    store: bool,
    narrow: Option<u32>,
    order: u32,
) -> Result<u32, AssemblyError> {
    let (first, second, memory) = match (store, operands) {
        (true, [source, memory]) => (gpr(source)?.plain()?, 31, *memory),
        (false, [first, second, memory]) => {
            let first = gpr(first)?.plain()?;
            (first, first.matching_data_index(second)?, *memory)
        }
        _ => return operand_count(),
    };
    let base = match mode {
        UpdateMode::Lse => 0x3820_0000 | (transfer_size(first, narrow)? << 30),
        UpdateMode::Unprivileged => 0x1920_0400 | (u32::from(first.wide) << 30),
        UpdateMode::Quadword => {
            if !first.wide || first.index == 31 || second == 31 {
                return Err(AssemblyError::UnsupportedForm(
                    "LSE128 requires numbered X registers",
                ));
            }
            if first.index == second {
                return Err(AssemblyError::UnsupportedForm(
                    "LSE128 requires distinct data registers",
                ));
            }
            0x1920_0000
        }
    };
    // LSE128 names Rt first. A normal read-modify-write names Rs first.
    let (rs, rt) = if mode == UpdateMode::Quadword {
        (second, first.index)
    } else {
        (first.index, second)
    };
    Ok(base | (order << 22) | (rs << 16) | (operation << 12) | (memory_base(memory)? << 5) | rt)
}

fn compare_swap(
    operands: &[&str],
    pair: bool,
    unprivileged: bool,
    narrow: Option<u32>,
    order: u32,
) -> Result<u32, AssemblyError> {
    let (compare, replacement, memory) = match (pair, operands) {
        (false, [compare, replacement, memory]) => {
            (gpr(compare)?.plain()?, gpr(replacement)?.plain()?, *memory)
        }
        (true, [compare, compare_next, replacement, replacement_next, memory]) => (
            pair_first(compare, compare_next)?,
            pair_first(replacement, replacement_next)?,
            *memory,
        ),
        _ => return operand_count(),
    };
    compare.same_width(replacement)?;
    let base = if unprivileged {
        if !compare.wide {
            return Err(AssemblyError::UnsupportedForm(
                "Unprivileged compare-and-swap requires X registers",
            ));
        }
        if pair { 0x4980_7c00 } else { 0xc980_7c00 }
    } else if pair {
        0x0820_7c00 | (u32::from(compare.wide) << 30)
    } else {
        0x08a0_7c00 | (transfer_size(compare, narrow)? << 30)
    };
    Ok(base
        | ((order & 2) << 21)
        | ((order & 1) << 15)
        | (compare.index << 16)
        | (memory_base(memory)? << 5)
        | replacement.index)
}

fn pair_first(first: &str, next: &str) -> Result<Gpr, AssemblyError> {
    let first = gpr(first)?.plain()?;
    let next = first.matching_data_index(next)?;
    if first.index & 1 != 0 || next != first.index + 1 {
        return Err(AssemblyError::UnsupportedForm(
            "Compare-and-swap pairs require an even register and its successor",
        ));
    }
    Ok(first)
}

fn transfer_size(register: Gpr, narrow: Option<u32>) -> Result<u32, AssemblyError> {
    if narrow.is_some() && register.wide {
        return Err(AssemblyError::UnsupportedForm(
            "Byte and halfword atomic operations require W registers",
        ));
    }
    Ok(narrow.unwrap_or(2 + u32::from(register.wide)))
}

fn memory_base(memory: &str) -> Result<u32, AssemblyError> {
    let base = memory
        .strip_prefix('[')
        .and_then(|memory| memory.strip_suffix(']'))
        .filter(|memory| !memory.contains(','))
        .ok_or(AssemblyError::Syntax(
            "Atomic operations require a base register with no displacement or writeback",
        ))?;
    Ok(gpr(base.trim())?.address()?.index)
}
