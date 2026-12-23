//! The format-view point of ADR 0015: the exports of its module, its calls
//! and the bytes that a reply proposes. [`crate::screen`] has the keys and
//! the records.
//!
//! F8 starts the module with `hiewbie_screen(document length)`. The instance
//! stays while the document is open, and each key, click and answer is one
//! call of `hiewbie_event` on it. Every call has [`MAX_SCREEN_FUEL`] and
//! [`MAX_SCREEN_TIME`].

use hiewbie_core::FileOffset;
use hiewbie_core::extensions::Edited;
use hiewbie_core::format_view::{MAX_PATCH_BYTES, MAX_PATCHES};
use wasmi::{Module, ValType};

use crate::{Analysis, MAX_SCREEN_FUEL, MAX_SCREEN_TIME, Phase, Plugin, Rejection, decimal};

/// The exports of a module that `draws` the screens of F8: the first screen,
/// the keys and the answers of prompts.
pub(crate) fn check_exports(module: &Module, draws: bool) -> Result<(), Rejection> {
    let export = |name: &str| module.exports().find(|export| export.name() == name);
    match export("hiewbie_screen") {
        Some(_) if !draws => {
            return Err(Rejection::Manifest(
                "hiewbie_screen needs contributes=format-view",
            ));
        }
        Some(export) => match export.ty() {
            wasmi::ExternType::Func(ty)
                if ty.params() == [ValType::I64] && ty.results() == [ValType::I32] => {}
            _ => {
                return Err(Rejection::Manifest(
                    "hiewbie_screen takes (i64) and returns i32",
                ));
            }
        },
        None if draws => {
            return Err(Rejection::Manifest(
                "contributes=format-view needs a module that exports hiewbie_screen",
            ));
        }
        None => {}
    }
    if draws && (export("hiewbie_event").is_none() || export("hiewbie_input").is_none()) {
        return Err(Rejection::Manifest(
            "contributes=format-view needs a module that exports hiewbie_event and hiewbie_input",
        ));
    }
    Ok(())
}

impl Plugin {
    /// The F8 view that a `contributes=format-view` line declares.
    #[must_use]
    pub const fn format_view(&self) -> Option<&hiewbie_core::format_view::ContributedFormatView> {
        self.view.as_ref()
    }
}

impl Analysis {
    /// Draw the screens of F8 instead of running the analysis, with the
    /// budget of a screen. Call this on a fresh analysis of a module with a
    /// format view; it returns false for any other.
    pub fn with_screen(&mut self) -> bool {
        if self.exports.screen.is_none() || !matches!(self.phase, Phase::Version) {
            return false;
        }
        self.draws = true;
        self.budget = MAX_SCREEN_FUEL;
        self.run_time = MAX_SCREEN_TIME;
        self.long = false;
        true
    }

    /// Whether the calls draw the screens of a format view.
    #[must_use]
    pub const fn draws_screens(&self) -> bool {
        self.draws
    }

    /// Ask for the first screen again, as F8 does when the instance is there
    /// already. Returns false unless the last call of a format view
    /// succeeded.
    pub fn first_screen(&mut self) -> bool {
        if !self.draws || !matches!(self.phase, Phase::Finished) {
            return false;
        }
        self.restart();
        self.phase = Phase::Screen;
        true
    }

    /// Give the next call the budget of a screen and nothing of the last one.
    pub(crate) fn restart(&mut self) {
        self.answer = None;
        self.derived.clear();
        self.network.reset();
        self.used = 0;
        self.progress = None;
        self.shown = None;
        self.budget = MAX_SCREEN_FUEL;
        self.run_time = MAX_SCREEN_TIME;
    }
}

/// A decimal number without a sign or leading zeros.
pub(crate) fn canonical(text: &str) -> Option<u64> {
    (text == "0" || !text.starts_with('0'))
        .then(|| decimal(text))
        .flatten()
}

/// The `E <offset> <hex bytes>` records of a proposal: at most
/// [`MAX_PATCHES`] ranges of 1 to [`MAX_PATCH_BYTES`] bytes, in order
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
        if patches.len() == MAX_PATCHES {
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
