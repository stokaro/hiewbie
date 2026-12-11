//! Requests that a running extension sends. The worker sends them with
//! `fetch`; this module decides whether it may, and passes the answer on. A
//! browser cannot run a program, so a module that wants one gets a refusal.

use hiewbie_core::extensions::{Decision, Permission};
use hiewbie_core::{ByteSource, Error};
use hiewbie_plugin::{Answer, Failure, Request, Wanted};
use serde::{Deserialize, Serialize};

use super::Session;
use super::extensions::{DecisionScope, ExtensionRun};

/// The requests of one run.
#[derive(Default)]
pub(super) struct Requests {
    /// How many the worker was told to send. The last one has this number, so
    /// that an answer to an earlier one changes nothing.
    sent: u32,
    /// The worker sends the request that the run waits with.
    sending: bool,
    /// Servers that the user refused for the rest of the run.
    refused: Vec<String>,
}

impl Requests {
    fn send(&mut self) {
        self.sent += 1;
        self.sending = true;
    }

    /// What the worker does next for this run.
    pub(super) fn state(&self, wanted: Option<Wanted<'_>>) -> &'static str {
        match wanted {
            None => "scanning",
            Some(Wanted::Body) => "receiving",
            Some(Wanted::Answer(_)) if self.sending => "sending",
            Some(Wanted::Answer(_)) => "asking",
            // The session refuses it before the page sees it.
            Some(Wanted::Program(_)) => "scanning",
        }
    }

    pub(super) fn frame(&self, wanted: Option<Wanted<'_>>) -> Option<ExtensionRequestFrame> {
        match wanted? {
            Wanted::Answer(request) => Some(ExtensionRequestFrame {
                number: self.sent,
                method: Some(request.method.name()),
                url: Some(request.url.clone()),
                origin: Some(request.origin().to_owned()),
                headers: request.headers.clone(),
                body_length: request.body.len(),
            }),
            Wanted::Body => Some(ExtensionRequestFrame {
                number: self.sent,
                ..ExtensionRequestFrame::default()
            }),
            Wanted::Program(_) => None,
        }
    }
}

/// The request that a run waits for. Only its number is set while the worker
/// reads the body of the answer.
#[derive(Serialize, Debug, Default)]
pub(super) struct ExtensionRequestFrame {
    pub(super) number: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) method: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) origin: Option<String>,
    pub(super) headers: Vec<(String, String)>,
    pub(super) body_length: usize,
}

/// What the worker got for a request instead of bytes.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RequestOutcome {
    Status(u16),
    /// The browser reports neither the reason nor the address of a redirect.
    Connection,
    Timeout,
    Redirect,
}

impl<S: ByteSource> Session<S> {
    /// Use the decision about the server of the request that the run waits
    /// with, if there is one. Otherwise the page asks.
    pub(super) fn check_extension_request(&mut self) {
        let Some(run) = &mut self.extension_run else {
            return;
        };
        let request = match run.analysis.wanted() {
            Some(Wanted::Answer(request)) if !run.requests.sending => request,
            Some(Wanted::Program(job)) => {
                let name = job.command.split(' ').next().unwrap_or_default();
                let problem = format!("a browser cannot run {name}");
                run.analysis
                    .answer(Answer::Failed(Failure::Denied, problem));
                return;
            }
            _ => return,
        };
        let origin = request.origin();
        let decision = if run.requests.refused.iter().any(|other| other == origin) {
            Some(Decision::Deny)
        } else {
            self.extension_grants
                .decision(&run.manifest, Permission::Requests(origin))
        };
        match decision {
            Some(Decision::Allow) => run.requests.send(),
            Some(Decision::Deny) => {
                let problem = format!("requests to {origin} are refused");
                run.analysis
                    .answer(Answer::Failed(Failure::Denied, problem));
            }
            None => {}
        }
    }

    /// Decide about the request that the run waits with. A refusal of one
    /// request counts for this server until the run ends.
    pub(super) fn decide_extension_request(
        &mut self,
        ticket: u32,
        decision: Decision,
        scope: DecisionScope,
    ) -> Result<(), Error> {
        let gone = Error::Unavailable("The extension no longer waits for this decision");
        let Some(run) = &mut self.extension_run else {
            return Err(gone);
        };
        let origin = match run.analysis.wanted() {
            Some(Wanted::Answer(request)) if run.ticket == ticket && !run.requests.sending => {
                request.origin().to_owned()
            }
            _ => return Err(gone),
        };
        match (scope, decision) {
            (DecisionScope::Once, Decision::Allow) => run.requests.send(),
            (DecisionScope::Once, Decision::Deny) => run.requests.refused.push(origin),
            _ => {
                let manifest = run.manifest.clone();
                let permission = Permission::Requests(&origin);
                self.record_decision(&manifest, permission, decision, scope)?;
            }
        }
        self.status = self.running_status();
        self.check_extension_request();
        Ok(())
    }

    /// The run that waits for an answer to this request.
    fn requesting(&mut self, ticket: u32, number: u32) -> Option<&mut ExtensionRun> {
        self.extension_run
            .as_mut()
            .filter(|run| run.ticket == ticket && run.requests.sent == number)
    }

    /// Pass on what the worker got for a request. An answer that comes late
    /// has no effect.
    pub(super) fn answer_extension_request(
        &mut self,
        ticket: u32,
        number: u32,
        outcome: RequestOutcome,
    ) {
        let Some(run) = self.requesting(ticket, number) else {
            return;
        };
        let origin = match run.analysis.wanted() {
            Some(Wanted::Answer(_)) if !run.requests.sending => return,
            Some(Wanted::Answer(request)) => format!("{}: ", request.origin()),
            Some(Wanted::Body) => String::new(),
            Some(Wanted::Program(_)) | None => return,
        };
        let failed = |failure, reason| Answer::Failed(failure, format!("{origin}{reason}"));
        let answer = match outcome {
            RequestOutcome::Status(status) => Answer::Status(status),
            RequestOutcome::Connection => failed(
                Failure::Connection,
                "no connection, or the server does not allow requests from this page",
            ),
            RequestOutcome::Timeout => failed(Failure::Timeout, "no answer in time"),
            RequestOutcome::Redirect => failed(
                Failure::Redirect,
                "the server redirects, and a browser does not say where",
            ),
        };
        run.requests.sending = false;
        run.analysis.answer(answer);
    }

    /// Pass the next bytes of an answer on; none at its end.
    pub(crate) fn add_extension_answer(&mut self, ticket: u32, number: u32, part: Vec<u8>) {
        if let Some(run) = self.requesting(ticket, number)
            && matches!(run.analysis.wanted(), Some(Wanted::Body))
        {
            run.analysis.answer(Answer::Body(part));
        }
    }

    /// The data that the worker sends with a request.
    pub(crate) fn extension_request_body(&self, ticket: u32) -> Option<&[u8]> {
        let run = self
            .extension_run
            .as_ref()
            .filter(|run| run.ticket == ticket)?;
        match run.analysis.wanted()? {
            Wanted::Answer(Request { body, .. }) => Some(body),
            Wanted::Program(_) | Wanted::Body => None,
        }
    }
}
