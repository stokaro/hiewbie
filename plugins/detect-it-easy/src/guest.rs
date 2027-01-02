//! The exports of the module. ADR 0008 describes them.

use std::cell::RefCell;

use crate::{Findings, MAX_ANSWER};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
    fn progress(from: *const u8, len: i32);
    fn execute(program: i32, from: *const u8, len: i32) -> i32;
    fn response(to: *mut u8, len: i32) -> i32;
}

thread_local! {
    static REPORT: RefCell<String> = RefCell::default();
}

/// The place of the chosen command in the manifest.
fn command() -> i32 {
    let mut choice = [0; 32];
    // SAFETY: the host copies at most the length of this live buffer.
    let length = unsafe { argument(0, choice.as_mut_ptr(), choice.len() as i32) };
    let choice = choice.get(..usize::try_from(length).unwrap_or(0));
    i32::from(choice.is_some_and(|choice| choice.starts_with(b"Deep")))
}

fn run() -> Result<Findings, String> {
    let doing = "diec scans the file";
    // SAFETY: the host reads this live text now.
    unsafe { progress(doing.as_ptr(), doing.len() as i32) };
    // SAFETY: the program gets no standard input.
    let status = unsafe { execute(command(), std::ptr::null(), 0) };
    match status {
        -1 => return Err("diec was not allowed to run".into()),
        ..0 => return Err("diec is not in PATH, or it did not end by itself".into()),
        // It prints the reason, and some versions end with 0 then.
        0.. => {}
    }
    let mut output = Vec::new();
    let mut part = vec![0; 64 * 1024];
    loop {
        // SAFETY: the host copies at most the length of `part` into it.
        let count = unsafe { response(part.as_mut_ptr(), part.len() as i32) };
        match usize::try_from(count) {
            Ok(0) => break,
            Ok(count) => output.extend_from_slice(&part[..count]),
            Err(_) => return Err("the answer of diec broke off".into()),
        }
        if output.len() > MAX_ANSWER {
            return Err("diec printed more than 2 MiB".into());
        }
    }
    let printed = String::from_utf8_lossy(&output);
    // SAFETY: the function takes nothing and only returns a number.
    let length = u64::try_from(unsafe { document_len() }).unwrap_or(0);
    Findings::read(&printed, length)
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
    let report = match run() {
        Ok(findings) => findings.report(),
        Err(reason) => format!("M {}\n", reason.chars().take(120).collect::<String>()),
    };
    let length = report.len() as i32;
    REPORT.set(report);
    length
}
