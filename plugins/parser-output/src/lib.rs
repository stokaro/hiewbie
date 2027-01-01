//! Show the fields that an external parser prints. The editor runs the program
//! `hiewbie-parser` with a copy of the document, after it asked the user. The
//! text that the program prints is described in README.md.

use std::collections::HashMap;

use hiewbie_field_view::{Field, Outcome, Tree};

/// Fields of one run. A guest has 16 MiB.
const MAX_FIELDS: usize = 16_384;

fn number(text: &str) -> Option<u64> {
    match text.strip_prefix("0x") {
        Some(digits) => u64::from_str_radix(digits, 16).ok(),
        None => text.parse().ok(),
    }
}

/// How deep a field is: one level below the field that it is a part of, if the
/// parser printed that one.
fn depth(path: &str, known: &HashMap<&str, usize>) -> usize {
    let mut inner = path;
    while let Some(end) = inner.rfind(['.', '[']) {
        inner = &inner[..end];
        if let Some(outer) = known.get(inner) {
            return outer + 1;
        }
    }
    1
}

/// Read the lines of a parser. A line that is not as described refuses all of
/// them, because then the other lines cannot be trusted either.
///
/// # Errors
/// Returns the number of the line and the reason.
pub fn fields(text: &str, document_len: u64) -> Result<Tree, String> {
    let mut lines = text.lines().enumerate();
    let head: Vec<_> = match lines.next() {
        Some((_, line)) => line.split('\t').collect(),
        None => return Err("the parser printed nothing".into()),
    };
    let ["hiewbie-fields", version, name, parser_version] = head[..] else {
        return Err("line 1: expected hiewbie-fields, 1, a name and a version".into());
    };
    if version != "1" {
        return Err(format!(
            "line 1: version {version} of the fields is not supported"
        ));
    }
    let mut fields = vec![Field {
        depth: 0,
        name: "_root".into(),
        path: "_root".into(),
        kind: format!("{name} {parser_version}"),
        value: String::new(),
        span: None,
        wrong: false,
    }];
    let mut depths = HashMap::from([("_root", 0)]);
    let mut outcome = None;
    for (index, line) in lines {
        let fail = |reason: &str| Err(format!("line {}: {reason}", index + 1));
        if outcome.is_some() {
            return fail("text behind the end");
        }
        if line == "end" {
            outcome = Some(Outcome::Complete);
            continue;
        }
        if let Some(reason) = line.strip_prefix("stopped\t") {
            outcome = Some(Outcome::Incomplete(reason.to_owned()));
            continue;
        }
        let parts: Vec<_> = line.splitn(5, '\t').collect();
        let [offset, len, path, kind, value] = parts[..] else {
            return fail("expected an offset, a length, a path, a type and a value");
        };
        let (Some(offset), Some(len)) = (number(offset), number(len)) else {
            return fail("an offset and a length are numbers");
        };
        if offset.checked_add(len).is_none_or(|end| end > document_len) {
            return fail("the field is outside the file");
        }
        let word = |text: &str| !text.is_empty() && !text.contains(char::is_whitespace);
        if !word(path) || !word(kind) {
            return fail("a path and a type have no spaces");
        }
        let depth = depth(path, &depths);
        if depths.insert(path, depth).is_some() {
            return fail("another field has the same path");
        }
        if fields.len() == MAX_FIELDS {
            outcome = Some(Outcome::Incomplete(format!(
                "only the first {MAX_FIELDS} fields are shown"
            )));
            break;
        }
        fields.push(Field {
            depth,
            name: path.rsplit('.').next().unwrap_or(path).to_owned(),
            path: path.to_owned(),
            kind: kind.to_owned(),
            value: value.to_owned(),
            span: (len > 0).then_some((offset, len)),
            wrong: false,
        });
    }
    Ok(Tree {
        fields,
        outcome: outcome
            .unwrap_or_else(|| Outcome::Incomplete("the parser did not print its end".into())),
    })
}

#[cfg(target_arch = "wasm32")]
mod guest;
#[cfg(test)]
mod tests;
