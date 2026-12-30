//! The dedicated worker owns the only host import and invokes the exports
//! sequentially. No Rust references are formed from JavaScript pointers.

use std::{cell::RefCell, io, sync::Arc};

use hiewbie_core::annotations::sidecar::MAX_SIDECAR_BYTES;
use hiewbie_core::screen::MAX_SCREEN_BYTES;
use hiewbie_core::{ByteSource, EditSnapshot, FileOffset, MAX_READ_BYTES, MAX_SCRIPT_BYTES};

use crate::session::blocks::MAX_BROWSER_FILE_BYTES;
use crate::session::hem::HemMessage;
use crate::session::{CopyChunk, Frame, Request, Session, encode_screen_snapshot};

// Crypt source is limited to 16 KiB before JSON escaping, and the private data
// of an extension to 64 KiB before it is written as hexadecimal.
const MAX_REQUEST_BYTES: usize = {
    let script = hiewbie_core::transform::MAX_TRANSFORM_SOURCE * 6;
    let data = hiewbie_plugin::MAX_STATE_BYTES * 2;
    (if script > data { script } else { data }) + 512
};

#[allow(unsafe_code)]
#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn read_local_file(offset: u64, destination: *mut u8, length: usize) -> i32;
}

#[allow(unsafe_code)]
#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn read_edit_snapshot(id: u32, offset: u64, destination: *mut u8, length: usize) -> i32;
    fn release_edit_snapshot(id: u32);
    /// Milliseconds of the worker's monotonic clock, `performance.now()`.
    fn monotonic_ms() -> f64;
}

/// The worker's clock, for the deadline of an extension's decoder batch.
pub(crate) fn monotonic() -> std::time::Duration {
    // The worker gives a finite, non-negative number of milliseconds.
    #[allow(unsafe_code)]
    let milliseconds = unsafe { monotonic_ms() };
    if milliseconds.is_finite() && milliseconds >= 0.0 {
        std::time::Duration::from_secs_f64(milliseconds / 1000.0)
    } else {
        std::time::Duration::ZERO
    }
}

#[derive(Debug)]
struct BrowserSnapshot {
    id: u32,
    length: u64,
}

impl EditSnapshot for BrowserSnapshot {
    fn len(&self) -> u64 {
        self.length
    }

    fn read_exact_at(&self, offset: FileOffset, output: &mut [u8]) -> io::Result<()> {
        let length = output.len();
        if length > MAX_READ_BYTES
            || offset
                .get()
                .checked_add(length as u64)
                .is_none_or(|end| end > self.length)
        {
            return Err(io::Error::other("invalid browser snapshot read range"));
        }
        // The worker borrows this linear-memory span only during the call.
        #[allow(unsafe_code)]
        let read =
            unsafe { read_edit_snapshot(self.id, offset.get(), output.as_mut_ptr(), length) };
        if read != length as i32 {
            return Err(io::Error::other(
                "browser import snapshot could not be read",
            ));
        }
        Ok(())
    }
}

impl Drop for BrowserSnapshot {
    fn drop(&mut self) {
        // This ID is owned by the snapshot until its last shared reference drops.
        #[allow(unsafe_code)]
        unsafe {
            release_edit_snapshot(self.id)
        }
    }
}

struct BrowserSource {
    length: u64,
    member: Option<hiewbie_core::MemorySource>,
}

impl ByteSource for BrowserSource {
    fn from_member(bytes: Vec<u8>) -> io::Result<Self> {
        Ok(Self {
            length: bytes.len() as u64,
            member: Some(hiewbie_core::MemorySource::new(bytes)),
        })
    }

    fn len(&self) -> u64 {
        self.length
    }

    fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
        let length = output.len();
        if length > MAX_READ_BYTES
            || offset.get() > self.length
            || length as u64 > self.length - offset.get()
        {
            return Err(io::Error::other("invalid browser file read range"));
        }
        if let Some(member) = &mut self.member {
            return member.read_at(offset, output);
        }
        // The worker copies exactly length bytes into this live mutable buffer
        // synchronously. It checks the linear-memory bounds and does not retain
        // the pointer or call another Rust export during this import.
        #[allow(unsafe_code)]
        let read = unsafe { read_local_file(offset.get(), output.as_mut_ptr(), length) };
        if read != length as i32 {
            return Err(io::Error::other("local file read failed or was truncated"));
        }
        Ok(length)
    }
}

thread_local! {
    static SESSION: RefCell<Option<Session<BrowserSource>>> = const { RefCell::new(None) };
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static DISPLAYED: RefCell<Option<Frame>> = const { RefCell::new(None) };
}

fn with_session(run: impl FnOnce(&mut Session<BrowserSource>) -> u32) -> u32 {
    SESSION.with_borrow_mut(|session| session.as_mut().map_or(0, run))
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_open(length: u64) -> u32 {
    if length > MAX_BROWSER_FILE_BYTES {
        return 0;
    }
    SESSION.with_borrow_mut(|session| {
        let source = BrowserSource {
            length,
            member: None,
        };
        if let Some(session) = session {
            session.reopen(source);
        } else {
            *session = Some(Session::new(source));
        }
    });
    DISPLAYED.with_borrow_mut(|frame| *frame = None);
    1
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_dirty() -> u32 {
    with_session(|session| u32::from(session.dirty()))
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_complete_save(length: u64) -> u32 {
    if length > MAX_BROWSER_FILE_BYTES {
        return 0;
    }
    with_session(|session| {
        if session.in_member() {
            return 0;
        }
        session.complete_save(BrowserSource {
            length,
            member: None,
        });
        1
    })
}

/// The returned input location is stable until the next reserve.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_reserve(length: usize) -> *mut u8 {
    reserve(length, MAX_REQUEST_BYTES)
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_reserve_macro(length: usize) -> *mut u8 {
    reserve(length, MAX_SCRIPT_BYTES)
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_reserve_annotations(length: usize) -> *mut u8 {
    reserve(length, MAX_SIDECAR_BYTES)
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_annotations_start(import: bool) -> u32 {
    with_session(|session| {
        let start = INPUT.with_borrow(|input| {
            session.start_annotation_transfer(import.then_some(input.as_slice()))
        });
        if let Err(error) = start {
            session.error(error);
            return 0;
        }
        1
    })
}

/// Return 1 while hashing, 2 after verified import or export, and 0 on error.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_annotations_step() -> u32 {
    with_session(|session| match session.step_annotation_transfer() {
        Ok(None) => 1,
        Ok(Some(bytes)) => {
            OUTPUT.with_borrow_mut(|output| *output = bytes);
            2
        }
        Err(error) => {
            session.error(error);
            0
        }
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_annotations_cancel() {
    with_session(|session| {
        session.cancel_annotation_transfer();
        1
    });
}

fn reserve(length: usize, limit: usize) -> *mut u8 {
    if length > limit {
        return std::ptr::null_mut();
    }
    INPUT.with_borrow_mut(|input| {
        input.resize(length, 0);
        input.as_mut_ptr()
    })
}

/// Reserve room for one complete binary `.hxe` extension.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_reserve_extension(length: usize) -> *mut u8 {
    reserve(length, hiewbie_core::extensions::MAX_ARTIFACT_BYTES)
}

/// Register the reserved artifact. The frame reports the outcome.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_register_extension() -> u32 {
    with_session(|session| {
        INPUT.with_borrow(|input| session.register_extension(input));
        1
    })
}

/// Reserve one copied HEM wire frame, or the path used to begin a run.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_reserve_hem(length: usize) -> *mut u8 {
    reserve(length, hiewbie_hem::wire::MAX_FRAME)
}

/// Begin one browser-owned HEM transaction. The reserved bytes are its path.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_hem_begin() -> u32 {
    with_session(|session| {
        let path = INPUT.with_borrow(|input| String::from_utf8(input.clone()));
        let Ok(path) = path else {
            session.error("The HEM path is not UTF-8");
            return 0;
        };
        let (ticket, invocation) = session.begin_hem(path);
        let mut record = Vec::with_capacity(20);
        record.extend_from_slice(&invocation.flags.to_le_bytes());
        record.extend_from_slice(&invocation.columns.to_le_bytes());
        record.extend_from_slice(&invocation.rows.to_le_bytes());
        record.extend_from_slice(&invocation.file_hash.to_le_bytes());
        record.extend_from_slice(&ticket.to_le_bytes());
        OUTPUT.with_borrow_mut(|output| *output = record);
        ticket
    })
}

/// Copy the exact open document as one bounded FileGrant wire frame. The
/// editor worker sends this to the isolated HEM worker before invocation.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_hem_document_grant(ticket: u32) -> u32 {
    with_session(|session| match session.hem_document_grant(ticket) {
        Ok(frame) => {
            OUTPUT.with_borrow_mut(|output| *output = frame);
            1
        }
        Err(error) => {
            session.error(error);
            0
        }
    })
}

/// Handle one frame copied from the HEM child worker. Returns 1 with an
/// immediate reply in the output, 2 while the child waits for the page, or 3
/// after an informational frame changed the editor state.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_hem_message() -> u32 {
    with_session(|session| {
        let result = INPUT.with_borrow(|input| session.hem_message(input));
        match result {
            Ok(HemMessage::Reply(bytes)) => {
                OUTPUT.with_borrow_mut(|output| *output = bytes);
                1
            }
            Ok(HemMessage::Waiting) => 2,
            Ok(HemMessage::Notice) => 3,
            Err(error) => {
                session.error(error);
                0
            }
        }
    })
}

/// Answer the pending HEM request. The reserved bytes are both UTF-8 text and
/// the exact byte answer for a dual field; the request kind chooses which one.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_hem_answer(ticket: u32, status: i32, key: u32, hex: u32) -> u32 {
    with_session(|session| {
        let bytes = INPUT.with_borrow(Clone::clone);
        let text = String::from_utf8(bytes.clone()).unwrap_or_default();
        match session.answer_hem(ticket, status, key, text, bytes, hex != 0) {
            Ok(bytes) => {
                OUTPUT.with_borrow_mut(|output| *output = bytes);
                1
            }
            Err(error) => {
                session.error(error);
                0
            }
        }
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_hem_apply(ticket: u32) -> u32 {
    with_session(|session| match session.apply_hem(ticket) {
        Ok(()) => 1,
        Err(error) => {
            session.error(error);
            0
        }
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_hem_discard(ticket: u32) -> u32 {
    with_session(|session| match session.discard_hem(ticket) {
        Ok(()) => 1,
        Err(error) => {
            session.error(error);
            0
        }
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_hem_close(ticket: u32) -> u32 {
    with_session(|session| match session.close_hem(ticket) {
        Ok(()) => 1,
        Err(error) => {
            session.error(error);
            0
        }
    })
}

/// Reserve room for a file the user chose for an argument of an extension.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_reserve_extension_file(length: usize) -> *mut u8 {
    reserve(length, hiewbie_core::extensions::MAX_LARGE_FILE_BYTES)
}

/// Keep the reserved file for one argument of the extension in a catalog row.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_set_extension_file(index: usize, argument: usize) -> u32 {
    with_session(|session| {
        // The file can be large, so the session takes it over.
        let file = INPUT.take();
        session.set_extension_file(index, argument, file);
        1
    })
}

/// Pass the reserved file to the prompt of an open format view.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_answer_extension_screen(ticket: u32) -> u32 {
    with_session(|session| {
        session.answer_screen_file(ticket, INPUT.take());
        1
    })
}

/// Run one fuel slice of the running analysis. Returns 1 while it is still
/// running, 2 once it has finished, and 3 while it waits for a request, so the
/// worker stops at the boundary.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_extension_step(ticket: u32, elapsed_ms: u32) -> u32 {
    with_session(|session| {
        session.request(Request::ExtensionStep { ticket, elapsed_ms });
        if session.extension_waits(ticket) {
            3
        } else if session.extension_running(ticket) {
            1
        } else {
            2
        }
    })
}

/// Copy the data that goes with the request of the running analysis to the
/// output. Return 0 when it waits with none.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_extension_request_body(ticket: u32) -> u32 {
    with_session(|session| {
        let Some(bytes) = session.extension_request_body(ticket) else {
            return 0;
        };
        OUTPUT.with_borrow_mut(|output| {
            output.clear();
            output.extend_from_slice(bytes);
        });
        1
    })
}

/// Reserve room for a part of an answer, with at most 64 KiB.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_reserve_extension_answer(length: usize) -> *mut u8 {
    reserve(length, 64 * 1024)
}

/// Pass the reserved part on to the analysis that waits for it. An empty part
/// ends the answer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_add_extension_answer(ticket: u32, number: u32) -> u32 {
    with_session(|session| {
        let part = INPUT.take();
        session.add_extension_answer(ticket, number, part);
        1
    })
}

/// Run one fuel slice of the extension that follows the cursor.
/// `previous_ms` is how long the last call took. Returns 0 when it has nothing
/// to do, 1 while it is still running, and 2 when the view changed.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_extension_follow_step(previous_ms: u32) -> u32 {
    with_session(|session| {
        let previous = std::time::Duration::from_millis(u64::from(previous_ms));
        match session.step_extension_follow(previous) {
            hiewbie_plugin::FollowStep::Idle => 0,
            hiewbie_plugin::FollowStep::Running => 1,
            hiewbie_plugin::FollowStep::Changed | hiewbie_plugin::FollowStep::Failed(_) => 2,
        }
    })
}

/// Copy what the extension behind the open results derived to the output.
/// Return 0 when the results are gone or have none.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_extension_output(ticket: u32) -> u32 {
    with_session(|session| {
        let Some(bytes) = session.extension_output(ticket) else {
            return 0;
        };
        OUTPUT.with_borrow_mut(|output| {
            output.clear();
            output.extend_from_slice(bytes);
        });
        1
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_start_macro() -> u32 {
    with_session(|session| {
        INPUT.with_borrow(|input| session.start_macro(input));
        1
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_request() -> u32 {
    with_session(|session| {
        let request = INPUT.with_borrow(|input| {
            if input.len() > MAX_REQUEST_BYTES {
                session.error("Browser command exceeds the input limit");
                return None;
            }
            Some(serde_json::from_slice::<Request>(input))
        });
        let Some(request) = request else { return 1 };
        match request {
            Ok(request) => session.request(request),
            Err(error) => session.error(format_args!("Invalid browser command ({error})")),
        }
        1
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_command_catalog() -> u32 {
    let Ok(bytes) = serde_json::to_vec(&crate::command_catalog::catalog()) else {
        return 0;
    };
    OUTPUT.with_borrow_mut(|output| *output = bytes);
    1
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_encoding_catalog() -> u32 {
    let Ok(bytes) = serde_json::to_vec(&hiewbie_core::encoding::support_matrix()) else {
        return 0;
    };
    OUTPUT.with_borrow_mut(|output| *output = bytes);
    1
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_frame() -> u32 {
    with_session(|session| {
        let frame = session.frame();
        let Ok(bytes) = serde_json::to_vec(&frame) else {
            return 0;
        };
        OUTPUT.with_borrow_mut(|output| *output = bytes);
        DISPLAYED.with_borrow_mut(|displayed| *displayed = Some(frame));
        1
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_reserve_screen(length: usize) -> *mut u8 {
    reserve(length, MAX_SCREEN_BYTES)
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_screen() -> u32 {
    with_session(|session| {
        let encoded = INPUT.with_borrow(|input| encode_screen_snapshot(input));
        let Some(bytes) = encoded else { return 0 };
        if !session.request_screen() {
            return 0;
        }
        OUTPUT.with_borrow_mut(|output| *output = bytes);
        1
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_export() -> u32 {
    with_session(|session| match session.export() {
        Ok(bytes) => {
            OUTPUT.with_borrow_mut(|output| *output = bytes);
            1
        }
        Err(error) => {
            session.error(error);
            0
        }
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_copy_start() -> u32 {
    with_session(|session| match session.start_copy_export() {
        Ok(length) => {
            OUTPUT.with_borrow_mut(|output| *output = length.to_le_bytes().to_vec());
            1
        }
        Err(error) => {
            session.error(error);
            0
        }
    })
}

/// Return 1 for a source/data part, 2 for completion, and 0 for failure.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_copy_step() -> u32 {
    with_session(|session| match session.step_copy_export() {
        Ok(CopyChunk::Source(range)) => {
            let mut record = Vec::with_capacity(17);
            record.push(1);
            record.extend_from_slice(&range.offset.get().to_le_bytes());
            record.extend_from_slice(&range.len.to_le_bytes());
            OUTPUT.with_borrow_mut(|output| *output = record);
            1
        }
        Ok(CopyChunk::Bytes(bytes)) => {
            let mut record = Vec::with_capacity(5 + bytes.len());
            record.push(2);
            record.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            record.extend_from_slice(&bytes);
            OUTPUT.with_borrow_mut(|output| *output = record);
            1
        }
        Ok(CopyChunk::Complete) => {
            OUTPUT.with_borrow_mut(Vec::clear);
            2
        }
        Err(error) => {
            session.error(error);
            0
        }
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_copy_cancel() {
    let _ = with_session(|session| {
        session.cancel_copy_export();
        1
    });
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_patch_start(ticket: u32) -> u32 {
    with_session(|session| match session.start_patch_export(ticket) {
        Ok(()) => 1,
        Err(error) => {
            session.error(error);
            0
        }
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_crypt_preview(ticket: u32) -> u32 {
    with_session(|session| {
        let Some(bytes) = session.crypt_output(ticket) else {
            return 0;
        };
        OUTPUT.with_borrow_mut(|output| {
            output.clear();
            output.extend_from_slice(bytes);
        });
        1
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_import_block(ticket: u32, id: u32, length: u64) -> u32 {
    let snapshot = Arc::new(BrowserSnapshot { id, length });
    with_session(
        |session| match session.apply_browser_block_import(ticket, snapshot) {
            Ok(()) => 1,
            Err(error) => {
                session.error(error);
                0
            }
        },
    )
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_raw_block() -> u32 {
    with_session(|session| match session.browser_raw_block_range() {
        Ok(range) => {
            OUTPUT.with_borrow_mut(|output| {
                output.clear();
                output.extend_from_slice(&range.offset.get().to_le_bytes());
                output.extend_from_slice(&range.len.to_le_bytes());
            });
            1
        }
        Err(error) => {
            session.error(error);
            0
        }
    })
}

/// Return 1 while encoding, 2 for completion, and 0 for failure.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_patch_step() -> u32 {
    with_session(|session| match session.step_patch_export() {
        Ok((complete, bytes)) => {
            OUTPUT.with_borrow_mut(|output| *output = bytes);
            if complete { 2 } else { 1 }
        }
        Err(error) => {
            session.error(error);
            0
        }
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_patch_cancel() {
    let _ = with_session(|session| {
        session.cancel_patch_export();
        1
    });
}

/// The output remains valid until another frame or snapshot is generated.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_output() -> *const u8 {
    OUTPUT.with_borrow(|output| output.as_ptr())
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hx_output_length() -> usize {
    OUTPUT.with_borrow(Vec::len)
}
