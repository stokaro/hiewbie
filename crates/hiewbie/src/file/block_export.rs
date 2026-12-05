use hiewbie_core::strings::{StringEncoding, TextUtf8Decoder};
use hiewbie_core::{DocumentRevision, formats::FileRange};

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
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExportProgress {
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
    revision: DocumentRevision,
    format: ExportFormat,
    text: Option<TextStage>,
    destination_start: u64,
    destination_end: u64,
    output_len: u64,
    position: u64,
    buffer: Vec<u8>,
}

#[derive(Debug)]
struct TextStage {
    decoder: TextUtf8Decoder,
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
        Self::begin_operation(
            document,
            source_range,
            path,
            offset,
            replace_existing,
            format,
            false,
        )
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
            path,
            ExportOffset::Absolute(FileOffset::new(0)),
            replace_existing,
            ExportFormat::Raw,
            true,
        )
    }

    fn begin_operation(
        document: &Document<FileSource>,
        source_range: FileRange,
        path: &Path,
        offset: ExportOffset,
        replace_existing: bool,
        format: ExportFormat,
        whole_file: bool,
    ) -> Result<Option<Self>, SaveError> {
        if source_range.len == 0
            || source_range
                .end()
                .map_or(true, |end| end.get() > document.len())
        {
            return Err(SaveError::Unsupported(
                "block export requires a nonempty file range",
            ));
        }
        let revision = document.revision()?;
        save_io(
            "checking the block source",
            document.source().check_unchanged(),
        )?;
        let destination = save_io("resolving the output file path", std::path::absolute(path))?;
        let previous = match fs::symlink_metadata(&destination) {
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
                if output.handle == document.source().handle {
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
        let text = if let ExportFormat::Utf8Text(encoding) = &format {
            Some(TextStage {
                decoder: TextUtf8Decoder::new(encoding.clone(), source_range)?,
                consumed: 0,
                output: Vec::new(),
            })
        } else {
            None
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
        let parent = destination.parent().ok_or(SaveError::Unsupported(
            "output path has no parent directory",
        ))?;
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
            revision,
            format,
            text,
            destination_start,
            destination_end,
            output_len: if whole_file {
                destination_end
            } else {
                destination_end.max(previous_len)
            },
            position: 0,
            buffer: vec![0; MAX_READ_BYTES],
        }))
    }

    /// Stage at most one copy buffer and commit on a subsequent event-loop tick.
    pub fn step(
        &mut self,
        document: &mut Document<FileSource>,
    ) -> Result<ExportProgress, SaveError> {
        let progress = self.advance(document);
        if progress.is_err() {
            // A failed write may have advanced the temporary handle. Discard the
            // staging file so a retry must start from the beginning.
            self.temporary = None;
        }
        progress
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
            let count = (self.source_range.len - text.consumed).min(MAX_READ_BYTES as u64) as usize;
            let source = FileOffset::new(self.source_range.offset.get() + text.consumed);
            let input = &mut self.buffer[..count];
            if document.read_at(source, input)? != count {
                return Err(SaveError::Unsupported(
                    "the selected text range became shorter",
                ));
            }
            text.output.clear();
            text.decoder.append(input, &mut text.output)?;
            text.consumed += count as u64;
            if text.consumed == self.source_range.len {
                text.decoder.finish()?;
            }
            let end =
                position
                    .checked_add(text.output.len() as u64)
                    .ok_or(SaveError::Unsupported(
                        "block output exceeds the maximum file offset",
                    ))?;
            save_io(
                "writing the temporary text output",
                temporary.as_file_mut().write_all(&text.output),
            )?;
            self.position = end;
            self.destination_end = end;
            self.output_len = end.max(previous_len);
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

fn read_existing(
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
