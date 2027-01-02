//! The report of a parser (ADR 0008): one row for each field, in pages.

use std::fmt::Write;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Field {
    pub depth: usize,
    /// The name in its structure: `len` or `chunks[2]`.
    pub name: String,
    /// The names from the whole file on: `chunks[2].len`.
    pub path: String,
    pub kind: String,
    pub value: String,
    /// Offset and length in the source. A calculated or empty field has none.
    pub span: Option<(u64, u64)>,
    /// The field that could not be read, with the reason as its value.
    pub wrong: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Outcome {
    Complete,
    /// Where the reading stopped and why. The fields before it are right.
    Incomplete(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Tree {
    pub fields: Vec<Field>,
    pub outcome: Outcome,
}

/// Rows of a page. A report has at most 256 KiB.
pub const PAGE: usize = 400;
const MAX_ROW: usize = 120;
const MAX_PATH: usize = 200;
const MAX_KIND: usize = 64;
const MAX_MESSAGE: usize = 120;

#[derive(Default)]
pub struct View {
    tree: Option<Tree>,
    /// The offset of the source in the document.
    base: u64,
    page: usize,
}

/// A report has no control characters and no marks of writing direction.
fn clean(text: &str, limit: usize) -> String {
    let mut result: String = text
        .chars()
        .map(|character| match character {
            '\u{61C}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' => '?',
            '\u{2060}'..='\u{206F}' | '\u{FEFF}' => '?',
            character if character.is_control() => '?',
            character => character,
        })
        .take(limit + 1)
        .collect();
    if result.chars().count() > limit {
        result = result.chars().take(limit - 1).collect();
        result.push('~');
    }
    result
}

impl View {
    pub fn new(tree: Tree, base: u64) -> Self {
        Self {
            tree: Some(tree),
            base,
            page: 0,
        }
    }

    fn fields(&self) -> &[Field] {
        self.tree.as_ref().map_or(&[], |tree| &tree.fields)
    }

    fn pages(&self) -> usize {
        self.fields().len().div_ceil(PAGE).max(1)
    }

    pub fn turn(&mut self, forward: bool) {
        self.page = if forward {
            (self.page + 1).min(self.pages() - 1)
        } else {
            self.page.saturating_sub(1)
        };
    }

    /// Show the page with the smallest field that has this byte of the document.
    pub fn go(&mut self, cursor: u64) {
        let found = self
            .fields()
            .iter()
            .enumerate()
            .filter_map(|(index, field)| {
                let (start, len) = field.span?;
                let at = cursor.checked_sub(self.base)?.checked_sub(start)?;
                (at < len).then_some((len, std::cmp::Reverse(index)))
            })
            .min();
        if let Some((_, std::cmp::Reverse(index))) = found {
            self.page = index / PAGE;
        }
    }

    pub fn report(&self) -> String {
        let count = self.fields().len();
        let mut message = match self.tree.as_ref().map(|tree| &tree.outcome) {
            Some(Outcome::Incomplete(reason)) => format!("Incomplete: {reason}"),
            _ => format!("{count} fields"),
        };
        if self.pages() > 1 {
            let _ = write!(message, "  n/p Page {}/{}", self.page + 1, self.pages());
        }
        let mut report = format!("M {}\n", clean(&message, MAX_MESSAGE));
        for field in self.fields().iter().skip(self.page * PAGE).take(PAGE) {
            self.row(&mut report, field);
        }
        report
    }

    fn row(&self, report: &mut String, field: &Field) {
        let name = if field.depth == 0 {
            &field.kind
        } else {
            &field.name
        };
        let indent = 2 * field.depth.min(20);
        let text = match (field.depth, &*field.value) {
            (0, "") => name.clone(),
            (_, "") => format!("{name}: {}", field.kind),
            (_, value) => format!("{name} = {value}"),
        };
        let text = clean(&format!("{:indent$}{text}", ""), MAX_ROW);
        let _ = match field.span {
            Some((at, len)) => writeln!(report, "G {} {len} {text}", self.base + at),
            None => writeln!(report, "V {text}"),
        };
        if field.wrong {
            let shown = text.chars().count().saturating_sub(indent).max(1);
            let _ = writeln!(report, "S {indent} {shown} error");
        }
        // A path that had to be cut could be the same for two fields.
        if field.path.chars().count() <= MAX_PATH {
            let value = clean(&field.value, MAX_ROW);
            let _ = writeln!(
                report,
                "D {} {} {value}",
                field.path,
                clean(&field.kind, MAX_KIND).replace(' ', "_")
            );
        }
    }
}
