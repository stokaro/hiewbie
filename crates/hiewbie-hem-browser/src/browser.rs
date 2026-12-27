use std::cell::RefCell;

use hiewbie_hem::abi::{self, Registration, Service, status};
use hiewbie_hem::gateway::TextEncoding;
use hiewbie_hem::wire::{Dep, FromHelper, MAX_FRAME, Module, Reply, ToHelper};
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
    static NAME: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static LOADED: RefCell<Option<Loaded>> = const { RefCell::new(None) };
}

fn module(registration: &Registration, load_address: u32) -> Module {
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
        load_address: Some(load_address),
        dep: Dep::NotApplicable,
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
        dep: Dep::NotApplicable,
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

/// Reserves the selected module's basename separately from its image bytes.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hb_reserve_name(length: usize) -> *mut u8 {
    if length == 0 || length > 255 {
        return std::ptr::null_mut();
    }
    NAME.with_borrow_mut(|name| {
        name.resize(length, 0);
        name.as_mut_ptr()
    })
}

/// Validates, loads, and registers the selected original HEM module.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hb_initialize() -> u32 {
    LOADED.with_borrow_mut(|loaded| *loaded = None);
    let name = NAME.take();
    let Ok(name) = std::str::from_utf8(&name) else {
        return fail("the portable HEM module name is invalid");
    };
    if name.is_empty()
        || !name.to_ascii_lowercase().ends_with(".hem")
        || name
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\'))
    {
        return fail("the portable HEM module name is invalid");
    }
    let bytes = INPUT.take();
    let profile = OriginalModule::identify(&bytes);
    let runtime = match Runtime::with_restricted_peers(
        name,
        bytes,
        Vec::new(),
        Limits::for_portable_module(),
        BrowserExchange,
    ) {
        Ok(runtime) => runtime,
        Err(error) => return fail(error.to_string()),
    };
    let loaded = match runtime.initialize() {
        Ok(loaded) => loaded,
        Err(error) => return fail(error.to_string()),
    };
    let registered = module(&loaded.registration, loaded.load_address);
    if loaded.peer_only() {
        // A module with only a Hem2Hem gate serves other modules: it
        // registers and unloads, and nothing invokes it.
        let mut loaded = loaded;
        let _ = loaded.unload();
        publish(FromHelper::PeerOnly(registered));
        return 0;
    }
    publish(FromHelper::Loaded(registered));
    let qualification = match profile {
        Some(OriginalModule::PeEntryPointHere105) => {
            "Qualified browser replay for PeEntryPointHere 1.05. It exercises document +             reads, a reviewed write, address mapping, and a confirmation."
        }
        Some(OriginalModule::XorBlock100) => {
            "Qualified browser replay for XorBlock 1.00. It exercises document reads, +             reviewed block writes, guest memory, and text or hex input."
        }
        _ => "This module is running as best effort; its behavior has no browser parity claim",
    };
    notify(FromHelper::Note(qualification.into()));
    LOADED.with_borrow_mut(|slot| *slot = Some(loaded));
    1
}

/// Grants the editor's bounded document snapshot before the guest invocation.
/// The reserved bytes are exactly one FileGrant wire frame.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn hb_grant() -> u32 {
    let frame = INPUT.take();
    let Ok(ToHelper::FileGrant {
        path,
        bytes,
        writable,
        exists,
    }) = ToHelper::decode(&frame)
    else {
        return fail("the portable HEM document grant is invalid");
    };
    LOADED.with_borrow_mut(|loaded| {
        let Some(loaded) = loaded.as_mut() else {
            return fail("the portable HEM module is not loaded");
        };
        match loaded.grant_file(path, bytes, writable, exists) {
            Ok(()) => 1,
            Err(error) => fail(error),
        }
    })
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
                if result.result >= 0 {
                    for output in loaded.take_file_outputs() {
                        notify(FromHelper::FileOutput {
                            path: output.path,
                            bytes: output.bytes,
                        });
                    }
                    for output in loaded.take_file_time_outputs() {
                        notify(FromHelper::FileTimeOutput {
                            path: output.path,
                            modified_unix_nanos: output.modified_unix_nanos,
                        });
                    }
                } else {
                    loaded.discard_file_time_outputs();
                }
                publish(FromHelper::Returned {
                    result: result.result,
                    actions: result.returned.actions,
                    offset: result.returned.offset,
                    mode: result.returned.mode,
                    hooks: 0,
                    memory: loaded.memory_stats(),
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
                publish(FromHelper::Unloaded {
                    result,
                    memory: loaded.memory_stats(),
                });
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
