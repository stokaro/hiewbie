//! A first hiewbie plugin. It reports how many bytes are selected.

use std::cell::RefCell;

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static REPORT: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The version of the interface that this plugin uses.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    1
}

/// The editor asks for a place for the `len` bytes of the block.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_input(len: i32) -> *mut u8 {
    INPUT.with_borrow_mut(|input| {
        input.resize(len as usize, 0);
        input.as_mut_ptr()
    })
}

/// The bytes are in their place. Write the report and return its length.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    let count = INPUT.with_borrow(|input| input.len());
    // "M" is the message of the report. Each record is one line.
    let report = format!("M Selected bytes: {count}\n");
    let len = report.len() as i32;
    REPORT.set(report);
    len
}

/// The editor asks where the report is.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    REPORT.with_borrow(|report| report.as_ptr())
}
