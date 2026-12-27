//! The differences from HIEW 8.63 that its user notices, for the built-in Help.
//!
//! `differences.txt` comes from `docs/ux-deviations.md`, where the owner decided
//! each of them. A test keeps the two the same.

/// One line for each difference: its ID, the part of the program, the text and
/// the reason, with a tab between them.
const LIST: &str = include_str!("differences.txt");
/// The widest row, so that a Help window of 80 columns shows it complete.
const COLUMNS: usize = 64;

#[derive(Clone, Copy)]
struct Difference {
    id: &'static str,
    area: &'static str,
    text: &'static str,
    reason: &'static str,
}

fn all() -> impl Iterator<Item = Difference> {
    LIST.lines().filter_map(|line| {
        let mut fields = line.split('\t');
        Some(Difference {
            id: fields.next()?,
            area: fields.next()?,
            text: fields.next()?,
            reason: fields.next()?,
        })
    })
}

impl Difference {
    /// Whether each word of the filter is in the entry.
    fn matches(&self, filter: &str) -> bool {
        let entry = [self.id, self.area, self.text, self.reason]
            .join(" ")
            .to_lowercase();
        filter
            .to_lowercase()
            .split_whitespace()
            .all(|word| entry.contains(word))
    }
}

fn wrap(text: &str, indent: &str, rows: &mut Vec<String>) {
    let mut row = String::new();
    for word in text.split_whitespace() {
        let length = row.chars().count() + word.chars().count() + 1;
        if !row.is_empty() && length > COLUMNS {
            rows.push(std::mem::take(&mut row));
        }
        row.push_str(if row.is_empty() { indent } else { " " });
        row.push_str(word);
    }
    rows.push(row);
}

/// The rows of Help for the entries that match, and the number of these entries.
pub(super) fn rows(filter: &str) -> (Vec<String>, usize) {
    let mut rows = Vec::new();
    let mut area = "";
    let mut count = 0;
    for difference in all().filter(|difference| difference.matches(filter)) {
        if area != difference.area {
            if !area.is_empty() {
                rows.push(String::new());
            }
            area = difference.area;
            rows.push(format!("--- {area} ---"));
        }
        rows.push(String::new());
        wrap(difference.text, "", &mut rows);
        wrap(&format!("Why: {}", difference.reason), "  ", &mut rows);
        rows.push(format!("  {}", difference.id));
        count += 1;
    }
    if count == 0 {
        rows.push("No difference has these words.".into());
    }
    (rows, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREAS: [&str; 11] = [
        "Files",
        "Saving",
        "Search and Goto",
        "Hex",
        "Code",
        "ARM",
        "Headers",
        "Names",
        "Windows",
        "Macros",
        "Extensions",
    ];

    /// The `In Help` paragraphs of the register, in the order of [`AREAS`].
    fn register() -> String {
        let register = include_str!("../../../../docs/ux-deviations.md");
        let mut lines = Vec::new();
        for entry in register.split("\n#").skip(1) {
            let (heading, body) = entry.split_once('\n').unwrap();
            let Some(start) = body.find("**In Help**, ") else {
                continue;
            };
            let id = heading.trim_start_matches('#').trim();
            let decision = body.split("**").nth(1).unwrap();
            assert!(
                ["Approved", "Accepted", "Decided"]
                    .iter()
                    .any(|word| decision.starts_with(word)),
                "{id} is not approved: {decision}"
            );
            let paragraph = body[start..].split("\n\n").next().unwrap();
            let text = paragraph.split_whitespace().collect::<Vec<_>>().join(" ");
            let text = text.strip_prefix("**In Help**, ").unwrap();
            let (area, text) = text.split_once(": ").unwrap();
            let (text, reason) = text.split_once(" *Why:* ").unwrap();
            let place = AREAS.iter().position(|known| *known == area);
            let place = place.unwrap_or_else(|| panic!("{id} has the unknown area {area}"));
            for text in [text, reason] {
                assert!(text.ends_with('.') && text.len() <= 200, "{id}: {text}");
                // The terminal shows the text as it is.
                assert!(
                    !text.contains(['`', '\t']) && text.is_ascii(),
                    "{id}: {text}"
                );
            }
            lines.push((place, format!("{id}\t{area}\t{text}\t{reason}\n")));
        }
        lines.sort_by_key(|&(place, _)| place);
        lines.into_iter().map(|(_, line)| line).collect()
    }

    #[test]
    fn the_list_of_help_is_the_one_of_the_register() {
        let register = register();
        if std::env::var_os("HIEWBIE_UPDATE_DIFFERENCES").is_some() {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/terminal/differences.txt");
            std::fs::write(path, &register).unwrap();
        } else {
            assert_eq!(LIST, register, "run it with HIEWBIE_UPDATE_DIFFERENCES=1");
        }
        assert!(register.lines().count() > 50);
    }

    #[test]
    fn rows_fit_the_window_and_a_filter_needs_every_word() {
        let (every, count) = rows("");
        assert_eq!(count, all().count());
        assert!(every.iter().all(|row| row.chars().count() <= COLUMNS));
        assert_eq!(
            every.iter().filter(|row| row.starts_with("--- ")).count(),
            11
        );
        let (found, count) = rows("CRASH draft");
        assert_eq!(count, 1);
        assert!(found.contains(&"  SPILL-02".to_owned()), "{found:?}");
        assert_eq!(rows("dec-33").1, 1);
        assert_eq!(
            rows("no such words"),
            (vec!["No difference has these words.".into()], 0)
        );
    }
}
