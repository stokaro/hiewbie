//! `hemkeys.ini`: F11 and a letter run one entry of the list. HIEW 8.63 reads
//! the file in its HEM folder. Hiewbie reads the same format in the folder of
//! the plugins too.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::Path;

use super::super::escaped_text;
use super::catalog::{BUNDLED_ROWS, Entries, Row, rows};

const FILE: &str = "hemkeys.ini";
const MAX_BYTES: u64 = 64 * 1024;

/// One line of a file: the letter, and the beginning of a file name.
#[derive(Debug, Eq, PartialEq)]
struct Entry {
    line: usize,
    letter: char,
    name: String,
}

/// The letters for the HEM modules and for the plugins.
#[derive(Default)]
pub(in super::super) struct Letters {
    hem: Vec<Entry>,
    plugins: Vec<Entry>,
    /// What is wrong with a file or a line.
    problems: Vec<String>,
}

impl Letters {
    pub(super) fn read(hem: Option<&Path>, plugins: Option<&Path>) -> Self {
        let mut problems = Vec::new();
        let mut read = |folder: Option<&Path>| {
            let Some(folder) = folder else {
                return Vec::new();
            };
            let mut bytes = Vec::new();
            let result = File::open(folder.join(FILE))
                .and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes));
            match result {
                Ok(_) if bytes.len() as u64 > MAX_BYTES => {
                    problems.push(format!("{FILE}: larger than {MAX_BYTES} bytes"));
                    Vec::new()
                }
                Ok(_) => parse(&String::from_utf8_lossy(&bytes), &mut problems),
                Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
                Err(error) => {
                    problems.push(format!("{FILE}: {error}"));
                    Vec::new()
                }
            }
        };
        let hem = read(hem);
        let plugins = read(plugins);
        Self {
            hem,
            plugins,
            problems,
        }
    }

    /// The letter of each row, and what is wrong with the files. The first
    /// file whose name begins with the text gets the letter. A letter belongs to one
    /// row, and a row has one letter.
    pub(super) fn assign(&self, entries: &Entries<'_>) -> (Vec<(Row, char)>, Vec<String>) {
        let rows = rows(entries, true);
        let mut given: Vec<(Row, char)> = Vec::new();
        let mut problems = self.problems.clone();
        for (lines, hem) in [(&self.hem, true), (&self.plugins, false)] {
            for entry in lines {
                let row = rows.iter().copied().find(|&row| {
                    matches!(row, Row::Hem(_)) == hem
                        && file_name(entries, row).is_some_and(|name| starts(&name, &entry.name))
                });
                let problem = match row {
                    None => format!("no file begins with {}", escaped_text(&entry.name)),
                    Some(row)
                        if given
                            .iter()
                            .any(|&(taken, letter)| taken == row || letter == entry.letter) =>
                    {
                        "Key collision".into()
                    }
                    Some(row) => {
                        given.push((row, entry.letter));
                        continue;
                    }
                };
                problems.push(format!("{FILE} (line {}): {problem}", entry.line));
            }
        }
        (given, problems)
    }
}

/// The file of a row that can have a letter.
fn file_name(entries: &Entries<'_>, row: Row) -> Option<String> {
    let path = match row {
        Row::Catalog(index) if index < BUNDLED_ROWS => None,
        Row::Catalog(index) => entries.discovery.path(entries.catalog.id(index)?),
        Row::Unloaded(index) => entries.discovery.unloaded.get(index)?.path.as_deref(),
        Row::Failure(index) => entries.discovery.failure_paths.get(index)?.as_deref(),
        Row::Hem(index) => Some(entries.hem.files.get(index)?.path.as_path()),
        Row::Native(index) => Some(entries.discovery.native.get(index)?.path.as_path()),
    };
    Some(path?.file_name()?.to_string_lossy().into_owned())
}

fn starts(name: &str, beginning: &str) -> bool {
    name.to_lowercase().starts_with(&beginning.to_lowercase())
}

fn parse(text: &str, problems: &mut Vec<String>) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut header = false;
    for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let (number, line) = (index + 1, line.trim());
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if !header {
            if !line
                .get(..8)
                .is_some_and(|start| start.eq_ignore_ascii_case("[HemKeys"))
            {
                problems.push(format!("{FILE} (line {number}): Invalid header"));
                return entries;
            }
            header = true;
            continue;
        }
        let mut characters = line.chars();
        let letter = characters
            .next()
            .filter(|letter| letter.is_ascii_graphic() && *letter != ':');
        let name = characters
            .as_str()
            .trim_start()
            .strip_prefix(':')
            .map(str::trim)
            .filter(|name| !name.is_empty());
        if let (Some(letter), Some(name)) = (letter, name) {
            entries.push(Entry {
                line: number,
                letter: letter.to_ascii_uppercase(),
                name: name.into(),
            });
        } else {
            problems.push(format!("{FILE} (line {number}): expected LETTER: FILE"));
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::{Entry, parse};

    #[test]
    fn a_file_has_a_header_and_lines_of_a_letter_and_a_name() {
        let mut problems = Vec::new();
        let text = "\u{feff}\r\n; first\r\n[HemKeys 7.45]\r\nw: FileWalker.hem\r\n\r\n  V :PEVERIFY  \n1: a b.hem";
        let entry = |line, letter, name: &str| Entry {
            line,
            letter,
            name: name.into(),
        };
        assert_eq!(
            parse(text, &mut problems),
            [
                entry(4, 'W', "FileWalker.hem"),
                entry(6, 'V', "PEVERIFY"),
                entry(7, '1', "a b.hem")
            ]
        );
        assert!(problems.is_empty());
    }

    #[test]
    fn damaged_lines_are_named_and_the_others_count() {
        let mut problems = Vec::new();
        let entries = parse(
            "[hemkeys]\nno colon\nx:\n: name\nword: name\né: name\ny: good\n",
            &mut problems,
        );
        assert_eq!(entries.len(), 1);
        assert_eq!((entries[0].letter, entries[0].line), ('Y', 7));
        assert_eq!(problems.len(), 5);
        assert_eq!(problems[0], "hemkeys.ini (line 2): expected LETTER: FILE");

        problems.clear();
        assert!(parse("\ng: GOT\n[HemKeys 7.45]\n", &mut problems).is_empty());
        assert_eq!(problems, ["hemkeys.ini (line 2): Invalid header"]);
        problems.clear();
        assert!(parse("", &mut problems).is_empty() && problems.is_empty());
    }
}
