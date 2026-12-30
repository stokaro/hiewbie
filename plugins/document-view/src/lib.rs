//! Guest-side helpers for read-only HXE document commands (ADR 0008).

use std::fmt::Write;

/// Keep the index, its labels and one rendered page inside the 16 MiB guest.
const MAX_ROWS: usize = 8192;
const PAGE: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Span {
    pub offset: u64,
    pub len: u64,
}

impl Span {
    /// A nonempty subrange, relative to this span.
    pub fn slice(self, at: u64, len: u64) -> Option<Self> {
        if len == 0 || at.checked_add(len)? > self.len {
            return None;
        }
        let offset = self.offset.checked_add(at)?;
        offset.checked_add(len)?;
        Some(Self { offset, len })
    }
}

/// A source never receives an unchecked offset or a destination over 64 KiB.
pub trait Source {
    fn progress(&self, _message: &str) {}
    fn document(&self) -> Span;
    fn read(&self, at: u64, part: &mut [u8]) -> bool;

    fn bytes(&self, range: Span, limit: usize) -> Option<Vec<u8>> {
        let start = range.offset.checked_sub(self.document().offset)?;
        self.document().slice(start, range.len)?;
        let len = usize::try_from(range.len).ok().filter(|n| *n <= limit)?;
        let mut bytes = vec![0; len];
        let mut at = range.offset;
        for chunk in bytes.chunks_mut(65536) {
            if !self.read(at, chunk) {
                return None;
            }
            at = at.checked_add(chunk.len() as u64)?;
        }
        Some(bytes)
    }
}

/// Untrusted names cannot introduce report records, controls or bidi overrides.
pub fn label(text: &str) -> String {
    let mut result = String::new();
    for c in text.chars() {
        if result.len() >= 120 {
            result.truncate(119);
            result.push('~');
            break;
        }
        result.push(if c.is_ascii_graphic() || c == ' ' {
            c
        } else {
            '?'
        });
    }
    result
}

#[derive(Default)]
pub struct Index {
    pub rows: Vec<(Option<Span>, String)>,
    pub text: bool,
    #[cfg(feature = "code")]
    code_rows: Vec<usize>,
    #[cfg(feature = "actions")]
    pub message: String,
    /// A single prepared member. All other rows still open the stored bytes.
    #[cfg(feature = "actions")]
    pub member: Option<(Span, &'static str, u64)>,
    #[cfg(all(feature = "actions", target_arch = "wasm32"))]
    pub action: Option<fn(&Document, &mut Index, usize, i32)>,
    page: usize,
    full: bool,
}

impl Index {
    pub fn row(&mut self, range: Option<Span>, name: &str) {
        if self.rows.len() < MAX_ROWS {
            self.rows.push((range, label(name)));
        } else {
            self.full = true;
        }
    }

    pub fn note(&mut self, name: &str) {
        self.row(None, name);
    }

    /// Only executable ranges may stay in a matching decoder. Symbols,
    /// relocations and other records still open as bytes.
    #[cfg(feature = "code")]
    pub fn code(&mut self, span: Option<Span>, name: &str) {
        if span.is_some() && self.rows.len() < MAX_ROWS {
            self.code_rows.push(self.rows.len());
        }
        self.row(span, name);
    }

    pub fn render(&mut self, key: i32) -> String {
        let pages = self.rows.len().div_ceil(PAGE).max(1);
        match u8::try_from(key) {
            Ok(b'n') if self.page + 1 < pages => self.page += 1,
            Ok(b'p') => self.page = self.page.saturating_sub(1),
            _ => {}
        }
        let mode = if self.text { "text" } else { "hex" };
        let mut report = String::from(if cfg!(feature = "code") {
            "M Enter Go to"
        } else if self.text {
            "M Enter Text"
        } else {
            "M Enter Hex"
        });
        #[cfg(feature = "actions")]
        if !self.message.is_empty() {
            report = format!("M {}", self.message);
        }
        if pages > 1 {
            let _ = write!(report, "   n/p Page {}/{}", self.page + 1, pages);
        }
        if self.full {
            report.push_str("  Index limited to 8192 rows");
        }
        report.push('\n');
        #[cfg(feature = "code")]
        let mut positions = self.page * PAGE..;
        for (span, name) in self.rows.iter().skip(self.page * PAGE).take(PAGE) {
            #[cfg(feature = "code")]
            let position = positions.next().unwrap_or(MAX_ROWS);
            match span {
                Some(Span { offset, len }) => {
                    #[cfg(feature = "code")]
                    if self.code_rows.binary_search(&position).is_ok() {
                        let _ = writeln!(report, "C {offset} {len} view.code-or-hex {name}");
                        continue;
                    }
                    #[cfg(feature = "actions")]
                    if let Some((prepared, command, size)) = self.member
                        && *span == Some(prepared)
                    {
                        let _ = writeln!(report, "C {offset} {size} {command} {name}");
                        continue;
                    }
                    let _ = writeln!(report, "C {offset} {len} view.set-mode={mode} {name}");
                }
                None => {
                    let _ = writeln!(report, "V {name}");
                }
            }
        }
        report
    }
}

#[cfg(target_arch = "wasm32")]
mod guest;
#[cfg(target_arch = "wasm32")]
pub use guest::{Document, analyze};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_ranges_and_pages() {
        let outer = Span {
            offset: 1 << 33,
            len: 1024,
        };
        assert_eq!(outer.slice(3, 10).unwrap().offset, (1 << 33) + 3);
        assert!(outer.slice(1, u64::MAX).is_none());
        assert!(outer.slice(1024, 1).is_none());
        assert!(
            Span {
                offset: u64::MAX,
                len: 1
            }
            .slice(0, 1)
            .is_none()
        );
        let mut index = Index::default();
        for n in 0..=PAGE {
            index.note(&format!("item {n}\n\u{202e}"));
        }
        assert!(!index.render(0).contains("item 128"));
        assert!(index.render(110).contains("item 128??"));
        assert!(index.render(110).contains("Page 2/2"));
        assert!(index.render(112).contains("item 0??"));
    }
}
