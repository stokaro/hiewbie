use super::*;
use hiewbie_core::Command;
use hiewbie_core::extensions::{Action, Argument, ArgumentKind, Descriptor};

mod address_map;
mod assembler;
mod configured;
mod decoder;
mod isa;
mod machine;
mod microcode;
mod opcode_table;
mod pixels;
mod probe;
mod screen;

const INPUT: i32 = 32768;

thread_local! {
    /// The time of [`slow_clock`] and the time between two of its reads.
    static SLOW_CLOCK: std::cell::Cell<(Duration, Duration)> =
        const { std::cell::Cell::new((Duration::ZERO, Duration::ZERO)) };
}

/// Let `time` pass before each fuel slice of the decoder and map calls of this
/// thread, as on a busy computer.
fn set_wait(time: Duration) {
    SLOW_CLOCK.set((Duration::ZERO, time));
}

fn slow_clock() -> Duration {
    let (now, wait) = SLOW_CLOCK.get();
    SLOW_CLOCK.set((now + wait, wait));
    now
}

/// A wait before each slice that keeps a short call within its deadline.
const LONG_WAIT: Duration = Duration::from_secs(1);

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
    abi_body: Option<Vec<u8>>,
    input: i32,
    input_body: Option<Vec<u8>>,
    output_body: Option<Vec<u8>>,
    analyze: Vec<u8>,
    analyze_locals: u32,
    analyze_export: &'static str,
    data: Vec<u8>,
    memory: (u32, Option<u32>),
    /// Minimum sizes of unbounded function tables.
    tables: Vec<u32>,
    /// Module, name and type index of each import.
    imports: Vec<(&'static str, &'static str, u8)>,
    /// What the manifest declares.
    manifest_input: Input,
    manifest_storage: bool,
    manifest_output: Option<OutputKind>,
    manifest_arguments: Vec<Argument>,
    manifest_edits: Option<EditCapability>,
    manifest_names: bool,
    manifest_image: bool,
    manifest_view: bool,
    manifest_keys: &'static [&'static str],
    manifest_long: bool,
    manifest_provides: Option<Service>,
    manifest_uses: Vec<Service>,
    manifest_origins: Vec<String>,
    manifest_programs: Vec<String>,
    manifest_links: Vec<String>,
    manifest_modified_time: bool,
    start: bool,
    /// The body of `hiewbie_event(row, key)`, when exported.
    event: Option<Vec<u8>>,
    /// The body of `hiewbie_update(events)`, when exported.
    update: Option<Vec<u8>>,
    /// The body of `hiewbie_decode(length, address, count, decoder, profile)`,
    /// when exported.
    decode: Option<Vec<u8>>,
    /// `hiewbie_decode` takes `before` and `order` too, as decoder@2 does.
    decode_two: bool,
    /// `hiewbie_decode` takes `state` and `first` too, as the decoder of a
    /// `config=` line does.
    decode_records: bool,
    /// The body of `hiewbie_configure(length, decoder)`, when exported.
    configure: Option<Vec<u8>>,
    /// The body of `hiewbie_profile(decoder, format, machine, subtype,
    /// flags, layout)`, when exported.
    profile: Option<Vec<u8>>,
    /// The body of `hiewbie_map(length)`, when exported.
    map: Option<Vec<u8>>,
    /// The body of `hiewbie_screen(length)`, when exported.
    screen: Option<Vec<u8>>,
    /// The body of `hiewbie_assemble(length, address, decoder, profile,
    /// order, destination)`, when exported.
    assemble: Option<Vec<u8>>,
    manifest_contributions: hiewbie_core::extensions::Contributions,
    manifest_formats: Vec<hiewbie_core::extensions::Signature>,
}

impl Guest {
    fn returning(len: i32) -> Self {
        Self {
            abi: ABI,
            abi_body: None,
            input: INPUT,
            input_body: None,
            output_body: None,
            analyze: i32_const(len),
            analyze_locals: 0,
            analyze_export: "hiewbie_analyze",
            data: Vec::new(),
            memory: (1, Some(2)),
            tables: Vec::new(),
            imports: Vec::new(),
            manifest_input: Input::Window,
            manifest_storage: false,
            manifest_output: None,
            manifest_arguments: Vec::new(),
            manifest_names: false,
            manifest_image: false,
            manifest_view: false,
            manifest_keys: &[],
            manifest_long: false,
            manifest_provides: None,
            manifest_uses: Vec::new(),
            manifest_origins: Vec::new(),
            manifest_programs: Vec::new(),
            manifest_links: Vec::new(),
            manifest_modified_time: false,
            manifest_edits: None,
            start: false,
            event: None,
            update: None,
            decode: None,
            decode_two: false,
            decode_records: false,
            configure: None,
            profile: None,
            map: None,
            screen: None,
            assemble: None,
            manifest_contributions: hiewbie_core::extensions::Contributions::default(),
            manifest_formats: Vec::new(),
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
        // Types: () -> i32, (i32) -> i32, () -> (), (i32, i32) -> i32,
        // () -> i64, (i64, i32, i32) -> i32, (i32, i32) -> (),
        // (i32, i32, i32) -> i32, (i64, i64, i32, i32) -> (),
        // (i32, i64, i32, i32) -> i32, (i32) -> i64,
        // (i32, i64, i32, i32, i32) -> i32, (i64) -> i32,
        // (i32, i64, i32 x 5) -> i32, (i32 x 6) -> i32,
        // (i32, i64, i32, i32, i32, i64) -> i32.
        let mut types = vec![17, 0x60, 0, 1, 0x7f, 0x60, 1, 0x7f, 1, 0x7f, 0x60, 0, 0];
        types.extend([0x60, 2, 0x7f, 0x7f, 1, 0x7f, 0x60, 0, 1, 0x7e]);
        types.extend([0x60, 3, 0x7e, 0x7f, 0x7f, 1, 0x7f]);
        types.extend([0x60, 2, 0x7f, 0x7f, 0]);
        types.extend([0x60, 3, 0x7f, 0x7f, 0x7f, 1, 0x7f]);
        types.extend([0x60, 4, 0x7e, 0x7e, 0x7f, 0x7f, 0]);
        types.extend([0x60, 4, 0x7f, 0x7e, 0x7f, 0x7f, 1, 0x7f]);
        types.extend([0x60, 1, 0x7f, 1, 0x7e]);
        types.extend([0x60, 5, 0x7f, 0x7e, 0x7f, 0x7f, 0x7f, 1, 0x7f]);
        types.extend([0x60, 1, 0x7e, 1, 0x7f]);
        types.extend([0x60, 7, 0x7f, 0x7e, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 1, 0x7f]);
        types.extend([0x60, 6, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 1, 0x7f]);
        types.extend([0x60, 9, 0x7f, 0x7e, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f]);
        types.extend([0x7e, 1, 0x7f]);
        types.extend([0x60, 6, 0x7f, 0x7e, 0x7f, 0x7f, 0x7f, 0x7e, 1, 0x7f]);
        section(1, &types, &mut module);
        let base = self.imports.len() as u8;
        if !self.imports.is_empty() {
            let mut imports = vec![base];
            for (module, field, ty) in &self.imports {
                name(module, &mut imports);
                name(field, &mut imports);
                imports.extend([0, *ty]);
            }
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
        let update = base + functions.len() as u8;
        if self.update.is_some() {
            functions.push(1);
        }
        let decode = base + functions.len() as u8;
        if self.decode.is_some() {
            functions.push(match (self.decode_records, self.decode_two) {
                (true, _) => 15,
                (_, true) => 13,
                _ => 11,
            });
        }
        let map = base + functions.len() as u8;
        if self.map.is_some() {
            functions.push(12);
        }
        let screen = base + functions.len() as u8;
        if self.screen.is_some() {
            functions.push(12);
        }
        let profile = base + functions.len() as u8;
        if self.profile.is_some() {
            functions.push(14);
        }
        let configure = base + functions.len() as u8;
        if self.configure.is_some() {
            functions.push(3);
        }
        let assemble = base + functions.len() as u8;
        if self.assemble.is_some() {
            functions.push(16);
        }
        let mut declared = vec![functions.len() as u8];
        declared.extend(functions);
        section(3, &declared, &mut module);
        if !self.tables.is_empty() {
            let mut tables = Vec::new();
            uleb(self.tables.len() as u64, &mut tables);
            for minimum in &self.tables {
                tables.extend([0x70, 0]);
                uleb((*minimum).into(), &mut tables);
            }
            section(4, &tables, &mut module);
        }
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
        let mut exports = vec![
            5 + u8::from(self.event.is_some())
                + u8::from(self.update.is_some())
                + u8::from(self.decode.is_some())
                + u8::from(self.map.is_some())
                + u8::from(self.screen.is_some())
                + u8::from(self.profile.is_some())
                + u8::from(self.configure.is_some())
                + u8::from(self.assemble.is_some()),
        ];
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
        if self.update.is_some() {
            name("hiewbie_update", &mut exports);
            exports.extend([0, update]);
        }
        if self.decode.is_some() {
            name("hiewbie_decode", &mut exports);
            exports.extend([0, decode]);
        }
        if self.map.is_some() {
            name("hiewbie_map", &mut exports);
            exports.extend([0, map]);
        }
        if self.screen.is_some() {
            name("hiewbie_screen", &mut exports);
            exports.extend([0, screen]);
        }
        if self.profile.is_some() {
            name("hiewbie_profile", &mut exports);
            exports.extend([0, profile]);
        }
        if self.configure.is_some() {
            name("hiewbie_configure", &mut exports);
            exports.extend([0, configure]);
        }
        if self.assemble.is_some() {
            name("hiewbie_assemble", &mut exports);
            exports.extend([0, assemble]);
        }
        section(7, &exports, &mut module);
        if self.start {
            section(8, &[base + 4], &mut module);
        }
        let mut bodies: Vec<(u32, Vec<u8>)> = vec![
            (
                0,
                self.abi_body.clone().unwrap_or_else(|| i32_const(self.abi)),
            ),
            (
                0,
                self.input_body
                    .clone()
                    .unwrap_or_else(|| i32_const(self.input)),
            ),
            (self.analyze_locals, self.analyze.clone()),
            (0, self.output_body.clone().unwrap_or_else(|| i32_const(0))),
        ];
        if self.start {
            bodies.push((0, Vec::new()));
        }
        if let Some(event) = &self.event {
            bodies.push((0, event.clone()));
        }
        if let Some(update) = &self.update {
            bodies.push((0, update.clone()));
        }
        if let Some(decode) = &self.decode {
            bodies.push((0, decode.clone()));
        }
        if let Some(map) = &self.map {
            bodies.push((0, map.clone()));
        }
        if let Some(screen) = &self.screen {
            bodies.push((0, screen.clone()));
        }
        if let Some(profile) = &self.profile {
            bodies.push((0, profile.clone()));
        }
        if let Some(configure) = &self.configure {
            bodies.push((0, configure.clone()));
        }
        if let Some(assemble) = &self.assemble {
            bodies.push((0, assemble.clone()));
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
        let manifest = AnalysisManifest {
            storage: self.manifest_storage,
            output: self.manifest_output,
            arguments: self.manifest_arguments.clone(),
            edits: self.manifest_edits,
            names: self.manifest_names,
            image: self.manifest_image,
            view: self.manifest_view,
            actions: actions(self.manifest_keys),
            long: self.manifest_long,
            provides: self.manifest_provides.clone(),
            uses: self.manifest_uses.clone(),
            origins: self.manifest_origins.clone(),
            programs: self.manifest_programs.clone(),
            links: self.manifest_links.clone(),
            modified_time: self.manifest_modified_time,
            contributions: self.manifest_contributions.clone(),
            formats: self.manifest_formats.clone(),
            ..manifest(self.manifest_input, false)
        };
        Plugin::load_validated(&self.encode(), &manifest)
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
            label: "marker".into(),
            is_name: false,
            color: None,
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
                effect: None,
                styles: Vec::new(),
                parts: Vec::new(),
                field: None,
            },
            ViewRow {
                text: String::new(),
                link: None,
                command: None,
                effect: None,
                styles: Vec::new(),
                parts: Vec::new(),
                field: None,
            },
            ViewRow {
                text: "  magic   'MZ'".into(),
                link: Some((0, 2)),
                command: None,
                effect: None,
                styles: Vec::new(),
                parts: Vec::new(),
                field: None,
            },
            ViewRow {
                text: " indented β".into(),
                link: None,
                command: None,
                effect: None,
                styles: Vec::new(),
                parts: Vec::new(),
                field: None,
            },
            ViewRow {
                text: "last".into(),
                link: Some((3, 1)),
                command: None,
                effect: None,
                styles: Vec::new(),
                parts: Vec::new(),
                field: None,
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
fn a_field_names_the_row_before_it_and_is_found_by_its_bytes() {
    let rows = |report: &str| {
        Guest::report(report)
            .run(&[0; 16])
            .map(|report| report.view)
    };
    let tree = "G 0 16 head\nD head header\nG 0 4   size = 12\nD head.size u4le 12\n\
                G 4 8   name = a b\nD head.name str a b\nG 4 8     text\nD head.name.text str\n\
                V   empty\nD head.empty bytes\nG 12 4 no field\n";
    let view = rows(tree).unwrap();
    let field = view[2].field.as_ref().unwrap();
    assert_eq!(
        (&*field.path, &*field.kind, &*field.value),
        ("head.name", "str", "a b")
    );
    assert_eq!(view[3].field.as_ref().unwrap().value, "");
    assert_eq!(view[5].field, None);
    // The fewest bytes win, then the later row. A row without a field is not one.
    let at = |offset| field_at(&view, offset);
    assert_eq!([0, 3, 4, 11, 12, 15].map(at), [1, 1, 3, 3, 0, 0].map(Some));
    assert_eq!(at(16), None);

    // An edit moves a field to another row, and the selection follows it.
    let longer = rows(&format!("G 0 1 new\nD new u1 0\n{tree}")).unwrap();
    assert_eq!(field_row(&view, 2, &longer, None), 3);
    assert_eq!(field_row(&view, 2, &longer, Some(1)), 2);
    // The field is gone, and the cursor is outside all fields.
    assert_eq!(field_row(&view, 5, &longer, None), 5);
    assert_eq!(field_row(&view, 5, &longer[..2], Some(20)), 1);

    let long = "p".repeat(MAX_FIELD_PATH_CHARS + 1);
    const FORM: &str = "a field needs a path, a type and a printable value";
    for (report, reason) in [
        (
            "D a u1 0\n".to_owned(),
            "a field needs a view row before it",
        ),
        ("V a\nD a u1 0\nD b u1 0\n".into(), "more than one field"),
        ("V a\nD a u1 0\nV b\nD a u1 0\n".into(), "the same path"),
        ("V a\nD a\n".into(), FORM),
        ("V a\nD  u1 0\n".into(), FORM),
        ("V a\nD a u1 \u{1b}[0m\n".into(), FORM),
        (format!("V a\nD {long} u1\n"), FORM),
    ] {
        let error = rows(&report).unwrap_err().to_string();
        assert!(error.contains(reason), "{report}: {error}");
    }
}

#[test]
fn parts_of_a_view_row_have_ranges_of_their_own() {
    let parts = |report: &str| {
        let report = Guest::report(report).run(&[0; 4]);
        report.map(|report| report.view.last().unwrap().clone())
    };
    let row = parts("V first\nG 0 4 ab\u{3b2}cd\nL 0 1 0 1\nL 2 2 1 3\n").unwrap();
    assert_eq!(row.link, Some((0, 4)));
    let part = |start, len, link| LinkedPart { start, len, link };
    assert_eq!(row.parts, [part(0, 1, (0, 1)), part(2, 2, (1, 3))]);
    // A column between two parts belongs to the one before it.
    let at: Vec<_> = (0..6).map(|column| row.part_at(column)).collect();
    assert_eq!(at, [0, 0, 1, 1, 1, 1].map(Some));
    let late = parts("V  ab\nL 2 1 0 4\n").unwrap();
    assert_eq!((late.part_at(0), late.part_at(9)), (Some(0), Some(0)));
    assert_eq!(parts("V ab\n").unwrap().part_at(0), None);

    const FORM: &str = "needs a column, a length, an offset and a length";
    const PLACE: &str = "in order, inside its text and not overlap";
    const ROW: &str = "needs a view row without a command before it";
    for (report, reason) in [
        ("L 0 1 0 1\n", ROW),
        ("C 0 4 view.set-mode=code Code\nL 0 1 0 1\n", ROW),
        ("V ab\nL 0 1 0\n", FORM),
        ("V ab\nL 0 0 0 1\n", FORM),
        ("V ab\nL 0 1 x 1\n", FORM),
        ("V ab\nL 0 1 0 1 more\n", FORM),
        ("V ab\nL 2 1 0 1\n", PLACE),
        ("V ab\nL 1 2 0 1\n", PLACE),
        ("V ab\nL 1 1 0 1\nL 0 1 0 1\n", PLACE),
        ("V abc\nL 0 2 0 1\nL 1 1 0 1\n", PLACE),
        ("V ab\nL 0 1 4 1\n", "outside the analyzed bytes"),
        ("V ab\nL 0 1 0 0\n", "outside the analyzed bytes"),
    ] {
        let error = parts(report).unwrap_err().to_string();
        assert!(error.contains(reason), "{report}: {error}");
    }
}

#[test]
fn a_row_offers_only_what_the_manifest_declares() {
    let run = |links: &[&str], modified_time, report: &'static str| {
        Guest {
            manifest_links: links.iter().map(|link| (*link).into()).collect(),
            manifest_modified_time: modified_time,
            ..Guest::report(report)
        }
        .run(&[0; 4])
    };
    let links = ["https://a.example", "http://localhost:8080"];
    let report = run(
        &links,
        true,
        "C - - link.open=https://a.example/b?c=%20&d=1 See it\n\
         C 1 2 file.set-modified=253402300799 Last second\nS 0 4 dim\n",
    )
    .unwrap();
    let rows: Vec<_> = report
        .view
        .iter()
        .map(|row| (row.text.as_str(), row.link, row.command, row.effect.clone()))
        .collect();
    assert_eq!(
        rows,
        [
            (
                "See it",
                None,
                None,
                Some(RowEffect::OpenLink("https://a.example/b?c=%20&d=1".into()))
            ),
            (
                "Last second",
                Some((1, 2)),
                None,
                Some(RowEffect::SetModified(MAX_MODIFIED))
            ),
        ]
    );
    for effect in rows.into_iter().filter_map(|(.., effect)| effect) {
        let rights = Rights {
            links: links.iter().map(|&link| link.into()).collect(),
            modified_time: true,
            ..Rights::default()
        };
        assert_eq!(RowEffect::parse(&effect.name(), &rights), Ok(Some(effect)));
    }
    for (links, modified_time, report, reason) in [
        (
            &links[..0],
            true,
            "C - - link.open=https://a.example/ a\n",
            "does not name",
        ),
        (
            &links,
            true,
            "C - - link.open=https://b.example/ a\n",
            "does not name",
        ),
        // Another host, or a name before the host.
        (
            &links,
            true,
            "C - - link.open=https://a.example.b/ a\n",
            "does not name",
        ),
        (
            &links,
            true,
            "C - - link.open=https://a.example@b.example/ a\n",
            "does not name",
        ),
        (
            &links,
            true,
            "C - - link.open=file:///etc/passwd a\n",
            "does not name",
        ),
        (
            &links,
            true,
            "C - - link.open=https://a.example/\"b a\n",
            "escape",
        ),
        (&links, true, "C - - link.open= a\n", "does not name"),
        (
            &links,
            false,
            "C - - file.set-modified=1 a\n",
            "writes=modified-time",
        ),
        (
            &links,
            true,
            "C - - file.set-modified=253402300800 a\n",
            "year 10000",
        ),
        (&links, true, "C - - file.set-modified=-1 a\n", "year 10000"),
        (&links, true, "C - - file.set-modified=+1 a\n", "year 10000"),
        (&links, true, "C - - file.set-modified= a\n", "year 10000"),
        (
            &links,
            true,
            "C - - file.set-modified a\n",
            "unknown command",
        ),
        (
            &links,
            true,
            "C - - link.open=https://a.example/ abc\nL 0 1 0 1\n",
            "without a command",
        ),
    ] {
        let error = run(links, modified_time, report).unwrap_err().to_string();
        assert!(error.contains(reason), "{report}: {error}");
    }
}

#[test]
fn member_commands_require_the_document_and_unambiguous_decoded_bytes() {
    let rights = Rights {
        members: true,
        ..Rights::default()
    };
    let bytes = Some(OutputKind::Bytes);
    let mut report = parse_report(b"C 1 3 member.logical=text PTX\n", 4, &rights).unwrap();
    assert!(report.check_members(&rights, bytes).is_err());
    report.derived = Some(vec![1, 2]);
    assert!(report.check_members(&Rights::default(), bytes).is_err());
    assert!(
        report
            .check_members(&rights, Some(OutputKind::Text))
            .is_err()
    );
    report.check_members(&rights, bytes).unwrap();
    report.view.push(report.view[0].clone());
    assert!(report.check_members(&rights, bytes).is_err());
    let slice = parse_report(b"C 0 4 member.slice=hex ELF\n", 4, &rights).unwrap();
    slice.check_members(&rights, None).unwrap();
    assert!(parse_report(b"C - - member.slice=hex ELF\n", 4, &rights).is_err());
    assert!(parse_report(b"C 1 4 member.slice=hex ELF\n", 4, &rights).is_err());
    assert!(parse_report(b"C 0 4 member.slice=/path ELF\n", 4, &rights).is_err());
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
    // Some commands work without a place in the file.
    let report = Guest::report("C - - file.history Files\nC 1 2 block.resize Grow\n")
        .run(&[0; 4])
        .unwrap();
    let rows = report.view.iter();
    let rows: Vec<_> = rows
        .map(|row| (row.link, row.command.map(RowCommand::name)))
        .collect();
    assert_eq!(
        rows,
        [
            (None, Some("file.history")),
            (Some((1, 2)), Some("block.resize"))
        ]
    );
    assert_eq!(
        Guest::report("C - - view.set-mode=hex Hex\n").run(&[0; 4]),
        Err(Rejection::Output(
            "the command of a view row needs an offset and a length"
        ))
    );
    for report in ["G - - text\n", "C - 2 file.history Files\n", "C - -\n"] {
        assert!(Guest::report(report).run(&[0; 4]).is_err(), "{report}");
    }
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
            Guest { abi: 3, ..marker() },
            Rejection::UnsupportedVersion(3),
        ),
        (
            Guest {
                imports: vec![("wasi_snapshot_preview1", "fd_write", 2)],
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
        Plugin::load_validated(b"not wasm", &manifest(Input::Window, false)).err(),
        Some(Rejection::InvalidModule)
    );
    assert_eq!(
        Plugin::load_validated(
            &vec![0; MAX_MODULE_BYTES + 1],
            &manifest(Input::Window, false)
        )
        .err(),
        Some(Rejection::ModuleSize)
    );
}

fn integrated_manifest() -> AnalysisManifest {
    let text = "hiewbie-extension 4\nkind=plugin\n\
                id=abi-two\n\
                name=ABI two fixture\n\
                version=1.0.0\n\
                input=window\n\
                command=open:-:Open map:Open the resident map\n\
                placement=open:index,main\n\
                applies=open:document,idle\n\
                view=map:open:File map:map\n\
                subscribe=map:cursor,revision\n";
    let Descriptor::Analysis(manifest) = Descriptor::parse(text).unwrap() else {
        panic!("expected an analysis manifest");
    };
    *manifest
}

#[test]
fn installed_plugins_bind_the_complete_artifact_and_embedded_declarations() {
    use hiewbie_core::extensions::{Artifact, pack};

    let source =
        "hiewbie-extension 4\nkind=plugin\nid=fixture\nname=Fixture\nversion=1\ninput=window\n";
    let raw = Guest::marker().encode();
    let bytes = pack(source, Some(&raw)).unwrap();
    let artifact = Artifact::parse(&bytes).unwrap();
    let Descriptor::Analysis(bound) = artifact.descriptor else {
        panic!("expected plugin");
    };
    let plugin = Plugin::load(&bytes, &bound).unwrap();
    let mut analysis = plugin.start(&[0xcc, 0x90], Access::Read).unwrap();
    let report = analysis
        .run(&AtomicBool::new(false), &mut no_document)
        .unwrap();
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].offset, 0);
    assert_eq!(report.findings[0].label, "marker");

    // An unannotated module and an unbound source descriptor cannot be loaded.
    assert!(Plugin::load(&raw, &bound).is_err());
    let Descriptor::Analysis(unbound) = Descriptor::parse(source).unwrap() else {
        panic!("expected source declarations");
    };
    assert!(Plugin::load(&bytes, &unbound).is_err());

    let mut changed_declaration = (*bound).clone();
    changed_declaration.edits = Some(EditCapability::Overwrite);
    assert!(Plugin::load(&bytes, &changed_declaration).is_err());
    let changed_metadata =
        pack(&source.replace("name=Fixture", "name=Changed"), Some(&raw)).unwrap();
    assert!(Plugin::load(&changed_metadata, &bound).is_err());
    let changed_code = pack(source, Some(&Guest::returning(0).encode())).unwrap();
    assert!(Plugin::load(&changed_code, &bound).is_err());

    // The container schema remains version 4 while the guest reports its ABI.
    let future = pack(
        source,
        Some(
            &Guest {
                abi: 999,
                ..Guest::returning(0)
            }
            .encode(),
        ),
    )
    .unwrap();
    let Descriptor::Analysis(future_manifest) = Artifact::parse(&future).unwrap().descriptor else {
        panic!("expected plugin");
    };
    let future = Plugin::load(&future, &future_manifest).unwrap();
    assert_eq!(future.abi(), None);
    assert_eq!(
        future
            .analyze(&[0], Access::Read, &AtomicBool::new(false))
            .err(),
        Some(Rejection::UnsupportedVersion(999))
    );
}

#[test]
fn discovery_never_executes_the_abi_function_and_first_run_reports_failure() {
    use hiewbie_core::extensions::{Artifact, Catalog, pack};

    let source = "hiewbie-extension 4\nkind=plugin\nid=trap-abi\nname=Trap ABI\nversion=1\ninput=window\ncommand=run:-:Run:Run fixture\nplacement=run:index\napplies=run:document\n";
    let raw = Guest {
        abi_body: Some(vec![0x00]),
        ..Guest::returning(0)
    }
    .encode();
    let bytes = pack(source, Some(&raw)).unwrap();
    let Descriptor::Analysis(manifest) = Artifact::parse(&bytes).unwrap().descriptor else {
        panic!("expected plugin");
    };
    let plugin = Plugin::load(&bytes, &manifest).unwrap();
    assert_eq!(plugin.abi(), None);
    let mut catalog = Catalog::default();
    catalog.register_analysis(manifest).unwrap();
    assert!(catalog.command("extension.trap-abi.run").is_some());
    assert_eq!(
        plugin
            .analyze(&[1], Access::Read, &AtomicBool::new(false))
            .err(),
        Some(Rejection::Trap)
    );
}

#[test]
fn deferred_abi_constraints_fail_before_analysis_is_called() {
    use hiewbie_core::extensions::{Artifact, pack};

    let source = "hiewbie-extension 4\nkind=plugin\nid=two\nname=Two\nversion=1\ninput=window\ncommand=one:-:One:First command\ncommand=two:-:Two:Second command\nplacement=one:index\nplacement=two:index\napplies=one:document\napplies=two:document\n";
    let raw = Guest::analyze(&[0x00]).encode();
    let bytes = pack(source, Some(&raw)).unwrap();
    let Descriptor::Analysis(manifest) = Artifact::parse(&bytes).unwrap().descriptor else {
        panic!("expected plugin");
    };
    let plugin = Plugin::load(&bytes, &manifest).unwrap();
    assert_eq!(plugin.abi(), None);
    assert_eq!(
        plugin
            .analyze(&[1], Access::Read, &AtomicBool::new(false))
            .err(),
        Some(Rejection::Manifest(
            "integrated commands and resident views require plugin ABI 2"
        ))
    );
}

#[test]
fn prepared_artifacts_preserve_the_original_budget_and_validate_static_contracts() {
    use hiewbie_core::extensions::{Artifact, pack};

    let source =
        "hiewbie-extension 4\nkind=plugin\nid=fixture\nname=Fixture\nversion=1\ninput=window\n";
    let mut raw = Guest::marker().encode();
    // At this size the custom section has a one-byte ID and a three-byte
    // length. Its zero-length name leaves the rest as opaque padding.
    let padding = vec![0; MAX_MODULE_BYTES - raw.len() - 4];
    section(0, &padding, &mut raw);
    assert_eq!(raw.len(), MAX_MODULE_BYTES);
    let bytes = pack(source, Some(&raw)).unwrap();
    assert!(bytes.len() > MAX_MODULE_BYTES);
    let Descriptor::Analysis(manifest) = Artifact::parse(&bytes).unwrap().descriptor else {
        panic!("expected plugin");
    };
    let plugin = Plugin::load(&bytes, &manifest).unwrap();
    assert_eq!(plugin.abi(), None);
    let report = plugin
        .analyze(&[0xcc], Access::Read, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(report.findings.len(), 1);

    let cases = [
        (
            Guest {
                imports: vec![("unsupported", "operation", 2)],
                ..Guest::returning(0)
            },
            Rejection::Import {
                module: "unsupported".into(),
                name: "operation".into(),
            },
        ),
        (
            Guest {
                start: true,
                ..Guest::returning(0)
            },
            Rejection::InvalidModule,
        ),
        (
            Guest {
                analyze_export: "unrelated",
                ..Guest::returning(0)
            },
            Rejection::InvalidExports,
        ),
        (
            Guest {
                memory: (257, None),
                ..Guest::returning(0)
            },
            Rejection::MemoryLimit,
        ),
    ];
    for (guest, expected) in cases {
        let bytes = pack(source, Some(&guest.encode())).unwrap();
        let Descriptor::Analysis(manifest) = Artifact::parse(&bytes).unwrap().descriptor else {
            panic!("expected plugin");
        };
        assert_eq!(Plugin::load(&bytes, &manifest).err(), Some(expected));
    }
}

#[test]
fn prepared_artifact_abi_probe_keeps_its_smaller_fuel_budget() {
    use hiewbie_core::extensions::{Artifact, pack};

    let source =
        "hiewbie-extension 4\nkind=plugin\nid=fixture\nname=Fixture\nversion=1\ninput=window\n";
    let raw = Guest {
        abi_body: Some(Guest::spin().analyze),
        ..Guest::returning(0)
    }
    .encode();
    let bytes = pack(source, Some(&raw)).unwrap();
    let Descriptor::Analysis(manifest) = Artifact::parse(&bytes).unwrap().descriptor else {
        panic!("expected plugin");
    };
    let plugin = Plugin::load(&bytes, &manifest).unwrap();
    let mut analysis = plugin.start(&[1], Access::Read).unwrap();
    let result = (0..=LOAD_FUEL / FUEL_SLICE + 1)
        .find_map(|_| analysis.step(Duration::ZERO, &mut no_document));
    assert_eq!(result, Some(Err(Rejection::Fuel)));
    assert!(analysis.used <= LOAD_FUEL);
}

#[test]
fn all_shipped_plugin_artifacts_load_through_the_public_boundary() {
    use hiewbie_core::extensions::Artifact;

    let examples: &[(&str, &[u8])] = &[
        (
            "base64-decoder",
            include_bytes!("../../../examples/plugins/base64-decoder/base64-decoder.hxe"),
        ),
        (
            "base64-text",
            include_bytes!("../../../examples/plugins/base64-text/base64-text.hxe"),
        ),
        (
            "block-sum",
            include_bytes!("../../../examples/plugins/block-sum/block-sum.hxe"),
        ),
        (
            "byte-map",
            include_bytes!("../../../examples/plugins/byte-map/byte-map.hxe"),
        ),
        (
            "chip8-decoder",
            include_bytes!("../../../examples/plugins/chip8-decoder/chip8-decoder.hxe"),
        ),
        (
            "command-menu",
            include_bytes!("../../../examples/plugins/command-menu/command-menu.hxe"),
        ),
        (
            "copy-as-c",
            include_bytes!("../../../examples/plugins/copy-as-c/copy-as-c.hxe"),
        ),
        (
            "dwords-in-range",
            include_bytes!("../../../examples/plugins/dwords-in-range/dwords-in-range.hxe"),
        ),
        (
            "entropy-map",
            include_bytes!("../../../examples/plugins/entropy-map/entropy-map.hxe"),
        ),
        (
            "file-diff",
            include_bytes!("../../../examples/plugins/file-diff/file-diff.hxe"),
        ),
        (
            "file-type",
            include_bytes!("../../../examples/plugins/file-type/file-type.hxe"),
        ),
        (
            "hex-to-bytes",
            include_bytes!("../../../examples/plugins/hex-to-bytes/hex-to-bytes.hxe"),
        ),
        (
            "int3-runs",
            include_bytes!("../../../examples/plugins/int3-runs/int3-runs.hxe"),
        ),
        (
            "int3-to-nop",
            include_bytes!("../../../examples/plugins/int3-to-nop/int3-to-nop.hxe"),
        ),
        (
            "known-file",
            include_bytes!("../../../examples/plugins/known-file/known-file.hxe"),
        ),
        (
            "library-symbols",
            include_bytes!("../../../examples/plugins/library-symbols/library-symbols.hxe"),
        ),
        (
            "mz-header",
            include_bytes!("../../../examples/plugins/mz-header/mz-header.hxe"),
        ),
        (
            "names-to-header",
            include_bytes!("../../../examples/plugins/names-to-header/names-to-header.hxe"),
        ),
        (
            "nm-names",
            include_bytes!("../../../examples/plugins/nm-names/nm-names.hxe"),
        ),
        (
            "pattern-list",
            include_bytes!("../../../examples/plugins/pattern-list/pattern-list.hxe"),
        ),
        (
            "pe-checksum",
            include_bytes!("../../../examples/plugins/pe-checksum/pe-checksum.hxe"),
        ),
        (
            "pe-time",
            include_bytes!("../../../examples/plugins/pe-time/pe-time.hxe"),
        ),
        (
            "png-chunks",
            include_bytes!("../../../examples/plugins/png-chunks/png-chunks.hxe"),
        ),
        (
            "same-bytes",
            include_bytes!("../../../examples/plugins/same-bytes/same-bytes.hxe"),
        ),
        (
            "section-entropy",
            include_bytes!("../../../examples/plugins/section-entropy/section-entropy.hxe"),
        ),
        (
            "zip-entries",
            include_bytes!("../../../examples/plugins/zip-entries/zip-entries.hxe"),
        ),
    ];
    for (name, bytes) in examples {
        let artifact = Artifact::parse(bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
        let Descriptor::Analysis(manifest) = artifact.descriptor else {
            panic!("{name}: expected plugin");
        };
        Plugin::load(bytes, &manifest).unwrap_or_else(|error| panic!("{name}: {error}"));
    }
}

#[test]
fn abi_two_reads_invocation_and_context_then_updates_a_resident_view() {
    // These are wire values, not Rust enum discriminants. Keep the fixture
    // explicit so changing a public constant fails this conformance test.
    assert_eq!(abi2::CONTEXT_CURSOR, 2);
    assert_eq!(abi2::CONTEXT_REVISION, 1);
    assert_eq!(abi2::EVENT_CURSOR, 1);

    let mut analyze = Vec::new();
    analyze.extend(i32_const(1024));
    analyze.extend(i32_const(64));
    analyze.extend([0x10, 0, 0x1a]); // invocation(1024, 64); drop
    analyze.extend(i32_const(1024));
    analyze.extend([0x2d, 0, 0]); // i32.load8_u
    analyze.extend(i32_const(i32::from(b'e')));
    analyze.extend([0x47, 0x04, 0x40, 0x00, 0x0b]); // assert first byte is 'e'
    analyze.extend(i32_const(2)); // CONTEXT_CURSOR, explicit guest SDK value
    analyze.extend([0x10, 1, 0x42, 7, 0x52, 0x04, 0x40, 0x00, 0x0b]);
    analyze.extend(i32_const(7));

    let mut update = vec![0x20, 0];
    update.extend(i32_const(1)); // EVENT_CURSOR, explicit guest SDK value
    update.extend([0x47, 0x04, 0x40, 0x00, 0x0b]);
    update.extend(i32_const(1)); // CONTEXT_REVISION, explicit guest SDK value
    update.extend([0x10, 1, 0x42, 8, 0x52, 0x04, 0x40, 0x00, 0x0b]);
    update.extend(i32_const(7));

    let guest = Guest {
        abi: INTEGRATED_ABI,
        imports: vec![("hiewbie", "invocation", 3), ("hiewbie", "context", 10)],
        analyze,
        update: Some(update),
        data: b"M ABI2\n".to_vec(),
        ..Guest::returning(0)
    };
    let plugin = Plugin::load_validated(&guest.encode(), &integrated_manifest()).unwrap();
    assert_eq!(plugin.abi(), Some(INTEGRATED_ABI));
    let mut analysis = plugin
        .start(&[0], Access::Read)
        .unwrap()
        .with_invocation("extension-view.abi-two.map".into());
    analysis.set_context(ContextSnapshot {
        sequence: 4,
        revision: 8,
        document: DocumentInfo { len: 1, cursor: 7 },
        selection: Some((3, 5)),
        mode: abi2::MODE_HEX,
        focus: abi2::FOCUS_RESIDENT_VIEW,
        view: ViewSize {
            columns: 80,
            rows: 20,
        },
        view_row: 2,
        view_column: 3,
        action: -1,
    });
    let report = analysis
        .run(&AtomicBool::new(false), &mut no_document)
        .unwrap();
    assert_eq!(report.message.as_deref(), Some("ABI2"));
    assert!(analysis.update(abi2::EVENT_CURSOR));
    let report = analysis
        .run(&AtomicBool::new(false), &mut no_document)
        .unwrap();
    assert_eq!(report.message.as_deref(), Some("ABI2"));
}

#[test]
fn abi_two_declarations_and_imports_are_not_silently_run_as_abi_one() {
    let manifest = integrated_manifest();
    let declaration = Guest {
        abi: ABI,
        update: Some(i32_const(0)),
        ..Guest::returning(0)
    };
    assert!(matches!(
        Plugin::load_validated(&declaration.encode(), &manifest),
        Err(Rejection::Manifest(
            "integrated commands and resident views require plugin ABI 2"
        ))
    ));

    let import = Guest {
        imports: vec![("hiewbie", "invocation", 3)],
        update: Some(i32_const(0)),
        ..Guest::returning(0)
    };
    assert!(matches!(
        Plugin::load_validated(&import.encode(), &manifest),
        Err(Rejection::Manifest(
            "integrated commands and resident views require plugin ABI 2"
        ))
    ));
}

#[test]
fn guest_failures_and_malformed_reports_are_rejected() {
    let printable = "labels and messages must be printable and within their length limits";
    let length = "the report length is negative or exceeds 256 KiB";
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
        (
            Guest::returning(MAX_OUTPUT_BYTES as i32 + 1),
            Rejection::Output(length),
        ),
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
            Guest::report("Z unknown\n"),
            Rejection::Output("unknown record"),
        ),
        (
            Guest::report("K cyan\n"),
            Rejection::Output("a color needs a finding before it"),
        ),
        (
            Guest::report("F 0 1 a\nK Cyan\n"),
            Rejection::Output("a finding has an unknown color"),
        ),
        (
            Guest::report("F 0 1 a\nK cyan\nK cyan\n"),
            Rejection::Output("a finding has more than one color"),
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
            Guest {
                // Behind the report, which is longer than the usual place.
                input: 40_000,
                ..Guest::report(&"F 0 1 a\n".repeat(MAX_FINDINGS + 1))
            },
            Rejection::Output("more than 4096 findings"),
        ),
        (
            Guest::report(&"V\n".repeat(MAX_VIEW_ROWS + 1)),
            Rejection::Output("more than 4096 view rows"),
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
    // A busy machine must not reach the other limit first.
    plugin.run_time = std::time::Duration::from_secs(600);
    assert_eq!(
        plugin
            .analyze(&[0], Access::Read, &AtomicBool::new(false))
            .err(),
        Some(Rejection::Fuel)
    );
}

/// `memory.grow` by `pages`.
fn grow_memory(pages: i32) -> Vec<u8> {
    let mut body = i32_const(pages);
    body.extend([0x40, 0]);
    body
}

/// `table.grow` by `elements` null functions.
fn grow_table(elements: i32) -> Vec<u8> {
    let mut body = vec![0xd0, 0x70];
    body.extend(i32_const(elements));
    body.extend([0xfc, 15, 0]);
    body
}

/// Count down from `turns`, then run `growth`.
fn growing_after(turns: i32, growth: &[u8]) -> Guest {
    let mut body = i32_const(turns);
    body.extend([0x21, 1, 0x03, 0x40, 0x20, 1]);
    body.extend(i32_const(1));
    body.extend([0x6b, 0x22, 1, 0x0d, 0, 0x0b]);
    body.extend(growth);
    body.push(0x1a);
    body.extend(i32_const(0));
    Guest {
        analyze_locals: 1,
        memory: (1, None),
        tables: vec![1],
        ..Guest::analyze(&body)
    }
}

#[test]
fn memory_and_tables_grow_at_every_place_in_a_fuel_slice() {
    // Each growth costs more than a sixteenth of a slice, and one step of the
    // loop here is less, so some of these growths lack only fuel.
    for growth in [grow_memory(64), grow_table(800_000)] {
        let mut slices = std::collections::BTreeSet::new();
        for turns in (1..=400_000).step_by(10_000) {
            let plugin = growing_after(turns, &growth).load().unwrap();
            let mut analysis = plugin.start(&[0], Access::Read).unwrap();
            let mut steps = 0;
            let result = loop {
                steps += 1;
                if let Some(result) = analysis.step(Duration::ZERO, &mut no_document) {
                    break result;
                }
            };
            assert!(result.is_ok(), "{turns} turns, {growth:x?}: {result:?}");
            slices.insert(steps);
        }
        assert!(slices.len() > 1, "the loop has to leave the first slice");
    }
}

#[test]
fn memory_past_the_limit_is_refused_at_every_place_in_a_fuel_slice() {
    let pages = (MAX_MEMORY_BYTES / 65536) as i32;
    for turns in (1..=400_000).step_by(50_000) {
        let guest = growing_after(turns, &grow_memory(pages));
        assert_eq!(
            guest.run(&[0]),
            Err(Rejection::MemoryLimit),
            "{turns} turns"
        );
    }
}

#[test]
fn the_wall_clock_deadline_stops_a_guest_between_fuel_slices() {
    let mut plugin = Guest::spin().load().unwrap();
    plugin.run_time = std::time::Duration::from_millis(20);
    assert_eq!(
        plugin
            .analyze(&[0], Access::Read, &AtomicBool::new(false))
            .err(),
        Some(Rejection::Deadline(Duration::from_millis(20)))
    );
}

#[test]
fn an_analysis_runs_one_slice_per_step_and_ends_once() {
    // A browser worker drives the analysis without threads or a clock of
    // the runtime's own, so each step must return after one slice.
    let plugin = Guest::spin().load().unwrap();
    let mut analysis = plugin.start(&[0], Access::Read).unwrap();
    for _ in 0..3 {
        assert_eq!(analysis.step(Duration::ZERO, &mut no_document), None);
    }
    assert_eq!(
        analysis.step(MAX_RUN_TIME, &mut no_document),
        Some(Err(Rejection::Deadline(MAX_RUN_TIME)))
    );
    assert_eq!(
        analysis.step(Duration::ZERO, &mut no_document),
        Some(Err(Rejection::Trap))
    );

    let plugin = Guest::marker().load().unwrap();
    let mut analysis = plugin.start(&[0xcc, 0], Access::Read).unwrap();
    let mut steps = 0;
    let report = loop {
        steps += 1;
        if let Some(result) = analysis.step(Duration::ZERO, &mut no_document) {
            break result.unwrap();
        }
    };
    // One step for each of the four guest calls.
    assert_eq!(steps, 4);
    assert_eq!(report.findings[0].offset, 0);
    assert_eq!(
        analysis.step(Duration::ZERO, &mut no_document),
        Some(Err(Rejection::Trap))
    );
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

const EXAMPLE: &[u8] = include_bytes!("../../../examples/plugins/int3-runs/int3-runs.hxe");

#[test]
fn the_example_plugin_lists_int3_runs_within_the_report_limits() {
    let plugin = load(EXAMPLE, &manifest(Input::Window, false)).unwrap();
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
    // The example has a limit of its own.
    assert_eq!(report.findings.len(), 256);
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
    assert_eq!(report.edited, Some(Edited::Input(vec![0xcc, 0x90, 0xcc])));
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

/// An example whose calls have ten minutes. A busy machine needs more than the
/// usual ten seconds for some of them, and how long they take is not what their
/// tests are about.
fn load(module: &[u8], manifest: &AnalysisManifest) -> Result<Plugin, Rejection> {
    let mut plugin = Plugin::load_validated(module, manifest)?;
    plugin.run_time = MAX_LONG_RUN_TIME;
    Ok(plugin)
}

fn press(row: usize, character: char) -> ViewEvent {
    ViewEvent {
        row,
        column: 0,
        key: ViewKey::from_char(character).unwrap(),
    }
}

#[test]
fn a_view_redraws_after_each_event_in_the_same_instance() {
    let canceled = AtomicBool::new(false);
    let plugin = Guest::echo().load().unwrap();
    let mut analysis = plugin.start(&[0], Access::Read).unwrap();
    let report = analysis.run(&canceled, &mut no_document).unwrap();
    assert!(report.interactive);
    assert_eq!(report.view[0].text, "row ? key ?");
    // A finished call has nothing to step, and that does not end the view.
    assert_eq!(
        analysis.step(Duration::ZERO, &mut no_document),
        Some(Err(Rejection::Trap))
    );

    for (row, key) in [(0, 'x'), (3, ' '), (2, '~')] {
        assert!(analysis.event(press(row, key)));
        // One event at a time: the guest has not answered this one yet.
        assert!(!analysis.event(press(9, '!')));
        let report = analysis.run(&canceled, &mut no_document).unwrap();
        assert_eq!(
            report.view[0].text,
            format!("row {row} key {key}").trim_end()
        );
    }
    for refused in ['\u{1b}', '\t', '\u{7f}', 'é'] {
        assert_eq!(ViewKey::from_char(refused), None);
    }
}

fn actions(keys: &[&str]) -> Vec<Action> {
    keys.iter()
        .map(|key| Action {
            key: ActionKey::parse(key).unwrap(),
            label: "Do".into(),
            description: "Do it".into(),
            asks: None,
        })
        .collect()
}

#[test]
fn a_view_gets_only_the_function_keys_of_its_manifest() {
    let canceled = AtomicBool::new(false);
    // Write the two bytes of the key as digits into the row.
    let digit = |at: i32, shift: i32| {
        let mut body = i32_const(at);
        body.extend([0x20, 1]);
        body.extend(i32_const(shift));
        body.push(0x76);
        body.extend(i32_const(0xff));
        body.push(0x71);
        body.extend(i32_const(i32::from(b'0')));
        body.extend([0x6a, 0x3a, 0, 0]);
        body
    };
    let report = "V ? ?\n";
    let guest = Guest {
        manifest_keys: &["F5", "Alt+F9"],
        event: Some([digit(2, 8), digit(4, 0), i32_const(report.len() as i32)].concat()),
        ..Guest::report(report)
    };
    let mut analysis = guest.load().unwrap().start(&[0], Access::Read).unwrap();
    analysis.run(&canceled, &mut no_document).unwrap();
    let event = |name: &str| ViewEvent {
        key: ViewKey::Action(ActionKey::parse(name).unwrap()),
        ..press(0, ' ')
    };
    for (name, row) in [("F5", "1 5"), ("Alt+F9", "4 9")] {
        for other in ["F6", "Alt+F5", "F9"] {
            assert!(!analysis.event(event(other)), "{other}");
        }
        assert!(analysis.event(event(name)));
        let report = analysis.run(&canceled, &mut no_document).unwrap();
        assert_eq!(report.view[0].text, row, "{name}");
    }

    let deaf = Guest {
        manifest_keys: &["F5"],
        ..Guest::returning(0)
    };
    let message = deaf.load().err().unwrap().to_string();
    assert!(
        message.contains("key= line needs a module that exports hiewbie_event"),
        "{message}"
    );
}

#[test]
fn a_view_says_which_of_its_keys_do_nothing() {
    let run = |report: &str| {
        let guest = Guest {
            manifest_keys: &["F5", "Shift+F6"],
            ..Guest::with_event(i32_const(0))
        };
        let data = report.as_bytes().to_vec();
        let analyze = i32_const(data.len() as i32);
        Guest {
            data,
            analyze,
            ..guest
        }
        .run(&[0])
    };
    let report = run("U Shift+F6 Nothing to undo\nV row\nU F5 Not here\n").unwrap();
    let unavailable: Vec<_> = report
        .unavailable
        .iter()
        .map(|(key, reason)| (key.to_string(), reason.as_str()))
        .collect();
    assert_eq!(
        unavailable,
        [
            ("Shift+F6".to_owned(), "Nothing to undo"),
            ("F5".to_owned(), "Not here")
        ]
    );
    let long = format!("U F5 {}\n", "a".repeat(MAX_REASON_CHARS + 1));
    for (report, reason) in [
        ("U F6 Not declared\n", "needs a key= line"),
        ("U x Not a key\n", "needs a key= line"),
        ("U F5 One\nU F5 Two\n", "more than once"),
        ("U F5\n", "must be printable"),
        (&long, "must be printable"),
    ] {
        let error = run(report).unwrap_err().to_string();
        assert!(error.contains(reason), "{report}: {error}");
    }
}

/// `V ? ? ?` with the columns, the rows and the selected column, each as one
/// character.
fn view_numbers() -> Guest {
    let store: Vec<u8> = [(2, 0), (4, 1), (6, 2)]
        .into_iter()
        .flat_map(|(at, import)| {
            let mut body = i32_const(at);
            body.extend([0x10, import]);
            body.extend([0x3a, 0, 0]);
            body
        })
        .collect();
    let body = [store, i32_const(8)].concat();
    Guest {
        imports: vec![
            ("hiewbie", "view_columns", 0),
            ("hiewbie", "view_rows", 0),
            ("hiewbie", "view_column", 0),
        ],
        data: b"V ? ? ?\n".to_vec(),
        manifest_view: true,
        event: Some(body.clone()),
        ..Guest::analyze(&body)
    }
}

#[test]
fn a_module_that_declares_it_knows_the_size_of_the_view() {
    let canceled = AtomicBool::new(false);
    let text = |analysis: &mut Analysis| {
        let report = analysis.run(&canceled, &mut no_document).unwrap();
        report.view[0].text.clone()
    };
    let mut analysis = view_numbers()
        .load()
        .unwrap()
        .start(&[0], Access::Read)
        .unwrap();
    analysis.set_view(ViewSize {
        columns: 70,
        rows: 40,
    });
    // No column is selected yet, and a row cannot show the character zero.
    assert_eq!(analysis.store.data().column, 0);
    analysis.store.data_mut().column = 33;
    assert_eq!(text(&mut analysis), "F ( !");
    analysis.set_view(ViewSize {
        columns: 120,
        rows: 41,
    });
    assert!(analysis.event(ViewEvent {
        row: 0,
        column: 119,
        key: ViewKey::Resized,
    }));
    assert_eq!(text(&mut analysis), "x ) w");

    let undeclared = Guest {
        manifest_view: false,
        ..view_numbers()
    };
    let message = undeclared.load().err().unwrap().to_string();
    assert!(message.contains("needs reads=view"), "{message}");
    let unused = Guest {
        manifest_view: true,
        ..Guest::returning(0)
    };
    let message = unused.load().err().unwrap().to_string();
    assert!(
        message.contains("imports hiewbie.view_columns"),
        "{message}"
    );
}

const MAP: &[u8] = include_bytes!("../../../examples/plugins/byte-map/byte-map.hxe");

#[test]
fn the_map_example_fills_the_view_and_zooms_around_the_selected_part() {
    let Descriptor::Analysis(manifest) = Descriptor::parse(include_str!(
        "../../../examples/plugins/byte-map/byte-map.manifest"
    ))
    .unwrap() else {
        panic!("expected the byte-map manifest");
    };
    let manifest = *manifest;
    let plugin = load(MAP, &manifest).unwrap();
    // 64 KiB of each kind of data.
    let mut bytes = vec![0; 0x1_0000];
    bytes.extend([0xff; 0x1_0000]);
    bytes.extend(b"Some text\n".iter().cycle().take(0x1_0000));
    bytes.extend([0x55, 0x8b, 0xec, 0xc3].iter().cycle().take(0x1_0000));
    let mut random = 1_u32;
    bytes.extend((0..0x1_0000).map(|_| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (random >> 24) as u8
    }));
    let len = bytes.len() as u64;
    let mut editor = editor(bytes.clone());
    let view = ViewSize {
        columns: 40,
        rows: 10,
    };
    let given = Given {
        view,
        ..Given::default()
    };
    let mut analysis = start(&plugin, &manifest, &mut editor, given)
        .unwrap()
        .analysis;
    let run = |analysis: &mut Analysis| {
        analysis
            .run(&AtomicBool::new(false), &mut |offset, out: &mut [u8]| {
                let offset = offset as usize;
                out.copy_from_slice(&bytes[offset..offset + out.len()]);
                Ok(())
            })
            .unwrap()
    };
    let report = run(&mut analysis);
    let rows: Vec<_> = report.view.iter().map(|row| row.text.as_str()).collect();
    let expected: Vec<String> = [".", "f", "t", ":", "#"]
        .iter()
        .flat_map(|kind| [kind.repeat(40), kind.repeat(40)])
        .collect();
    assert_eq!(rows, expected);
    assert_eq!(
        report.message.as_deref(),
        Some("820 bytes in a character; + and - zoom, 0 shows the file")
    );
    // The parts follow each other and cover the file.
    let parts = |report: &Report| -> Vec<_> {
        let rows = report.view.iter();
        rows.flat_map(|row| row.parts.iter().map(|part| part.link))
            .collect()
    };
    let covered = parts(&report).iter().fold(0, |end, (offset, len)| {
        assert_eq!(*offset, end);
        end + len
    });
    assert_eq!(covered, len);

    let mut press = |row, column, key: ViewKey| {
        let ViewKey::Char(key) = key else {
            panic!("the byte map takes printable actions");
        };
        analysis.set_context(ContextSnapshot {
            sequence: 1,
            revision: 0,
            document: DocumentInfo { len, cursor: 0 },
            selection: None,
            mode: abi2::MODE_HEX,
            focus: abi2::FOCUS_RESIDENT_VIEW,
            view,
            view_row: row as u32,
            view_column: column as u32,
            action: i64::from(u32::from(key)),
        });
        assert!(analysis.update(abi2::EVENT_ACTION));
        run(&mut analysis)
    };
    // The first text: the map is a quarter as long, around that place.
    let selected = report.view[4].parts[0].link.0;
    let zoomed = press(4, 0, ViewKey::Char('+'));
    let window = parts(&zoomed);
    let (start, last) = (window[0].0, window[window.len() - 1]);
    assert_eq!(last.0 + last.1 - start, len / 4);
    assert_eq!(start, selected - len / 8);
    // The smallest map has a byte in each character.
    for _ in 0..8 {
        press(0, 0, ViewKey::Char('+'));
    }
    let smallest = press(0, 0, ViewKey::Char('+'));
    assert_eq!(smallest.view.len(), 1);
    assert!(parts(&smallest).iter().all(|(_, len)| *len == 1));
    // Zooming out stops at the file, and 0 goes there at once.
    for _ in 0..8 {
        press(0, 5, ViewKey::Char('-'));
    }
    let whole = parts(&report);
    assert_eq!(parts(&press(0, 0, ViewKey::Char('-'))), whole);
    press(9, 39, ViewKey::Char('+'));
    assert_eq!(parts(&press(0, 0, ViewKey::Char('0'))), whole);
    assert_eq!(parts(&press(0, 0, ViewKey::Char('x'))), whole);

    // The largest view still fits into a report.
    let large_view = ViewSize {
        columns: 120,
        rows: 500,
    };
    analysis.set_context(ContextSnapshot {
        sequence: 2,
        revision: 0,
        document: DocumentInfo { len, cursor: 0 },
        selection: None,
        mode: abi2::MODE_HEX,
        focus: abi2::FOCUS_RESIDENT_VIEW,
        view: large_view,
        view_row: 0,
        view_column: 0,
        action: -1,
    });
    assert!(analysis.update(abi2::EVENT_SIZE));
    let large = run(&mut analysis);
    assert_eq!((large.view.len(), large.view[0].parts.len()), (44, 120));
}

#[test]
fn a_static_view_and_a_report_without_one_take_no_events() {
    let canceled = AtomicBool::new(false);
    let mut analysis = Guest::report("V row\n")
        .load()
        .unwrap()
        .start(&[0], Access::Read)
        .unwrap();
    assert!(
        !analysis
            .run(&canceled, &mut no_document)
            .unwrap()
            .interactive
    );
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
            Rejection::Output("the report length is negative or exceeds 256 KiB"),
        ),
        (spin.clone(), Rejection::Fuel),
    ] {
        let mut plugin = Guest::with_event(body).load().unwrap();
        plugin.fuel = 4 * FUEL_SLICE;
        plugin.run_time = MAX_LONG_RUN_TIME;
        let mut analysis = plugin.start(&[0], Access::Read).unwrap();
        let canceled = AtomicBool::new(false);
        analysis.run(&canceled, &mut no_document).unwrap();
        assert!(analysis.event(press(0, ' ')));
        assert_eq!(analysis.run(&canceled, &mut no_document), Err(rejection));
        assert!(!analysis.event(press(0, ' ')));
    }

    let plugin = Guest::with_event(spin).load().unwrap();
    let mut analysis = plugin.start(&[0], Access::Read).unwrap();
    let canceled = AtomicBool::new(false);
    analysis.run(&canceled, &mut no_document).unwrap();
    assert!(analysis.event(press(0, ' ')));
    assert_eq!(analysis.step(Duration::ZERO, &mut no_document), None);
    canceled.store(true, Ordering::Release);
    assert_eq!(
        analysis.run(&canceled, &mut no_document),
        Err(Rejection::Canceled)
    );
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
    measured.run(&canceled, &mut no_document).unwrap();
    assert!(measured.event(press(0, ' ')));
    measured.run(&canceled, &mut no_document).unwrap();
    plugin.fuel = measured.used * 2;
    let mut analysis = plugin.start(&[0], Access::Read).unwrap();
    analysis.run(&canceled, &mut no_document).unwrap();
    for _ in 0..3 {
        assert!(analysis.event(press(0, ' ')));
        analysis.run(&canceled, &mut no_document).unwrap();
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
    assert_eq!(
        analysis.run(&canceled, &mut no_document).unwrap().edited,
        None
    );
    assert!(analysis.event(press(0, ' ')));
    assert_eq!(
        analysis.run(&canceled, &mut no_document).unwrap().edited,
        None
    );
}

const READS: [(&str, &str, u8); 3] = [
    ("hiewbie", "document_len", 4),
    ("hiewbie", "cursor", 4),
    ("hiewbie", "read", 5),
];
const DOCUMENT_LEN: [u8; 2] = [0x10, 0];
const CURSOR: [u8; 2] = [0x10, 1];
const READ: [u8; 2] = [0x10, 2];

fn i64_const(value: i64) -> Vec<u8> {
    let mut out = vec![0x42];
    sleb(value, &mut out);
    out
}

impl Guest {
    /// A module with `input=document` whose analysis runs `body`.
    fn document(body: &[u8]) -> Self {
        Self {
            imports: READS.to_vec(),
            manifest_input: Input::Document,
            ..Self::analyze(body)
        }
    }

    /// Read `len` bytes from the offset that `offset` pushes, and report the
    /// returned count and the first byte as single characters.
    fn reading(offset: &[u8], len: i32) -> Self {
        const REPORT: &str = "M count ? byte ?\n";
        let mut body = i32_const(8);
        body.extend(offset);
        body.extend(i32_const(INPUT));
        body.extend(i32_const(len));
        body.extend(READ);
        body.extend(i32_const(i32::from(b'0')));
        body.extend([0x6a, 0x3a, 0, 0]);
        body.extend(i32_const(15));
        body.extend(i32_const(INPUT));
        // Setting the bits of '0' keeps 'z' and makes an unread zero printable.
        body.extend([0x2d, 0, 0]);
        body.extend(i32_const(i32::from(b'0')));
        body.extend([0x72, 0x3a, 0, 0]);
        body.extend(i32_const(REPORT.len() as i32));
        Self {
            data: REPORT.as_bytes().to_vec(),
            ..Self::document(&body)
        }
    }

    fn read_document(
        &self,
        document: DocumentInfo,
        reader: &mut Reader<'_>,
    ) -> Result<Report, Rejection> {
        self.load()?
            .start_document(document)?
            .run(&AtomicBool::new(false), reader)
    }
}

/// `document_len() - back`.
fn from_end(back: i64) -> Vec<u8> {
    let mut body = DOCUMENT_LEN.to_vec();
    body.extend(i64_const(back));
    body.push(0x7d);
    body
}

#[test]
fn a_document_module_reads_the_parts_it_asks_for() {
    // Far past 4 GiB, so a truncated offset would show.
    let document = DocumentInfo {
        len: 0x1_2345_6789_0000,
        cursor: 0x1_0000_0007,
    };
    for (offset, len, expected) in [
        (CURSOR.to_vec(), 4, (document.cursor, 4)),
        // The end of the document makes a read short.
        (from_end(3), 9, (document.len - 3, 3)),
    ] {
        let mut reads = Vec::new();
        let report = Guest::reading(&offset, len)
            .read_document(document, &mut |offset, out| {
                reads.push((offset, out.len()));
                out.fill(b'z');
                Ok(())
            })
            .unwrap();
        assert_eq!(reads, [expected]);
        assert_eq!(report.message, Some(format!("count {} byte z", expected.1)));
    }

    // A read at or past the end copies nothing and does not reach the host.
    for back in [0, -5] {
        let report = Guest::reading(&from_end(back), 4)
            .read_document(document, &mut no_document)
            .unwrap();
        assert_eq!(report.message.as_deref(), Some("count 0 byte 0"));
    }
}

#[test]
fn ranges_of_a_document_module_are_document_ranges() {
    let report = "F 4294967296 16 far\nG 4294967311 1 last\n";
    let guest = Guest {
        data: report.as_bytes().to_vec(),
        ..Guest::document(&i32_const(report.len() as i32))
    };
    let info = |len| DocumentInfo { len, cursor: 0 };
    let parsed = guest
        .read_document(info(0x1_0000_0010), &mut no_document)
        .unwrap();
    assert_eq!(parsed.findings[0].offset, 0x1_0000_0000);
    assert_eq!(parsed.view[0].link, Some((0x1_0000_000f, 1)));
    assert!(matches!(
        guest.read_document(info(0x1_0000_000f), &mut no_document),
        Err(Rejection::Output(_))
    ));
}

#[test]
fn a_bad_document_read_ends_the_call() {
    let document = DocumentInfo {
        len: 1 << 20,
        cursor: 0,
    };
    let zeros = |_: u64, out: &mut [u8]| {
        out.fill(0);
        Ok(())
    };
    assert_eq!(
        Guest::reading(&i64_const(-1), 4).read_document(document, &mut no_document),
        Err(Rejection::MemoryLimit)
    );
    assert_eq!(
        Guest::reading(&i64_const(0), -1).read_document(document, &mut no_document),
        Err(Rejection::MemoryLimit)
    );
    // The target lies past the guest's two pages of memory.
    let mut outside = i64_const(0);
    outside.extend(i32_const(1 << 20));
    outside.extend(i32_const(4));
    outside.extend(READ);
    assert_eq!(
        Guest::document(&outside).read_document(document, &mut { zeros }),
        Err(Rejection::MemoryLimit)
    );
    let mut failing = |_: u64, _: &mut [u8]| Err("device is gone".to_owned());
    let result = Guest::reading(&i64_const(0), 4).read_document(document, &mut failing);
    assert_eq!(result, Err(Rejection::Read("device is gone".into())));
    assert_eq!(
        result.unwrap_err().to_string(),
        "cannot read the document: device is gone"
    );

    // One read returns at most 64 KiB. The count here is the result itself.
    let mut clamped = i64_const(0);
    clamped.extend(i32_const(0));
    clamped.extend(i32_const(100_000));
    clamped.extend(READ);
    let mut asked = 0;
    let result = Guest::document(&clamped).read_document(document, &mut |_, out| {
        asked = out.len();
        Ok(())
    });
    assert_eq!(asked, MAX_GUEST_READ_BYTES);
    assert!(matches!(result, Err(Rejection::Output(_))));
}

#[test]
fn document_reads_cost_fuel_and_small_ones_share_a_step() {
    // Read `len` bytes `count` times.
    let repeat = |count: i32, len: i32| {
        let mut body = i32_const(count);
        body.extend([0x21, 0, 0x03, 0x40]);
        body.extend(i64_const(0));
        body.extend(i32_const(0));
        body.extend(i32_const(len));
        body.extend(READ);
        body.extend([0x1a, 0x20, 0]);
        body.extend(i32_const(1));
        body.extend([0x6b, 0x22, 0, 0x0d, 0, 0x0b]);
        body.extend(i32_const(0));
        Guest::document(&body).load().unwrap()
    };
    let document = DocumentInfo {
        len: 1 << 20,
        cursor: 0,
    };
    let steps = |plugin: &Plugin| {
        let mut analysis = plugin.start_document(document).unwrap();
        let mut steps = 0;
        loop {
            steps += 1;
            if let Some(result) = analysis.step(Duration::ZERO, &mut |_, _| Ok(())) {
                return (steps, result);
            }
        }
    };
    // Three steps: the version, 100 small reads, and the report.
    assert_eq!(steps(&repeat(100, 16)), (3, Ok(Report::default())));
    // 32 reads of 64 KiB take about two slices.
    let (large, result) = steps(&repeat(32, 65_536));
    assert_eq!(result, Ok(Report::default()));
    assert!((4..=6).contains(&large), "{large}");

    let mut plugin = repeat(1_000, 65_536);
    plugin.fuel = 4 * FUEL_SLICE;
    assert_eq!(steps(&plugin).1, Err(Rejection::Fuel));
}

#[test]
fn a_view_event_reads_the_document_too() {
    let mut event = i64_const(0x1_0000_0000);
    event.extend(i32_const(2));
    event.extend(i32_const(1));
    event.extend(READ);
    event.extend([0x1a]);
    event.extend(i32_const(4));
    let guest = Guest {
        data: b"V ?\n".to_vec(),
        event: Some(event),
        ..Guest::document(&i32_const(4))
    };
    let canceled = AtomicBool::new(false);
    let mut analysis = guest
        .load()
        .unwrap()
        .start_document(DocumentInfo {
            len: 0x1_0000_0001,
            cursor: 0,
        })
        .unwrap();
    let first = analysis.run(&canceled, &mut no_document).unwrap();
    assert_eq!(first.view[0].text, "?");
    assert!(analysis.event(press(0, 'r')));
    let second = analysis
        .run(&canceled, &mut |offset, out| {
            assert_eq!(offset, 0x1_0000_0000);
            out.fill(b'!');
            Ok(())
        })
        .unwrap();
    assert_eq!(second.view[0].text, "!");
}

#[test]
fn imports_must_match_the_manifest_and_the_abi() {
    let windowed = Guest {
        manifest_input: Input::Window,
        ..Guest::document(&i32_const(0))
    };
    let message = windowed.load().err().unwrap().to_string();
    assert!(message.contains("input=document"), "{message}");

    let blind = Guest {
        manifest_input: Input::Document,
        ..Guest::returning(0)
    };
    let message = blind.load().err().unwrap().to_string();
    assert!(message.contains("hiewbie.read"), "{message}");

    // The right name with another type, and an unknown name.
    for import in [("hiewbie", "read", 1), ("hiewbie", "write", 5)] {
        let guest = Guest {
            imports: vec![import],
            ..Guest::document(&i32_const(0))
        };
        assert_eq!(
            guest.load().err(),
            Some(Rejection::Import {
                module: import.0.into(),
                name: import.1.into(),
            })
        );
    }

    // Each kind of module starts only with its own kind of input.
    let document = DocumentInfo { len: 1, cursor: 0 };
    assert_eq!(
        Guest::returning(0).read_document(document, &mut no_document),
        Err(Rejection::InputSize)
    );
    assert_eq!(
        Guest::document(&i32_const(0)).run(&[0]),
        Err(Rejection::InputSize)
    );
}

const ZIP: &[u8] = include_bytes!("../../../examples/plugins/zip-entries/zip-entries.hxe");

/// A ZIP64 archive that starts with `prefix` zero bytes and holds its only
/// stored bytes as a sparse gap: the headers are at the returned offsets.
struct SparseZip {
    len: u64,
    parts: Vec<(u64, Vec<u8>)>,
}

impl SparseZip {
    /// One entry per name. The second local header is past 4 GiB.
    fn new(prefix: u64, names: &[String]) -> Self {
        const GAP: u64 = 5 << 30;
        let mut parts = Vec::new();
        let mut directory = Vec::new();
        for (index, name) in names.iter().enumerate() {
            let offset = index as u64 * GAP;
            let mut local = b"PK\x03\x04".to_vec();
            local.resize(30, 0);
            parts.push((prefix + offset, local));
            directory.extend(b"PK\x01\x02");
            directory.extend([45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            directory.extend([0xff; 8]);
            directory.extend((name.len() as u16).to_le_bytes());
            directory.extend(28_u16.to_le_bytes());
            directory.extend([0; 10]);
            directory.extend([0xff; 4]);
            directory.extend(name.as_bytes());
            directory.extend([1, 0, 24, 0]);
            for value in [GAP - 30, GAP - 30, offset] {
                directory.extend(value.to_le_bytes());
            }
        }
        let start = names.len() as u64 * GAP;
        let size = directory.len() as u64;
        let mut tail = directory;
        tail.extend(b"PK\x06\x06");
        tail.extend(44_u64.to_le_bytes());
        tail.resize(tail.len() + 12, 0);
        for value in [names.len() as u64, names.len() as u64, size, start] {
            tail.extend(value.to_le_bytes());
        }
        tail.extend(b"PK\x06\x07\0\0\0\0");
        tail.extend((start + size).to_le_bytes());
        tail.extend([1, 0, 0, 0]);
        tail.extend(b"PK\x05\x06\0\0\0\0");
        tail.extend([0xff; 12]);
        tail.extend([3, 0]);
        tail.extend(b"end");
        parts.push((prefix + start, tail));
        Self {
            len: prefix + start + parts.last().unwrap().1.len() as u64,
            parts,
        }
    }

    fn read(&self, offset: u64, out: &mut [u8]) {
        out.fill(0);
        for (start, bytes) in &self.parts {
            for (index, byte) in bytes.iter().enumerate() {
                if let Some(at) = (start + index as u64).checked_sub(offset)
                    && let Some(slot) = out.get_mut(at as usize)
                {
                    *slot = *byte;
                }
            }
        }
    }
}

#[test]
fn the_zip_example_lists_entries_past_4_gib_and_pages() {
    let plugin = load(ZIP, &manifest(Input::Document, false)).unwrap();
    let canceled = AtomicBool::new(false);
    for prefix in [0, 0x1_0000] {
        let zip = SparseZip::new(prefix, &["one.txt".into(), "dir/two.bin".into()]);
        let mut bytes_read = 0;
        let mut analysis = plugin
            .start_document(DocumentInfo {
                len: zip.len,
                cursor: 0,
            })
            .unwrap();
        let report = analysis
            .run(&canceled, &mut |offset, out| {
                bytes_read += out.len();
                zip.read(offset, out);
                Ok(())
            })
            .unwrap();
        assert_eq!(report.message.as_deref(), Some("1-2 of 2 entries"));
        assert!(report.interactive);
        let rows: Vec<_> = report
            .view
            .iter()
            .map(|row| (row.link, row.text.as_str()))
            .collect();
        let second = prefix + (5 << 30);
        assert_eq!(
            rows,
            [
                (Some((prefix, 30)), "  5368709090  stored     one.txt"),
                (Some((second, 30)), "  5368709090  stored     dir/two.bin"),
            ]
        );
        // A 10 GiB archive costs its tail and nothing else.
        assert!(bytes_read < 2 * MAX_INPUT_BYTES, "{bytes_read}");
    }

    // More entries than one report holds: n and p change the page.
    let names: Vec<_> = (0..600).map(|index| format!("file-{index:03}")).collect();
    let zip = SparseZip::new(0, &names);
    let mut reader = |offset: u64, out: &mut [u8]| {
        zip.read(offset, out);
        Ok(())
    };
    let mut analysis = plugin
        .start_document(DocumentInfo {
            len: zip.len,
            cursor: 0,
        })
        .unwrap();
    let first = analysis.run(&canceled, &mut reader).unwrap();
    assert!(first.view[0].text.ends_with("file-000"));
    let count = first.view.len();
    assert_eq!(
        first.message,
        Some(format!("1-{count} of 600 entries; n and p change the page"))
    );
    assert!(analysis.event(press(0, 'n')));
    let second = analysis.run(&canceled, &mut reader).unwrap();
    assert!(second.view[0].text.ends_with(&format!("file-{count:03}")));
    assert!(analysis.event(press(0, 'p')));
    assert_eq!(analysis.run(&canceled, &mut reader).unwrap(), first);
    let mut last = first;
    for _ in 0..8 {
        assert!(analysis.event(press(0, 'n')));
        last = analysis.run(&canceled, &mut reader).unwrap();
    }
    assert!(last.view.last().unwrap().text.ends_with("file-599"));
}

#[test]
fn the_zip_example_survives_damaged_archives() {
    let plugin = load(ZIP, &manifest(Input::Document, false)).unwrap();
    let run = |bytes: &[u8]| {
        plugin
            .start_document(DocumentInfo {
                len: bytes.len() as u64,
                cursor: 0,
            })
            .unwrap()
            .run(&AtomicBool::new(false), &mut |offset, out| {
                let offset = offset as usize;
                out.copy_from_slice(&bytes[offset..offset + out.len()]);
                Ok(())
            })
            .unwrap()
    };
    for bytes in [&b"P"[..], &[0; 100], b"PK\x05\x06"] {
        assert_eq!(
            run(bytes).message.as_deref(),
            Some("No ZIP end record at the end of the file")
        );
    }
    // An empty archive, and one whose directory offset points past the file.
    let mut empty = b"PK\x05\x06".to_vec();
    empty.resize(22, 0);
    assert_eq!(run(&empty).message.as_deref(), Some("No entries"));
    empty[16] = 9;
    assert!(run(&empty).message.unwrap().starts_with("No ZIP"));

    // One stored entry. Any single changed byte yields a valid report.
    let mut zip = b"PK\x03\x04".to_vec();
    zip.resize(30, 0);
    let directory = zip.len();
    zip.extend(b"PK\x01\x02");
    zip.resize(directory + 28, 0);
    zip.extend([1, 0]);
    zip.resize(directory + 46, 0);
    zip.push(b'a');
    let size = zip.len() - directory;
    zip.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
    zip.extend((size as u32).to_le_bytes());
    zip.extend((directory as u32).to_le_bytes());
    zip.extend([0, 0]);
    assert!(run(&zip).view[0].text.ends_with("stored     a"));
    for index in 0..zip.len() {
        for value in [0, 1, 0x7f, 0xff] {
            let mut damaged = zip.clone();
            damaged[index] = value;
            run(&damaged);
        }
    }
}

const SAME: &[u8] = include_bytes!("../../../examples/plugins/same-bytes/same-bytes.hxe");

fn same_manifest() -> AnalysisManifest {
    let Descriptor::Analysis(manifest) = Descriptor::parse(include_str!(
        "../../../examples/plugins/same-bytes/same-bytes.manifest"
    ))
    .unwrap() else {
        panic!("expected the same-bytes manifest");
    };
    *manifest
}

fn manifest(input: Input, edits: bool) -> AnalysisManifest {
    AnalysisManifest {
        id: "follow".into(),
        name: "Follow".into(),
        version: "1.0".into(),
        identity: hiewbie_core::extensions::ArtifactIdentity::default(),
        input,
        formats: Vec::new(),
        names: false,
        image: false,
        view: false,
        edits: edits.then_some(EditCapability::Overwrite),
        storage: false,
        output: None,
        long: false,
        provides: None,
        uses: Vec::new(),
        origins: Vec::new(),
        programs: Vec::new(),
        links: Vec::new(),
        modified_time: false,
        actions: Vec::new(),
        arguments: Vec::new(),
        integration: None,
        help: Vec::new(),
        contributions: Default::default(),
    }
}

fn editor(bytes: Vec<u8>) -> hiewbie_core::Editor<hiewbie_core::MemorySource> {
    let document = hiewbie_core::Document::new(hiewbie_core::MemorySource::new(bytes));
    let mut editor = hiewbie_core::Editor::new(document, false);
    editor
        .dispatch(hiewbie_core::Command::SetMode(hiewbie_core::ViewMode::Hex))
        .unwrap();
    editor
}

fn go(editor: &mut hiewbie_core::Editor<hiewbie_core::MemorySource>, offset: u64) {
    editor
        .dispatch(hiewbie_core::Command::Goto(hiewbie_core::FileOffset::new(
            offset,
        )))
        .unwrap();
}

/// Step until the run for the current position ends.
fn settle(
    follower: &mut Follower,
    plugin: &Plugin,
    editor: &mut hiewbie_core::Editor<hiewbie_core::MemorySource>,
) -> FollowStep {
    loop {
        match follower.step(plugin, std::iter::empty(), editor) {
            FollowStep::Running => {}
            step => return step,
        }
    }
}

#[test]
fn a_follower_marks_the_current_position_and_rests() {
    let mut bytes = vec![0; 0x1_0000];
    for offset in [0x100, 0x200, 0x9000] {
        bytes[offset..offset + 4].copy_from_slice(b"ABCD");
    }
    bytes[0x300..0x304].copy_from_slice(b"WXYZ");
    bytes[0x400..0x404].copy_from_slice(b"WXYZ");
    let manifest = same_manifest();
    let plugin = load(SAME, &manifest).unwrap();
    let mut editor = editor(bytes);
    let mut follower = Follower::new(manifest).unwrap();
    let marked = |editor: &hiewbie_core::Editor<_>, offset| {
        editor.extension_mark(hiewbie_core::FileOffset::new(offset))
    };

    go(&mut editor, 0x200);
    assert!(follower.is_pending(&editor));
    assert_eq!(
        settle(&mut follower, &plugin, &mut editor),
        FollowStep::Changed
    );
    // 0x9000 is more than 32 KiB away, and the bytes at the cursor are not a
    // copy of themselves.
    assert!(marked(&editor, 0x100) && marked(&editor, 0x103));
    assert!(!marked(&editor, 0x200) && !marked(&editor, 0x9000));
    assert!(!follower.is_pending(&editor));
    assert_eq!(
        follower.step(&plugin, std::iter::empty(), &mut editor),
        FollowStep::Idle
    );

    // A new position replaces the marks, and an edit hides them at once.
    go(&mut editor, 0x300);
    assert!(follower.is_pending(&editor));
    assert_eq!(
        settle(&mut follower, &plugin, &mut editor),
        FollowStep::Changed
    );
    assert!(marked(&editor, 0x400) && !marked(&editor, 0x100));
    editor.dispatch(hiewbie_core::Command::BeginEdit).unwrap();
    assert!(!follower.is_pending(&editor));
    assert_eq!(
        follower.step(&plugin, std::iter::empty(), &mut editor),
        FollowStep::Idle
    );
    assert!(!marked(&editor, 0x400));
    assert!(!editor.document().is_dirty());
}

#[test]
fn a_follower_drops_an_unfinished_run_when_the_cursor_moves() {
    let plugin = Guest::spin().load().unwrap();
    let mut editor = editor(vec![0xcc; 64]);
    let mut follower = Follower::new(manifest(Input::Window, false)).unwrap();
    // Each position starts with a full deadline, however often it moves.
    for offset in 0..3 {
        go(&mut editor, offset);
        assert_eq!(
            follower.step(&plugin, std::iter::empty(), &mut editor),
            FollowStep::Running
        );
        follower.add_time(MAX_RUN_TIME * 3 / 4);
    }
    assert_eq!(
        follower.step(&plugin, std::iter::empty(), &mut editor),
        FollowStep::Running
    );
    follower.add_time(MAX_RUN_TIME * 3 / 4);
    assert_eq!(
        follower.step(&plugin, std::iter::empty(), &mut editor),
        FollowStep::Failed(Rejection::Deadline(MAX_RUN_TIME).to_string())
    );
}

#[test]
fn a_follower_only_takes_modules_that_need_no_answer() {
    assert!(Follower::supports(&manifest(Input::Window, false)));
    assert!(Follower::supports(&manifest(Input::Document, false)));
    assert!(Follower::new(manifest(Input::Window, true)).is_err());
    assert!(Follower::new(manifest(Input::Block, false)).is_err());
    let storage = AnalysisManifest {
        storage: true,
        ..manifest(Input::Window, false)
    };
    assert!(!Follower::supports(&storage));
    let long = AnalysisManifest {
        long: true,
        ..manifest(Input::Document, false)
    };
    assert!(!Follower::supports(&long));

    // A position without input clears the marks and keeps following.
    let plugin = Guest::report("F 0 1 here\n").load().unwrap();
    let mut editor = editor(Vec::new());
    let mut follower = Follower::new(manifest(Input::Window, false)).unwrap();
    assert_eq!(
        settle(&mut follower, &plugin, &mut editor),
        FollowStep::Changed
    );
    assert!(!editor.extension_mark(hiewbie_core::FileOffset::new(0)));
    assert!(!follower.is_pending(&editor));
}

const LOAD: [u8; 2] = [0x10, 0];
const STORE: [u8; 2] = [0x10, 1];

impl Guest {
    /// A module with private data. `LOAD` and `STORE` call its imports.
    fn storing(body: &[u8]) -> Self {
        Self {
            imports: vec![("hiewbie", "load", 3), ("hiewbie", "store", 6)],
            manifest_storage: true,
            ..Self::analyze(body)
        }
    }
}

/// Load into `INPUT`, change the first byte to `marker`, and store `len` bytes.
fn load_and_store(marker: i32, len: i32) -> Vec<u8> {
    let mut body = [i32_const(INPUT), i32_const(16), LOAD.to_vec(), vec![0x1a]].concat();
    body.extend([i32_const(INPUT), i32_const(marker), vec![0x3a, 0, 0]].concat());
    body.extend([i32_const(INPUT), i32_const(len), STORE.to_vec()].concat());
    body
}

#[test]
fn private_data_comes_back_only_from_a_call_that_succeeded() {
    let run = |guest: &Guest, state: &[u8]| {
        guest
            .load()
            .unwrap()
            .start(&[0; 4], Access::Read)
            .unwrap()
            .with_state(state.to_vec())
            .run(&AtomicBool::new(false), &mut no_document)
    };
    let ok = Guest::storing(&[load_and_store(7, 4), i32_const(0)].concat());
    assert_eq!(run(&ok, b"").unwrap().stored, Some(vec![7, 0, 0, 0]));
    // The guest sees what the host kept, and equal data is not reported.
    assert_eq!(run(&ok, b"abcd").unwrap().stored, Some(b"\x07bcd".to_vec()));
    assert_eq!(run(&ok, b"\x07bcd").unwrap().stored, None);
    // Storing nothing removes the data.
    let clear = Guest::storing(&[load_and_store(7, 0), i32_const(0)].concat());
    assert_eq!(run(&clear, b"abcd").unwrap().stored, Some(Vec::new()));

    // `load` returns the whole length although only 16 bytes fit.
    let mut body = [i32_const(0), i32_const(16), LOAD.to_vec()].concat();
    body.extend([i32_const(40), vec![0x47, 0x04, 0x40, 0, 0x0b], i32_const(0)].concat());
    assert_eq!(run(&Guest::storing(&body), &[1; 40]).unwrap().stored, None);

    // A call that traps or returns a bad report stores nothing.
    let trap = Guest::storing(&[load_and_store(7, 4), vec![0]].concat());
    assert_eq!(run(&trap, b""), Err(Rejection::Trap));
    let bad = Guest::storing(&[load_and_store(7, 4), i32_const(-1)].concat());
    assert!(matches!(run(&bad, b""), Err(Rejection::Output(_))));
}

#[test]
fn private_data_is_bounded_and_needs_its_declaration() {
    let run = |body: &[u8]| Guest::storing(body).run(&[0; 4]);
    let store = |from: i32, len: i32| {
        [
            i32_const(from),
            i32_const(len),
            STORE.to_vec(),
            i32_const(0),
        ]
        .concat()
    };
    assert_eq!(
        run(&store(0, MAX_STATE_BYTES as i32)).unwrap().stored,
        Some(vec![0; MAX_STATE_BYTES])
    );
    assert_eq!(
        run(&store(0, MAX_STATE_BYTES as i32 + 1)),
        Err(Rejection::StateSize)
    );
    for (from, len) in [(0, -1), (-1, 1), (64 * 1024 - 1, 2)] {
        assert_eq!(run(&store(from, len)), Err(Rejection::MemoryLimit));
    }
    // Each copy costs fuel by its size, so a loop ends at the budget.
    let mut body = vec![0x03, 0x40];
    body.extend(
        [
            i32_const(0),
            i32_const(MAX_STATE_BYTES as i32),
            STORE.to_vec(),
        ]
        .concat(),
    );
    body.extend([0x0c, 0, 0x0b, 0]);
    assert_eq!(run(&body), Err(Rejection::Fuel));

    let undeclared = Guest {
        manifest_storage: false,
        ..Guest::storing(&i32_const(0))
    };
    let message = undeclared.load().err().unwrap().to_string();
    assert!(message.contains("needs storage=private"), "{message}");
    let unused = Guest {
        manifest_storage: true,
        ..Guest::returning(0)
    };
    let message = unused.load().err().unwrap().to_string();
    assert!(
        message.contains("hiewbie.load or hiewbie.store"),
        "{message}"
    );
}

const HEADERS: &[u8] = include_bytes!("../../../examples/plugins/mz-header/mz-header.hxe");

#[test]
fn the_header_example_remembers_its_folded_sections() {
    let plugin = Plugin::load_validated(
        HEADERS,
        &AnalysisManifest {
            storage: true,
            actions: actions(&["F5", "F6"]),
            ..manifest(Input::Window, false)
        },
    )
    .unwrap();
    let mut input = vec![0; 0x100];
    input[..2].copy_from_slice(b"MZ");
    input[0x3c] = 0x80;
    input[0x80..0x84].copy_from_slice(b"PE\0\0");
    let canceled = AtomicBool::new(false);
    let start = |state: &[u8]| {
        plugin
            .start(&input, Access::Read)
            .unwrap()
            .with_state(state.to_vec())
    };

    let mut first = start(b"");
    let open = first.run(&canceled, &mut no_document).unwrap();
    assert_eq!(
        (open.view[0].text.as_str(), open.stored),
        ("- DOS header", None)
    );
    assert!(first.event(press(0, ' ')));
    let folded = first.run(&canceled, &mut no_document).unwrap();
    assert_eq!(folded.view[0].text, "+ DOS header");
    let state = folded.stored.unwrap();

    // The next run starts folded and has nothing new to store. A key that
    // changes nothing stores nothing either.
    let mut second = start(&state);
    let again = second.run(&canceled, &mut no_document).unwrap();
    assert_eq!((again.view, again.stored), (folded.view, None));
    assert!(second.event(press(0, 'x')));
    assert_eq!(
        second.run(&canceled, &mut no_document).unwrap().stored,
        None
    );
    assert!(second.event(press(0, ' ')));
    let open = second.run(&canceled, &mut no_document).unwrap();
    assert_eq!(open.view[0].text, "- DOS header");
    assert!(open.stored.is_some());

    // F5 folds both sections and F6 unfolds both, wherever the selection is.
    for (name, mark, rows) in [("F5", "+ ", 3), ("F6", "- ", 31)] {
        let key = ActionKey::parse(name).unwrap();
        assert!(second.event(ViewEvent {
            key: ViewKey::Action(key),
            ..press(2, ' ')
        }));
        let all = second.run(&canceled, &mut no_document).unwrap();
        let titles = all.view.iter().filter(|row| row.text.starts_with(mark));
        assert_eq!((titles.count(), all.view.len()), (2, rows), "{name}");
        assert_eq!(all.unavailable[0].0, key);
    }

    // Data this version does not know is ignored.
    for state in [&b"\xff"[..], b"garbage from another version"] {
        let report = start(state).run(&canceled, &mut no_document).unwrap();
        assert_eq!(report.view[0].text, "- DOS header");
    }
}

const EMIT: [u8; 2] = [0x10, 0];

impl Guest {
    /// A module that derives output. `EMIT` calls its import.
    fn emitting(kind: OutputKind, body: &[u8]) -> Self {
        Self {
            imports: vec![("hiewbie", "emit", 6)],
            manifest_output: Some(kind),
            ..Self::analyze(body)
        }
    }
}

fn emit(from: i32, len: i32) -> Vec<u8> {
    [i32_const(from), i32_const(len), EMIT.to_vec()].concat()
}

#[test]
fn derived_output_is_complete_or_absent() {
    let run = |kind, body: &[u8], input: &[u8]| Guest::emitting(kind, body).run(input);
    let twice = [emit(INPUT, 4), emit(INPUT + 1, 2), i32_const(0)].concat();
    assert_eq!(
        run(OutputKind::Text, &twice, b"ab\xc3\xa9").unwrap_err(),
        Rejection::Output("the text output is not UTF-8 or contains a NUL")
    );
    assert_eq!(
        run(OutputKind::Text, &twice, b"abcd").unwrap().derived,
        Some(b"abcdbc".to_vec())
    );
    // A character may be split between two calls.
    let split = [emit(INPUT, 3), emit(INPUT + 3, 1), i32_const(0)].concat();
    assert_eq!(
        run(OutputKind::Text, &split, b"ab\xc3\xa9")
            .unwrap()
            .derived,
        Some(b"ab\xc3\xa9".to_vec())
    );
    assert!(run(OutputKind::Text, &split, b"a\0bc").is_err());
    assert_eq!(
        run(OutputKind::Bytes, &split, b"a\0\xffc").unwrap().derived,
        Some(b"a\0\xffc".to_vec())
    );
    // No output and empty output are the same.
    for body in [i32_const(0), [emit(INPUT, 0), i32_const(0)].concat()] {
        assert_eq!(
            run(OutputKind::Bytes, &body, b"abcd").unwrap().derived,
            None
        );
    }
    // A call that traps or returns a bad report derives nothing.
    let trap = [emit(INPUT, 4), vec![0]].concat();
    assert_eq!(run(OutputKind::Bytes, &trap, b"abcd"), Err(Rejection::Trap));
    let bad = [emit(INPUT, 4), i32_const(-1)].concat();
    assert!(matches!(
        run(OutputKind::Bytes, &bad, b"abcd"),
        Err(Rejection::Output(_))
    ));
}

#[test]
fn derived_output_is_bounded_and_needs_its_declaration() {
    // 64 KiB a call: the last call of 257 passes the 16 MiB limit.
    let calls = |count: usize| {
        let mut body = emit(0, 64 * 1024).repeat(count);
        body.extend(i32_const(0));
        Guest::emitting(OutputKind::Bytes, &body).run(&[1; 4])
    };
    assert_eq!(MAX_DERIVED_BYTES, 256 * 64 * 1024);
    assert_eq!(
        calls(256).unwrap().derived.unwrap().len(),
        MAX_DERIVED_BYTES
    );
    assert_eq!(calls(257), Err(Rejection::DerivedSize));
    for (from, len) in [(0, -1), (-1, 1), (64 * 1024 - 1, 2)] {
        let body = [emit(from, len), i32_const(0)].concat();
        assert_eq!(
            Guest::emitting(OutputKind::Bytes, &body).run(&[0; 4]),
            Err(Rejection::MemoryLimit)
        );
    }

    let undeclared = Guest {
        manifest_output: None,
        ..Guest::emitting(OutputKind::Text, &i32_const(0))
    };
    let message = undeclared.load().err().unwrap().to_string();
    assert!(message.contains("needs output=text"), "{message}");
    let unused = Guest {
        manifest_output: Some(OutputKind::Text),
        ..Guest::returning(0)
    };
    let message = unused.load().err().unwrap().to_string();
    assert!(message.contains("imports hiewbie.emit"), "{message}");
}

impl Guest {
    fn resizing(body: &[u8]) -> Self {
        Self {
            imports: vec![("hiewbie", "replace", 8)],
            manifest_edits: Some(EditCapability::Resize),
            ..Self::analyze(body)
        }
    }
}

fn replace(offset: i64, removed: i64, from: i32, len: i32) -> Vec<u8> {
    [
        i64_const(offset),
        i64_const(removed),
        i32_const(from),
        i32_const(len),
        vec![0x10, 0],
    ]
    .concat()
}

#[test]
fn replaced_ranges_come_back_in_order_from_a_call_that_succeeded() {
    let run = |body: &[u8], input: &[u8]| Guest::resizing(body).run(input);
    let range = |offset: u64, removed: u64, bytes: &[u8]| LiteralReplacement {
        offset: FileOffset::new(offset),
        removed,
        bytes: bytes.to_vec(),
    };
    let body = [
        replace(0, 2, INPUT, 1),
        replace(2, 0, INPUT + 1, 3),
        // An insertion right after the last byte.
        replace(4, 0, INPUT, 2),
        i32_const(0),
    ]
    .concat();
    assert_eq!(
        run(&body, b"abcd").unwrap().edited,
        Some(Edited::Ranges(vec![
            range(0, 2, b"a"),
            range(2, 0, b"bcd"),
            range(4, 0, b"ab"),
        ]))
    );
    // The host copies at once, and a changed input buffer proposes nothing.
    let store = |value| [i32_const(INPUT), i32_const(value), vec![0x3a, 0, 0]].concat();
    let body = [
        replace(0, 1, INPUT, 1),
        store(0x7a),
        replace(1, 1, INPUT, 1),
        i32_const(0),
    ]
    .concat();
    assert_eq!(
        run(&body, b"abcd").unwrap().edited,
        Some(Edited::Ranges(vec![range(0, 1, b"a"), range(1, 1, b"z")]))
    );
    let only_store = [store(0x7a), i32_const(0)].concat();
    assert_eq!(run(&only_store, b"abcd").unwrap().edited, None);

    // A call that traps or returns a bad report proposes nothing.
    let trap = [replace(0, 1, INPUT, 0), vec![0]].concat();
    assert_eq!(run(&trap, b"abcd"), Err(Rejection::Trap));
    for (first, second) in [
        // Outside the input.
        ((0, 5), None),
        ((5, 0), None),
        ((-1, 0), None),
        ((0, -1), None),
        ((i64::MAX, i64::MAX), None),
        // Overlapping, out of order, or at the same offset.
        ((0, 2), Some((1, 1))),
        ((2, 0), Some((1, 0))),
        ((1, 0), Some((1, 1))),
    ] {
        let mut body = replace(first.0, first.1, INPUT, 0);
        if let Some((offset, removed)) = second {
            body.extend(replace(offset, removed, INPUT, 0));
        }
        body.extend(i32_const(0));
        assert_eq!(
            run(&body, b"abcd"),
            Err(Rejection::Output(
                "replaced ranges must be inside the input, in order, and apart"
            )),
            "{first:?} {second:?}"
        );
    }
}

/// A module that sets a flag and then computes a checksum needs its own bytes.
#[test]
fn a_document_module_reads_the_bytes_it_has_replaced() {
    let replace = |offset, removed, from, len| {
        let mut call = replace(offset, removed, from, len);
        *call.last_mut().unwrap() = 3;
        call
    };
    let read = |offset, to, len| {
        let call = [i64_const(offset), i32_const(to), i32_const(len)].concat();
        [call, READ.to_vec(), vec![0x1a]].concat()
    };
    let body = [
        read(100, INPUT, 8),
        replace(99, 2, 0, 2),
        replace(103, 2, 1, 2),
        // Of another length, so the document as it is has no place for it.
        replace(106, 1, 0, 3),
        read(100, INPUT + 8, 8),
        replace(200, 16, INPUT, 16),
        i32_const(0),
    ]
    .concat();
    let mut guest = Guest::document(&body);
    guest.imports.push(("hiewbie", "replace", 8));
    guest.manifest_edits = Some(EditCapability::Resize);
    guest.data = b"WXYZ".to_vec();
    let document = DocumentInfo {
        len: 300,
        cursor: 0,
    };
    let report = guest
        .read_document(document, &mut |offset, out| {
            for (at, byte) in (offset..).zip(out) {
                *byte = b'a' + (at - 100) as u8;
            }
            Ok(())
        })
        .unwrap();
    let Some(Edited::Ranges(ranges)) = report.edited else {
        panic!("expected ranges");
    };
    assert_eq!(ranges.len(), 4);
    assert_eq!(ranges[3].bytes, *b"abcdefghXbcXYfgh");
}

#[test]
fn replaced_ranges_are_bounded_and_need_their_declaration() {
    let run = |count: usize, len: usize| {
        let mut body: Vec<u8> = (0..count)
            .flat_map(|index| replace(index as i64, 1, 0, len as i32))
            .collect();
        body.extend(i32_const(0));
        Guest {
            memory: (2, Some(2)),
            ..Guest::resizing(&body)
        }
        .run(&[0; 1024])
    };
    assert!(run(MAX_REPLACED_RANGES, 0).is_ok());
    assert_eq!(
        run(MAX_REPLACED_RANGES + 1, 0),
        Err(Rejection::ReplacementSize)
    );
    assert_eq!(MAX_REPLACEMENT_BYTES, 16 * MAX_EDIT_BYTES);
    assert!(run(16, MAX_EDIT_BYTES).is_ok());
    assert_eq!(run(17, MAX_EDIT_BYTES), Err(Rejection::ReplacementSize));
    assert_eq!(run(1, MAX_EDIT_BYTES + 1), Err(Rejection::ReplacementSize));

    // The module alone decides which capability its manifest can name, so a
    // saved decision for its hash never covers the other one.
    let undeclared = Guest {
        manifest_edits: Some(EditCapability::Overwrite),
        ..Guest::resizing(&i32_const(0))
    };
    let message = undeclared.load().err().unwrap().to_string();
    assert!(message.contains("needs capability=resize"), "{message}");
    let unused = Guest {
        manifest_edits: Some(EditCapability::Resize),
        ..Guest::returning(0)
    };
    let message = unused.load().err().unwrap().to_string();
    assert!(message.contains("imports hiewbie.replace"), "{message}");
}

#[test]
fn an_event_cannot_replace_a_range() {
    let guest = Guest {
        imports: vec![("hiewbie", "replace", 8)],
        manifest_edits: Some(EditCapability::Resize),
        ..Guest::with_event([replace(0, 1, INPUT, 0), i32_const(14)].concat())
    };
    let plugin = guest.load().unwrap();
    let canceled = AtomicBool::new(false);
    let mut analysis = plugin.start(&[0xcc], Access::Read).unwrap();
    analysis.run(&canceled, &mut no_document).unwrap();
    assert!(analysis.event(press(0, ' ')));
    assert_eq!(
        analysis.run(&canceled, &mut no_document),
        Err(Rejection::Output("only the analysis may replace a range"))
    );
}

const HEX: &[u8] = include_bytes!("../../../examples/plugins/hex-to-bytes/hex-to-bytes.hxe");

#[test]
fn the_hex_example_replaces_the_text_with_its_bytes() {
    let plugin = Plugin::load_validated(
        HEX,
        &AnalysisManifest {
            edits: Some(EditCapability::Resize),
            ..manifest(Input::Block, false)
        },
    )
    .unwrap();
    let run = |input: &[u8]| {
        plugin
            .analyze(input, Access::Read, &AtomicBool::new(false))
            .unwrap()
    };
    let report = run(b"4d 5A\r\n9000");
    assert_eq!(report.message.unwrap(), "11 characters spell 4 bytes");
    assert_eq!(
        report.edited,
        Some(Edited::Ranges(vec![LiteralReplacement {
            offset: FileOffset::new(0),
            removed: 11,
            bytes: vec![0x4d, 0x5a, 0x90, 0],
        }]))
    );
    let report = run(b"4d 5g");
    assert_eq!(report.edited, None);
    assert_eq!(report.findings[0].offset, 4);
    for (input, message) in [
        (&b"4d5"[..], "The last byte has only one digit"),
        (b" \n", "The block has no digits"),
    ] {
        let report = run(input);
        assert_eq!(report.message.unwrap(), message);
        assert_eq!(report.edited, None);
    }
}

const C_ARRAY: &[u8] = include_bytes!("../../../examples/plugins/copy-as-c/copy-as-c.hxe");

#[test]
fn the_c_array_example_writes_every_byte_once() {
    let plugin = Plugin::load_validated(
        C_ARRAY,
        &AnalysisManifest {
            output: Some(OutputKind::Text),
            ..manifest(Input::Block, false)
        },
    )
    .unwrap();
    let text = |input: &[u8]| {
        let report = plugin
            .analyze(input, Access::Read, &AtomicBool::new(false))
            .unwrap();
        assert_eq!(
            report.message,
            Some(format!("{} bytes as a C array", input.len()))
        );
        String::from_utf8(report.derived.unwrap()).unwrap()
    };
    assert_eq!(
        text(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0xff]),
        "/* Generated by hiewbie copy-as-c. */\n\
         static const unsigned char data[13] = {\n    \
         0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b,\n    \
         0xff,\n};\n"
    );
    // A whole window needs many `emit` calls.
    let input: Vec<u8> = (0..64 * 1024).map(|index| (index * 7 / 8) as u8).collect();
    let text = text(&input);
    let parsed: Vec<u8> = text
        .lines()
        .skip(2)
        .flat_map(|line| line.split(','))
        .filter_map(|value| value.trim().strip_prefix("0x"))
        .map(|value| u8::from_str_radix(value, 16).unwrap())
        .collect();
    assert_eq!(parsed, input);
}

fn argument(id: &str, kind: ArgumentKind) -> Argument {
    Argument {
        id: id.into(),
        kind,
        label: id.into(),
        default: String::new(),
        choices: Vec::new(),
        optional: false,
    }
}

#[test]
fn arguments_are_copied_up_to_the_room_the_guest_gives() {
    const ARGUMENT: [u8; 2] = [0x10, 0];
    let run = |index: i32, to: i32, room: i32, values: &[&[u8]]| {
        let guest = Guest {
            imports: vec![("hiewbie", "argument", 7)],
            manifest_arguments: vec![argument("key", ArgumentKind::Hex)],
            data: b"V ....\n".to_vec(),
            // The report is the row above, with the copied bytes in it, or
            // nothing when the returned length is not four.
            ..Guest::analyze(
                &[
                    i32_const(index),
                    i32_const(to),
                    i32_const(room),
                    ARGUMENT.to_vec(),
                    i32_const(4),
                    vec![0x46],
                    i32_const(7),
                    vec![0x6c],
                ]
                .concat(),
            )
        };
        guest
            .load()
            .unwrap()
            .start(&[0], Access::Read)
            .unwrap()
            .with_arguments(values.iter().map(|value| value.to_vec()).collect())
            .run(&AtomicBool::new(false), &mut no_document)
            .map(|report| report.view.first().map(|row| row.text.clone()))
    };
    assert_eq!(run(0, 2, 4, &[b"wxyz"]), Ok(Some("wxyz".into())));
    // The guest learns the whole length even if it gave less room.
    assert_eq!(run(0, 2, 2, &[b"wxyz"]), Ok(Some("wx..".into())));
    assert_eq!(run(0, 2, 8, &[b"wx"]), Ok(None));
    assert_eq!(run(1, 2, 4, &[b"wxyz"]), Err(Rejection::Trap));
    assert_eq!(run(-1, 2, 4, &[b"wxyz"]), Err(Rejection::Trap));
    assert_eq!(run(0, 2, 4, &[]), Err(Rejection::Trap));
    assert_eq!(run(0, 2, -1, &[b"wxyz"]), Err(Rejection::MemoryLimit));
    assert_eq!(
        run(0, 64 * 1024 - 1, 4, &[b"wxyz"]),
        Err(Rejection::MemoryLimit)
    );
}

#[test]
fn a_large_file_is_read_in_parts() {
    let run = |index: i32, offset: i64, to: i32, room: i32| {
        let guest = Guest {
            imports: vec![("hiewbie", "read_argument", 9), ("hiewbie", "argument", 7)],
            manifest_arguments: vec![argument("other", ArgumentKind::LargeFile)],
            data: b"V .... ?\n".to_vec(),
            memory: (4, Some(4)),
            ..Guest::analyze(
                &[
                    // Keep the count, and show it as one digit.
                    i32_const(7),
                    i32_const(index),
                    i64_const(offset),
                    i32_const(to),
                    i32_const(room),
                    vec![0x10, 0],
                    i32_const(i32::from(b'0')),
                    vec![0x6a, 0x3a, 0, 0],
                    i32_const(9),
                ]
                .concat(),
            )
        };
        guest
            .load()
            .unwrap()
            .start(&[0], Access::Read)
            .unwrap()
            .with_arguments(vec![b"abcdefgh".to_vec(), vec![b'x'; 200 * 1024]])
            .run(&AtomicBool::new(false), &mut no_document)
            .map(|report| report.view[0].text.clone())
    };
    assert_eq!(run(0, 0, 2, 4), Ok("abcd 4".into()));
    assert_eq!(run(0, 5, 2, 4), Ok("fgh. 3".into()));
    // Past the end there is nothing to read, as in the document.
    for offset in [8, 9, i64::MAX] {
        assert_eq!(run(0, offset, 2, 4), Ok(".... 0".into()), "{offset}");
    }
    assert_eq!(run(2, 0, 2, 4), Err(Rejection::Trap));
    assert_eq!(run(-1, 0, 2, 4), Err(Rejection::Trap));
    for (offset, to, room) in [(-1, 2, 4), (0, 2, -1), (0, -1, 4), (0, 256 * 1024 - 1, 4)] {
        assert_eq!(run(0, offset, to, room), Err(Rejection::MemoryLimit));
    }
    // One call returns at most 64 KiB: the digit is the low byte of the
    // count, which is zero for 0x10000.
    assert_eq!(run(1, 1, 4096, 64 * 1024 + 5), Ok(".... 0".into()));
}

#[test]
fn the_manifest_and_the_module_agree_about_arguments() {
    let undeclared = Guest {
        imports: vec![("hiewbie", "argument", 7)],
        ..Guest::returning(0)
    };
    let message = undeclared.load().err().unwrap().to_string();
    assert!(message.contains("needs argument= lines"), "{message}");
    let unused = Guest {
        manifest_arguments: vec![argument("key", ArgumentKind::Text)],
        ..Guest::returning(0)
    };
    let message = unused.load().err().unwrap().to_string();
    assert!(message.contains("imports hiewbie.argument"), "{message}");

    // Only a module that can read in parts may ask for a large file.
    let parts = |imports, kind| {
        let guest = Guest {
            imports,
            manifest_arguments: vec![argument("other", kind)],
            ..Guest::returning(0)
        };
        guest.load().map(|_| ()).map_err(|error| error.to_string())
    };
    let whole = ("hiewbie", "argument", 7);
    let in_parts = ("hiewbie", "read_argument", 9);
    assert_eq!(
        parts(vec![whole, in_parts], ArgumentKind::LargeFile),
        Ok(())
    );
    let message = parts(vec![whole], ArgumentKind::LargeFile).unwrap_err();
    assert!(
        message.contains("imports hiewbie.read_argument"),
        "{message}"
    );
    let message = parts(vec![whole, in_parts], ArgumentKind::File).unwrap_err();
    assert!(message.contains("with large-file"), "{message}");
}

const DWORDS: &[u8] =
    include_bytes!("../../../examples/plugins/dwords-in-range/dwords-in-range.hxe");

#[test]
fn the_dword_example_reports_values_between_two_arguments() {
    let manifest = AnalysisManifest {
        arguments: vec![
            argument("low", ArgumentKind::Number),
            argument("high", ArgumentKind::Number),
        ],
        ..manifest(Input::Window, false)
    };
    let plugin = load(DWORDS, &manifest).unwrap();
    let run = |bytes: Vec<u8>, low: &str, high: &str| {
        let mut editor = editor(bytes);
        let given = Given {
            arguments: manifest
                .argument_values(&[low.into(), high.into()], &mut |_, _, _| unreachable!())
                .unwrap(),
            ..Given::default()
        };
        start(&plugin, &manifest, &mut editor, given)
            .unwrap()
            .analysis
            .run(&AtomicBool::new(false), &mut no_document)
            .unwrap()
    };
    // At any alignment, with both ends of the range included.
    let mut bytes = vec![0xff; 64];
    for (offset, value) in [(1, 0x40_1000_u32), (9, 0x40_1fff), (20, 0x40_2000)] {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    let report = run(bytes.clone(), "401000", "4202495t");
    let found: Vec<_> = report
        .findings
        .iter()
        .map(|finding| (finding.offset, finding.len, finding.label.as_str()))
        .collect();
    assert_eq!(found, [(1, 4, "dword 00401000"), (9, 4, "dword 00401FFF")]);
    assert_eq!(report.message.unwrap(), "2 dwords in the range");
    let swapped = run(bytes, "402000", "401000");
    assert!(swapped.findings.is_empty());
    assert!(swapped.message.unwrap().contains("above the highest"));
    let many = run(vec![0; 64 * 1024], "0", "0");
    assert_eq!(many.findings.len(), 256);
    assert_eq!(
        many.message.unwrap(),
        "65533 dwords in the range; the list has the first 256"
    );

    // A host cannot start the module without its values, and following the
    // cursor would have to ask for them.
    let mut editor = editor(vec![0; 4]);
    let error = start(&plugin, &manifest, &mut editor, Given::default())
        .err()
        .unwrap();
    assert!(error.to_string().contains("enter its values first"));
    assert!(!Follower::supports(&manifest));
}

#[test]
fn texts_are_copied_from_any_position_and_only_with_their_declaration() {
    for import in ["names", "image"] {
        check_text_import(import);
    }
}

/// The guest reads the names and what the host knows about the file alike.
fn check_text_import(import: &'static str) {
    let declared = Guest {
        imports: vec![("hiewbie", import, 7)],
        manifest_names: import == "names",
        manifest_image: import == "image",
        ..Guest::returning(0)
    };
    let run = |from: i32, to: i32, room: i32, text: &str| {
        let guest = Guest {
            imports: declared.imports.clone(),
            manifest_names: declared.manifest_names,
            manifest_image: declared.manifest_image,
            data: b"V ....\n".to_vec(),
            // The report is the row above, with the copied bytes in it, or
            // nothing when the returned length is not six.
            ..Guest::analyze(
                &[
                    i32_const(from),
                    i32_const(to),
                    i32_const(room),
                    vec![0x10, 0],
                    i32_const(6),
                    vec![0x46],
                    i32_const(7),
                    vec![0x6c],
                ]
                .concat(),
            )
        };
        let analysis = guest.load().unwrap().start(&[0], Access::Read).unwrap();
        let mut analysis = match import {
            "names" => analysis.with_names(text.into()).with_image("no".into()),
            _ => analysis.with_image(text.into()).with_names("no".into()),
        };
        analysis
            .run(&AtomicBool::new(false), &mut no_document)
            .map(|report| report.view.first().map(|row| row.text.clone()))
    };
    // The guest learns the whole length, wherever it starts to read.
    assert_eq!(run(0, 2, 4, "abcdef"), Ok(Some("abcd".into())));
    assert_eq!(run(4, 2, 4, "abcdef"), Ok(Some("ef..".into())));
    assert_eq!(run(6, 2, 4, "abcdef"), Ok(Some("....".into())));
    assert_eq!(run(i32::MAX, 2, 4, "abcdef"), Ok(Some("....".into())));
    assert_eq!(run(0, 2, 4, "abc"), Ok(None));
    assert_eq!(run(-1, 2, 4, "abcdef"), Err(Rejection::MemoryLimit));
    assert_eq!(run(0, 2, -1, "abcdef"), Err(Rejection::MemoryLimit));
    assert_eq!(
        run(0, 64 * 1024 - 1, 4, "abcdef"),
        Err(Rejection::MemoryLimit)
    );

    let undeclared = Guest {
        imports: vec![("hiewbie", import, 7)],
        ..Guest::returning(0)
    };
    let message = undeclared.load().err().unwrap().to_string();
    assert!(
        message.contains(&format!("needs reads={import}")),
        "{message}"
    );
    let unused = Guest {
        imports: Vec::new(),
        ..declared
    };
    let message = unused.load().err().unwrap().to_string();
    assert!(
        message.contains(&format!("imports hiewbie.{import}")),
        "{message}"
    );
}

const HEADER: &[u8] =
    include_bytes!("../../../examples/plugins/names-to-header/names-to-header.hxe");

#[test]
fn the_header_example_writes_the_names_as_identifiers() {
    use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};

    let manifest = AnalysisManifest {
        names: true,
        output: Some(OutputKind::Text),
        ..manifest(Input::Document, false)
    };
    let plugin = load(HEADER, &manifest).unwrap();
    let mut editor = editor(vec![0; 64]);
    let run = |editor: &mut hiewbie_core::Editor<hiewbie_core::MemorySource>| {
        let mut analysis = start(&plugin, &manifest, editor, Given::default())
            .unwrap()
            .analysis;
        analysis
            .run(&AtomicBool::new(false), &mut no_document)
            .unwrap()
    };
    let report = run(&mut editor);
    assert!(report.message.unwrap().starts_with("The file has no names"));
    assert_eq!(report.derived, None);

    for (offset, kind, text) in [
        (0x1f, TextAnnotation::Name, "->Notify<+>"),
        (4, TextAnnotation::Name, "2nd caf\u{e9}"),
        (4, TextAnnotation::Comment, "not a name"),
    ] {
        editor
            .dispatch(hiewbie_core::Command::Goto(FileOffset::new(offset)))
            .unwrap();
        editor
            .dispatch(hiewbie_core::Command::SetAnnotationText {
                kind,
                domain: AnnotationDomain::File,
                text: AnnotationText::new(text).unwrap(),
                id: None,
            })
            .unwrap();
    }
    let report = run(&mut editor);
    assert_eq!(report.message.unwrap(), "2 names as a C header");
    assert_eq!(
        String::from_utf8(report.derived.unwrap()).unwrap(),
        "/* Names from hiewbie, for a file of 64 bytes. */\n\
         #define _2nd_caf_ 0x4 /* file offset */\n\
         #define __Notify___ 0x1f /* file offset */\n"
    );

    // The longest list that an editor can have.
    use hiewbie_core::annotations::name_transfer::{ImportChoice, NameFormat, parse};
    use hiewbie_core::annotations::{MAX_ANNOTATION_TEXT, MAX_ANNOTATIONS};
    let name = "n".repeat(MAX_ANNOTATION_TEXT);
    let rows: String = (0..MAX_ANNOTATIONS)
        .map(|offset| format!(" {offset:08X}  {name}\r\n"))
        .collect();
    let mut editor = self::editor(vec![0; MAX_ANNOTATIONS]);
    let imported = parse(rows.as_bytes(), NameFormat::Namet).unwrap();
    let preview = editor.preview_name_transfer(imported).unwrap();
    editor
        .apply_name_transfer(&preview, ImportChoice::Merge)
        .unwrap();
    let report = run(&mut editor);
    assert_eq!(report.message.unwrap(), "16384 names as a C header");
    let derived = String::from_utf8(report.derived.unwrap()).unwrap();
    assert_eq!(derived.lines().count(), 1 + MAX_ANNOTATIONS);
    let last = format!("#define {name} 0x3fff /* file offset */");
    assert_eq!(derived.lines().last(), Some(&*last));
}

const SECTIONS: &[u8] =
    include_bytes!("../../../examples/plugins/section-entropy/section-entropy.hxe");

#[test]
fn the_section_example_gets_its_places_from_the_editor() {
    let manifest = AnalysisManifest {
        image: true,
        long: true,
        ..manifest(Input::Document, false)
    };
    let plugin = load(SECTIONS, &manifest).unwrap();
    let run = |bytes: Vec<u8>| {
        let mut editor = editor(bytes.clone());
        editor.set_file_name("a program with a long name that ends after the limit.exe");
        let mut analysis = start(&plugin, &manifest, &mut editor, Given::default())
            .unwrap()
            .analysis;
        analysis
            .run(&AtomicBool::new(false), &mut |offset, out: &mut [u8]| {
                let start = offset as usize;
                out.copy_from_slice(&bytes[start..start + out.len()]);
                Ok(())
            })
            .unwrap()
    };
    let report = run(b"no executable".to_vec());
    assert_eq!(
        report.message.unwrap(),
        "The editor knows no sections of this file"
    );
    assert!(report.view.is_empty());

    let report = run(elf_with_sections());
    assert_eq!(
        report.message.unwrap(),
        "1 of 3 sections have more than 7.50 bits per byte in a program with a long name that ends aft"
    );
    let rows: Vec<_> = report
        .view
        .iter()
        .map(|row| {
            let style = row.styles.first().map(|span| span.style);
            (row.text.as_str(), row.link, style)
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                ".packed              0000000000401000 00000100  8.00",
                Some((0x200, 0x100)),
                Some(RowStyle::Warning),
            ),
            (".bss                 0000000000402000 00000000", None, None,),
            (
                ".shstrtab                             0000001B  3.33",
                Some((0x300, 0x1b)),
                Some(RowStyle::Good),
            ),
        ]
    );
    assert_eq!(
        report.findings,
        [Finding {
            offset: 0x200,
            len: 0x100,
            label: ".packed has 8.00 bits per byte".into(),
            is_name: false,
            color: None,
        }]
    );
}

const LIBRARY: &[u8] =
    include_bytes!("../../../examples/plugins/library-symbols/library-symbols.hxe");

/// Members of a static library, each with a name that fits into the header.
fn library(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut file = b"!<arch>\n".to_vec();
    for (name, data) in members {
        let size = data.len();
        file.extend(format!("{name:<48}{size:<10}`\n").bytes());
        file.extend(*data);
        file.resize(file.len().next_multiple_of(2), b'\n');
    }
    file
}

#[test]
fn the_library_example_filters_its_symbols_with_a_value_of_the_view() {
    let manifest = AnalysisManifest {
        arguments: vec![argument("filter", ArgumentKind::Text)],
        actions: actions(&["F5"]),
        ..manifest(Input::Document, false)
    };
    let plugin = load(LIBRARY, &manifest).unwrap();
    let canceled = AtomicBool::new(false);
    let rows = |report: &Report| -> Vec<_> {
        let row = |row: &ViewRow| {
            let words: Vec<_> = row.text.split_whitespace().map(str::to_owned).collect();
            (words.join(" "), row.link)
        };
        report.view.iter().map(row).collect()
    };
    let open = |file: Vec<u8>| {
        let given = Given {
            arguments: vec![Vec::new()],
            ..Given::default()
        };
        let mut editor = editor(file.clone());
        let Started { mut analysis, .. } = start(&plugin, &manifest, &mut editor, given).unwrap();
        let report = analysis
            .run(&canceled, &mut |offset, out: &mut [u8]| {
                let at = offset as usize;
                out.copy_from_slice(&file[at..at + out.len()]);
                Ok(())
            })
            .unwrap();
        (report, analysis)
    };

    // The layout of GNU ar and of Microsoft LIB: 12 + 4 bytes of numbers.
    let table = |first: u32, second: u32| {
        let numbers = [3, first, first, second].map(u32::to_be_bytes).concat();
        [&numbers[..], b"alpha\0Beta\0?gamma@@YAXXZ\0"].concat()
    };
    let long: &[u8] = b"a_long_member_name.obj/\n";
    let members = |first, second| {
        library(&[
            ("/", &table(first, second)),
            ("//", long),
            ("one.obj/", b"1"),
            ("/0", b"2"),
        ])
    };
    let empty = members(0, 0);
    let place = |name: &str| {
        let header = format!("\n{name:<48}");
        let found = empty.windows(49).position(|part| part == header.as_bytes());
        found.unwrap() as u64 + 1
    };
    let (first, second) = (place("one.obj/"), place("/0"));
    let file = members(first as u32, second as u32);
    let (report, mut analysis) = open(file.clone());
    assert_eq!(report.message.as_deref(), Some("3 symbols"));
    let all = [
        ("alpha one.obj".to_owned(), Some((first, 60))),
        ("Beta one.obj".to_owned(), Some((first, 60))),
        (
            "?gamma@@YAXXZ a_long_member_name.obj".to_owned(),
            Some((second, 60)),
        ),
    ];
    assert_eq!(rows(&report), all);

    // The host puts the new value in place, and the key makes the module read it.
    let mut filter = |text: &[u8]| {
        analysis.set_argument(0, text.to_vec());
        assert!(analysis.event(ViewEvent {
            row: 0,
            column: 0,
            key: ViewKey::Action(ActionKey::parse("F5").unwrap()),
        }));
        analysis
            .run(&canceled, &mut |offset, out: &mut [u8]| {
                let at = offset as usize;
                out.copy_from_slice(&file[at..at + out.len()]);
                Ok(())
            })
            .unwrap()
    };
    let report = filter(b"BET");
    assert_eq!(report.message.as_deref(), Some("1 of 3 symbols"));
    assert_eq!(rows(&report), all[1..2]);
    let report = filter(b"nothing");
    assert_eq!(report.message.as_deref(), Some("0 of 3 symbols"));
    assert_eq!(report.view[0].text, "No symbol has this text in its name");
    assert_eq!(rows(&filter(b"")), all);

    // The layout of the ar of macOS, whose long names come before the data.
    let mut table = [16_u32, 0, 8, 6, 8, 12].map(u32::to_le_bytes).concat();
    table.extend(b"_main\0_exit\0");
    let data = [b"__.SYMDEF SORTED\0\0\0\0" as &[u8], &table].concat();
    let file = library(&[("#1/20", &data), ("#1/8", b"long.o\0\0code")]);
    let (report, _) = open(file);
    assert_eq!(report.message.as_deref(), Some("2 symbols"));
    assert_eq!(rows(&report)[0].0, "_main __.SYMDEF SORTED");

    // A damaged table stops the list and not the module.
    for (table, message) in [
        (&b"\0\0\0\x02\0\0\0\x08\0\0\0\x08one\0two"[..], "1 symbol;"),
        (b"\xff\xff\xff\xff\0\0\0\x08one\0", "0 symbols;"),
        (b"\0\0", "0 symbols;"),
    ] {
        let (report, _) = open(library(&[("/", table)]));
        let expected = format!("{message} the table is damaged or too long");
        assert_eq!(report.message.as_deref(), Some(expected.as_str()));
    }
    for file in [&b"!<arch>\n"[..], b"MZ"] {
        let (report, _) = open(file.to_vec());
        let message = report.message.unwrap();
        assert_eq!(message, "No static library with a table of symbols");
    }
}

const NM: &[u8] = include_bytes!("../../../examples/plugins/nm-names/nm-names.hxe");

#[test]
fn the_nm_example_names_the_places_of_its_list() {
    let manifest = AnalysisManifest {
        image: true,
        arguments: vec![argument("list", ArgumentKind::File)],
        ..manifest(Input::Document, false)
    };
    let plugin = load(NM, &manifest).unwrap();
    // A file of 0x500 bytes that is mapped at 0x400000 as a whole.
    let mut bytes = elf_with_sections();
    bytes[32] = 64;
    bytes[54] = 56;
    bytes[56] = 1;
    for (at, value) in [
        (64, 0x5_0000_0001_u64),
        (80, 0x40_0000),
        (96, 0x500),
        (104, 0x600),
    ] {
        bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }
    let mut editor = editor(bytes);
    let mut run = |list: &[u8]| {
        let given = Given {
            arguments: vec![list.to_vec()],
            ..Given::default()
        };
        let Started { mut analysis, .. } = start(&plugin, &manifest, &mut editor, given).unwrap();
        analysis
            .run(&AtomicBool::new(false), &mut no_document)
            .unwrap()
    };
    let report = run(
        b"0000000000400200 T _start\r\n                 U printf\n400201 operator new(int)\n\
          0x400202 T hex\n400203 T\n400204 T \xff\n400205 T a\x1bb\n\
          4004ff B \xce\xb2\n400500 B zero filled\n11111111111400200 T long\n",
    );
    assert_eq!(
        report.message.as_deref(),
        Some("4 names; 1 have no bytes in this file")
    );
    let names: Vec<_> = report
        .findings
        .iter()
        .map(|finding| (finding.offset, finding.len, finding.listed()))
        .collect();
    assert!(report.findings.iter().all(|finding| finding.is_name));
    assert_eq!(
        names,
        [
            (0x200, 1, "_start \u{b7} name".to_owned()),
            (0x201, 1, "operator new(int) \u{b7} name".to_owned()),
            (0x203, 1, "T \u{b7} name".to_owned()),
            (0x4ff, 1, "\u{3b2} \u{b7} name".to_owned()),
        ]
    );
    assert_eq!(run(b"").message.as_deref(), Some("0 names"));
    let one = format!("400200 T {}\n", "n".repeat(90));
    assert_eq!(run(one.as_bytes()).findings[0].label, "n".repeat(64));
    let report = run("400200 a\n".repeat(1100).as_bytes());
    assert_eq!(report.findings.len(), 1000);
    assert_eq!(
        report.message.as_deref(),
        Some("1000 names; 100 did not fit into the report")
    );
    // The longest names fit too.
    let one = format!("400200 {}\n", "n".repeat(80));
    let report = run(one.repeat(1000).as_bytes());
    assert_eq!(report.findings.len(), 1000);
    assert_eq!(report.message.as_deref(), Some("1000 names"));
}

/// An x86-64 ELF file with `.packed` at 0x200, `.bss` and `.shstrtab`.
fn elf_with_sections() -> Vec<u8> {
    const NAMES: &[u8] = b"\0.packed\0.bss\0.shstrtab\0\0\0\0";
    let mut file = vec![0; 0x500];
    let mut put = |at: usize, bytes: &[u8]| file[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"\x7fELF\x02\x01\x01");
    put(16, &[2, 0, 62, 0, 1, 0, 0, 0]);
    put(40, &0x400_u64.to_le_bytes());
    put(52, &[64, 0, 56, 0, 0, 0, 64, 0, 4, 0, 3, 0]);
    put(0x200, &(0..=255).collect::<Vec<u8>>());
    put(0x300, NAMES);
    for (index, (name, kind, flags, address, offset, size)) in [
        (1, 1_u32, 2_u64, 0x40_1000_u64, 0x200_u64, 0x100_u64),
        (9, 8, 3, 0x40_2000, 0x300, 0x40),
        (14, 3, 0, 0, 0x300, NAMES.len() as u64),
    ]
    .into_iter()
    .enumerate()
    {
        let at = 0x440 + 64 * index;
        put(at, &u32::to_le_bytes(name));
        put(at + 4, &kind.to_le_bytes());
        for (field, value) in [flags, address, offset, size].into_iter().enumerate() {
            put(at + 8 + 8 * field, &value.to_le_bytes());
        }
        put(at + 48, &1_u64.to_le_bytes());
    }
    file
}

const BLOCK_SUM: &[u8] = include_bytes!("../../../examples/plugins/block-sum/block-sum.hxe");

#[test]
fn the_checksum_example_computes_the_chosen_sum() {
    let text = include_str!("../../../examples/plugins/block-sum/block-sum.manifest");
    let Ok(Descriptor::Analysis(manifest)) = Descriptor::parse(text) else {
        panic!("expected an analysis manifest");
    };
    let plugin = load(BLOCK_SUM, &manifest).unwrap();
    let sum = |choice: &str| {
        let mut editor = editor(b"-123456789-".to_vec());
        let block = hiewbie_core::formats::FileRange {
            offset: FileOffset::new(1),
            len: 9,
        };
        editor.dispatch(Command::SelectFileBlock(block)).unwrap();
        let given = Given {
            arguments: manifest
                .argument_values(&[choice.into()], &mut |_, _, _| unreachable!())
                .unwrap(),
            ..Given::default()
        };
        let Started { mut analysis, .. } = start(&plugin, &manifest, &mut editor, given).unwrap();
        let report = analysis.run(&AtomicBool::new(false), &mut no_document);
        report.unwrap().message.unwrap()
    };
    // The check values of the algorithms for this text.
    let sums: Vec<_> = manifest.arguments[0]
        .choices
        .iter()
        .map(|choice| sum(choice))
        .collect();
    assert_eq!(
        sums,
        [
            "CRC-32: CBF43926",
            "CRC-16: BB3D",
            "Adler-32: 091E01DE",
            "Sum of bytes: 000001DD",
            "XOR of bytes: 31",
        ]
    );
}

const PNG: &[u8] = include_bytes!("../../../examples/plugins/png-chunks/png-chunks.hxe");

/// A PNG image with one pixel.
const PIXEL: &[u8] = b"\x89PNG\r\n\x1a\n\
    \0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01\x08\0\0\0\0\x3a\x7e\x9b\x55\
    \0\0\0\x0aIDATx\x9c\x63\x68\0\0\0\x82\0\x81\x77\xcd\x72\xb6\
    \0\0\0\0IEND\xae\x42\x60\x82";

#[test]
fn the_png_example_gives_each_field_a_color() {
    let manifest = AnalysisManifest {
        long: true,
        ..manifest(Input::Document, false)
    };
    let plugin = load(PNG, &manifest).unwrap();
    // The bytes and then zeros.
    let sized = |bytes: &[u8], len: u64| {
        let document = DocumentInfo { len, cursor: 0 };
        let mut read = |offset: u64, out: &mut [u8]| {
            let bytes = bytes.get(offset as usize..).unwrap_or_default();
            let count = bytes.len().min(out.len());
            out[..count].copy_from_slice(&bytes[..count]);
            out[count..].fill(0);
            Ok(())
        };
        plugin
            .start_document(document)
            .unwrap()
            .run(&AtomicBool::new(false), &mut read)
            .unwrap()
    };
    let run = |bytes: Vec<u8>| sized(&bytes, bytes.len() as u64);
    let message = |bytes: Vec<u8>| run(bytes).message.unwrap();
    let report = run(PIXEL.to_vec());
    assert_eq!(report.message.as_deref(), Some("3 chunks"));
    let fields: Vec<_> = report.findings[3..6]
        .iter()
        .map(|finding| (finding.offset, finding.label.as_str(), finding.color))
        .collect();
    assert_eq!(
        fields,
        [
            (33, "length", Some(MarkColor::Yellow)),
            (37, "IDAT", Some(MarkColor::Cyan)),
            (51, "CRC", Some(MarkColor::Green)),
        ]
    );
    assert_eq!(report.view[1].text, "IDAT         10");
    assert_eq!(report.view[1].link, Some((33, 22)));

    let mut damaged = PIXEL.to_vec();
    damaged[42] ^= 1;
    let report = run(damaged);
    assert_eq!(report.message.as_deref(), Some("3 chunks; 1 wrong CRC"));
    assert_eq!(report.findings[5].color, Some(MarkColor::Magenta));
    assert_eq!(
        report.view[1].segments().last(),
        Some(&("wrong CRC", Some(RowStyle::Error)))
    );

    assert_eq!(message(b"\x89PNG".to_vec()), "not a PNG image");
    assert_eq!(message(PIXEL[..8].to_vec()), "0 chunks; no IEND at the end");
    assert_eq!(
        message(PIXEL[..50].to_vec()),
        "1 chunk; the last chunk is cut off"
    );
    assert_eq!(
        message([PIXEL, b"more"].concat()),
        "3 chunks; more bytes after IEND"
    );
    assert_eq!(
        message([&PIXEL[..33], &[0; 12]].concat()),
        "1 chunk; then bytes that are not a chunk"
    );
    // The CRC of a chunk over the limit stays unchecked, at once.
    let mut large = PIXEL[..33].to_vec();
    large.extend([0x20, 0, 0, 0]);
    large.extend(b"IDAT");
    let report = sized(&large, 33 + 12 + 0x2000_0000);
    assert_eq!(
        report.message.as_deref(),
        Some("2 chunks; no IEND at the end; 1 CRC not checked")
    );
    assert_eq!(report.findings[5].color, None);
    let mut many = PIXEL[..33].to_vec();
    for _ in 0..1100 {
        many.extend(b"\0\0\0\0tEXt\0\0\0\0");
    }
    let report = run(many);
    assert_eq!(
        report.message.as_deref(),
        Some("1000 chunks and more; 999 wrong CRC")
    );
    assert_eq!(report.findings.len(), 3000);
    assert_eq!(report.view.len(), 1000);
}

const DIFF: &[u8] = include_bytes!("../../../examples/plugins/file-diff/file-diff.hxe");

#[test]
fn the_diff_example_compares_with_a_large_file() {
    let manifest = AnalysisManifest {
        long: true,
        arguments: vec![argument("other", ArgumentKind::LargeFile)],
        ..manifest(Input::Document, false)
    };
    let plugin = load(DIFF, &manifest).unwrap();
    let run = |own: Vec<u8>, other: Vec<u8>| {
        let mut editor = editor(own.clone());
        let given = Given {
            arguments: vec![other],
            ..Given::default()
        };
        start(&plugin, &manifest, &mut editor, given)
            .unwrap()
            .analysis
            .run(&AtomicBool::new(false), &mut |offset, out: &mut [u8]| {
                let offset = offset as usize;
                out.copy_from_slice(&own[offset..offset + out.len()]);
                Ok(())
            })
            .unwrap()
    };
    let own: Vec<u8> = (0..200_000_u32).map(|at| at as u8).collect();
    let report = run(own.clone(), own.clone());
    assert_eq!(report.message.as_deref(), Some("The files are equal"));
    assert!(report.findings.is_empty() && report.view.is_empty());

    // More than the 16 MiB of memory that a module has.
    let mut other = own.clone();
    other.resize(20 << 20, 0);
    other[0x10] = 0xff;
    // Three equal bytes between two changes join them, four do not.
    for at in [0x100, 0x104, 0x200, 0x205] {
        other[at] = 0xee;
    }
    // A difference across the end of a part, and one at the very end.
    other[0xfffc..0x1_0008].fill(0xaa);
    other[199_999] = 0;
    let report = run(own.clone(), other);
    assert_eq!(
        report.message.as_deref(),
        Some("6 differences; the other file has 20771520 more bytes")
    );
    let found: Vec<_> = report
        .findings
        .iter()
        .map(|finding| (finding.offset, finding.len, finding.label.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (0x10, 1, "other: FF"),
            (0x100, 5, "other: EE 01 02 03 EE"),
            (0x200, 1, "other: EE"),
            (0x205, 1, "other: EE"),
            (0xfffc, 12, "other: AA AA AA AA AA AA AA AA .."),
            (199_999, 1, "other: 00"),
        ]
    );
    assert_eq!(
        report.view[4].text,
        "0000FFFC     12  FC FD FE FF 00 01 02 03 ..  AA AA AA AA AA AA AA AA .."
    );

    let report = run(vec![0; 9000], vec![1; 10]);
    assert_eq!(
        report.message.as_deref(),
        Some("1 difference; this file has 8990 more bytes")
    );
    let every_fifth: Vec<u8> = (0..9000).map(|at| u8::from(at % 5 == 0)).collect();
    let report = run(vec![0; 9000], every_fifth);
    assert_eq!(
        report.message.as_deref(),
        Some("The first 1000 differences")
    );
    assert_eq!((report.findings.len(), report.view.len()), (1000, 1000));
}

const PATTERNS: &[u8] = include_bytes!("../../../examples/plugins/pattern-list/pattern-list.hxe");

#[test]
fn the_pattern_example_finds_what_the_chosen_file_lists() {
    let manifest = AnalysisManifest {
        arguments: vec![argument("patterns", ArgumentKind::File)],
        ..manifest(Input::Window, false)
    };
    let plugin = load(PATTERNS, &manifest).unwrap();
    let run = |file: &[u8]| {
        let mut editor = editor(b"\x55\x8b\xec\xe8\x01\x02\x03\x04\x59\x55\x8b\xec".to_vec());
        let given = Given {
            arguments: manifest
                .argument_values(&["list.txt".into()], &mut |index, name, _| {
                    assert_eq!((index, name), (0, "list.txt"));
                    Ok(file.to_vec())
                })
                .unwrap(),
            ..Given::default()
        };
        start(&plugin, &manifest, &mut editor, given)
            .unwrap()
            .analysis
            .run(&AtomicBool::new(false), &mut no_document)
            .unwrap()
    };
    let report = run(
        b"# starts\r\nframe: 55 8B ec\r\n\r\ncall and pop: E8 ?? ?? ?? ?? 59\r\n\
          none: 00 11\r\nwild: ?? ??\r\nodd: 5\r\n",
    );
    assert_eq!(
        report.message.unwrap(),
        "3 matches of 3 patterns; 2 lines not understood"
    );
    let found: Vec<_> = report
        .findings
        .iter()
        .map(|finding| (finding.offset, finding.len, finding.label.as_str()))
        .collect();
    assert_eq!(
        found,
        [(0, 3, "frame"), (9, 3, "frame"), (3, 6, "call and pop")]
    );
    assert_eq!(run(b"").message.unwrap(), "0 matches of 0 patterns");
    // A byte that occurs everywhere stops at the limit and says so.
    let many = "any: 55\n".repeat(150);
    assert_eq!(
        run(many.as_bytes()).message.unwrap(),
        "First 200 matches of 150 patterns"
    );
}

impl Guest {
    /// A module with a long run. `say` calls its import.
    fn long(body: &[u8]) -> Self {
        Self {
            imports: vec![("hiewbie", "progress", 6)],
            manifest_long: true,
            ..Self::analyze(body)
        }
    }
}

fn say(from: i32, len: i32) -> Vec<u8> {
    [i32_const(from), i32_const(len), vec![0x10, 0]].concat()
}

#[test]
fn a_long_run_says_how_far_it_is_and_has_larger_limits() {
    let mut body = [say(INPUT, 3), say(INPUT, 8)].concat();
    body.extend([0x03, 0x40, 0x0c, 0, 0x0b]);
    body.extend(i32_const(0));
    let plugin = Guest::long(&body).load().unwrap();
    assert_eq!(plugin.fuel, MAX_LONG_FUEL);
    let mut analysis = plugin
        .start("7% \u{3b2} ok".as_bytes(), Access::Read)
        .unwrap();
    // The ABI probes take the first steps.
    for _ in 0..3 {
        assert_eq!(analysis.take_news().progress, None);
        assert_eq!(analysis.step(Duration::ZERO, &mut no_document), None);
    }
    assert_eq!(
        analysis.take_news().progress.as_deref(),
        Some("7% \u{3b2} ok")
    );
    assert_eq!(analysis.take_news().progress, None);
    assert_eq!(analysis.step(MAX_RUN_TIME, &mut no_document), None);
    let error = Rejection::Deadline(MAX_LONG_RUN_TIME);
    assert!(error.to_string().contains("600-second"), "{error}");
    assert_eq!(
        analysis.step(MAX_LONG_RUN_TIME, &mut no_document),
        Some(Err(error))
    );

    // The caller of a blocking run gets the same text, and can cancel then.
    let mut analysis = plugin.start(b"50% done", Access::Read).unwrap();
    let canceled = AtomicBool::new(false);
    let mut texts = Vec::new();
    let result = analysis.run_with_news(
        &canceled,
        &mut Duration::default(),
        &mut |news| {
            texts.extend(news.progress);
            canceled.store(true, Ordering::Release);
        },
        &mut no_document,
        &mut NoNetwork,
    );
    assert_eq!(result, Some(Err(Rejection::Canceled)));
    assert_eq!(texts, ["50% done"]);
}

/// `hiewbie.show` of a part of the input.
fn show(from: i32, len: i32) -> Vec<u8> {
    [i32_const(INPUT + from), i32_const(len), vec![0x10, 1]].concat()
}

impl Guest {
    /// A module with a long run that may show results early.
    fn early(body: &[u8]) -> Self {
        Self {
            imports: vec![("hiewbie", "progress", 6), ("hiewbie", "show", 6)],
            ..Self::long(body)
        }
    }
}

#[test]
fn a_long_run_shows_what_it_found_so_far() {
    // Two early reports, then a loop that only the host can end.
    let mut body = [show(0, 18), show(18, 29)].concat();
    body.extend([0x03, 0x40, 0x0c, 0, 0x0b]);
    body.extend(i32_const(0));
    let plugin = Guest::early(&body).load().unwrap();
    let mut analysis = plugin
        .start(
            b"F 0 2 first\nV row\nM 2\nG 1 1 one\nS 0 3 dim\nV two",
            Access::Read,
        )
        .unwrap();
    let canceled = AtomicBool::new(false);
    let mut early = Vec::new();
    let result = analysis.run_with_news(
        &canceled,
        &mut Duration::default(),
        &mut |news| {
            early.extend(news.report);
            canceled.store(true, Ordering::Release);
        },
        &mut no_document,
        &mut NoNetwork,
    );
    assert_eq!(result, Some(Err(Rejection::Canceled)));
    // Both came in one slice, and only the last one counts.
    let [report] = &early[..] else {
        panic!("{early:?}");
    };
    assert_eq!(report.message.as_deref(), Some("2"));
    assert!(report.findings.is_empty() && !report.interactive);
    assert_eq!(report.view.len(), 2);
    assert_eq!(report.view[0].link, Some((1, 1)));
    assert_eq!(
        report.clone().incomplete().message.as_deref(),
        Some("Not complete: 2")
    );
    assert_eq!(
        Report::default().incomplete().message.as_deref(),
        Some("Not complete")
    );
    assert!(Rejection::Fuel.is_stop() && !Rejection::Trap.is_stop());
}

#[test]
fn an_early_report_has_the_rules_of_a_report() {
    let run = |input: &[u8], len| Guest::early(&[show(0, len), i32_const(0)].concat()).run(input);
    assert!(run(b"F 0 1 ok", 8).is_ok());
    assert!(run(b"x", 0).is_ok());
    assert_eq!(
        run(b"F 1 9 far", 9),
        Err(Rejection::Output(
            "a finding lies outside the analyzed bytes"
        ))
    );
    assert_eq!(
        run(b"\xff", 1),
        Err(Rejection::Output("the report is not UTF-8"))
    );
    assert_eq!(
        run(b"a", MAX_OUTPUT_BYTES as i32 + 1),
        Err(Rejection::Output(
            "the report length is negative or exceeds 256 KiB"
        ))
    );
    assert_eq!(run(b"a", -1), Err(Rejection::MemoryLimit));

    let short = Guest {
        imports: vec![("hiewbie", "show", 6)],
        manifest_long: false,
        ..Guest::returning(0)
    };
    let message = short.load().err().unwrap().to_string();
    assert!(message.contains("shows results early"), "{message}");
}

#[test]
fn a_key_in_the_view_of_a_long_run_has_the_usual_limits() {
    let mut spin = vec![0x03, 0x40, 0x0c, 0, 0x0b];
    spin.extend(i32_const(0));
    let long = Guest {
        imports: vec![("hiewbie", "progress", 6)],
        manifest_long: true,
        ..Guest::with_event(spin)
    };
    let plugin = long.load().unwrap();
    let mut analysis = plugin.start(b"V row\n", Access::Read).unwrap();
    analysis
        .run(&AtomicBool::new(false), &mut no_document)
        .unwrap();
    assert!(analysis.event(press(0, ' ')));
    assert_eq!(analysis.step(Duration::ZERO, &mut no_document), None);
    assert_eq!(
        analysis.step(MAX_RUN_TIME, &mut no_document),
        Some(Err(Rejection::Deadline(MAX_RUN_TIME)))
    );
}

#[test]
fn progress_that_could_disturb_the_screen_fails_the_run() {
    let run = |input: &[u8], len| Guest::long(&[say(INPUT, len), i32_const(0)].concat()).run(input);
    assert!(run(&[b'a'; MAX_PROGRESS_CHARS], 40).is_ok());
    for (input, len) in [
        (&b"\x1b[2J"[..], 4),
        (b"a\nb", 3),
        (b"\xff", 1),
        (b"  ", 2),
        (b"", 0),
        (&[b'a'; 41], 41),
        (&[b'a'; 161], 161),
    ] {
        let input = if input.is_empty() { b"a" } else { input };
        assert_eq!(
            run(input, len),
            Err(Rejection::Output(
                "progress must be printable and at most 40 characters"
            ))
        );
    }
    assert_eq!(run(b"a", -1), Err(Rejection::MemoryLimit));

    let undeclared = Guest {
        manifest_long: false,
        ..Guest::long(&i32_const(0))
    };
    let message = undeclared.load().err().unwrap().to_string();
    assert!(message.contains("needs run=long"), "{message}");
    let unused = Guest {
        manifest_long: true,
        ..Guest::returning(0)
    };
    let message = unused.load().err().unwrap().to_string();
    assert!(message.contains("imports hiewbie.progress"), "{message}");
}

const ENTROPY: &[u8] = include_bytes!("../../../examples/plugins/entropy-map/entropy-map.hxe");

#[test]
fn the_entropy_example_maps_the_whole_file() {
    let Descriptor::Analysis(manifest) = Descriptor::parse(include_str!(
        "../../../examples/plugins/entropy-map/entropy-map.manifest"
    ))
    .unwrap() else {
        panic!("expected the entropy-map manifest");
    };
    let manifest = *manifest;
    let plugin = load(ENTROPY, &manifest).unwrap();
    let map = |len: u64, byte: fn(u64) -> u8| {
        let mut texts = Vec::new();
        let report = plugin
            .start_document(DocumentInfo { len, cursor: 0 })
            .unwrap()
            .run_with_news(
                &AtomicBool::new(false),
                &mut Duration::default(),
                &mut |news| texts.extend(news.progress),
                &mut |offset, out| {
                    for (index, slot) in out.iter_mut().enumerate() {
                        *slot = byte(offset + index as u64);
                    }
                    Ok(())
                },
                &mut NoNetwork,
            )
            .unwrap()
            .unwrap();
        (report, texts)
    };

    // One value, two values, and every value, 64 KiB of each.
    let (report, _) = map(0x3_0000, |offset| match offset >> 16 {
        0 => 0,
        1 => (offset & 1) as u8,
        _ => offset as u8,
    });
    assert_eq!(
        report.message.as_deref(),
        Some("42 of 128 parts have more than 7.50 bits per byte")
    );
    assert_eq!(report.view.len(), 128);
    let row = |index: usize| report.view[index].text.as_str();
    assert_eq!(row(0), format!("00000000 {} 0.00", ".".repeat(32)));
    assert_eq!(row(43), format!("00010200 ####{} 1.00", ".".repeat(28)));
    assert_eq!(row(127), format!("0002FA00 {} 8.00", "#".repeat(32)));
    assert_eq!(report.view[127].link, Some((0x2_fa00, 0x600)));

    // A larger file reports its progress, and the last part may be short.
    let (report, texts) = map(0x18_0001, |_| b'A');
    assert_eq!(texts, ["0 of 2 MiB", "1 of 2 MiB"]);
    let (start, len) = report.view.last().unwrap().link.unwrap();
    assert_eq!(start + len, 0x18_0001);
    let (report, _) = map(0, |_| 0);
    assert!(report.view.is_empty());
}

#[test]
fn a_row_gives_its_parts_a_role() {
    let run = |report: &str| Guest::report(report).run(&[0; 4]);
    let report =
        run("V \u{3b2}eta low  high\nS 0 4 heading\nS 10 4 warning\nG 0 1 plain\n").unwrap();
    assert_eq!(
        report.view[0].segments(),
        [
            ("\u{3b2}eta", Some(RowStyle::Heading)),
            (" low  ", None),
            ("high", Some(RowStyle::Warning)),
        ]
    );
    assert_eq!(report.view[1].segments(), [("plain", None)]);
    // Trailing spaces are not part of the row, so a style may end past it.
    let report = run("G 0 1 ab   \nS 1 1 good\nS 2 3 dim\nV\nS 0 1 error\n").unwrap();
    assert_eq!(
        report.view[0].segments(),
        [("a", None), ("b", Some(RowStyle::Good))]
    );
    assert!(report.view[1].segments().is_empty());
    assert!(run("V row\nS 119 1 dim\n").is_ok());

    for (styles, reason) in [
        ("S 0 1 dim\n", "needs a view row"),
        ("V row\nS 0 1 blink\n", "one of the style names"),
        ("V row\nS 0 1\n", "one of the style names"),
        ("V row\nS 0 0 dim\n", "one of the style names"),
        ("V row\nS -1 1 dim\n", "one of the style names"),
        ("V row\nS 119 2 dim\n", "one of the style names"),
        (
            "V row\nS 1 18446744073709551615 dim\n",
            "one of the style names",
        ),
        ("V row\nS 0 2 dim\nS 1 1 dim\n", "in order"),
        ("V row\nS 2 1 dim\nS 0 1 dim\n", "in order"),
    ] {
        let error = run(styles).unwrap_err().to_string();
        assert!(error.contains(reason), "{styles}: {error}");
    }
}

fn service(version: u16) -> Service {
    Service {
        name: "echo".into(),
        version,
    }
}

impl Guest {
    /// A module that answers requests. They arrive at address 0, where the
    /// reply is too, so returning the length sends the request back.
    fn serving(body: &[u8]) -> Self {
        Self {
            input: 0,
            manifest_input: Input::Request,
            manifest_provides: Some(service(1)),
            ..Self::analyze(body)
        }
    }

    /// A module that uses the service. `call` and `reply` are its imports.
    fn calling(body: &[u8]) -> Self {
        Self {
            imports: vec![("hiewbie", "call", 7), ("hiewbie", "reply", 3)],
            manifest_uses: vec![service(1)],
            ..Self::analyze(body)
        }
    }

    /// Send the whole input to the service and report its reply.
    fn forwarding() -> Self {
        let mut body = call(0, INPUT, None);
        body.push(0x1a);
        body.extend(reply(0, 4096));
        Self::calling(&body)
    }
}

/// `call(index, from, len)`, with the length of the input by default.
fn call(index: i32, from: i32, len: Option<i32>) -> Vec<u8> {
    let len = len.map_or_else(|| vec![0x20, 0], i32_const);
    [i32_const(index), i32_const(from), len, vec![0x10, 0]].concat()
}

fn reply(to: i32, len: i32) -> Vec<u8> {
    [i32_const(to), i32_const(len), vec![0x10, 1]].concat()
}

const ECHO: [u8; 2] = [0x20, 0];

fn serve(client: &Guest, provider: &Guest, input: &[u8]) -> Result<Report, Rejection> {
    client
        .load()?
        .start(input, Access::Read)?
        .with_services(vec![provider.load()?])
        .run(&AtomicBool::new(false), &mut no_document)
}

#[test]
fn a_module_gets_the_reply_of_a_service() {
    let report = serve(
        &Guest::forwarding(),
        &Guest::serving(&ECHO),
        b"M back\nF 1 2 here\n",
    )
    .unwrap();
    assert_eq!(report.message.as_deref(), Some("back"));
    assert_eq!(report.findings.len(), 1);

    // Each call has an instance of its own: this one counts its calls.
    let mut count = [i32_const(64), i32_const(64), vec![0x28, 2, 0]].concat();
    count.extend([i32_const(1), vec![0x6a, 0x36, 2, 0]].concat());
    count.extend([i32_const(64), vec![0x28, 2, 0]].concat());
    let twice = [
        call(0, INPUT, None),
        vec![0x1a],
        call(0, INPUT, None),
        vec![0x1a],
        reply(0, 0),
        // A reply of one byte means that the count started again.
        i32_const(1),
        vec![0x46, 0x04, 0x40, 0x05, 0x00, 0x0b],
        i32_const(0),
    ]
    .concat();
    serve(&Guest::calling(&twice), &Guest::serving(&count), b"x").unwrap();

    // Before the first call there is no reply, and an empty one is allowed.
    serve(&Guest::calling(&reply(0, 64)), &Guest::serving(&ECHO), b"x").unwrap();
    serve(&Guest::forwarding(), &Guest::serving(&i32_const(0)), b"x").unwrap();
}

#[test]
fn a_failed_service_ends_the_run_and_is_named() {
    let failed = |reason| Err(Rejection::Service("echo 1".into(), Box::new(reason)));
    let run = |body: &[u8]| serve(&Guest::forwarding(), &Guest::serving(body), b"x");
    assert_eq!(run(&[0x00]), failed(Rejection::Trap));
    for len in [-1, MAX_INPUT_BYTES as i32 + 1] {
        let reason = Rejection::Output("the reply length is negative or exceeds 64 KiB");
        assert_eq!(run(&i32_const(len)), failed(reason));
    }
    let error = run(&[0x00]).unwrap_err().to_string();
    assert!(error.starts_with("service echo 1: module"), "{error}");

    let ask = |body: Vec<u8>| {
        let body = [body, vec![0x1a], i32_const(0)].concat();
        serve(&Guest::calling(&body), &Guest::serving(&ECHO), b"x")
    };
    for index in [-1, 1] {
        assert_eq!(ask(call(index, INPUT, None)), Err(Rejection::Trap));
    }
    assert_eq!(ask(call(0, INPUT, Some(-1))), Err(Rejection::MemoryLimit));
    assert_eq!(ask(call(0, 1 << 30, Some(1))), Err(Rejection::MemoryLimit));
    assert_eq!(
        ask(call(0, 0, Some(MAX_INPUT_BYTES as i32 + 1))),
        Err(Rejection::InputSize)
    );
    assert_eq!(ask(reply(1 << 30, 4)), Err(Rejection::MemoryLimit));
}

#[test]
fn a_service_runs_in_slices_on_the_limits_of_its_caller() {
    let provider = Guest {
        input: 0,
        manifest_input: Input::Request,
        manifest_provides: Some(service(1)),
        ..Guest::spin()
    };
    let mut client = Guest::forwarding().load().unwrap();
    let provider = provider.load().unwrap();
    let begin = |client: &Plugin| {
        client
            .start(b"x", Access::Read)
            .unwrap()
            .with_services(vec![provider.clone()])
    };
    let mut analysis = begin(&client);
    for _ in 0..8 {
        assert_eq!(analysis.step(Duration::ZERO, &mut no_document), None);
    }
    assert!(matches!(analysis.pending, Some(Pending::Service(..))));
    assert_eq!(
        analysis.step(MAX_RUN_TIME, &mut no_document),
        Some(Err(Rejection::Deadline(MAX_RUN_TIME)))
    );
    assert!(analysis.pending.is_none());

    let canceled = AtomicBool::new(true);
    let mut analysis = begin(&client);
    analysis.step(Duration::ZERO, &mut no_document);
    assert_eq!(
        analysis.run(&canceled, &mut no_document),
        Err(Rejection::Canceled)
    );
    assert!(analysis.pending.is_none());

    client.fuel = 5 * FUEL_SLICE;
    let mut analysis = begin(&client);
    assert_eq!(
        analysis.run(&AtomicBool::new(false), &mut no_document),
        Err(Rejection::Fuel)
    );
    assert!(analysis.used <= 6 * FUEL_SLICE, "{}", analysis.used);
    // Many small calls cannot run for free either.
    let calls = [
        vec![0x03, 0x40],
        call(0, INPUT, None),
        vec![0x1a, 0x0c, 0, 0x0b],
        i32_const(0),
    ]
    .concat();
    let mut client = Guest::calling(&calls).load().unwrap();
    client.fuel = 5 * FUEL_SLICE;
    let mut analysis = client
        .start(b"x", Access::Read)
        .unwrap()
        .with_services(vec![Guest::serving(&ECHO).load().unwrap()]);
    let mut steps = 0;
    while analysis.step(Duration::ZERO, &mut no_document).is_none() {
        steps += 1;
    }
    assert!(steps <= 8, "{steps}");
}

/// The frontend gets what the caller shows while a service still works.
#[test]
fn a_caller_shows_one_reply_while_it_waits_for_the_next() {
    let second = Service {
        name: "second".into(),
        version: 1,
    };
    let ask = |index| [call(index, INPUT, None), vec![0x1a]].concat();
    let body = [
        ask(0),
        i32_const(0),
        reply(0, 4096),
        vec![0x10, 2],
        ask(1),
        reply(0, 4096),
    ]
    .concat();
    let mut client = Guest::calling(&body);
    let shown = [("hiewbie", "show", 6), ("hiewbie", "progress", 6)];
    client.imports.extend(shown);
    client.manifest_uses.push(second.clone());
    client.manifest_long = true;
    let client = client.load().unwrap();
    let begin = |body: &[u8]| {
        let slow = Guest {
            manifest_provides: Some(second.clone()),
            ..Guest::serving(body)
        };
        let services = vec![Guest::serving(&ECHO).load().unwrap(), slow.load().unwrap()];
        let started = client.start(b"M first\n", Access::Read).unwrap();
        started.with_services(services)
    };
    let first = |analysis: &mut Analysis| {
        let report = analysis.take_news().report.unwrap();
        assert_eq!(report.message.as_deref(), Some("first"));
    };

    // `loop { br 0 }`, so the second service does not answer.
    let mut analysis = begin(&[0x03, 0x40, 0x0c, 0, 0x0b, 0x41, 0]);
    for _ in 0..4 {
        assert_eq!(analysis.step(Duration::ZERO, &mut no_document), None);
    }
    first(&mut analysis);
    assert!(matches!(analysis.pending, Some(Pending::Service(..))));
    let canceled = analysis.run(&AtomicBool::new(true), &mut no_document);
    assert_eq!(canceled, Err(Rejection::Canceled));
    assert!(analysis.pending.is_none() && analysis.take_news().report.is_none());

    // With an answer, here an empty one, the run is done.
    let mut analysis = begin(&i32_const(0));
    let report = loop {
        if let Some(report) = analysis.step(Duration::ZERO, &mut no_document) {
            break report.unwrap();
        }
    };
    assert_eq!(report.message, None);
    first(&mut analysis);
}

#[test]
fn services_match_by_name_and_version() {
    let client = AnalysisManifest {
        uses: vec![service(1)],
        ..manifest(Input::Window, false)
    };
    let provider = |version| {
        let guest = Guest {
            manifest_provides: Some(service(version)),
            ..Guest::serving(&ECHO)
        };
        guest.load().unwrap()
    };
    let other = Guest::returning(0).load().unwrap();
    let error = |loaded: &[Plugin]| services(&client, loaded.iter()).err().unwrap();
    assert_eq!(
        error(std::slice::from_ref(&other)),
        "Load an extension that provides echo 1"
    );
    assert_eq!(
        error(&[other.clone(), provider(2)]),
        "Follow needs echo 1; version 2 is loaded"
    );
    let found = services(&client, [other, provider(2), provider(1)].iter()).unwrap();
    assert_eq!(found[0].provides(), Some(&service(1)));

    // Without its service a module does not start.
    let plugin = Guest::forwarding().load().unwrap();
    let mut editor = editor(b"M hi\n".to_vec());
    let Err(StartError::Input(error)) = start(&plugin, &client, &mut editor, Given::default())
    else {
        panic!("started without the service");
    };
    assert!(error.to_string().contains("load the services"), "{error}");
}

#[test]
fn a_service_can_do_nothing_but_answer() {
    for imports in [
        ("hiewbie", "read", 5),
        ("hiewbie", "load", 3),
        ("hiewbie", "names", 7),
        ("hiewbie", "call", 7),
        ("hiewbie", "progress", 6),
        ("hiewbie", "request", 3),
        ("hiewbie", "execute", 7),
    ] {
        let guest = Guest {
            imports: vec![imports],
            ..Guest::serving(&ECHO)
        };
        let error = guest.load().err().unwrap();
        assert!(matches!(error, Rejection::Manifest(_)), "{error}");
    }
    let provider = Guest::serving(&ECHO).load().unwrap();
    assert!(matches!(
        provider.start(b"x", Access::Read),
        Err(Rejection::InputSize)
    ));
    let serving = AnalysisManifest {
        provides: Some(service(1)),
        ..manifest(Input::Request, false)
    };
    let mut editor = editor(vec![0; 4]);
    let Err(StartError::Input(error)) = start(&provider, &serving, &mut editor, Given::default())
    else {
        panic!("a service analyzed the document");
    };
    assert!(
        error.to_string().contains("only works for other"),
        "{error}"
    );
    assert!(!Follower::supports(&serving));

    let undeclared = Guest {
        manifest_uses: Vec::new(),
        ..Guest::forwarding()
    };
    let message = undeclared.load().err().unwrap().to_string();
    assert!(message.contains("needs uses= lines"), "{message}");
    let unused = Guest {
        manifest_uses: vec![service(1)],
        ..Guest::returning(0)
    };
    let message = unused.load().err().unwrap().to_string();
    assert!(message.contains("imports hiewbie.call"), "{message}");
}

#[test]
fn a_follower_stops_when_its_service_is_unloaded() {
    let client = AnalysisManifest {
        uses: vec![service(1)],
        ..manifest(Input::Window, false)
    };
    let plugin = Guest::forwarding().load().unwrap();
    let provider = [Guest::serving(&ECHO).load().unwrap()];
    let mut editor = editor(b"F 0 1 x\n".to_vec());
    let mut follower = Follower::new(client).unwrap();
    let step = loop {
        match follower.step(&plugin, provider.iter(), &mut editor) {
            FollowStep::Running => {}
            step => break step,
        }
    };
    assert_eq!(step, FollowStep::Changed);
    assert!(editor.extension_mark(FileOffset::new(0)));
    go(&mut editor, 2);
    assert_eq!(
        follower.step(&plugin, std::iter::empty(), &mut editor),
        FollowStep::Failed("Load an extension that provides echo 1".into())
    );
}

const DECODER: &[u8] =
    include_bytes!("../../../examples/plugins/base64-decoder/base64-decoder.hxe");
const BASE64: &[u8] = include_bytes!("../../../examples/plugins/base64-text/base64-text.hxe");

#[test]
fn the_base64_example_shows_what_the_decoder_example_returns() {
    let base64 = Service {
        name: "base64".into(),
        version: 1,
    };
    let provider = AnalysisManifest {
        provides: Some(base64.clone()),
        ..manifest(Input::Request, false)
    };
    let client = AnalysisManifest {
        uses: vec![base64],
        ..manifest(Input::Window, false)
    };
    let provider = [load(DECODER, &provider).unwrap()];
    let plugin = load(BASE64, &client).unwrap();
    let run = |data: &[u8]| {
        let mut editor = editor(data.to_vec());
        let given = Given {
            services: services(&client, provider.iter()).unwrap(),
            ..Given::default()
        };
        let report = start(&plugin, &client, &mut editor, given)
            .unwrap()
            .analysis
            .run(&AtomicBool::new(false), &mut no_document)
            .unwrap();
        let found: Vec<_> = report
            .findings
            .iter()
            .map(|finding| (finding.offset, finding.len, finding.label.clone()))
            .collect();
        (found, report.message.unwrap())
    };
    let (found, message) = run(
        b"\0\0aHR0cDovL2V4YW1wbGUuY29tLw==\0UVFR\0R0VUIC8gSFRUUC8xLjENCg\0\0\
          AAAAAAAAAAAAAAAAAAAA\0NotBase64ButAnIdentifier\0",
    );
    assert_eq!(message, "2 base64 texts");
    assert_eq!(
        found,
        [
            (2, 28, "http://example.com/".into()),
            (36, 20, "GET / HTTP/1.1.".into()),
        ]
    );
    assert_eq!(run(b"nothing here").1, "0 base64 texts");
}

impl Guest {
    /// A module that sends requests. `request` and `response` are its imports.
    fn asking(body: &[u8]) -> Self {
        Self {
            imports: vec![("hiewbie", "request", 3), ("hiewbie", "response", 3)],
            manifest_origins: vec!["https://one.example".into()],
            ..Self::analyze(body)
        }
    }

    /// Send the whole input as a request and read the answer as the report.
    fn fetching() -> Self {
        Self::asking(&[send(), vec![0x1a], receive(0, 4096)].concat())
    }
}

impl Guest {
    /// A module that runs programs. `execute` and `response` are its imports.
    fn running(body: &[u8]) -> Self {
        Self {
            imports: vec![("hiewbie", "execute", 7), ("hiewbie", "response", 3)],
            manifest_programs: vec!["first --brief".into(), "second".into()],
            ..Self::analyze(body)
        }
    }

    /// Give the whole input to a program and read its output as the report.
    fn piping(program: i32) -> Self {
        Self::running(&[execute(program), vec![0x1a], receive(0, 4096)].concat())
    }
}

/// Call `hiewbie.execute` with the whole input.
fn execute(program: i32) -> Vec<u8> {
    [i32_const(program), send()].concat()
}

fn send() -> Vec<u8> {
    [i32_const(INPUT), vec![0x20, 0, 0x10, 0]].concat()
}

fn receive(to: i32, len: i32) -> Vec<u8> {
    [i32_const(to), i32_const(len), vec![0x10, 1]].concat()
}

/// Step until the run needs an answer or ends.
fn advance(analysis: &mut Analysis) -> Option<Result<Report, Rejection>> {
    loop {
        if let Some(result) = analysis.step(Duration::ZERO, &mut no_document) {
            return Some(result);
        }
        if analysis.wanted().is_some() {
            return None;
        }
    }
}

const GET: &[u8] = b"GET https://one.example/a\n\n";

fn asked(guest: &Guest, input: &[u8]) -> Analysis {
    let mut analysis = guest.load().unwrap().start(input, Access::Read).unwrap();
    assert!(advance(&mut analysis).is_none());
    analysis
}

fn url(analysis: &Analysis) -> &str {
    match analysis.wanted() {
        Some(Wanted::Answer(request)) => &request.url,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_guest_reads_the_answer_of_a_request() {
    let mut analysis = asked(&Guest::fetching(), GET);
    assert_eq!(url(&analysis), "https://one.example/a");
    // Steps do nothing while only the caller can go on, except that the time
    // limit still holds.
    let used = analysis.used;
    for _ in 0..100 {
        assert_eq!(analysis.step(Duration::ZERO, &mut no_document), None);
    }
    assert_eq!(analysis.used, used);
    // An answer to something else is ignored.
    analysis.answer(Answer::Body(b"M early\n".to_vec()));
    assert_eq!(url(&analysis), "https://one.example/a");
    analysis.answer(Answer::Status(200));
    assert!(advance(&mut analysis).is_none());
    assert_eq!(analysis.wanted(), Some(Wanted::Body));
    analysis.answer(Answer::Status(500));
    analysis.answer(Answer::Body(b"M here\n".to_vec()));
    let report = advance(&mut analysis).unwrap().unwrap();
    assert_eq!(report.message.as_deref(), Some("here"));
    assert_eq!(report.problem, None);

    let mut late = asked(&Guest::fetching(), GET);
    let result = late.step(MAX_RUN_TIME, &mut no_document);
    assert_eq!(result, Some(Err(Rejection::Deadline(MAX_RUN_TIME))));
    assert_eq!(late.wanted(), None);
}

#[test]
fn a_guest_gets_every_part_of_an_answer_once() {
    // Three reads of 3 bytes get 3, 2 and 3 of them, because a part ends first.
    let mut body = [send(), vec![0x1a]].concat();
    for to in [0, 3, 5] {
        body.extend([receive(to, 3), vec![0x1a]].concat());
    }
    // Two more reads return 0, so the report has 8 bytes.
    body.extend([receive(64, 3), receive(64, 3), vec![0x6a]].concat());
    body.extend([i32_const(8), vec![0x6a]].concat());
    let mut analysis = asked(&Guest::asking(&body), GET);
    analysis.answer(Answer::Status(200));
    let mut parts = vec![b"".to_vec(), b"ab\n".to_vec(), b"M ell".to_vec()];
    while advance(&mut analysis).is_none() {
        assert_eq!(analysis.wanted(), Some(Wanted::Body));
        analysis.answer(Answer::Body(parts.pop().unwrap()));
        if parts.is_empty() {
            break;
        }
    }
    let report = advance(&mut analysis).unwrap().unwrap();
    assert_eq!(report.message.as_deref(), Some("ellab"));
}

#[test]
fn a_failed_request_returns_a_code_and_tells_the_user_why() {
    // The offset of the finding is the status without its sign.
    let mut body = [i32_const(2), i32_const(48), send()].concat();
    body.extend([0x6b, 0x3a, 0, 0]);
    body.extend(i32_const(8));
    let guest = Guest {
        data: b"F 0 1 x\n".to_vec(),
        ..Guest::asking(&body)
    };
    for (failure, code) in [
        (Failure::Denied, 1),
        (Failure::Connection, 2),
        (Failure::Timeout, 3),
        (Failure::Redirect, 4),
    ] {
        let mut analysis = asked(&guest, GET);
        analysis.answer(Answer::Failed(failure, "because".into()));
        let report = advance(&mut analysis).unwrap().unwrap();
        assert_eq!(report.findings[0].offset, code);
        assert_eq!(report.problem.as_deref(), Some("because"));
    }

    // An answer can break off after its start.
    let mut analysis = asked(&Guest::fetching(), GET);
    analysis.answer(Answer::Status(200));
    assert!(advance(&mut analysis).is_none());
    analysis.answer(Answer::Failed(Failure::Connection, "cut off".into()));
    // The guest returns the code as its length, which is no valid report.
    assert!(advance(&mut analysis).unwrap().is_err());

    let silent = Guest::asking(&[send(), vec![0x1a], i32_const(0)].concat());
    let report = silent
        .load()
        .unwrap()
        .analyze(GET, Access::Read, &AtomicBool::new(false))
        .unwrap();
    let problem = report.problem.unwrap();
    assert!(problem.contains("nothing can be sent"), "{problem}");
}

#[test]
fn a_request_that_the_manifest_does_not_cover_ends_the_run() {
    let run = |guest: &Guest, input: &[u8]| {
        let mut analysis = guest.load().unwrap().start(input, Access::Read).unwrap();
        let result = advance(&mut analysis);
        assert_eq!(analysis.wanted(), None);
        result.unwrap().unwrap_err()
    };
    let error = run(&Guest::fetching(), b"GET https://two.example/\n\n");
    assert!(matches!(error, Rejection::Request(_)), "{error}");
    assert!(error.to_string().contains("https://two.example/"));
    let ask = |from: i32, len: i32| {
        Guest::asking(&[i32_const(from), i32_const(len), vec![0x10, 0]].concat())
    };
    assert_eq!(run(&ask(0, -1), GET), Rejection::MemoryLimit);
    assert_eq!(run(&ask(1 << 30, 4), GET), Rejection::MemoryLimit);
    let error = run(&ask(0, 2 << 20), GET);
    assert!(error.to_string().contains("1 MiB"), "{error}");
    let read = Guest::asking(&receive(1 << 30, -4));
    assert_eq!(run(&read, GET), Rejection::MemoryLimit);

    // Without a request there is no answer to wait for.
    let idle = Guest::asking(&receive(0, 16)).load().unwrap();
    let mut idle = idle.start(GET, Access::Read).unwrap();
    assert_eq!(advance(&mut idle), Some(Ok(Report::default())));

    let undeclared = Guest {
        manifest_origins: Vec::new(),
        ..Guest::fetching()
    };
    let message = undeclared.load().err().unwrap().to_string();
    assert!(message.contains("needs http= lines"), "{message}");
    let unused = Guest {
        manifest_origins: vec!["https://one.example".into()],
        ..Guest::returning(0)
    };
    let message = unused.load().err().unwrap().to_string();
    assert!(message.contains("imports hiewbie.request"), "{message}");
}

#[test]
fn a_guest_reads_the_output_of_a_program() {
    let mut analysis = asked(&Guest::piping(1), b"to the program");
    let job = Job {
        command: "second".into(),
        input: b"to the program".to_vec(),
    };
    assert_eq!(analysis.wanted(), Some(Wanted::Program(&job)));
    // A redirect belongs to a request.
    analysis.answer(Answer::Redirect("https://one.example/".into()));
    assert_eq!(analysis.wanted(), Some(Wanted::Program(&job)));
    analysis.answer(Answer::Exited(0, None));
    assert!(advance(&mut analysis).is_none());
    assert_eq!(analysis.wanted(), Some(Wanted::Body));
    analysis.answer(Answer::Body(b"M printed\n".to_vec()));
    let report = advance(&mut analysis).unwrap().unwrap();
    assert_eq!(report.message.as_deref(), Some("printed"));
    assert_eq!(report.problem, None);
}

#[test]
fn a_guest_gets_the_status_of_a_program() {
    // The offset of the finding is the digit for the status plus 4.
    let mut body = [i32_const(2), i32_const(52), execute(0)].concat();
    body.extend([0x6a, 0x3a, 0, 0]);
    body.extend(i32_const(8));
    let guest = Guest {
        data: b"F 0 1 x\n".to_vec(),
        ..Guest::running(&body)
    };
    let problem = Some("first: wrong option".to_owned());
    for (answer, offset) in [
        (Answer::Exited(2, problem.clone()), 6),
        // Only a failure is negative for the guest.
        (Answer::Exited(-2, problem.clone()), 4),
        (Answer::Failed(Failure::Denied, problem.clone().unwrap()), 3),
        (
            Answer::Failed(Failure::Connection, problem.clone().unwrap()),
            2,
        ),
    ] {
        let mut analysis = asked(&guest, GET);
        analysis.answer(answer);
        let report = advance(&mut analysis).unwrap().unwrap();
        assert_eq!(report.findings[0].offset, offset);
        assert_eq!(report.problem, problem);
    }
}

#[test]
fn a_program_that_the_manifest_does_not_have_ends_the_run() {
    let run = |guest: &Guest| {
        let mut analysis = guest.load().unwrap().start(b"x", Access::Read).unwrap();
        let result = advance(&mut analysis);
        assert_eq!(analysis.wanted(), None);
        result.unwrap().unwrap_err()
    };
    for program in [-1, 2] {
        let error = run(&Guest::piping(program)).to_string();
        assert!(error.contains(&format!("no program {program}")), "{error}");
    }
    let give = |from: i32, len: i32| {
        let call = [i32_const(0), i32_const(from), i32_const(len)].concat();
        Guest::running(&[call, vec![0x10, 0]].concat())
    };
    assert_eq!(run(&give(1 << 30, 4)), Rejection::MemoryLimit);
    let error = run(&give(0, 2 << 20)).to_string();
    assert!(error.contains("1 MiB"), "{error}");

    let undeclared = Guest {
        manifest_programs: Vec::new(),
        ..Guest::piping(0)
    };
    let message = undeclared.load().err().unwrap().to_string();
    assert!(message.contains("needs program= lines"), "{message}");
    let unused = Guest {
        manifest_programs: vec!["first".into()],
        ..Guest::returning(0)
    };
    let message = unused.load().err().unwrap().to_string();
    assert!(message.contains("imports hiewbie.execute"), "{message}");
    // The module does not have to read a document that its program gets.
    let mut reader = Guest {
        manifest_input: Input::Document,
        ..Guest::piping(0)
    };
    let message = reader.load().err().unwrap().to_string();
    assert!(message.contains("imports hiewbie.read"), "{message}");
    reader.manifest_programs[0] = "first {document}".into();
    reader.load().unwrap();
    let answer = Guest {
        imports: vec![("hiewbie", "response", 3)],
        ..Guest::returning(0)
    };
    let message = answer.load().err().unwrap().to_string();
    assert!(message.contains("http= or program= lines"), "{message}");
}

#[test]
fn a_redirect_is_a_request_of_its_own() {
    let mut analysis = asked(&Guest::fetching(), GET);
    for step in 0..5 {
        analysis.answer(Answer::Redirect(format!("/{step}")));
        assert_eq!(url(&analysis), format!("https://one.example/{step}"));
        assert!(advance(&mut analysis).is_none());
    }
    analysis.answer(Answer::Redirect("/again".into()));
    assert_eq!(analysis.wanted(), None);
    assert_eq!(analysis.network.status, Some(Failure::Redirect.code()));

    let mut analysis = asked(&Guest::fetching(), GET);
    analysis.answer(Answer::Redirect("https://two.example/".into()));
    assert_eq!(analysis.wanted(), None);
    let problem = analysis.network.problem.as_deref().unwrap();
    assert!(problem.contains("https://two.example/"), "{problem}");
}

#[test]
fn a_run_sends_a_limited_number_of_requests() {
    let mut body = vec![0x03, 0x40];
    body.extend(send());
    body.extend([0x1a, 0x0c, 0, 0x0b]);
    body.extend(i32_const(0));
    let mut analysis = asked(&Guest::asking(&body), GET);
    for _ in 1..MAX_REQUESTS {
        analysis.answer(Answer::Status(204));
        assert!(advance(&mut analysis).is_none());
    }
    // A redirect counts too.
    analysis.answer(Answer::Redirect("/next".into()));
    assert_eq!(analysis.network.status, Some(Failure::Redirect.code()));
    let error = advance(&mut analysis).unwrap().unwrap_err();
    assert!(error.to_string().contains("sent 256 already"), "{error}");
}

#[test]
fn a_run_pauses_while_the_user_decides() {
    struct Ask(u32);
    impl Network for Ask {
        fn poll(&mut self, wanted: Wanted<'_>, _: &mut Reader<'_>) -> Exchanged {
            self.0 += 1;
            match (wanted, self.0) {
                (Wanted::Answer(_), 1) => Exchanged::Nothing,
                (Wanted::Answer(_), 2) => Exchanged::Ask,
                (Wanted::Answer(_), _) => Exchanged::Answer(Answer::Status(200)),
                (Wanted::Body, _) => Exchanged::Answer(Answer::Body(b"M yes\n".to_vec())),
                (Wanted::Program(_), _) => panic!("it runs no program"),
            }
        }
    }
    let plugin = Guest::fetching().load().unwrap();
    let mut analysis = plugin.start(GET, Access::Read).unwrap();
    let (mut network, mut spent) = (Ask(0), Duration::ZERO);
    let canceled = AtomicBool::new(false);
    let mut run = |analysis: &mut Analysis, spent: &mut Duration| {
        analysis.run_with_news(
            &canceled,
            spent,
            &mut |_| {},
            &mut no_document,
            &mut network,
        )
    };
    assert_eq!(run(&mut analysis, &mut spent), None);
    assert!(spent > Duration::ZERO && spent < MAX_RUN_TIME);
    assert_eq!(url(&analysis), "https://one.example/a");
    let report = run(&mut analysis, &mut spent).unwrap().unwrap();
    assert_eq!(report.message.as_deref(), Some("yes"));

    // The time of the run goes on from where it was.
    let mut analysis = plugin.start(GET, Access::Read).unwrap();
    let mut spent = MAX_RUN_TIME;
    let result = run(&mut analysis, &mut spent);
    assert_eq!(result, Some(Err(Rejection::Deadline(MAX_RUN_TIME))));
}
