//! The exports of the module. ADR 0008 and ADR 0013 describe them.

use std::cell::RefCell;

use hiewbie_python_run::guest::{answer, block, length};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn emit(from: *const u8, len: i32);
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
    let report = match answer(false, |bytes| {
        // SAFETY: the host copies this live part now.
        unsafe { emit(bytes.as_ptr(), bytes.len() as i32) };
    }) {
        Ok(answer) => crate::report(&answer, block(), length()),
        Err(reason) => crate::failed(&reason),
    };
    let length = report.len() as i32;
    REPORT.set(report);
    length
}
