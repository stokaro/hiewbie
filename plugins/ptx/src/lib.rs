//! PTX source index. Offsets always count bytes of the original document.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use hiewbie_document_view::{Index, Source, Span, label};
use std::collections::BTreeMap;

mod lexer;
use lexer::Token;

const MAX_BYTES: usize = 512 * 1024;

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    hiewbie_document_view::analyze(browse)
}

fn browse(source: &impl Source, image: &str) -> Index {
    let mut index = Index::default();
    index.text = image.lines().any(|line| line == "view text");
    if let Some(bytes) = source.bytes(source.document(), MAX_BYTES) {
        source.progress("Indexing PTX functions and labels");
        parse(&bytes, &mut index);
    } else {
        index.note(
            "PTX needs a readable module of 1 byte to 512 KiB. Open the source in Text or Hex.",
        );
    }
    index
}

fn parse(bytes: &[u8], index: &mut Index) {
    let (tokens, error) = lexer::tokens(bytes);
    let mut parser = Parser {
        tokens: &tokens,
        end: bytes.len(),
        pos: 0,
        index,
    };
    if let Err(what) = parser.module() {
        let at = parser.current().map_or(parser.end, |token| token.at);
        if error.is_none() || at < bytes.len() {
            parser.index.note(&format!("At byte {at:08X}  {what}"));
        }
    }
    if let Some((at, what)) = error {
        index.note(&format!("At byte {at:08X}  {what}"));
    }
}

struct Parser<'a, 'b> {
    tokens: &'a [Token<'a>],
    end: usize,
    pos: usize,
    index: &'b mut Index,
}

type Result<T> = std::result::Result<T, &'static str>;

impl<'a> Parser<'a, '_> {
    fn current(&self) -> Option<Token<'a>> {
        self.tokens.get(self.pos).copied()
    }

    fn take(&mut self, text: &str) -> bool {
        if self.current().is_some_and(|t| t.text == text) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn module(&mut self) -> Result<()> {
        if !self.take(".version") {
            return Err("Expected .version at the start of PTX");
        }
        let version = self
            .current()
            .filter(|t| {
                t.text.split_once('.').is_some_and(|(a, b)| {
                    a.parse::<u32>().is_ok_and(|v| v > 0) && b.parse::<u32>().is_ok()
                })
            })
            .ok_or("Expected a PTX version number")?;
        self.pos += 1;
        if !self.take(".target") {
            return Err("Expected .target after the PTX version");
        }
        let sm = self
            .current()
            .filter(|t| {
                t.text.strip_prefix("sm_").is_some_and(|s| {
                    let digits = s.strip_suffix(['a', 'f']).unwrap_or(s);
                    (2..=3).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
                })
            })
            .ok_or("Expected a PTX target such as sm_90")?;
        self.pos += 1;
        while self.take(",") {
            self.current()
                .filter(Token::identifier)
                .ok_or("Missing PTX target option")?;
            self.pos += 1;
        }
        let mut title = format!("PTX {}  {}", version.text, sm.text);
        if self.take(".address_size") {
            let size = self
                .current()
                .filter(|t| matches!(t.text, "32" | "64"))
                .ok_or("Expected .address_size 32 or 64")?;
            title.push_str(&format!("  {}-bit addresses", size.text));
            self.pos += 1;
        }
        self.index.note(&title);
        let mut external = false;
        while let Some(token) = self.current() {
            match token.text {
                ".version" | ".target" | ".address_size" => {
                    return Err("Unexpected module directive");
                }
                ".extern" => external = true,
                ".visible" | ".weak" => {}
                ".entry" | ".func" => {
                    self.pos += 1;
                    self.function(token.text, external)?;
                    external = false;
                    continue;
                }
                "}" => return Err("Unmatched }"),
                _ => external = false,
            }
            self.pos += 1;
        }
        Ok(())
    }

    fn function(&mut self, kind: &str, external: bool) -> Result<()> {
        let returns = if kind == ".func" {
            self.parameters()?
        } else {
            &[][..]
        };
        let name = self
            .current()
            .filter(Token::identifier)
            .ok_or("Missing function name")?;
        self.pos += 1;
        let params = self.parameters()?;
        // Performance directives such as .maxntid can separate a signature
        // from the body. Never consume a second declaration as part of it.
        while let Some(token) = self.current() {
            match token.text {
                ";" | "{" => break,
                ".entry" | ".func" | ".extern" | "}" | ")" => return Err("Expected ; or {"),
                _ => self.pos += 1,
            }
        }
        let declaration = self.take(";");
        if !declaration && !self.take("{") {
            return Err("Expected ; or { at the end of the signature");
        }
        let role = match (external, declaration) {
            (true, true) => "external",
            (false, true) => "prototype",
            (false, false) => "body",
            (true, false) => return Err("External declaration has a body"),
        };
        self.index.row(
            Some(name.span()),
            &format!("{kind}  {role:<9} {}", name.text),
        );
        for (group, what) in [(returns, "returns"), (params, "param")] {
            for part in group.split(|t| t.text == ",").filter(|p| !p.is_empty()) {
                let first = part[0];
                let end = part[part.len() - 1].end();
                let span = Span {
                    offset: first.at as u64,
                    len: (end - first.at) as u64,
                };
                let mut text = format!("  {what:<8}");
                for token in part {
                    text.push(' ');
                    text.push_str(&label(token.text));
                    if text.len() > 120 {
                        break;
                    }
                }
                self.index.row(Some(span), &text);
            }
        }
        if declaration {
            return Ok(());
        }
        self.body()
    }

    fn parameters(&mut self) -> Result<&'a [Token<'a>]> {
        if !self.take("(") {
            return Ok(&[]);
        }
        let start = self.pos;
        while let Some(token) = self.current() {
            match token.text {
                ")" => {
                    self.pos += 1;
                    return Ok(&self.tokens[start..self.pos - 1]);
                }
                "(" | "{" | ";" | "}" | ".entry" | ".func" => break,
                _ => self.pos += 1,
            }
        }
        Err("Missing ) in the parameter list")
    }

    fn body(&mut self) -> Result<()> {
        let start = self.pos;
        let mut depth = 1;
        while let Some(t) = self.current() {
            match t.text {
                "{" => depth += 1,
                "}" => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                ".func" | ".entry" => break,
                _ => {}
            }
            self.pos += 1;
        }
        let body = &self.tokens[start..self.pos];
        // Resolve forward and backward references in exactly one body. A
        // second definition makes the destination ambiguous.
        let mut labels = BTreeMap::new();
        for pair in body.windows(2) {
            if pair[0].identifier() && pair[1].text == ":" {
                labels
                    .entry(pair[0].text)
                    .and_modify(|span| *span = None)
                    .or_insert(Some(pair[0].span()));
            }
        }
        for (i, t) in body.iter().enumerate() {
            let next = body.get(i + 1);
            if t.identifier() && next.is_some_and(|t| t.text == ":") {
                self.index
                    .row(Some(t.span()), &format!("  label    {}", t.text));
            } else if matches!(t.text, "bra" | "bra.uni") {
                let Some(dest) = next.filter(|d| d.identifier()) else {
                    self.index
                        .note(&format!("At byte {:08X}  Missing branch label", t.end()));
                    continue;
                };
                let span = labels.get(dest.text).copied().flatten();
                let mark = if span.is_some() { "->" } else { "?" };
                self.index.row(
                    span,
                    &format!("  {:08X}  {} {mark} {}", t.at, t.text, dest.text),
                );
            }
        }
        if !self.take("}") {
            return Err("Missing } in the function body");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
