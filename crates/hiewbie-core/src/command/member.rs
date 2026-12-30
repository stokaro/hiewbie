//! A member has its own file coordinates, analysis, and navigation history.
//! The caller keeps the entire parent editor until the child closes.

use crate::extensions::MemberView;
use crate::formats::FileRange;
use crate::{ByteSource, Document, DocumentRevision, Editor, Error, FileOffset, MAX_READ_BYTES};

const MAX_DEPTH: usize = 3;
const MAX_MEMBER: usize = 1024 * 1024;
const MAX_CHAIN: usize = 2 * MAX_MEMBER;

/// Where an embedded document came from in its immediate parent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MemberOrigin {
    pub source: FileRange,
    pub view: MemberView,
    depth: usize,
    retained: usize,
}

impl MemberOrigin {
    /// Decoded bytes have no individual position in a compressed stream.
    #[must_use]
    pub fn parent_offset(self, child: FileOffset) -> Option<FileOffset> {
        if self.view.logical() || child.get() >= self.source.len {
            return None;
        }
        self.source
            .offset
            .get()
            .checked_add(child.get())
            .map(FileOffset::new)
    }

    /// The stored offset and length in hexadecimal, independent of the child's VA mode.
    #[must_use]
    pub fn label(self) -> String {
        format!("{:X}+{:X}", self.source.offset.get(), self.source.len)
    }

    #[must_use]
    pub const fn caption(self) -> &'static str {
        if self.view.logical() {
            "Logical RO"
        } else {
            "Slice RO"
        }
    }
}

impl<S: ByteSource> Editor<S> {
    #[must_use]
    pub const fn member_origin(&self) -> Option<MemberOrigin> {
        self.member
    }

    /// Prepare a detached child without moving or resetting the current editor.
    /// Only a logical view can use bytes supplied by the extension. Always
    /// reread a slice from the exact revision that produced the row.
    pub fn open_extension_member(
        &mut self,
        revision: &DocumentRevision,
        source: FileRange,
        view: MemberView,
        derived: Option<&[u8]>,
        mut canceled: impl FnMut() -> bool,
    ) -> Result<Self, Error> {
        self.require_extension_context()?;
        if !revision.matches(&self.document) {
            return Err(Error::Analysis(
                "The document changed. Run the extension again.".into(),
            ));
        }
        self.check_extension_range(source)?;
        let depth = self.member.map_or(1, |origin| origin.depth + 1);
        if depth > MAX_DEPTH {
            return Err(Error::LimitExceeded {
                resource: "Member nesting",
                limit: MAX_DEPTH,
            });
        }
        let logical = if view.logical() {
            Some(
                derived
                    .filter(|data| !data.is_empty())
                    .ok_or(Error::Unavailable(
                        "The extension supplied no decoded bytes",
                    ))?,
            )
        } else {
            None
        };
        let len = logical.map_or(source.len, |data| data.len() as u64);
        if source.len.max(len) > MAX_MEMBER as u64 {
            return Err(Error::LimitExceeded {
                resource: "Member bytes",
                limit: MAX_MEMBER,
            });
        }
        let retained = self.member.map_or(0, |origin| origin.retained) + len as usize;
        if retained > MAX_CHAIN {
            return Err(Error::LimitExceeded {
                resource: "Nested member bytes",
                limit: MAX_CHAIN,
            });
        }

        let mut check = || {
            if canceled() {
                Err(Error::Canceled("Opening member"))
            } else {
                Ok(())
            }
        };
        check()?;
        let mut bytes = vec![0; len as usize];
        let mut pos = 0;
        for chunk in bytes.chunks_mut(MAX_READ_BYTES) {
            check()?;
            if let Some(data) = logical {
                chunk.copy_from_slice(&data[pos..pos + chunk.len()]);
            } else {
                // check_extension_range proved the entire half-open interval.
                let offset = FileOffset::new(source.offset.get() + pos as u64);
                self.read_for_extension(revision, offset, chunk)?;
            }
            pos += chunk.len();
        }
        check()?;
        let mut child = Self::new(Document::new(S::from_member(bytes)?), true);
        child.member = Some(MemberOrigin {
            source,
            view,
            depth,
            retained,
        });
        child.set_mode(view.mode());
        Ok(child)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::Machine;
    use crate::{Command, MemorySource, ViewMode, isa_images};

    fn parent(bytes: Vec<u8>) -> Editor<MemorySource> {
        Editor::new(Document::new(MemorySource::new(bytes)), false)
    }

    fn range(offset: u64, len: u64) -> FileRange {
        FileRange {
            offset: FileOffset::new(offset),
            len,
        }
    }

    #[test]
    fn two_images_with_the_same_local_entry_have_independent_maps_and_machines() {
        let mut data = vec![0x55; 32];
        let mut locations = Vec::new();
        for (machine, expected) in [(62, Machine::X86_64), (183, Machine::Aarch64)] {
            let header = isa_images::Header {
                machine,
                wide: true,
                big: false,
                flags: 0,
            };
            let bytes = isa_images::elf(header, &[1, 2, 3, 4]);
            locations.push((range(data.len() as u64, bytes.len() as u64), expected));
            data.extend(bytes);
        }
        let mut host = parent(data);
        let revision = host.document().revision().unwrap();
        for (span, expected) in locations {
            let mut child = host
                .open_extension_member(
                    &revision,
                    span,
                    MemberView::SliceHex,
                    Some(b"ignored"),
                    || false,
                )
                .unwrap();
            child.refresh_analysis();
            assert_eq!(child.executable().unwrap().machine, expected);
            assert_eq!(child.document().len(), span.len);
            let origin = child.member_origin().unwrap();
            assert_eq!(
                origin
                    .parent_offset(FileOffset::new(isa_images::ELF_OFFSET))
                    .unwrap()
                    .get(),
                span.offset.get() + isa_images::ELF_OFFSET
            );
            assert_eq!(origin.parent_offset(FileOffset::new(span.len)), None);
            child.set_read_only(false);
            assert!(matches!(
                child.dispatch(Command::BeginEdit),
                Err(Error::ReadOnly)
            ));
            assert!(host.executable().is_none());
            assert!(!host.is_read_only());
        }
    }

    #[test]
    fn sparse_parent_above_four_gib_uses_the_edited_revision_and_keeps_undo() {
        struct Sparse(Option<MemorySource>);
        const BASE: u64 = 0x1_0000_0010;
        impl ByteSource for Sparse {
            fn len(&self) -> u64 {
                self.0.as_ref().map_or(BASE + 8, ByteSource::len)
            }
            fn read_at(&mut self, pos: FileOffset, buf: &mut [u8]) -> std::io::Result<usize> {
                if let Some(inner) = &mut self.0 {
                    return inner.read_at(pos, buf);
                }
                buf.fill(if pos.get() >= BASE { 3 } else { 0 });
                Ok(buf.len())
            }
            fn from_member(bytes: Vec<u8>) -> std::io::Result<Self> {
                Ok(Self(Some(MemorySource::new(bytes))))
            }
        }
        let mut host = Editor::new(Document::new(Sparse(None)), false);
        let old = host.document().revision().unwrap();
        let span = range(BASE, 8);
        host.document_mut().overwrite(span.offset, &[7]).unwrap();
        assert!(
            host.open_extension_member(&old, span, MemberView::SliceHex, None, || false)
                .is_err()
        );
        let revision = host.document().revision().unwrap();
        let mut child = host
            .open_extension_member(&revision, span, MemberView::SliceHex, None, || false)
            .unwrap();
        let origin = child.member_origin().unwrap();
        assert_eq!(origin.label(), "100000010+8");
        assert_eq!(
            origin.parent_offset(FileOffset::new(7)).unwrap().get(),
            BASE + 7
        );
        let mut bytes = [0; 8];
        child
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [7, 3, 3, 3, 3, 3, 3, 3]);
        assert!(revision.matches(host.document()));
        host.document_mut().undo().unwrap();
        host.document_mut()
            .read_at(span.offset, &mut bytes)
            .unwrap();
        assert_eq!(bytes, [3; 8]);
    }

    #[test]
    fn missing_stale_invalid_or_canceled_members_cannot_move_the_cursor() {
        let mut host = parent(vec![1; MAX_MEMBER + 1]);
        host.dispatch(Command::Goto(FileOffset::new(11))).unwrap();
        let revision = host.document().revision().unwrap();
        for source in [
            range(0, 0),
            range(u64::MAX, 4),
            range(MAX_MEMBER as u64, 2),
            range(0, MAX_MEMBER as u64 + 1),
        ] {
            assert!(
                host.open_extension_member(&revision, source, MemberView::SliceHex, None, || false)
                    .is_err()
            );
        }
        let span = range(0, MAX_MEMBER as u64);
        assert!(
            host.open_extension_member(&revision, span, MemberView::LogicalText, None, || false)
                .is_err()
        );
        let mut checks = 0;
        assert!(matches!(
            host.open_extension_member(&revision, span, MemberView::SliceHex, None, || {
                checks += 1;
                checks == 3
            }),
            Err(Error::Canceled(_))
        ));
        assert_eq!(host.cursor().get(), 11);
        assert!(revision.matches(host.document()));
    }

    #[test]
    fn decoded_offsets_are_local_and_retained_bytes_and_depth_are_bounded() {
        let mut editor = parent(vec![1; 16]);
        let bytes = vec![b'x'; MAX_MEMBER];
        let span = range(3, 4);
        for _ in 0..2 {
            let revision = editor.document().revision().unwrap();
            editor = editor
                .open_extension_member(
                    &revision,
                    span,
                    MemberView::LogicalText,
                    Some(&bytes),
                    || false,
                )
                .unwrap();
            assert_eq!(editor.mode(), ViewMode::Text);
            assert_eq!(editor.document().len(), MAX_MEMBER as u64);
            assert_eq!(
                editor
                    .member_origin()
                    .unwrap()
                    .parent_offset(FileOffset::new(1)),
                None
            );
        }
        let revision = editor.document().revision().unwrap();
        assert!(matches!(
            editor.open_extension_member(&revision, span, MemberView::SliceHex, None, || false),
            Err(Error::LimitExceeded {
                limit: MAX_CHAIN,
                ..
            })
        ));
        let mut editor = parent(vec![0; 16]);
        for _ in 0..MAX_DEPTH {
            let revision = editor.document().revision().unwrap();
            editor = editor
                .open_extension_member(&revision, range(0, 8), MemberView::SliceHex, None, || false)
                .unwrap();
        }
        let revision = editor.document().revision().unwrap();
        assert!(matches!(
            editor.open_extension_member(
                &revision,
                range(0, 8),
                MemberView::SliceHex,
                None,
                || false
            ),
            Err(Error::LimitExceeded {
                limit: MAX_DEPTH,
                ..
            })
        ));
    }
}
