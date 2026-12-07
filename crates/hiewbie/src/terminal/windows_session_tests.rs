use std::cell::RefCell;
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::time::Instant;

use hiewbie_windows_input::ConsoleState;
use winconsole::console::{
    get_cursor_size, get_input_mode, get_output_mode, is_cursor_visible, read_output,
    set_cursor_size, set_cursor_visible, set_input_mode, set_output_mode, write_output,
};

use super::*;

const ORIGINAL: &[u8] = b"ABCD";
const SAVE_REFUSAL: &[u8] = b"Save needs review";

struct RestoreConsole(Option<ConsoleState>);

impl Drop for RestoreConsole {
    fn drop(&mut self) {
        if let Some(state) = self.0.take() {
            let _ = state.restore();
        }
    }
}

struct Output<'a> {
    stdout: io::Stdout,
    transcript: &'a RefCell<Vec<u8>>,
    fail_flush: &'a Cell<bool>,
}

impl Write for Output<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let count = self.stdout.write(buffer)?;
        self.transcript
            .borrow_mut()
            .extend_from_slice(&buffer[..count]);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stdout.flush()?;
        if self.fail_flush.replace(false) {
            return Err(io::Error::other("injected Windows frame flush failure"));
        }
        Ok(())
    }
}

fn key_event(code: KeyCode) -> InputEvent {
    InputEvent::Terminal(Event::Key(KeyEvent::new(code, KeyModifiers::empty())))
}

#[derive(Clone, Copy, Debug)]
enum Scenario {
    Frame,
    Input,
    Replacement,
}

fn exercise(scenario: Scenario) {
    let _restore = RestoreConsole(Some(ConsoleState::capture()));
    let mut expected_input = get_input_mode().unwrap();
    expected_input.LineInput = true;
    expected_input.EchoInput = false;
    set_input_mode(expected_input).unwrap();
    let expected_input = get_input_mode().unwrap();
    let mut expected_output = get_output_mode().unwrap();
    expected_output.VirtualTerminalProcessing = false;
    set_output_mode(expected_output).unwrap();
    let expected_output = get_output_mode().unwrap();
    set_cursor_size(37).unwrap();
    set_cursor_visible(false).unwrap();
    write_output("LIFE", 3, 4).unwrap();
    assert_eq!(read_output(3, 4, 4).unwrap(), "LIFE", "before {scenario:?}");

    let root = tempfile::tempdir().unwrap();
    let fixture = root.path().join("lifecycle.bin");
    fs::write(&fixture, ORIGINAL).unwrap();
    let mtime = fs::metadata(&fixture).unwrap().modified().unwrap();
    let source = FileSource::open(&fixture).unwrap();
    let (editor, recovery) = open_document(source, false);
    let replacement_lock = match scenario {
        Scenario::Replacement => {
            const FILE_SHARE_READ: u32 = 1;
            const FILE_SHARE_WRITE: u32 = 2;
            Some(
                fs::OpenOptions::new()
                    .read(true)
                    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                    .open(&fixture)
                    .unwrap(),
            )
        }
        _ => None,
    };

    let mut keys = VecDeque::from(match scenario {
        Scenario::Frame | Scenario::Input => vec![KeyCode::F(7)],
        Scenario::Replacement => vec![
            KeyCode::F(3),
            KeyCode::Char('4'),
            KeyCode::Char('E'),
            KeyCode::F(9),
        ],
    });
    let mut close_keys = [KeyCode::Esc, KeyCode::F(10)].into_iter();
    let transcript = RefCell::new(Vec::new());
    let fail_flush = Cell::new(false);
    let deadline = Instant::now() + Duration::from_secs(8);
    let result = run_session(
        Some(OpenedArgument {
            editor,
            path: &fixture,
            recovery_pending: recovery,
            startup: FileStartup::default(),
        }),
        false,
        Vec::new(),
        crate::settings::Settings::default(),
        Ok(Default::default()),
        None,
        SessionIo {
            writer: Output {
                stdout: io::stdout(),
                transcript: &transcript,
                fail_flush: &fail_flush,
            },
            poll: |guard: &mut TerminalGuard, timeout| {
                if let Some(code) = keys.pop_front() {
                    if matches!(scenario, Scenario::Frame) {
                        fail_flush.set(true);
                    }
                    return Ok(Some(key_event(code)));
                }
                if matches!(scenario, Scenario::Input) {
                    return Err(io::Error::from_raw_os_error(6));
                }
                if transcript
                    .borrow()
                    .windows(SAVE_REFUSAL.len())
                    .any(|bytes| bytes == SAVE_REFUSAL)
                {
                    return Ok(close_keys.next().map(key_event));
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "Windows lifecycle test timed out",
                    ));
                }
                guard.poll_input(timeout)
            },
        },
    );
    drop(replacement_lock);

    match scenario {
        Scenario::Frame => assert_eq!(
            result.unwrap_err().to_string(),
            "injected Windows frame flush failure"
        ),
        Scenario::Input => assert_eq!(result.unwrap_err().raw_os_error(), Some(6)),
        Scenario::Replacement => {
            result.unwrap();
            assert!(hiewbie::file::recovery_pending(&fixture).unwrap());
            let transcript = transcript.into_inner();
            let output = String::from_utf8_lossy(&transcript);
            assert!(output.contains("replacing the original file"), "{output}");
        }
    }
    assert_eq!(fs::read(&fixture).unwrap(), ORIGINAL);
    assert_eq!(fs::metadata(&fixture).unwrap().modified().unwrap(), mtime);
    assert_eq!(get_input_mode().unwrap(), expected_input);
    assert_eq!(get_output_mode().unwrap(), expected_output);
    assert_eq!(get_cursor_size().unwrap(), 37);
    assert!(!is_cursor_visible().unwrap());
    assert_eq!(read_output(3, 4, 4).unwrap(), "LIFE", "after {scenario:?}");
    let shell = std::process::Command::new("cmd.exe")
        .args(["/d", "/c", "echo Windows shell ready"])
        .output()
        .unwrap();
    assert!(shell.status.success());
    assert_eq!(shell.stdout, b"Windows shell ready\r\n");
}

#[test]
#[ignore = "requires an attached Windows console"]
fn windows_editor_restores_console_after_frame_input_and_replacement_failures() {
    for scenario in [Scenario::Frame, Scenario::Input, Scenario::Replacement] {
        exercise(scenario);
    }
    if let Some(path) = std::env::var_os("HIEWBIE_TEST_LIFECYCLE_REPORT") {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .unwrap()
            .write_all(b"passed\n")
            .unwrap();
    }
}
