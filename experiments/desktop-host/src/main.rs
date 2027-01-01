//! Research probe for a desktop application (#504): the packaged browser
//! editor in a system WebView, with files read and written by native code.
//!
//! The page and its WebAssembly engine stay as they are, except for the seams
//! in `seams.rs`. This is no product code: it has no menus, no settings and no
//! recovery journal.

mod host_file;
mod seams;

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use host_file::HostFile;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::http::{Method, Request, Response};
use wry::{BackgroundThrottlingPolicy, RequestAsyncResponder, WebViewBuilder};

enum UserEvent {
    /// The page finished the probe, with its report.
    Done(String),
}

struct Options {
    site: PathBuf,
    file: PathBuf,
    /// A scenario that drives the page and reports. Without one the window
    /// stays open.
    probe: Option<PathBuf>,
    /// Keep the window away from the person at this computer. macOS gives a
    /// hidden page little time on a busy machine, so do not measure with it.
    hidden: bool,
    extension: Option<PathBuf>,
}

fn options() -> Result<Options, String> {
    let mut paths = Vec::new();
    let (mut probe, mut extension, mut hidden) = (None, None, false);
    let mut arguments = std::env::args_os().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--probe") => probe = arguments.next().map(PathBuf::from),
            Some("--hidden") => hidden = true,
            Some("--extension") => extension = arguments.next().map(PathBuf::from),
            _ => paths.push(PathBuf::from(argument)),
        }
    }
    let [site, file] = <[PathBuf; 2]>::try_from(paths).map_err(
        |_| "usage: hiewbie-desktop-host-probe SITE FILE [--probe SCRIPT] [--extension HXE] [--hidden]",
    )?;
    Ok(Options {
        site,
        file,
        probe,
        hidden,
        extension,
    })
}

fn main() -> ExitCode {
    // The event loop ends the process, so only an error comes back.
    let result = match std::env::args_os().nth(1) {
        Some(first) if first == "--native-search" => native_search(),
        _ => options().and_then(run),
    };
    let Err(error) = result;
    eprintln!("hiewbie-desktop-host-probe: {error}");
    ExitCode::FAILURE
}

/// The same search as in the page, by the same engine as native code.
fn native_search() -> Result<std::convert::Infallible, String> {
    use hiewbie_core::{Document, HexSearchPattern, SearchProgress, SearchRequest, SearchStream};
    let path = std::env::args_os()
        .nth(2)
        .ok_or("--native-search needs a file")?;
    let file = HostFile::open(Path::new(&path)).map_err(|error| error.to_string())?;
    let length = file.len();
    let pattern =
        HexSearchPattern::parse("DE AD BE EF 01 02 03 04").map_err(|error| error.to_string())?;
    let started = std::time::Instant::now();
    let mut document = Document::new(file);
    let mut search = SearchStream::new(SearchRequest::hex(&pattern), length, document.generation());
    while matches!(
        search
            .step(&mut document, 64 * 1024)
            .map_err(|error| error.to_string())?,
        SearchProgress::Pending { .. }
    ) {}
    println!("{}", started.elapsed().as_millis());
    std::process::exit(0)
}

fn run(options: Options) -> Result<std::convert::Infallible, String> {
    let host = Arc::new(Host {
        site: options
            .site
            .canonicalize()
            .map_err(|error| error.to_string())?,
        file: Mutex::new(HostFile::open(&options.file).map_err(|error| error.to_string())?),
        probe: options
            .probe
            .as_deref()
            .map(std::fs::read)
            .transpose()
            .map_err(|error| error.to_string())?,
        extension: options
            .extension
            .as_deref()
            .map(std::fs::read)
            .transpose()
            .map_err(|error| error.to_string())?,
    });
    let hidden = options.hidden;

    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    if hidden {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        // The probe must not take the focus of the person at this computer.
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }
    let window = WindowBuilder::new()
        .with_title("hiewbie desktop probe")
        .with_inner_size(tao::dpi::LogicalSize::new(1180.0, 760.0))
        .with_visible(!hidden)
        .build(&event_loop)
        .map_err(|error| error.to_string())?;
    let proxy = event_loop.create_proxy();
    let served = Arc::clone(&host);
    let _webview = WebViewBuilder::new()
        .with_asynchronous_custom_protocol("hiewbie".into(), move |_id, request, responder| {
            let host = Arc::clone(&served);
            // A read of a slow disk must not stop the window.
            std::thread::spawn(move || host.answer(&request, responder));
        })
        .with_ipc_handler(move |message| {
            let message = message.into_body();
            // A report is one JSON object. Anything else tells how far it came.
            if message.starts_with('{') {
                let _ = proxy.send_event(UserEvent::Done(message));
            } else {
                eprintln!("{message}");
            }
        })
        // WebKit stops the timers of a hidden page after a moment.
        .with_background_throttling(if hidden {
            BackgroundThrottlingPolicy::Disabled
        } else {
            BackgroundThrottlingPolicy::Throttle
        })
        // Windows opens this as http://hiewbie.localhost, which counts as a
        // secure context. Browsers force HTTPS on a name that ends in .app.
        .with_url("hiewbie://localhost/index.html")
        .build(&window)
        .map_err(|error| error.to_string())?;
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(UserEvent::Done(report)) => {
                println!("{report}");
                *flow = ControlFlow::Exit;
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *flow = ControlFlow::Exit;
            }
            _ => {}
        }
    })
}

struct Host {
    site: PathBuf,
    file: Mutex<HostFile>,
    probe: Option<Vec<u8>>,
    extension: Option<Vec<u8>>,
}

type Body = Cow<'static, [u8]>;

impl Host {
    fn answer(&self, request: &Request<Vec<u8>>, responder: RequestAsyncResponder) {
        let (status, kind, body) = match self.route(request) {
            Ok((kind, body)) => (200, kind, body),
            Err((status, error)) => (status, "text/plain; charset=utf-8", error.into_bytes()),
        };
        if std::env::var_os("HIEWBIE_PROBE_TRACE").is_some() {
            eprintln!("{status} {} {}", request.method(), request.uri());
        }
        let response = Response::builder()
            .status(status)
            .header("Content-Type", kind)
            .header("Cache-Control", "no-store")
            // The portable HEM worker needs shared memory.
            .header("Cross-Origin-Opener-Policy", "same-origin")
            .header("Cross-Origin-Embedder-Policy", "require-corp")
            .body(Body::Owned(body))
            .expect("the headers are valid");
        responder.respond(response);
    }

    fn route(&self, request: &Request<Vec<u8>>) -> Result<(&'static str, Vec<u8>), (u16, String)> {
        let failed = |error: std::io::Error| (409, error.to_string());
        let uri = request.uri();
        let number = |name: &str| {
            uri.query()
                .unwrap_or_default()
                .split('&')
                .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
                .and_then(|value| value.parse::<u64>().ok())
                .ok_or((400, format!("{name} is missing")))
        };
        let bytes = "application/octet-stream";
        match (request.method(), uri.path()) {
            (&Method::GET, "/host/file") => {
                let file = self.file.lock().expect("no reader panics");
                let meta =
                    serde_json::json!({ "hostFile": 1, "name": file.name(), "size": file.len() });
                Ok(("application/json", meta.to_string().into_bytes()))
            }
            (&Method::GET, "/host/read") => {
                let file = self.file.lock().expect("no reader panics");
                file.read(number("offset")?, number("length")?)
                    .map(|data| (bytes, data))
                    .map_err(failed)
            }
            (&Method::POST, "/host/save") => {
                let mut file = self.file.lock().expect("no reader panics");
                let length = file.save(request.body()).map_err(failed)?;
                Ok((
                    "application/json",
                    serde_json::json!({ "size": length })
                        .to_string()
                        .into_bytes(),
                ))
            }
            (&Method::GET, "/host/extension") => Ok((
                bytes,
                self.extension
                    .clone()
                    .ok_or((404, "no extension".to_owned()))?,
            )),
            (&Method::GET, path) => self.asset(path),
            _ => Err((405, "not allowed".into())),
        }
    }

    fn asset(&self, path: &str) -> Result<(&'static str, Vec<u8>), (u16, String)> {
        let missing = || (404, format!("{path} is not in the package"));
        let asset = self
            .site
            .join(path.trim_start_matches('/'))
            .canonicalize()
            .map_err(|_| missing())?;
        if !asset.starts_with(&self.site) {
            return Err(missing());
        }
        let data = std::fs::read(&asset).map_err(|_| missing())?;
        let data = match path {
            "/worker.mjs" => seams::worker(data).map_err(|error| (500, error))?,
            "/terminal.mjs" => {
                seams::page(data, self.probe.as_deref()).map_err(|error| (500, error))?
            }
            _ => data,
        };
        Ok((media_type(&asset), data))
    }
}

fn media_type(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("mjs" | "js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}
