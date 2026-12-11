//! The text clipboard of the desktop, for an explicit `*` of the user.
//!
//! Windows has calls for it. Elsewhere the usual programs do the work, and
//! without one the terminal gets the text, so that a copy also works over SSH.

#[cfg(windows)]
use std::io;

/// More text than this is a file and not something to paste.
pub(crate) const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;

/// Where copied text went.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Copied {
    Clipboard,
    /// The terminal has the text. It does not say whether it keeps it.
    #[cfg_attr(windows, expect(dead_code))]
    Terminal,
}

#[cfg(windows)]
pub(crate) fn write(text: &str) -> io::Result<Copied> {
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    hiewbie_windows_input::write_unicode_clipboard_text(&text)?;
    Ok(Copied::Clipboard)
}

/// The text on the clipboard, at most `limit` bytes of UTF-8.
#[cfg(windows)]
pub(crate) fn read(limit: usize) -> Result<String, String> {
    use hiewbie_windows_input::{ClipboardError, read_clipboard_text};

    let too_long = || "the text on the clipboard is too long".to_owned();
    let text = read_clipboard_text(limit).map_err(|error| match error {
        ClipboardError::Unavailable => "the clipboard is unavailable".to_owned(),
        ClipboardError::NoText => "the clipboard has no text".to_owned(),
        ClipboardError::InvalidText => "the text on the clipboard is damaged".to_owned(),
        ClipboardError::TooLong => too_long(),
    })?;
    if text.len() > limit {
        return Err(too_long());
    }
    Ok(text)
}

#[cfg(unix)]
pub(crate) use unix::{read, write};

#[cfg(unix)]
mod unix {
    use std::ffi::OsString;
    use std::io::{self, Read, Write};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};
    use std::{env, thread};

    use super::Copied;

    /// A program that waits for a display server must not hold the editor.
    const TIMEOUT: Duration = Duration::from_secs(5);
    /// Terminals with a limit accept at least this much.
    const MAX_TERMINAL_BYTES: usize = 64 * 1024;

    type Program = (&'static str, &'static [&'static str]);

    struct Programs {
        write: &'static [Program],
        read: &'static [Program],
    }

    const MACOS: Programs = Programs {
        write: &[("pbcopy", &[])],
        read: &[("pbpaste", &[])],
    };
    const WAYLAND: Programs = Programs {
        write: &[("wl-copy", &["--type", "text/plain;charset=utf-8"])],
        read: &[("wl-paste", &["--no-newline", "--type", "text"])],
    };
    const X11: Programs = Programs {
        write: &[
            ("xclip", &["-in", "-selection", "clipboard"]),
            ("xsel", &["--input", "--clipboard"]),
        ],
        read: &[
            ("xclip", &["-out", "-selection", "clipboard"]),
            ("xsel", &["--output", "--clipboard"]),
        ],
    };

    /// The programs for the desktop that shows this terminal. In an SSH
    /// session the clipboard of this machine is not the one of the user.
    fn programs(macos: bool, set: impl Fn(&str) -> Option<OsString>) -> Vec<&'static Programs> {
        let set = |name| set(name).is_some_and(|value| !value.is_empty());
        if set("SSH_CONNECTION") || set("SSH_TTY") {
            return Vec::new();
        }
        if macos {
            return vec![&MACOS];
        }
        let mut found = Vec::new();
        if set("WAYLAND_DISPLAY") {
            found.push(&WAYLAND);
        }
        if set("DISPLAY") {
            found.push(&X11);
        }
        found
    }

    fn available() -> Vec<&'static Programs> {
        programs(cfg!(target_os = "macos"), |name| env::var_os(name))
    }

    pub(crate) fn write(text: &str) -> io::Result<Copied> {
        for (program, arguments) in available().iter().flat_map(|found| found.write) {
            match run(program, arguments, Some(text.as_bytes()), 0) {
                Ok(_) => return Ok(Copied::Clipboard),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        if text.len() > MAX_TERMINAL_BYTES {
            return Err(io::Error::other(
                "no clipboard program was found, and the text is too long for the terminal",
            ));
        }
        let mut output = io::stdout().lock();
        output.write_all(osc52(text.as_bytes()).as_bytes())?;
        output.flush()?;
        Ok(Copied::Terminal)
    }

    /// The text on the clipboard, at most `limit` bytes of UTF-8.
    pub(crate) fn read(limit: usize) -> Result<String, String> {
        for (program, arguments) in available().iter().flat_map(|found| found.read) {
            match run(program, arguments, None, limit) {
                Ok(text) if text.len() > limit => {
                    return Err("the text on the clipboard is too long".into());
                }
                Ok(text) if text.is_empty() => return Err("the clipboard has no text".into()),
                Ok(text) => {
                    return String::from_utf8(text)
                        .map_err(|_| "the text on the clipboard is damaged".into());
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        Err("this session has no clipboard that can be read".into())
    }

    /// Run a clipboard program with `input` and return what it prints, at most
    /// one byte more than `limit`.
    fn run(
        program: &str,
        arguments: &[&str],
        input: Option<&[u8]>,
        limit: usize,
    ) -> io::Result<Vec<u8>> {
        let reads = input.is_none();
        let mut child = Command::new(program)
            .args(arguments)
            // pbcopy and pbpaste take the encoding from the locale.
            .env("LC_CTYPE", "UTF-8")
            .stdin(if reads { Stdio::null() } else { Stdio::piped() })
            .stdout(if reads { Stdio::piped() } else { Stdio::null() })
            .stderr(Stdio::null())
            .spawn()?;
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
        thread::scope(|scope| {
            let written = stdin
                .zip(input)
                .map(|(mut stdin, input)| scope.spawn(move || stdin.write_all(input)));
            let printed = stdout.map(|stdout| {
                scope.spawn(move || {
                    let mut text = Vec::new();
                    // Dropping the pipe ends a program that still prints.
                    stdout
                        .take(limit as u64 + 1)
                        .read_to_end(&mut text)
                        .map(|_| text)
                })
            });
            let status = wait(&mut child);
            let joined = |_| io::Error::other("a clipboard thread failed");
            let text = printed
                .map(|thread| thread.join().map_err(joined)?)
                .transpose()?;
            let status = status?;
            if let Some(thread) = written {
                thread.join().map_err(joined)??;
            }
            let text = text.unwrap_or_default();
            if status.is_some_and(|status| status.success()) || text.len() > limit {
                Ok(text)
            } else if status.is_none() {
                Err(io::Error::other(format!("{program} did not answer")))
            } else {
                Err(io::Error::other(format!("{program} failed")))
            }
        })
    }

    /// The status of the program, or `None` if it had to be ended.
    fn wait(child: &mut Child) -> io::Result<Option<std::process::ExitStatus>> {
        let started = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(Some(status));
            }
            if started.elapsed() >= TIMEOUT {
                child.kill()?;
                child.wait()?;
                return Ok(None);
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// The control sequence that gives a terminal text for the clipboard.
    fn osc52(text: &[u8]) -> String {
        const DIGITS: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut sequence = String::from("\x1b]52;c;");
        for part in text.chunks(3) {
            let bits = part
                .iter()
                .chain([0, 0].iter())
                .take(3)
                .fold(0, |bits, &byte| bits << 8 | u32::from(byte));
            for digit in 0..4 {
                sequence.push(if digit <= part.len() {
                    char::from(DIGITS[(bits >> (18 - 6 * digit) & 63) as usize])
                } else {
                    '='
                });
            }
        }
        sequence.push('\x07');
        sequence
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_programs_belong_to_the_desktop_of_the_user() {
            let names = |macos, set: &[&str]| {
                programs(macos, |name| set.contains(&name).then(|| "1".into()))
                    .iter()
                    .flat_map(|found| found.write)
                    .map(|(program, _)| *program)
                    .collect::<Vec<_>>()
            };
            assert_eq!(names(true, &[]), ["pbcopy"]);
            assert_eq!(names(false, &[]), [""; 0]);
            assert_eq!(names(false, &["DISPLAY"]), ["xclip", "xsel"]);
            assert_eq!(
                names(false, &["WAYLAND_DISPLAY", "DISPLAY"]),
                ["wl-copy", "xclip", "xsel"]
            );
            assert_eq!(names(true, &["SSH_CONNECTION"]), [""; 0]);
            assert_eq!(names(false, &["SSH_TTY", "DISPLAY"]), [""; 0]);
            // An empty variable counts as unset.
            assert_eq!(programs(true, |_| Some(OsString::new())).len(), 1);
        }

        #[test]
        fn the_terminal_gets_base64_text() {
            for (text, encoded) in [
                ("", ""),
                ("f", "Zg=="),
                ("fo", "Zm8="),
                ("foo", "Zm9v"),
                ("foobar", "Zm9vYmFy"),
                ("é→", "w6nihpI="),
            ] {
                assert_eq!(osc52(text.as_bytes()), format!("\x1b]52;c;{encoded}\x07"));
            }
        }

        #[test]
        fn a_program_gets_and_returns_bounded_text() {
            let text = vec![b'x'; 300_000];
            assert_eq!(run("cat", &[], Some(&text), 0).unwrap(), b"");
            let print = ["-c", "printf abcdef"];
            assert_eq!(run("sh", &print, None, 6).unwrap(), b"abcdef");
            assert_eq!(run("sh", &print, None, 5).unwrap(), b"abcdef");
            assert_eq!(run("sh", &["-c", "yes"], None, 5).unwrap().len(), 6);
            let error = run("sh", &["-c", "exit 3"], None, 5).unwrap_err();
            assert_eq!(error.to_string(), "sh failed");
            let error = run("hiewbie-no-such-program", &[], None, 5).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::NotFound);
        }
    }
}
