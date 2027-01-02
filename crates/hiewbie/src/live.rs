//! A running editor that one program of the same user can work in.
//!
//! The editor listens on the loopback interface after the user shared the
//! session. A file in the private state directory has the port and a random
//! token, so only a program that can read this file gets in. Both sides send one
//! JSON object in a line. The editor answers one request after the other.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const SCHEMA_VERSION: u32 = 1;
/// The longest line in both directions.
pub(crate) const MAX_LINE: u64 = 4 << 20;
/// How long a new client may take to send its token.
const HELLO_TIME: Duration = Duration::from_secs(5);
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);

/// What the file about a shared session says.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Session {
    schema_version: u32,
    pub(crate) process: u32,
    port: u16,
    token: String,
    /// The name of the open file, to choose between several editors.
    pub(crate) file: String,
}

/// The first line of a client.
#[derive(Deserialize, Serialize)]
struct Hello {
    token: String,
    client: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Request {
    pub(crate) id: u64,
    pub(crate) tool: String,
    #[serde(default)]
    pub(crate) arguments: Map<String, Value>,
}

/// Why the editor did not do what a client asked for.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Refusal {
    pub(crate) code: String,
    pub(crate) message: String,
}

impl Refusal {
    pub(crate) fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Answer {
    pub(crate) id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<Refusal>,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum FromClient {
    Cancel { cancel: u64 },
    Request(Request),
}

pub(crate) enum Event {
    Connected(String),
    Request(Request),
    /// The client does not wait for this request any more.
    Canceled(u64),
    Disconnected,
}

/// The side of the editor. Dropping it ends the connection and removes the file.
pub(crate) struct Endpoint {
    file: PathBuf,
    stop: Arc<AtomicBool>,
    client: Arc<Mutex<Option<TcpStream>>>,
    events: Receiver<Event>,
}

/// Where running editors say how to reach them.
pub(crate) fn directory() -> Option<PathBuf> {
    crate::settings::state_directory().map(|state| state.join("sessions"))
}

fn token() -> io::Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Create a directory and a file that only the user can read. On Windows the
/// state directory has this protection already.
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let directory = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(directory)?;
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        if fs::symlink_metadata(directory)?.is_symlink() {
            return Err(io::Error::other("the session directory is a link"));
        }
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))?;
        options.mode(0o600);
    }
    // A file of an editor that crashed can have the same process number.
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    options.open(path)?.write_all(bytes)
}

fn write_line(mut stream: &TcpStream, message: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    stream.write_all(&line)
}

/// One line without its end, or `None` at the end of the stream.
fn read_line(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    reader
        .by_ref()
        .take(MAX_LINE + 1)
        .read_until(b'\n', &mut line)?;
    if line.len() as u64 > MAX_LINE {
        return Err(io::Error::other("a message is too long"));
    }
    if line.pop() != Some(b'\n') {
        return Ok(None);
    }
    Ok(Some(line))
}

/// Compare without a hint about the first wrong character.
fn same_token(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0, |different, (a, b)| different | (a ^ b))
            == 0
}

impl Endpoint {
    /// Listen for one client and write the file that leads to the port.
    pub(crate) fn open(directory: &Path, document: &str) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let process = std::process::id();
        let session = Session {
            schema_version: SCHEMA_VERSION,
            process,
            port: listener.local_addr()?.port(),
            token: token()?,
            file: document.to_owned(),
        };
        let file = directory.join(format!("{process}.json"));
        write_private(&file, &serde_json::to_vec_pretty(&session)?)?;
        let (sender, events) = mpsc::channel();
        let endpoint = Self {
            file,
            stop: Arc::default(),
            client: Arc::default(),
            events,
        };
        let (stop, client) = (endpoint.stop.clone(), endpoint.client.clone());
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let (client, sender) = (client.clone(), sender.clone());
                        let token = session.token.clone();
                        thread::spawn(move || {
                            let _ = serve(stream, &token, &client, &sender);
                        });
                    }
                    Err(_) => thread::sleep(ACCEPT_PAUSE),
                }
            }
        });
        Ok(endpoint)
    }

    pub(crate) fn next(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    pub(crate) fn answer(&self, answer: &Answer) {
        let client = self.client.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(stream) = &*client
            && write_line(stream, answer).is_err()
        {
            // The reader of this stream reports the end.
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    /// End the connection of the present client. Another one can come.
    pub(crate) fn disconnect(&self) {
        let client = self.client.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(stream) = &*client {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.disconnect();
        let _ = fs::remove_file(&self.file);
    }
}

/// Check the token of a client and pass on what it sends.
fn serve(
    stream: TcpStream,
    token: &str,
    client: &Mutex<Option<TcpStream>>,
    events: &Sender<Event>,
) -> io::Result<()> {
    // Windows gives the accepted socket the mode of the listener.
    stream.set_nonblocking(false)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(HELLO_TIME))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let hello = read_line(&mut reader)?.unwrap_or_default();
    let refuse = |code, message: &str| {
        let error = Some(Refusal::new(code, message));
        write_line(
            &stream,
            &Answer {
                id: 0,
                result: None,
                error,
            },
        )
    };
    let Some(hello) = serde_json::from_slice::<Hello>(&hello)
        .ok()
        .filter(|hello| same_token(&hello.token, token))
    else {
        return refuse("denied", "the token is not the one of this session");
    };
    {
        let mut place = client.lock().unwrap_or_else(PoisonError::into_inner);
        if place.is_some() {
            return refuse("busy", "another program works in this session");
        }
        *place = Some(stream.try_clone()?);
    }
    stream.set_read_timeout(None)?;
    write_line(
        &stream,
        &Answer {
            id: 0,
            result: Some(Value::Null),
            error: None,
        },
    )?;
    let _ = events.send(Event::Connected(hello.client));
    while let Ok(Some(line)) = read_line(&mut reader) {
        let event = match serde_json::from_slice(&line) {
            Ok(FromClient::Request(request)) => Event::Request(request),
            Ok(FromClient::Cancel { cancel }) => Event::Canceled(cancel),
            Err(_) => break,
        };
        if events.send(event).is_err() {
            break;
        }
    }
    let _ = stream.shutdown(Shutdown::Both);
    *client.lock().unwrap_or_else(PoisonError::into_inner) = None;
    let _ = events.send(Event::Disconnected);
    Ok(())
}

/// The sessions that editors of this user share now.
pub(crate) fn sessions(directory: &Path) -> Vec<Session> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut sessions: Vec<Session> = entries
        .filter_map(|entry| fs::read(entry.ok()?.path()).ok())
        .filter_map(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(|session: &Session| session.schema_version == SCHEMA_VERSION)
        .collect();
    sessions.sort_by_key(|session| session.process);
    sessions
}

/// The side of the program that works in an editor.
pub(crate) struct Connection {
    stream: TcpStream,
}

impl Connection {
    /// Connect and send the token. The reader gives the lines of the editor.
    pub(crate) fn open(
        session: &Session,
        client: &str,
    ) -> io::Result<(Self, impl FnMut() -> Option<Answer> + Send + use<>)> {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, session.port))?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(HELLO_TIME))?;
        write_line(
            &stream,
            &Hello {
                token: session.token.clone(),
                client: client.chars().take(64).collect(),
            },
        )?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut answer = move || {
            let line = read_line(&mut reader).ok()??;
            serde_json::from_slice::<Answer>(&line).ok()
        };
        match answer() {
            Some(Answer { error: None, .. }) => {}
            Some(Answer {
                error: Some(refusal),
                ..
            }) => return Err(io::Error::other(refusal.message)),
            None => return Err(io::Error::other("the editor did not answer")),
        }
        stream.set_read_timeout(None)?;
        Ok((Self { stream }, answer))
    }

    pub(crate) fn request(&self, request: &Request) -> io::Result<()> {
        write_line(&self.stream, request)
    }

    pub(crate) fn cancel(&self, id: u64) -> io::Result<()> {
        write_line(&self.stream, &FromClient::Cancel { cancel: id })
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn wait(endpoint: &Endpoint) -> Event {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            if let Some(event) = endpoint.next() {
                return event;
            }
            thread::sleep(Duration::from_millis(2));
        }
        panic!("no event came");
    }

    #[test]
    fn a_program_with_the_token_gets_in_and_the_file_goes_with_the_session() {
        let folder = tempfile::tempdir().unwrap();
        let directory = folder.path().join("state").join("sessions");
        let endpoint = Endpoint::open(&directory, "a.bin").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&directory), mode(&endpoint.file)), (0o700, 0o600));
        }
        let [session] = &sessions(&directory)[..] else {
            panic!("one session is shared");
        };
        assert_eq!(
            (session.process, session.file.as_str()),
            (std::process::id(), "a.bin")
        );
        assert_eq!(session.token.len(), 64);

        // Another token is refused, and the session does not see it.
        let wrong = Session {
            token: "0".repeat(64),
            ..session.clone()
        };
        let error = Connection::open(&wrong, "x").err().unwrap();
        assert!(error.to_string().contains("token"), "{error}");
        assert!(endpoint.next().is_none());

        let (connection, mut answers) = Connection::open(session, "client 1").unwrap();
        assert!(matches!(wait(&endpoint), Event::Connected(name) if name == "client 1"));
        // One client at a time.
        let error = Connection::open(session, "y").err().unwrap();
        assert!(error.to_string().contains("another program"), "{error}");

        let request = Request {
            id: 7,
            tool: "read_bytes".into(),
            arguments: Map::new(),
        };
        connection.request(&request).unwrap();
        assert!(matches!(wait(&endpoint), Event::Request(request) if request.id == 7));
        endpoint.answer(&Answer {
            id: 7,
            result: Some("ok".into()),
            error: None,
        });
        assert_eq!(answers().unwrap().result.unwrap(), "ok");
        connection.cancel(8).unwrap();
        assert!(matches!(wait(&endpoint), Event::Canceled(8)));

        // The next one can come after the first has gone.
        drop(connection);
        assert!(matches!(wait(&endpoint), Event::Disconnected));
        let (_again, mut answers) = Connection::open(session, "client 2").unwrap();
        assert!(matches!(wait(&endpoint), Event::Connected(_)));
        drop(endpoint);
        assert!(answers().is_none());
        assert!(sessions(&directory).is_empty());
    }
}
