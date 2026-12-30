use super::{BinaryFormat, ByteSource, Editor, Effect, Error, FileRange, ViewMode, analysis_error};
use crate::formats::{Executable, StructureRef};
use crate::instructions::DecodeStatus;

/// A checked Decode instruction and the revision of its relocation metadata.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InstructionRelocations {
    pub instruction: FileRange,
    pub incomplete: bool,
    generation: u64,
}

impl InstructionRelocations {
    /// Explain when the available list may be incomplete.
    pub fn warning(self) -> Option<&'static str> {
        self.incomplete.then_some("Relocation table is incomplete")
    }
}

/// A verified relocation record and the span it writes when loaded.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InstructionRelocation {
    pub selection: StructureRef,
    pub kind: &'static str,
    pub write: FileRange,
    pub record: FileRange,
}

impl InstructionRelocation {
    pub fn label(self) -> String {
        let start = self.write.offset.get();
        let end = start.saturating_add(self.write.len.saturating_sub(1));
        format!(
            "{:<11} bytes {start:08X}–{end:08X}  record {:08X}",
            self.kind,
            self.record.offset.get()
        )
    }
}

impl<S: ByteSource> Editor<S> {
    /// Mark the bytes written by the loader in one Hex or Decode row.
    /// The widest fixed Hex row is 64 bytes. Spans can straddle rows.
    #[must_use]
    pub fn relocation_marks(&self, span: FileRange) -> [bool; 64] {
        let mut marks = [false; 64];
        let Some(image) = self.executable() else {
            return marks;
        };
        if !matches!(
            image.format,
            BinaryFormat::Mz | BinaryFormat::Pe32 | BinaryFormat::Pe64
        ) || self.analysis.context().raw
        {
            return marks;
        }
        let len = span.len.min(marks.len() as u64);
        let start = span.offset.get();
        for (write, _, _) in image.relocation_writes(FileRange { len, ..span }) {
            let from = write.offset.get().saturating_sub(start);
            let end = write
                .offset
                .get()
                .saturating_add(write.len)
                .saturating_sub(start);
            marks[from as usize..end.min(len) as usize].fill(true);
        }
        marks
    }

    pub(super) fn instruction_relocation_image(&self) -> Result<&Executable, Error> {
        if self.mode != ViewMode::Code || self.is_editing() {
            return Err(Error::Unavailable("Select an instruction in Decode view"));
        }
        if self.decode_context().raw {
            return Err(Error::Unavailable(
                "Instruction relocations need a mapped DOS or PE image",
            ));
        }
        self.executable()
            .filter(|image| {
                matches!(
                    image.format,
                    BinaryFormat::Mz | BinaryFormat::Pe32 | BinaryFormat::Pe64
                )
            })
            .ok_or(Error::Unavailable(
                "Instruction relocations are available for DOS MZ and PE images",
            ))
    }

    /// Resolve the selected instruction using its displayed row boundary.
    pub fn instruction_relocations(&mut self) -> Result<InstructionRelocations, Error> {
        self.refresh_analysis();
        let image = self.instruction_relocation_image()?;
        let incomplete = if image.format == BinaryFormat::Mz {
            !image.dos_relocations_complete()
        } else {
            !image.base_relocations_available()
        };
        let generation = self.document.generation();
        let cursor = self.cursor;
        let start = self
            .analysis
            .numbered_window
            .filter(|window| window.generation == generation)
            .and_then(|window| window.selected_row)
            .filter(|(start, end)| *start <= cursor && cursor.get() < *end)
            .map_or(cursor, |(start, _)| start);
        let row = self
            .analysis
            .rows(&mut self.document, start, 1, false, true, None)?
            .into_iter()
            .find(|row| {
                row.mapped
                    && row.contains(cursor)
                    && row.instruction.status == DecodeStatus::Decoded
            })
            .ok_or_else(|| analysis_error("No complete decoded instruction at the cursor"))?;
        Ok(InstructionRelocations {
            instruction: FileRange {
                offset: row.offset,
                len: row.instruction.length as u64,
            },
            incomplete,
            generation,
        })
    }

    /// Return checked writes for a query while its image and bytes remain current.
    pub fn instruction_relocation_rows(
        &self,
        query: InstructionRelocations,
    ) -> impl Iterator<Item = InstructionRelocation> {
        self.executable()
            .filter(move |image| {
                image.generation == query.generation
                    && image.generation != u64::MAX
                    && !self.decode_context().raw
            })
            .into_iter()
            .flat_map(move |image| {
                image
                    .relocation_writes_overlapping(query.instruction)
                    .filter_map(|(index, kind, record)| {
                        Some(InstructionRelocation {
                            selection: image.structure_ref(index)?,
                            kind,
                            write: record.target?,
                            record: record.record,
                        })
                    })
            })
    }

    /// Open a matching record in Hex and save the current Decode location.
    pub fn goto_instruction_relocation(
        &mut self,
        selection: StructureRef,
    ) -> Result<Effect, Error> {
        let query = self.instruction_relocations()?;
        let offset = self
            .instruction_relocation_rows(query)
            .find_map(|row| (row.selection == selection).then_some(row.record.offset))
            .ok_or_else(|| {
                analysis_error("The relocation selection no longer matches this instruction")
            })?;
        if self.document.read_at(offset, &mut [0])? != 1 {
            return Err(analysis_error(
                "The relocation record is no longer backed by the document",
            ));
        }
        let top = self
            .analysis
            .numbered_window
            .filter(|window| window.generation == query.generation)
            .map_or(query.instruction.offset, |window| window.start);
        Ok(self.open_code_operand(offset, top))
    }
}
