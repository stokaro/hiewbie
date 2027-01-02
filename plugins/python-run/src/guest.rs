//! What both modules ask the host. ADR 0008 and ADR 0013 describe the imports.

use crate::{Answer, Context, Reader, program};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
    fn context(kind: i32) -> i64;
    fn execute(program: i32, from: *const u8, len: i32) -> i32;
    fn response(to: *mut u8, len: i32) -> i32;
    fn progress(from: *const u8, len: i32);
}

/// A status of `execute`: the program is not there, or it did not end by itself.
const NOT_RUN: i32 = -2;
const CONTEXT_CURSOR: i32 = 2;
const CONTEXT_SELECTION_START: i32 = 3;
/// The last byte of the block, not the one after it.
const CONTEXT_SELECTION_END: i32 = 4;

fn value(kind: i32) -> Option<u64> {
    // SAFETY: the function takes a number and only returns one.
    u64::try_from(unsafe { context(kind) }).ok()
}

/// The length of the document.
#[must_use]
pub fn length() -> u64 {
    // SAFETY: the function takes nothing and only returns a number.
    u64::try_from(unsafe { document_len() }).unwrap_or(0)
}

/// The marked block, as its first byte and its length.
#[must_use]
pub fn block() -> Option<(u64, u64)> {
    crate::block(value(CONTEXT_SELECTION_START), value(CONTEXT_SELECTION_END))
}

fn text_argument(index: i32) -> Result<String, String> {
    // SAFETY: nothing is copied for a length of zero.
    let length = unsafe { argument(index, std::ptr::null_mut(), 0) };
    let mut bytes = vec![0; usize::try_from(length).unwrap_or(0)];
    // SAFETY: the host copies at most the length of this live buffer.
    unsafe { argument(index, bytes.as_mut_ptr(), bytes.len() as i32) };
    String::from_utf8(bytes).map_err(|_| "the script is not UTF-8 text".into())
}

/// Run the script that the user named, and read what it answered. `derived`
/// gets the bytes of a document that it made, in parts.
pub fn answer(writes: bool, mut derived: impl FnMut(&[u8])) -> Result<Answer, String> {
    let script = text_argument(0)?;
    if script.is_empty() {
        return Err("name a Python script".into());
    }
    let text = program(&Context {
        script: &script,
        answers: &text_argument(1)?,
        cursor: value(CONTEXT_CURSOR).unwrap_or(0),
        block: block(),
        writes,
    })?;
    let doing = "Python runs the script";
    // SAFETY: the host reads this live text now.
    unsafe { progress(doing.as_ptr(), doing.len() as i32) };
    // The manifest has `python3`, and `py -3` for an installation of Windows
    // that has only the launcher.
    let run = |command| {
        // SAFETY: the host reads this live text, which `program` limits to 1 MiB.
        unsafe { execute(command, text.as_ptr(), text.len() as i32) }
    };
    let status = match run(0) {
        NOT_RUN => run(1),
        status => status,
    };
    match status {
        NOT_RUN => return Err("python3 is not in PATH, or it did not end by itself".into()),
        ..0 => return Err("Python was not allowed to run".into()),
        0.. => {}
    }
    let mut output = Reader::default();
    let mut part = vec![0; 64 * 1024];
    loop {
        // SAFETY: the host copies at most the length of `part` into it.
        let count = unsafe { response(part.as_mut_ptr(), part.len() as i32) };
        match usize::try_from(count) {
            Ok(0) => break,
            Ok(count) => output.push(&part[..count], &mut derived)?,
            Err(_) => return Err("the answer of Python broke off".into()),
        }
    }
    output.finish(length())
}
