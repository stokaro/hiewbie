use super::{Index, Source, Span};
use std::cell::RefCell;

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
    fn image(from: i32, to: *mut u8, len: i32) -> i32;
    fn progress(from: *const u8, len: i32);
}

pub struct Document(Span);

impl Source for Document {
    fn progress(&self, message: &str) {
        // SAFETY: the host reads only this message before returning.
        unsafe { progress(message.as_ptr(), message.len() as i32) };
    }

    fn document(&self) -> Span {
        self.0
    }

    fn read(&self, at: u64, part: &mut [u8]) -> bool {
        let (Ok(offset), Ok(len)) = (i64::try_from(at), i32::try_from(part.len())) else {
            return false;
        };
        // SAFETY: the host copies at most len bytes into this live slice.
        unsafe { read(offset, part.as_mut_ptr(), len) == len }
    }
}

thread_local! {
    static VIEW: RefCell<Index> = RefCell::default();
    static REPORT: RefCell<String> = RefCell::default();
}

pub fn analyze(build: fn(&Document, &str) -> Index) -> i32 {
    // SAFETY: the first two calls only query lengths. The last call uses a
    // writable buffer of exactly the requested size.
    let len = u64::try_from(unsafe { document_len() }).unwrap_or(0);
    let doc = Document(Span { offset: 0, len });
    let count = unsafe { image(0, std::ptr::null_mut(), 0) };
    let mut bytes = vec![
        0;
        if (1..=1024 * 1024).contains(&count) {
            count as usize
        } else {
            0
        }
    ];
    if !bytes.is_empty() {
        unsafe { image(0, bytes.as_mut_ptr(), bytes.len() as i32) };
    }
    let facts = std::str::from_utf8(&bytes).unwrap_or_default();
    let index = build(&doc, facts);
    VIEW.set(index);
    hiewbie_event(0, 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    if cfg!(feature = "abi2") { 2 } else { 1 }
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    REPORT.with_borrow(|report| report.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_event(_row: i32, key: i32) -> i32 {
    #[cfg(feature = "actions")]
    if key != 0 {
        VIEW.with_borrow_mut(|index| {
            if let Some(action) = index.action
                && let Ok(row) = usize::try_from(_row)
                && row < super::PAGE
            {
                // SAFETY: this is the length of the same captured revision.
                let len = u64::try_from(unsafe { document_len() }).unwrap_or(0);
                let doc = Document(Span { offset: 0, len });
                action(&doc, index, index.page * super::PAGE + row, key);
            }
        });
    }
    let report = VIEW.with_borrow_mut(|index| index.render(key));
    let len = report.len() as i32;
    REPORT.set(report);
    len
}
