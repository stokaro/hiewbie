use std::{io, ops::Range};

use crate::{FileOffset, MAX_PENDING_BYTES, Patch};

use super::{DeviceCapabilities, DeviceIo, DeviceSource, invalid};

// Each touched transfer unit retains its original and intended contents.
const MAX_TOUCHED_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeviceWritePhase {
    Preparing,
    Writing,
    Flushing,
    Verifying,
}

/// What the device reported during the most recent attempt. Until a flush
/// succeeds, acknowledged writes have unknown durability. The uncertain
/// range, when present, may have been partly or fully changed.
#[derive(Clone, Debug)]
pub struct DeviceRecovery {
    pub phase: DeviceWritePhase,
    pub acknowledged: Vec<Range<u64>>,
    /// Full transfer units already matching the intended bytes at preflight.
    pub observed_intended: Vec<Range<u64>>,
    pub uncertain: Option<Range<u64>>,
    pub flushed: bool,
}

#[derive(Debug)]
struct Transfer {
    offset: FileOffset,
    original: Vec<u8>,
    intended: Vec<u8>,
}

impl Transfer {
    fn range(&self) -> Range<u64> {
        self.offset.get()..self.offset.get() + self.original.len() as u64
    }
}

#[derive(Debug)]
pub(super) struct PendingWrite {
    transfers: Vec<Transfer>,
    pub(super) recovery: DeviceRecovery,
}

impl<I: DeviceIo> DeviceSource<I> {
    /// Apply sorted, nonoverlapping overwrites through aligned
    /// read-modify-write. Structural edits belong to the ordinary file path.
    ///
    /// The callback may cancel during preparation. Its last call receives
    /// `Writing`, immediately before the in-place commit boundary. A failed
    /// commit leaves the original and intended sector images in this source.
    pub fn write_patches(
        &mut self,
        patches: &[Patch],
        mut checkpoint: impl FnMut(DeviceWritePhase) -> io::Result<()>,
    ) -> io::Result<()> {
        if self.pending.is_some() {
            return Err(io::Error::other(
                "reconcile the pending device write before retrying",
            ));
        }
        let capabilities = self.capabilities;
        if !capabilities.access.writable() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "device is read-only",
            ));
        }
        validate_patches(capabilities, patches)?;
        if patches.is_empty() {
            return Ok(());
        }
        self.io.validate(capabilities)?;
        let transfers = prepare(&mut self.io, capabilities, patches, &mut checkpoint)?;
        self.commit(
            PendingWrite {
                transfers,
                recovery: DeviceRecovery::new(),
            },
            &mut checkpoint,
        )
    }

    /// Reconcile the original and intended sector bytes with the same open
    /// medium. Refuse all writes if any byte belongs to a third revision.
    pub fn retry_pending(
        &mut self,
        mut checkpoint: impl FnMut(DeviceWritePhase) -> io::Result<()>,
    ) -> io::Result<()> {
        let pending = self
            .pending
            .take()
            .ok_or_else(|| invalid("no device write to recover"))?;
        self.commit(pending, &mut checkpoint)
    }

    fn commit(
        &mut self,
        mut pending: PendingWrite,
        checkpoint: &mut impl FnMut(DeviceWritePhase) -> io::Result<()>,
    ) -> io::Result<()> {
        let recovering = pending.recovery.phase != DeviceWritePhase::Preparing;
        let preflight = reconcile(
            &mut self.io,
            self.capabilities,
            &pending.transfers,
            recovering,
            checkpoint,
        );
        let already_intended = match preflight.and_then(|sectors| {
            self.io.validate_write_access()?;
            checkpoint(DeviceWritePhase::Writing)?;
            Ok(sectors)
        }) {
            Ok(sectors) => sectors,
            Err(error) => {
                if recovering {
                    self.pending = Some(pending);
                }
                return Err(error);
            }
        };
        pending.recovery = DeviceRecovery::new();
        let result = publish(
            &mut self.io,
            self.capabilities,
            &mut pending,
            already_intended,
        );
        if result.is_err() {
            self.pending = Some(pending);
        }
        result
    }
}

impl DeviceRecovery {
    fn new() -> Self {
        Self {
            phase: DeviceWritePhase::Preparing,
            acknowledged: Vec::new(),
            observed_intended: Vec::new(),
            uncertain: None,
            flushed: false,
        }
    }

    fn acknowledge(&mut self, range: Range<u64>) {
        if let Some(last) = self.acknowledged.last_mut()
            && last.end == range.start
        {
            last.end = range.end;
        } else {
            self.acknowledged.push(range);
        }
    }
}

fn validate_patches(capabilities: DeviceCapabilities, patches: &[Patch]) -> io::Result<()> {
    let mut previous_end = 0;
    let mut bytes = 0usize;
    for patch in patches {
        let range = capabilities
            .geometry
            .checked_range(patch.offset, patch.bytes.len())?;
        if range.is_empty() || range.start < previous_end {
            return Err(invalid(
                "device patches must be nonempty, ordered and nonoverlapping",
            ));
        }
        bytes = bytes.saturating_add(patch.bytes.len());
        if bytes > MAX_PENDING_BYTES {
            return Err(invalid("device patch exceeds the pending byte limit"));
        }
        previous_end = range.end;
    }
    Ok(())
}

fn prepare(
    io: &mut impl DeviceIo,
    capabilities: DeviceCapabilities,
    patches: &[Patch],
    checkpoint: &mut impl FnMut(DeviceWritePhase) -> io::Result<()>,
) -> io::Result<Vec<Transfer>> {
    let alignment = capabilities.geometry.transfer_alignment;
    let mut transfers: Vec<Transfer> = Vec::new();
    for patch in patches {
        let mut start = patch.offset.get();
        let mut remaining = patch.bytes.as_slice();
        while !remaining.is_empty() {
            let skip = (start % alignment as u64) as usize;
            let offset = FileOffset::new(start - skip as u64);
            if let Some(transfer) = transfers.last_mut()
                && transfer.offset == offset
            {
                let count = remaining.len().min(alignment - skip);
                transfer.intended[skip..skip + count].copy_from_slice(&remaining[..count]);
                remaining = &remaining[count..];
                start += count as u64;
                continue;
            }
            if transfers.len() == MAX_TOUCHED_BYTES / alignment {
                return Err(invalid(
                    "device patch exceeds the touched sector byte limit",
                ));
            }
            checkpoint(DeviceWritePhase::Preparing)?;
            let mut original = vec![0; alignment];
            io.read_aligned(offset, &mut original)?;
            transfers.push(Transfer {
                offset,
                intended: original.clone(),
                original,
            });
        }
    }
    Ok(transfers)
}

fn reconcile(
    io: &mut impl DeviceIo,
    capabilities: DeviceCapabilities,
    transfers: &[Transfer],
    recovering: bool,
    checkpoint: &mut impl FnMut(DeviceWritePhase) -> io::Result<()>,
) -> io::Result<Vec<bool>> {
    io.validate(capabilities)?;
    let mut actual = vec![0; capabilities.geometry.transfer_alignment];
    let mut already_intended = Vec::with_capacity(transfers.len());
    for transfer in transfers {
        checkpoint(DeviceWritePhase::Preparing)?;
        io.read_aligned(transfer.offset, &mut actual)?;
        let conflict = if recovering {
            actual
                .iter()
                .zip(transfer.original.iter().zip(&transfer.intended))
                .position(|(actual, (original, intended))| actual != original && actual != intended)
        } else {
            actual
                .iter()
                .zip(&transfer.original)
                .position(|(actual, original)| actual != original)
        };
        if let Some(index) = conflict {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "device bytes changed at offset {:#x}",
                    transfer.offset.get() + index as u64
                ),
            ));
        }
        already_intended.push(actual == transfer.intended);
    }
    io.validate(capabilities)?;
    Ok(already_intended)
}

fn publish(
    io: &mut impl DeviceIo,
    capabilities: DeviceCapabilities,
    pending: &mut PendingWrite,
    already_intended: Vec<bool>,
) -> io::Result<()> {
    let recovery = &mut pending.recovery;
    recovery.phase = DeviceWritePhase::Writing;
    for (transfer, already_intended) in pending.transfers.iter().zip(&already_intended) {
        if *already_intended {
            recovery.observed_intended.push(transfer.range());
        }
    }
    for (transfer, already_intended) in pending.transfers.iter().zip(already_intended) {
        if already_intended {
            continue;
        }
        let range = transfer.range();
        recovery.uncertain = Some(range.clone());
        let count = io.write_aligned(transfer.offset, &transfer.intended)?;
        if count > transfer.intended.len() {
            return Err(io::Error::other(
                "device reported more bytes than requested",
            ));
        }
        if count != 0 {
            recovery.acknowledge(range.start..range.start + count as u64);
        }
        if count < transfer.intended.len() {
            recovery.uncertain = Some(range.start + count as u64..range.end);
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "device returned a short write",
            ));
        }
        recovery.uncertain = None;
    }
    recovery.phase = DeviceWritePhase::Flushing;
    io.flush()?;
    recovery.flushed = true;
    recovery.phase = DeviceWritePhase::Verifying;
    io.validate(capabilities)?;
    let mut actual = Vec::new();
    for transfer in &pending.transfers {
        recovery.uncertain = Some(transfer.range());
        actual.resize(transfer.intended.len(), 0);
        io.read_aligned(transfer.offset, &mut actual)?;
        if actual != transfer.intended {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "device verification mismatch at sector offset {:#x}",
                    transfer.offset.get()
                ),
            ));
        }
        recovery.uncertain = None;
    }
    io.validate(capabilities)
}
