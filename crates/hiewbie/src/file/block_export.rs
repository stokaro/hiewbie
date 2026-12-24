use hiewbie_core::encoding::{self, EncodingId};
use hiewbie_core::strings::{StringEncoding, TextUtf8Decoder};
use hiewbie_core::{DisplayBase, DocumentRevision, Editor, formats::FileRange};

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExportOffset {
    Absolute(FileOffset),
    Append,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub enum ExportFormat {
    #[default]
    Raw,
    /// A complete, length-preserving byte map supplied by the caller.
    Xlt(Box<[u8; 256]>),
    /// Decode using the captured Text profile and write UTF-8.
    Utf8Text(StringEncoding),
    /// Decode UTF-16LE starting at the first selected byte and encode as OEM.
    UnicodeOem(EncodingId),
    /// Fixed 16-byte rows with file offsets, hexadecimal bytes, and character cells.
    PrintHex,
    /// File offsets, instruction bytes, and disassembly from the active profile.
    PrintCode,
}

impl ExportFormat {
    pub const fn is_printed(&self) -> bool {
        matches!(self, Self::PrintHex | Self::PrintCode)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExportProgress {
    Indexing(hiewbie_core::encoding::DecoderIndexPosition),
    Staging { done: u64, total: u64 },
    Complete { block_bytes: u64 },
}

/// A cancellable native export. The named output changes only at commit.
/// Dropping this value before commit removes its sibling temporary file.
#[derive(Debug)]
pub struct BlockExport {
    destination: PathBuf,
    previous: Option<FileSource>,
    temporary: Option<tempfile::NamedTempFile>,
    source_range: FileRange,
    source_end: FileOffset,
    revision: DocumentRevision,
    format: ExportFormat,
    text: Option<TextStage>,
    whole_file: bool,
    destination_start: u64,
    destination_end: u64,
    output_len: u64,
    position: u64,
    buffer: Vec<u8>,
    /// The printed text goes to the clipboard and not to `destination`,
    /// up to this many bytes.
    clipboard: Option<u64>,
}

#[derive(Debug, Default)]
struct TextStage {
    decoder: Option<TextUtf8Decoder>,
    source_prepared: bool,
    consumed: u64,
    output: Vec<u8>,
}

impl BlockExport {
    /// Prepare a private output. `Ok(None)` requests confirmation for an
    /// existing destination. A new destination is committed without clobbering
    /// a file created by another process while the export was staging.
    pub fn begin(
        document: &Document<FileSource>,
        source_range: FileRange,
        path: &Path,
        offset: ExportOffset,
        replace_existing: bool,
    ) -> Result<Option<Self>, SaveError> {
        Self::begin_with_format(
            document,
            source_range,
            path,
            offset,
            replace_existing,
            ExportFormat::Raw,
        )
    }

    /// Stage a block with an explicit output representation.
    pub fn begin_with_format(
        document: &Document<FileSource>,
        source_range: FileRange,
        path: &Path,
        offset: ExportOffset,
        replace_existing: bool,
        format: ExportFormat,
    ) -> Result<Option<Self>, SaveError> {
        let whole_file = format.is_printed();
        if whole_file && offset != ExportOffset::Absolute(FileOffset::new(0)) {
            return Err(SaveError::Unsupported(
                "printed blocks replace a whole file",
            ));
        }
        Self::begin_operation(
            document,
            source_range,
            Some(path),
            offset,
            replace_existing,
            format,
            whole_file,
        )
    }

    /// Stage a printed block for the clipboard, as HIEW 8.63 does for `*`.
    /// The text is staged in the temporary directory and read back whole,
    /// so staging stops once it exceeds `limit` bytes.
    pub fn begin_clipboard(
        document: &Document<FileSource>,
        source_range: FileRange,
        format: ExportFormat,
        limit: u64,
    ) -> Result<Self, SaveError> {
        if !format.is_printed() {
            return Err(SaveError::Unsupported(
                "only a printed block goes to the clipboard",
            ));
        }
        let mut export = Self::begin_operation(
            document,
            source_range,
            None,
            ExportOffset::Absolute(FileOffset::new(0)),
            false,
            format,
            true,
        )?
        .ok_or(SaveError::Unsupported(
            "the clipboard stage was not created",
        ))?;
        export.clipboard = Some(limit);
        Ok(export)
    }

    pub const fn is_clipboard(&self) -> bool {
        self.clipboard.is_some()
    }

    /// The staged text of a clipboard export, for the same document revision.
    pub fn take_text(mut self, document: &Document<FileSource>) -> Result<String, SaveError> {
        if !self.is_clipboard() || !self.is_staged() {
            return Err(SaveError::Unsupported("the clipboard text is not staged"));
        }
        self.validate_revision(document)?;
        self.check_clipboard_limit()?;
        let mut temporary = self.temporary.take().ok_or(SaveError::Unsupported(
            "block export has no temporary output",
        ))?;
        let file = temporary.as_file_mut();
        save_io(
            "reading the staged clipboard text",
            file.seek(io::SeekFrom::Start(0)),
        )?;
        let mut text = Vec::with_capacity(self.output_len as usize);
        save_io(
            "reading the staged clipboard text",
            file.take(self.output_len).read_to_end(&mut text),
        )?;
        String::from_utf8(text)
            .map_err(|_| SaveError::Unsupported("the printed block is not valid text"))
    }

    fn check_clipboard_limit(&self) -> Result<(), SaveError> {
        if self.clipboard.is_some_and(|limit| self.position > limit) {
            return Err(SaveError::Unsupported(
                "the printed block is too long for the clipboard",
            ));
        }
        Ok(())
    }

    /// Copy exactly one checked byte range to a whole output file.
    pub fn begin_range_copy(
        document: &Document<FileSource>,
        range: FileRange,
        path: &Path,
        replace_existing: bool,
    ) -> Result<Option<Self>, SaveError> {
        Self::begin_operation(
            document,
            range,
            Some(path),
            ExportOffset::Absolute(FileOffset::new(0)),
            replace_existing,
            ExportFormat::Raw,
            true,
        )
    }

    fn begin_operation(
        document: &Document<FileSource>,
        source_range: FileRange,
        path: Option<&Path>,
        offset: ExportOffset,
        replace_existing: bool,
        format: ExportFormat,
        whole_file: bool,
    ) -> Result<Option<Self>, SaveError> {
        let source_end = source_range
            .end()
            .ok()
            .filter(|end| source_range.len != 0 && end.get() <= document.len())
            .ok_or(SaveError::Unsupported(
                "block export requires a nonempty file range",
            ))?;
        let revision = document.revision()?;
        save_io(
            "checking the block source",
            document.source().check_unchanged(),
        )?;
        let temporary_only = path.is_none();
        let destination = match path {
            Some(path) => save_io("resolving the output file path", std::path::absolute(path))?,
            None => std::env::temp_dir(),
        };
        let previous = match fs::symlink_metadata(&destination) {
            _ if temporary_only => None,
            Ok(entry) if !entry.is_file() => {
                return Err(SaveError::Unsupported(
                    "block export requires a regular output path",
                ));
            }
            Ok(_) => {
                let output = save_io(
                    "opening the existing output",
                    FileSource::open(&destination),
                )?;
                if output.regular()?.handle == document.source().regular()?.handle {
                    return Err(SaveError::Unsupported(
                        "choose an output file distinct from the open document",
                    ));
                }
                Some(output)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return save_io("checking the output path", Err(error)),
        };
        if previous.is_some() && !replace_existing {
            return Ok(None);
        }
        let metadata = previous
            .as_ref()
            .map(FileSource::check_save_policy)
            .transpose()?;
        let previous_len = previous.as_ref().map_or(0, FileSource::len);
        let destination_start = match offset {
            ExportOffset::Absolute(offset) => offset.get(),
            ExportOffset::Append => previous_len,
        };
        let text = match &format {
            ExportFormat::Utf8Text(encoding) => Some(TextStage {
                decoder: Some(TextUtf8Decoder::new(encoding.clone(), source_range)?),
                source_prepared: !matches!(encoding, StringEncoding::Native(_)),
                ..TextStage::default()
            }),
            ExportFormat::UnicodeOem(_) => Some(TextStage {
                decoder: Some(TextUtf8Decoder::new(StringEncoding::Utf16Le, source_range)?),
                source_prepared: true,
                ..TextStage::default()
            }),
            ExportFormat::PrintHex | ExportFormat::PrintCode => Some(TextStage::default()),
            _ => None,
        };
        let destination_end = if text.is_some() {
            destination_start
        } else {
            destination_start
                .checked_add(source_range.len)
                .ok_or(SaveError::Unsupported(
                    "block output exceeds the maximum file offset",
                ))?
        };
        let parent = if temporary_only {
            destination.as_path()
        } else {
            destination.parent().ok_or(SaveError::Unsupported(
                "output path has no parent directory",
            ))?
        };
        let temporary = save_io(
            "creating the temporary block output",
            tempfile::Builder::new()
                .prefix(".hiewbie-block-")
                .tempfile_in(parent),
        )?;
        if let Some(metadata) = &metadata {
            check_replacement_owner(&temporary, metadata)?;
        }
        Ok(Some(Self {
            destination,
            previous,
            temporary: Some(temporary),
            source_range,
            source_end,
            revision,
            format,
            text,
            whole_file,
            destination_start,
            destination_end,
            output_len: if whole_file {
                destination_end
            } else {
                destination_end.max(previous_len)
            },
            position: 0,
            buffer: vec![0; MAX_READ_BYTES],
            clipboard: None,
        }))
    }

    /// Stage at most one copy buffer and commit on a subsequent event-loop tick.
    pub fn step(
        &mut self,
        document: &mut Document<FileSource>,
    ) -> Result<ExportProgress, SaveError> {
        let progress = self
            .advance(document)
            .and_then(|progress| self.check_clipboard_limit().map(|()| progress));
        if progress.is_err() {
            // A failed write may have advanced the temporary handle. Discard the
            // staging file so a retry must start from the beginning.
            self.temporary = None;
        }
        progress
    }

    /// A Decode dump uses the editor's current checked instruction profile.
    pub fn step_with_editor(
        &mut self,
        editor: &mut Editor<FileSource>,
    ) -> Result<ExportProgress, SaveError> {
        if self.format != ExportFormat::PrintCode || self.is_staged() {
            return self.step(editor.document_mut());
        }
        let result = self
            .stage_code(editor)
            .and_then(|progress| self.check_clipboard_limit().map(|()| progress));
        if result.is_err() {
            self.temporary = None;
        }
        result
    }

    fn stage_code(&mut self, editor: &mut Editor<FileSource>) -> Result<ExportProgress, SaveError> {
        self.validate_revision(editor.document())?;
        let temporary = self.temporary.as_mut().ok_or(SaveError::Unsupported(
            "this block export has already finished",
        ))?;
        let text = self
            .text
            .as_mut()
            .ok_or(SaveError::Unsupported("the printed block stage is missing"))?;
        let end = self.source_end;
        let start = FileOffset::new(self.source_range.offset.get() + text.consumed);
        let rows = editor.block_code_rows(start, end, 64)?;
        text.output.clear();
        let mut next = start.get();
        let width = dump_address_width(end);
        for row in rows {
            if row.offset.get() != next || row.offset >= end {
                break;
            }
            let instruction = &row.instruction;
            let remaining = end.get() - next;
            let complete = (instruction.length as u64) <= remaining;
            let bytes = &instruction.bytes()[..remaining.min(instruction.length as u64) as usize];
            write!(text.output, " {:0width$X}: ", next)?;
            for byte in bytes {
                write!(text.output, "{byte:02X} ")?;
            }
            if complete {
                // The dump has file offsets in its first column.
                let shown = editor.file_offset_text(&row, DisplayBase::default());
                writeln!(text.output, " {shown}\r")?;
            } else {
                text.output.extend_from_slice(b" [partial instruction]\r\n");
            }
            next += bytes.len() as u64;
        }
        if next == start.get() {
            return Err(SaveError::Unsupported(
                "unable to decode the selected block",
            ));
        }
        text.consumed += next - start.get();
        let end =
            self.position
                .checked_add(text.output.len() as u64)
                .ok_or(SaveError::Unsupported(
                    "block output exceeds the maximum file offset",
                ))?;
        save_io(
            "writing the temporary Decode dump",
            temporary.as_file_mut().write_all(&text.output),
        )?;
        self.position = end;
        self.destination_end = end;
        self.output_len = end;
        let (done, total) = self.progress();
        Ok(ExportProgress::Staging { done, total })
    }

    fn advance(
        &mut self,
        document: &mut Document<FileSource>,
    ) -> Result<ExportProgress, SaveError> {
        if self.temporary.is_none() {
            return Err(SaveError::Unsupported(
                "this block export has already finished",
            ));
        }
        if self.is_staged() {
            return Ok(ExportProgress::Complete {
                block_bytes: self.commit(document, &Publication::default())?,
            });
        }
        self.validate_revision(document)?;
        if self.position >= self.destination_start
            && let Some(text) = &mut self.text
            && !text.source_prepared
            && let Some(decoder) = &mut text.decoder
        {
            text.source_prepared = decoder.prepare_source_step(document, MAX_READ_BYTES)?;
            if let Some(position) = decoder.decoder_index_position() {
                return Ok(ExportProgress::Indexing(position));
            }
        }
        self.stage_chunk(document)?;
        let (done, total) = self.progress();
        Ok(ExportProgress::Staging { done, total })
    }

    pub const fn progress(&self) -> (u64, u64) {
        if let Some(text) = &self.text {
            (text.consumed, self.source_range.len)
        } else {
            (self.position, self.output_len)
        }
    }

    pub fn decoder_index_position(&self) -> Option<hiewbie_core::encoding::DecoderIndexPosition> {
        self.text
            .as_ref()?
            .decoder
            .as_ref()?
            .decoder_index_position()
    }

    /// The temporary contains all output bytes and has not been published.
    pub fn is_staged(&self) -> bool {
        self.position == self.output_len
            && self.temporary.is_some()
            && match &self.text {
                Some(text) => text.consumed == self.source_range.len,
                None => true,
            }
    }

    /// Publish a completed stage against the same logical document revision.
    pub fn publish(self, document: &Document<FileSource>) -> Result<u64, SaveError> {
        self.publish_with_publication(document, &Publication::default())
    }

    /// Notify the caller after publishing the output entry.
    pub fn publish_with_publication(
        mut self,
        document: &Document<FileSource>,
        publication: &Publication,
    ) -> Result<u64, SaveError> {
        if !self.is_staged() {
            return Err(SaveError::Unsupported("block export is not fully staged"));
        }
        if self.is_clipboard() {
            return Err(SaveError::Unsupported(
                "the printed block goes to the clipboard",
            ));
        }
        self.commit(document, publication)
    }

    fn validate_revision(&self, document: &Document<FileSource>) -> Result<(), SaveError> {
        if !self.revision.matches(document) {
            return Err(SaveError::Unsupported(
                "the document changed during block export",
            ));
        }
        Ok(())
    }

    fn stage_chunk(&mut self, document: &mut Document<FileSource>) -> Result<(), SaveError> {
        let temporary = self.temporary.as_mut().ok_or(SaveError::Unsupported(
            "block export has no temporary output",
        ))?;
        let position = self.position;
        let previous_len = self.previous.as_ref().map_or(0, FileSource::len);
        if position >= self.destination_start
            && let Some(text) = &mut self.text
            && text.consumed < self.source_range.len
        {
            let source = FileOffset::new(self.source_range.offset.get() + text.consumed);
            let budget = if self.format == ExportFormat::PrintHex {
                4096 - (source.get() % 16)
            } else {
                MAX_READ_BYTES as u64
            };
            let count = (self.source_range.len - text.consumed).min(budget) as usize;
            let input = &mut self.buffer[..count];
            if document.read_at(source, input)? != count {
                return Err(SaveError::Unsupported(
                    "the selected text range became shorter",
                ));
            }
            text.output.clear();
            if let Some(decoder) = &mut text.decoder {
                decoder.append(input, &mut text.output)?;
                if text.consumed + count as u64 == self.source_range.len {
                    decoder.finish()?;
                }
            } else if self.format == ExportFormat::PrintHex {
                print_hex_rows(
                    source,
                    input,
                    dump_address_width(self.source_end),
                    &mut text.output,
                )?;
            } else {
                return Err(SaveError::Unsupported(
                    "a Decode dump requires the active editor",
                ));
            }
            text.consumed += count as u64;
            let encoded;
            let output = if let ExportFormat::UnicodeOem(page) = self.format {
                let decoded = std::str::from_utf8(&text.output).map_err(io::Error::other)?;
                encoded = encoding::encode(page, decoded)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
                &encoded
            } else {
                &text.output
            };
            let end = position
                .checked_add(output.len() as u64)
                .ok_or(SaveError::Unsupported(
                    "block output exceeds the maximum file offset",
                ))?;
            save_io(
                "writing the temporary text output",
                temporary.as_file_mut().write_all(output),
            )?;
            self.position = end;
            self.destination_end = end;
            self.output_len = if self.whole_file {
                end
            } else {
                end.max(previous_len)
            };
            return Ok(());
        }
        let inside_block = (self.destination_start..self.destination_end).contains(&position);
        let boundary = if inside_block {
            self.destination_end
        } else if position < self.destination_start {
            if position >= previous_len {
                // Leave an implicit zero-filled gap. A single seek avoids work
                // proportional to an explicitly requested output offset.
                save_io(
                    "seeking to the block output offset",
                    temporary
                        .as_file_mut()
                        .seek(SeekFrom::Start(self.destination_start)),
                )?;
                self.position = self.destination_start;
                return Ok(());
            }
            self.destination_start.min(previous_len)
        } else {
            previous_len
        };
        let count = (boundary - position).min(MAX_READ_BYTES as u64) as usize;
        let output = &mut self.buffer[..count];
        if inside_block {
            let source_position = FileOffset::new(
                self.source_range.offset.get() + (position - self.destination_start),
            );
            document.read_at(source_position, output)?;
            if let ExportFormat::Xlt(map) = &self.format {
                for byte in output.iter_mut() {
                    *byte = map[usize::from(*byte)];
                }
            }
        } else if let Some(previous) = &mut self.previous {
            read_existing(previous, FileOffset::new(position), output)?;
        }
        save_io(
            "writing the temporary block output",
            temporary.as_file_mut().write_all(output),
        )?;
        self.position += count as u64;
        Ok(())
    }

    fn commit(
        &mut self,
        document: &Document<FileSource>,
        publication: &Publication,
    ) -> Result<u64, SaveError> {
        self.validate_revision(document)?;
        let temporary = self.temporary.take().ok_or(SaveError::Unsupported(
            "block export has no temporary output",
        ))?;
        publication.check_canceled()?;
        if let Some(previous) = &self.previous {
            let metadata = previous.check_save_policy()?;
            save_io(
                "preserving the output file permissions",
                temporary.as_file().set_permissions(metadata.permissions()),
            )?;
        }
        #[cfg(windows)]
        let temporary = normalize_temporary_attributes(temporary)?;
        save_io(
            "syncing the temporary block output",
            temporary.as_file().sync_all(),
        )?;
        save_io(
            "checking the block source before commit",
            document.source().check_unchanged(),
        )?;
        save_io(
            "checking the temporary block output",
            check_temporary_identity(&temporary),
        )?;
        if let Some(previous) = &self.previous {
            previous.check_save_policy()?;
            publication.perform(|| commit_temporary(temporary, &self.destination))?;
        } else {
            publication.perform(|| {
                save_io(
                    "creating the block output without replacing another file",
                    temporary
                        .persist_noclobber(&self.destination)
                        .map_err(|error| error.error),
                )
            })?;
        }
        Ok(self.destination_end - self.destination_start)
    }
}

fn dump_address_width(end: FileOffset) -> usize {
    if end.get() <= 1 << 32 { 8 } else { 16 }
}

fn print_hex_rows(
    start: FileOffset,
    mut input: &[u8],
    width: usize,
    output: &mut Vec<u8>,
) -> io::Result<()> {
    let aligned = start.get() & !15;
    for (row, offset) in (aligned..).step_by(16).enumerate() {
        let start_column = if row == 0 {
            (start.get() % 16) as usize
        } else {
            0
        };
        let count = (16 - start_column).min(input.len());
        let (bytes, tail) = input.split_at(count);
        write!(output, " {offset:0width$X}:  ")?;
        let mut character_cells = [b' '; 16];
        for (index, cell) in character_cells.iter_mut().enumerate() {
            if let Some(byte) = index
                .checked_sub(start_column)
                .and_then(|column| bytes.get(column))
            {
                write!(output, "{byte:02X}")?;
                *cell = if byte.is_ascii_control() || *byte > 0x7e {
                    b'.'
                } else {
                    *byte
                };
            } else {
                output.extend_from_slice(b"  ");
            }
            output.push(if matches!(index, 3 | 7 | 11) {
                b'-'
            } else {
                b' '
            });
        }
        output.push(b' ');
        output.extend_from_slice(&character_cells);
        output.extend_from_slice(b"\r\n");
        if tail.is_empty() {
            return Ok(());
        }
        input = tail;
    }
    Ok(())
}

pub(super) fn read_existing(
    source: &mut FileSource,
    start: FileOffset,
    mut buffer: &mut [u8],
) -> Result<(), SaveError> {
    let mut offset = start.get();
    while !buffer.is_empty() {
        let count = save_io(
            "reading existing output bytes",
            source.read_at(FileOffset::new(offset), buffer),
        )?;
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the output file was truncated",
            )
            .into());
        }
        offset += count as u64;
        buffer = &mut buffer[count..];
    }
    Ok(())
}
