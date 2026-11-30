//! Fixed-width screen-body exports compatible with the observed HIEW layout.

use crate::codepage::encode_cp437;

pub const MAX_SCREEN_CELLS: usize = 256 * 1024;
pub const MAX_SCREEN_BYTES: usize = 1024 * 1024;

/// Encode visible body rows without the title, function keys, or left gutter.
///
/// Each input character represents one cell. Rows are clipped or padded to
/// `columns`; an unrepresentable cell becomes a space.
pub fn encode_body(
    columns: usize,
    rows: impl ExactSizeIterator<Item = impl IntoIterator<Item = char>>,
) -> Result<Vec<u8>, &'static str> {
    let height = rows.len();
    if columns == 0 || height == 0 || columns.saturating_mul(height) > MAX_SCREEN_CELLS {
        return Err("The current screen body is empty or too large to export");
    }

    let mut output = Vec::with_capacity((columns + 2) * height);
    for row in rows {
        let end = output.len() + columns;
        output.extend(row.into_iter().take(columns).map(|character| {
            match character {
                '⌂' => 0x7f,
                ch => encode_cp437(ch)
                    .filter(|byte| *byte >= 0x20 && *byte != 0x7f)
                    .unwrap_or(b' '),
            }
        }));
        output.resize(end, b' ');
        output.extend_from_slice(b"\r\n");
    }
    Ok(output)
}
