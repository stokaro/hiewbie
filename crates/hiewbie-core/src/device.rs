//! Bounded byte access and in-place persistence for explicitly opened devices.

use std::{io, ops::Range};

use crate::{ByteSource, FileOffset, MAX_READ_BYTES};

mod transaction;
pub use transaction::{DeviceRecovery, DeviceWritePhase};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeviceKind {
    Physical,
    Logical,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeviceAccess {
    ReadOnly,
    ExclusiveWrite,
    AdvisoryWrite,
}

impl DeviceAccess {
    #[must_use]
    pub const fn writable(self) -> bool {
        !matches!(self, Self::ReadOnly)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeviceGeometry {
    length: u64,
    logical_sector: usize,
    physical_sector: Option<usize>,
    transfer_alignment: usize,
}

impl DeviceGeometry {
    /// Validate geometry reported by the open handle. Transfer alignment is
    /// the device's required offset and transfer length granularity.
    pub fn new(
        length: u64,
        logical_sector: usize,
        physical_sector: Option<usize>,
        transfer_alignment: usize,
    ) -> io::Result<Self> {
        if !logical_sector.is_power_of_two()
            || !transfer_alignment.is_power_of_two()
            || transfer_alignment < logical_sector
            || transfer_alignment > MAX_READ_BYTES
            || length == 0
            || !length.is_multiple_of(transfer_alignment as u64)
            || physical_sector.is_some_and(|size| !size.is_power_of_two() || size < logical_sector)
        {
            return Err(invalid("unsupported device geometry or transfer alignment"));
        }
        Ok(Self {
            length,
            logical_sector,
            physical_sector,
            transfer_alignment,
        })
    }

    #[must_use]
    pub const fn length(self) -> u64 {
        self.length
    }

    #[must_use]
    pub const fn logical_sector(self) -> usize {
        self.logical_sector
    }

    #[must_use]
    pub const fn physical_sector(self) -> Option<usize> {
        self.physical_sector
    }

    #[must_use]
    pub const fn transfer_alignment(self) -> usize {
        self.transfer_alignment
    }

    fn checked_range(self, offset: FileOffset, length: usize) -> io::Result<Range<u64>> {
        let start = offset.get();
        let end = start
            .checked_add(length as u64)
            .filter(|&end| end <= self.length)
            .ok_or_else(|| invalid("device byte range is outside the medium"))?;
        Ok(start..end)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeviceCapabilities {
    pub kind: DeviceKind,
    pub access: DeviceAccess,
    pub geometry: DeviceGeometry,
    pub removable: Option<bool>,
}

/// Operations on the selected open device. The adapter owns the handle and
/// any lock, and satisfies any OS-specific buffer-address alignment.
pub trait DeviceIo {
    /// Revalidate the open medium's identity, geometry and requested access.
    /// An implementation must never reopen a different object for a retry.
    fn validate(&mut self, expected: DeviceCapabilities) -> io::Result<()>;

    /// Check any platform-specific write claim before crossing the commit boundary.
    fn validate_write_access(&mut self) -> io::Result<()> {
        Ok(())
    }

    /// Read an aligned span. A short read is an error, including on removal.
    fn read_aligned(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<()>;

    /// Submit one aligned span. The returned count is its acknowledged
    /// prefix. Even an error can leave any byte of the attempted span changed.
    fn write_aligned(&mut self, offset: FileOffset, bytes: &[u8]) -> io::Result<usize>;

    /// Flush device writes using the platform's device-handle semantics.
    fn flush(&mut self) -> io::Result<()>;
}

#[derive(Debug)]
pub struct DeviceSource<I: DeviceIo> {
    io: I,
    capabilities: DeviceCapabilities,
    pending: Option<transaction::PendingWrite>,
}

impl<I: DeviceIo> DeviceSource<I> {
    pub fn new(mut io: I, capabilities: DeviceCapabilities) -> io::Result<Self> {
        io.validate(capabilities)?;
        Ok(Self {
            io,
            capabilities,
            pending: None,
        })
    }

    #[must_use]
    pub const fn capabilities(&self) -> DeviceCapabilities {
        self.capabilities
    }

    #[must_use]
    pub fn recovery(&self) -> Option<&DeviceRecovery> {
        self.pending.as_ref().map(|pending| &pending.recovery)
    }
}

impl<I: DeviceIo> ByteSource for DeviceSource<I> {
    fn len(&self) -> u64 {
        self.capabilities.geometry.length
    }

    fn supports_structural_edits(&self) -> bool {
        false
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        let geometry = self.capabilities.geometry;
        let remaining = geometry
            .length
            .checked_sub(offset.get())
            .filter(|_| out.len() <= MAX_READ_BYTES)
            .ok_or_else(|| invalid("device read exceeds its offset or buffer limit"))?;
        let count = remaining.min(out.len() as u64) as usize;
        if count == 0 {
            return Ok(0);
        }
        self.io.validate(self.capabilities)?;
        let alignment = geometry.transfer_alignment;
        let mut position = offset.get();
        let mut out = &mut out[..count];
        let mut scratch = Vec::new();
        while !out.is_empty() {
            let skip = (position % alignment as u64) as usize;
            let copied = if skip == 0 && out.len() >= alignment {
                let aligned = out.len() / alignment * alignment;
                self.io
                    .read_aligned(FileOffset::new(position), &mut out[..aligned])?;
                aligned
            } else {
                scratch.resize(alignment, 0);
                self.io
                    .read_aligned(FileOffset::new(position - skip as u64), &mut scratch)?;
                let taken = out.len().min(alignment - skip);
                out[..taken].copy_from_slice(&scratch[skip..skip + taken]);
                taken
            };
            position += copied as u64;
            out = &mut out[copied..];
        }
        self.io.validate(self.capabilities)?;
        Ok(count)
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
