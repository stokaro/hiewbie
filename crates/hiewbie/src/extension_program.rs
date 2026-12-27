//! Run the programs that a manifest names. A program starts only after a
//! decision of the user about this file on this computer. The editor passes on
//! what it prints, and ends it with the run.
//!
//! This is no sandbox. The program has all rights of the user.

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::thread;
use std::time::Duration;

use hiewbie_core::extensions::{AnalysisManifest, DOCUMENT_WORD, Decision, Grants};
use hiewbie_plugin::{Answer, Exchanged, Failure, Job, Reader};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use crate::extension_run::Choice;

/// How long one poll waits for the program.
const POLL: Duration = Duration::from_millis(40);
/// Bytes that a program can print for the module.
const MAX_OUTPUT_BYTES: u64 = 16 * 1024 * 1024;
/// Bytes of its error output that can be in a message.
const MAX_ERROR_BYTES: u64 = 4096;
/// The largest file that a program gets a copy of.
const MAX_COPY_BYTES: u64 = 1024 * 1024 * 1024;
const PART_BYTES: usize = 64 * 1024;
/// Parts of the copy that one poll writes.
const COPY_PARTS: usize = 64;

/// The programs of one run.
#[derive(Default)]
pub(crate) struct Programs {
    decided: Vec<Decided>,
    /// What a program without a decision gets when nobody can be asked.
    unattended: Option<&'static str>,
    once: bool,
    /// The name and the length of the open file.
    document: (String, u64),
    /// Where to look for programs, in place of PATH.
    #[cfg(test)]
    directories: Option<OsString>,
    stage: Stage,
}

/// A decision for this run.
struct Decided {
    command: String,
    /// The program it is for, or any.
    program: Option<[u8; 32]>,
    decision: Decision,
}

/// A program on this computer.
#[derive(Debug)]
pub(crate) struct Found {
    pub(crate) path: PathBuf,
    /// SHA-256 of the path and the content.
    pub(crate) identity: [u8; 32],
}

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    /// A thread looks for the program and reads it.
    Finding(Receiver<Result<Found, String>>),
    /// It waits for a decision.
    Found(Found),
    Copying(Box<Copying>),
    Running(Box<Running>),
    /// What the last program printed.
    Printed(Vec<u8>),
}

/// The private directory of one program, removed when it has ended. The
/// program starts in an empty directory, apart from the copy, because Windows
/// also looks for libraries in the current one.
struct Place {
    directory: TempDir,
    document: Option<PathBuf>,
}

struct Copying {
    found: Found,
    place: Place,
    file: File,
    written: u64,
}

impl Programs {
    pub(crate) fn describe(&mut self, name: &str, len: u64) {
        self.document = (name.to_owned(), len);
    }

    /// Use the decisions that the user made for this module before.
    pub(crate) fn remember(&mut self, manifest: &AnalysisManifest, grants: &Grants) {
        for (command, identity, decision) in grants.programs(manifest) {
            if !self.decided.iter().any(|old| {
                old.command == command && old.program.is_none_or(|program| program == *identity)
            }) {
                self.decided.push(Decided {
                    command: command.to_owned(),
                    program: Some(*identity),
                    decision,
                });
            }
        }
    }

    /// Refuse a program without a decision for this reason instead of asking.
    pub(crate) fn never_ask(&mut self, reason: &'static str) {
        self.unattended = Some(reason);
    }

    /// Run a command of the manifest with whatever program has its name.
    pub(crate) fn allow(&mut self, command: &str) {
        self.decided.push(Decided {
            command: command.to_owned(),
            program: None,
            decision: Decision::Allow,
        });
    }

    /// Decide about the program that the run waits with.
    pub(crate) fn decide(&mut self, command: &str, choice: Choice) {
        match (choice, &self.stage) {
            (Choice::Once, _) => self.once = true,
            (Choice::Run(decision), Stage::Found(found)) => {
                self.decided.retain(|old| old.command != command);
                self.decided.push(Decided {
                    command: command.to_owned(),
                    program: Some(found.identity),
                    decision,
                });
            }
            (Choice::Run(_), _) => {}
        }
    }

    /// The program that waits for a decision.
    pub(crate) fn found(&self) -> Option<&Found> {
        match &self.stage {
            Stage::Found(found) => Some(found),
            _ => None,
        }
    }

    /// The output of the last program.
    pub(crate) fn output(&mut self) -> Vec<u8> {
        match std::mem::take(&mut self.stage) {
            Stage::Printed(output) => output,
            _ => Vec::new(),
        }
    }

    pub(crate) fn poll(&mut self, job: &Job, document: &mut Reader<'_>) -> Exchanged {
        match self.advance(job, document) {
            Ok(exchanged) => exchanged,
            Err((failure, problem)) => {
                self.stage = Stage::Idle;
                Exchanged::Answer(Answer::Failed(failure, problem))
            }
        }
    }

    fn advance(
        &mut self,
        job: &Job,
        document: &mut Reader<'_>,
    ) -> Result<Exchanged, (Failure, String)> {
        let name = program_name(&job.command);
        let failed = |problem: String| (Failure::Connection, problem);
        self.stage = match std::mem::take(&mut self.stage) {
            Stage::Idle | Stage::Printed(_) => {
                if let Some(reason) = self.unattended
                    && !self.decided.iter().any(|old| old.command == job.command)
                {
                    return Err((Failure::Denied, format!("{name} did not run: {reason}")));
                }
                let directories = self.directories();
                Stage::Finding(
                    search(name, directories)
                        .map_err(|error| failed(format!("{name}: {error}")))?,
                )
            }
            Stage::Finding(search) => match search.recv_timeout(POLL) {
                Ok(found) => Stage::Found(found.map_err(failed)?),
                Err(RecvTimeoutError::Timeout) => Stage::Finding(search),
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(failed(format!("the search for {name} failed")));
                }
            },
            Stage::Found(found) => match self.decision(&job.command, &found) {
                Some(Decision::Allow) => self.prepare(job, found).map_err(failed)?,
                Some(Decision::Deny) => {
                    return Err((Failure::Denied, format!("{name} may not run")));
                }
                None if self.unattended.is_some() => {
                    let problem = format!("{name} is not the program of the saved decision");
                    return Err((Failure::Denied, problem));
                }
                None => {
                    self.stage = Stage::Found(found);
                    return Ok(Exchanged::Ask);
                }
            },
            Stage::Copying(copying) => copying.go_on(job, self.document.1, document)?,
            Stage::Running(mut running) => match running.poll().map_err(failed)? {
                None => Stage::Running(running),
                Some((status, output)) => {
                    let (status, problem) = running.ended(status).map_err(failed)?;
                    self.stage = Stage::Printed(output);
                    return Ok(Exchanged::Answer(Answer::Exited(status, problem)));
                }
            },
        };
        Ok(Exchanged::Nothing)
    }

    fn directories(&self) -> OsString {
        #[cfg(test)]
        if let Some(directories) = &self.directories {
            return directories.clone();
        }
        env::var_os("PATH").unwrap_or_default()
    }

    fn decision(&mut self, command: &str, found: &Found) -> Option<Decision> {
        if std::mem::take(&mut self.once) {
            return Some(Decision::Allow);
        }
        self.decided
            .iter()
            .find(|old| {
                old.command == command && old.program.is_none_or(|one| one == found.identity)
            })
            .map(|old| old.decision)
    }

    /// Start the program, after a copy of the open file if it needs one.
    fn prepare(&self, job: &Job, found: Found) -> Result<Stage, String> {
        let problem = |error: io::Error| format!("no place for the program: {error}");
        let directory = tempfile::Builder::new()
            .prefix("hiewbie-")
            .tempdir()
            .map_err(problem)?;
        fs::create_dir(directory.path().join("work")).map_err(problem)?;
        let mut place = Place {
            directory,
            document: None,
        };
        if !job.command.contains(DOCUMENT_WORD) {
            return start(job, &found, place);
        }
        let (name, len) = &self.document;
        if *len > MAX_COPY_BYTES {
            return Err(format!(
                "{} gets files of up to 1 GiB",
                program_name(&job.command)
            ));
        }
        // The name is that of the open file, without its directory.
        let name = Path::new(name)
            .file_name()
            .unwrap_or(OsStr::new("document"));
        let parent = place.directory.path().join("document");
        fs::create_dir(&parent).map_err(problem)?;
        let path = parent.join(name);
        let file = File::create_new(&path).map_err(problem)?;
        place.document = Some(path);
        Ok(Stage::Copying(Box::new(Copying {
            found,
            place,
            file,
            written: 0,
        })))
    }
}

impl Copying {
    /// Copy some more of the open file with its staged changes.
    fn go_on(
        mut self: Box<Self>,
        job: &Job,
        len: u64,
        document: &mut Reader<'_>,
    ) -> Result<Stage, (Failure, String)> {
        let problem = |error: String| {
            let problem = format!("the copy of the open file failed: {error}");
            (Failure::Connection, problem)
        };
        let mut part = vec![0; PART_BYTES];
        for _ in 0..COPY_PARTS {
            let count = (len - self.written).min(PART_BYTES as u64) as usize;
            if count == 0 {
                drop(self.file);
                return start(job, &self.found, self.place)
                    .map_err(|problem| (Failure::Connection, problem));
            }
            let part = &mut part[..count];
            document(self.written, part).map_err(problem)?;
            self.file
                .write_all(part)
                .map_err(|error| problem(error.to_string()))?;
            self.written += count as u64;
        }
        Ok(Stage::Copying(self))
    }
}

/// The program's name without its arguments.
pub(crate) fn program_name(command: &str) -> &str {
    command.split(' ').next().unwrap_or_default()
}

fn search(name: &str, directories: OsString) -> io::Result<Receiver<Result<Found, String>>> {
    let (sender, found) = sync_channel(1);
    let name = name.to_owned();
    spawn(move || {
        let _ = sender.send(find(&name, &directories));
    })?;
    Ok(found)
}

/// Look for a program as a shell does, but only in absolute directories. A
/// relative one could be where the open file came from.
pub(crate) fn find_program(name: &str, directories: &OsStr) -> Option<PathBuf> {
    let file = format!("{name}{}", env::consts::EXE_SUFFIX);
    env::split_paths(directories)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join(&file))
        .find(|path| is_program(path))
}

fn find(name: &str, directories: &OsStr) -> Result<Found, String> {
    let path = find_program(name, directories)
        .ok_or_else(|| format!("{name} is not in a directory of PATH"))?;
    let mut digest = Sha256::new();
    digest.update(path.as_os_str().as_encoded_bytes());
    digest.update([0]);
    add_content(&path, &mut digest).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(Found {
        path,
        identity: digest.finalize().into(),
    })
}

pub(crate) fn add_content(path: &Path, digest: &mut Sha256) -> io::Result<()> {
    let mut file = File::open(path)?;
    let mut buffer = vec![0; hiewbie_core::MAX_READ_BYTES];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => digest.update(&buffer[..count]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

pub(crate) fn is_program(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    let runs = {
        use std::os::unix::fs::PermissionsExt as _;
        metadata.permissions().mode() & 0o111 != 0
    };
    #[cfg(not(unix))]
    let runs = true;
    metadata.is_file() && runs
}

fn start(job: &Job, found: &Found, place: Place) -> Result<Stage, String> {
    let name = program_name(&job.command);
    let document = place.document.as_deref().map_or(OsStr::new(""), OsStr::new);
    let arguments = job.command.split(' ').skip(1).map(|word| {
        let mut argument = OsString::new();
        for (index, text) in word.split(DOCUMENT_WORD).enumerate() {
            if index > 0 {
                argument.push(document);
            }
            argument.push(text);
        }
        argument
    });
    let mut command = Command::new(&found.path);
    command
        .args(arguments)
        .current_dir(place.directory.path().join("work"));
    let running = Running::start(command, name, job.input.clone(), place.directory)?;
    Ok(Stage::Running(Box::new(running)))
}

fn spawn(work: impl FnOnce() + Send + 'static) -> io::Result<()> {
    thread::Builder::new()
        .name("extension program".into())
        .spawn(work)
        .map(drop)
}

pub(crate) struct Running {
    name: String,
    child: Child,
    /// All that it prints, once it has closed its output.
    printed: Option<Receiver<io::Result<Vec<u8>>>>,
    complaint: Option<Receiver<Vec<u8>>>,
    output: Option<Vec<u8>>,
    ended: bool,
    /// Removed after the program has ended.
    _directory: TempDir,
}

impl Running {
    /// Start a program after the caller has obtained authorization.
    pub(crate) fn start(
        mut command: Command,
        name: &str,
        input: Vec<u8>,
        directory: TempDir,
    ) -> Result<Self, String> {
        command
            .stdin(if input.is_empty() {
                Stdio::null()
            } else {
                Stdio::piped()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            // The programs that it starts end with it. In a group of its own it
            // also cannot read the keys for the editor.
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            // A console of its own without a window, so that it cannot write to
            // the screen of the editor.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let failed = |error: io::Error| format!("{name} did not start: {error}");
        let mut running = Running {
            name: name.to_owned(),
            child: command.spawn().map_err(failed)?,
            printed: None,
            complaint: None,
            output: None,
            ended: false,
            _directory: directory,
        };
        // From here on the program ends when `running` is dropped.
        if let Some(mut stdin) = running.child.stdin.take() {
            spawn(move || {
                // A program does not have to read all of it.
                let _ = stdin.write_all(&input);
            })
            .map_err(failed)?;
        }
        if let Some(stdout) = running.child.stdout.take() {
            let (sender, printed) = sync_channel(1);
            spawn(move || {
                let mut output = Vec::new();
                let result = stdout.take(MAX_OUTPUT_BYTES + 1).read_to_end(&mut output);
                let _ = sender.send(result.map(|_| output));
            })
            .map_err(failed)?;
            running.printed = Some(printed);
        }
        if let Some(mut stderr) = running.child.stderr.take() {
            let (sender, complaint) = sync_channel(1);
            spawn(move || {
                let mut text = Vec::new();
                let _ = (&mut stderr).take(MAX_ERROR_BYTES).read_to_end(&mut text);
                // It must not wait until somebody reads the rest.
                let _ = io::copy(&mut stderr, &mut io::sink());
                let _ = sender.send(text);
            })
            .map_err(failed)?;
            running.complaint = Some(complaint);
        }
        Ok(running)
    }

    /// Wait a moment for the end of the program.
    pub(crate) fn poll(&mut self) -> Result<Option<(ExitStatus, Vec<u8>)>, String> {
        let problem = |name: &str, error: io::Error| format!("{name}: {error}");
        if let Some(printed) = &self.printed {
            match printed.recv_timeout(POLL) {
                Ok(output) => {
                    let output = output.map_err(|error| problem(&self.name, error))?;
                    if output.len() as u64 > MAX_OUTPUT_BYTES {
                        return Err(format!("{} printed more than 16 MiB", self.name));
                    }
                    self.output = Some(output);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => self.output = Some(Vec::new()),
            }
            if self.output.is_some() {
                self.printed = None;
            }
        } else {
            thread::sleep(POLL / 4);
        }
        let status = self
            .child
            .try_wait()
            .map_err(|error| problem(&self.name, error))?;
        if status.is_some() && !self.ended {
            // A program that it left behind could keep the output open.
            self.end_group();
            self.ended = true;
        }
        if status.is_none() && self.is_stopped() {
            return Err(format!(
                "{} wants to use the terminal, which the editor needs",
                self.name
            ));
        }
        Ok(status.zip(self.output.take_if(|_| status.is_some())))
    }

    /// What the guest and the user get to know about the end of the program.
    pub(crate) fn ended(&self, status: ExitStatus) -> Result<(i32, Option<String>), String> {
        let complaint = self
            .complaint
            .as_ref()
            .and_then(|complaint| complaint.recv_timeout(Duration::from_secs(1)).ok())
            .unwrap_or_default();
        let complaint = String::from_utf8_lossy(&complaint);
        let line = complaint
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map_or(String::new(), |line| {
                format!(": {}", line.chars().take(200).collect::<String>())
            });
        match status.code() {
            Some(0) => Ok((0, None)),
            Some(code) if code > 0 => {
                Ok((code, Some(format!("{} ended with {code}{line}", self.name))))
            }
            _ => Err(format!(
                "{} did not end by itself, {status}{line}",
                self.name
            )),
        }
    }

    #[cfg(unix)]
    fn end_group(&self) {
        use rustix::process::{Pid, Signal, kill_process_group};
        let _ = kill_process_group(Pid::from_child(&self.child), Signal::KILL);
    }

    #[cfg(not(unix))]
    fn end_group(&self) {}

    /// The system stops a program that reads the keys for the editor, for
    /// example to ask for a password.
    #[cfg(unix)]
    fn is_stopped(&self) -> bool {
        use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
        // The status stays there for `Child`.
        let options = WaitIdOptions::STOPPED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        waitid(WaitId::Pid(Pid::from_child(&self.child)), options)
            .is_ok_and(|status| status.is_some_and(|status| status.stopped()))
    }

    #[cfg(not(unix))]
    fn is_stopped(&self) -> bool {
        false
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if !self.ended {
            self.end_group();
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Instant;

    use super::*;

    /// A directory with a shell script as the program `tool`.
    fn tool(script: &str) -> TempDir {
        let directory = tempfile::tempdir().unwrap();
        write(directory.path(), script);
        directory
    }

    fn write(directory: &Path, script: &str) {
        crate::test_script::write_script(
            &directory.join("tool"),
            &format!("#!/bin/sh\n{script}\n"),
        );
    }

    fn programs(directory: &Path) -> Programs {
        let mut programs = Programs {
            directories: Some(directory.into()),
            ..Programs::default()
        };
        programs.describe("open file.bin", 100_000);
        programs
    }

    fn job(command: &str, input: &[u8]) -> Job {
        Job {
            command: command.into(),
            input: input.to_vec(),
        }
    }

    /// Every byte of the open file is the low byte of its offset.
    fn document(offset: u64, out: &mut [u8]) -> Result<(), String> {
        for (index, byte) in out.iter_mut().enumerate() {
            *byte = (offset + index as u64) as u8;
        }
        Ok(())
    }

    /// Poll until there is an answer or a question.
    fn wait(programs: &mut Programs, job: &Job) -> Option<Answer> {
        let started = Instant::now();
        loop {
            match programs.poll(job, &mut document) {
                Exchanged::Answer(answer) => return Some(answer),
                Exchanged::Ask => return None,
                Exchanged::Nothing => assert!(started.elapsed() < Duration::from_secs(30)),
            }
        }
    }

    /// Run a script without a question. Returns the answer and the output.
    fn run(script: &str, job: &Job) -> (Answer, Vec<u8>) {
        let directory = tool(script);
        let mut programs = programs(directory.path());
        programs.allow(&job.command);
        let answer = wait(&mut programs, job).unwrap();
        (answer, programs.output())
    }

    fn failure(answer: Answer) -> String {
        match answer {
            Answer::Failed(Failure::Connection, problem) => problem,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_program_gets_its_arguments_its_input_and_a_copy_of_the_open_file() {
        let seen = tempfile::NamedTempFile::new().unwrap();
        let script = format!(
            "printf '%s\\n' \"$1\" \"$2\" \"${{3##*/}}\" \"$(ls -A | wc -l | tr -d ' ')\"\n\
             printf '%s' \"$3\" > '{}'\ncat\ncat \"$3\"\necho warning >&2",
            seen.path().display()
        );
        let (answer, output) = run(&script, &job("tool --brief a*b {document}", b"input\n"));
        assert_eq!(answer, Answer::Exited(0, None));
        let head = b"--brief\na*b\nopen file.bin\n0\ninput\n";
        assert_eq!(&output[..head.len()], head);
        let mut expected = vec![0; 100_000];
        document(0, &mut expected).unwrap();
        assert!(output[head.len()..] == expected[..]);
        // The copy is gone with the program.
        let copy = fs::read_to_string(seen.path()).unwrap();
        assert!(Path::new(&copy).is_absolute());
        assert!(!Path::new(&copy).parent().unwrap().exists());

        let (_, output) = run("echo \"$1\"", &job("tool --file={document}:1", b""));
        let output = String::from_utf8(output).unwrap();
        assert!(output.starts_with("--file=/"), "{output}");
        assert!(output.ends_with("/open file.bin:1\n"), "{output}");
    }

    #[test]
    fn the_status_and_the_first_complaint_are_reported() {
        let complains = "echo; echo 'no such option' >&2; echo more >&2; exit 3";
        let (answer, output) = run(complains, &job("tool", b""));
        let problem = "tool ended with 3: no such option".to_owned();
        assert_eq!(answer, Answer::Exited(3, Some(problem)));
        assert_eq!(output, b"\n");
        let (answer, output) = run("echo part; kill -9 $$", &job("tool", b""));
        let problem = failure(answer);
        assert!(problem.contains("did not end by itself"), "{problem}");
        assert!(output.is_empty());
        // A program that does not read its input still ends.
        let large = vec![b'x'; 1024 * 1024];
        let (answer, _) = run("exit 0", &job("tool", &large));
        assert_eq!(answer, Answer::Exited(0, None));
    }

    #[test]
    fn nothing_runs_without_a_decision_about_this_program() {
        let directory = tool("echo first");
        let mut programs = programs(directory.path());
        let job = job("tool -x", b"");
        assert_eq!(wait(&mut programs, &job), None);
        let first = programs.found().unwrap().identity;
        assert_eq!(
            programs.found().unwrap().path,
            directory.path().join("tool")
        );
        // Once is for one run of it.
        programs.decide(&job.command, Choice::Once);
        assert_eq!(wait(&mut programs, &job), Some(Answer::Exited(0, None)));
        assert_eq!(programs.output(), b"first\n");
        assert_eq!(wait(&mut programs, &job), None);
        programs.decide(&job.command, Choice::Run(Decision::Allow));
        for _ in 0..2 {
            assert_eq!(wait(&mut programs, &job), Some(Answer::Exited(0, None)));
        }
        // Another file under the same name needs a decision of its own.
        write(directory.path(), "echo second");
        assert_eq!(wait(&mut programs, &job), None);
        assert_ne!(programs.found().unwrap().identity, first);
        programs.decide(&job.command, Choice::Run(Decision::Deny));
        for _ in 0..2 {
            assert_eq!(
                wait(&mut programs, &job),
                Some(Answer::Failed(Failure::Denied, "tool may not run".into()))
            );
        }
        // The same content in another directory is another program.
        let elsewhere = tool("echo second");
        let second = find("tool", directory.path().as_os_str()).unwrap().identity;
        let moved = find("tool", elsewhere.path().as_os_str()).unwrap().identity;
        assert_ne!(second, moved);
    }

    #[test]
    fn nobody_is_asked_without_a_terminal() {
        let directory = tool("echo changed");
        let refused = |programs: &mut Programs| {
            let Some(Answer::Failed(Failure::Denied, problem)) = wait(programs, &job("tool", b""))
            else {
                panic!("it was not refused");
            };
            problem
        };
        let mut none = programs(directory.path());
        none.never_ask("nobody is here");
        assert_eq!(refused(&mut none), "tool did not run: nobody is here");
        let mut other = programs(directory.path());
        other.never_ask("nobody is here");
        other.decided.push(Decided {
            command: "tool".into(),
            program: Some([0; 32]),
            decision: Decision::Allow,
        });
        let problem = refused(&mut other);
        assert!(problem.contains("not the program of the saved decision"));
    }

    #[test]
    fn a_program_ends_with_its_run() {
        let directory = tempfile::tempdir().unwrap();
        let list = directory.path().join("processes");
        write(
            directory.path(),
            &format!(
                "sleep 60 &\necho $! $$ > '{0}.part'\nmv '{0}.part' '{0}'\nwait",
                list.display()
            ),
        );
        let mut programs = programs(directory.path());
        programs.allow("tool");
        let job = job("tool", b"");
        let started = Instant::now();
        while !list.exists() {
            assert!(matches!(
                programs.poll(&job, &mut document),
                Exchanged::Nothing
            ));
            assert!(started.elapsed() < Duration::from_secs(30));
        }
        // A poll returns soon, so that the run can end at any time.
        let started = Instant::now();
        assert!(matches!(
            programs.poll(&job, &mut document),
            Exchanged::Nothing
        ));
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(programs);
        for process in fs::read_to_string(&list).unwrap().split_whitespace() {
            let alive = || {
                Command::new("kill")
                    .args(["-0", process])
                    .stderr(Stdio::null())
                    .status()
                    .unwrap()
                    .success()
            };
            while alive() {
                assert!(started.elapsed() < Duration::from_secs(30), "{process}");
                thread::sleep(POLL);
            }
        }
    }

    #[test]
    fn a_stopped_program_does_not_wait_for_escape() {
        let (answer, _) = run("kill -TTIN $$; echo went on", &job("tool", b""));
        assert_eq!(
            failure(answer),
            "tool wants to use the terminal, which the editor needs"
        );
    }

    #[test]
    fn a_program_cannot_hold_up_the_run_after_its_end() {
        let started = Instant::now();
        let (answer, output) = run("sleep 60 & echo done", &job("tool", b""));
        assert_eq!(answer, Answer::Exited(0, None));
        assert_eq!(output, b"done\n");
        assert!(started.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn output_and_copies_have_limits() {
        let (answer, _) = run("exec yes", &job("tool", b""));
        assert_eq!(failure(answer), "tool printed more than 16 MiB");
        let directory = tool("echo never");
        let mut programs = programs(directory.path());
        let job = job("tool {document}", b"");
        programs.allow(&job.command);
        programs.describe("large.bin", MAX_COPY_BYTES + 1);
        let answer = wait(&mut programs, &job).unwrap();
        assert_eq!(failure(answer), "tool gets files of up to 1 GiB");
        programs.describe("gone.bin", 10);
        let answer = loop {
            let mut broken = |_: u64, _: &mut [u8]| Err("it changed".to_owned());
            match programs.poll(&job, &mut broken) {
                Exchanged::Answer(answer) => break answer,
                Exchanged::Nothing => {}
                Exchanged::Ask => panic!("it asks"),
            }
        };
        assert_eq!(
            failure(answer),
            "the copy of the open file failed: it changed"
        );
    }

    #[test]
    fn a_program_comes_from_an_absolute_directory_of_path() {
        let directory = tempfile::tempdir().unwrap();
        for place in ["plain", "folder", "right"] {
            fs::create_dir(directory.path().join(place)).unwrap();
        }
        fs::write(directory.path().join("plain/tool"), "not a program").unwrap();
        fs::create_dir(directory.path().join("folder/tool")).unwrap();
        let find_in = |places: &[&str]| {
            let places = places.iter().map(|place| match *place {
                "relative" => PathBuf::from("."),
                place => directory.path().join(place),
            });
            find("tool", &env::join_paths(places).unwrap())
        };
        let error = find_in(&["plain", "folder", "relative", "missing"]).unwrap_err();
        assert_eq!(error, "tool is not in a directory of PATH");
        write(&directory.path().join("right"), "");
        let found = find_in(&["plain", "folder", "right"]).unwrap();
        assert_eq!(found.path, directory.path().join("right/tool"));
    }
}
