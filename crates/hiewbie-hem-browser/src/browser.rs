use std::cell::RefCell;

use hiewbie_hem::abi::{self, Registration, Service, status};
use hiewbie_hem::gateway::TextEncoding;
use hiewbie_hem::wire::{FromHelper, MAX_FRAME, Module, Reply, ToHelper};
use hiewbie_hem_portable::{GatewayExchange, Limits, Loaded, OriginalModule, Runtime};

const MAX_INPUT_BYTES: usize = hiewbie_hem_portable::MAX_SUPPORTED_MODULE_BYTES;

#[allow(unsafe_code)]
#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    /// Exchanges one copied helper frame for one copied editor reply. A
    /// non-positive result means that the parent retired or refused this run.
    fn hem_exchange(
        request: *const u8,
        request_length: usize,
        reply: *mut u8,
        reply_capacity: usize,
    ) -> i32;

    /// Publishes an informational helper frame without waiting for a reply.
    fn hem_notify(message: *const u8, message_length: usize);
}

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static LOADED: RefCell<Option<Loaded>> = const { RefCell::new(None) };
}

fn module(registration: &Registration) -> Module {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    Module {
        flags: registration.flags,
        sdk: registration.sdk,
        version: registration.version,
        short_name: text(&registration.short_name),
        name: text(&registration.name),
        about: [
            text(&registration.about[0]),
            text(&registration.about[1]),
            text(&registration.about[2]),
        ],
        unload: registration.unload != 0,
        hem2hem: registration.hem2hem != 0,
    }
}

fn publish(message: FromHelper) {
    OUTPUT.with_borrow_mut(|output| *output = message.encode());
}

fn notify(message: FromHelper) {
    let encoded = message.encode();
    // The import reads this immutable span during the call and does not retain
    // the pointer. The dedicated worker cannot call another Rust export until
    // the import returns.
    #[allow(unsafe_code)]
    unsafe {
        hem_notify(encoded.as_ptr(), encoded.len());
    }
}

#[derive(Default)]
struct BrowserExchange;

impl GatewayExchange for BrowserExchange {
    fn service_allowed(&mut self, _service: Service) -> bool {
        true
    }

    fn request(&mut self, request: hiewbie_hem::wire::Request) -> Reply {
        let encoded = FromHelper::Request(request).encode();
        let mut reply = vec![0; MAX_FRAME];
        // Both spans live for the complete synchronous import. JavaScript
        // copies the request before waiting and copies the reply before return.
        #[allow(unsafe_code)]
        let length = unsafe {
            hem_exchange(
                encoded.as_ptr(),
                encoded.len(),
                reply.as_mut_ptr(),
                reply.len(),
            )
        };
        let Ok(length) = usize::try_from(length) else {
            return Reply::Status(status::ERROR);
        };
        if length == 0 || length > reply.len() {
            return Reply::Status(status::ERROR);
        }
        reply.truncate(length);
        match ToHelper::decode(&reply) {
            Ok(ToHelper::Reply(reply)) => reply,
            _ => Reply::Status(status::ERROR),
        }
    }

    fn note(&mut self, text: String) {
        notify(FromHelper::Note(text));
    }

    fn decode(&mut self, bytes: &[u8], _encoding: TextEncoding) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    fn encode(&mut self, text: &str, _encoding: TextEncoding) -> Vec<u8> {
        text.as_bytes().to_vec()
    }

    fn gate_requested(&mut self, short_name: &[u8], result: i32) {
        notify(FromHelper::GateRequested {
            short_name: String::from_utf8_lossy(short_name).into_owned(),
            result,
        });
    }
}

fn fail(detail: impl Into<String>) -> u32 {
    publish(FromHelper::LoadFailed {
        status: status::ERROR,
        detail: detail.into(),
    });
    0
}

/// Reserves the exact user-selected module bytes. The pointer remains stable
/// until the next reserve or initialization call.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hb_reserve(length: usize) -> *mut u8 {
    if length == 0 || length > MAX_INPUT_BYTES {
        return std::ptr::null_mut();
    }
    INPUT.with_borrow_mut(|input| {
        input.resize(length, 0);
        input.as_mut_ptr()
    })
}

/// Verifies, loads, and registers the reserved original HEM module.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hb_initialize() -> u32 {
    LOADED.with_borrow_mut(|loaded| *loaded = None);
    let bytes = INPUT.take();
    let Some(profile) = OriginalModule::identify(&bytes) else {
        return fail("the module has no qualified portable HEM profile");
    };
    let runtime = match Runtime::with_original_module(
        profile,
        bytes,
        Limits::for_original_module(profile),
        BrowserExchange,
    ) {
        Ok(runtime) => runtime,
        Err(error) => return fail(error.to_string()),
    };
    let loaded = match runtime.initialize() {
        Ok(loaded) => loaded,
        Err(error) => return fail(error.to_string()),
    };
    publish(FromHelper::Loaded(module(&loaded.registration)));
    LOADED.with_borrow_mut(|slot| *slot = Some(loaded));
    1
}

/// Invokes the loaded module with the same checked call structure as the
/// native helper and publishes one `Returned` frame.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hb_invoke(flags: u32, columns: u32, rows: u32, file_hash: u32) -> u32 {
    LOADED.with_borrow_mut(|loaded| {
        let Some(loaded) = loaded.as_mut() else {
            return fail("the portable HEM module is not loaded");
        };
        match loaded.invoke(abi::Invocation {
            flags,
            columns,
            rows,
            file_hash,
        }) {
            Ok(result) => {
                publish(FromHelper::Returned {
                    result: result.result,
                    actions: result.returned.actions,
                    offset: result.returned.offset,
                    mode: result.returned.mode,
                    hooks: 0,
                });
                1
            }
            Err(error) => fail(error.to_string()),
        }
    })
}

/// Runs the bounded unload lifecycle and publishes its status.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hb_unload() -> u32 {
    LOADED.with_borrow_mut(|loaded| {
        let Some(mut loaded) = loaded.take() else {
            return fail("the portable HEM module is not loaded");
        };
        match loaded.unload() {
            Ok(result) => {
                publish(FromHelper::Unloaded { result });
                1
            }
            Err(error) => fail(error.to_string()),
        }
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hb_output() -> *const u8 {
    OUTPUT.with_borrow(|output| output.as_ptr())
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hb_output_length() -> usize {
    OUTPUT.with_borrow(Vec::len)
}
