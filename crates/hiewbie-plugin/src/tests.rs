use super::*;

const INPUT: i32 = 32768;

fn uleb(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn sleb(mut value: i64, out: &mut Vec<u8>) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if (value == 0 && byte & 0x40 == 0) || (value == -1 && byte & 0x40 != 0) {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn i32_const(value: i32) -> Vec<u8> {
    let mut out = vec![0x41];
    sleb(value.into(), &mut out);
    out
}

fn name(text: &str, out: &mut Vec<u8>) {
    uleb(text.len() as u64, out);
    out.extend_from_slice(text.as_bytes());
}

fn section(id: u8, body: &[u8], out: &mut Vec<u8>) {
    out.push(id);
    uleb(body.len() as u64, out);
    out.extend_from_slice(body);
}

/// A hand-encoded plugin module. Tests change one property at a time.
struct Guest {
    abi: i32,
    input: i32,
    analyze: Vec<u8>,
    analyze_locals: u32,
    analyze_export: &'static str,
    data: Vec<u8>,
    memory: (u32, Option<u32>),
    import: bool,
    start: bool,
    /// The body of `hiewbie_event(row, key)`, when exported.
    event: Option<Vec<u8>>,
}

impl Guest {
    fn returning(len: i32) -> Self {
        Self {
            abi: ABI,
            input: INPUT,
            analyze: i32_const(len),
            analyze_locals: 0,
            analyze_export: "hiewbie_analyze",
            data: Vec::new(),
            memory: (1, Some(2)),
            import: false,
            start: false,
            event: None,
        }
    }

    fn analyze(body: &[u8]) -> Self {
        Self {
            analyze: body.to_vec(),
            ..Self::returning(0)
        }
    }

    fn report(report: &str) -> Self {
        Self {
            data: report.as_bytes().to_vec(),
            ..Self::returning(report.len() as i32)
        }
    }

    /// Report the first 0xCC byte as `F <index> 1 marker`; indexes 0-9 only.
    fn marker() -> Self {
        let mut body = vec![0x02, 0x40, 0x03, 0x40];
        body.extend([0x20, 1, 0x20, 0, 0x4f, 0x0d, 1]);
        body.extend(i32_const(INPUT));
        body.extend([0x20, 1, 0x6a, 0x2d, 0, 0]);
        body.extend(i32_const(0xcc));
        body.extend([0x46, 0x04, 0x40]);
        body.extend(i32_const(2));
        body.extend(i32_const(48));
        body.extend([0x20, 1, 0x6a, 0x3a, 0, 0]);
        body.extend(i32_const(13));
        body.extend([0x0f, 0x0b]);
        body.extend([0x20, 1]);
        body.extend(i32_const(1));
        body.extend([0x6a, 0x21, 1, 0x0c, 0, 0x0b, 0x0b]);
        body.extend(i32_const(0));
        Self {
            analyze_locals: 1,
            data: b"F 0 1 marker\n".to_vec(),
            ..Self::analyze(&body)
        }
    }

    fn spin() -> Self {
        let mut body = vec![0x03, 0x40, 0x0c, 0, 0x0b];
        body.extend(i32_const(0));
        Self::analyze(&body)
    }

    fn encode(&self) -> Vec<u8> {
        let mut module = b"\0asm\x01\0\0\0".to_vec();
        // Types: () -> i32, (i32) -> i32, () -> (), (i32, i32) -> i32.
        let mut types = vec![4, 0x60, 0, 1, 0x7f, 0x60, 1, 0x7f, 1, 0x7f, 0x60, 0, 0];
        types.extend([0x60, 2, 0x7f, 0x7f, 1, 0x7f]);
        section(1, &types, &mut module);
        let base = u8::from(self.import);
        if self.import {
            let mut imports = vec![1];
            name("wasi_snapshot_preview1", &mut imports);
            name("fd_write", &mut imports);
            imports.extend([0, 2]);
            section(2, &imports, &mut module);
        }
        let mut functions = vec![0, 1, 1, 0];
        if self.start {
            functions.push(2);
        }
        let event = base + functions.len() as u8;
        if self.event.is_some() {
            functions.push(3);
        }
        let mut declared = vec![functions.len() as u8];
        declared.extend(functions);
        section(3, &declared, &mut module);
        let mut memory = vec![1];
        match self.memory {
            (minimum, None) => {
                memory.push(0);
                uleb(minimum.into(), &mut memory);
            }
            (minimum, Some(maximum)) => {
                memory.push(1);
                uleb(minimum.into(), &mut memory);
                uleb(maximum.into(), &mut memory);
            }
        }
        section(5, &memory, &mut module);
        let mut exports = vec![5 + u8::from(self.event.is_some())];
        name("memory", &mut exports);
        exports.extend([2, 0]);
        for (index, export) in [
            "hiewbie_abi",
            "hiewbie_input",
            self.analyze_export,
            "hiewbie_output",
        ]
        .into_iter()
        .enumerate()
        {
            name(export, &mut exports);
            exports.extend([0, base + index as u8]);
        }
        if self.event.is_some() {
            name("hiewbie_event", &mut exports);
            exports.extend([0, event]);
        }
        section(7, &exports, &mut module);
        if self.start {
            section(8, &[base + 4], &mut module);
        }
        let mut bodies: Vec<(u32, Vec<u8>)> = vec![
            (0, i32_const(self.abi)),
            (0, i32_const(self.input)),
            (self.analyze_locals, self.analyze.clone()),
            (0, i32_const(0)),
        ];
        if self.start {
            bodies.push((0, Vec::new()));
        }
        if let Some(event) = &self.event {
            bodies.push((0, event.clone()));
        }
        let mut code = vec![bodies.len() as u8];
        for (locals, mut instructions) in bodies {
            let mut body = Vec::new();
            if locals == 0 {
                body.push(0);
            } else {
                body.push(1);
                uleb(locals.into(), &mut body);
                body.push(0x7f);
            }
            body.append(&mut instructions);
            body.push(0x0b);
            uleb(body.len() as u64, &mut code);
            code.extend(body);
        }
        section(10, &code, &mut module);
        if !self.data.is_empty() {
            let mut data = vec![1, 0];
            data.extend(i32_const(0));
            data.push(0x0b);
            uleb(self.data.len() as u64, &mut data);
            data.extend(&self.data);
            section(11, &data, &mut module);
        }
        module
    }

    fn load(&self) -> Result<Plugin, Rejection> {
        Plugin::load(&self.encode())
    }

    fn run(&self, input: &[u8]) -> Result<Report, Rejection> {
        self.load()?
            .analyze(input, Access::Read, &AtomicBool::new(false))
    }
}

#[test]
fn a_guest_computes_findings_from_its_input() {
    let plugin = Guest::marker().load().unwrap();
    let canceled = AtomicBool::new(false);
    let report = plugin
        .analyze(&[0, 0, 0xcc, 1], Access::Read, &canceled)
        .unwrap();
    assert_eq!(
        report.findings,
        [Finding {
            offset: 2,
            len: 1,
            label: "marker".into()
        }]
    );
    assert_eq!(report.message, None);
    // A fresh instance serves each call, so guest memory does not carry over.
    assert_eq!(
        plugin.analyze(&[0, 0, 0], Access::Read, &canceled).unwrap(),
        Report::default()
    );
    assert_eq!(
        plugin
            .analyze(&[0xcc], Access::Read, &canceled)
            .unwrap()
            .findings[0]
            .offset,
        0
    );
}

#[test]
fn reports_carry_a_message_and_findings_in_order() {
    let report = Guest::report("M Two ranges\nF 0 2 first\nF 3 1 second β\n")
        .run(&[0; 4])
        .unwrap();
    assert_eq!(report.message.as_deref(), Some("Two ranges"));
    assert_eq!(
        report
            .findings
            .iter()
            .map(|finding| (finding.offset, finding.len, finding.label.as_str()))
            .collect::<Vec<_>>(),
        [(0, 2, "first"), (3, 1, "second β")]
    );
}

#[test]
fn reports_carry_view_rows_with_optional_ranges() {
    let report = Guest::report(
        "V Header\nV\nG 0 2 \x20 magic   'MZ'  \nV  indented β\nG 3 1 last\nF 0 2 magic\n",
    )
    .run(&[0; 4])
    .unwrap();
    assert_eq!(
        report.view,
        [
            ViewRow {
                text: "Header".into(),
                link: None,
                command: None,
            },
            ViewRow {
                text: String::new(),
                link: None,
                command: None,
            },
            ViewRow {
                text: "  magic   'MZ'".into(),
                link: Some((0, 2)),
                command: None,
            },
            ViewRow {
                text: " indented β".into(),
                link: None,
                command: None,
            },
            ViewRow {
                text: "last".into(),
                link: Some((3, 1)),
                command: None,
            },
        ]
    );
    assert_eq!(report.findings.len(), 1);
    let rows = "V row\n".repeat(MAX_VIEW_ROWS);
    assert_eq!(
        Guest::report(&rows).run(&[0]).unwrap().view.len(),
        MAX_VIEW_ROWS
    );
}

#[test]
fn view_rows_carry_only_listed_commands() {
    let report = Guest::report(
        "C 1 2 block.select-file-range  Mark it\nC 0 4 view.set-mode=code\nC 3 1 analysis.reference-list Who\n",
    )
    .run(&[0; 4])
    .unwrap();
    assert_eq!(
        report
            .view
            .iter()
            .map(|row| (row.text.as_str(), row.link, row.command))
            .collect::<Vec<_>>(),
        [
            (" Mark it", Some((1, 2)), Some(RowCommand::MarkBlock)),
            (
                "",
                Some((0, 4)),
                Some(RowCommand::View(hiewbie_core::ViewMode::Code))
            ),
            ("Who", Some((3, 1)), Some(RowCommand::References)),
        ]
    );
    // Commands that change bytes, write files, or end the session exist in
    // the catalog, but a module cannot name them.
    for name in [
        "",
        "edit.truncate",
        "block.delete",
        "file.save",
        "view.quit",
        "view.set-mode",
        "view.set-mode=HEX",
        "block.select-file-range=1",
    ] {
        assert_eq!(
            Guest::report(&format!("C 0 1 {name} text\n")).run(&[0]),
            Err(Rejection::Output("a view row names an unknown command")),
            "{name}"
        );
    }
    assert_eq!(
        Guest::report("C 0 2 block.select-file-range past the end\n").run(&[0]),
        Err(Rejection::Output(
            "a view row lies outside the analyzed bytes"
        ))
    );
}

#[test]
fn modules_without_the_abi_contract_are_rejected_at_load() {
    let marker = Guest::marker;
    let cases = [
        (
            Guest { abi: 2, ..marker() },
            Rejection::UnsupportedVersion(2),
        ),
        (
            Guest {
                import: true,
                ..marker()
            },
            Rejection::Import {
                module: "wasi_snapshot_preview1".into(),
                name: "fd_write".into(),
            },
        ),
        (
            Guest {
                start: true,
                ..marker()
            },
            Rejection::InvalidModule,
        ),
        (
            Guest {
                analyze_export: "unrelated",
                ..marker()
            },
            Rejection::InvalidExports,
        ),
        (
            Guest {
                memory: (257, None),
                ..marker()
            },
            Rejection::MemoryLimit,
        ),
    ];
    for (index, (guest, expected)) in cases.into_iter().enumerate() {
        assert_eq!(guest.load().err(), Some(expected), "case {index}");
    }
    assert_eq!(
        Plugin::load(b"not wasm").err(),
        Some(Rejection::InvalidModule)
    );
    assert_eq!(
        Plugin::load(&vec![0; MAX_MODULE_BYTES + 1]).err(),
        Some(Rejection::ModuleSize)
    );
}

#[test]
fn guest_failures_and_malformed_reports_are_rejected() {
    let printable = "labels and messages must be printable and within their length limits";
    let length = "the report length is negative or exceeds 16 KiB";
    let outside = "a finding lies outside the analyzed bytes";
    let view = "view rows must be printable and at most 120 characters";
    let mut grow = i32_const(300);
    grow.extend([0x40, 0, 0x1a]);
    grow.extend(i32_const(0));
    let cases = [
        (Guest::analyze(&[0x00]), Rejection::Trap),
        // No declared maximum, so only the store limit refuses growth.
        (
            Guest {
                memory: (1, None),
                ..Guest::analyze(&grow)
            },
            Rejection::MemoryLimit,
        ),
        (
            Guest {
                input: 131_070,
                ..Guest::marker()
            },
            Rejection::MemoryLimit,
        ),
        (Guest::returning(16_385), Rejection::Output(length)),
        (Guest::returning(-1), Rejection::Output(length)),
        (
            Guest::report("F 3 2 past the end\n"),
            Rejection::Output(outside),
        ),
        (Guest::report("F 1 0 empty\n"), Rejection::Output(outside)),
        (
            Guest::report("F 0x1 1 hex\n"),
            Rejection::Output("a finding needs a decimal offset and length"),
        ),
        (
            Guest::report("X unknown\n"),
            Rejection::Output("unknown record"),
        ),
        (
            Guest::report("M one\nM two\n"),
            Rejection::Output("more than one message"),
        ),
        (
            Guest::report("F 0 1 \u{1b}[31m\n"),
            Rejection::Output(printable),
        ),
        (
            Guest::report("F 0 1 \u{202e}reversed\n"),
            Rejection::Output(printable),
        ),
        (
            Guest::report(&format!("F 0 1 {}\n", "x".repeat(MAX_LABEL_CHARS + 1))),
            Rejection::Output(printable),
        ),
        (
            Guest::report(&"F 0 1 a\n".repeat(MAX_FINDINGS + 1)),
            Rejection::Output("more than 256 findings"),
        ),
        (
            Guest::report(&"V\n".repeat(MAX_VIEW_ROWS + 1)),
            Rejection::Output("more than 256 view rows"),
        ),
        (
            Guest::report("G 3 2 past the end\n"),
            Rejection::Output("a view row lies outside the analyzed bytes"),
        ),
        (
            Guest::report("G 0 one\n"),
            Rejection::Output("a view row needs a decimal offset and length"),
        ),
        (
            Guest::report(&format!("V {}\n", "x".repeat(MAX_VIEW_ROW_CHARS + 1))),
            Rejection::Output(view),
        ),
        (Guest::report("V \u{1b}[7m\n"), Rejection::Output(view)),
        (
            Guest::report("V\tTab\n"),
            Rejection::Output("unknown record"),
        ),
        (
            Guest {
                data: vec![0xff, 0xfe],
                ..Guest::returning(2)
            },
            Rejection::Output("the report is not UTF-8"),
        ),
    ];
    for (index, (guest, expected)) in cases.into_iter().enumerate() {
        assert_eq!(guest.run(&[0; 4]).err(), Some(expected), "case {index}");
    }
    let plugin = Guest::marker().load().unwrap();
    let canceled = AtomicBool::new(false);
    assert_eq!(
        plugin.analyze(&[], Access::Read, &canceled).err(),
        Some(Rejection::InputSize)
    );
    assert_eq!(
        plugin
            .analyze(&vec![0; MAX_INPUT_BYTES + 1], Access::Read, &canceled)
            .err(),
        Some(Rejection::InputSize)
    );
}

#[test]
fn the_instruction_budget_stops_a_spinning_guest() {
    let mut plugin = Guest::spin().load().unwrap();
    plugin.fuel = 5 * FUEL_SLICE;
    assert_eq!(
        plugin
            .analyze(&[0], Access::Read, &AtomicBool::new(false))
            .err(),
        Some(Rejection::Fuel)
    );
}

#[test]
fn the_wall_clock_deadline_stops_a_guest_between_fuel_slices() {
    let mut plugin = Guest::spin().load().unwrap();
    plugin.run_time = std::time::Duration::from_millis(20);
    assert_eq!(
        plugin
            .analyze(&[0], Access::Read, &AtomicBool::new(false))
            .err(),
        Some(Rejection::Deadline)
    );
}

#[test]
fn an_analysis_runs_one_slice_per_step_and_ends_once() {
    // A browser worker drives the analysis without threads or a clock of
    // the runtime's own, so each step must return after one slice.
    let plugin = Guest::spin().load().unwrap();
    let mut analysis = plugin.start(&[0], Access::Read).unwrap();
    for _ in 0..3 {
        assert_eq!(analysis.step(Duration::ZERO), None);
    }
    assert_eq!(analysis.step(MAX_RUN_TIME), Some(Err(Rejection::Deadline)));
    assert_eq!(analysis.step(Duration::ZERO), Some(Err(Rejection::Trap)));

    let plugin = Guest::marker().load().unwrap();
    let mut analysis = plugin.start(&[0xcc, 0], Access::Read).unwrap();
    let mut steps = 0;
    let report = loop {
        steps += 1;
        if let Some(result) = analysis.step(Duration::ZERO) {
            break result.unwrap();
        }
    };
    // One step for each of the four guest calls.
    assert_eq!(steps, 4);
    assert_eq!(report.findings[0].offset, 0);
    assert_eq!(analysis.step(Duration::ZERO), Some(Err(Rejection::Trap)));
    assert_eq!(
        plugin.start(&[], Access::Read).err(),
        Some(Rejection::InputSize)
    );
}

#[test]
fn proposals_outside_the_published_feature_list_are_rejected() {
    // return_call 2, from the tail-call proposal.
    let mut tail_call = i32_const(0);
    tail_call.extend([0x12, 2]);
    assert_eq!(
        Guest::analyze(&tail_call).load().err(),
        Some(Rejection::InvalidModule)
    );
}

#[test]
fn cancellation_stops_a_running_guest_between_fuel_slices() {
    let plugin = Guest::spin().load().unwrap();
    let canceled = AtomicBool::new(false);
    let started = std::time::Instant::now();
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(30));
            canceled.store(true, Ordering::Release);
        });
        plugin.analyze(&[0], Access::Read, &canceled)
    });
    assert_eq!(result.err(), Some(Rejection::Canceled));
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

const EXAMPLE: &[u8] = include_bytes!("../../../examples/plugins/int3-runs/int3-runs.wasm");

#[test]
fn the_example_plugin_lists_int3_runs_within_the_report_limits() {
    let plugin = Plugin::load(EXAMPLE).unwrap();
    let canceled = AtomicBool::new(false);
    let mut input = vec![0x90; 0x40];
    input[0x10..0x14].fill(0xcc);
    input[0x20..0x23].fill(0xcc);
    input[0x38..0x40].fill(0xcc);
    let report = plugin.analyze(&input, Access::Read, &canceled).unwrap();
    assert_eq!(
        report
            .findings
            .iter()
            .map(|finding| (finding.offset, finding.len, finding.label.as_str()))
            .collect::<Vec<_>>(),
        [(0x10, 4, "int3 padding"), (0x38, 8, "int3 padding")]
    );
    assert_eq!(
        report.message.as_deref(),
        Some("2 int3 runs of 4 or more bytes")
    );

    let padded = b"\xcc\xcc\xcc\xcc\x90".repeat(300);
    let report = plugin.analyze(&padded, Access::Read, &canceled).unwrap();
    assert_eq!(report.findings.len(), MAX_FINDINGS);
    assert_eq!(
        report.message.as_deref(),
        Some("First 256 int3 runs of 4 or more bytes")
    );
    let full = plugin
        .analyze(&[0xcc; MAX_INPUT_BYTES], Access::Read, &canceled)
        .unwrap();
    assert_eq!(full.findings[0].len, MAX_INPUT_BYTES as u64);
}

impl Guest {
    /// Overwrite input byte 1 with `value`, then report nothing.
    fn patching(value: i32) -> Self {
        let mut body = i32_const(INPUT + 1);
        body.extend(i32_const(value));
        body.extend([0x3a, 0, 0]);
        body.extend(i32_const(0));
        Self::analyze(&body)
    }
}

#[test]
fn only_an_edit_run_reads_the_changed_input_back() {
    let plugin = Guest::patching(0x90).load().unwrap();
    let canceled = AtomicBool::new(false);
    let input = [0xcc, 0xcc, 0xcc];
    let report = plugin.analyze(&input, Access::Edit, &canceled).unwrap();
    assert_eq!(report.edited.as_deref(), Some(&[0xcc, 0x90, 0xcc][..]));
    // The same guest cannot propose anything without edit access.
    let report = plugin.analyze(&input, Access::Read, &canceled).unwrap();
    assert_eq!(report, Report::default());
    // Writing the byte that is already there proposes nothing.
    let report = plugin.analyze(&[0, 0x90], Access::Edit, &canceled).unwrap();
    assert_eq!(report.edited, None);
    // A rejected report never yields edits.
    let mut body = i32_const(INPUT + 1);
    body.extend(i32_const(0x90));
    body.extend([0x3a, 0, 0]);
    body.extend(i32_const(2));
    let reject = Guest {
        analyze: body,
        data: b"X\n".to_vec(),
        ..Guest::patching(0x90)
    };
    assert_eq!(
        reject
            .load()
            .unwrap()
            .analyze(&input, Access::Edit, &canceled),
        Err(Rejection::Output("unknown record"))
    );
}

impl Guest {
    /// Open a view of one row, and write each event's row and key into it.
    fn echo() -> Self {
        const REPORT: &str = "V row ? key ?\n";
        // i32.store8 of an event argument at a report offset.
        let store = |at: usize, argument: u8, add: i32| {
            let mut body = i32_const(at as i32);
            body.extend([0x20, argument]);
            body.extend(i32_const(add));
            body.extend([0x6a, 0x3a, 0, 0]);
            body
        };
        let mut event = store(6, 0, i32::from(b'0'));
        event.extend(store(12, 1, 0));
        event.extend(i32_const(REPORT.len() as i32));
        Self {
            event: Some(event),
            ..Self::report(REPORT)
        }
    }

    fn with_event(body: Vec<u8>) -> Self {
        Self {
            event: Some(body),
            ..Self::echo()
        }
    }
}

fn press(row: usize, character: char) -> ViewEvent {
    ViewEvent {
        row,
        key: ViewKey::from_char(character).unwrap(),
    }
}

#[test]
fn a_view_redraws_after_each_event_in_the_same_instance() {
    let canceled = AtomicBool::new(false);
    let plugin = Guest::echo().load().unwrap();
    let mut analysis = plugin.start(&[0], Access::Read).unwrap();
    let report = analysis.run(&canceled).unwrap();
    assert!(report.interactive);
    assert_eq!(report.view[0].text, "row ? key ?");
    // A finished call has nothing to step, and that does not end the view.
    assert_eq!(analysis.step(Duration::ZERO), Some(Err(Rejection::Trap)));

    for (row, key) in [(0, 'x'), (3, ' '), (2, '~')] {
        assert!(analysis.event(press(row, key)));
        // One event at a time: the guest has not answered this one yet.
        assert!(!analysis.event(press(9, '!')));
        let report = analysis.run(&canceled).unwrap();
        assert_eq!(
            report.view[0].text,
            format!("row {row} key {key}").trim_end()
        );
    }
    for refused in ['\u{1b}', '\t', '\u{7f}', 'é'] {
        assert_eq!(ViewKey::from_char(refused), None);
    }
}

#[test]
fn a_static_view_and_a_report_without_one_take_no_events() {
    let canceled = AtomicBool::new(false);
    let mut analysis = Guest::report("V row\n")
        .load()
        .unwrap()
        .start(&[0], Access::Read)
        .unwrap();
    assert!(!analysis.run(&canceled).unwrap().interactive);
    assert!(!analysis.event(press(0, ' ')));

    let silent = Guest {
        event: Guest::echo().event,
        ..Guest::report("M nothing\n")
    };
    let report = silent.run(&[0]).unwrap();
    assert!(!report.interactive);

    // The export must have the documented type.
    let mistyped = Guest {
        analyze_export: "hiewbie_event",
        ..Guest::returning(0)
    };
    assert_eq!(mistyped.load().err(), Some(Rejection::InvalidExports));
}

#[test]
fn a_failed_or_canceled_event_ends_the_view() {
    let spin = vec![0x03, 0x40, 0x0c, 0, 0x0b, 0x00];
    for (body, rejection) in [
        (vec![0x00], Rejection::Trap),
        (
            i32_const(-1),
            Rejection::Output("the report length is negative or exceeds 16 KiB"),
        ),
        (spin.clone(), Rejection::Fuel),
    ] {
        let mut plugin = Guest::with_event(body).load().unwrap();
        plugin.fuel = 4 * FUEL_SLICE;
        let mut analysis = plugin.start(&[0], Access::Read).unwrap();
        let canceled = AtomicBool::new(false);
        analysis.run(&canceled).unwrap();
        assert!(analysis.event(press(0, ' ')));
        assert_eq!(analysis.run(&canceled), Err(rejection));
        assert!(!analysis.event(press(0, ' ')));
    }

    let plugin = Guest::with_event(spin).load().unwrap();
    let mut analysis = plugin.start(&[0], Access::Read).unwrap();
    let canceled = AtomicBool::new(false);
    analysis.run(&canceled).unwrap();
    assert!(analysis.event(press(0, ' ')));
    assert_eq!(analysis.step(Duration::ZERO), None);
    canceled.store(true, Ordering::Release);
    assert_eq!(analysis.run(&canceled), Err(Rejection::Canceled));
    assert!(!analysis.event(press(0, ' ')));
}

#[test]
fn every_event_has_the_budget_of_an_analysis() {
    // Each event counts 40,000 times, so three of them exceed the total
    // budget below, but one does not.
    let count = {
        let mut body = i32_const(40_000);
        body.extend([0x21, 0, 0x03, 0x40, 0x20, 0]);
        body.extend(i32_const(1));
        body.extend([0x6b, 0x22, 0, 0x0d, 0, 0x0b]);
        body.extend(i32_const(14));
        body
    };
    let mut plugin = Guest::with_event(count).load().unwrap();
    let canceled = AtomicBool::new(false);
    let mut measured = plugin.start(&[0], Access::Read).unwrap();
    measured.run(&canceled).unwrap();
    assert!(measured.event(press(0, ' ')));
    measured.run(&canceled).unwrap();
    plugin.fuel = measured.used * 2;
    let mut analysis = plugin.start(&[0], Access::Read).unwrap();
    analysis.run(&canceled).unwrap();
    for _ in 0..3 {
        assert!(analysis.event(press(0, ' ')));
        analysis.run(&canceled).unwrap();
    }
}

#[test]
fn an_event_cannot_propose_an_edit() {
    // The event overwrites the first input byte and repeats the view.
    let mut body = i32_const(INPUT);
    body.extend(i32_const(0x90));
    body.extend([0x3a, 0, 0]);
    body.extend(i32_const(14));
    let plugin = Guest::with_event(body).load().unwrap();
    let canceled = AtomicBool::new(false);
    let mut analysis = plugin.start(&[0xcc], Access::Edit).unwrap();
    assert_eq!(analysis.run(&canceled).unwrap().edited, None);
    assert!(analysis.event(press(0, ' ')));
    assert_eq!(analysis.run(&canceled).unwrap().edited, None);
}
