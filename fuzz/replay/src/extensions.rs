//! What an extension can send to the host: a manifest, a report, host calls
//! with any arguments, and the module itself. The host calls are compared
//! with a model that owns plain byte vectors.

use std::borrow::Cow;
use std::mem::discriminant;
use std::sync::LazyLock;
use std::time::Duration;

use hiewbie_core::address_map::MapCode;
use hiewbie_core::extension_screen::{
    MAX_KEY_LABEL_CHARS, MAX_LINE_CHARS, MAX_PROMPT_CHARS, MAX_SCREEN_MESSAGE_CHARS,
    MAX_SCREEN_WINDOWS, MAX_WINDOW_LINES, MAX_WINDOW_SIZE, PromptKind, ScreenAction,
    is_screen_char,
};
use hiewbie_core::extensions::{
    Action, ActionKey, AnalysisManifest, Argument, ArgumentKind, Artifact, ArtifactIdentity,
    CodeDeclaration, CommandPlacement, ContextEvent, Contribution, ContributionPoint, Descriptor,
    EditCapability, Edited, Input, KeyMap, MAX_ACTIONS, MAX_ARGUMENTS, MAX_ORIGINS, MAX_PROGRAMS,
    MAX_SERVICES, MAX_SIGNATURES, OutputKind, Service, Signature, is_printable, pack,
};
use hiewbie_core::format_view::{MAX_PATCH_BYTES, MAX_PATCHES};
use hiewbie_core::{FileOffset, LiteralReplacement, MAX_EDIT_BYTES, ViewMode};
use hiewbie_plugin::{
    ABI, Access, Analysis, Answer, DocumentInfo, INTEGRATED_ABI, MAX_DERIVED_BYTES, MAX_FINDINGS,
    MAX_GUEST_READ_BYTES, MAX_INPUT_BYTES, MAX_LABEL_CHARS, MAX_LONG_RUN_TIME, MAX_MESSAGE_CHARS,
    MAX_MODIFIED, MAX_OUTPUT_BYTES, MAX_PROGRESS_CHARS, MAX_REASON_CHARS, MAX_REPLACED_RANGES,
    MAX_REPLACEMENT_BYTES, MAX_STATE_BYTES, MAX_VIEW_ROW_CHARS, MAX_VIEW_ROWS, News, Plugin,
    Rejection, Report, Request, RowEffect, ScreenKeyPress, ViewEvent, ViewKey, ViewSize, Wanted,
};

use super::word;

/// The guests of this target have one page of memory.
const PAGE: usize = 0x1_0000;
/// Where a generated guest keeps what its host calls return.
const RESULTS: i32 = 0xfe00;
const MAX_CALLS: usize = 64;
const CALL_BYTES: usize = 12;
/// Guest instructions of an arbitrary module are bounded in host slices.
const MAX_SLICES: usize = 8;

pub(super) fn check(input: &[u8]) {
    let Some((&choice, data)) = input.split_first() else {
        return;
    };
    match choice % 6 {
        0 => check_manifest(data),
        1 => check_report(data),
        2 => check_calls(data),
        3 => check_module(data),
        5 => check_screen(data),
        _ => check_artifact(data),
    }
}

/// An accepted manifest says the same when it is written again, and the host
/// turns argument texts into bounded values.
fn check_manifest(data: &[u8]) {
    let split = data.iter().position(|&byte| byte == 0);
    let (text, entered) = data.split_at(split.unwrap_or(data.len()));
    let manifest = match Descriptor::parse(&String::from_utf8_lossy(text)) {
        Ok(Descriptor::Analysis(manifest)) => manifest,
        Ok(Descriptor::Keys(map)) => return check_key_map(&map),
        Ok(Descriptor::Operation(_)) | Err(_) => return,
    };
    assert!(manifest.formats.len() <= MAX_SIGNATURES);
    assert!(manifest.uses.len() <= MAX_SERVICES);
    assert!(manifest.arguments.len() <= MAX_ARGUMENTS);
    assert!(manifest.origins.len() <= MAX_ORIGINS);
    assert!(manifest.programs.len() <= MAX_PROGRAMS);
    assert!(manifest.actions.len() <= MAX_ACTIONS);
    for (index, action) in manifest.actions.iter().enumerate() {
        // Not the keys that the editor has over results.
        assert!(![1, 2, 3, 4, 8].contains(&action.key.slot()));
        assert!(action.key.code() > i32::from(u8::MAX));
        assert!(action.label.chars().count() <= 6);
        let mut before = manifest.actions[..index].iter();
        assert!(before.all(|other| other.key.code() != action.key.code()));
        if let Some(asked) = action.asks {
            assert!(manifest.arguments[asked].kind.file_limit().is_none());
        }
    }
    for command in &manifest.programs {
        // Nothing here is a path, a shell or an option.
        let name = command.split(' ').next().unwrap();
        assert!(name.starts_with(|first: char| first.is_ascii_alphanumeric()));
        assert!(!name.contains(['/', '\\', ':', '%', '$']));
        assert!(!name.to_ascii_lowercase().ends_with(".bat"));
        assert!(command.bytes().all(|byte| (b' '..=b'~').contains(&byte)));
    }
    if manifest.asks_during_run() {
        assert!(manifest.uses.is_empty() && manifest.formats.is_empty());
    }
    assert_eq!(
        manifest.provides.is_some(),
        manifest.input == Input::Request
    );
    if manifest.edits.is_some() {
        // Only a module that works alone on given bytes may propose an edit.
        // A format view also stores data, and its fields and the cells of
        // pixels name the bytes that they replace.
        let fields = manifest
            .contributions
            .declares(ContributionPoint::FormatView);
        let cells = manifest.contributions.declares(ContributionPoint::Pixels);
        assert!(manifest.uses.is_empty());
        assert!(manifest.output.is_none() || fields);
        assert!(
            manifest.input != Input::Document
                || manifest.edits == Some(EditCapability::Resize)
                || fields
                || cells
        );
    }
    assert_eq!(
        Descriptor::parse(&manifest_text(&manifest)).unwrap(),
        Descriptor::Analysis(manifest.clone())
    );

    let entered = entered.get(1..).unwrap_or_default();
    if !manifest.origins.is_empty() {
        check_request(&manifest.origins, entered);
    }
    let entered = String::from_utf8_lossy(entered);
    let mut entered = entered.lines();
    let texts: Vec<String> = manifest
        .default_arguments()
        .into_iter()
        .map(|default| entered.next().map_or(default, str::to_owned))
        .collect();
    let mut named = Vec::new();
    let values = manifest.argument_values(&texts, &mut |index, name, limit| {
        assert_eq!(manifest.arguments[index].kind.file_limit(), Some(limit));
        named.push((index, name.to_owned()));
        Ok(vec![0x5a])
    });
    // Only a file argument opens a file, and only the one the user named.
    for (index, name) in named {
        assert_eq!(texts[index], name);
    }
    if let Ok(values) = values {
        assert_eq!(values.len(), texts.len());
        for ((argument, text), value) in manifest.arguments.iter().zip(&texts).zip(values) {
            match argument.kind {
                ArgumentKind::Text => assert_eq!(value, text.as_bytes()),
                ArgumentKind::Number => assert_eq!(value.len(), 8),
                ArgumentKind::Hex => assert!(!value.is_empty() && value.len() * 2 <= text.len()),
                // A file that the manifest calls optional can stay out.
                ArgumentKind::File | ArgumentKind::LargeFile if text.is_empty() => {
                    assert!(argument.optional && value.is_empty());
                }
                ArgumentKind::File | ArgumentKind::LargeFile => assert_eq!(value, [0x5a]),
                ArgumentKind::Choice => {
                    assert!(argument.choices.contains(text));
                    assert_eq!(value, text.as_bytes());
                }
            }
        }
    }
}

/// A key map changes printable ASCII keys only, and types only what the screen
/// can show.
fn check_key_map(map: &KeyMap) {
    let mut lines = format!(
        "hiewbie-extension 4\nkind=key-map\nid={}\nname={}\n",
        map.id, map.name
    );
    for keys in ('!'..='~').collect::<Vec<_>>().chunks(16) {
        let typed: String = keys.iter().map(|&key| map.typed(key)).collect();
        assert!(typed.chars().all(is_printable));
        lines += &format!("map={} {typed}\n", String::from_iter(keys));
    }
    for other in ['\0', ' ', '\u{7f}', '\u{e9}', '\u{451}'] {
        assert_eq!(map.typed(other), other);
    }
    let Ok(Descriptor::Keys(written)) = Descriptor::parse(&lines) else {
        panic!("a written key map does not parse");
    };
    assert!(('!'..='~').all(|key| written.typed(key) == map.typed(key)));
}

/// A module sends any text as a request, and the server sends it on to any
/// address. Every request stays with the servers of the manifest.
fn check_request(origins: &[String], data: &[u8]) {
    let split = data.iter().position(|&byte| byte == 0);
    let (text, locations) = data.split_at(split.unwrap_or(data.len()));
    let text = &text[..text.len().min(PAGE)];
    let locations = String::from_utf8_lossy(locations.get(1..).unwrap_or_default());
    let mut locations = locations.lines();

    // Argument 0 to address 0, send it, and report nothing.
    let mut body = [i32_const(0), i32_const(0), i32_const(PAGE as i32)].concat();
    body.extend([0x10, 0, 0x21, 0]);
    body.extend(i32_const(0));
    body.extend([0x20, 0, 0x10, 1, 0x1a]);
    body.extend(i32_const(0));
    let mut manifest = manifest(Input::Document);
    manifest.arguments = vec![argument(0)];
    manifest.origins = origins.to_vec();
    let imports = [
        Import::Argument,
        Import::Request,
        Import::Response,
        Import::Read,
    ];
    let wasm = module(&imports, 0, &[], &body, 0);
    let mut analysis = guest_with(&load_module(&wasm, &manifest).unwrap(), text, 0);

    let expected = Request::parse(text, origins);
    let mut sent = 0;
    let result = loop {
        if let Some(result) = analysis.step(Duration::ZERO, &mut document_bytes) {
            break result;
        }
        let Some(wanted) = analysis.wanted() else {
            continue;
        };
        let Wanted::Answer(request) = wanted else {
            panic!("the module reads no answer");
        };
        let origin = request.origin();
        assert!(origins.iter().any(|declared| declared == origin));
        assert!(request.url[origin.len()..].starts_with('/'));
        assert!(request.url.bytes().all(|byte| byte.is_ascii_graphic()));
        if sent == 0 {
            assert_eq!(Ok(request), expected.as_ref());
            assert_eq!(request_text(request), text);
        } else {
            assert!(request.body.is_empty());
            let first = expected.as_ref().unwrap();
            let same_server = first.origin() == origin;
            for header in &request.headers {
                assert!(first.headers.contains(header));
                assert!(same_server || header.0 == "accept");
            }
        }
        sent += 1;
        analysis.answer(match locations.next() {
            Some(location) => Answer::Redirect(location.to_owned()),
            None => Answer::Status(200),
        });
    };
    assert!(sent <= 6);
    assert_eq!(sent == 0, expected.is_err());
    match expected {
        Ok(_) => assert!(result.is_ok()),
        Err(expected) => assert_same(&result, &Err(expected)),
    }
}

fn request_text(request: &Request) -> Vec<u8> {
    let mut lines = request.to_string();
    for (name, value) in &request.headers {
        lines.push_str(&format!("\n{name}: {value}"));
    }
    lines.push_str("\n\n");
    [lines.as_bytes(), &request.body].concat()
}

/// Package generated runtime fixtures through the same public boundary as an
/// installed extension. The manifest generator remains an independent oracle.
fn load_module(module: &[u8], manifest: &AnalysisManifest) -> Result<Plugin, Rejection> {
    let source = manifest_text(manifest);
    Descriptor::parse(&source)
        .map_err(|_| Rejection::Manifest("invalid generated declarations"))?;
    let bytes = pack(&source, Some(module)).map_err(|_| Rejection::InvalidModule)?;
    let Descriptor::Analysis(bound) = Artifact::parse(&bytes)
        .map_err(|_| Rejection::InvalidModule)?
        .descriptor
    else {
        return Err(Rejection::Manifest("generated artifact is not a plugin"));
    };
    Plugin::load(&bytes, &bound)
}

/// Arbitrary installed bytes are parsed as one immutable artifact. Repacking
/// keeps the manifest and all non-manifest sections, independent of placement.
fn check_artifact(bytes: &[u8]) {
    let Ok(artifact) = Artifact::parse(bytes) else {
        return;
    };
    assert_eq!(artifact.bytes(), bytes);
    if let Descriptor::Analysis(manifest) = &artifact.descriptor {
        assert_eq!(manifest.identity.sha256, artifact.sha256());
        manifest.verify_artifact(bytes).unwrap();
    }
    let module = artifact.module_bytes();
    let repacked = pack(artifact.manifest(), Some(&module)).unwrap();
    let parsed = Artifact::parse(&repacked).unwrap();
    assert_eq!(parsed.manifest(), artifact.manifest());
    assert_eq!(parsed.module_bytes(), module);
    assert_eq!(parsed.descriptor.id(), artifact.descriptor.id());
}

fn manifest_text(manifest: &AnalysisManifest) -> String {
    let mut lines = vec![
        "hiewbie-extension 4".into(),
        "kind=plugin".into(),
        format!("id={}", manifest.id),
        format!("name={}", manifest.name),
        format!("version={}", manifest.version),
        format!(
            "input={}",
            match manifest.input {
                Input::Block => "block",
                Input::Window => "window",
                Input::Document => "document",
                Input::Request => "request",
            }
        ),
    ];
    let service = |service: &Service| format!("{}:{}", service.name, service.version);
    lines.extend(
        manifest
            .provides
            .iter()
            .map(|provided| format!("provides={}", service(provided))),
    );
    lines.extend(manifest.formats.iter().map(|signature| {
        let Signature { offset, bytes, any } = signature;
        let bytes = bytes.iter().enumerate().map(|(place, byte)| {
            if any >> place & 1 == 1 {
                "??".into()
            } else {
                hex(&[*byte])
            }
        });
        format!("format={:x}:{}", offset.get(), bytes.collect::<String>())
    }));
    let contributions = &manifest.contributions;
    lines.extend(
        contributions
            .points
            .iter()
            .map(|declared| format!("contributes={}@{}", declared.point.name(), declared.version)),
    );
    lines.extend(contributions.decoders.iter().map(|decoder| {
        format!(
            "decoder={}:{}:{}:{}:{}",
            decoder.id, decoder.name, decoder.longest, decoder.alignment, decoder.address_bits
        )
    }));
    lines.extend(contributions.decoders.iter().flat_map(|decoder| {
        let profiles = decoder.profiles.iter();
        profiles.map(|profile| format!("cpu={}:{}:{}", decoder.id, profile.id, profile.name))
    }));
    if let Some(space) = &contributions.address_space {
        lines.push(format!(
            "address-space={}:{}:{}",
            space.id, space.name, space.address_bits
        ));
        lines.extend(space.code.iter().map(|code| match code {
            CodeDeclaration::Decoder(decoder) => format!("code={decoder}"),
            CodeDeclaration::BuiltIn(MapCode { mode, arm_revision }) => match arm_revision {
                Some(revision) => format!("code=hiewbie.{mode}:{revision}"),
                None => format!("code=hiewbie.{mode}"),
            },
        }));
        lines.extend(space.label.iter().map(|label| format!("label={label}")));
    }
    lines.extend(manifest.names.then(|| "reads=names".into()));
    lines.extend(manifest.image.then(|| "reads=image".into()));
    lines.extend(manifest.view.then(|| "reads=view".into()));
    lines.extend(manifest.storage.then(|| "storage=private".into()));
    lines.extend(manifest.output.map(|kind| match kind {
        OutputKind::Text => "output=text".into(),
        OutputKind::Bytes => "output=bytes".into(),
    }));
    lines.extend(manifest.long.then(|| "run=long".into()));
    lines.extend(
        manifest
            .uses
            .iter()
            .map(|used| format!("uses={}", service(used))),
    );
    lines.extend(manifest.arguments.iter().map(|argument| {
        let kind = match argument.kind {
            ArgumentKind::Text => "text",
            ArgumentKind::Hex => "hex",
            ArgumentKind::Number => "number",
            ArgumentKind::File => "file",
            ArgumentKind::LargeFile => "large-file",
            ArgumentKind::Choice => "choice",
        };
        let rest = if argument.kind == ArgumentKind::Choice {
            assert_eq!(argument.default, argument.choices[0]);
            argument.choices.join("|")
        } else if argument.optional {
            assert!(argument.default.is_empty() && argument.kind.file_limit().is_some());
            "optional".into()
        } else {
            argument.default.clone()
        };
        format!("argument={}:{kind}:{}:{rest}", argument.id, argument.label)
    }));
    lines.extend(
        manifest
            .origins
            .iter()
            .map(|origin| format!("http={origin}")),
    );
    lines.extend(manifest.links.iter().map(|origin| format!("link={origin}")));
    lines.extend(
        manifest
            .programs
            .iter()
            .map(|command| format!("program={command}")),
    );
    lines.extend(
        manifest
            .actions
            .iter()
            .map(|action| format!("key={}:{}:{}", action.key, action.label, action.description)),
    );
    lines.extend(manifest.actions.iter().filter_map(|action| {
        let argument = &manifest.arguments[action.asks?];
        Some(format!("asks={}:{}", action.key, argument.id))
    }));
    if let Some(integration) = &manifest.integration {
        lines.extend(integration.commands.iter().map(|command| {
            let arguments = if command.arguments.is_empty() {
                "-".to_owned()
            } else {
                command
                    .arguments
                    .iter()
                    .map(|&index| manifest.arguments[index].id.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            };
            format!(
                "command={}:{arguments}:{}:{}",
                command.id, command.name, command.description
            )
        }));
        lines.extend(integration.commands.iter().map(|command| {
            let placements = command
                .placements
                .iter()
                .map(|placement| match placement {
                    CommandPlacement::Index => "index",
                    CommandPlacement::Main => "main",
                    CommandPlacement::Context => "context",
                })
                .collect::<Vec<_>>()
                .join(",");
            format!("placement={}:{}", command.id, placements)
        }));
        lines.extend(integration.commands.iter().map(|command| {
            let applies = &command.applicability;
            let mut values = Vec::new();
            if applies.document {
                values.push("document");
            }
            if let Some(block) = applies.block {
                values.push(if block { "block" } else { "no-block" });
            }
            values.extend(applies.modes.iter().map(|mode| match mode {
                ViewMode::Text => "text",
                ViewMode::Hex => "hex",
                ViewMode::Code => "code",
            }));
            if applies.format {
                values.push("format");
            }
            if let Some(writable) = applies.writable {
                values.push(if writable { "writable" } else { "read-only" });
            }
            if applies.idle {
                values.push("idle");
            }
            if applies.ready {
                values.push("ready");
            }
            format!("applies={}:{}", command.id, values.join(","))
        }));
        lines.extend(integration.commands.iter().filter_map(|command| {
            command
                .shortcut
                .as_ref()
                .map(|shortcut| format!("shortcut={}:{}", command.id, shortcut))
        }));
        lines.extend(integration.views.iter().map(|view| {
            let kind = view.kind.name();
            format!(
                "view={}:{}:{}:{kind}",
                view.id, integration.commands[view.command].id, view.name
            )
        }));
        lines.extend(integration.views.iter().map(|view| {
            let subscriptions = view
                .subscriptions
                .iter()
                .map(|event| match event {
                    ContextEvent::Cursor => "cursor",
                    ContextEvent::Selection => "selection",
                    ContextEvent::Revision => "revision",
                    ContextEvent::Mode => "mode",
                    ContextEvent::Focus => "focus",
                    ContextEvent::Size => "size",
                })
                .collect::<Vec<_>>()
                .join(",");
            format!("subscribe={}:{}", view.id, subscriptions)
        }));
    }
    lines.extend(
        manifest
            .modified_time
            .then(|| "writes=modified-time".into()),
    );
    lines.extend(manifest.edits.map(|capability| match capability {
        EditCapability::Overwrite => "capability=edit".into(),
        EditCapability::Resize => "capability=resize".into(),
    }));
    lines.extend(manifest.help.iter().map(|text| format!("help={text}")));
    lines.join("\n")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// An accepted report stays inside its limits and its document, reads the same
/// when it is written again, and is the same when the analysis shows it early.
fn check_report(data: &[u8]) {
    let extent = (word(data, 0) & i64::MAX as u64) >> (data.get(8).unwrap_or(&0) & 63);
    let text = data.get(9..).unwrap_or_default();
    let result = parsed(text, extent);
    let mut analysis = guest_with(&EARLY, text, extent);
    let (early, news) = run(&mut analysis);
    let early = early.map(unattended);
    assert_same(&early, &result);
    let Ok(report) = result else {
        assert_eq!(news.report, None);
        return;
    };
    assert_eq!(news.report.as_ref(), Some(&report));
    assert_bounded(&report, extent);
    let written = report_text(&report);
    assert!(written.len() <= text.len());
    assert_eq!(parsed(written.as_bytes(), extent), Ok(report));
}

/// The reply of a format view breaks a rule, or every frontend can draw it:
/// its text takes one cell for each character, and what it names is there.
fn check_screen(data: &[u8]) {
    let (mut analysis, extent) = drawing(data);
    let (first, news) = run(&mut analysis);
    assert_eq!(news, News::default());
    let Ok(report) = first else {
        return;
    };
    let screen = report.screen.as_ref().unwrap();
    let printable = |text: &str, limit: usize| {
        assert!(text.chars().count() <= limit && text.chars().all(is_screen_char));
    };
    assert!(screen.windows.len() <= MAX_SCREEN_WINDOWS);
    for window in &screen.windows {
        let size = 1..=MAX_WINDOW_SIZE;
        assert!(size.contains(&window.columns) && size.contains(&window.rows));
        assert!(window.lines.len() <= MAX_WINDOW_LINES);
        printable(&window.title, MAX_LINE_CHARS);
        printable(&window.bottom, MAX_LINE_CHARS);
        for line in &window.lines {
            printable(&line.text, MAX_LINE_CHARS);
            let segments = line.segments();
            assert!(segments.iter().all(|(text, _)| !text.is_empty()));
            assert_eq!(
                String::from_iter(segments.into_iter().map(|(text, _)| text)),
                line.text
            );
        }
    }
    assert!(
        screen
            .keys
            .is_sorted_by(|left, right| left.slot < right.slot)
    );
    for key in &screen.keys {
        assert!((2..=12).contains(&key.slot));
        printable(&key.label, MAX_KEY_LABEL_CHARS);
        printable(&key.description, MAX_SCREEN_MESSAGE_CHARS);
    }
    for message in [&screen.message, &screen.alert, &screen.notice] {
        printable(
            message.as_deref().unwrap_or_default(),
            MAX_SCREEN_MESSAGE_CHARS,
        );
    }
    if let Some(prompt) = &screen.prompt {
        // A module suggests a name, never the place of a file.
        assert!(prompt.kind == PromptKind::Text || !prompt.value.contains(['/', '\\', ':']));
        assert!(report.edited.is_none());
        printable(&prompt.value, MAX_PROMPT_CHARS);
    }
    match screen.action {
        Some(ScreenAction::Offset(offset, _)) => assert!(offset.get() < extent),
        Some(ScreenAction::Mark(range)) => {
            assert!(range.len > 0);
            assert!(range.offset.get().checked_add(range.len).unwrap() <= extent);
        }
        // A bank belongs to an address map, and this module has none.
        Some(ScreenAction::Bank { .. }) => {}
        Some(ScreenAction::Address(..) | ScreenAction::Close | ScreenAction::Header) => {}
        None => assert!(!screen.windows.is_empty()),
    }
    match &report.edited {
        Some(Edited::Fields(patches)) => {
            assert!((1..=MAX_PATCHES).contains(&patches.len()));
            let mut end = 0;
            for (offset, bytes) in patches {
                assert!(offset.get() >= end && (1..=MAX_PATCH_BYTES).contains(&bytes.len()));
                end = offset.get().checked_add(bytes.len() as u64).unwrap();
                assert!(end <= extent);
            }
        }
        edited => assert_eq!(*edited, None),
    }
    // A key gets the same screen from the same reply.
    assert!(analysis.screen_key(ScreenKeyPress::Redraw));
    assert_eq!(run(&mut analysis).0, Ok(report));
}

/// A format view that answers every call with the text of the input, and the
/// length of its document.
fn drawing(data: &[u8]) -> (Analysis, u64) {
    let extent = (word(data, 0) & i64::MAX as u64) >> (data.get(8).unwrap_or(&0) & 63);
    let text = data.get(9..).unwrap_or_default();
    let mut manifest = manifest(Input::Document);
    manifest.edits = Some(EditCapability::Overwrite);
    manifest.output = Some(OutputKind::Bytes);
    manifest.contributions.points = vec![Contribution {
        point: ContributionPoint::FormatView,
        version: ContributionPoint::FormatView.newest(),
    }];
    // Every call returns the text.
    let reply = i32_const(text.len() as i32);
    let event = Some(&reply[..]);
    let module = module_with_event(
        &[Import::Read, Import::Emit],
        0,
        text,
        &reply,
        0,
        event,
        event,
    );
    let plugin = load_module(&module, &manifest).unwrap();
    let document = DocumentInfo {
        len: extent,
        cursor: 0,
    };
    let mut analysis = plugin.start_document(document).unwrap();
    assert!(analysis.with_screen());
    (analysis, extent)
}

fn assert_bounded(report: &Report, extent: u64) {
    let printable = |text: &str, limit: usize| {
        assert!(text.chars().count() <= limit && !text.chars().any(char::is_control));
    };
    let inside = |offset: u64, len: u64| {
        assert!(len > 0 && offset.checked_add(len).unwrap() <= extent);
    };
    if let Some(message) = &report.message {
        printable(message, MAX_MESSAGE_CHARS);
    }
    assert!(report.unavailable.len() <= KEYS.len());
    for (key, reason) in &report.unavailable {
        assert!(KEYS.contains(&key.to_string().as_str()));
        printable(reason, MAX_REASON_CHARS);
    }
    assert!(report.findings.len() <= MAX_FINDINGS && report.view.len() <= MAX_VIEW_ROWS);
    for finding in &report.findings {
        printable(&finding.label, MAX_LABEL_CHARS);
        inside(finding.offset, finding.len);
    }
    for row in &report.view {
        printable(&row.text, MAX_VIEW_ROW_CHARS);
        if let Some((offset, len)) = row.link {
            inside(offset, len);
        }
        match &row.effect {
            Some(RowEffect::OpenLink(url)) => {
                let path = url.strip_prefix(SERVER).unwrap();
                assert!(path.starts_with('/') && url.bytes().all(|byte| byte.is_ascii_graphic()));
            }
            Some(RowEffect::SetModified(seconds)) => assert!(*seconds <= MAX_MODIFIED),
            None => {}
        }
        if let Some(command) = row.command {
            assert!(row.link.is_some() || !command.needs_range());
            assert!(row.parts.is_empty());
        }
        let mut end = 0;
        for (index, part) in row.parts.iter().enumerate() {
            inside(part.link.0, part.link.1);
            assert!(part.len > 0 && part.start >= end);
            end = part.start + part.len;
            assert!(end <= row.text.chars().count());
            assert_eq!(row.part_at(part.start), Some(index));
            assert_eq!(row.part_at(end - 1), Some(index));
        }
        let mut styles = vec![None; MAX_VIEW_ROW_CHARS];
        for span in &row.styles {
            for style in &mut styles[span.start..span.start + span.len] {
                assert_eq!(*style, None);
                *style = Some(span.style);
            }
        }
        let shown = row.segments().into_iter().flat_map(|(text, style)| {
            assert!(!text.is_empty());
            text.chars().map(move |character| (character, style))
        });
        assert!(shown.eq(row.text.chars().zip(styles)));
    }
}

fn report_text(report: &Report) -> String {
    let mut lines = Vec::new();
    lines.extend(report.message.iter().map(|message| format!("M {message}")));
    lines.extend(
        report
            .unavailable
            .iter()
            .map(|(key, reason)| format!("U {key} {reason}")),
    );
    lines.extend(report.findings.iter().map(|finding| {
        let record = if finding.is_name { 'N' } else { 'F' };
        let color = match finding.color {
            Some(color) => format!("\nK {}", color.name()),
            None => String::new(),
        };
        format!(
            "{record} {} {} {}{color}",
            finding.offset, finding.len, finding.label
        )
    }));
    for row in &report.view {
        let range = row.link.map(|(offset, len)| format!("{offset} {len}"));
        assert!(row.command.is_none() || row.effect.is_none());
        let effect = row.effect.as_ref().map(RowEffect::name);
        let command = effect.or(row.command.map(|command| command.name().into()));
        let mut line = match (range, command) {
            (range, Some(command)) => {
                format!("C {} {command}", range.as_deref().unwrap_or("- -"))
            }
            (None, None) => "V".into(),
            (Some(range), None) => format!("G {range}"),
        };
        if !row.text.is_empty() {
            line.push(' ');
            line.push_str(&row.text);
        }
        lines.push(line);
        lines.extend(
            row.styles
                .iter()
                .map(|span| format!("S {} {} {}", span.start, span.len, span.style.name())),
        );
        lines.extend(row.parts.iter().map(|part| {
            let (offset, len) = part.link;
            format!("L {} {} {offset} {len}", part.start, part.len)
        }));
    }
    lines.join("\n")
}

/// A module that reports its first argument.
static PLAIN: LazyLock<Plugin> = LazyLock::new(|| echo(false));
/// The same module, which also shows the report before it is done.
static EARLY: LazyLock<Plugin> = LazyLock::new(|| echo(true));
/// A service that replies with its request.
static SERVICE: LazyLock<Plugin> = LazyLock::new(|| {
    let mut manifest = manifest(Input::Request);
    manifest.provides = Some(Service {
        name: "echo".into(),
        version: 1,
    });
    load_module(&module(&[], 0, &[], &[0x20, 0], 0), &manifest).unwrap()
});

fn echo(early: bool) -> Plugin {
    // Argument 0 to address 0; its whole length is the result.
    let mut body = [i32_const(0), i32_const(0), i32_const(PAGE as i32)].concat();
    body.extend([0x10, 0, 0x21, 0]);
    let mut manifest = manifest(Input::Document);
    manifest.arguments = vec![argument(0)];
    manifest.long = early;
    manifest.actions = actions();
    let imports = if early {
        body.extend(i32_const(0));
        body.extend([0x20, 0, 0x10, 2]);
        &[
            Import::Argument,
            Import::Read,
            Import::Show,
            Import::Progress,
        ][..]
    } else {
        &[Import::Argument, Import::Read]
    };
    body.extend([0x20, 0]);
    let event = i32_const(0);
    let module = module_with_event(imports, 0, &[], &body, 0, Some(&event), None);
    load_module(&module, &manifest).unwrap()
}

/// The function keys of every view here.
const KEYS: [&str; 3] = ["F5", "F6", "Alt+F9"];

fn actions() -> Vec<Action> {
    KEYS.map(|key| Action {
        key: ActionKey::parse(key).unwrap(),
        label: "Do".into(),
        description: "Do it".into(),
        asks: None,
    })
    .to_vec()
}

/// How the host reads a report of a document of this length.
fn parsed(text: &[u8], extent: u64) -> Result<Report, Rejection> {
    let (result, _) = run(&mut guest_with(&PLAIN, text, extent));
    result.map(unattended)
}

/// The report without the mark that its view takes keys. A view gets it when the
/// analysis is done, and only from a module that handles events.
fn unattended(report: Report) -> Report {
    assert_eq!(report.interactive, !report.view.is_empty());
    Report {
        interactive: false,
        ..report
    }
}

fn guest_with(plugin: &Plugin, text: &[u8], extent: u64) -> Analysis {
    let document = DocumentInfo {
        len: extent,
        cursor: 0,
    };
    plugin
        .start_document(document)
        .unwrap()
        .with_arguments(vec![text.to_vec()])
}

/// Run a guest that has no loop, and keep the latest of what it said.
fn run(analysis: &mut Analysis) -> (Result<Report, Rejection>, News) {
    let mut latest = News::default();
    loop {
        let step = analysis.step(Duration::ZERO, &mut document_bytes);
        let news = analysis.take_news();
        latest.progress = news.progress.or(latest.progress);
        latest.report = news.report.or(latest.report);
        if let Some(result) = step {
            return (result, latest);
        }
    }
}

/// A document of any length: each byte follows from its offset.
fn document_bytes(offset: u64, out: &mut [u8]) -> Result<(), String> {
    assert!(!out.is_empty() && out.len() <= MAX_GUEST_READ_BYTES);
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = document_byte(offset + index as u64);
    }
    Ok(())
}

fn document_byte(offset: u64) -> u8 {
    (offset ^ (offset >> 8)) as u8
}

/// Two runs agree on the report, or on the kind of failure.
fn assert_same(left: &Result<Report, Rejection>, right: &Result<Report, Rejection>) {
    match (left, right) {
        (Err(left), Err(right)) => assert_eq!(
            discriminant(left),
            discriminant(right),
            "{left:?} and {right:?}"
        ),
        _ => assert_eq!(left, right),
    }
}

/// The host functions. [`Import::ALL`] has the same order, without those that
/// need a server or a program.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Import {
    DocumentLen,
    Cursor,
    Read,
    Emit,
    Call,
    Reply,
    Load,
    Store,
    Argument,
    ReadArgument,
    Names,
    Image,
    ViewColumns,
    ViewRows,
    ViewColumn,
    Progress,
    Show,
    Replace,
    Request,
    Execute,
    Response,
}

const I32: u8 = 0x7f;
const I64: u8 = 0x7e;

impl Import {
    const ALL: [Self; 18] = [
        Self::DocumentLen,
        Self::Cursor,
        Self::Read,
        Self::Emit,
        Self::Call,
        Self::Reply,
        Self::Load,
        Self::Store,
        Self::Argument,
        Self::ReadArgument,
        Self::Names,
        Self::Image,
        Self::ViewColumns,
        Self::ViewRows,
        Self::ViewColumn,
        Self::Progress,
        Self::Show,
        Self::Replace,
    ];

    /// Name, parameters and result.
    fn signature(self) -> (&'static str, &'static [u8], Option<u8>) {
        match self {
            Self::DocumentLen => ("document_len", &[], Some(I64)),
            Self::Cursor => ("cursor", &[], Some(I64)),
            Self::Read => ("read", &[I64, I32, I32], Some(I32)),
            Self::Emit => ("emit", &[I32, I32], None),
            Self::Call => ("call", &[I32, I32, I32], Some(I32)),
            Self::Reply => ("reply", &[I32, I32], Some(I32)),
            Self::Load => ("load", &[I32, I32], Some(I32)),
            Self::Store => ("store", &[I32, I32], None),
            Self::Argument => ("argument", &[I32, I32, I32], Some(I32)),
            Self::ReadArgument => ("read_argument", &[I32, I64, I32, I32], Some(I32)),
            Self::Names => ("names", &[I32, I32, I32], Some(I32)),
            Self::Image => ("image", &[I32, I32, I32], Some(I32)),
            Self::ViewColumns => ("view_columns", &[], Some(I32)),
            Self::ViewRows => ("view_rows", &[], Some(I32)),
            Self::ViewColumn => ("view_column", &[], Some(I32)),
            Self::Progress => ("progress", &[I32, I32], None),
            Self::Show => ("show", &[I32, I32], None),
            Self::Replace => ("replace", &[I64, I64, I32, I32], None),
            Self::Request => ("request", &[I32, I32], Some(I32)),
            Self::Execute => ("execute", &[I32, I32, I32], Some(I32)),
            Self::Response => ("response", &[I32, I32], Some(I32)),
        }
    }
}

fn module(
    imports: &[Import],
    input_at: i32,
    data: &[u8],
    analyze: &[u8],
    output_at: i32,
) -> Vec<u8> {
    module_with_event(imports, input_at, data, analyze, output_at, None, None)
}

/// Encode a module with one page of memory. The type of each import precedes
/// the types of the exports. A module with a `screen` has plugin ABI 2.
fn module_with_event(
    imports: &[Import],
    input_at: i32,
    data: &[u8],
    analyze: &[u8],
    output_at: i32,
    event: Option<&[u8]>,
    screen: Option<&[u8]>,
) -> Vec<u8> {
    let exported = 4 + (event.iter().len() + screen.iter().len()) as u8;
    let base = imports.len() as u8;
    let abi = if screen.is_some() {
        INTEGRATED_ABI
    } else {
        ABI
    };
    let mut types = vec![base + 4];
    let mut imported = vec![base];
    for (index, import) in imports.iter().enumerate() {
        let (field, params, result) = import.signature();
        types.extend([0x60, params.len() as u8]);
        types.extend(params);
        types.push(u8::from(result.is_some()));
        types.extend(result);
        name("hiewbie", &mut imported);
        name(field, &mut imported);
        imported.extend([0, index as u8]);
    }
    types.extend([0x60, 0, 1, I32, 0x60, 1, I32, 1, I32]);
    types.extend([0x60, 2, I32, I32, 1, I32]);
    types.extend([0x60, 1, I64, 1, I32]);

    let mut exports = vec![1 + exported];
    name("memory", &mut exports);
    exports.extend([2, 0]);
    let mut code = vec![exported];
    for (index, (export, body)) in [
        ("hiewbie_abi", i32_const(abi)),
        ("hiewbie_input", i32_const(input_at)),
        ("hiewbie_analyze", analyze.to_vec()),
        ("hiewbie_output", i32_const(output_at)),
    ]
    .into_iter()
    .chain(event.map(|event| ("hiewbie_event", event.to_vec())))
    .chain(screen.map(|screen| ("hiewbie_screen", screen.to_vec())))
    .enumerate()
    {
        name(export, &mut exports);
        exports.extend([0, base + index as u8]);
        uleb(body.len() + 2, &mut code);
        code.push(0);
        code.extend(body);
        code.push(0x0b);
    }
    let mut segment = vec![1, 0];
    segment.extend(i32_const(0));
    segment.push(0x0b);
    uleb(data.len(), &mut segment);
    segment.extend(data);

    let mut functions = vec![exported, base, base + 1, base + 1, base];
    functions.extend(event.map(|_| base + 2));
    functions.extend(screen.map(|_| base + 3));

    let mut module = b"\0asm\x01\0\0\0".to_vec();
    for (id, body) in [
        (1, types),
        (2, imported),
        (3, functions),
        (5, vec![1, 1, 1, 1]),
        (7, exports),
        (10, code),
        (11, segment),
    ] {
        module.push(id);
        uleb(body.len(), &mut module);
        module.extend(body);
    }
    module
}

fn uleb(mut value: usize, out: &mut Vec<u8>) {
    while value > 0x7f {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn sleb(mut value: i64, out: &mut Vec<u8>) {
    while !(-64..64).contains(&value) {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8 & 0x7f);
}

fn name(text: &str, out: &mut Vec<u8>) {
    uleb(text.len(), out);
    out.extend_from_slice(text.as_bytes());
}

fn i32_const(value: i32) -> Vec<u8> {
    let mut out = vec![0x41];
    sleb(value.into(), &mut out);
    out
}

fn i64_const(value: i64) -> Vec<u8> {
    let mut out = vec![0x42];
    sleb(value, &mut out);
    out
}

fn manifest(input: Input) -> AnalysisManifest {
    AnalysisManifest {
        id: "fuzz".into(),
        name: "Fuzz".into(),
        version: "1".into(),
        identity: ArtifactIdentity::default(),
        input,
        formats: Vec::new(),
        names: false,
        image: false,
        view: false,
        edits: None,
        storage: false,
        output: None,
        long: false,
        provides: None,
        uses: Vec::new(),
        arguments: Vec::new(),
        origins: Vec::new(),
        programs: Vec::new(),
        links: if input == Input::Request {
            Vec::new()
        } else {
            vec![SERVER.into()]
        },
        modified_time: input != Input::Request,
        actions: Vec::new(),
        integration: None,
        help: Vec::new(),
        contributions: Default::default(),
    }
}

fn argument(index: usize) -> Argument {
    Argument {
        id: format!("value{index}"),
        kind: ArgumentKind::Text,
        label: "Value".into(),
        default: String::new(),
        optional: false,
        choices: Vec::new(),
    }
}

/// Run host calls with the arguments of the input, and compare guest memory,
/// what the calls return, and what the host keeps with the model.
fn check_calls(data: &[u8]) {
    let byte = |index: usize| data.get(index).copied().unwrap_or(0);
    let header = data.get(..24).unwrap_or(data);
    let body = data.get(24..).unwrap_or_default();
    let (calls, contents) = body.split_at(body.len() / 2 / CALL_BYTES * CALL_BYTES);

    let mut manifest = manifest(match byte(0) % 3 {
        0 => Input::Document,
        _ => Input::Block,
    });
    let document = manifest.input == Input::Document;
    manifest.names = true;
    manifest.image = true;
    manifest.view = true;
    manifest.storage = true;
    manifest.long = true;
    manifest.arguments = vec![argument(0), argument(1)];
    manifest.arguments[1].kind = ArgumentKind::LargeFile;
    let imports: &[Import] = if document {
        manifest.output = Some(match byte(0) & 4 {
            0 => OutputKind::Bytes,
            _ => OutputKind::Text,
        });
        manifest.uses = SERVICE.provides().cloned().into_iter().collect();
        &Import::ALL[..17]
    } else if byte(0) % 3 == 1 {
        manifest.edits = Some(EditCapability::Resize);
        &Import::ALL[6..]
    } else {
        manifest.edits = Some(EditCapability::Overwrite);
        &Import::ALL[6..17]
    };

    // Sizes near the interesting ones are more useful than evenly spread ones.
    let place = |value: u32| -> i32 {
        match value >> 28 {
            0..9 => (value & 0x7ff) as i32,
            9..12 => (value & 0xffff) as i32,
            12 | 13 => 0xff00 + (value & 0x1ff) as i32,
            14 => [0, -1, i32::MIN, i32::MAX][value as usize & 3],
            _ => value as i32,
        }
    };
    let part = |index: usize| word(header, index) as u32;
    let input_at = place(part(4) & 0xcfff_ffff);
    let output_at = place(part(8) & 0xcfff_ffff);
    let output_len = match byte(1) & 3 {
        0 => place(part(12)),
        _ => 0,
    };

    let names = String::from_utf8_lossy(contents);
    let names: String = names.chars().take(usize::from(byte(2)) * 4).collect();
    let image: String = names.chars().rev().take(300).collect();
    let state = contents[..contents.len().min(usize::from(byte(3)))].to_vec();
    let arguments = vec![contents.to_vec(), b"second".to_vec()];
    let input = contents[..contents.len().clamp(1, 512).min(contents.len())].to_vec();
    let input = if input.is_empty() { vec![0x90] } else { input };
    let extent = if document {
        (word(header, 16) & i64::MAX as u64) >> (byte(1) >> 2)
    } else {
        input.len() as u64
    };
    let info = DocumentInfo {
        len: extent,
        cursor: extent / 2,
    };

    let view = ViewSize {
        columns: 1 + u16::from(byte(2)),
        rows: 1 + u16::from(byte(3)),
    };
    let mut model = Model {
        memory: vec![0; PAGE],
        info,
        view,
        names: names.clone(),
        image: image.clone(),
        arguments: arguments.clone(),
        state: state.clone(),
        ..Model::default()
    };
    model.memory[..contents.len()].copy_from_slice(contents);

    let mut analyze = Vec::new();
    let mut expected = Ok(());
    if !document {
        expected = model.copy_in(input_at, &input);
    }
    let dump = [Value::I32(0), Value::I32(PAGE as i32)];
    let dump = (manifest.output == Some(OutputKind::Bytes)).then_some((Import::Emit, dump));
    let operations = calls
        .as_chunks::<CALL_BYTES>()
        .0
        .iter()
        .take(MAX_CALLS)
        .map(|chunk| {
            let import = imports[usize::from(chunk[0]) % imports.len()];
            let word_at = |at| word(chunk, at) as u32;
            let values = [word_at(1), word_at(4), word_at(8)].map(place);
            let wide = |value: i32, shift: u32| match import {
                // Ranges of the input, in order often enough to be accepted.
                Import::Replace => i64::from(value) % (extent as i64 + 2),
                _ if chunk[3] & 1 == 0 => (extent as i64).wrapping_sub(i64::from(value)),
                _ => i64::from(value) << shift,
            };
            let arguments = match import {
                Import::DocumentLen
                | Import::Cursor
                | Import::ViewColumns
                | Import::ViewRows
                | Import::ViewColumn => Vec::new(),
                Import::Read => vec![
                    Value::I64(wide(values[0], u32::from(chunk[2] & 63))),
                    Value::I32(values[1]),
                    Value::I32(values[2]),
                ],
                Import::Replace => vec![
                    Value::I64(wide(values[0], 0)),
                    Value::I64(i64::from(chunk[3] & 7)),
                    Value::I32(values[1]),
                    Value::I32(values[2]),
                ],
                // The index of a service or an argument; few are valid.
                Import::Call | Import::Argument => vec![
                    Value::I32(i32::from(chunk[1] % 8) - 1).first(import, chunk[2]),
                    Value::I32(values[1]),
                    Value::I32(values[2]),
                ],
                Import::ReadArgument => vec![
                    Value::I32(i32::from(chunk[1] % 8) - 1),
                    // Around the end of either argument as well.
                    Value::I64(match chunk[3] & 1 {
                        0 => i64::from(values[0]) % 12,
                        _ => i64::from(values[0]) % (contents.len() as i64 + 2),
                    }),
                    Value::I32(values[1]),
                    Value::I32(values[2]),
                ],
                Import::Names | Import::Image => values.map(Value::I32).to_vec(),
                _ => values[1..].iter().copied().map(Value::I32).collect(),
            };
            (import, arguments)
        })
        .chain(dump.map(|(import, arguments)| (import, arguments.to_vec())))
        .enumerate();
    for (index, (import, arguments)) in operations {
        let (_, _, result) = import.signature();
        let slot = RESULTS + 8 * (index % MAX_CALLS) as i32;
        if result.is_some() {
            analyze.extend(i32_const(slot));
        }
        for value in &arguments {
            analyze.extend(match *value {
                Value::I32(value) => i32_const(value),
                Value::I64(value) => i64_const(value),
            });
        }
        let function = imports.iter().position(|other| *other == import).unwrap();
        analyze.extend([0x10, function as u8]);
        match result {
            Some(I64) => analyze.extend([0x37, 3, 0]),
            Some(_) => analyze.extend([0x36, 2, 0]),
            None => {}
        }
        if expected.is_ok() {
            expected = model
                .call(import, &arguments)
                .and_then(|returned| match returned {
                    Some(Value::I32(value)) => model.copy_in(slot, &value.to_le_bytes()),
                    Some(Value::I64(value)) => model.copy_in(slot, &value.to_le_bytes()),
                    None => Ok(()),
                });
        }
    }
    analyze.extend(i32_const(output_len));

    let bytes = module(imports, input_at, contents, &analyze, output_at);
    let plugin = load_module(&bytes, &manifest).unwrap();
    check_withheld(&bytes, &manifest, byte(1) >> 2);
    let access = if manifest.edits == Some(EditCapability::Overwrite) {
        Access::Edit
    } else {
        Access::Read
    };
    let mut analysis = if document {
        plugin.start_document(info)
    } else {
        plugin.start(&input, access)
    }
    .unwrap()
    .with_names(names)
    .with_image(image)
    .with_state(state.clone())
    .with_arguments(arguments)
    .with_services(manifest.uses.iter().map(|_| SERVICE.clone()).collect());
    analysis.set_view(view);
    let (result, news) = run(&mut analysis);

    let expected = expected.and_then(|()| {
        let text = model.report_at(output_at, output_len)?;
        let mut report = parsed(&text, extent)?;
        if access == Access::Edit {
            let edited = model.copy_out(input_at, input.len() as i32)?;
            report.edited = (edited != input).then_some(Edited::Input(edited));
        }
        if !model.replaced.is_empty() {
            report.edited = Some(Edited::Ranges(std::mem::take(&mut model.replaced)));
        }
        if manifest.output == Some(OutputKind::Text)
            && std::str::from_utf8(&model.derived).map_or(true, |text| text.contains('\0'))
        {
            return Err(Rejection::Output("text"));
        }
        report.derived = (!model.derived.is_empty()).then(|| std::mem::take(&mut model.derived));
        report.stored = (model.state != state).then(|| std::mem::take(&mut model.state));
        Ok(report)
    });
    assert_same(&result, &expected);
    assert_eq!(news.progress, model.progress);
    assert_eq!(news.report, model.shown);
    if let Ok(report) = &result {
        assert_bounded(report, extent);
    }
}

/// A module whose manifest does not declare what it imports never loads.
fn check_withheld(module: &[u8], manifest: &AnalysisManifest, choice: u8) {
    let mut manifest = manifest.clone();
    match choice % 10 {
        8 => manifest.arguments[1].kind = ArgumentKind::File,
        9 => manifest.view = false,
        0 => manifest.names = false,
        1 => manifest.storage = false,
        2 => manifest.long = false,
        3 => manifest.arguments.clear(),
        7 => manifest.image = false,
        4 if manifest.output.is_some() => manifest.output = None,
        5 if !manifest.uses.is_empty() => manifest.uses.clear(),
        _ if manifest.input == Input::Document => manifest.input = Input::Window,
        _ if manifest.edits == Some(EditCapability::Resize) => manifest.edits = None,
        _ => manifest.input = Input::Document,
    }
    assert!(matches!(
        load_module(module, &manifest),
        Err(Rejection::Manifest(_))
    ));
}

#[derive(Clone, Copy, Debug)]
enum Value {
    I32(i32),
    I64(i64),
}

impl Value {
    /// Most service calls name the service there is.
    fn first(self, import: Import, choice: u8) -> Self {
        match import {
            Import::Call if choice & 7 != 0 => Self::I32(0),
            _ => self,
        }
    }

    fn i32(self) -> i32 {
        match self {
            Self::I32(value) => value,
            Self::I64(_) => unreachable!("the import takes an i32"),
        }
    }

    fn i64(self) -> i64 {
        match self {
            Self::I64(value) => value,
            Self::I32(_) => unreachable!("the import takes an i64"),
        }
    }
}

struct Model {
    memory: Vec<u8>,
    info: DocumentInfo,
    view: ViewSize,
    names: String,
    image: String,
    arguments: Vec<Vec<u8>>,
    state: Vec<u8>,
    reply: Vec<u8>,
    derived: Vec<u8>,
    replaced: Vec<LiteralReplacement>,
    progress: Option<String>,
    shown: Option<Report>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            memory: Vec::new(),
            info: DocumentInfo { len: 0, cursor: 0 },
            view: ViewSize::default(),
            names: String::new(),
            image: String::new(),
            arguments: Vec::new(),
            state: Vec::new(),
            reply: Vec::new(),
            derived: Vec::new(),
            replaced: Vec::new(),
            progress: None,
            shown: None,
        }
    }
}

impl Model {
    fn range(&self, at: i32, len: i32) -> Result<std::ops::Range<usize>, Rejection> {
        let (Ok(at), Ok(len)) = (usize::try_from(at), usize::try_from(len)) else {
            return Err(Rejection::MemoryLimit);
        };
        if at + len > self.memory.len() {
            return Err(Rejection::MemoryLimit);
        }
        Ok(at..at + len)
    }

    fn copy_out(&self, at: i32, len: i32) -> Result<Vec<u8>, Rejection> {
        Ok(self.memory[self.range(at, len)?].to_vec())
    }

    fn copy_in(&mut self, at: i32, bytes: &[u8]) -> Result<(), Rejection> {
        let range = self.range(at, bytes.len() as i32)?;
        self.memory[range].copy_from_slice(bytes);
        Ok(())
    }

    /// Copy what fits into the guest's buffer and return the whole length.
    fn give(&mut self, at: i32, len: i32, bytes: &[u8]) -> Result<Option<Value>, Rejection> {
        let len = usize::try_from(len).map_err(|_| Rejection::MemoryLimit)?;
        self.copy_in(at, &bytes[..len.min(bytes.len())])?;
        Ok(Some(Value::I32(bytes.len() as i32)))
    }

    /// The text of a report, which has a limit of its own.
    fn report_at(&self, at: i32, len: i32) -> Result<Vec<u8>, Rejection> {
        if usize::try_from(len).map_or(true, |len| len > MAX_OUTPUT_BYTES) {
            return Err(Rejection::Output("length"));
        }
        self.copy_out(at, len)
    }

    fn call(&mut self, import: Import, given: &[Value]) -> Result<Option<Value>, Rejection> {
        match import {
            Import::DocumentLen => return Ok(Some(Value::I64(self.info.len as i64))),
            Import::Cursor => return Ok(Some(Value::I64(self.info.cursor as i64))),
            Import::ViewColumns => return Ok(Some(Value::I32(self.view.columns.into()))),
            Import::ViewRows => return Ok(Some(Value::I32(self.view.rows.into()))),
            // Nothing is selected before the first view.
            Import::ViewColumn => return Ok(Some(Value::I32(0))),
            Import::Read => {
                let (offset, to, len) = (given[0].i64(), given[1].i32(), given[2].i32());
                let offset = u64::try_from(offset).map_err(|_| Rejection::MemoryLimit)?;
                if to < 0 || len < 0 {
                    return Err(Rejection::MemoryLimit);
                }
                let end = offset
                    .saturating_add(len as u64)
                    .min(self.info.len)
                    .min(offset.saturating_add(MAX_GUEST_READ_BYTES as u64));
                let bytes: Vec<u8> = (offset..end).map(document_byte).collect();
                if !bytes.is_empty() {
                    self.copy_in(to, &bytes)?;
                }
                return Ok(Some(Value::I32(bytes.len() as i32)));
            }
            Import::Emit => {
                let (from, len) = (given[0].i32(), given[1].i32());
                let left = MAX_DERIVED_BYTES - self.derived.len();
                if from >= 0 && usize::try_from(len).is_ok_and(|len| len > left) {
                    return Err(Rejection::DerivedSize);
                }
                let bytes = self.copy_out(from, len)?;
                self.derived.extend(bytes);
            }
            Import::Call => {
                if given[0].i32() != 0 {
                    return Err(Rejection::Trap);
                }
                let (from, len) = (given[1].i32(), given[2].i32());
                if from >= 0 && usize::try_from(len).is_ok_and(|len| len > MAX_INPUT_BYTES) {
                    return Err(Rejection::InputSize);
                }
                self.reply = self.copy_out(from, len)?;
                return Ok(Some(Value::I32(len)));
            }
            Import::Reply => {
                let bytes = Cow::from(&self.reply).into_owned();
                return self.give(given[0].i32(), given[1].i32(), &bytes);
            }
            Import::Load => {
                let bytes = self.state.clone();
                return self.give(given[0].i32(), given[1].i32(), &bytes);
            }
            Import::Store => {
                let (from, len) = (given[0].i32(), given[1].i32());
                if from >= 0 && usize::try_from(len).is_ok_and(|len| len > MAX_STATE_BYTES) {
                    return Err(Rejection::StateSize);
                }
                self.state = self.copy_out(from, len)?;
            }
            Import::Argument => {
                let bytes = usize::try_from(given[0].i32())
                    .ok()
                    .and_then(|index| self.arguments.get(index))
                    .cloned()
                    .ok_or(Rejection::Trap)?;
                return self.give(given[1].i32(), given[2].i32(), &bytes);
            }
            Import::ReadArgument => {
                let (offset, to, len) = (given[1].i64(), given[2].i32(), given[3].i32());
                let offset = u64::try_from(offset).map_err(|_| Rejection::MemoryLimit)?;
                let value = usize::try_from(given[0].i32())
                    .ok()
                    .and_then(|index| self.arguments.get(index))
                    .ok_or(Rejection::Trap)?;
                if to < 0 || len < 0 {
                    return Err(Rejection::MemoryLimit);
                }
                let bytes: Vec<u8> = value
                    .iter()
                    .skip(offset as usize)
                    .take((len as usize).min(MAX_GUEST_READ_BYTES))
                    .copied()
                    .collect();
                self.copy_in(to, &bytes)?;
                return Ok(Some(Value::I32(bytes.len() as i32)));
            }
            Import::Names | Import::Image => {
                let text = match import {
                    Import::Names => &self.names,
                    _ => &self.image,
                };
                let len = text.len() as i32;
                let from = usize::try_from(given[0].i32()).map_err(|_| Rejection::MemoryLimit)?;
                let rest = text.as_bytes().get(from..).unwrap_or(&[]).to_vec();
                self.give(given[1].i32(), given[2].i32(), &rest)?;
                return Ok(Some(Value::I32(len)));
            }
            Import::Progress => {
                let (from, len) = (given[0].i32(), given[1].i32());
                if from >= 0 && len > 4 * MAX_PROGRESS_CHARS as i32 {
                    return Err(Rejection::Output("progress"));
                }
                let text = String::from_utf8(self.copy_out(from, len)?)
                    .map_err(|_| Rejection::Output("progress"))?;
                // A message has the same rules and a higher limit.
                let message = parsed(format!("M {text}").as_bytes(), 0)
                    .ok()
                    .filter(|_| text.chars().count() <= MAX_PROGRESS_CHARS && !text.is_empty())
                    .and_then(|report| report.message)
                    .filter(|message| *message == text)
                    .ok_or(Rejection::Output("progress"))?;
                self.progress = Some(message);
            }
            Import::Show => {
                let (from, len) = (given[0].i32(), given[1].i32());
                if from < 0 || len < 0 {
                    return Err(Rejection::MemoryLimit);
                }
                let text = self.report_at(from, len)?;
                self.shown = Some(parsed(&text, self.info.len)?);
            }
            Import::Replace => {
                let (offset, removed) = (given[0].i64(), given[1].i64());
                let (from, len) = (given[2].i32(), given[3].i32());
                if from < 0 || len < 0 {
                    return Err(Rejection::MemoryLimit);
                }
                let end = i128::from(offset) + i128::from(removed);
                let apart = self.replaced.last().is_none_or(|last| {
                    let start = last.offset.get() as i64;
                    offset != start && offset >= start + last.removed as i64
                });
                if offset < 0 || removed < 0 || end > i128::from(self.info.len) || !apart {
                    return Err(Rejection::Output("range"));
                }
                let earlier: usize = self.replaced.iter().map(|range| range.bytes.len()).sum();
                if self.replaced.len() == MAX_REPLACED_RANGES
                    || len as usize > MAX_EDIT_BYTES
                    || earlier + len as usize > MAX_REPLACEMENT_BYTES
                {
                    return Err(Rejection::ReplacementSize);
                }
                self.replaced.push(LiteralReplacement {
                    offset: FileOffset::new(offset as u64),
                    removed: removed as u64,
                    bytes: self.copy_out(from, len)?,
                });
            }
            Import::Request | Import::Execute | Import::Response => {
                unreachable!("not in Import::ALL")
            }
        }
        Ok(None)
    }
}

/// An arbitrary module either fails to load or runs within the host's slices,
/// and what it reports stays inside its limits.
fn check_module(data: &[u8]) {
    let [choice, flags, bytes @ ..] = data else {
        return;
    };
    let flag = |bit: u8| flags & (1 << bit) != 0;
    let mut manifest = manifest(match choice & 3 {
        0 => Input::Block,
        1 => Input::Window,
        2 => Input::Document,
        _ => Input::Request,
    });
    let service = || Service {
        name: "echo".into(),
        version: 1,
    };
    manifest.names = flag(0);
    manifest.image = choice & 16 != 0;
    manifest.view = choice & 64 != 0;
    manifest.origins = (choice & 128 != 0)
        .then(|| SERVER.to_owned())
        .into_iter()
        .collect();
    manifest.storage = flag(1);
    manifest.long = flag(2);
    manifest.output =
        [None, Some(OutputKind::Text), Some(OutputKind::Bytes), None][usize::from(flags >> 3 & 3)];
    manifest.arguments = (0..usize::from(flags >> 5 & 3)).map(argument).collect();
    if let Some(last) = manifest.arguments.last_mut().filter(|_| choice & 32 != 0) {
        last.kind = ArgumentKind::LargeFile;
    }
    manifest.uses = flag(7).then(service).into_iter().collect();
    manifest.edits = [
        None,
        Some(EditCapability::Overwrite),
        Some(EditCapability::Resize),
        None,
    ][usize::from(choice >> 2 & 3)];
    if choice >> 2 & 3 == 3 {
        manifest.programs = vec![COMMAND.into()];
    }
    if manifest.input == Input::Request {
        manifest.provides = Some(service());
    }
    const EVENT: &[u8] = b"hiewbie_event";
    if bytes.windows(EVENT.len()).any(|bytes| bytes == EVENT) {
        manifest.actions = actions();
    }
    let Ok(plugin) = load_module(bytes, &manifest) else {
        return;
    };
    let input = b"MZ\x90\0\x03\0\0\0U\x8b\xec\xcc\xcc\xe8\x01\x02\x03\x04Y\xc3 aGVsbG8gd29ybGQh";
    let info = DocumentInfo {
        len: 0x1_2345,
        cursor: 2,
    };
    let (started, extent) = match manifest.input {
        Input::Document => (plugin.start_document(info), info.len),
        _ => (plugin.start(input, Access::Edit), input.len() as u64),
    };
    if manifest.input == Input::Request {
        assert_eq!(started.err(), Some(Rejection::InputSize));
        return;
    }
    // Preparation never instantiates arbitrary input. Bounds on active data
    // segments and other instance resources are enforced at this first run.
    let analysis = match started {
        Ok(analysis) => analysis,
        Err(Rejection::MemoryLimit | Rejection::Fuel) => return,
        Err(rejection) => panic!("unexpected invocation-start rejection: {rejection}"),
    };
    let mut analysis = analysis
        .with_names("N 1000 - start\n".into())
        .with_image("input 0\nview hex\nsection 0 16 4096 16 .text\n".into())
        .with_state(b"state".to_vec())
        .with_arguments(
            manifest
                .arguments
                .iter()
                .map(|_| b"55 8B".to_vec())
                .collect(),
        )
        .with_services(manifest.uses.iter().map(|_| SERVICE.clone()).collect());
    let first = run_slices(&mut analysis, extent);
    // One key, as long as the view takes any.
    if let Ok(report) = first
        && let event = (ViewEvent {
            row: report.view.len().saturating_sub(1),
            column: usize::from(*choice),
            key: match manifest.actions.first() {
                _ if manifest.view => ViewKey::Resized,
                Some(action) if !manifest.image => ViewKey::Action(action.key),
                _ => ViewKey::Char(' '),
            },
        })
        && report.interactive
    {
        assert!(analysis.event(event));
        if let Ok(report) = run_slices(&mut analysis, extent) {
            assert_eq!(report.edited, None, "a key never proposes an edit");
        }
    }
}

/// The server of a module that may send requests.
const SERVER: &str = "http://localhost:8080";
const COMMAND: &str = "tool --brief {document}";

/// Run a few slices, and end the call with its deadline if it is not done.
/// Every request gets an answer with one part.
fn run_slices(analysis: &mut Analysis, extent: u64) -> Result<Report, Rejection> {
    let last = std::iter::once(MAX_LONG_RUN_TIME);
    let mut parts = 0;
    for elapsed in std::iter::repeat_n(Duration::ZERO, MAX_SLICES).chain(last) {
        let step = analysis.step(elapsed, &mut document_bytes);
        if let Some(report) = analysis.take_news().report {
            assert_bounded(&report, extent);
            assert_eq!(
                (&report.edited, &report.stored, &report.derived),
                (&None, &None, &None)
            );
        }
        if let Some(result) = step {
            if let Ok(report) = &result {
                assert_bounded(report, extent);
                assert!(
                    report
                        .stored
                        .as_ref()
                        .is_none_or(|data| data.len() <= MAX_STATE_BYTES)
                );
            }
            return result;
        }
        match analysis.wanted() {
            None => {}
            Some(Wanted::Answer(request)) => {
                assert_eq!(request.origin(), SERVER);
                analysis.answer(Answer::Status(200));
                parts = 1;
            }
            Some(Wanted::Program(job)) => {
                assert_eq!(job.command, COMMAND);
                assert!(job.input.len() <= MAX_REPLACEMENT_BYTES);
                analysis.answer(Answer::Exited(1, Some("tool ended with 1".into())));
                parts = 1;
            }
            Some(Wanted::Body) => {
                let part = if parts == 0 { &b""[..] } else { b"{\"a\": 1}" };
                analysis.answer(Answer::Body(part.to_vec()));
                parts = 0;
            }
        }
    }
    panic!("the deadline did not end the run");
}

const SERVERS: &str = "hiewbie-extension 4\nkind=plugin\nid=ask\nname=Ask\nversion=1\n\
     input=document\nhttp=https://one.example\nhttp=http://localhost:8080\n\
     link=https://one.example:8443\nprogram=file --brief {document}\n\
     key=F5:Again:Ask again\nwrites=modified-time\n";

/// Examples of every kind of input. The modules and manifests are the ones in
/// `examples/plugins`, as far as they fit into an input.
pub(super) fn seeds() -> Vec<(String, Vec<u8>)> {
    macro_rules! example {
        ($name:literal, $choice:literal, $flags:literal) => {
            (
                $name,
                &include_bytes!(concat!(
                    "../../../examples/plugins/",
                    $name,
                    "/",
                    $name,
                    ".manifest"
                ))[..],
                &include_bytes!(concat!(
                    "../../../examples/plugins/",
                    $name,
                    "/",
                    $name,
                    ".hxe"
                ))[..],
                [3, $choice, $flags],
            )
        };
    }
    let mut seeds = Vec::new();
    for (name, manifest, artifact, header) in [
        example!("banked-map", 2, 0),
        example!("base64-decoder", 3, 0),
        example!("base64-text", 1, 0x80),
        example!("block-sum", 0, 0x20),
        example!("byte-map", 66, 0),
        example!("command-menu", 1, 0),
        example!("copy-as-c", 0, 0x08),
        example!("dwords-in-range", 1, 0x40),
        example!("file-diff", 34, 0x24),
        example!("header-fields", 2, 0),
        example!("hex-to-bytes", 0, 0x10),
        example!("int3-runs", 1, 0),
        example!("int3-to-nop", 4, 0),
        example!("mz-header", 1, 0x02),
        example!("names-to-header", 2, 0x09),
        example!("pattern-list", 1, 0x20),
        example!("pe-time", 2, 0),
        example!("same-bytes", 2, 0),
        example!("zip-entries", 2, 0),
    ] {
        seeds.push((
            format!("manifest-{name}"),
            [&[0], manifest, b"\0" as &[u8], b"10\n20\n"].concat(),
        ));
        if artifact.len() < super::MAX_INPUT_BYTES {
            seeds.push((format!("artifact-{name}"), [&[4], artifact].concat()));
        }
        let module = Artifact::parse(artifact).unwrap().module_bytes();
        if module.len() + header.len() <= super::MAX_INPUT_BYTES {
            seeds.push((
                format!("module-{name}"),
                [&header, module.as_slice()].concat(),
            ));
        }
    }
    // Three replies of a format view, over a document of 2^63 - 1 bytes.
    for (name, reply) in [
        (
            "windows",
            "W dialog 40 8 Header\nT plain ready\nW table 74 9 Items\nB 1/2\n\
             R 0 selected 00000000 \u{2580}\u{2584}\nS 0 8 heading\nC 9 11 102030 -\n\
             K 3 Edit|Change it\nU 5 Entry|There is none\nM ready\nX stop\n",
        ),
        (
            "prompt",
            "W fields 40 8\nT plain a\nI 7 file 30 Load|Name|data.bin\nN stored\n",
        ),
        (
            "edit",
            "W list 40 8\nT plain a\nE 16 41424344\nQ four bytes\nA offset 16 hex\n",
        ),
    ] {
        let header = [&[5][..], &u64::MAX.to_le_bytes(), &[0]].concat();
        seeds.push((
            format!("screen-{name}"),
            [&header, reply.as_bytes()].concat(),
        ));
    }
    // Send a request, read its answer, and report the answer as a view row.
    let request = format!("V GET {SERVER}/a?b\naccept: text/plain\n\n");
    let mut body = i32_const(2);
    body.extend(i32_const(request.len() as i32 - 2));
    body.extend([0x10, 0, 0x1a]);
    body.extend(i32_const(2));
    body.extend(i32_const(0x100));
    body.extend([0x10, 1]);
    body.extend(i32_const(2));
    body.push(0x6a);
    let imports = [Import::Request, Import::Response, Import::Read];
    let sender = module(&imports, 0x200, request.as_bytes(), &body, 0);
    seeds.push((
        "module-request".into(),
        [&[3, 0x82, 0][..], &sender].concat(),
    ));
    // Run a program with this text as its input, and show what it prints.
    let mut body = [i32_const(0), i32_const(2), i32_const(16)].concat();
    body.extend([0x10, 0, 0x1a]);
    body.extend([i32_const(2), i32_const(0x100)].concat());
    body.extend([0x10, 1]);
    body.extend(i32_const(2));
    body.push(0x6a);
    let imports = [Import::Execute, Import::Response, Import::Read];
    let runner = module(&imports, 0x200, b"V input for tool ", &body, 0);
    seeds.push((
        "module-program".into(),
        [&[3, 0x0e, 0][..], &runner].concat(),
    ));
    for (name, rest) in [
        (
            "get",
            "GET http://localhost:8080/a/b?c\naccept: text/plain\nx-key: 1\n\n\0d\n/e\nhttps://one.example/f\n//two.example/g",
        ),
        (
            "post",
            "POST https://one.example/\ncontent-type: text/plain\n\nbody\n\0/again",
        ),
        ("outside", "GET https://one.example.evil/\n\n"),
    ] {
        seeds.push((
            format!("manifest-request-{name}"),
            [&[0], SERVERS.as_bytes(), b"\0", rest.as_bytes()].concat(),
        ));
    }
    let every_line = "hiewbie-extension 4\nkind=plugin\nid=all\nname=All lines\nversion=1.2\n\
         input=document\nreads=names\nreads=image\nreads=view\nstorage=private\noutput=text\nrun=long\n\
         argument=key:hex:Key:55 8B\nargument=from:number:From:10t\nargument=list:file:List:\n\
         argument=other:large-file:Other:\nhttp=https://one.example\nhttp=http://[::1]:8080\n\
         program=file --brief {document}\nprogram=python3.12 -\n\
         key=F5:Again:Ask: again\nkey=Ctrl+F9:Undo:Undo the last step\nasks=F5:key\n";
    seeds.push((
        "manifest-every-line".into(),
        [
            &[0],
            every_line.as_bytes(),
            b"\0aa bb\n0x20\nlist.txt\nbig.bin",
        ]
        .concat(),
    ));
    let open_bytes = "hiewbie-extension 4\nkind=plugin\nid=image\nname=Image\nversion=1.0\n\
         input=document\nformat=0:E9????????????40\nformat=1000:??4d\ncontributes=address-map@2\n\
         address-space=memory:Memory:32\nlabel=IMG\n";
    seeds.push((
        "manifest-open-bytes".into(),
        [&[0], open_bytes.as_bytes()].concat(),
    ));

    macro_rules! key_map {
        ($name:literal) => {
            (
                concat!("manifest-", $name),
                &include_bytes!(concat!("../../../examples/key-maps/", $name, ".manifest"))[..],
            )
        };
    }
    for (name, manifest) in [
        key_map!("box-drawing"),
        key_map!("russian-keys"),
        key_map!("ukrainian-keys"),
    ] {
        seeds.push((name.into(), [&[0], manifest].concat()));
        let bytes = pack(std::str::from_utf8(manifest).unwrap(), None).unwrap();
        seeds.push((
            format!("artifact-{name}"),
            [&[4], bytes.as_slice()].concat(),
        ));
    }
    for (name, bytes) in [
        ("artifact-empty-core", &b"\0asm\x01\0\0\0"[..]),
        ("artifact-component", &b"\0asm\x0d\0\x01\0"[..]),
        (
            "artifact-legacy-text",
            &b"hiewbie-extension 2\nid=old\n"[..],
        ),
        ("artifact-truncated-section", &b"\0asm\x01\0\0\0\0\xff"[..]),
    ] {
        seeds.push((name.into(), [&[4], bytes].concat()));
    }

    let report = |text: &str| [&[1], &0x1000_u64.to_le_bytes()[..], &[0], text.as_bytes()].concat();
    seeds.push((
        "report-every-record".into(),
        report(
            "M Two parts\nF 0 16 header\nF 4095 1 last \u{3b2}\nK cyan\nN 7 1 _start\nV Name   Size\nS 0 4 heading\n\
             S 7 4 heading\nV\nG 16 32  text   \nS 1 2 good\nS 3 90 dim\nL 0 2 16 1\nL 3 1 17 31\n\
             C 48 4 view.set-mode=code start\nC 0 8 block.select-file-range\n\
             C - - tools.calculator Count\nC - - search.open\nC 1 2 bookmark.recall Back\n\
             C - - link.open=http://localhost:8080/a?b=%20 See it\n\
             C 0 4 file.set-modified=253402300799 Last second\n\
             U Alt+F9 Nothing to undo\n",
        ),
    ));
    seeds.push(("report-outside".into(), report("F 4096 1 beyond\n")));
    seeds.push((
        "report-huge-range".into(),
        report("G 18446744073709551615 18446744073709551615 x\n"),
    ));
    seeds.push(("report-control".into(), report("V a\u{1b}[2Jb\u{202e}c\n")));

    for (name, first, calls) in [
        (
            "document",
            0,
            &[2, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 0, 1, 3][..],
        ),
        ("text-output", 4, &[3, 3, 15, 11]),
        ("resize", 1, &[11, 11, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]),
        ("overwrite", 2, &[2, 3, 4, 0, 1, 5, 6, 7, 8, 9]),
        ("outside", 0, &[2, 6, 4]),
    ] {
        let mut bytes = vec![0; 25];
        bytes[..5].copy_from_slice(&[2, first, 0, 9, 5]);
        // The input goes to 0x600, and a window has 0x80 bytes.
        bytes[5..9].copy_from_slice(&0x600_u32.to_le_bytes());
        bytes[17..25].copy_from_slice(&0x1_2345_u64.to_le_bytes());
        for (index, &call) in calls.iter().enumerate() {
            let index = index as u8;
            let at = match name {
                // A pointer one byte before the end of the memory.
                "outside" => 0xc000_00ff_u32,
                _ => u32::from(index) * 0x40,
            };
            bytes.extend([call, 1 + index * 2, 1, 0]);
            bytes.extend(at.to_le_bytes());
            bytes.extend(10_u32.to_le_bytes());
        }
        // The calls are half of what follows; the rest is guest memory.
        let mut memory = "V row text\n\u{3b2} abc\n".repeat(64).into_bytes();
        memory.resize(calls.len() * CALL_BYTES + CALL_BYTES - 1, b'x');
        bytes.extend(memory);
        seeds.push((format!("calls-{name}"), bytes));
    }
    seeds
}

#[cfg(test)]
mod tests {
    use super::{CALL_BYTES, Descriptor, Import, check, drawing, run, seeds};

    /// Text for reports and progress, in lines of 32 bytes.
    const LINES: &[u8; 64] =
        b"V a row of the view \xce\xb2 and more\nG 3 4 bytes three to six or so\n\n";

    #[test]
    fn the_screen_seeds_draw_a_screen() {
        let seeds = seeds().into_iter();
        let drawn = seeds.filter(|(name, _)| name.starts_with("screen-"));
        let mut count = 0;
        for (name, bytes) in drawn {
            let (mut analysis, _) = drawing(&bytes[1..]);
            let (report, _) = run(&mut analysis);
            assert!(report.is_ok(), "{name}: {report:?}");
            count += 1;
        }
        assert_eq!(count, 3);
    }

    #[test]
    fn the_written_manifests_parse() {
        let seeds = seeds();
        let written = seeds.iter().filter(|(name, seed)| {
            seed.first() == Some(&0)
                && (name.starts_with("manifest-request")
                    || name == "manifest-every-line"
                    || name == "manifest-open-bytes"
                    || name.ends_with("-keys"))
        });
        let mut count = 0;
        for (name, seed) in written {
            let text = seed[1..].split(|&byte| byte == 0).next().unwrap();
            let text = std::str::from_utf8(text).unwrap();
            let parsed = Descriptor::parse(text);
            assert!(parsed.is_ok(), "{name}: {:?}", parsed.err());
            count += 1;
        }
        assert_eq!(count, 7);
    }

    #[test]
    fn installed_artifact_seeds_replay_the_envelope_invariants() {
        let artifacts: Vec<_> = seeds()
            .into_iter()
            .filter(|(_, seed)| seed.first() == Some(&4))
            .collect();
        assert!(artifacts.len() > 4);
        for (_, seed) in artifacts {
            check(&seed);
        }
    }

    /// Host calls from a fixed sequence of numbers. Most are well formed, so
    /// that long sequences reach their end.
    #[test]
    fn generated_host_calls_agree_with_the_byte_model() {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state >> 16
        };
        for round in 0..2_000 {
            let variant = (round % 3) as u8;
            let imports = match variant {
                0 => &Import::ALL[..17],
                1 => &Import::ALL[6..],
                _ => &Import::ALL[6..17],
            };
            let count = 1 + next() as usize % 24;
            let mut input = vec![2];
            for _ in 0..3 {
                input.extend(next().to_le_bytes());
            }
            input[1] = variant + 12 * (next() % 2) as u8;
            input[2] |= 3;
            input[8] &= 0x0f;
            let mut offset = 0_u8;
            for _ in 0..count {
                let mut call = [next().to_le_bytes(), next().to_le_bytes()].concat();
                let choice = next() as usize % imports.len();
                if next() % 64 != 0 {
                    let lines = 32 * (next() % 4) as u32;
                    let (place, len) = match imports[choice] {
                        Import::Progress => (lines, 2 + next() as u32 % 24),
                        Import::Show => (lines, 64),
                        _ => (next() as u32 & 0x7ff, next() as u32 & 0x3ff),
                    };
                    let valid = 1 + (next() % 2) as u8;
                    let first = match imports[choice] {
                        // Often apart from the range before, or right at it.
                        Import::Replace => {
                            offset = offset.saturating_add([0, 4, 9][next() as usize % 3]);
                            [offset, 0]
                        }
                        Import::Names | Import::Image => [next() as u8, 0],
                        _ => [valid; 2],
                    };
                    call[..3].copy_from_slice(&[choice as u8, first[0], first[1]]);
                    call[4..8].copy_from_slice(&place.to_le_bytes());
                    call[8..12].copy_from_slice(&len.to_le_bytes());
                }
                input.extend(&call[..CALL_BYTES]);
            }
            input.extend(
                LINES
                    .iter()
                    .cycle()
                    .take(count * CALL_BYTES + CALL_BYTES - 1),
            );
            let shown = input.clone();
            if std::panic::catch_unwind(|| check(&input)).is_err() {
                panic!("input {shown:?}");
            }
        }
    }
}
