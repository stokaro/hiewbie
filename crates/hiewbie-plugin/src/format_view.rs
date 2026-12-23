//! The format-view point of ADR 0015 over the plugin runtime.
//!
//! F8 starts the module with `hiewbie_page(document length, 0)`, the header.
//! The instance stays while the pages are open, and each later page is one
//! more call of `hiewbie_page` on it. A page is a report of ADR 0008 with
//! three more records:
//!
//! ```text
//! P <page> <title>                                a row that opens a child page
//! W <field> <offset> <length> <kind> <name>       the row before it is a field
//! O <value> <label>                               an option of the choice field before it
//! ```
//!
//! With `capability=edit`, the host writes the bytes of an edited field
//! through `hiewbie_input` and calls `hiewbie_event(field, KEY_FIELD)`. The
//! reply proposes the change with `E <offset> <hex bytes>` records and may
//! explain it, or a refusal, with one `M` record. Each call has
//! [`MAX_PAGE_FUEL`] and [`MAX_PAGE_TIME`].

use hiewbie_core::FileOffset;
use hiewbie_core::extensions::Edited;
use hiewbie_core::format_view::{
    FieldKind, FieldOption, FieldRow, FormatField, FormatPage, MAX_FIELD_PATCHES, MAX_PAGE_FIELDS,
    MAX_PAGE_LINKS, MAX_PATCH_BYTES, PageLink,
};
use wasmi::{Module, ValType};

use crate::{
    Analysis, MAX_MESSAGE_CHARS, MAX_PAGE_FUEL, MAX_PAGE_TIME, MAX_VIEW_ROWS, Phase, Plugin,
    Rejection, Report, Rights, ViewRow, decimal, label, view_text,
};

/// The `hiewbie_page` export, and with `capability=edit` the exports that
/// take an edited field. `view` is `None` without the point, else whether
/// the module edits fields. `screens` is version 2, whose keys and prompts
/// need the exports for events and input as well.
pub(crate) fn check_exports(
    module: &Module,
    view: Option<bool>,
    screens: bool,
) -> Result<(), Rejection> {
    let export = |name: &str| module.exports().find(|export| export.name() == name);
    match (export("hiewbie_page"), view) {
        (Some(_), None) => {
            return Err(Rejection::Manifest(
                "hiewbie_page needs contributes=format-view",
            ));
        }
        (Some(export), Some(_)) => match export.ty() {
            wasmi::ExternType::Func(ty)
                if ty.params() == [ValType::I64, ValType::I32]
                    && ty.results() == [ValType::I32] => {}
            _ => {
                return Err(Rejection::Manifest(
                    "hiewbie_page takes (i64, i32) and returns i32",
                ));
            }
        },
        (None, Some(_)) => {
            return Err(Rejection::Manifest(
                "contributes=format-view needs a module that exports hiewbie_page",
            ));
        }
        (None, None) => {}
    }
    if screens && (export("hiewbie_event").is_none() || export("hiewbie_input").is_none()) {
        return Err(Rejection::Manifest(
            "contributes=format-view@2 needs a module that exports hiewbie_event and hiewbie_input",
        ));
    }
    if view == Some(true) && export("hiewbie_event").is_none() {
        return Err(Rejection::Manifest(
            "a format view with capability=edit needs a module that exports hiewbie_event and hiewbie_input",
        ));
    }
    Ok(())
}

impl Plugin {
    /// The F8 view that a `contributes=format-view` line declares.
    #[must_use]
    pub fn format_view(&self) -> Option<&hiewbie_core::format_view::ContributedFormatView> {
        self.view.as_ref()
    }

    /// Whether the pages of the view may have editable fields.
    #[must_use]
    pub const fn edits_fields(&self) -> bool {
        self.rights.fields
    }
}

impl Analysis {
    /// Show page `page` of the format view instead of running the analysis,
    /// with the budget of a page. Call this on a fresh analysis of a module
    /// with a format view; it returns false for any other.
    pub fn with_page(&mut self, page: u16) -> bool {
        if self.exports.page.is_none() || !matches!(self.phase, Phase::Version) {
            return false;
        }
        self.first_page = Some(page);
        self.paged = true;
        self.budget = MAX_PAGE_FUEL;
        self.run_time = MAX_PAGE_TIME;
        self.long = false;
        true
    }

    /// Whether the calls are the pages of a format view.
    #[must_use]
    pub const fn paged(&self) -> bool {
        self.paged
    }

    /// Ask for another page after the last call returned a report.
    /// [`Self::step`] then gives it. Returns false unless this is a format
    /// view whose last call succeeded.
    pub fn page(&mut self, page: u16) -> bool {
        if !self.paged || !matches!(self.phase, Phase::Finished) {
            return false;
        }
        self.restart();
        self.derived.clear();
        self.phase = Phase::Page(page);
        true
    }

    /// Pass the bytes the user entered for field `field` to the module, which
    /// answers with a proposal: a report whose [`Report::edited`] has the
    /// ranges to change, or none with a message that says why. Returns false
    /// unless this is a format view with `capability=edit` whose last call
    /// succeeded, or when the value is not one to 64 bytes.
    pub fn edit_field(&mut self, field: u16, value: Vec<u8>) -> bool {
        if !self.paged
            || self.screens
            || !self.rights.fields
            || !matches!(self.phase, Phase::Finished)
            || value.is_empty()
            || value.len() > usize::from(hiewbie_core::format_view::MAX_TEXT_FIELD_BYTES)
        {
            return false;
        }
        self.restart();
        self.field = Some(value);
        self.phase = Phase::FieldInput(field);
        true
    }

    pub(crate) fn restart(&mut self) {
        self.field = None;
        self.network.reset();
        self.used = 0;
        self.progress = None;
        self.shown = None;
        self.budget = MAX_PAGE_FUEL;
        self.run_time = MAX_PAGE_TIME;
    }
}

/// Reads the records that a page adds to a report.
#[derive(Default)]
pub(crate) struct PageParser {
    page: FormatPage,
    /// The last record was the `W` of a choice field or one of its options.
    options: bool,
}

impl PageParser {
    /// Whether the row at `row` opens a child page.
    pub(crate) fn opens_page(&self, row: usize) -> bool {
        self.page.link(row).is_some()
    }

    /// Read a `P`, `W` or `O` record. Returns false for any other line, which
    /// the report reads itself.
    pub(crate) fn record(
        &mut self,
        line: &str,
        report: &mut Report,
        document_len: u64,
        rights: &Rights,
    ) -> Result<bool, Rejection> {
        let options = std::mem::take(&mut self.options);
        if let Some(fields) = line.strip_prefix("P ") {
            const FORM: &str = "expected P <page> <title>";
            let (page, title) = fields.split_once(' ').ok_or(Rejection::Output(FORM))?;
            let page = canonical(page)
                .and_then(|page| u16::try_from(page).ok())
                .filter(|page| *page > 0)
                .ok_or(Rejection::Output(
                    "a child page has a number from 1 to 65535",
                ))?;
            if self.page.links.len() == MAX_PAGE_LINKS {
                return Err(Rejection::Output("a page has at most 64 child pages"));
            }
            if report.view.len() == MAX_VIEW_ROWS {
                return Err(Rejection::Output("more than 4096 view rows"));
            }
            if title.trim().is_empty() {
                return Err(Rejection::Output("a child page needs a title"));
            }
            self.page.links.push(PageLink {
                row: report.view.len(),
                page,
            });
            report.view.push(ViewRow {
                text: view_text(title)?,
                link: None,
                command: None,
                effect: None,
                styles: Vec::new(),
                parts: Vec::new(),
            });
            return Ok(true);
        }
        if let Some(fields) = line.strip_prefix("W ") {
            if !rights.fields {
                return Err(Rejection::Output(
                    "a field needs capability=edit in the manifest",
                ));
            }
            let field = parse_field(fields, document_len)?;
            if self.page.fields.len() == MAX_PAGE_FIELDS {
                return Err(Rejection::Output("a page has at most 256 fields"));
            }
            if self
                .page
                .fields
                .iter()
                .any(|other| other.field.id == field.id)
            {
                return Err(Rejection::Output(
                    "two fields of a page have the same number",
                ));
            }
            let index = report
                .view
                .len()
                .checked_sub(1)
                .ok_or(Rejection::Output("a field needs a view row before it"))?;
            if self.opens_page(index) || self.page.field(index).is_some() {
                return Err(Rejection::Output(
                    "a field needs a row of its own that opens no page",
                ));
            }
            let row = &mut report.view[index];
            if row.command.is_some() || row.effect.is_some() {
                return Err(Rejection::Output(
                    "a field needs a view row without a command",
                ));
            }
            // Enter goes to the bytes of the field, unless the row goes
            // somewhere else.
            row.link
                .get_or_insert((field.offset.get(), u64::from(field.len)));
            self.options = field.kind == FieldKind::Choice;
            self.page.fields.push(FieldRow { row: index, field });
            return Ok(true);
        }
        if let Some(fields) = line.strip_prefix("O ") {
            const FORM: &str = "expected O <value> <label>";
            let field =
                self.page
                    .fields
                    .last_mut()
                    .filter(|_| options)
                    .ok_or(Rejection::Output(
                        "an option needs a choice field or another option before it",
                    ))?;
            let (value, label) = fields.split_once(' ').ok_or(Rejection::Output(FORM))?;
            let value = canonical(value).ok_or(Rejection::Output(FORM))?;
            field
                .field
                .add_option(FieldOption {
                    value,
                    label: label.to_owned(),
                })
                .map_err(Rejection::Output)?;
            self.options = true;
            return Ok(true);
        }
        Ok(false)
    }

    /// The links and fields of the page, once every record is read.
    pub(crate) fn finish(self) -> Result<FormatPage, Rejection> {
        for field in &self.page.fields {
            if field.field.kind == FieldKind::Choice && field.field.options.is_empty() {
                return Err(Rejection::Output(
                    "a choice field needs at least one O record after it",
                ));
            }
        }
        Ok(self.page)
    }
}

/// A decimal number without a sign or leading zeros.
pub(crate) fn canonical(text: &str) -> Option<u64> {
    (text == "0" || !text.starts_with('0'))
        .then(|| decimal(text))
        .flatten()
}

/// Read `<field> <offset> <length> <kind> <name>`.
fn parse_field(fields: &str, document_len: u64) -> Result<FormatField, Rejection> {
    const FORM: &str = "expected W <field> <offset> <length> <kind> <name>";
    let mut parts = fields.splitn(5, ' ');
    let mut next = || parts.next().ok_or(Rejection::Output(FORM));
    let (id, offset, len, kind, name) = (next()?, next()?, next()?, next()?, next()?);
    let id = canonical(id)
        .and_then(|id| u16::try_from(id).ok())
        .ok_or(Rejection::Output("a field has a number from 0 to 65535"))?;
    let offset = canonical(offset).ok_or(Rejection::Output(FORM))?;
    let len = canonical(len)
        .and_then(|len| u8::try_from(len).ok())
        .ok_or(Rejection::Output(
            "a number, bits or choice field has 1 to 8 bytes, a text field 1 to 64",
        ))?;
    let kind = FieldKind::parse(kind).ok_or(Rejection::Output(
        "a field kind is uint-le, uint-be, bits, text or choice",
    ))?;
    let field = FormatField {
        id,
        offset: FileOffset::new(offset),
        len,
        kind,
        name: name.to_owned(),
        options: Vec::new(),
    };
    // The options come later; a choice field is checked again at the end.
    let check = FormatField {
        kind: if kind == FieldKind::Choice {
            FieldKind::UintLe
        } else {
            kind
        },
        ..field.clone()
    };
    check.check(document_len).map_err(Rejection::Output)?;
    Ok(field)
}

/// Read the reply to an edited field: `E <offset> <hex bytes>` records, in
/// order and apart inside the document, and at most one `M` record.
pub(crate) fn parse_field_reply(reply: &[u8], document_len: u64) -> Result<Report, Rejection> {
    let text =
        std::str::from_utf8(reply).map_err(|_| Rejection::Output("the reply is not UTF-8"))?;
    let mut report = Report::default();
    let mut patches = Patches::new("a field proposes at most 16 ranges");
    for line in text.lines() {
        if let Some(message) = line.strip_prefix("M ") {
            if report.message.is_some() {
                return Err(Rejection::Output("more than one message"));
            }
            report.message = Some(label(message, MAX_MESSAGE_CHARS)?);
        } else if let Some(fields) = line.strip_prefix("E ") {
            patches.record(fields, document_len)?;
        } else if !line.is_empty() {
            return Err(Rejection::Output(
                "the reply to a field has only E records and one M record",
            ));
        }
    }
    report.edited = patches.finish();
    Ok(report)
}

/// The `E <offset> <hex bytes>` records of a proposal: at most
/// [`MAX_FIELD_PATCHES`] ranges of 1 to [`MAX_PATCH_BYTES`] bytes, in order
/// and apart inside the document, within 64 KiB of the first.
pub(crate) struct Patches {
    patches: Vec<(FileOffset, Vec<u8>)>,
    /// The refusal of one range too many.
    too_many: &'static str,
}

impl Patches {
    pub(crate) const fn new(too_many: &'static str) -> Self {
        Self {
            patches: Vec::new(),
            too_many,
        }
    }

    /// Read the fields of one `E` record.
    pub(crate) fn record(&mut self, fields: &str, document_len: u64) -> Result<(), Rejection> {
        const FORM: &str = "expected E <offset> <hexadecimal bytes>";
        let patches = &mut self.patches;
        if patches.len() == MAX_FIELD_PATCHES {
            return Err(Rejection::Output(self.too_many));
        }
        let (offset, digits) = fields.split_once(' ').ok_or(Rejection::Output(FORM))?;
        let offset = canonical(offset).ok_or(Rejection::Output(FORM))?;
        if digits.is_empty()
            || digits.len() % 2 != 0
            || digits.len() > 2 * MAX_PATCH_BYTES
            || !digits.bytes().all(|digit| digit.is_ascii_hexdigit())
        {
            return Err(Rejection::Output(
                "a proposed range has 1 to 256 bytes in hexadecimal pairs",
            ));
        }
        let bytes: Vec<u8> = (0..digits.len())
            .step_by(2)
            .filter_map(|at| u8::from_str_radix(&digits[at..at + 2], 16).ok())
            .collect();
        let end = offset
            .checked_add(bytes.len() as u64)
            .filter(|end| *end <= document_len)
            .ok_or(Rejection::Output(
                "a proposed range lies outside the document",
            ))?;
        if let Some((last, last_bytes)) = patches.last()
            && offset < last.get() + last_bytes.len() as u64
        {
            return Err(Rejection::Output(
                "proposed ranges must be in order and not overlap",
            ));
        }
        if let Some((first, _)) = patches.first()
            && end - first.get() > hiewbie_core::MAX_EDIT_BYTES as u64
        {
            return Err(Rejection::Output("proposed ranges span more than 64 KiB"));
        }
        patches.push((FileOffset::new(offset), bytes));
        Ok(())
    }

    /// The proposal, or `None` without `E` records.
    pub(crate) fn finish(self) -> Option<Edited> {
        (!self.patches.is_empty()).then_some(Edited::Fields(self.patches))
    }
}
