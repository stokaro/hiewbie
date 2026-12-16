//! Show a link in the web browser of the user.

use std::env;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// How long to wait for a program that could not show the link.
const PATIENCE: Duration = Duration::from_secs(1);
const NO_DESKTOP: &str = "There is no desktop here to open it";

/// Hand an `http` or `https` URL over to the browser. The URL has only printable
/// ASCII without spaces and quotes, so every system passes it on unchanged.
pub(crate) fn open(url: &str) -> Result<(), String> {
    show(url, &|name| env::var_os(name))
}

fn show(url: &str, variable: &dyn Fn(&str) -> Option<OsString>) -> Result<(), String> {
    let (program, arguments) = opener(variable)?;
    let name = program.display().to_string();
    let mut command = Command::new(&program);
    command
        .args(arguments)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        // Ctrl+C in this terminal is not for the browser.
        command.process_group(0);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("{name}: {error}"))?;
    let started = Instant::now();
    while started.elapsed() < PATIENCE {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(format!("{name} did not open it: {status}")),
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(error) => return Err(format!("{name}: {error}")),
        }
    }
    // Some programs end with the browser. This one works, so nobody waits for
    // it, except to clear its entry in the process table.
    let _ = thread::Builder::new()
        .name("web link".into())
        .spawn(move || child.wait());
    Ok(())
}

type Opener = (PathBuf, &'static [&'static str]);

#[cfg(unix)]
fn opener(variable: &dyn Fn(&str) -> Option<OsString>) -> Result<Opener, String> {
    let present = |name| variable(name).is_some_and(|value| !value.is_empty());
    let find = |name: &str| {
        crate::extension_program::find_program(name, &variable("PATH").unwrap_or_default())
    };
    // A remote editor sets this to a program that opens the link at the other
    // end. A command line in it is for a shell, so it does not count.
    if let Some(named) = variable("BROWSER").and_then(|value| value.into_string().ok())
        && let Some(first) = named.split(':').find(|name| !name.is_empty())
        && !first.contains([' ', '%'])
    {
        let path = PathBuf::from(first);
        let found = if path.is_absolute() {
            crate::extension_program::is_program(&path).then_some(path)
        } else {
            find(first)
        };
        return match found {
            Some(path) => Ok((path, &[])),
            None => Err(format!("BROWSER names {first}, which is no program here")),
        };
    }
    if cfg!(target_os = "macos") {
        if present("SSH_CONNECTION") {
            return Err(NO_DESKTOP.into());
        }
        return Ok(("/usr/bin/open".into(), &[]));
    }
    if !present("DISPLAY") && !present("WAYLAND_DISPLAY") {
        return Err(NO_DESKTOP.into());
    }
    match find("xdg-open") {
        Some(path) => Ok((path, &[])),
        None => Err("xdg-open is not in a directory of PATH".into()),
    }
}

#[cfg(windows)]
fn opener(variable: &dyn Fn(&str) -> Option<OsString>) -> Result<Opener, String> {
    if variable("SSH_CONNECTION").is_some() {
        return Err(NO_DESKTOP.into());
    }
    let system = variable("SystemRoot")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or("SystemRoot names no directory")?;
    Ok((
        system.join(r"System32\rundll32.exe"),
        &["url.dll,FileProtocolHandler"],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variables<'a>(values: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        |name| {
            let (_, value) = values.iter().find(|(known, _)| *known == name)?;
            Some((*value).into())
        }
    }

    #[test]
    #[cfg(unix)]
    fn the_program_of_the_user_gets_the_link_and_nothing_else() {
        use std::os::unix::fs::PermissionsExt as _;

        let directory = tempfile::tempdir().unwrap();
        let program = directory.path().join("show-link");
        let seen = directory.path().join("seen");
        let release = directory.path().join("release");
        let script = |before: &str, end: &str| {
            // Open the output before the delay to exercise the gap between
            // creating a file and writing it. Publish only a complete record.
            let text = format!(
                r#"#!/bin/sh
dir=${{0%/*}}
{{
    {before}
    printf '%s\n' "$#" "$@"
}} >"$dir/seen.part" || exit 1
mv "$dir/seen.part" "$dir/seen" || exit 1
{end}
"#
            );
            std::fs::write(&program, text).unwrap();
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&program, mode).unwrap();
        };
        let read_seen = || {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                match std::fs::read_to_string(&seen) {
                    Ok(value) => break value,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::NotFound
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(error) => panic!("{}: {error}", seen.display()),
                }
            }
        };
        let path = directory.path().to_str().unwrap();
        let url = "https://one.example/a?b=1&c=$(id);d";
        script("", "exit 0");
        for browser in [program.to_str().unwrap(), "show-link", "show-link:other"] {
            let values = [
                ("PATH", path),
                ("BROWSER", browser),
                ("SSH_CONNECTION", "x"),
            ];
            assert_eq!(show(url, &variables(&values)), Ok(()));
            assert_eq!(read_seen(), format!("1\n{url}\n"));
            std::fs::remove_file(&seen).unwrap();
        }
        // A browser helper is accepted when it stays alive past PATIENCE. Its
        // externally visible work may therefore arrive after show returns.
        script(
            r#"while [ ! -e "$dir/release" ]; do [ -d "$dir" ] || exit 1; sleep 0.02; done"#,
            "exit 0",
        );
        let values = [("PATH", path), ("BROWSER", "show-link")];
        assert_eq!(show(url, &variables(&values)), Ok(()));
        let visible_early = seen.exists();
        std::fs::write(&release, []).unwrap();
        assert!(
            !visible_early,
            "the reader could observe an incomplete argument list"
        );
        assert_eq!(read_seen(), format!("1\n{url}\n"));
        std::fs::remove_file(&seen).unwrap();

        script("", "exit 3");
        let values = [("PATH", path), ("BROWSER", "show-link")];
        let error = show(url, &variables(&values)).unwrap_err();
        assert!(error.contains("did not open it"), "{error}");

        let values = [("PATH", path), ("BROWSER", "absent")];
        let error = show(url, &variables(&values)).unwrap_err();
        assert!(error.contains("BROWSER names absent"), "{error}");
    }

    #[test]
    #[cfg(unix)]
    fn a_link_needs_a_desktop() {
        // Nothing here may start a program: each case is an error, or is only
        // looked up.
        let remote = [
            ("SSH_CONNECTION", "192.0.2.1 1 192.0.2.2 22"),
            ("PATH", "/nowhere"),
        ];
        assert_eq!(opener(&variables(&remote)), Err(NO_DESKTOP.into()));
        // A command line for a shell does not count.
        let shell = [
            ("BROWSER", "lynx %s"),
            ("SSH_CONNECTION", "x"),
            ("PATH", "/nowhere"),
        ];
        assert_eq!(opener(&variables(&shell)), Err(NO_DESKTOP.into()));
        if cfg!(target_os = "macos") {
            assert_eq!(
                opener(&variables(&[])),
                Ok(("/usr/bin/open".into(), &[][..]))
            );
        } else {
            let desktop = [("DISPLAY", ":0"), ("PATH", "/nowhere")];
            let error = opener(&variables(&desktop)).unwrap_err();
            assert!(error.contains("xdg-open"), "{error}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn a_link_goes_to_the_handler_of_the_system() {
        let (program, arguments) =
            opener(&|name| env::var_os(name).filter(|_| name == "SystemRoot")).unwrap();
        assert!(program.is_file(), "{}", program.display());
        assert_eq!(arguments, ["url.dll,FileProtocolHandler"]);
        let remote = variables(&[("SSH_CONNECTION", "x"), ("SystemRoot", r"C:\Windows")]);
        assert_eq!(opener(&remote), Err(NO_DESKTOP.into()));
    }
}
