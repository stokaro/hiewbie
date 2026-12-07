//! Platform adapters for explicitly selected native storage devices.

use std::{
    fmt, io,
    path::Path,
    sync::{Arc, Mutex},
};

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    windows
))]
use hiewbie_core::device::{DeviceIo, DeviceSource};
use hiewbie_core::{
    ByteSource, FileOffset, Patch,
    device::{DeviceCapabilities, DeviceRecovery, DeviceWritePhase},
};

#[cfg(target_os = "freebsd")]
mod freebsd;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::LinuxDevice;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// Requested opening mode. The device reports the access actually available.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeviceOpenMode {
    ReadOnly,
    Write,
}

/// One selected medium. Clones retain its original handle and access grant.
#[derive(Clone)]
pub(crate) struct OpenDevice {
    capabilities: DeviceCapabilities,
    source: Arc<Mutex<dyn DeviceStorage>>,
}

trait DeviceStorage: ByteSource + Send {
    fn recovery(&self) -> Option<&DeviceRecovery>;
    fn commit(
        &mut self,
        patches: &[Patch],
        retry: bool,
        checkpoint: &mut dyn FnMut(DeviceWritePhase) -> io::Result<()>,
    ) -> io::Result<()>;
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    windows
))]
impl<I: DeviceIo + Send> DeviceStorage for DeviceSource<I> {
    fn recovery(&self) -> Option<&DeviceRecovery> {
        DeviceSource::recovery(self)
    }

    fn commit(
        &mut self,
        patches: &[Patch],
        retry: bool,
        checkpoint: &mut dyn FnMut(DeviceWritePhase) -> io::Result<()>,
    ) -> io::Result<()> {
        if retry {
            self.retry_pending(checkpoint)
        } else {
            self.write_patches(patches, checkpoint)
        }
    }
}

impl OpenDevice {
    pub(crate) fn open(path: &Path, mode: DeviceOpenMode) -> io::Result<Self> {
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        let access = match mode {
            DeviceOpenMode::ReadOnly => hiewbie_core::device::DeviceAccess::ReadOnly,
            DeviceOpenMode::Write => hiewbie_core::device::DeviceAccess::ExclusiveWrite,
        };
        #[cfg(target_os = "linux")]
        {
            LinuxDevice::open(path, access).map(Self::from_source)
        }
        #[cfg(windows)]
        {
            windows::WindowsDevice::open(path, access).map(Self::from_source)
        }
        #[cfg(target_os = "macos")]
        {
            macos::MacDevice::open(path, access).map(Self::from_source)
        }
        #[cfg(target_os = "freebsd")]
        {
            freebsd::FreeBsdDevice::open(path, mode).map(Self::from_source)
        }
        #[cfg(not(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "freebsd",
            windows
        )))]
        {
            let _ = (path, mode);
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "native device access is unavailable on this platform",
            ))
        }
    }

    #[cfg(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        windows
    ))]
    fn from_source<I: DeviceIo + Send + 'static>(source: DeviceSource<I>) -> Self {
        Self {
            capabilities: source.capabilities(),
            source: Arc::new(Mutex::new(source)),
        }
    }

    pub(crate) const fn capabilities(&self) -> DeviceCapabilities {
        self.capabilities
    }

    pub(crate) fn commit(
        &self,
        patches: &[Patch],
        retry: bool,
        publication: &crate::file::Publication,
    ) -> Result<(), crate::file::SaveError> {
        use crate::file::{PublicationPhase, SaveError};

        let mut source = self
            .source
            .lock()
            .map_err(|_| io::Error::other("device session lock was poisoned"))?;
        let result = source.commit(patches, retry, &mut |phase| match phase {
            DeviceWritePhase::Preparing if publication.phase() == PublicationPhase::Canceled => {
                Err(io::Error::from(io::ErrorKind::Interrupted))
            }
            DeviceWritePhase::Writing => publication.begin_write(),
            _ => Ok(()),
        });
        match result {
            Ok(()) if publication.phase() == PublicationPhase::Canceled => Err(SaveError::Canceled),
            Ok(()) => {
                publication.mark_published();
                Ok(())
            }
            Err(error) => {
                if let Some(recovery) = source.recovery() {
                    return Err(SaveError::DeviceWrite {
                        error,
                        recovery: recovery.clone(),
                    });
                }
                if publication.phase() == PublicationPhase::Canceled {
                    return Err(SaveError::Canceled);
                }
                Err(error.into())
            }
        }
    }
}

impl ByteSource for OpenDevice {
    fn len(&self) -> u64 {
        self.capabilities.geometry.length()
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        self.source
            .lock()
            .map_err(|_| io::Error::other("device session lock was poisoned"))?
            .read_at(offset, out)
    }
}

impl fmt::Debug for OpenDevice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpenDevice")
            .field("capabilities", &self.capabilities)
            .finish_non_exhaustive()
    }
}
