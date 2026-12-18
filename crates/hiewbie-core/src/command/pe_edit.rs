//! Stage reviewed PE header and section-table changes.

use std::sync::Arc;

use super::Editor;
use crate::document::LiteralReplacement;
use crate::formats::pe_edit::{self, FieldValues, PeField, PeReview, SectionTable};
use crate::{ByteSource, Error};

fn no_image() -> Error {
    Error::Analysis("PE header editing requires a current PE image".into())
}

impl<S: ByteSource> Editor<S> {
    /// The PE header rows and their stored bytes.
    pub fn pe_header_values(&mut self) -> Result<(Vec<PeField>, FieldValues), Error> {
        let image = self
            .analysis
            .executable
            .as_ref()
            .filter(|_| self.analysis.is_current(&self.document))
            .ok_or_else(no_image)?;
        let fields = pe_edit::header_fields(image)?;
        let values = FieldValues::read(&mut self.document, &fields)?;
        Ok((fields, values))
    }

    /// A working copy of the stored PE section headers.
    pub fn pe_section_table(&mut self) -> Result<SectionTable, Error> {
        let image = self
            .analysis
            .executable
            .as_ref()
            .filter(|_| self.analysis.is_current(&self.document))
            .ok_or_else(no_image)?;
        SectionTable::read(&mut self.document, image)
    }

    /// Stage a reviewed PE change as one undoable transaction.
    ///
    /// The review must belong to the current revision, and every replaced
    /// byte must still hold its reviewed value. Validation precedes mutation;
    /// a changed document enters edit mode, a no-op leaves it as it was.
    pub fn stage_pe_review(&mut self, review: &PeReview) -> Result<bool, Error> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        if !review.revision().matches(&self.document) {
            return Err(stale());
        }
        if !self.is_editing() && self.document.is_dirty() {
            return Err(Error::Unavailable(
                "Resolve pending edits before editing the PE header",
            ));
        }
        let mut replacements = Vec::with_capacity(review.reviewed().len());
        for change in review.reviewed() {
            let mut stored = vec![0; change.before.len()];
            if self.document.read_at(change.offset, &mut stored)? != stored.len()
                || stored != change.before
            {
                return Err(stale());
            }
            // An empty `before` inserts the new bytes.
            replacements.push(LiteralReplacement {
                offset: change.offset,
                removed: change.before.len() as u64,
                bytes: change.after.clone(),
            });
        }
        let changed = self.document.replace_many_literal(&replacements)?;
        if changed {
            self.interrupt_recording("A PE header edit has no portable command");
            self.edit_session.get_or_insert_with(|| Arc::new(()));
            self.insert_mode = false;
        }
        Ok(changed)
    }
}

fn stale() -> Error {
    Error::Analysis("The PE header changed after review; reopen it".into())
}
