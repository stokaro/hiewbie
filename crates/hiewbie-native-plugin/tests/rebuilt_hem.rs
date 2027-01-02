//! A HEM module that the C compiler of the system builds runs in the worker,
//! and this test answers its calls as the editor does.
#![cfg(unix)]

use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::{self, JoinHandle};

use hiewbie_hem::abi::{Invocation, find, flag, names, status};
use hiewbie_hem::wire::{self, FromHelper, Reply, Request, ToHelper};
use hiewbie_native_plugin::hem;

const SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/every_call.c");

fn build(source: &Path, folder: &Path) -> PathBuf {
    let library = folder.join("module.so");
    let status = Command::new("cc")
        .args([
            "-std=c11", "-Wall", "-Wextra", "-Werror", "-shared", "-fPIC",
        ])
        .arg(concat!("-I", env!("CARGO_MANIFEST_DIR"), "/include"))
        .arg(source)
        .arg("-o")
        .arg(&library)
        .status()
        .expect("the C compiler of the system");
    assert!(status.success());
    library
}

struct Editor {
    pipe: UnixStream,
    worker: Option<JoinHandle<std::io::Result<()>>>,
}

impl Editor {
    fn load(library: &Path) -> Self {
        let (pipe, other) = UnixStream::pair().unwrap();
        let library = library.to_owned();
        let input = other.try_clone().unwrap();
        let worker = thread::spawn(move || hem::serve(&library, input, other));
        let mut editor = Self {
            pipe,
            worker: Some(worker),
        };
        assert_eq!(
            editor.receive(),
            FromHelper::Hello {
                protocol: wire::PROTOCOL,
                pointer_bits: usize::BITS as u8,
            }
        );
        editor
    }

    fn receive(&mut self) -> FromHelper {
        let frame = wire::read_frame(&mut self.pipe).unwrap().unwrap();
        FromHelper::decode(&frame).unwrap()
    }

    fn send(&mut self, message: &ToHelper) {
        wire::write_frame(&mut self.pipe, &message.encode()).unwrap();
    }

    fn finish(mut self) {
        self.worker.take().unwrap().join().unwrap().unwrap();
    }
}

/// What the editor says to each call, for a file of 64 bytes 0, 1, 2, ...
fn answer(request: &Request) -> Reply {
    let text = |status, text: &str| Reply::Text {
        status,
        text: text.into(),
    };
    match request {
        Request::GetData => Reply::Data {
            path: "/tmp/ä.bin".into(),
            length: 64,
            cursor: 3,
            block: Some((4, 7)),
        },
        Request::Read { offset, length } => {
            let end = offset.saturating_add(u64::from(*length)).min(64);
            let bytes: Vec<u8> = (*offset..end).map(|byte| byte as u8).collect();
            Reply::Read {
                status: bytes.len() as i32,
                bytes,
            }
        }
        Request::KeyBreak => Reply::Status(status::KEY_BREAK),
        Request::Window { .. } => Reply::Choice {
            status: 2,
            key: 0xFF3C,
        },
        Request::Menu { .. } => Reply::Choice { status: 3, key: 0 },
        Request::GetString { .. } => text(status::INPUT_ENTER, "123456789"),
        Request::GetFilename { .. } => text(status::INPUT_ESC, "not used"),
        Request::GetStringDual { .. } => Reply::Dual {
            status: 3,
            bytes: b"abc".to_vec(),
            hex: false,
        },
        Request::Names { function, .. } => Reply::Name {
            status: status::OK,
            // One character too many for the buffer of four bytes.
            name: "aää".into(),
            offset: if *function == names::FIND_NAME { 16 } else { 0 },
            local: true,
        },
        Request::LocalToGlobal { .. } => Reply::Offset {
            status: status::OK,
            offset: 0x200,
        },
        Request::GlobalToLocal { .. } => Reply::Offset {
            status: status::ERROR,
            offset: 5,
        },
        Request::Find { flags, .. } if flags & find::NEXT == 0 => Reply::Offset {
            status: status::OK,
            offset: 33,
        },
        Request::Find { .. } => Reply::Offset {
            status: status::ERROR,
            offset: 0,
        },
        _ => Reply::Status(status::OK),
    }
}

#[test]
fn every_call_of_a_rebuilt_module_reaches_the_editor() {
    let folder = tempfile::tempdir().unwrap();
    let library = build(Path::new(SOURCE), folder.path());
    assert!(hem::is_module(&std::fs::read(&library).unwrap()));
    let mut editor = Editor::load(&library);
    let FromHelper::Loaded(module) = editor.receive() else {
        panic!("the module did not load");
    };
    assert_eq!(module.short_name, "EveryCall");
    assert_eq!(module.name, "Every call of the interface");
    assert_eq!(module.about[0], "A test");
    assert_eq!((module.sdk, module.version), ((0, 54), (1, 5)));
    assert_eq!(module.flags, flag::MODE_MASK | flag::FILE_MASK);
    assert!(module.unload && !module.hem2hem);

    // Twice: a module stays loaded between its runs.
    for run in 1..=2u64 {
        editor.send(&ToHelper::Invoke(Invocation {
            flags: flag::HEX | flag::FILE,
            columns: 80,
            rows: 25,
            file_hash: 7,
        }));
        let (mut requests, mut noted, mut copied) = (Vec::new(), Vec::new(), None);
        let returned = loop {
            match editor.receive() {
                FromHelper::Request(Request::SetError { text }) => panic!("{text}"),
                FromHelper::Request(request) => {
                    editor.send(&ToHelper::Reply(answer(&request)));
                    requests.push(request);
                }
                FromHelper::Note(text) => noted.push(text),
                FromHelper::Clipboard { format, bytes } => copied = Some((format, bytes)),
                other => break other,
            }
        };
        let FromHelper::Returned {
            result,
            actions,
            offset,
            mode,
            hooks,
            memory,
        } = returned
        else {
            panic!("{returned:?}");
        };
        assert_eq!((result, actions, offset, mode, hooks), (0, 5, 0x20, 3, 0));
        assert_eq!((memory.allocations, memory.reallocations), (run, run));
        assert_eq!(
            (memory.frees, memory.live_blocks, memory.live_bytes),
            (run, 0, 0)
        );
        assert_eq!(memory.peak_bytes, 5000);
        assert_eq!(noted, ["the memory block did not come from GetMemory"]);

        let (format, bytes) = copied.unwrap();
        let units: Vec<u16> = bytes
            .as_chunks()
            .0
            .iter()
            .map(|unit| u16::from_le_bytes(*unit))
            .collect();
        assert_eq!(
            (format, String::from_utf16(&units).unwrap().as_str()),
            (13, "copied ä\0")
        );

        let found = |wanted: &Request| requests.contains(wanted);
        assert!(found(&Request::Write {
            offset: 4,
            bytes: vec![0xAA, 0xBB],
        }));
        assert!(found(&Request::MarkBlock {
            start: u64::MAX,
            end: u64::MAX,
        }));
        assert!(found(&Request::ColorMarker {
            offset: 4,
            length: 2,
            color: 0x1E,
        }));
        assert!(found(&Request::Find {
            flags: find::USE_MASK,
            offset: 0,
            data: b"ab".to_vec(),
            mask: Some(vec![0xFF, 0x0F]),
        }));
        let window = requests.iter().find_map(|request| match request {
            Request::Window { lines, keys, .. } => Some((lines.clone(), keys[0].clone())),
            _ => None,
        });
        let (lines, keys) = window.unwrap();
        assert_eq!(lines, ["one", "zwei ä"]);
        let keys = keys.unwrap().keys;
        assert_eq!(keys[0], (true, "First".into()));
        assert_eq!(keys[1], (true, "Second".into()));
        assert!(!keys[2].0);
        assert!(requests.iter().any(|request| matches!(request,
            Request::Menu { lines, start: 2, .. } if *lines == ["row 0", "row 1", "row 2"])));
    }

    editor.send(&ToHelper::Unload);
    assert!(matches!(
        editor.receive(),
        FromHelper::Unloaded { result: 1, .. }
    ));
    editor.finish();
}

#[test]
fn a_library_that_is_no_module_names_the_reason() {
    let folder = tempfile::tempdir().unwrap();
    for (source, expected) in [
        ("int other(void) { return 1; }\n", status::NO_LOAD_ADDRESS),
        (
            "#include \"hem.h\"\nHEM_EXPORT int Hem_Load(HIEWINFO_TAG *info) { return info ? -4 : 0; }\n",
            status::SDK_INCOMPATIBLE,
        ),
        (
            "#include \"hem.h\"\nHEM_EXPORT int Hem_Load(HIEWINFO_TAG *info) { return HiewGate_Set(info); }\n",
            status::MODULE_INFO_NULL,
        ),
        (
            "#include \"hem.h\"\nstatic HEMINFO_TAG hem = {.cbSize = 7};\n\
             HEM_EXPORT int Hem_Load(HIEWINFO_TAG *info) { info->hemInfo = &hem; return 0; }\n",
            status::MODULE_INFO_SIZE,
        ),
    ] {
        let file = folder.path().join("source.c");
        // The header has static state that these modules do not all use.
        let pragma = "#pragma GCC diagnostic ignored \"-Wunused-variable\"\n";
        std::fs::write(&file, format!("{pragma}{source}")).unwrap();
        let library = build(&file, folder.path());
        let mut editor = Editor::load(&library);
        let answer = editor.receive();
        assert!(
            matches!(&answer, FromHelper::LoadFailed { status, .. } if *status == expected),
            "{source}: {answer:?}"
        );
        editor.finish();
    }
    let missing = folder.path().join("missing.so");
    let mut editor = Editor::load(&missing);
    let FromHelper::LoadFailed { status, detail, .. } = editor.receive() else {
        panic!("a missing file loaded");
    };
    assert_eq!(status, status::LOAD_DLL);
    assert!(!detail.is_empty());
    editor.finish();
}
