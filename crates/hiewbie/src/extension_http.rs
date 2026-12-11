//! Send the HTTP requests of extensions. A request starts only after a decision
//! of the user, and runs on a thread of its own, so that a slow server never
//! blocks the cancellation or the time limit of a run.

use std::io::Read;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use hiewbie_core::extensions::{AnalysisManifest, Decision, Grants, Permission};
use hiewbie_plugin::{Answer, Exchanged, Failure, Method, Network, Request, Wanted};
use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, AsSendBody, Body, http};

/// How long one poll waits for the server.
const POLL: Duration = Duration::from_millis(40);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest silence of a server in the middle of an answer.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const PART_BYTES: usize = 64 * 1024;

/// What the user wants for a question about one request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Choice {
    /// Send this one, and ask again for the next.
    Once,
    /// Decide for every request of this run to the same server.
    Run(Decision),
}

/// The requests of one run.
#[derive(Default)]
pub(crate) struct Client {
    /// Decisions by server for this run.
    decided: Vec<(String, Decision)>,
    /// What a request without a decision gets when nobody can be asked.
    unattended: Option<&'static str>,
    once: bool,
    answers: Option<Receiver<Answer>>,
}

impl Client {
    /// Use the decisions that the user made for this module before. One that
    /// the user made for this run counts more.
    pub(crate) fn remember(&mut self, manifest: &AnalysisManifest, grants: &Grants) {
        for origin in &manifest.origins {
            if self.decision(origin).is_none()
                && let Some(decision) = grants.decision(manifest, Permission::Requests(origin))
            {
                self.decided.push((origin.clone(), decision));
            }
        }
    }

    /// Refuse a request without a decision for this reason instead of asking.
    pub(crate) fn never_ask(&mut self, reason: &'static str) {
        self.unattended = Some(reason);
    }

    /// Decide about the request that the run waits with.
    pub(crate) fn decide(&mut self, origin: &str, choice: Choice) {
        match choice {
            Choice::Once => self.once = true,
            Choice::Run(decision) => {
                self.decided.retain(|(other, _)| other != origin);
                self.decided.push((origin.to_owned(), decision));
            }
        }
    }

    fn decision(&self, origin: &str) -> Option<Decision> {
        self.decided
            .iter()
            .find(|(other, _)| other == origin)
            .map(|(_, decision)| *decision)
    }

    fn start(&mut self, request: &Request) -> Exchanged {
        let allowed = std::mem::take(&mut self.once)
            || match (self.decision(request.origin()), self.unattended) {
                (Some(decision), _) => decision == Decision::Allow,
                (None, Some(reason)) => {
                    let problem = format!("no request to {}: {reason}", request.origin());
                    return Exchanged::Answer(Answer::Failed(Failure::Denied, problem));
                }
                (None, None) => return Exchanged::Ask,
            };
        if !allowed {
            let problem = format!("requests to {} are refused", request.origin());
            return Exchanged::Answer(Answer::Failed(Failure::Denied, problem));
        }
        let (sender, answers) = sync_channel(1);
        let request = request.clone();
        let started = thread::Builder::new()
            .name("extension request".into())
            .spawn(move || exchange(&request, &sender));
        match started {
            Ok(_) => {
                self.answers = Some(answers);
                Exchanged::Nothing
            }
            Err(error) => Exchanged::Answer(Answer::Failed(Failure::Connection, error.to_string())),
        }
    }
}

impl Network for Client {
    fn poll(&mut self, wanted: Wanted<'_>) -> Exchanged {
        let answers = match (&self.answers, wanted) {
            (Some(answers), _) => answers,
            (None, Wanted::Answer(request)) => return self.start(request),
            (None, Wanted::Body) => return Exchanged::Answer(Answer::Body(Vec::new())),
        };
        let answer = match answers.recv_timeout(POLL) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Timeout) => return Exchanged::Nothing,
            Err(RecvTimeoutError::Disconnected) => {
                let problem = "the connection ended without an answer".into();
                Answer::Failed(Failure::Connection, problem)
            }
        };
        let more = match &answer {
            Answer::Status(_) => true,
            Answer::Body(bytes) => !bytes.is_empty(),
            Answer::Redirect(_) | Answer::Failed(..) => false,
        };
        if !more {
            self.answers = None;
        }
        Exchanged::Answer(answer)
    }
}

/// One client for the process, so that it reads the certificates once.
fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        // rustls prefers AWS-LC for its post-quantum key exchange. That one needs
        // more tools to build than some of our targets have.
        #[expect(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let tls = TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(Arc::new(provider))
            .build();
        Agent::config_builder()
            .tls_config(tls)
            .user_agent("hiewbie")
            // The run decides about every address on its own.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_recv_response(Some(READ_TIMEOUT))
            .timeout_per_read(Some(READ_TIMEOUT))
            .timeout_per_write(Some(READ_TIMEOUT))
            .build()
            .new_agent()
    })
}

/// Send one request and pass the answer on. It stops when nobody waits for the
/// next part.
fn exchange(request: &Request, sender: &SyncSender<Answer>) {
    let response = match send(request) {
        Ok(response) => response,
        Err(error) => {
            let _ = sender.send(failed(request, &error));
            return;
        }
    };
    let status = response.status();
    let location = response
        .headers()
        .get(http::header::LOCATION)
        .filter(|_| matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308));
    if let Some(location) = location {
        let location = String::from_utf8_lossy(location.as_bytes()).into_owned();
        let _ = sender.send(Answer::Redirect(location));
        return;
    }
    if sender.send(Answer::Status(status.as_u16())).is_err() {
        return;
    }
    let mut body = response.into_body().into_reader();
    loop {
        let mut part = vec![0; PART_BYTES];
        let (answer, last) = match body.read(&mut part) {
            Ok(count) => {
                part.truncate(count);
                (Answer::Body(part), count == 0)
            }
            Err(error) => (failed(request, &ureq::Error::from(error)), true),
        };
        if sender.send(answer).is_err() || last {
            return;
        }
    }
}

fn send(request: &Request) -> Result<http::Response<Body>, ureq::Error> {
    let mut message = http::Request::builder()
        .method(request.method.name())
        .uri(&request.url);
    for (name, value) in &request.headers {
        message = message.header(name, value);
    }
    if request.method == Method::Post {
        run(request, message.body(&request.body[..])?)
    } else {
        run(request, message.body(())?)
    }
}

fn run(
    request: &Request,
    message: http::Request<impl AsSendBody>,
) -> Result<http::Response<Body>, ureq::Error> {
    if is_here(request.origin()) {
        // The question named this computer, so a proxy must not get it.
        let message = agent().configure_request(message).proxy(None).build();
        agent().run(message)
    } else {
        agent().run(message)
    }
}

/// Whether a server of a manifest is this computer.
fn is_here(origin: &str) -> bool {
    let host = origin.split_once("://").map_or(origin, |(_, host)| host);
    ["localhost", "127.0.0.1", "[::1]"].iter().any(|here| {
        host.strip_prefix(here)
            .is_some_and(|port| port.is_empty() || port.starts_with(':'))
    })
}

fn failed(request: &Request, error: &ureq::Error) -> Answer {
    let (failure, reason) = match error {
        ureq::Error::Timeout(_) => (Failure::Timeout, error.to_string()),
        ureq::Error::Io(error) => (Failure::Connection, error.to_string()),
        _ => (Failure::Connection, error.to_string()),
    };
    Answer::Failed(failure, format!("{}: {reason}", request.origin()))
}

#[cfg(test)]
#[path = "../tests/support/http_server.rs"]
pub(crate) mod test_server;

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::test_server::{Server, answer, serve};
    use super::*;

    fn request(server: &Server, text: &str) -> Request {
        let text = text.replacen("ORIGIN", &server.origin, 1);
        Request::parse(text.as_bytes(), std::slice::from_ref(&server.origin)).unwrap()
    }

    fn allowed(server: &Server) -> Client {
        let mut client = Client::default();
        client.decide(&server.origin, Choice::Run(Decision::Allow));
        client
    }

    fn wait(client: &mut Client, wanted: Wanted<'_>) -> Answer {
        let started = Instant::now();
        loop {
            match client.poll(wanted) {
                Exchanged::Answer(answer) => return answer,
                Exchanged::Nothing => assert!(started.elapsed() < Duration::from_secs(20)),
                Exchanged::Ask => panic!("the client asks"),
            }
        }
    }

    fn body(client: &mut Client) -> Result<Vec<u8>, Failure> {
        let mut all = Vec::new();
        loop {
            match wait(client, Wanted::Body) {
                Answer::Body(part) if part.is_empty() => return Ok(all),
                Answer::Body(part) => all.extend(part),
                Answer::Failed(failure, _) => return Err(failure),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_request_and_its_answer_arrive_whole() {
        let large: Vec<u8> = (0..300_000_u32).map(|index| index as u8).collect();
        let server = serve(vec![
            answer("404 Not Found", &large),
            answer("200 OK", b""),
            answer("204 No Content", b""),
        ]);
        let mut client = allowed(&server);
        let post = request(
            &server,
            "POST ORIGIN/a?b=c\nx-key: one two\ncontent-type: text/plain\n\nthe data",
        );
        assert_eq!(
            wait(&mut client, Wanted::Answer(&post)),
            Answer::Status(404)
        );
        assert_eq!(body(&mut client), Ok(large));
        let sent = server.requests.recv().unwrap().to_ascii_lowercase();
        assert!(sent.starts_with("post /a?b=c http/1.1\r\n"), "{sent}");
        for part in [
            "\r\nx-key: one two\r\n",
            "\r\ncontent-type: text/plain\r\n",
            "\r\nuser-agent: hiewbie\r\n",
        ] {
            assert!(sent.contains(part), "{sent}");
        }
        assert!(sent.ends_with("the data"), "{sent}");
        for unwanted in ["cookie", "referer", "accept-encoding"] {
            assert!(!sent.contains(unwanted), "{sent}");
        }

        let head = request(&server, "HEAD ORIGIN/\n\n");
        assert_eq!(
            wait(&mut client, Wanted::Answer(&head)),
            Answer::Status(200)
        );
        assert_eq!(body(&mut client), Ok(Vec::new()));
        // Nothing is left of an answer that the module did not read.
        let get = request(&server, "GET ORIGIN/\n\n");
        assert_eq!(wait(&mut client, Wanted::Answer(&get)), Answer::Status(204));
    }

    #[test]
    fn a_server_on_this_computer_needs_no_proxy() {
        for origin in [
            "http://localhost",
            "http://127.0.0.1:5000",
            "https://[::1]:8443",
            "https://localhost:1",
        ] {
            assert!(is_here(origin), "{origin}");
        }
        for origin in [
            "https://example.com",
            "https://localhost.example.com",
            "https://127.0.0.10",
        ] {
            assert!(!is_here(origin), "{origin}");
        }
    }

    #[test]
    fn nothing_is_sent_without_a_decision() {
        let server = serve(vec![answer("200 OK", b"")]);
        let get = request(&server, "GET ORIGIN/\n\n");
        let mut client = Client::default();
        assert!(matches!(client.poll(Wanted::Answer(&get)), Exchanged::Ask));
        client.decide(&server.origin, Choice::Run(Decision::Deny));
        for _ in 0..2 {
            let Answer::Failed(Failure::Denied, problem) = wait(&mut client, Wanted::Answer(&get))
            else {
                panic!("the request was not refused");
            };
            assert_eq!(
                problem,
                format!("requests to {} are refused", server.origin)
            );
        }
        let mut client = Client::default();
        client.never_ask("nobody is here");
        let Answer::Failed(Failure::Denied, problem) = wait(&mut client, Wanted::Answer(&get))
        else {
            panic!("the request was not refused");
        };
        assert!(problem.contains("nobody is here"), "{problem}");
        assert!(server.requests.try_recv().is_err());

        // A decision for one request does not count for the next.
        let mut client = Client::default();
        client.decide(&server.origin, Choice::Once);
        assert_eq!(wait(&mut client, Wanted::Answer(&get)), Answer::Status(200));
        assert_eq!(body(&mut client), Ok(Vec::new()));
        assert!(matches!(client.poll(Wanted::Answer(&get)), Exchanged::Ask));
    }

    #[test]
    fn a_redirect_is_reported_and_not_followed() {
        let server = serve(vec![
            b"HTTP/1.1 302 Found\r\nLocation: /next?a\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_vec(),
            answer("302 Found", b"no address"),
        ]);
        let get = request(&server, "GET ORIGIN/\n\n");
        let mut client = allowed(&server);
        assert_eq!(
            wait(&mut client, Wanted::Answer(&get)),
            Answer::Redirect("/next?a".into())
        );
        assert_eq!(wait(&mut client, Wanted::Answer(&get)), Answer::Status(302));
        assert_eq!(server.requests.iter().take(2).count(), 2);
    }

    #[test]
    fn a_broken_or_silent_server_is_a_failure() {
        let server = serve(vec![
            b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nhalf".to_vec(),
            b"not HTTP at all\r\n\r\n".to_vec(),
            Vec::new(),
        ]);
        let get = request(&server, "GET ORIGIN/\n\n");
        let mut client = allowed(&server);
        assert_eq!(wait(&mut client, Wanted::Answer(&get)), Answer::Status(200));
        assert_eq!(body(&mut client), Err(Failure::Connection));
        let Answer::Failed(Failure::Connection, problem) = wait(&mut client, Wanted::Answer(&get))
        else {
            panic!("the answer was accepted");
        };
        assert!(problem.starts_with(&server.origin), "{problem}");

        // A poll returns soon, so that the run can end at any time.
        assert!(matches!(
            client.poll(Wanted::Answer(&get)),
            Exchanged::Nothing
        ));
        let started = Instant::now();
        assert!(matches!(
            client.poll(Wanted::Answer(&get)),
            Exchanged::Nothing
        ));
        assert!(started.elapsed() < Duration::from_secs(5));

        // Nothing listens on the port of a listener that is gone.
        let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", gone.local_addr().unwrap());
        drop(gone);
        let text = format!("GET {origin}/\n\n");
        let get = Request::parse(text.as_bytes(), std::slice::from_ref(&origin)).unwrap();
        let mut client = Client::default();
        client.decide(&origin, Choice::Once);
        assert!(matches!(
            wait(&mut client, Wanted::Answer(&get)),
            Answer::Failed(Failure::Connection, _)
        ));
    }
}
