//! What a module asks of the world outside: requests that it sends with
//! `hiewbie.request`, and programs that it runs with `hiewbie.execute`.
//!
//! The module writes a request as text. The host checks it against the servers
//! that the manifest names, before anybody is asked and before anything is
//! sent. The frontend sends it and passes the answer on in parts. A program is
//! a line of the manifest, so the module only chooses one and gives it input.

use std::fmt;

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use crate::Reader;
use crate::{Rejection, printable};

/// Bytes of one request, with its first line, headers and body.
pub const MAX_REQUEST_BYTES: usize = 1024 * 1024;
/// Bytes that a module can give to a program.
pub const MAX_PROGRAM_INPUT_BYTES: usize = 1024 * 1024;
/// Requests and programs of one run, with the requests that follow a redirect.
pub const MAX_REQUESTS: u32 = 256;
pub const MAX_REQUEST_HEADERS: usize = 16;
pub const MAX_URL_BYTES: usize = 2048;
const MAX_HEADER_BYTES: usize = 4096;
/// Redirects that one request follows.
const MAX_REDIRECTS: u32 = 5;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Method {
    Get,
    Head,
    Post,
}

impl Method {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Post => "POST",
        }
    }
}

/// A checked request. Its URL starts with a server of the manifest.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Request {
    pub method: Method,
    pub url: String,
    /// Bytes of the URL that name the server.
    origin: usize,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    redirects: u32,
}

/// A program of the manifest that the module wants to run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Job {
    /// The line of the manifest: the name of the program and its arguments.
    pub command: String,
    /// What the program reads from its standard input.
    pub input: Vec<u8>,
}

/// A host call that needs a decision of the user first.
pub(crate) enum Asked {
    Request(Request),
    Program(Job),
}

/// Why a request or a program has no answer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    /// The user refused it, or nobody could be asked.
    Denied,
    /// No connection, a broken one, or one the browser did not allow. For a
    /// program: it is not there, did not start or did not end by itself.
    Connection,
    Timeout,
    /// The server sent the request elsewhere, and the host does not follow.
    Redirect,
}

impl Failure {
    /// What `hiewbie.request`, `hiewbie.execute` and `hiewbie.response` return.
    pub(crate) const fn code(self) -> i32 {
        match self {
            Self::Denied => -1,
            Self::Connection => -2,
            Self::Timeout => -3,
            Self::Redirect => -4,
        }
    }
}

/// What a suspended run needs from the frontend before it can go on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Wanted<'a> {
    /// Send this, after a decision of the user, and answer with a status.
    Answer(&'a Request),
    /// Run this, after a decision of the user, and answer with its exit status.
    Program(&'a Job),
    /// The next bytes of the last answer.
    Body,
}

/// What the frontend got for [`Wanted`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Answer {
    Status(u16),
    /// The value of the `Location` header. [`Wanted`] then has the request for
    /// that address, so it needs a decision of its own.
    Redirect(String),
    /// The exit status of a program, which is not negative, and what the user
    /// has to know about it. Its output follows as the body.
    Exited(i32, Option<String>),
    /// Bytes of the body; none at its end.
    Body(Vec<u8>),
    /// With a reason for the user.
    Failed(Failure, String),
}

/// Sends the requests and runs the programs of a run that has a thread of its
/// own.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub trait Network {
    /// Do what the run waits for. A call takes a fraction of a second at most,
    /// so that the run notices its time limit and a cancellation. A program
    /// can need a copy of `document`.
    fn poll(&mut self, wanted: Wanted<'_>, document: &mut Reader<'_>) -> Exchanged;
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[derive(Debug)]
pub enum Exchanged {
    /// Nothing yet.
    Nothing,
    Answer(Answer),
    /// Only the user can decide about the request.
    Ask,
}

/// For a run that cannot send anything.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub struct NoNetwork;

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
impl Network for NoNetwork {
    fn poll(&mut self, _: Wanted<'_>, _: &mut Reader<'_>) -> Exchanged {
        let problem = "nothing can be sent or started from here".into();
        Exchanged::Answer(Answer::Failed(Failure::Denied, problem))
    }
}

impl fmt::Display for Request {
    /// The request as a user reads it before allowing it.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} {}", self.method.name(), self.url)
    }
}

fn refused(reason: impl Into<String>) -> Rejection {
    Rejection::Request(reason.into())
}

impl Request {
    /// Read the text of a request: `METHOD URL`, one `name: value` line for
    /// each header, an empty line, and the body.
    pub fn parse(bytes: &[u8], origins: &[String]) -> Result<Self, Rejection> {
        let end = bytes
            .windows(2)
            .position(|pair| pair == b"\n\n")
            .ok_or_else(|| refused("an empty line must end the headers"))?;
        let head =
            std::str::from_utf8(&bytes[..end]).map_err(|_| refused("the headers are not UTF-8"))?;
        let body = bytes[end + 2..].to_vec();
        let mut lines = head.split('\n');
        let first = lines.next().unwrap_or_default();
        let (method, url) = match first.split_once(' ') {
            Some(("GET", url)) => (Method::Get, url),
            Some(("HEAD", url)) => (Method::Head, url),
            Some(("POST", url)) => (Method::Post, url),
            _ => return Err(refused("expected GET, HEAD or POST and a URL")),
        };
        if method != Method::Post && !body.is_empty() {
            return Err(refused("only POST has a body"));
        }
        let origin = declared(url, origins)?;
        let mut headers = Vec::<(String, String)>::new();
        for line in lines {
            let (name, value) = line
                .split_once(": ")
                .filter(|(name, value)| allowed_header(name) && valid_value(value))
                .ok_or_else(|| refused(format!("the header {} is not allowed", printable(line))))?;
            if headers.len() == MAX_REQUEST_HEADERS || headers.iter().any(|(old, _)| old == name) {
                return Err(refused("too many headers, or one of them twice"));
            }
            headers.push((name.into(), value.into()));
        }
        Ok(Self {
            method,
            url: url.into(),
            origin,
            headers,
            body,
            redirects: 0,
        })
    }

    /// The server, as the manifest names it.
    #[must_use]
    pub fn origin(&self) -> &str {
        &self.url[..self.origin]
    }

    /// The request for the address that a server sent it to.
    pub(crate) fn redirected(self, location: &str, origins: &[String]) -> Result<Self, String> {
        let elsewhere = |url: &str| format!("{} redirects to {}", self.origin(), printable(url));
        if self.method == Method::Post || self.redirects == MAX_REDIRECTS {
            return Err(elsewhere(location));
        }
        let url = if location.starts_with("//") {
            let scheme = self.url.split_once("//").map_or("", |(scheme, _)| scheme);
            format!("{scheme}{location}")
        } else if location.starts_with('/') {
            format!("{}{location}", self.origin())
        } else if has_scheme(location) {
            location.to_owned()
        } else {
            let path = self.url.split(['?', '#']).next().unwrap_or(&self.url);
            let directory = path.rfind('/').map_or(path.len(), |slash| slash + 1);
            format!("{}{location}", &path[..directory])
        };
        // The answer never needs the part after the address.
        let url = url.split('#').next().unwrap_or_default().to_owned();
        let Ok(origin) = declared(&url, origins) else {
            return Err(elsewhere(&url));
        };
        let mut headers = self.headers;
        if url[..origin] != self.url[..self.origin] {
            // Another server must not get a key that was for this one.
            headers.retain(|(name, _)| name == "accept");
        }
        Ok(Self {
            method: self.method,
            url,
            origin,
            headers,
            body: Vec::new(),
            redirects: self.redirects + 1,
        })
    }
}

/// Check a URL and return the length of the server it names.
pub(crate) fn declared(url: &str, origins: &[String]) -> Result<usize, Rejection> {
    let plain = |byte: u8| byte.is_ascii_graphic() && !b"\"#<>\\^`{|}".contains(&byte);
    if url.len() > MAX_URL_BYTES || !url.bytes().all(plain) {
        return Err(refused("the URL is too long or has characters to escape"));
    }
    origins
        .iter()
        .map(String::as_str)
        .find(|origin| {
            url.strip_prefix(origin)
                .is_some_and(|path| path.starts_with('/'))
        })
        .map(str::len)
        .ok_or_else(|| {
            refused(format!(
                "the manifest does not name the server of {}",
                printable(url)
            ))
        })
}

fn has_scheme(location: &str) -> bool {
    location.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(&byte))
    })
}

/// Headers that say what a module wants or sends. The others belong to the
/// connection or to the person, such as a cookie.
fn allowed_header(name: &str) -> bool {
    matches!(name, "accept" | "authorization" | "content-type")
        || name.strip_prefix("x-").is_some_and(|rest| {
            !rest.is_empty()
                && rest
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
}

fn valid_value(value: &str) -> bool {
    value.len() <= MAX_HEADER_BYTES
        && value.trim() == value
        && value.bytes().all(|byte| (b' '..=b'~').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origins() -> Vec<String> {
        ["https://one.example", "http://127.0.0.1:8080"]
            .map(String::from)
            .to_vec()
    }

    fn parse(text: &str) -> Result<Request, String> {
        Request::parse(text.as_bytes(), &origins()).map_err(|error| error.to_string())
    }

    #[test]
    fn a_request_goes_only_to_a_server_of_the_manifest() {
        let request =
            parse("POST https://one.example/a?b=c%20d\naccept: text/plain\nx-key: 1\n\na\n\nb")
                .unwrap();
        assert_eq!(request.method, Method::Post);
        assert_eq!(request.origin(), "https://one.example");
        assert_eq!(request.to_string(), "POST https://one.example/a?b=c%20d");
        assert_eq!(request.body, b"a\n\nb");
        assert_eq!(
            request.headers,
            [
                ("accept".into(), "text/plain".into()),
                ("x-key".into(), "1".into())
            ]
        );
        assert!(parse("GET http://127.0.0.1:8080/\n\n").is_ok());
        let long = format!("GET https://one.example/{}\n\n", "a".repeat(MAX_URL_BYTES));
        for (text, reason) in [
            ("GET https://one.example/", "empty line"),
            ("PUT https://one.example/\n\n", "expected GET"),
            ("GET\n\n", "expected GET"),
            ("GET https://one.example/\n\nbody", "only POST"),
            ("GET https://one.example\n\n", "does not name the server"),
            (
                "GET https://one.example.evil/\n\n",
                "does not name the server",
            ),
            (
                "GET https://one.example@evil/\n\n",
                "does not name the server",
            ),
            ("GET https://one.example:1/\n\n", "does not name the server"),
            ("GET http://one.example/\n\n", "does not name the server"),
            (
                "GET http://127.0.0.1:80801/\n\n",
                "does not name the server",
            ),
            ("GET https://one.example/ a\n\n", "characters to escape"),
            ("GET https://one.example/#a\n\n", "characters to escape"),
            ("GET https://one.example/\r\n\n", "characters to escape"),
            (&long, "too long"),
            ("GET https://one.example/\nhost: a\n\n", "header host: a"),
            ("GET https://one.example/\ncookie: a\n\n", "not allowed"),
            ("GET https://one.example/\nAccept: a\n\n", "not allowed"),
            ("GET https://one.example/\nx-: a\n\n", "not allowed"),
            ("GET https://one.example/\nx-a: a\r\n\n", "not allowed"),
            ("GET https://one.example/\nx-a: 1\nx-a: 2\n\n", "twice"),
        ] {
            let error = parse(text).unwrap_err();
            assert!(error.contains(reason), "{text:?}: {error}");
        }
        let many: String = (0..17).map(|index| format!("x-{index}: a\n")).collect();
        assert!(parse(&format!("GET https://one.example/\n{many}\n")).is_err());
    }

    #[test]
    fn a_redirect_stays_with_the_servers_of_the_manifest() {
        let get = || {
            parse("GET https://one.example/a/b?c=/d\naccept: text/plain\nauthorization: key\n\n")
                .unwrap()
        };
        for (location, url) in [
            ("https://one.example/x", "https://one.example/x"),
            ("/x?y", "https://one.example/x?y"),
            ("x", "https://one.example/a/x"),
            ("//one.example/x", "https://one.example/x"),
            ("x#part", "https://one.example/a/x"),
        ] {
            let request = get().redirected(location, &origins()).unwrap();
            assert_eq!(request.url, url, "{location}");
            assert_eq!(request.headers.len(), 2);
        }
        let other = get()
            .redirected("http://127.0.0.1:8080/x", &origins())
            .unwrap();
        assert_eq!(other.origin(), "http://127.0.0.1:8080");
        assert_eq!(other.headers, [("accept".into(), "text/plain".into())]);
        for location in [
            "https://two.example/x",
            "//two.example/x",
            "http://one.example/x",
            "file:///etc/passwd",
            "",
            "https://one.example",
            "x y",
        ] {
            let result = get().redirected(location, &origins());
            // An empty location names the same directory.
            assert_eq!(result.is_ok(), location.is_empty(), "{location}");
        }
        let post = parse("POST https://one.example/\n\nbody").unwrap();
        let error = post.redirected("/x", &origins()).unwrap_err();
        assert_eq!(error, "https://one.example redirects to /x");
        let mut request = get();
        for _ in 0..MAX_REDIRECTS {
            request = request.redirected("/x", &origins()).unwrap();
        }
        assert!(request.redirected("/x", &origins()).is_err());
    }
}
