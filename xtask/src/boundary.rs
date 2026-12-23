//! The core and the frontends know no cartridge format. The plugin
//! `plugins/nes-cartridge` has all of it, behind the extension points of
//! ADR 0015.

use std::fs;
use std::path::{Path, PathBuf};

use crate::Result;

/// The code that every file format plugin shares.
const SOURCES: [&str; 4] = [
    "crates/hiewbie-core/src",
    "crates/hiewbie/src",
    "crates/hiewbie-web/src",
    "web",
];

/// Words of a name or a text that belong to the plugin.
const WORDS: [&str; 9] = [
    "2a03",
    "cnrom",
    "famicom",
    "ines",
    "nametable",
    "nes",
    "nes2a03",
    "nrom",
    "uxrom",
];

/// Refuse NES code outside the plugin. Tests may load the plugin and name it.
pub(crate) fn check_nes(root: &Path) -> Result<()> {
    let mut found = Vec::new();
    for source in SOURCES {
        scan(root, Path::new(source), &mut found)?;
    }
    if found.is_empty() {
        return Ok(());
    }
    Err(format!(
        "NES support belongs to plugins/nes-cartridge, not to the core or a frontend:\n{}",
        found.join("\n")
    )
    .into())
}

fn scan(root: &Path, path: &Path, found: &mut Vec<String>) -> Result<()> {
    let mut entries = fs::read_dir(root.join(path))?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path: PathBuf = path.join(entry.file_name());
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "tests" || name.ends_with("tests.rs") {
            continue;
        }
        if entry.file_type()?.is_dir() {
            scan(root, &path, found)?;
            continue;
        }
        // The same text on every host.
        let shown = path.display().to_string().replace('\\', "/");
        if has_word(&name) {
            found.push(shown.clone());
        }
        if [".rs", ".mjs", ".css", ".html"]
            .iter()
            .any(|kind| name.ends_with(kind))
        {
            let text = fs::read_to_string(root.join(&path))?;
            let lines = text.lines().enumerate().filter(|(_, line)| has_word(line));
            found.extend(lines.map(|(at, line)| format!("{shown}:{}: {}", at + 1, line.trim())));
        }
    }
    Ok(())
}

/// Whether the text has one of the words, also inside `snake_case` and
/// `CamelCase` names.
fn has_word(text: &str) -> bool {
    let is_word = |word: &str| WORDS.iter().any(|known| word.eq_ignore_ascii_case(known));
    text.split(|character: char| !character.is_ascii_alphanumeric())
        .any(|word| {
            let mut start = 0;
            let bytes = word.as_bytes();
            let mut camel = false;
            for at in 1..bytes.len() {
                if bytes[at].is_ascii_uppercase() && bytes[at - 1].is_ascii_lowercase() {
                    camel |= is_word(&word[start..at]);
                    start = at;
                }
            }
            camel || is_word(&word[start..]) || is_word(word)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_core_and_the_frontends_have_no_nes_code() {
        check_nes(&crate::workspace_root().unwrap()).unwrap();
    }

    #[test]
    fn returning_nes_code_is_found_by_file_and_line() {
        let root = tempfile::tempdir().unwrap();
        for source in SOURCES {
            fs::create_dir_all(root.path().join(source)).unwrap();
        }
        let core = root.path().join(SOURCES[0]);
        fs::write(core.join("lib.rs"), "fn lines() {}\nenum F { Nes }\n").unwrap();
        fs::write(core.join("nes_tests.rs"), "fn nes() {}\n").unwrap();
        fs::create_dir(core.join("formats")).unwrap();
        fs::write(core.join("formats/nes.rs"), "").unwrap();
        let error = check_nes(root.path()).unwrap_err().to_string();
        let found: Vec<_> = error.lines().skip(1).collect();
        assert_eq!(
            found,
            [
                "crates/hiewbie-core/src/formats/nes.rs",
                "crates/hiewbie-core/src/lib.rs:2: enum F { Nes }",
            ]
        );
    }

    #[test]
    fn words_are_found_inside_names() {
        for text in [
            "Nes2a03",
            "nes_header",
            "BinaryFormat::Nes",
            "NesHeader",
            "--nes-tile",
            "arch 2A03",
            "iNES",
        ] {
            assert!(has_word(text), "{text}");
        }
        for text in ["lines", "SectionNameTable", "Business", "nest", "nesting"] {
            assert!(!has_word(text), "{text}");
        }
    }
}
