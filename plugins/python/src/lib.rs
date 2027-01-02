//! Run a Python script of the user on the open document and show its result.

use hiewbie_python_run::Answer;

#[cfg(target_arch = "wasm32")]
mod guest;

const MAX_ROW: usize = 120;
const MAX_ROWS: usize = 4000;
const MAX_REPORT: usize = 200 * 1024;

fn cut(text: &str, length: usize) -> String {
    text.chars().take(length).collect()
}

/// A report with only a message.
#[must_use]
pub fn failed(reason: &str) -> String {
    format!("M {}\n", cut(reason, MAX_ROW))
}

/// The rows of the view: the document that the script made, the places that it
/// named, and the text that it printed.
#[must_use]
pub fn report(answer: &Answer, block: Option<(u64, u64)>, length: u64) -> String {
    let mut rows = Vec::new();
    if let Some((name, count)) = &answer.derived {
        // The row stands for the bytes that the script worked on.
        let (start, size) = block.unwrap_or((0, length));
        rows.push(format!(
            "C {start} {size} member.logical=hex Open {}, {count} bytes",
            cut(name, 60),
        ));
        rows.push("V Enter opens it read-only. F2 saves it as a file.".into());
        rows.push("V".into());
    }
    if let Some(offset) = answer.goto {
        rows.push(format!("G {offset} 1 The script goes to {offset:X}"));
    }
    for (offset, size, text) in &answer.findings {
        rows.push(if *size == 0 {
            format!("V {}", cut(text, MAX_ROW))
        } else {
            format!("G {offset} {size} {}", cut(text, MAX_ROW))
        });
    }
    rows.extend(
        answer
            .text
            .iter()
            .map(|text| format!("V {}", cut(text, MAX_ROW))),
    );
    let mut out = String::new();
    let all = rows.len();
    for (shown, row) in rows.into_iter().enumerate() {
        if shown == MAX_ROWS || out.len() + row.len() > MAX_REPORT {
            out.push_str(&format!("V ... {} more rows\n", all - shown));
            break;
        }
        out.push_str(&row);
        out.push('\n');
    }
    let message = match &answer.error {
        Some(error) => cut(error, MAX_ROW),
        None if out.is_empty() => "The script printed nothing".into(),
        None => "The script ended".into(),
    };
    out.push_str(&format!("M {message}\n"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_has_the_document_the_places_and_the_text() {
        let answer = Answer {
            text: vec!["one".into(), String::new()],
            findings: vec![(4, 2, "start".into()), (9, 0, "end".into())],
            derived: Some(("out.bin".into(), 3)),
            goto: Some(16),
            ..Answer::default()
        };
        assert_eq!(
            report(&answer, Some((2, 5)), 9),
            "C 2 5 member.logical=hex Open out.bin, 3 bytes\n\
             V Enter opens it read-only. F2 saves it as a file.\nV\n\
             G 16 1 The script goes to 10\nG 4 2 start\nV end\nV one\nV \n\
             M The script ended\n"
        );
        let error = Answer {
            error: Some("line 3: ValueError: x".into()),
            ..Answer::default()
        };
        assert_eq!(report(&error, None, 9), "M line 3: ValueError: x\n");
        let long = Answer {
            text: vec!["x".repeat(200); 5000],
            ..Answer::default()
        };
        let long = report(&long, None, 9);
        assert!(long.len() < 256 * 1024 && long.contains(" more rows\n"));
    }
}
