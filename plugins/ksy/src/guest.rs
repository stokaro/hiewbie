//! The exports of the module. ADR 0008 and ADR 0013 describe them.

use std::cell::RefCell;

use crate::{Schema, Source, View, read, schema};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    #[link_name = "read"]
    fn read_document(offset: i64, to: *mut u8, len: i32) -> i32;
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
    fn context(kind: i32) -> i64;
}

const CONTEXT_REVISION: i32 = 1;
const CONTEXT_CURSOR: i32 = 2;
const CONTEXT_SELECTION_START: i32 = 3;
const CONTEXT_SELECTION_END: i32 = 4;
const CONTEXT_ACTION: i32 = 11;
/// A read of the host has at most this many bytes.
const MAX_READ: usize = 64 * 1024;

/// A part of the document. An edit can make it shorter.
#[derive(Clone, Copy, Default)]
struct Part {
    start: u64,
    /// The end of a block. Without one the part goes on to the end.
    end: Option<u64>,
}

impl Source for Part {
    fn size(&self) -> u64 {
        // SAFETY: the function takes nothing and only returns a number.
        let len = u64::try_from(unsafe { document_len() }).unwrap_or(0);
        self.end
            .unwrap_or(u64::MAX)
            .min(len)
            .saturating_sub(self.start)
    }

    fn read(&self, at: u64, into: &mut [u8]) -> bool {
        let mut offset = self.start + at;
        for part in into.chunks_mut(MAX_READ) {
            let count = part.len() as i32;
            // SAFETY: the host copies at most `count` bytes into this slice.
            if unsafe { read_document(offset as i64, part.as_mut_ptr(), count) } != count {
                return false;
            }
            offset += count as u64;
        }
        true
    }
}

#[derive(Default)]
struct State {
    schema: Schema,
    part: Part,
    revision: i64,
    view: View,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static REPORT: RefCell<String> = RefCell::default();
}

fn value(kind: i32) -> i64 {
    // SAFETY: the function takes a number and only returns one.
    unsafe { context(kind) }
}

fn text_argument(index: i32) -> Result<String, String> {
    // SAFETY: nothing is copied for a length of zero.
    let len = unsafe { argument(index, std::ptr::null_mut(), 0) };
    let mut bytes = vec![0; usize::try_from(len).unwrap_or(0)];
    // SAFETY: the buffer has room for `len` bytes.
    unsafe { argument(index, bytes.as_mut_ptr(), len) };
    String::from_utf8(bytes).map_err(|_| "the description is not UTF-8 text".into())
}

fn open() -> Result<State, String> {
    let schema = schema(&text_argument(0)?)?;
    let cursor = u64::try_from(value(CONTEXT_CURSOR)).unwrap_or(0);
    let part = match &*text_argument(1)? {
        "Cursor" => Part {
            start: cursor,
            end: None,
        },
        "Block" => {
            let start = u64::try_from(value(CONTEXT_SELECTION_START));
            let end = u64::try_from(value(CONTEXT_SELECTION_END));
            let (Ok(start), Ok(end)) = (start, end) else {
                return Err("there is no marked block".into());
            };
            Part {
                start,
                end: Some(end + 1),
            }
        }
        _ => Part::default(),
    };
    let view = View::new(read(&schema, &part), part.start);
    Ok(State {
        schema,
        part,
        revision: value(CONTEXT_REVISION),
        view,
    })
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
    match open() {
        Ok(mut state) => {
            let cursor = u64::try_from(value(CONTEXT_CURSOR)).unwrap_or(0);
            state.view.go(cursor);
            let report = state.view.report();
            STATE.set(state);
            publish(report)
        }
        Err(reason) => {
            let reason: String = reason.chars().take(120).collect();
            publish(format!("X {reason}\n"))
        }
    }
}

/// The cursor moved, the document changed, or the user pressed a key.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_update(_events: i32) -> i32 {
    STATE.with_borrow_mut(|state| {
        let revision = value(CONTEXT_REVISION);
        if revision != state.revision {
            state.revision = revision;
            state.view = View::new(read(&state.schema, &state.part), state.part.start);
        }
        let action = value(CONTEXT_ACTION);
        if action < 0 {
            state
                .view
                .go(u64::try_from(value(CONTEXT_CURSOR)).unwrap_or(0));
        } else {
            turn(&mut state.view, action);
        }
        publish(state.view.report())
    })
}

/// A key in the results of F11, which stay open until Escape.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_event(_row: i32, key: i32) -> i32 {
    STATE.with_borrow_mut(|state| {
        turn(&mut state.view, i64::from(key));
        publish(state.view.report())
    })
}

fn turn(view: &mut View, key: i64) {
    match u8::try_from(key) {
        Ok(b'n') => view.turn(true),
        Ok(b'p') => view.turn(false),
        _ => {}
    }
}
