use std::fs;
use std::io::{Read, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};

use hiewbie_hem::abi::{self, Invocation, action, status};
use hiewbie_hem::portable::{self, ResourcePolicy};
use hiewbie_hem::wire::{self, FromHelper, Reply, Request, ToHelper};

fn host_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hiewbie-hem-portable-host"));
    command
        .arg(portable::ARGUMENT)
        .arg(ResourcePolicy::default().encode().unwrap());
    command
}

fn receive(output: &mut ChildStdout) -> FromHelper {
    let frame = wire::read_frame(output)
        .expect("read a helper frame")
        .expect("the helper keeps the protocol open");
    FromHelper::decode(&frame).expect("decode a helper frame")
}

fn send(input: &mut ChildStdin, message: ToHelper) {
    wire::write_frame(input, &message.encode()).expect("write an editor frame");
    input.flush().expect("flush an editor frame");
}

#[test]
fn host_rejects_a_malformed_best_effort_module_without_echoing_its_fingerprint() {
    let path = std::env::temp_dir().join(format!(
        "hiewbie-portable-hem-unqualified-{}.hem",
        std::process::id()
    ));
    fs::write(&path, b"MZ-unqualified").expect("write an unqualified module fixture");
    let mut child = host_command()
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start the portable HEM host");
    let mut output = child.stdout.take().expect("capture the helper protocol");

    assert_eq!(
        receive(&mut output),
        FromHelper::Hello {
            protocol: wire::PROTOCOL,
            pointer_bits: 32,
        }
    );
    let FromHelper::LoadFailed {
        status: code,
        detail,
        dep,
    } = receive(&mut output)
    else {
        panic!("the helper did not report a load failure");
    };
    assert_eq!(code, status::LOAD_DLL);
    assert_eq!(dep, wire::Dep::NotApplicable);
    assert!(
        !detail.contains("qualified portable HEM profile"),
        "{detail}"
    );
    assert!(
        detail.contains("PE") || detail.contains("image") || detail.contains("header"),
        "{detail}"
    );
    assert!(!detail.contains("4D5A"), "{detail}");
    assert!(!detail.contains("MZ-unqualified"), "{detail}");

    let exit = child.wait().expect("wait for the portable HEM host");
    assert_eq!(exit.code(), Some(1));
    let mut tail = Vec::new();
    output
        .read_to_end(&mut tail)
        .expect("read the protocol tail");
    assert!(tail.is_empty());
    fs::remove_file(path).expect("remove the temporary module fixture");
}

#[test]
#[ignore = "requires XorBlock.hem named by HIEWBIE_PORTABLE_HEM_XOR_BLOCK"]
fn qualified_host_runs_xor_block_through_the_process_protocol() {
    let module = std::env::var_os("HIEWBIE_PORTABLE_HEM_XOR_BLOCK")
        .expect("HIEWBIE_PORTABLE_HEM_XOR_BLOCK must name XorBlock.hem");
    let mut child = host_command()
        .arg(module)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start the portable HEM host");
    let mut input = child.stdin.take().expect("open the editor protocol input");
    let mut output = child
        .stdout
        .take()
        .expect("capture the helper protocol output");
    assert_eq!(
        receive(&mut output),
        FromHelper::Hello {
            protocol: wire::PROTOCOL,
            pointer_bits: 32,
        }
    );
    let FromHelper::Loaded(module) = receive(&mut output) else {
        panic!("the helper did not load XorBlock");
    };
    assert_eq!(module.version, (1, 0));
    assert!(module.load_address.is_some(), "{module:?}");

    let original: Vec<u8> = (0..=u8::MAX).collect();
    let mut document = original.clone();
    let mut writable = false;
    send(
        &mut input,
        ToHelper::Invoke(Invocation {
            flags: abi::flag::HEX | abi::flag::FILE | abi::flag::MARKED_BLOCK,
            columns: 80,
            rows: 25,
            file_hash: 1,
        }),
    );
    loop {
        match receive(&mut output) {
            FromHelper::Request(request) => {
                let reply = match request {
                    Request::GetData => Reply::Data {
                        path: "data.bin".into(),
                        length: document.len() as u64,
                        cursor: 0x10,
                        block: Some((0x10, 0x1F)),
                    },
                    Request::OpenForWrite => {
                        writable = true;
                        Reply::Status(status::OK)
                    }
                    Request::Read { offset, length } => {
                        let start = usize::try_from(offset).expect("small test offset");
                        let end = start + length as usize;
                        Reply::Read {
                            status: length as i32,
                            bytes: document[start..end].to_vec(),
                        }
                    }
                    Request::Write { offset, bytes } if writable => {
                        let start = usize::try_from(offset).expect("small test offset");
                        document[start..start + bytes.len()].copy_from_slice(&bytes);
                        Reply::Status(status::OK)
                    }
                    Request::GetStringDual { .. } => Reply::Dual {
                        status: 1,
                        bytes: vec![0xFF],
                        hex: true,
                    },
                    Request::WaitOpen { .. } | Request::WaitClose | Request::KeyBreak => {
                        Reply::Status(status::OK)
                    }
                    other => panic!("unexpected XorBlock request: {other:?}"),
                };
                send(&mut input, ToHelper::Reply(reply));
            }
            FromHelper::Returned {
                result,
                actions,
                offset,
                mode,
                hooks,
                ..
            } => {
                assert_eq!(result, status::OK);
                assert_eq!(actions, action::RELOAD);
                assert_eq!(offset, 0);
                assert_eq!(mode, 0);
                assert_eq!(hooks, 0);
                break;
            }
            FromHelper::Note(note) => panic!("the helper reported: {note}"),
            other => panic!("unexpected helper message: {other:?}"),
        }
    }
    let mut expected = original;
    for byte in &mut expected[0x10..=0x1F] {
        *byte ^= 0xFF;
    }
    assert_eq!(document, expected);

    send(&mut input, ToHelper::Unload);
    assert!(matches!(
        receive(&mut output),
        FromHelper::Unloaded {
            result: status::OK,
            ..
        }
    ));
    drop(input);
    assert!(child.wait().expect("wait for the helper").success());
}

#[test]
#[ignore = "requires SDK samples named by HIEWBIE_PORTABLE_HEM_SAMPLE1 and HIEWBIE_PORTABLE_HEM_SAMPLE2"]
fn qualified_host_keeps_hem2hem_peers_in_the_same_guest() {
    let sample1 = std::env::var_os("HIEWBIE_PORTABLE_HEM_SAMPLE1")
        .expect("HIEWBIE_PORTABLE_HEM_SAMPLE1 must name Sample1.hem");
    let sample2 = std::env::var_os("HIEWBIE_PORTABLE_HEM_SAMPLE2")
        .expect("HIEWBIE_PORTABLE_HEM_SAMPLE2 must name Sample2.hem");
    let mut child = host_command()
        .args([sample1, sample2])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start the portable HEM host");
    let mut input = child.stdin.take().expect("open the editor protocol input");
    let mut output = child
        .stdout
        .take()
        .expect("capture the helper protocol output");
    assert_eq!(
        receive(&mut output),
        FromHelper::Hello {
            protocol: wire::PROTOCOL,
            pointer_bits: 32,
        }
    );
    let FromHelper::Loaded(primary) = receive(&mut output) else {
        panic!("the helper did not load Sample1");
    };
    assert_eq!(primary.short_name, "Sample ONE");
    assert!(primary.unload);
    assert!(!primary.hem2hem);
    let FromHelper::PeerLoaded(peer) = receive(&mut output) else {
        panic!("the helper did not load Sample2 as a peer");
    };
    assert_eq!(peer.short_name, "Sample TWO");
    assert!(!peer.unload);
    assert!(peer.hem2hem);

    send(
        &mut input,
        ToHelper::Invoke(Invocation {
            flags: abi::flag::HEX | abi::flag::FILE | abi::flag::MARKED_BLOCK,
            columns: 80,
            rows: 25,
            file_hash: 1,
        }),
    );
    let mut menu = 0;
    let mut messages = Vec::new();
    let mut requested = None;
    loop {
        match receive(&mut output) {
            FromHelper::Request(Request::GetData) => send(
                &mut input,
                ToHelper::Reply(Reply::Data {
                    path: "data.bin".into(),
                    length: 256,
                    cursor: 0x10,
                    block: Some((0x10, 0x1F)),
                }),
            ),
            FromHelper::Request(Request::Menu { title, lines, .. }) => {
                assert_eq!(title, " Menu ");
                assert!(lines.iter().any(|line| line == "Call Sample2"));
                menu += 1;
                send(
                    &mut input,
                    ToHelper::Reply(Reply::Choice {
                        status: if menu == 1 { 4 } else { 0 },
                        key: 0,
                    }),
                );
            }
            FromHelper::Request(Request::Message { title, text, .. }) => {
                messages.push((title, text));
                send(
                    &mut input,
                    ToHelper::Reply(Reply::Status(if messages.len() == 1 {
                        status::INPUT_ENTER
                    } else {
                        status::INPUT_ESC
                    })),
                );
            }
            FromHelper::GateRequested { short_name, result } => {
                requested = Some((short_name, result))
            }
            FromHelper::Returned { result, .. } => {
                assert_eq!(result, status::OK);
                break;
            }
            FromHelper::Note(note) => panic!("the helper reported: {note}"),
            other => panic!("unexpected helper message: {other:?}"),
        }
    }
    assert_eq!(requested, Some(("SAMPLE TWO".into(), status::OK)));
    assert_eq!(
        messages,
        [
            (
                " SAMPLE NUMBER TWO ".into(),
                "Hello from sample ONE!".into()
            ),
            (" Sample 1 ".into(), "Bye!".into()),
        ]
    );

    send(&mut input, ToHelper::Unload);
    assert!(matches!(
        receive(&mut output),
        FromHelper::Unloaded {
            result: status::OK,
            ..
        }
    ));
    drop(input);
    assert!(child.wait().expect("wait for the helper").success());
}
