//! The exports of the module. ADR 0008 and ADR 0013 describe them.

use std::cell::RefCell;

use hiewbie_python_run::{Answer, guest::answer};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn replace(offset: i64, removed: i64, from: *const u8, len: i32);
}

thread_local! {
    static REPORT: RefCell<String> = RefCell::default();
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
    let report = match answer(true, |_| {}) {
        Ok(answer) => finish(&answer),
        Err(reason) => crate::failed(&reason),
    };
    let length = report.len() as i32;
    REPORT.set(report);
    length
}

fn finish(answer: &Answer) -> String {
    let ranges = answer.ranges();
    let pieces = match crate::pieces(&ranges) {
        Ok(pieces) => pieces,
        Err(reason) => return crate::failed(&reason),
    };
    let mut changed = 0;
    for (offset, bytes) in pieces {
        changed += bytes.len();
        let count = bytes.len() as i32;
        // SAFETY: the host copies this live range now.
        unsafe { replace(offset as i64, i64::from(count), bytes.as_ptr(), count) };
    }
    crate::report(&answer.text, answer.error.as_deref(), changed)
}
