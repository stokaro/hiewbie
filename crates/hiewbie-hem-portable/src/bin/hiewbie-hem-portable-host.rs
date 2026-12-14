//! Runs one qualified original HEM module in the portable interpreter process.
//!
//! The parent editor owns supervision and can stop this process while a guest
//! call or a gateway answer is pending. The child owns all interpreter state;
//! ending it therefore retires the module without retaining guest globals.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{self, ExitCode};
use std::rc::Rc;

use hiewbie_hem::abi::{self, Registration, status};
use hiewbie_hem::gateway::TextEncoding;
use hiewbie_hem::wire::{self, FromHelper, Module, Reply, Request, ToHelper};
use hiewbie_hem_portable::{GatewayExchange, Limits, OriginalModule, Runtime};
use retrowin32::trace;

const PROTOCOL_FAILURE: u8 = 3;
const MODULE_FAILURE: u8 = 1;

struct Channel {
    input: Box<dyn Read>,
    output: Box<dyn Write>,
}

impl Channel {
    fn stdio() -> Self {
        Self {
            input: Box::new(io::stdin()),
            output: Box::new(io::stdout()),
        }
    }

    fn send(&mut self, message: &FromHelper) -> io::Result<()> {
        wire::write_frame(&mut self.output, &message.encode())?;
        self.output.flush()
    }

    fn receive(&mut self) -> io::Result<Option<ToHelper>> {
        let Some(frame) = wire::read_frame(&mut self.input)? else {
            return Ok(None);
        };
        Ok(Some(ToHelper::decode(&frame)?))
    }

    fn ask(&mut self, request: Request) -> io::Result<Reply> {
        self.send(&FromHelper::Request(request))?;
        match self.receive()? {
            Some(ToHelper::Reply(reply)) => Ok(reply),
            Some(_) => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the editor sent a command while a gateway reply was pending",
            )),
            None => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the editor closed the gateway while a reply was pending",
            )),
        }
    }
}

#[derive(Clone)]
struct ProtocolExchange {
    channel: Rc<RefCell<Channel>>,
}

impl ProtocolExchange {
    fn fail() -> ! {
        process::exit(i32::from(PROTOCOL_FAILURE))
    }
}

impl GatewayExchange for ProtocolExchange {
    fn service_allowed(&mut self, _service: abi::Service) -> bool {
        true
    }

    fn request(&mut self, request: Request) -> Reply {
        self.channel
            .borrow_mut()
            .ask(request)
            .unwrap_or_else(|_| Self::fail())
    }

    fn note(&mut self, text: String) {
        if self
            .channel
            .borrow_mut()
            .send(&FromHelper::Note(text))
            .is_err()
        {
            Self::fail();
        }
    }

    fn decode(&mut self, bytes: &[u8], _encoding: TextEncoding) -> String {
        // The two qualified initial profiles use ASCII for every dynamically
        // reached string. Expanding the profile requires an exact OEM/ANSI
        // codec and its own oracle evidence.
        String::from_utf8_lossy(bytes).into_owned()
    }

    fn encode(&mut self, text: &str, _encoding: TextEncoding) -> Vec<u8> {
        text.as_bytes().to_vec()
    }

    fn gate_requested(&mut self, short_name: &[u8], result: i32) {
        if self
            .channel
            .borrow_mut()
            .send(&FromHelper::GateRequested {
                short_name: String::from_utf8_lossy(short_name).into_owned(),
                result,
            })
            .is_err()
        {
            Self::fail();
        }
    }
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

fn load_failed(channel: &Rc<RefCell<Channel>>, status: i32, detail: String) -> ExitCode {
    let _ = channel
        .borrow_mut()
        .send(&FromHelper::LoadFailed { status, detail });
    ExitCode::from(MODULE_FAILURE)
}

fn module_bytes(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| {
        let name = path
            .file_name()
            .map_or_else(|| "module".into(), |name| name.to_string_lossy());
        format!("cannot read {name}: {error}")
    })
}

fn run() -> ExitCode {
    let channel = Rc::new(RefCell::new(Channel::stdio()));
    if channel
        .borrow_mut()
        .send(&FromHelper::Hello {
            protocol: wire::PROTOCOL,
            pointer_bits: 32,
        })
        .is_err()
    {
        return ExitCode::from(PROTOCOL_FAILURE);
    }

    let mut arguments = std::env::args_os().skip(1);
    let Some(path) = arguments.next() else {
        return load_failed(
            &channel,
            status::LOAD_DLL,
            "the portable HEM host needs one module path".into(),
        );
    };
    let primary_bytes = match module_bytes(Path::new(&path)) {
        Ok(module) => module,
        Err(detail) => return load_failed(&channel, status::LOAD_DLL, detail),
    };
    let Some(profile) = OriginalModule::identify(&primary_bytes) else {
        return load_failed(
            &channel,
            status::LOAD_DLL,
            "the module has no qualified portable HEM profile".into(),
        );
    };
    let mut peers = Vec::new();
    for path in arguments {
        let bytes = match module_bytes(Path::new(&path)) {
            Ok(module) => module,
            Err(detail) => return load_failed(&channel, status::LOAD_DLL, detail),
        };
        let Some(peer) = OriginalModule::identify(&bytes) else {
            return load_failed(
                &channel,
                status::LOAD_DLL,
                "a peer module has no qualified portable HEM profile".into(),
            );
        };
        peers.push((peer, bytes));
    }
    let exchange = ProtocolExchange {
        channel: Rc::clone(&channel),
    };
    let mut loaded = match Runtime::with_original_peers(
        profile,
        primary_bytes,
        peers,
        Limits::for_original_module(profile),
        exchange,
    )
    .and_then(Runtime::initialize)
    {
        Ok(loaded) => loaded,
        Err(error) => return load_failed(&channel, status::LOAD_DLL, error.to_string()),
    };
    if channel
        .borrow_mut()
        .send(&FromHelper::Loaded(module(&loaded.registration)))
        .is_err()
    {
        return ExitCode::from(PROTOCOL_FAILURE);
    }
    for peer in &loaded.peers {
        if channel
            .borrow_mut()
            .send(&FromHelper::PeerLoaded(module(peer)))
            .is_err()
        {
            return ExitCode::from(PROTOCOL_FAILURE);
        }
    }

    loop {
        let message = match channel.borrow_mut().receive() {
            Ok(message) => message,
            Err(_) => return ExitCode::from(PROTOCOL_FAILURE),
        };
        match message {
            Some(ToHelper::Invoke(call)) => match loaded.invoke(call) {
                Ok(returned) => {
                    let result = returned.result;
                    let actions = returned.returned.actions;
                    let offset = returned.returned.offset;
                    let mode = returned.returned.mode;
                    for clipboard in returned.clipboard {
                        if channel
                            .borrow_mut()
                            .send(&FromHelper::Clipboard {
                                format: clipboard.format,
                                bytes: clipboard.bytes,
                            })
                            .is_err()
                        {
                            return ExitCode::from(PROTOCOL_FAILURE);
                        }
                    }
                    let returned = FromHelper::Returned {
                        result,
                        actions,
                        offset,
                        mode,
                        hooks: 0,
                    };
                    if channel.borrow_mut().send(&returned).is_err() {
                        return ExitCode::from(PROTOCOL_FAILURE);
                    }
                }
                Err(error) => {
                    let _ = channel
                        .borrow_mut()
                        .send(&FromHelper::Note(error.to_string()));
                    return ExitCode::from(MODULE_FAILURE);
                }
            },
            Some(ToHelper::Unload) => {
                let result = match loaded.unload() {
                    Ok(result) => result,
                    Err(error) => {
                        let _ = channel
                            .borrow_mut()
                            .send(&FromHelper::Note(error.to_string()));
                        status::ERROR
                    }
                };
                let _ = channel.borrow_mut().send(&FromHelper::Unloaded { result });
                return ExitCode::SUCCESS;
            }
            Some(ToHelper::Reply(_) | ToHelper::Screen { .. } | ToHelper::Key(_)) => {
                return ExitCode::from(PROTOCOL_FAILURE);
            }
            None => {
                let _ = loaded.unload();
                return ExitCode::SUCCESS;
            }
        }
    }
}

fn write_trace(record: &trace::Record) {
    eprintln!("{}/{}", record.context, record.msg);
}

fn main() -> ExitCode {
    if let Ok(scheme) = std::env::var("HIEWBIE_HEM_TRACE") {
        trace::set_output(write_trace);
        trace::set_scheme(&scheme);
    }
    run()
}
