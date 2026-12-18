//! Scripts that tests write and then run as programs.

use std::path::Path;
use std::process::Command;

/// Write `text` to `path` as a script that its owner may run.
///
/// This process never opens the script for writing. Tests run on many
/// threads, and a child that another test forks gets a copy of every
/// descriptor of this process, close-on-exec ones included, and keeps it until
/// its `execve`. On Linux, `execve` fails with ETXTBSY ("Text file busy")
/// while any process holds the file open for writing. A script written here
/// with `fs::write` could still be open in such a child when the test started
/// it (#921). Here the shell that writes the file is the only process with a
/// writable descriptor for it, and that shell has exited when this returns.
pub(crate) fn write_script(path: &Path, text: &str) {
    let status = Command::new("/bin/sh")
        .args(["-c", r#"printf %s "$2" > "$1" && chmod 700 "$1""#, "sh"])
        .arg(path)
        .arg(text)
        .status()
        .unwrap_or_else(|error| panic!("cannot start sh to write {}: {error}", path.display()));
    assert!(
        status.success(),
        "sh did not write {}: {status}",
        path.display()
    );
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;
    use std::process::Command;

    use super::write_script;

    #[test]
    fn a_script_is_written_whole_and_only_its_owner_runs_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("tool");
        let text = "#!/bin/sh\nprintf '%s\\n' \"$1\" '100%' \\\\\n";
        write_script(
            &path,
            "a longer first version that the second one replaces\n",
        );
        write_script(&path, text);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        let output = Command::new(&path).arg("-x").output().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"-x\n100%\n\\\n");
    }

    /// Other threads start programs all the time, as the tests of this binary
    /// do. When the scripts were written with `fs::write`, about 3 in 100
    /// starts failed with ETXTBSY on Linux, so 200 starts find that almost
    /// every time. macOS starts a file that is open for writing.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_written_script_runs_while_other_threads_start_programs() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::thread;

        /// Stops the other threads also when an assertion fails.
        struct Done<'a>(&'a AtomicBool);

        impl Drop for Done<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }

        let directory = tempfile::tempdir().unwrap();
        let done = AtomicBool::new(false);
        thread::scope(|scope| {
            let _done = Done(&done);
            for _ in 0..2 {
                scope.spawn(|| {
                    while !done.load(Ordering::Relaxed) {
                        Command::new("true").status().unwrap();
                    }
                });
            }
            for index in 0..200 {
                let path = directory.path().join(format!("script-{index}"));
                write_script(&path, "#!/bin/sh\nexit 0\n");
                let status = Command::new(&path)
                    .status()
                    .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
                assert!(status.success(), "{}: {status}", path.display());
            }
        });
    }
}
