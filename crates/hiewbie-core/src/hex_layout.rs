//! Shared byte geometry for the terminal and browser Hex panes.

/// Pick the largest complete Hex row. Each byte needs two digits, a separator
/// and one character cell. Six more cells cover the left margin, punctuation
/// and spacing. A narrow pane still lets the caller display a clipped byte.
///
/// The terminal reserves a fixed address field. Browser rows can have different
/// mapped or signed addresses, so check the remaining field against the actual
/// rows for each candidate stride before accepting it.
pub fn hex_row_bytes(
    columns: usize,
    address_columns: usize,
    wide: bool,
    mut addresses_fit: impl FnMut(usize, usize) -> bool,
) -> usize {
    for bytes in [32, 16, 8, 4, 2] {
        if bytes == 32 && !wide {
            continue;
        }
        if let Some(available) = columns.checked_sub(6 + 4 * bytes)
            && available >= address_columns
            && addresses_fit(bytes, available)
        {
            return bytes;
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_frontends_step_only_when_the_last_character_fits() {
        for address in [8, 16, 17] {
            for bytes in [2, 4, 8, 16, 32] {
                let columns = address + 6 + 4 * bytes;
                for wide in [false, true] {
                    let row = |n| hex_row_bytes(n, address, wide, |_, _| true);
                    assert_eq!(row(columns - 1), bytes / 2);
                    assert_eq!(row(columns), if wide { bytes } else { bytes.min(16) });
                }
            }
        }
        assert_eq!(hex_row_bytes(0, usize::MAX, true, |_, _| true), 1);
        assert_eq!(hex_row_bytes(142, 8, true, |_, cells| cells >= 9), 16);
        assert_eq!(hex_row_bytes(143, 8, true, |_, cells| cells >= 9), 32);
    }
}
