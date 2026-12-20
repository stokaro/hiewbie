use std::io;

use super::*;
use crate::{Document, Error, Patch};

const SECTOR: usize = 512;
const ORIGIN: u64 = 1 << 32;

#[derive(Debug)]
struct FakeDevice {
    bytes: Vec<u8>,
    calls: Vec<(char, u64, usize)>,
    short_write: Option<usize>,
    disconnect_after_write: bool,
    disconnected: bool,
    fail_flush: bool,
    corrupt_after_flush: bool,
    changed_geometry: bool,
    busy_for_write: bool,
}

impl FakeDevice {
    fn span(&self, offset: FileOffset, len: usize) -> io::Result<Range<usize>> {
        let offset = offset.get();
        assert!(offset.is_multiple_of(SECTOR as u64));
        assert!(len.is_multiple_of(SECTOR));
        let start = usize::try_from(
            offset
                .checked_sub(ORIGIN)
                .ok_or_else(|| invalid("fake offset"))?,
        )
        .map_err(io::Error::other)?;
        assert!(start + len <= self.bytes.len());
        if self.disconnected {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "fake disconnected",
            ));
        }
        Ok(start..start + len)
    }
}

impl DeviceIo for FakeDevice {
    fn validate(&mut self, _: DeviceCapabilities) -> io::Result<()> {
        if self.disconnected {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "fake disconnected",
            ));
        }
        if self.changed_geometry {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "fake geometry changed",
            ));
        }
        Ok(())
    }

    fn validate_write_access(&mut self) -> io::Result<()> {
        if self.busy_for_write {
            return Err(io::Error::from(io::ErrorKind::ResourceBusy));
        }
        Ok(())
    }

    fn read_aligned(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<()> {
        let span = self.span(offset, out.len())?;
        self.calls.push(('r', offset.get(), out.len()));
        out.copy_from_slice(&self.bytes[span]);
        Ok(())
    }

    fn write_aligned(&mut self, offset: FileOffset, bytes: &[u8]) -> io::Result<usize> {
        let span = self.span(offset, bytes.len())?;
        self.calls.push(('w', offset.get(), bytes.len()));
        if self.disconnect_after_write {
            self.bytes[span.start] = bytes[0];
            self.disconnected = true;
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "fake disconnected",
            ));
        }
        let count = self.short_write.take().unwrap_or(bytes.len());
        self.bytes[span.start..span.start + count].copy_from_slice(&bytes[..count]);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.calls.push(('f', 0, 0));
        if self.fail_flush {
            return Err(io::Error::other("fake flush failure"));
        }
        if self.corrupt_after_flush {
            self.bytes[0] = 0xff;
        }
        Ok(())
    }
}

fn source(access: DeviceAccess) -> DeviceSource<FakeDevice> {
    DeviceSource::new(
        FakeDevice {
            bytes: vec![0x11; 2 * SECTOR],
            calls: Vec::new(),
            short_write: None,
            disconnect_after_write: false,
            disconnected: false,
            fail_flush: false,
            corrupt_after_flush: false,
            changed_geometry: false,
            busy_for_write: false,
        },
        DeviceCapabilities {
            kind: DeviceKind::Logical,
            access,
            geometry: DeviceGeometry::new(ORIGIN + 2 * SECTOR as u64, SECTOR, Some(4096), SECTOR)
                .unwrap(),
            removable: Some(true),
        },
    )
    .unwrap()
}

fn patch(relative: usize, bytes: &[u8]) -> Patch {
    Patch {
        offset: FileOffset::new(ORIGIN + relative as u64),
        bytes: bytes.to_vec(),
    }
}

fn allow(_: DeviceWritePhase) -> io::Result<()> {
    Ok(())
}

#[test]
fn document_reads_and_edits_cross_aligned_transfers_above_four_gib() {
    let source = source(DeviceAccess::ExclusiveWrite);
    let mut document = Document::new(source);
    let offset = FileOffset::new(ORIGIN + SECTOR as u64 - 1);
    document.overwrite(offset, &[0x21, 0x22]).unwrap();
    assert_eq!(
        document.patches().unwrap(),
        [patch(SECTOR - 1, &[0x21, 0x22])]
    );
    let mut actual = [0; 2];
    document.read_at(offset, &mut actual).unwrap();
    assert_eq!(actual, [0x21, 0x22]);
    assert_eq!(document.source().io.bytes, vec![0x11; 2 * SECTOR]);

    let mut source = self::source(DeviceAccess::ExclusiveWrite);
    source
        .write_patches(&document.patches().unwrap(), allow)
        .unwrap();
    let mut expected = vec![0x11; 2 * SECTOR];
    expected[SECTOR - 1..=SECTOR].copy_from_slice(&[0x21, 0x22]);
    assert_eq!(source.io.bytes, expected);
    assert!(source.recovery().is_none());
    assert_eq!(
        source
            .read_at(FileOffset::new(source.len() - 1), &mut actual)
            .unwrap(),
        1
    );
    assert_eq!(actual[0], 0x11);
}

#[test]
fn rejected_device_size_changes_preserve_pending_bytes_and_history() {
    let mut document = Document::new(source(DeviceAccess::ExclusiveWrite));
    let offset = FileOffset::new(ORIGIN);
    document.overwrite(offset, &[0x21]).unwrap();
    let revision = document.generation();
    let length = document.len();
    for rejected in [
        document.insert(offset, &[0x22]),
        document.insert_fill(offset, 512, 0x22),
        document.delete(offset, 1),
    ] {
        assert!(matches!(rejected, Err(Error::Unavailable(_))));
    }
    assert_eq!(document.generation(), revision);
    assert_eq!(document.len(), length);
    assert_eq!(document.patches().unwrap(), [patch(0, &[0x21])]);
    assert!(document.undo().unwrap());
    assert!(document.patches().unwrap().is_empty());
    assert!(!document.undo().unwrap());
    assert!(document.redo().unwrap());
    assert_eq!(document.patches().unwrap(), [patch(0, &[0x21])]);
    assert_eq!(document.source().io.bytes, vec![0x11; 2 * SECTOR]);
}

#[test]
fn denied_invalid_changed_and_canceled_operations_leave_the_medium_untouched() {
    let edits = [patch(0, &[0x21]), patch(SECTOR, &[0x22])];
    let mut denied = source(DeviceAccess::ReadOnly);
    assert_eq!(
        denied.write_patches(&edits, allow).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert!(denied.io.calls.is_empty());

    let mut source = source(DeviceAccess::ExclusiveWrite);
    for invalid_edits in [
        vec![patch(2 * SECTOR, &[0xff])],
        vec![patch(0, &[1, 2]), patch(1, &[3])],
        vec![Patch {
            offset: FileOffset::new(u64::MAX),
            bytes: vec![1],
        }],
    ] {
        assert_eq!(
            source
                .write_patches(&invalid_edits, allow)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }
    assert!(source.io.calls.is_empty());
    source.io.changed_geometry = true;
    assert_eq!(
        source.write_patches(&edits, allow).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert!(source.io.calls.is_empty());
    source.io.changed_geometry = false;
    let result = source.write_patches(&edits, |phase| {
        if phase == DeviceWritePhase::Writing {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        Ok(())
    });
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    assert!(source.io.calls.iter().all(|&(op, _, _)| op == 'r'));
    assert_eq!(source.io.bytes, vec![0x11; 2 * SECTOR]);
    assert!(source.recovery().is_none());
}

#[test]
fn advisory_claim_is_rechecked_before_writing_and_before_retrying() {
    let mut device = source(DeviceAccess::AdvisoryWrite);
    let edits = [patch(0, &[0x21, 0x22])];
    device.io.busy_for_write = true;
    let denied = device.write_patches(&edits, |phase| {
        assert_eq!(phase, DeviceWritePhase::Preparing);
        Ok(())
    });
    assert_eq!(denied.unwrap_err().kind(), io::ErrorKind::ResourceBusy);
    assert_eq!(device.io.bytes, vec![0x11; 2 * SECTOR]);
    assert!(device.recovery().is_none());

    device.io.busy_for_write = false;
    device.io.short_write = Some(1);
    assert_eq!(
        device.write_patches(&edits, allow).unwrap_err().kind(),
        io::ErrorKind::WriteZero
    );
    device.io.busy_for_write = true;
    let calls = device.io.calls.len();
    assert_eq!(
        device.retry_pending(allow).unwrap_err().kind(),
        io::ErrorKind::ResourceBusy
    );
    assert!(device.io.calls[calls..].iter().all(|&(op, _, _)| op == 'r'));
    assert_eq!(
        device.recovery().unwrap().acknowledged,
        std::slice::from_ref(&(ORIGIN..ORIGIN + 1))
    );
    assert_eq!(&device.io.bytes[..2], &[0x21, 0x11]);

    device.io.busy_for_write = false;
    device.retry_pending(allow).unwrap();
    let mut expected = vec![0x11; 2 * SECTOR];
    expected[..2].copy_from_slice(&[0x21, 0x22]);
    assert_eq!(device.io.bytes, expected);
    assert!(device.recovery().is_none());
}

#[test]
fn short_write_retains_exact_ranges_and_retry_reconciles_every_byte() {
    let mut source = source(DeviceAccess::ExclusiveWrite);
    source.io.short_write = Some(1);
    let edits = [patch(0, &[0x21, 0x22]), patch(SECTOR, &[0x23])];
    assert_eq!(
        source.write_patches(&edits, allow).unwrap_err().kind(),
        io::ErrorKind::WriteZero
    );
    let recovery = source.recovery().unwrap();
    assert_eq!(recovery.phase, DeviceWritePhase::Writing);
    assert_eq!(recovery.acknowledged.len(), 1);
    assert_eq!(recovery.acknowledged[0], ORIGIN..ORIGIN + 1);
    assert_eq!(recovery.uncertain, Some(ORIGIN + 1..ORIGIN + SECTOR as u64));
    assert!(!recovery.flushed);
    assert_eq!(&source.io.bytes[..2], &[0x21, 0x11]);
    assert_eq!(source.io.bytes[SECTOR], 0x11);
    assert!(source.write_patches(&edits, allow).is_err());

    // A conflicting external write in a future sector prevents all retry I/O.
    source.io.bytes[SECTOR + 1] = 0xff;
    let calls = source.io.calls.len();
    assert_eq!(
        source.retry_pending(allow).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert!(source.io.calls[calls..].iter().all(|&(op, _, _)| op == 'r'));
    assert!(source.recovery().is_some());

    source.io.bytes[SECTOR + 1] = 0x11;
    source.retry_pending(allow).unwrap();
    assert!(source.recovery().is_none());
    let mut expected = vec![0x11; 2 * SECTOR];
    expected[..2].copy_from_slice(&[0x21, 0x22]);
    expected[SECTOR] = 0x23;
    assert_eq!(source.io.bytes, expected);
}

#[test]
fn removal_and_flush_failure_keep_recovery_and_retry_skips_verified_bytes() {
    let mut disconnected = source(DeviceAccess::ExclusiveWrite);
    disconnected.io.disconnect_after_write = true;
    let edits = [patch(0, &[0x21, 0x22])];
    assert_eq!(
        disconnected
            .write_patches(&edits, allow)
            .unwrap_err()
            .kind(),
        io::ErrorKind::NotConnected
    );
    assert_eq!(
        disconnected.recovery().unwrap().uncertain,
        Some(ORIGIN..ORIGIN + SECTOR as u64)
    );
    assert_eq!(
        disconnected.retry_pending(allow).unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
    assert!(disconnected.recovery().is_some());

    let mut source = source(DeviceAccess::ExclusiveWrite);
    source.io.fail_flush = true;
    assert!(source.write_patches(&edits, allow).is_err());
    let recovery = source.recovery().unwrap();
    assert_eq!(recovery.phase, DeviceWritePhase::Flushing);
    assert_eq!(recovery.acknowledged.len(), 1);
    assert_eq!(recovery.acknowledged[0], ORIGIN..ORIGIN + SECTOR as u64);
    assert!(!recovery.flushed);
    assert_eq!(&source.io.bytes[..2], &[0x21, 0x22]);
    let calls = source.io.calls.len();
    source.io.fail_flush = false;
    source.retry_pending(allow).unwrap();
    assert!(source.io.calls[calls..].iter().all(|&(op, _, _)| op != 'w'));
    assert!(source.recovery().is_none());
}

#[test]
fn successful_flush_with_bad_readback_cannot_publish_the_transaction() {
    let mut source = source(DeviceAccess::ExclusiveWrite);
    source.io.corrupt_after_flush = true;
    let error = source
        .write_patches(&[patch(0, &[0x21])], allow)
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    let recovery = source.recovery().unwrap();
    assert_eq!(recovery.phase, DeviceWritePhase::Verifying);
    assert!(recovery.flushed);
    assert_eq!(recovery.uncertain, Some(ORIGIN..ORIGIN + SECTOR as u64));
    assert_eq!(
        source.retry_pending(allow).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert!(source.recovery().is_some());
}

#[test]
fn invalid_geometry_rejects_bad_alignment_before_open() {
    assert!(DeviceGeometry::new(0, 512, None, 512).is_err());
    assert!(DeviceGeometry::new(1023, 512, None, 512).is_err());
    assert!(DeviceGeometry::new(4096, 511, None, 512).is_err());
    assert!(DeviceGeometry::new(4096, 512, Some(256), 512).is_err());
    assert!(DeviceGeometry::new(4096, 512, None, 256).is_err());
}
