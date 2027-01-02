//! The result of `diec -j`, the command line program of Detect It Easy, as
//! rows of hiewbie.

#[cfg(target_arch = "wasm32")]
mod guest;

use hiewbie_strict_json::{Value, parse};

/// The longest answer that the plugin reads.
pub const MAX_ANSWER: usize = 2 * 1024 * 1024;
const MAX_ROW: usize = 120;
const MAX_ROWS: usize = 4_000;
const MAX_REPORT: usize = 200 * 1024;
/// Parts of parts, such as a file in an archive in a resource.
const MAX_DEPTH: usize = 8;

#[derive(Debug, Eq, PartialEq)]
struct Row {
    /// The offset and the length of a part in the file.
    range: Option<(u64, u64)>,
    text: String,
    style: Option<&'static str>,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub struct Findings {
    rows: Vec<Row>,
    found: usize,
    guessed: usize,
    /// Rows that did not fit.
    left_out: usize,
}

fn field<'a>(value: &'a Value<'_>, name: &str) -> Option<&'a Value<'a>> {
    let Value::Object(fields) = value else {
        return None;
    };
    fields
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

fn text<'a>(value: &'a Value<'_>, name: &str) -> &'a str {
    match field(value, name) {
        Some(Value::Text(text)) => text,
        _ => "",
    }
}

/// A number, which `diec` writes as text.
fn number(value: &Value<'_>, name: &str) -> Option<u64> {
    match field(value, name)? {
        Value::Integer(number) => Some(*number),
        Value::Text(text) => text.parse().ok(),
        _ => None,
    }
}

/// One line without control characters, which a report refuses.
fn plain(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            _ if character.is_control() => ' ',
            // Marks that turn or hide the text after them.
            '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}' => '?',
            _ => character,
        })
        .take(MAX_ROW)
        .collect()
}

impl Findings {
    /// Read what `diec` printed about a file of `length` bytes. It can print
    /// messages before and after the JSON text.
    pub fn read(printed: &str, length: u64) -> Result<Self, String> {
        let json = printed
            .find('{')
            .zip(printed.rfind('}'))
            .filter(|(start, end)| start < end)
            .map(|(start, end)| &printed[start..=end])
            .ok_or_else(|| {
                let first = printed.lines().map(str::trim).find(|line| !line.is_empty());
                first.map_or_else(
                    || "diec printed nothing".into(),
                    |line| format!("diec: {}", plain(line)),
                )
            })?;
        let value = parse(json.as_bytes())
            .map_err(|problem| format!("diec printed JSON that cannot be read: {problem}"))?;
        let Some(Value::List(parts)) = field(&value, "detects") else {
            return Err("diec printed JSON without the list `detects`".into());
        };
        let mut findings = Self::default();
        for part in parts {
            findings.part(part, 0, Some(0), length)?;
        }
        Ok(findings)
    }

    fn push(&mut self, row: Row) {
        if self.rows.len() < MAX_ROWS {
            self.rows.push(row);
        } else {
            self.left_out += 1;
        }
    }

    /// Add a part of the file with its findings. `base` is where its parent is in the
    /// file, or `None` for the parts of an unpacked stream, which the file does not have.
    fn part(
        &mut self,
        part: &Value<'_>,
        depth: usize,
        base: Option<u64>,
        length: u64,
    ) -> Result<(), String> {
        const FORM: &str = "diec printed a part without a list of `values`";
        if depth == MAX_DEPTH {
            self.left_out += 1;
            return Ok(());
        }
        let Some(Value::List(values)) = field(part, "values") else {
            return Err(FORM.into());
        };
        let place = text(part, "parentfilepart");
        // Only these parts are bytes of the file as they are.
        let stored = matches!(
            place,
            "" | "Header" | "Overlay" | "Resource" | "Section" | "Region"
        );
        let start = base
            .filter(|_| stored)
            .zip(number(part, "offset"))
            .and_then(|(base, offset)| base.checked_add(offset));
        let size = number(part, "size").filter(|size| *size != 0);
        let range = start
            .zip(size)
            .filter(|(start, size)| start.checked_add(*size).is_some_and(|end| end <= length));
        let mut title = format!("{}{}", "  ".repeat(depth), text(part, "filetype"));
        if !matches!(place, "" | "Header") {
            title.push_str(&format!(" in {place}"));
        }
        let info = text(part, "info");
        if !info.is_empty() {
            title.push_str(&format!(" ({info})"));
        }
        if let (None, Some(size)) = (range, size) {
            title.push_str(&format!(", {size} bytes"));
        }
        self.push(Row {
            range,
            text: plain(&title),
            style: Some("heading"),
        });
        for value in values {
            if field(value, "values").is_some() {
                let parent = range.map(|(start, _)| start);
                self.part(value, depth + 1, parent, length)?;
                continue;
            }
            let mut shown = text(value, "string").to_owned();
            if shown.is_empty() {
                // A version of the program without this field.
                let (kind, name) = (text(value, "type"), text(value, "name"));
                if name.is_empty() {
                    return Err("diec printed a finding without a name".into());
                }
                shown = format!(
                    "{kind}: {name}({})[{}]",
                    text(value, "version"),
                    text(value, "info")
                )
                .replace("()", "")
                .replace("[]", "");
            }
            let guess = shown.trim_start().starts_with("(Heur)");
            self.found += 1;
            self.guessed += usize::from(guess);
            self.push(Row {
                range: None,
                text: plain(&format!("{}  {shown}", "  ".repeat(depth))),
                style: guess.then_some("dim"),
            });
        }
        Ok(())
    }

    /// The report for the editor.
    #[must_use]
    pub fn report(&self) -> String {
        let mut out = String::new();
        let mut left_out = self.left_out;
        for row in &self.rows {
            if out.len() > MAX_REPORT {
                left_out += 1;
                continue;
            }
            match row.range {
                Some((offset, size)) => out.push_str(&format!("G {offset} {size} {}\n", row.text)),
                None => out.push_str(&format!("V {}\n", row.text)),
            }
            let width = row.text.chars().count();
            if let Some(style) = row.style.filter(|_| width > 0) {
                out.push_str(&format!("S 0 {width} {style}\n"));
            }
        }
        if left_out > 0 {
            out.push_str(&format!("V ... {left_out} more rows\n"));
        }
        let message = match (self.found, self.guessed) {
            (0, _) => "diec found nothing".into(),
            (1, 0) => "1 finding".into(),
            (found, 0) => format!("{found} findings"),
            (found, guessed) => format!("{found} findings, {guessed} of them guesses"),
        };
        out.push_str(&format!("M {message}\n"));
        out
    }
}

#[cfg(test)]
mod tests;
