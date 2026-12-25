//! Microcode for hiewbie. The user chooses a profile file, and the plugin
//! decodes the control words from the cursor on: as rows of Decode, or as a
//! listing in a window of its own.
//!
//! The profile, the decoder and the rows are in `hiewbie-microcode-profile`.
//! This crate has the exports that the editor calls and the imports that it
//! offers.

use std::cell::RefCell;

use hiewbie_decoder_guest::{
    Call, MAX_OUTPUT, MAX_RECORD_INPUT, MAX_STATE, RecordCall, configured, decode_records, refused,
    state,
};
use hiewbie_microcode_profile::Profile;
use hiewbie_microcode_profile::listing::{PAGE, Source, Stream, page, refusal};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    fn cursor() -> i64;
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
    fn progress(from: *const u8, len: i32);
}

const ABI: i32 = 2;
/// The most bytes that one call of `read` copies.
const MAX_READ: usize = 64 * 1024;
const KEY_F5: i32 = 256 + 5;
const KEY_F6: i32 = 256 + 6;

#[derive(Default)]
struct Guest {
    /// The profile of this run and the offset of record 0.
    listing: Option<(Profile, u64)>,
    first: u64,
    output: Vec<u8>,
    /// What the host gives the decoder.
    input: Vec<u8>,
}

thread_local! {
    static GUEST: RefCell<Guest> = RefCell::default();
}

struct Document;

impl Source for Document {
    fn len(&self) -> u64 {
        // SAFETY: an import without memory arguments.
        u64::try_from(unsafe { document_len() }).unwrap_or(0)
    }

    fn read(&mut self, offset: u64, to: &mut [u8]) -> Result<(), String> {
        let mut at = offset;
        for part in to.chunks_mut(MAX_READ) {
            let start = i64::try_from(at).map_err(|_| "The offset is too large")?;
            // SAFETY: the editor writes at most `len` bytes to the buffer.
            let copied = unsafe { read(start, part.as_mut_ptr(), part.len() as i32) };
            if usize::try_from(copied) != Ok(part.len()) {
                return Err("The bytes lie outside the document".into());
            }
            at += part.len() as u64;
        }
        Ok(())
    }
}

/// Say what the module does. A profile at the limits needs more than one
/// short run, so the listing is a long one, which has to report.
fn say(text: &str) {
    // SAFETY: the editor reads `len` bytes of the text.
    unsafe { progress(text.as_ptr(), text.len() as i32) };
}

fn profile_file() -> Vec<u8> {
    // SAFETY: a zero length asks only for the size.
    let len = unsafe { argument(0, std::ptr::null_mut(), 0) };
    let mut bytes = vec![0; usize::try_from(len).unwrap_or(0)];
    if !bytes.is_empty() {
        // SAFETY: the editor writes at most `len` bytes to the buffer.
        unsafe { argument(0, bytes.as_mut_ptr(), len) };
    }
    bytes
}

impl Guest {
    fn answer(&mut self, text: String) -> i32 {
        self.output = text.into_bytes();
        self.output.len() as i32
    }

    fn list(&mut self) -> i32 {
        let Some((profile, origin)) = &self.listing else {
            return self.answer(refusal("There is no profile"));
        };
        let report = page(profile, &mut Document, *origin, self.first)
            .unwrap_or_else(|error| refusal(&error));
        self.answer(report)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    ABI
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    GUEST.with_borrow(|guest| guest.output.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    GUEST.with_borrow_mut(|guest| {
        *guest = Guest::default();
        say("Reading the profile");
        match Profile::parse(&profile_file()) {
            Ok(profile) => {
                say("Listing the records");
                // SAFETY: an import without memory arguments.
                let origin = u64::try_from(unsafe { cursor() }).unwrap_or(0);
                guest.listing = Some((profile, origin));
                guest.list()
            }
            Err(error) => guest.answer(refusal(&error)),
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_event(_row: i32, key: i32) -> i32 {
    GUEST.with_borrow_mut(|guest| {
        match key {
            KEY_F5 => {
                if let Some((profile, origin)) = &guest.listing {
                    let stream = Stream::new(profile, &Document, *origin);
                    guest.first = stream.next_page(guest.first);
                }
            }
            KEY_F6 => guest.first = guest.first.saturating_sub(PAGE),
            _ => {}
        }
        guest.list()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_input(length: i32) -> *mut u8 {
    GUEST.with_borrow_mut(|guest| {
        let length = usize::try_from(length).unwrap_or(0).min(MAX_RECORD_INPUT);
        guest.input = vec![0; length];
        guest.input.as_mut_ptr()
    })
}

/// Check the profile and keep its short form for the decode calls.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_configure(_length: i32, _decoder: i32) -> i32 {
    GUEST.with_borrow_mut(|guest| {
        let Guest { input, output, .. } = guest;
        *output = vec![0; MAX_STATE + 256];
        match Profile::parse(input) {
            Ok(profile) => configured(output, profile.stride(), &profile.name, &profile.state()),
            Err(error) => refused(output, &error),
        }
    })
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn hiewbie_decode(
    length: i32,
    address: i64,
    count: i32,
    _decoder: i32,
    profile: i32,
    before: i32,
    order: i32,
    state_bytes: i32,
    first: i64,
) -> i32 {
    let call = RecordCall {
        call: Call {
            length,
            address,
            count,
            profile,
            before,
            order,
        },
        state: state_bytes,
        first,
    };
    GUEST.with_borrow_mut(|guest| {
        let Guest { input, output, .. } = guest;
        let profile = state(input, call).and_then(Profile::from_state);
        let Some(profile) = profile else {
            return -1;
        };
        *output = vec![0; MAX_OUTPUT];
        decode_records(input, call, profile.stride(), output, |record, out| {
            profile.instruction(record, out);
        })
    })
}
