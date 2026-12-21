//! Shared document and transaction semantics for original HEM modules.
//!
//! Native helpers and the browser worker both send copied typed requests. This
//! crate answers them against the same editor state and turns ordered, possibly
//! overlapping writes into one reviewable edit. Guest memory and execution stay
//! outside this crate.

mod labels;

pub use labels::{Colored, Label, Labels};

use hiewbie_core::extensions::{Edited, ProposedEdit};
use hiewbie_core::formats::{BinaryFormat, FileRange, Rva, VirtualAddress};
use hiewbie_core::{
    ByteSource, Command, DocumentRevision, Editor, Error, FileOffset, LiteralReplacement,
    MAX_EDIT_BYTES, MAX_READ_BYTES,
};
use hiewbie_hem::abi::{self, find, names, status};
use hiewbie_hem::wire::{self, Reply, Request};

use labels::{Call, Existing};

/// The most bytes one invocation may write before the module gets an error.
pub const MAX_STAGED_BYTES: u64 = 256 << 20;

/// The current editor state as a module's registration compares it.
pub fn state_flags<S: ByteSource>(editor: &Editor<S>) -> u32 {
    let mode = match editor.mode() {
        hiewbie_core::ViewMode::Text => abi::flag::TEXT,
        hiewbie_core::ViewMode::Hex => abi::flag::HEX,
        hiewbie_core::ViewMode::Code => abi::flag::CODE,
    };
    let file = match editor.executable().map(|image| image.format) {
        Some(BinaryFormat::Pe32) => abi::flag::PE,
        Some(BinaryFormat::Pe64) => abi::flag::PE64,
        Some(BinaryFormat::Ne) => abi::flag::NE,
        Some(BinaryFormat::Le) => abi::flag::LE,
        Some(BinaryFormat::Lx) => abi::flag::LX,
        Some(BinaryFormat::Elf32) => abi::flag::ELF,
        Some(BinaryFormat::Elf64) => abi::flag::ELF64,
        Some(BinaryFormat::MachO32) => abi::flag::MACHO,
        Some(BinaryFormat::MachO64) => abi::flag::MACHO64,
        Some(BinaryFormat::Te32) => abi::flag::TE,
        Some(BinaryFormat::Te64) => abi::flag::TE64,
        _ => abi::flag::FILE,
    };
    let block = if editor
        .block_selection()
        .is_some_and(|block| block.range.len > 0)
    {
        abi::flag::MARKED_BLOCK
    } else {
        0
    };
    mode | file | block
}

/// A short hash of the path, which changes when another file is open.
pub fn path_hash(path: &str) -> u32 {
    // FNV-1a: modules compare it, nothing depends on its distribution.
    path.bytes().fold(0x811C_9DC5, |hash: u32, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// The most bytes the find service examines in one call.
const MAX_FIND_BYTES: u64 = 1 << 30;

struct Staged {
    offset: u64,
    bytes: Vec<u8>,
}

/// Problems found during a run. A module may call an unsupported service
/// thousands of times, so a repeated note is counted, not repeated.
#[derive(Default)]
pub struct Notes(Vec<(String, u32)>);

impl Notes {
    pub fn push(&mut self, note: impl Into<String>) {
        let note = note.into();
        match self.0.iter_mut().find(|(text, _)| *text == note) {
            Some((_, count)) => *count = count.saturating_add(1),
            None => self.0.push((note, 1)),
        }
    }

    /// Removes one occurrence of `note` when it is the latest note, because
    /// the frontend shows it elsewhere, such as the reason a run stopped.
    pub fn remove_latest(&mut self, note: &str) {
        if let Some((text, count)) = self.0.last_mut()
            && text == note
        {
            if *count > 1 {
                *count -= 1;
            } else {
                self.0.pop();
            }
        }
    }

    /// One line per note, with the number of times it happened.
    pub fn lines(&self) -> Vec<String> {
        self.0
            .iter()
            .map(|(text, count)| match count {
                1 => text.clone(),
                count => format!("{text} ({count} times)"),
            })
            .collect()
    }
}

/// The last pattern of the find service, for a search that continues.
struct LastFind {
    flags: i32,
    data: Vec<u8>,
    mask: Option<Vec<u8>>,
    found: u64,
}

/// What one invocation did to the document, kept until it returns.
pub struct Gateway {
    path: String,
    revision: Option<DocumentRevision>,
    writable: bool,
    staged: Vec<Staged>,
    staged_bytes: u64,
    document_output: Option<Vec<u8>>,
    /// What the module set with SetErrorMsg.
    pub error: Option<String>,
    /// Problems the helper or this gateway found in the module's calls.
    pub notes: Notes,
    last_find: Option<LastFind>,
    /// The names, comments and colors the module proposes.
    pub labels: Labels,
}

/// Returns how a gateway call that needs the user is answered.
pub enum Served {
    Reply(Reply),
    /// The frontend answers.
    User(Request),
}

impl Gateway {
    pub fn new<S: ByteSource>(editor: &mut Editor<S>, path: &str) -> Self {
        Self {
            path: path.to_owned(),
            revision: editor.document().revision().ok(),
            writable: false,
            staged: Vec::new(),
            staged_bytes: 0,
            document_output: None,
            error: None,
            notes: Notes::default(),
            last_find: None,
            labels: Labels::default(),
        }
    }

    /// Reads the logical document with what the module wrote so far.
    fn read<S: ByteSource>(
        &self,
        editor: &mut Editor<S>,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>, Error> {
        let mut bytes = read_document(editor, offset, length)?;
        let end = offset + bytes.len() as u64;
        for write in &self.staged {
            let write_end = write.offset + write.bytes.len() as u64;
            let start = write.offset.max(offset);
            let stop = write_end.min(end);
            if start < stop {
                let source = (start - write.offset) as usize..(stop - write.offset) as usize;
                let target = (start - offset) as usize;
                bytes[target..target + source.len()].copy_from_slice(&write.bytes[source]);
            }
        }
        Ok(bytes)
    }

    /// Answers a call from the document, or passes it to the frontend.
    pub fn serve<S: ByteSource>(&mut self, editor: &mut Editor<S>, request: Request) -> Served {
        let reply = match request {
            Request::GetData => Reply::Data {
                path: self.path.clone(),
                length: editor.document().len(),
                cursor: editor.cursor().get(),
                block: editor
                    .block_selection()
                    .filter(|block| block.range.len > 0)
                    .map(|block| {
                        let first = block.range.offset.get();
                        (first, first + block.range.len - 1)
                    }),
            },
            Request::OpenForWrite if editor.is_read_only() => Reply::Status(status::READ_ONLY),
            Request::OpenForWrite => {
                self.writable = true;
                Reply::Status(status::OK)
            }
            Request::Read { offset, length } => {
                match self.read(editor, offset, length.min(wire::CHUNK as u32) as usize) {
                    Ok(bytes) => Reply::Read {
                        status: bytes.len() as i32,
                        bytes,
                    },
                    Err(error) => {
                        self.notes.push(format!("FileRead failed: {error}"));
                        Reply::Status(status::ERROR)
                    }
                }
            }
            Request::Write { offset, bytes } => self.write(editor, offset, bytes),
            Request::SetError { text } => {
                self.error = Some(text);
                Reply::Status(status::ERROR)
            }
            Request::MarkBlock { start, end } => mark_block(editor, start, end),
            // HIEW answers an address it cannot map with the offset -1 and
            // a status of 0, not an error.
            Request::GlobalToLocal { offset } => Reply::Offset {
                status: status::OK,
                offset: file_to_local(editor, offset).unwrap_or(abi::OFFSET_NOT_FOUND),
            },
            Request::LocalToGlobal { offset } => Reply::Offset {
                status: status::OK,
                offset: local_to_file(editor, offset).unwrap_or(abi::OFFSET_NOT_FOUND),
            },
            Request::Find {
                flags,
                offset,
                data,
                mask,
            } => self.find(editor, flags, offset, data, mask),
            Request::Names {
                function,
                offset,
                comment,
                name,
                ..
            } => self.names(editor, function, offset, comment, &name),
            Request::ColorMarker {
                offset,
                length,
                color,
            } => {
                let length_of_file = editor.document().len();
                let result = self.labels.color(offset, length, color, length_of_file);
                for refused in std::mem::take(&mut self.labels.refused) {
                    self.notes.push(format!("ColorMarker: {refused}"));
                }
                Reply::Status(result)
            }
            request => return Served::User(request),
        };
        Served::Reply(reply)
    }

    fn names<S: ByteSource>(
        &mut self,
        editor: &Editor<S>,
        function: i32,
        offset: u64,
        comment: bool,
        name: &str,
    ) -> Reply {
        let local = matches!(
            function,
            names::ADD_LOCAL | names::DELETE_LOCAL | names::GET_LOCAL
        );
        let file_offset = if local {
            local_to_file(editor, offset)
        } else {
            Some(offset)
        };
        let existing = Existing::from_values(
            editor
                .annotations()
                .entries()
                .iter()
                .filter(|entry| !entry.anchor.stale)
                .filter_map(|entry| Some((entry.anchor.offset?, &entry.value))),
        );
        let call = Call {
            function,
            offset: file_offset,
            local: local.then_some(offset),
            comment,
            text: name,
        };
        let answer = self
            .labels
            .names(&call, editor.document().len(), &existing, |offset| {
                file_to_local(editor, offset)
            });
        for refused in std::mem::take(&mut self.labels.refused) {
            self.notes.push(format!("Names: {refused}"));
        }
        let (offset, local) = answer.found.unwrap_or((abi::OFFSET_NOT_FOUND, false));
        Reply::Name {
            status: answer.status,
            name: answer.text,
            offset,
            local,
        }
    }

    fn write<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        offset: u64,
        bytes: Vec<u8>,
    ) -> Reply {
        if !self.writable || editor.is_read_only() {
            return Reply::Status(status::READ_ONLY);
        }
        let length = bytes.len() as u64;
        let fits = offset
            .checked_add(length)
            .is_some_and(|end| end <= editor.document().len());
        if !fits {
            self.notes
                .push("the module wrote past the end of the file; hiewbie keeps the file length");
            return Reply::Status(status::ERROR);
        }
        if self.staged_bytes + length > MAX_STAGED_BYTES {
            self.notes.push(format!(
                "the module wrote more than {} MiB in one run",
                MAX_STAGED_BYTES >> 20
            ));
            return Reply::Status(status::ERROR);
        }
        if !bytes.is_empty() {
            self.staged_bytes += length;
            self.staged.push(Staged { offset, bytes });
        }
        // The module expects zero for a write that succeeded.
        Reply::Status(status::OK)
    }

    fn find<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        flags: i32,
        offset: u64,
        data: Vec<u8>,
        mask: Option<Vec<u8>>,
    ) -> Reply {
        let (flags, data, mask, from) = if flags & find::NEXT != 0 && data.is_empty() {
            let Some(last) = &self.last_find else {
                return not_found();
            };
            let from = if last.flags & find::BACKWARD != 0 {
                match last.found.checked_sub(1) {
                    Some(from) => from,
                    None => return not_found(),
                }
            } else {
                last.found + 1
            };
            (last.flags, last.data.clone(), last.mask.clone(), from)
        } else {
            (flags, data, mask, offset)
        };
        if data.is_empty() || mask.as_ref().is_some_and(|mask| mask.len() != data.len()) {
            return Reply::Offset {
                status: status::PARAMETER_INVALID,
                offset: abi::OFFSET_NOT_FOUND,
            };
        }
        let (low, high) = match editor
            .block_selection()
            .filter(|_| flags & find::IN_BLOCK != 0)
        {
            Some(block) => (
                block.range.offset.get(),
                block.range.offset.get() + block.range.len,
            ),
            None => (0, editor.document().len()),
        };
        let found = match self.scan(editor, &data, mask.as_deref(), flags, from, (low, high)) {
            Ok(found) => found,
            Err(error) => {
                self.notes.push(format!("Find failed: {error}"));
                return not_found();
            }
        };
        match found {
            Some(found) => {
                self.last_find = Some(LastFind {
                    flags,
                    data,
                    mask,
                    found,
                });
                Reply::Offset {
                    status: status::OK,
                    offset: found,
                }
            }
            None => not_found(),
        }
    }

    fn scan<S: ByteSource>(
        &self,
        editor: &mut Editor<S>,
        data: &[u8],
        mask: Option<&[u8]>,
        flags: i32,
        from: u64,
        (low, high): (u64, u64),
    ) -> Result<Option<u64>, Error> {
        let exact = flags & find::CASE_SENSITIVE != 0;
        let matches = |window: &[u8]| {
            window
                .iter()
                .zip(data)
                .enumerate()
                .all(|(index, (&byte, &wanted))| {
                    let keep = mask.map_or(0xFF, |mask| mask[index]);
                    let (byte, wanted) = (byte & keep, wanted & keep);
                    byte == wanted || (!exact && byte.eq_ignore_ascii_case(&wanted))
                })
        };
        let width = data.len() as u64;
        if high < low + width {
            return Ok(None);
        }
        let last_start = high - width;
        let chunk = wire::CHUNK as u64;
        let mut examined = 0;
        if flags & find::BACKWARD == 0 {
            let mut start = from.max(low);
            while start <= last_start && examined < MAX_FIND_BYTES {
                let count = chunk.min(last_start - start + 1);
                let bytes = self.read(editor, start, (count + width - 1) as usize)?;
                if let Some(found) = bytes.windows(data.len()).position(matches) {
                    return Ok(Some(start + found as u64));
                }
                start += count;
                examined += count;
            }
        } else {
            let mut end = from.min(last_start) + 1;
            while end > low && examined < MAX_FIND_BYTES {
                let start = end.saturating_sub(chunk).max(low);
                let bytes = self.read(editor, start, (end - start + width - 1) as usize)?;
                if let Some(found) = bytes.windows(data.len()).rposition(matches) {
                    return Ok(Some(start + found as u64));
                }
                examined += end - start;
                end = start;
            }
        }
        Ok(None)
    }

    /// Whether the module wrote anything in this invocation.
    pub fn wrote(&self) -> bool {
        !self.staged.is_empty() || self.document_output.is_some()
    }

    /// Holds a completed write to the child's in-memory copy until review.
    pub fn stage_document_output<S: ByteSource>(
        &mut self,
        editor: &Editor<S>,
        bytes: Vec<u8>,
    ) -> Result<(), String> {
        if editor.is_read_only() {
            return Err("the module tried to change a read-only document".into());
        }
        if bytes.len() > wire::MAX_EXTERNAL_FILE_BYTES {
            return Err("the portable document output exceeds the grant limit".into());
        }
        if !self.staged.is_empty() || self.document_output.is_some() {
            return Err("the module mixed direct file changes with gateway writes".into());
        }
        self.document_output = Some(bytes);
        Ok(())
    }

    /// The writes as one proposed edit of the document the invocation read.
    pub fn proposal<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
    ) -> Result<Option<ProposedEdit>, String> {
        if let Some(after) = self.document_output.take() {
            let revision = self
                .revision
                .clone()
                .ok_or("the document changed while the module ran")?;
            let length = usize::try_from(editor.document().len())
                .map_err(|_| "the document length does not fit memory".to_owned())?;
            if length > wire::MAX_EXTERNAL_FILE_BYTES {
                return Err("the document now exceeds the portable grant limit".into());
            }
            let before = read_document(editor, 0, length).map_err(|error| error.to_string())?;
            if before.len() != length {
                return Err("cannot read the full document for direct-write review".into());
            }
            let prefix = before
                .iter()
                .zip(&after)
                .take_while(|(a, b)| a == b)
                .count();
            if prefix == before.len() && prefix == after.len() {
                self.notes
                    .push("the module wrote the bytes that were already there");
                return Ok(None);
            }
            let suffix = before[prefix..]
                .iter()
                .rev()
                .zip(after[prefix..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            let mut ranges = Vec::new();
            append_range(
                &mut ranges,
                prefix as u64,
                (before.len() - prefix - suffix) as u64,
                &after[prefix..after.len() - suffix],
            );
            return ProposedEdit::new(
                editor.document_mut(),
                FileOffset::new(0),
                revision,
                Vec::new(),
                Edited::Ranges(ranges),
            )
            .map_err(|error| error.to_string());
        }
        if self.staged.is_empty() {
            return Ok(None);
        }
        let revision = self
            .revision
            .clone()
            .ok_or("the document changed while the module ran")?;
        let mut spans: Vec<(u64, u64)> = self
            .staged
            .iter()
            .map(|write| (write.offset, write.offset + write.bytes.len() as u64))
            .collect();
        spans.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::new();
        for (start, end) in spans {
            match merged.last_mut() {
                // Close writes are diffed together, so that their changes
                // can share a range.
                Some(last) if start.saturating_sub(last.1) < DIFFERENCE_GAP as u64 => {
                    last.1 = last.1.max(end);
                }
                _ => merged.push((start, end)),
            }
        }
        // Modules often write back a whole header to change one field; the
        // review shows only the bytes that change.
        let mut ranges = Vec::new();
        for (start, end) in merged {
            let length = (end - start) as usize;
            let old = read_document(editor, start, length).map_err(|error| error.to_string())?;
            let new = self
                .read(editor, start, length)
                .map_err(|error| error.to_string())?;
            for run in differences(&old, &new) {
                append_range(
                    &mut ranges,
                    start + run.start as u64,
                    run.len() as u64,
                    &new[run],
                );
            }
        }
        if ranges.is_empty() {
            self.notes
                .push("the module wrote the bytes that were already there");
            return Ok(None);
        }
        ProposedEdit::new(
            editor.document_mut(),
            FileOffset::new(0),
            revision,
            Vec::new(),
            Edited::Ranges(ranges),
        )
        .map_err(|error| error.to_string())
    }
}

/// Adjacent writes may form a run larger than one document read. Keep all
/// pieces in the same revision check, review and undoable command. A size
/// change retains its single splice and its existing literal insertion bound.
fn append_range(ranges: &mut Vec<LiteralReplacement>, offset: u64, removed: u64, bytes: &[u8]) {
    if removed != bytes.len() as u64 {
        ranges.push(LiteralReplacement {
            offset: FileOffset::new(offset),
            removed,
            bytes: bytes.to_vec(),
        });
        return;
    }
    let mut at = offset;
    for chunk in bytes.chunks(MAX_EDIT_BYTES.min(MAX_READ_BYTES)) {
        ranges.push(LiteralReplacement {
            offset: FileOffset::new(at),
            removed: chunk.len() as u64,
            bytes: chunk.to_vec(),
        });
        at += chunk.len() as u64;
    }
}

/// Reads the document without the module's writes, in the pieces the
/// document allows.
pub fn read_document<S: ByteSource>(
    editor: &mut Editor<S>,
    offset: u64,
    length: usize,
) -> Result<Vec<u8>, Error> {
    let total = editor.document().len();
    let available = total.saturating_sub(offset).min(length as u64) as usize;
    let mut bytes = vec![0; available];
    let mut done = 0;
    while done < available {
        let piece = (available - done).min(MAX_READ_BYTES);
        let read = editor.document_mut().read_at(
            FileOffset::new(offset + done as u64),
            &mut bytes[done..done + piece],
        )?;
        if read == 0 {
            break;
        }
        done += read;
    }
    bytes.truncate(done);
    Ok(bytes)
}

/// Unchanged bytes shorter than this between two changes stay inside one
/// range, so a review does not list every other byte separately.
const DIFFERENCE_GAP: usize = 16;

/// The runs of `new` that differ from `old`, as offsets into both.
fn differences(old: &[u8], new: &[u8]) -> Vec<std::ops::Range<usize>> {
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    for (index, _) in old.iter().zip(new).enumerate().filter(|(_, (a, b))| a != b) {
        match runs.last_mut() {
            Some(run) if index - run.end < DIFFERENCE_GAP => run.end = index + 1,
            _ => runs.push(index..index + 1),
        }
    }
    runs
}

/// The file offset of a local address, as LocalToGlobal answers it. In an
/// executable with an image base, HIEW takes an address below the base as
/// relative to it, so a module can pass an RVA from a PE header as it is.
fn local_to_file<S: ByteSource>(editor: &Editor<S>, local: u64) -> Option<u64> {
    match editor.executable() {
        Some(image) => {
            let address = match image.image_base {
                Some(base) if local < base.get() => image.rva_to_va(Rva::new(local)).ok()?,
                _ => VirtualAddress::new(local),
            };
            image.va_to_file(address).ok().map(FileOffset::get)
        }
        None => (local <= editor.document().len()).then_some(local),
    }
}

/// The local address of a file offset, as GlobalToLocal answers it.
fn file_to_local<S: ByteSource>(editor: &Editor<S>, offset: u64) -> Option<u64> {
    match editor.executable() {
        Some(image) => image
            .file_view_va(FileOffset::new(offset))
            .ok()
            .map(VirtualAddress::get),
        None => (offset <= editor.document().len()).then_some(offset),
    }
}

fn not_found() -> Reply {
    Reply::Offset {
        status: status::ERROR,
        offset: abi::OFFSET_NOT_FOUND,
    }
}

fn mark_block<S: ByteSource>(editor: &mut Editor<S>, start: u64, end: u64) -> Reply {
    if start == abi::OFFSET_NOT_FOUND && end == abi::OFFSET_NOT_FOUND {
        return match editor.dispatch(Command::ClearBlock) {
            Ok(_) => Reply::Status(status::OK),
            Err(_) => Reply::Status(status::ERROR),
        };
    }
    let (first, last) = (start.min(end), start.max(end));
    if last >= editor.document().len() {
        return Reply::Status(status::ARGUMENT_INVALID);
    }
    let range = FileRange {
        offset: FileOffset::new(first),
        len: last - first + 1,
    };
    match editor.dispatch(Command::SelectFileBlock(range)) {
        Ok(_) => Reply::Status(status::OK),
        Err(_) => Reply::Status(status::ERROR),
    }
}

#[cfg(test)]
mod tests {
    use super::Notes;

    #[test]
    fn removing_the_latest_note_keeps_earlier_and_repeated_notes() {
        let mut notes = Notes::default();
        notes.push("unsupported service");
        notes.push("stopped");
        notes.remove_latest("unsupported service");
        notes.remove_latest("stopped");
        assert_eq!(notes.lines(), ["unsupported service"]);
        notes.push("unsupported service");
        notes.remove_latest("unsupported service");
        assert_eq!(notes.lines(), ["unsupported service"]);
    }
}
