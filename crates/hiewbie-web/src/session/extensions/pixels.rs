//! The pixels view of an extension (ADR 0015, pixels point 1) in the
//! browser session. The page draws the grid on a canvas; the session owns
//! the cell cursor and the review of what the reply to a key proposes, as the
//! native editor does.

use hiewbie_core::extensions::{Decision, Edited, Permission, ProposedEdit};
use hiewbie_core::pixels::{CellCursor, PixelGrid};
use hiewbie_core::{ByteSource, Command, DocumentRevision, Error, FileOffset};
use serde::Serialize;

use super::{ExtensionResults, ResidentExtension, Session};

/// The cursor of a pixels view and the grid that a proposal replaced.
#[derive(Debug)]
pub(in crate::session) struct PixelState {
    pub(super) cursor: CellCursor,
    /// The grid and the module's message before the reply to a key showed a
    /// proposal, until the user decides about it.
    pub(super) before: Option<(PixelGrid, Option<String>)>,
}

impl PixelState {
    pub(super) const fn new() -> Self {
        Self {
            cursor: CellCursor { x: 0, y: 0 },
            before: None,
        }
    }
}

/// What the page draws of a pixels view.
#[derive(Serialize, Debug, Eq, PartialEq)]
pub(in crate::session) struct PixelFrame {
    pub(in crate::session) width: u16,
    pub(in crate::session) height: u16,
    /// `#rrggbb` for each palette index; empty for an index the plugin did
    /// not declare.
    pub(in crate::session) palette: Vec<String>,
    /// One string of hexadecimal digits for each row.
    pub(in crate::session) rows: Vec<String>,
    pub(in crate::session) x: u16,
    pub(in crate::session) y: u16,
    /// The cell, its palette index and its bytes, as the native view says.
    pub(in crate::session) cell: String,
}

impl PixelFrame {
    pub(super) fn new(grid: &PixelGrid, cursor: CellCursor) -> Self {
        let mut palette = vec![String::new(); hiewbie_core::pixels::MAX_PALETTE];
        for (index, [r, g, b]) in grid.palette() {
            palette[usize::from(index)] = format!("#{r:02x}{g:02x}{b:02x}");
        }
        let CellCursor { x, y } = cursor;
        let cell = match (grid.index(x, y), grid.range_at(x, y)) {
            (None, _) => "No cells".into(),
            (Some(index), Some(range)) => {
                format!("Cell {x},{y} = {index:X}  FO {:08X}", range.offset.get())
            }
            (Some(index), None) => format!("Cell {x},{y} = {index:X}  no bytes"),
        };
        Self {
            width: grid.width(),
            height: grid.height(),
            palette,
            rows: (0..grid.height())
                .map(|row| {
                    grid.row(row)
                        .iter()
                        .map(|index| char::from(b"0123456789abcdef"[usize::from(*index)]))
                        .collect()
                })
                .collect(),
            x,
            y,
            cell,
        }
    }
}

impl ResidentExtension {
    pub(super) fn grid(&self) -> Option<&PixelGrid> {
        self.pixels.as_ref()?;
        self.report.pixels.as_ref()
    }

    /// Select the cell at `column` of `row`, within the grid.
    pub(super) fn select_cell(&mut self, row: usize, column: usize) -> Option<CellCursor> {
        let clamp = |value: usize| u16::try_from(value).unwrap_or(u16::MAX);
        let grid = self.report.pixels.as_ref()?;
        let cursor = CellCursor {
            x: clamp(column),
            y: clamp(row),
        }
        .fit(grid);
        self.pixels.as_mut()?.cursor = cursor;
        Some(cursor)
    }
}

impl<S: ByteSource> Session<S> {
    /// The reply to a key proposed bytes. The extension's decision for edits
    /// applies or discards them; otherwise the results panel reviews them,
    /// while the view shows the cells as they would be.
    pub(super) fn review_cells(
        &mut self,
        ticket: u32,
        edited: Edited,
        revision: DocumentRevision,
        message: Option<String>,
    ) -> Result<(), Error> {
        let Some(resident) = &self.extension_resident else {
            return Ok(());
        };
        let manifest = resident.manifest.clone();
        if let Some(reason) = self.editor.extension_edit_blocker(&manifest) {
            self.discard_cells(format!("Proposed changes discarded: {reason}"));
            return Ok(());
        }
        let proposal = match ProposedEdit::new(
            self.editor.document_mut(),
            FileOffset::new(0),
            revision.clone(),
            Vec::new(),
            edited,
        ) {
            Ok(Some(proposal)) => proposal,
            Ok(None) => {
                self.discard_cells(
                    message.unwrap_or_else(|| "The cells already have these bytes".into()),
                );
                return Ok(());
            }
            Err(error) => {
                self.discard_cells(format!("Proposed changes discarded: {error}"));
                return Ok(());
            }
        };
        match self.extension_grants.decision(&manifest, Permission::Edits) {
            Some(Decision::Allow) => {
                let staged = format!(
                    "{}; {} edits allowed · F9 saves · Undo reverts",
                    proposal.staged(),
                    manifest.name
                );
                self.stage_cells(&proposal, staged)?;
            }
            Some(Decision::Deny) => {
                self.discard_cells("Proposed changes discarded: edits denied".into());
            }
            None => {
                self.extension_results = Some(ExtensionResults {
                    return_row: None,
                    ticket,
                    manifest,
                    message,
                    base: FileOffset::new(0),
                    revision,
                    findings: Vec::new(),
                    view: Vec::new(),
                    derived: None,
                    proposal: Some(proposal),
                    guest: None,
                    unavailable: Vec::new(),
                    live: false,
                    earlier: 0,
                    problem: None,
                    cells: true,
                });
            }
        }
        Ok(())
    }

    /// Stage the bytes the reply to a key proposed, as one undoable step.
    pub(super) fn stage_cells(
        &mut self,
        proposal: &ProposedEdit,
        staged: String,
    ) -> Result<(), Error> {
        self.capture_viewport();
        if let Err(error) = self.editor.apply_extension_field_edit(proposal) {
            self.discard_cells(error.to_string());
            return Err(error);
        }
        self.extension_results = None;
        self.low_nibble = false;
        self.ascii_input = false;
        if let Some(state) = self
            .extension_resident
            .as_mut()
            .and_then(|resident| resident.pixels.as_mut())
        {
            state.before = None;
        }
        self.status = staged;
        Ok(())
    }

    /// Show the grid from before the proposal again, and say why.
    pub(super) fn discard_cells(&mut self, status: String) {
        if let Some(resident) = &mut self.extension_resident
            && let Some(state) = &mut resident.pixels
            && let Some((before, message)) = state.before.take()
        {
            state.cursor = state.cursor.fit(&before);
            resident.report.pixels = Some(before);
            resident.report.message = message;
        }
        if self
            .extension_results
            .as_ref()
            .is_some_and(|results| results.cells)
        {
            self.extension_results = None;
        }
        self.status = status;
    }

    /// Go to the bytes behind the selected cell.
    pub(super) fn open_cell(&mut self, row: usize, column: usize) -> Result<(), Error> {
        let resident = self
            .extension_resident
            .as_mut()
            .ok_or(Error::Unavailable("No resident extension view is open"))?;
        let CellCursor { x, y } = resident
            .select_cell(row, column)
            .ok_or(Error::Unavailable("The pixels view has no cells"))?;
        let offset = resident
            .grid()
            .and_then(|grid| grid.range_at(x, y))
            .map(|range| range.offset)
            .ok_or(Error::Unavailable("This cell has no bytes"))?;
        resident.focused = false;
        self.capture_viewport();
        self.dispatch(Command::GotoFileTarget(offset))?;
        self.status = format!("Pixels view cell at {:016X}", offset.get());
        Ok(())
    }
}
