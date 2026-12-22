use std::cell::RefCell;
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::time::Instant;

use hiewbie_windows_input::{
    ConsoleInput, ConsoleState, DiagnosticKey, EncodedKey, WaitingKey, put_back_keys,
    take_waiting_keys,
};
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
    expected_input.QuickEditMode = true;
    expected_input.InsertMode = true;
    set_input_mode(expected_input).unwrap();
    let expected_input = get_input_mode().unwrap();
    let mut expected_output = get_output_mode().unwrap();
    expected_output.VirtualTerminalProcessing = false;
    set_output_mode(expected_output).unwrap();
    let expected_output = get_output_mode().unwrap();
    let expected_modes = ConsoleState::capture().modes();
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
        Some(Start::Opened(Box::new(OpenedArgument {
            editor,
            path: &fixture,
            recovery_pending: recovery,
            startup: FileStartup::default(),
        }))),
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
    assert_eq!(ConsoleState::capture().modes(), expected_modes);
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

fn activation_and_console_handoff() {
    use hiewbie_windows_input::LentConsole;

    let _restore = RestoreConsole(Some(ConsoleState::capture()));
    let mut parent = get_input_mode().unwrap();
    parent.QuickEditMode = true;
    parent.InsertMode = true;
    parent.MouseInput = false;
    set_input_mode(parent).unwrap();
    let modes = || ConsoleState::capture().modes();
    let inherited = modes();
    set_cursor_size(37).unwrap();
    set_cursor_visible(false).unwrap();
    write_output("CALLER", 3, 4).unwrap();
    let check_parent = || {
        assert_eq!(modes(), inherited);
        assert_eq!(get_cursor_size().unwrap(), 37);
        assert!(!is_cursor_visible().unwrap());
        assert_eq!(read_output(3, 4, 6).unwrap(), "CALLER");
    };

    let failure = TerminalGuard::fail_console_activation().err().unwrap();
    assert_eq!(failure.to_string(), "injected activation failure");
    check_parent();

    for mouse in [false, true] {
        let guard = TerminalGuard::enter(mouse).unwrap();
        assert_eq!(guard.mouse_enabled, mouse);
        let editor = modes();
        // Compare raw bits. The typed QuickEditMode combines 0x40 with
        // ENABLE_EXTENDED_FLAGS, which is also needed to turn Quick Edit off.
        let input = editor.0.unwrap();
        assert_eq!(input & 0x40 != 0, !mouse);
        assert_eq!(input & 0x10 != 0, mouse);
        assert_ne!(input & 0x20, 0);

        let mut loan = LentConsole::lend().unwrap();
        assert_eq!(modes().0.unwrap(), input & !0x200);
        let mut module = get_input_mode().unwrap();
        module.InsertMode = false;
        module.QuickEditMode = true;
        set_input_mode(module).unwrap();
        let lent = modes();
        assert_ne!(lent.0, editor.0);
        loan.reclaim().unwrap();
        assert_eq!(modes(), editor);
        loan.lend_again().unwrap();
        assert_eq!(modes(), lent);
        loan.release().unwrap();
        assert_eq!(modes(), editor);
        drop(guard);
        check_parent();
    }
}

#[test]
#[ignore = "requires an attached Windows console"]
fn windows_editor_restores_console_after_frame_input_and_replacement_failures() {
    activation_and_console_handoff();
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

/// A key as a keyboard gives it to the console.
fn keyboard(virtual_key: u16, scan_code: u16, unit: u16, pressed: bool) -> EncodedKey {
    EncodedKey::from_fields(pressed, 1, virtual_key, scan_code, unit, 0)
}

fn waiting(virtual_key: u16, scan_code: u16, unit: u16, pressed: bool) -> WaitingKey {
    WaitingKey {
        pressed,
        repeat: 1,
        virtual_key,
        scan_code,
        unit,
        control: 0,
    }
}

/// The line that a shell reads after the editor, once Enter follows the keys
/// that wait in the console.
fn shell_line(console: &ConsoleInput) -> String {
    let enter = |pressed| keyboard(0x0d, 0x1c, 0x0d, pressed);
    console.push_records(&[enter(true), enter(false)]).unwrap();
    let output = std::process::Command::new("cmd.exe")
        .args(["/d", "/v:on", "/c", "set /p line=& echo [!line!]"])
        .stdin(std::process::Stdio::inherit())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_owned()
}

/// Press and release a key in one write, with a letter already waiting for
/// the next reader. Give the editor exactly the initiating press.
fn press_with_typeahead(
    console: &ConsoleInput,
    guard: &mut TerminalGuard,
    code: KeyCode,
) -> InputEvent {
    assert_eq!(
        guard.keyboard_transport(),
        "Windows console input with VT and win32-input-mode"
    );
    // win32-input-mode reports Ctrl+7 apart from Ctrl+/, so it plays slot 7.
    assert!(guard.distinguishes_control_digits());
    let (vk, scan, unit, letter) = match code {
        KeyCode::F(n) => (
            0x6f + u16::from(n),
            0x3a + u16::from(n),
            0,
            (0x58, 0x2d, b'x'),
        ),
        KeyCode::Enter => (0x0d, 0x1c, 13, (0x59, 0x15, b'y')),
        _ => unreachable!("unsupported test key"),
    };
    let key = |pressed| keyboard(vk, scan, unit, pressed);
    let next = |pressed| keyboard(letter.0, letter.1, u16::from(letter.2), pressed);
    console
        .push_records(&[key(true), key(false), next(true), next(false)])
        .unwrap();
    // A size report of the new screen buffer and a release of a key that
    // was down before can come first.
    let press = std::iter::repeat_with(|| guard.wait_for_input_report().unwrap())
        .take(16)
        .find(|input| {
            matches!(input.event, Some(InputEvent::Terminal(Event::Key(key)))
                if key.kind == KeyEventKind::Press)
        })
        .expect("no key press arrived");
    assert!(
        matches!(&press.event, Some(InputEvent::Terminal(Event::Key(key)))
            if key.code == code),
        "another key came first"
    );
    // The report has the record of the press rather than VT bytes, so the
    // console encoded it, and its release waits encoded as well.
    assert!(
        matches!(
            press.key,
            Some(DiagnosticKey::Physical {
                virtual_key,
                pressed: true,
                ..
            }) if virtual_key == vk
        ),
        "the console did not encode the key"
    );
    press.event.unwrap()
}

#[test]
#[ignore = "requires an attached Windows console"]
fn no_win32_input_mode_record_reaches_the_shell_after_exit() {
    let _restore = RestoreConsole(Some(ConsoleState::capture()));
    let mut shell_mode = get_input_mode().unwrap();
    shell_mode.LineInput = true;
    shell_mode.EchoInput = true;
    shell_mode.ProcessedInput = true;
    shell_mode.VirtualTerminalInput = false;
    set_input_mode(shell_mode).unwrap();
    let shell_mode = get_input_mode().unwrap();
    let console = ConsoleInput::open().unwrap();
    take_waiting_keys(1 << 16).unwrap();
    let typed = [
        waiting(0x58, 0x2d, u16::from(b'x'), true),
        waiting(0x58, 0x2d, u16::from(b'x'), false),
    ];

    let mut guard = TerminalGuard::enter_with_encoded_keys().unwrap();
    press_with_typeahead(&console, &mut guard, KeyCode::F(10));
    drop(guard);
    assert_eq!(get_input_mode().unwrap(), shell_mode);
    let left = take_waiting_keys(64).unwrap().unwrap();
    assert_eq!(left, typed);
    put_back_keys(&left).unwrap();
    assert_eq!(shell_line(&console), "[x]");

    // A failure while the editor has read the start of the release. The
    // shell can have changed the mode.
    set_input_mode(shell_mode).unwrap();
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut guard = TerminalGuard::enter_with_encoded_keys().unwrap();
        press_with_typeahead(&console, &mut guard, KeyCode::F(10));
        // Each poll without time reads one more character: Esc, [ and 1.
        for _ in 0..3 {
            assert!(guard.poll_input(Duration::ZERO).unwrap().is_none());
        }
        panic!("editor failure");
    }));
    assert_eq!(
        failure.unwrap_err().downcast_ref::<&str>(),
        Some(&"editor failure")
    );
    assert_eq!(get_input_mode().unwrap(), shell_mode);
    let left = take_waiting_keys(64).unwrap().unwrap();
    assert_eq!(left, typed);
    put_back_keys(&left).unwrap();
    assert_eq!(shell_line(&console), "[x]");
    if let Some(path) = std::env::var_os("HIEWBIE_TEST_SHELL_INPUT_REPORT") {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .unwrap()
            .write_all(b"passed\n")
            .unwrap();
    }
}

/// A module run from F11 that has the console while it works.
struct HemCase {
    name: &'static str,
    /// The module's file in the `Hem` folder; the list shows its name.
    file: &'static str,
    module: Vec<u8>,
    document: Vec<u8>,
    mode: Option<ViewMode>,
    /// The fixture's menu item, chosen when its menu shows.
    item: Option<usize>,
    /// Virtual keys and characters typed once the module has the console.
    typed: Vec<(u16, u16)>,
    /// Text the module draws on the console before it reads keys.
    ready: Option<&'static str>,
    steps: Vec<Step>,
    /// The document after the session, if the steps save an edit.
    saved: Option<Vec<u8>>,
}

/// The module copied into the `Hem` folder next to the test program, removed
/// afterwards with the folder if the test made it.
struct HemFolder {
    folder: std::path::PathBuf,
    module: std::path::PathBuf,
    created: bool,
}

impl HemFolder {
    fn new(file: &str, bytes: &[u8]) -> Self {
        std::env::var_os("HIEWBIE_HEM_HOST").expect("HIEWBIE_HEM_HOST names the helper");
        let folder = super::hem::default_directory().unwrap();
        let created = !folder.exists();
        if created {
            fs::create_dir(&folder).unwrap();
        }
        let module = folder.join(file);
        assert!(!module.exists(), "{} is in the way", module.display());
        fs::write(&module, bytes).unwrap();
        Self {
            folder,
            module,
            created,
        }
    }

    fn remove(&self) -> io::Result<()> {
        // Windows may keep the DLL mapped briefly after the helper exits. A
        // subsequent case must not reuse it until the previous load is gone.
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match fs::remove_file(&self.module) {
                Ok(()) => break,
                Err(error) if error.kind() == io::ErrorKind::NotFound => break,
                Err(_) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(error) => {
                    return Err(io::Error::new(
                        error.kind(),
                        format!("could not remove {}: {error}", self.module.display()),
                    ));
                }
            }
        }
        if self.created {
            fs::remove_dir(&self.folder)?;
        }
        Ok(())
    }
}

impl Drop for HemFolder {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.module);
        if self.created {
            let _ = fs::remove_dir(&self.folder);
        }
    }
}

/// Text to wait for on the screen, then the keys to send.
type Step = (&'static str, StepKeys);

enum StepKeys {
    /// Keys given to the editor as its terminal reported them.
    Events(Vec<KeyCode>),
    /// Key records written to the console, which the editor reads itself.
    Console(Vec<EncodedKey>),
    /// Activate the module and leave the release and the next key in the queue.
    StartWithTypeahead,
    /// Record just the numeric key from the generated module's message.
    CheckFirstKey,
}

/// The editor's screen, rebuilt from what it wrote. Ratatui moves the cursor
/// and writes only the cells that changed, so text on the screen need not be
/// contiguous in the output.
struct Screen {
    rows: Vec<Vec<char>>,
    row: usize,
    column: usize,
    parsed: usize,
}

impl Screen {
    fn new() -> Self {
        Self {
            rows: vec![vec![' '; 256]; 128],
            row: 0,
            column: 0,
            parsed: 0,
        }
    }

    fn feed(&mut self, output: &[u8]) {
        let fresh = &output[self.parsed.min(output.len())..];
        let text = match std::str::from_utf8(fresh) {
            Ok(text) => text,
            Err(error) => std::str::from_utf8(&fresh[..error.valid_up_to()]).unwrap(),
        };
        // A control sequence cut at the end is read again with the rest.
        let complete = text.rfind('\x1b').map_or(text.len(), |at| {
            let tail = &text[at..];
            let ended = tail.len() > 2 && tail[2..].chars().any(|c| ('@'..='~').contains(&c));
            if ended { text.len() } else { at }
        });
        let mut chars = text[..complete].chars();
        while let Some(character) = chars.next() {
            match character {
                '\x1b' => {
                    if chars.next() != Some('[') {
                        continue;
                    }
                    let mut parameters = String::new();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            self.control(next, &parameters);
                            break;
                        }
                        parameters.push(next);
                    }
                }
                '\r' => self.column = 0,
                '\n' => self.row += 1,
                _ => {
                    if let Some(cell) = self
                        .rows
                        .get_mut(self.row)
                        .and_then(|row| row.get_mut(self.column))
                    {
                        *cell = character;
                    }
                    self.column += 1;
                }
            }
        }
        self.parsed += complete;
    }

    fn control(&mut self, command: char, parameters: &str) {
        let numbers: Vec<usize> = parameters
            .split(';')
            .map(|number| number.parse().unwrap_or(1))
            .collect();
        match command {
            'H' => {
                self.row = numbers.first().copied().unwrap_or(1).saturating_sub(1);
                self.column = numbers.get(1).copied().unwrap_or(1).saturating_sub(1);
            }
            'J' if parameters == "2" => {
                for row in &mut self.rows {
                    row.fill(' ');
                }
            }
            _ => {}
        }
    }

    fn shows(&self, text: &str) -> bool {
        self.rows
            .iter()
            .any(|row| row.iter().collect::<String>().contains(text))
    }

    fn text(&self) -> String {
        let lines: Vec<String> = self
            .rows
            .iter()
            .map(|row| row.iter().collect::<String>().trim_end().to_owned())
            .filter(|line| !line.is_empty())
            .collect();
        lines.join("\n")
    }
}

/// Runs the case in a real console and returns the editor's last screen.
fn exercise_hem(case: HemCase) -> String {
    exercise_hem_with_start(case, StepKeys::Events(vec![KeyCode::F(5)]))
}

fn exercise_hem_with_start(case: HemCase, start: StepKeys) -> String {
    let name = case.name;
    let folder = HemFolder::new(case.file, &case.module);
    let _restore = RestoreConsole(Some(ConsoleState::capture()));
    let expected_input = get_input_mode().unwrap();
    let expected_output = get_output_mode().unwrap();
    let root = tempfile::tempdir().unwrap();
    let document = root.path().join("hem.bin");
    fs::write(&document, &case.document).unwrap();
    let source = FileSource::open(&document).unwrap();
    let (mut editor, recovery) = open_document(source, false);
    if let Some(mode) = case.mode {
        editor.dispatch(Command::SetMode(mode)).unwrap();
    }

    // Each step waits for text on the screen and sends keys. The last of the
    // first steps also has the typist wait for the module to get the console.
    let listed = case.file.trim_end_matches(".hem");
    let mut script: VecDeque<(&str, StepKeys, bool)> = VecDeque::from([
        ("", StepKeys::Events(vec![KeyCode::F(11)]), false),
        // The HEM rows follow the built-in extensions; Down stops at the last.
        (
            listed,
            StepKeys::Events([vec![KeyCode::Down; 32], vec![KeyCode::Enter]].concat()),
            false,
        ),
        ("Run the HEM module", start, case.item.is_none()),
    ]);
    if let Some(item) = case.item {
        let mut menu = vec![KeyCode::Down; item - 1];
        menu.push(KeyCode::Enter);
        script.push_back(("hiewbie fixture", StepKeys::Events(menu), true));
    }
    script.extend(
        case.steps
            .into_iter()
            .map(|(text, keys)| (text, keys, false)),
    );
    // The review and the extension list close, if open, then the editor.
    script.push_back((
        "",
        StepKeys::Events(vec![KeyCode::Esc, KeyCode::Esc]),
        false,
    ));

    let transcript = RefCell::new(Vec::new());
    let fail_flush = Cell::new(false);
    let mut screen = Screen::new();
    let mut keys = VecDeque::new();
    let mut typed = Some(case.typed).filter(|typed| !typed.is_empty());
    // Set while the editor reads records that a step wrote to the console.
    let mut reading = false;
    let ready = case.ready;
    let mut typist = None;
    let deadline = Instant::now() + Duration::from_secs(30);
    let result = run_session(
        Some(Start::Opened(Box::new(OpenedArgument {
            editor,
            path: &document,
            recovery_pending: recovery,
            startup: FileStartup::default(),
        }))),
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
            poll: |guard: &mut TerminalGuard, timeout: Duration| {
                if let Some(code) = keys.pop_front() {
                    return Ok(Some(key_event(code)));
                }
                if reading {
                    let event = guard.poll_input(timeout.min(Duration::from_millis(50)))?;
                    if event.is_some() {
                        return Ok(event);
                    }
                    reading = hiewbie_windows_input::ConsoleInput::open()?.wait(Duration::ZERO)?;
                }
                screen.feed(&transcript.borrow());
                if let Some((text, _, _)) = script.front()
                    && (text.is_empty() || screen.shows(text))
                {
                    let (_, step, leave) = script.pop_front().unwrap();
                    if leave && let Some(typed) = typed.take() {
                        // The keys are typed once the module has the console.
                        // A key typed while the editor reads VT input would be
                        // queued as a VT character without its virtual key.
                        typist = Some(std::thread::spawn(move || {
                            let until = Instant::now() + Duration::from_secs(10);
                            while get_input_mode().unwrap().VirtualTerminalInput
                                && Instant::now() < until
                            {
                                std::thread::sleep(Duration::from_millis(5));
                            }
                            // A module may empty the queue when it starts.
                            while let Some(text) = ready
                                && !(0..50).any(|row| {
                                    hiewbie_windows_input::screen_row(row)
                                        .is_ok_and(|line| line.contains(text))
                                })
                            {
                                if Instant::now() >= until {
                                    return Err(io::Error::other(format!("{text} never showed")));
                                }
                                std::thread::sleep(Duration::from_millis(20));
                            }
                            let console = hiewbie_windows_input::ConsoleInput::open()?;
                            for (key, unit) in typed {
                                std::thread::sleep(Duration::from_millis(100));
                                console.push_key(key, unit)?;
                            }
                            io::Result::Ok(())
                        }));
                    }
                    match step {
                        StepKeys::CheckFirstKey => {
                            let text = screen.text();
                            let mut fields =
                                text.split_once("First key ").unwrap().1.split_whitespace();
                            let vk = u16::from_str_radix(fields.next().unwrap(), 16).unwrap();
                            let byte = u8::from_str_radix(fields.next().unwrap(), 16).unwrap();
                            let path = std::env::var_os("HIEWBIE_TEST_HEM_KEY_REPORT").unwrap();
                            let mut report = fs::OpenOptions::new()
                                .write(true)
                                .create_new(true)
                                .open(path)?;
                            writeln!(report, "{vk:04X} {byte:02X}")?;
                            assert_eq!((vk, byte), (0x58, b'x'), "first module key after F5");
                            let console = ConsoleInput::open()?;
                            return Ok(Some(press_with_typeahead(&console, guard, KeyCode::Enter)));
                        }
                        StepKeys::StartWithTypeahead => {
                            let console = ConsoleInput::open()?;
                            return Ok(Some(press_with_typeahead(&console, guard, KeyCode::F(5))));
                        }
                        StepKeys::Events(codes) => keys.extend(codes),
                        StepKeys::Console(records) => {
                            hiewbie_windows_input::ConsoleInput::open()?.push_records(&records)?;
                            reading = true;
                        }
                    }
                    if let Some(code) = keys.pop_front() {
                        return Ok(Some(key_event(code)));
                    }
                }
                if script.is_empty() {
                    return Ok(Some(key_event(KeyCode::F(10))));
                }
                if Instant::now() >= deadline {
                    let waiting = script.front().map_or("", |step| step.0);
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!(
                            "{name} timed out waiting for {waiting:?}:\n{}",
                            screen.text()
                        ),
                    ));
                }
                std::thread::sleep(timeout.min(Duration::from_millis(20)));
                Ok(None)
            },
        },
    );
    result.unwrap();
    if let Some(typist) = typist {
        typist.join().unwrap().unwrap();
    }
    assert!(script.is_empty(), "{name} left steps");
    assert_eq!(
        fs::read(&document).unwrap(),
        case.saved.unwrap_or(case.document),
        "{name}"
    );
    assert_eq!(get_input_mode().unwrap(), expected_input, "{name}");
    assert_eq!(get_output_mode().unwrap(), expected_output, "{name}");
    let text = screen.text();
    folder.remove().unwrap();
    text
}

const VK_ESCAPE: u16 = 0x1B;

#[test]
#[ignore = "requires Windows Terminal, the native HEM helper and the read-first-key fixture"]
fn windows_terminal_lends_a_native_key_to_the_hem_module() {
    let fixture = fs::read(std::env::var_os("HIEWBIE_HEM_FIRST_KEY_FIXTURE").unwrap()).unwrap();
    take_waiting_keys(1 << 16).unwrap();
    exercise_hem_with_start(
        HemCase {
            name: "First key after F5",
            file: "read-first-key.hem",
            module: fixture,
            document: ORIGINAL.to_vec(),
            mode: None,
            item: None,
            typed: Vec::new(),
            ready: None,
            steps: vec![
                ("First key ", StepKeys::CheckFirstKey),
                ("Next key 0059 79", StepKeys::Events(vec![KeyCode::Enter])),
            ],
            saved: None,
        },
        StepKeys::StartWithTypeahead,
    );
}

#[test]
#[ignore = "requires an attached Windows console, the HEM helper and the fixture"]
fn windows_hem_module_has_the_console_while_it_works() {
    let fixture = fs::read(
        std::env::var_os("HIEWBIE_HEM_FIXTURE").expect("HIEWBIE_HEM_FIXTURE names the fixture"),
    )
    .unwrap();
    let case = |name, item, typed, steps| HemCase {
        name,
        file: "hiewbie-console-fixture.hem",
        module: fixture.clone(),
        document: b"0123456789abcdef".to_vec(),
        mode: None,
        item: Some(item),
        typed,
        ready: None,
        steps,
        saved: None,
    };
    // Item 16 draws on every row, reads Q from the console, asks through the
    // host, and checks that its drawing came back after the dialog.
    exercise_hem(case(
        "Draw",
        16,
        vec![(u16::from(b'Q'), u16::from(b'Q'))],
        vec![
            ("Console key: Q", StepKeys::Events(vec![KeyCode::Enter])),
            (
                "Console drawing kept",
                StepKeys::Events(vec![KeyCode::Enter]),
            ),
        ],
    ));
    // Item 7 sleeps without reading keys: an Escape it leaves unread asks it
    // to stop, and a second Escape stops it.
    exercise_hem(case(
        "Silent",
        7,
        vec![(VK_ESCAPE, VK_ESCAPE)],
        vec![
            (
                "Esc again stops the module",
                StepKeys::Events(vec![KeyCode::Esc]),
            ),
            ("you stopped the module", StepKeys::Events(vec![])),
        ],
    ));
    // Item 5 shows a wait message and calls IsKeyBreak, which sees the Escape
    // waiting in the console.
    exercise_hem(case(
        "KeyBreak",
        5,
        vec![(VK_ESCAPE, VK_ESCAPE)],
        vec![("Stopped", StepKeys::Events(vec![KeyCode::Enter]))],
    ));
    // Item 23 stays loaded with its own ReadConsoleInputA in place of the
    // editor's, so the keys the editor reads pass through it: after Left
    // Ctrl+Shift, which types nothing, it turns letters into capitals.
    let record = |pressed, virtual_key, scan_code, unit, control| {
        EncodedKey::from_fields(pressed, 1, virtual_key, scan_code, unit, control)
    };
    let letter = u16::from(b'f');
    let mut hooked = case(
        "Hook keys",
        23,
        Vec::new(),
        vec![
            (
                "replaced ReadConsoleInputA",
                StepKeys::Events(vec![
                    KeyCode::Esc,
                    KeyCode::Esc,
                    KeyCode::F(3),
                    KeyCode::Tab,
                ]),
            ),
            (
                "EDITMODE",
                StepKeys::Console(vec![
                    record(true, 0x11, 0x1D, 0, 0x08),
                    record(true, 0x10, 0x2A, 0, 0x18),
                    record(false, 0x10, 0x2A, 0, 0x08),
                    record(false, 0x11, 0x1D, 0, 0),
                    record(true, 0x46, 0x21, letter, 0),
                    record(false, 0x46, 0x21, letter, 0),
                ]),
            ),
            ("46 31 32 33", StepKeys::Events(vec![KeyCode::F(9)])),
        ],
    );
    hooked.mode = Some(ViewMode::Hex);
    hooked.saved = Some(b"F123456789abcdef".to_vec());
    exercise_hem(hooked);
    // Item 24 replaces ReadConsoleInputA in its first run and then asks for a
    // line. As in HIEW, the keys of that dialog pass through its replacement.
    let enter = |pressed| record(pressed, 0x0D, 0x1C, 0x0D, 0);
    exercise_hem(case(
        "Hook keys in a dialog",
        24,
        Vec::new(),
        vec![
            (
                "Typed line",
                StepKeys::Console(vec![
                    record(true, 0x11, 0x1D, 0, 0x08),
                    record(true, 0x10, 0x2A, 0, 0x18),
                    record(false, 0x10, 0x2A, 0, 0x08),
                    record(false, 0x11, 0x1D, 0, 0),
                    record(true, 0x46, 0x21, letter, 0),
                    record(false, 0x46, 0x21, letter, 0),
                    enter(true),
                    enter(false),
                ]),
            ),
            ("Typed: F", StepKeys::Events(vec![KeyCode::Enter])),
        ],
    ));
    if let Some(path) = std::env::var_os("HIEWBIE_TEST_HEM_CONSOLE_REPORT") {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .unwrap()
            .write_all(b"passed\n")
            .unwrap();
    }
}

/// Map and Jump 1.00 (FSC) draws a map of the file with WriteConsoleOutputA
/// and reads arrow keys and Enter with ReadConsoleInputA, in code mode as in
/// hex mode; for a file under 2 KiB it shows a message instead. The repository
/// does not carry it. The test runs when HIEWBIE_HEM_MAPANDJUMP names the
/// module from <https://www.hiew.ru/files/MapAndJump.zip> (archive SHA-256
/// 48ef98f36b6f61c27961e1b96849e8317849b9faba5bd185d4c3fd8231de9d7f).
#[test]
#[ignore = "requires an attached Windows console, the HEM helper and Map and Jump"]
fn windows_map_and_jump_draws_its_map_and_jumps() {
    use sha2::Digest;
    let Some(path) = std::env::var_os("HIEWBIE_HEM_MAPANDJUMP") else {
        return;
    };
    let module = fs::read(path).unwrap();
    let digest: String = sha2::Sha256::digest(&module)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(
        digest,
        "72722c1b59bb6ad2a37c0315db3a9154cbbd0d0fbded7309926860de5ebe302a"
    );
    // Zeros, then bytes without a pattern, so that the map has two areas.
    let mut document = vec![0u8; 1 << 20];
    let mut state = 0x2545_F491u32;
    for byte in &mut document[1 << 19..] {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        *byte = state as u8;
    }
    const VK_DOWN: u16 = 0x28;
    const VK_RETURN: u16 = 0x0D;
    let screen = exercise_hem(HemCase {
        name: "MapAndJump in code mode",
        file: "MapAndJump.hem",
        module: module.clone(),
        document: document.clone(),
        mode: Some(ViewMode::Code),
        item: None,
        typed: vec![(VK_DOWN, 0), (VK_RETURN, 0x0D)],
        ready: Some("Block #0: 0x00000000...0x000003FF"),
        steps: vec![("00010000", StepKeys::Events(vec![]))],
        saved: None,
    });
    println!("{screen}");
    let screen = exercise_hem(HemCase {
        name: "MapAndJump",
        file: "MapAndJump.hem",
        module,
        document,
        mode: None,
        item: None,
        // The map shows 64 blocks of 1 KiB a row: Down selects block 64.
        typed: vec![(VK_DOWN, 0), (VK_RETURN, 0x0D)],
        ready: Some("Block #0: 0x00000000...0x000003FF"),
        steps: vec![("00010000", StepKeys::Events(vec![]))],
        saved: None,
    });
    println!("{screen}");
}
