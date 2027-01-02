//! The exports of the module. ADR 0008 describes them.

use std::cell::RefCell;

use hiewbie_field_view::{Outcome, View};

use crate::fields;

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    fn cursor() -> i64;
    fn execute(program: i32, from: *const u8, len: i32) -> i32;
    fn response(to: *mut u8, len: i32) -> i32;
}

/// The text of a parser that the module keeps.
const MAX_TEXT: usize = 2 * 1024 * 1024;

thread_local! {
    static VIEW: RefCell<View> = RefCell::default();
    static REPORT: RefCell<String> = RefCell::default();
}

fn run() -> Result<View, String> {
    // SAFETY: a program without input needs no pointer.
    let status = unsafe { execute(0, std::ptr::null(), 0) };
    if status < 0 {
        return Err(match status {
            -1 => "hiewbie-parser was not allowed to run".into(),
            _ => "hiewbie-parser is not in PATH, or it did not end by itself".into(),
        });
    }
    let mut text = Vec::new();
    let mut part = vec![0; 64 * 1024];
    loop {
        // SAFETY: the host copies at most the length of `part` into it.
        let count = unsafe { response(part.as_mut_ptr(), part.len() as i32) };
        let Ok(count) = usize::try_from(count) else {
            break;
        };
        if count == 0 {
            break;
        }
        text.extend_from_slice(&part[..count]);
        if text.len() > MAX_TEXT {
            return Err("the parser printed more than 2 MiB".into());
        }
    }
    let text = String::from_utf8(text).map_err(|_| "the parser printed no UTF-8 text")?;
    // SAFETY: both functions take nothing and only return a number.
    let (len, cursor) = unsafe { (document_len(), cursor()) };
    let mut tree = fields(&text, u64::try_from(len).unwrap_or(0))?;
    if status != 0 {
        tree.outcome = Outcome::Incomplete(format!("the parser ended with status {status}"));
    }
    let mut view = View::new(tree, 0);
    view.go(u64::try_from(cursor).unwrap_or(0));
    Ok(view)
}

fn publish(report: String) -> i32 {
    let len = report.len() as i32;
    REPORT.set(report);
    len
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    2
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    REPORT.with_borrow(|report| report.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    match run() {
        Ok(view) => {
            let report = view.report();
            VIEW.set(view);
            publish(report)
        }
        Err(reason) => {
            let reason: String = reason.chars().take(120).collect();
            publish(format!("X {reason}\n"))
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_event(_row: i32, key: i32) -> i32 {
    VIEW.with_borrow_mut(|view| {
        match u8::try_from(key) {
            Ok(b'n') => view.turn(true),
            Ok(b'p') => view.turn(false),
            _ => {}
        }
        publish(view.report())
    })
}
