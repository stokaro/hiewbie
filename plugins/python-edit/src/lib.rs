//! Run a Python script of the user that changes bytes of the open document.

#[cfg(target_arch = "wasm32")]
mod guest;

const MAX_ROW: usize = 120;
/// Limits of the editor for one proposal.
pub const MAX_RANGES: usize = 256;
pub const MAX_RANGE: usize = 64 * 1024;

fn cut(text: &str) -> String {
    text.chars().take(MAX_ROW).collect()
}

/// A report with only a message.
#[must_use]
pub fn failed(reason: &str) -> String {
    format!("M {}\n", cut(reason))
}

/// The changes in pieces that the editor takes.
pub fn pieces(ranges: &[(u64, Vec<u8>)]) -> Result<Vec<(u64, &[u8])>, String> {
    let pieces: Vec<_> = ranges
        .iter()
        .flat_map(|(offset, bytes)| {
            let parts = bytes.chunks(MAX_RANGE).enumerate();
            parts.map(move |(number, part)| (offset + (number * MAX_RANGE) as u64, part))
        })
        .collect();
    if pieces.len() > MAX_RANGES {
        return Err(format!(
            "the script changed {} separate places; {MAX_RANGES} are possible",
            pieces.len()
        ));
    }
    Ok(pieces)
}

/// What the script printed, and how much it changes.
#[must_use]
pub fn report(text: &[String], error: Option<&str>, changed: usize) -> String {
    let mut out = String::new();
    for row in text.iter().take(1000) {
        out.push_str(&format!("V {}\n", cut(row)));
    }
    let message = match (error, changed) {
        (Some(error), _) => cut(error),
        (None, 0) => "The script changed nothing".into(),
        (None, 1) => "The script proposes 1 byte".into(),
        (None, count) => format!("The script proposes {count} bytes"),
    };
    out.push_str(&format!("M {message}\n"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_changes_are_cut_and_too_many_are_refused() {
        let ranges = [(5, vec![1; MAX_RANGE + 1]), (200_000, vec![2])];
        let pieces = super::pieces(&ranges).unwrap();
        let places: Vec<_> = pieces.iter().map(|(at, part)| (*at, part.len())).collect();
        assert_eq!(
            places,
            [(5, MAX_RANGE), (5 + MAX_RANGE as u64, 1), (200_000, 1)]
        );
        let many: Vec<_> = (0..=MAX_RANGES as u64)
            .map(|at| (2 * at, vec![0]))
            .collect();
        assert!(
            super::pieces(&many)
                .unwrap_err()
                .contains("257 separate places")
        );
    }

    #[test]
    fn the_report_says_what_the_question_is_about() {
        let text = ["done".to_owned()];
        assert_eq!(
            report(&text, None, 3),
            "V done\nM The script proposes 3 bytes\n"
        );
        assert_eq!(report(&[], None, 0), "M The script changed nothing\n");
        assert_eq!(report(&[], Some("line 1: E"), 0), "M line 1: E\n");
    }
}
