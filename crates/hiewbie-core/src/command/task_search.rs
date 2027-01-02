//! Find a command by the words of a task, and short examples of commands.

use std::cmp::Reverse;

use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use super::CommandInfo;

/// How well a command answers a query. The first variant is the best answer.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TaskMatch {
    /// The query is the ID or the name.
    Exact,
    /// The name starts with the query.
    NameStart,
    /// The query is one of the other words for the task.
    Term,
    /// Every word of the query is a word of the name.
    NameWords,
    /// Every word of the query starts a word of the name or of a term.
    AnyWords,
    /// Every word of the query means the same as a word of the name, of the ID
    /// or of a term.
    SameMeaning,
    /// The query is a part of the ID.
    IdPart,
    /// Every word of the query is somewhere in the texts of the command.
    Text,
}

/// The texts that a query is compared with.
#[derive(Clone, Copy, Debug)]
pub struct TaskText<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub terms: &'a [&'a str],
    pub description: &'a str,
}

impl From<&'static CommandInfo> for TaskText<'static> {
    fn from(info: &'static CommandInfo) -> Self {
        Self {
            id: info.id,
            name: info.name,
            terms: info.terms,
            description: info.description,
        }
    }
}

impl TaskText<'_> {
    /// Compare with the query without the case. An empty query finds nothing.
    #[must_use]
    pub fn find(&self, query: &str) -> Option<TaskMatch> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return None;
        }
        let id = self.id.to_lowercase();
        let name = self.name.to_lowercase();
        if query == id || query == name {
            return Some(TaskMatch::Exact);
        }
        if name.starts_with(&query) {
            return Some(TaskMatch::NameStart);
        }
        if self.terms.iter().any(|term| *term == query) {
            return Some(TaskMatch::Term);
        }
        let words: Vec<_> = query.split_whitespace().map(singular).collect();
        if words
            .iter()
            .all(|word| text_words(&name).any(|part| singular(part) == *word))
        {
            return Some(TaskMatch::NameWords);
        }
        let starts = |text: &str, word: &str| text_words(text).any(|part| part.starts_with(word));
        if words
            .iter()
            .all(|word| starts(&name, word) || self.terms.iter().any(|term| starts(term, word)))
        {
            return Some(TaskMatch::AnyWords);
        }
        let means = |text: &str, word: &str| {
            text_words(text).any(|part| meaning(singular(part)) == meaning(word))
        };
        if words.iter().all(|word| {
            [name.as_str(), &id].iter().any(|text| means(text, word))
                || self.terms.iter().any(|term| means(term, word))
        }) {
            return Some(TaskMatch::SameMeaning);
        }
        if id.contains(&query) {
            return Some(TaskMatch::IdPart);
        }
        let description = self.description.to_lowercase();
        let texts = [id.as_str(), &name, &description];
        words
            .iter()
            .all(|word| {
                texts.iter().any(|text| text.contains(word))
                    || self.terms.iter().any(|term| term.contains(word))
            })
            .then_some(TaskMatch::Text)
    }
}

fn text_words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

/// `bookmarks` finds `Set a bookmark`. `address` keeps its last letter.
fn singular(word: &str) -> &str {
    word.strip_suffix('s')
        .filter(|stem| stem.len() > 2 && !stem.ends_with('s'))
        .unwrap_or(word)
}

/// Words that a user takes for the same thing in a task. Each group is short, so
/// that a word does not bring commands for another task.
const MEANINGS: &[&[&str]] = &[
    &["save", "write", "store", "export", "dump", "extract"],
    &["selection", "selected", "block", "range", "region"],
    &["find", "search", "locate"],
    &["goto", "jump"],
    &["delete", "remove", "erase"],
    &["change", "edit", "modify", "patch"],
    &["show", "display", "view", "review"],
    &["open", "load"],
    &["close", "quit", "exit", "leave"],
    &["difference", "diff", "compare"],
    &["copy", "duplicate", "clone"],
    &["undo", "revert"],
    &["plugin", "extension", "module"],
];

/// The first word of the group that `word` belongs to, or the word itself.
fn meaning(word: &str) -> &str {
    MEANINGS
        .iter()
        .find(|group| group.contains(&word))
        .map_or(word, |group| group[0])
}

/// Sort the answers to a query: the better match first, a command that works
/// now before one that does not, then the name with fewer words. Equal answers
/// keep their order.
pub fn order_answers<T>(
    answers: &mut [(TaskMatch, T)],
    works_now: impl Fn(&T) -> bool,
    name: impl Fn(&T) -> &str,
) {
    answers.sort_by_cached_key(|(found, item)| {
        let words = text_words(name(item)).count();
        (*found, Reverse(works_now(item)), words)
    });
}

/// One command of an example, with its arguments as a JSON object.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct ExampleStep {
    pub id: &'static str,
    #[serde(skip_serializing_if = "str::is_empty", serialize_with = "as_object")]
    pub arguments: &'static str,
}

impl ExampleStep {
    /// The arguments as the catalog takes them.
    #[must_use]
    pub fn arguments(&self) -> Map<String, Value> {
        serde_json::from_str(self.arguments).unwrap_or_default()
    }
}

fn as_object<S: Serializer>(arguments: &str, serializer: S) -> Result<S::Ok, S::Error> {
    serde_json::from_str::<Value>(arguments)
        .unwrap_or_default()
        .serialize(serializer)
}

/// How a command solves a task, from a state that the user can prepare.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct CommandExample {
    pub task: &'static str,
    /// What must be true before the first step.
    pub needs: &'static str,
    pub steps: &'static [ExampleStep],
}

const fn step(id: &'static str) -> ExampleStep {
    ExampleStep { id, arguments: "" }
}

const fn step_with(id: &'static str, arguments: &'static str) -> ExampleStep {
    ExampleStep { id, arguments }
}

const EXAMPLES: &[(&str, CommandExample)] = &[
    (
        "block.export",
        CommandExample {
            task: "Write 16 bytes from offset 10h to a file of their own",
            needs: "Hex or Code, no edit in progress",
            steps: &[
                step_with(
                    "block.select-file-range",
                    r#"{"offset":"0x10","length":"0x10"}"#,
                ),
                step("block.export"),
            ],
        },
    ),
    (
        "navigate.entry",
        CommandExample {
            task: "Read the first instructions of a program",
            needs: "An executable with an entry point in the file",
            steps: &[
                step_with("view.set-mode", r#"{"mode":"code"}"#),
                step("navigate.entry"),
            ],
        },
    ),
    (
        "repair.pe-checksum",
        CommandExample {
            task: "Correct the checksum of a PE file after a change",
            needs: "A PE file that can be written",
            steps: &[step("repair.pe-checksum"), step("file.save")],
        },
    ),
    (
        "extensions.run",
        CommandExample {
            task: "Invert 16 bytes from offset 10h",
            needs: "Hex or Code, a file that can be written",
            steps: &[
                step_with(
                    "block.select-file-range",
                    r#"{"offset":"0x10","length":"0x10"}"#,
                ),
                step_with("extensions.run", r#"{"operation":"invert-block"}"#),
            ],
        },
    ),
    (
        "patch.review",
        CommandExample {
            task: "Change one byte and look at the difference before the save",
            needs: "Hex, a file that can be written",
            steps: &[
                step("edit.begin"),
                step_with("edit.write-byte", r#"{"byte":144}"#),
                step("patch.review"),
            ],
        },
    ),
    (
        "edit.nop-instruction",
        CommandExample {
            task: "Disable the instruction at the cursor",
            needs: "Code, a file that can be written",
            steps: &[step("edit.begin"), step("edit.nop-instruction")],
        },
    ),
];

/// The example of a command, if it has one.
#[must_use]
pub fn command_example(id: &str) -> Option<&'static CommandExample> {
    EXAMPLES
        .iter()
        .find(|(command, _)| *command == id)
        .map(|(_, example)| example)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::catalog::{COMMANDS, resolve_command};
    use crate::{Document, Editor, Effect, MemorySource};

    /// The answers in the order of a list where every command works.
    fn answers(query: &str) -> Vec<&'static str> {
        let mut found: Vec<_> = COMMANDS
            .iter()
            .filter_map(|info| Some((TaskText::from(info).find(query)?, info)))
            .collect();
        order_answers(&mut found, |_| true, |info| info.name);
        found.into_iter().map(|(_, info)| info.id).collect()
    }

    #[test]
    fn a_task_finds_its_command_first() {
        let wrong: Vec<_> = [
            ("export block", "block.export"),
            ("Export  Block", "block.export"),
            ("save selection", "block.export"),
            ("entry point", "navigate.entry"),
            ("oep", "navigate.entry"),
            ("checksum", "repair.pe-checksum"),
            ("fix checksum", "repair.pe-checksum"),
            ("pending changes", "patch.review"),
            ("diff", "patch.review"),
            ("run plugin", "extensions.open"),
            ("hem", "extensions.open"),
            ("goto", "navigate.open-goto"),
            ("nop out", "edit.nop-instruction"),
            ("xref", "analysis.find-references"),
            ("find references", "analysis.find-references"),
            ("who calls", "analysis.find-references"),
            ("bookmarks", "bookmark.store"),
            ("undo", "edit.undo"),
            ("quit", "view.quit"),
            ("exit", "view.quit"),
            ("save as", "file.save-copy"),
            ("find previous", "search.reverse-direction"),
            ("hex dump", "block.print"),
            ("screenshot", "view.export-screen"),
            ("sections", "analysis.open-header"),
            ("recent", "file.history"),
            ("encoding", "text.choose-encoding"),
            ("code page", "text.choose-table"),
            ("firmware", "analysis.set-raw-base"),
        ]
        .into_iter()
        .filter_map(|(query, expected)| {
            let found = answers(query).first().copied();
            (found != Some(expected)).then_some((query, found, expected))
        })
        .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// A user does not know which of several words the command has.
    #[test]
    fn other_words_for_a_task_find_the_same_command() {
        let mut wrong = Vec::new();
        for (expected, queries) in [
            (
                "block.export",
                &[
                    "save selection",
                    "dump block",
                    "export block",
                    "write selection",
                    "store block",
                    "extract range",
                    "save range",
                    "save selected region",
                ][..],
            ),
            (
                "file.save-copy",
                &["save copy", "write a copy", "export a copy"],
            ),
            (
                "analysis.find-references",
                &["locate references", "search xref"],
            ),
            (
                "extensions.open",
                &["open plugin", "load module", "run extension"],
            ),
            (
                "patch.review",
                &[
                    "review edits",
                    "compare with original",
                    "pending edits",
                    "show patches",
                ],
            ),
            (
                "file.compare",
                &["compare", "compare files", "two files", "compare versions"],
            ),
            ("session.share", &["share session", "mcp", "assistant"]),
            ("view.quit", &["leave", "exit"]),
            ("navigate.open-goto", &["jump to address", "goto address"]),
        ] {
            for query in queries {
                let found = answers(query).first().copied();
                if found != Some(expected) {
                    wrong.push((*query, found, expected));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Words of one group do not hide the command that has the word itself.
    #[test]
    fn a_synonym_comes_after_the_word_itself() {
        let place = |query: &str, id: &str| answers(query).iter().position(|found| *found == id);
        for (query, exact, other) in [
            ("search", "search.open", "analysis.find-references"),
            ("dump", "block.export", "file.save"),
        ] {
            let exact = place(query, exact);
            assert!(exact.is_some(), "{query}");
            assert!(
                place(query, other).is_none_or(|other| exact < Some(other)),
                "{query}"
            );
        }
        // Each word stands in one group, so its meaning is clear.
        let mut words: Vec<_> = MEANINGS.iter().flat_map(|group| group.iter()).collect();
        let count = words.len();
        words.sort_unstable();
        words.dedup();
        assert_eq!(words.len(), count);
    }

    #[test]
    fn an_id_stays_the_first_answer_to_itself() {
        for info in COMMANDS {
            assert_eq!(answers(info.id)[0], info.id);
            assert_eq!(answers(&info.id.to_uppercase())[0], info.id);
        }
        // A part of an ID finds every command with it.
        let words = answers("edit.write-");
        assert_eq!(words.len(), 5);
        assert!(words.iter().all(|id| id.starts_with("edit.write-")));
        assert!(answers("no such task").is_empty());
        assert!(answers("  ").is_empty());
    }

    #[test]
    fn an_ambiguous_word_keeps_every_alternative() {
        let copy = answers("copy");
        for id in ["block.copy", "navigate.copy-address", "file.save-copy"] {
            assert!(copy.contains(&id), "{copy:?}");
        }
        let info = |id| COMMANDS.iter().find(|info| info.id == id).unwrap();
        let mut found = vec![
            (TaskMatch::NameWords, info("block.copy")),
            (TaskMatch::NameWords, info("navigate.copy-address")),
            (TaskMatch::Text, info("file.save")),
        ];
        // A command that works now comes before one that does not, but only
        // between answers of the same quality.
        order_answers(
            &mut found,
            |info| info.id != "navigate.copy-address",
            |info| info.name,
        );
        let order: Vec<_> = found.iter().map(|(_, info)| info.id).collect();
        assert_eq!(order, ["block.copy", "navigate.copy-address", "file.save"]);
    }

    #[test]
    fn names_are_short_and_different_and_terms_say_something_new() {
        let mut names = std::collections::BTreeSet::new();
        for info in COMMANDS {
            assert!(names.insert(info.name), "{}", info.name);
            assert!(info.name.chars().count() <= 36, "{}", info.name);
            assert!(info.name.starts_with(char::is_uppercase), "{}", info.name);
            for term in info.terms {
                assert_eq!(*term, term.to_lowercase(), "{}", info.id);
                assert!(
                    !info.name.to_lowercase().contains(term),
                    "{term}: {}",
                    info.id
                );
            }
        }
    }

    #[test]
    fn every_example_runs_from_the_state_that_it_needs() {
        use crate::{Command, ViewMode};

        assert!(COMMANDS.len() > EXAMPLES.len());
        for (id, example) in EXAMPLES {
            assert!(COMMANDS.iter().any(|info| info.id == *id), "{id}");
            assert!(example.steps.iter().any(|step| step.id == *id), "{id}");
            let bytes = if matches!(*id, "navigate.entry" | "repair.pe-checksum") {
                crate::symbol_fixtures::pe64()
            } else {
                vec![0x90; 64]
            };
            let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), false);
            let mode = if example.needs.starts_with("Code") {
                ViewMode::Code
            } else {
                ViewMode::Hex
            };
            editor.dispatch(Command::SetMode(mode)).unwrap();
            let mut effect = Effect::None;
            for step in example.steps {
                let arguments = step.arguments();
                assert_eq!(arguments.is_empty(), step.arguments.is_empty(), "{id}");
                resolve_command(step.id, &arguments).unwrap();
                // The frontend shows the review and applies it before the save.
                if step.id == "file.save" {
                    break;
                }
                effect = editor.dispatch_named(step.id, &arguments).unwrap();
            }
            match *id {
                "extensions.run" | "edit.nop-instruction" => {}
                "navigate.entry" => assert_ne!(editor.cursor().get(), 0),
                _ => assert_ne!(effect, Effect::None, "{id}"),
            }
        }
    }
}
