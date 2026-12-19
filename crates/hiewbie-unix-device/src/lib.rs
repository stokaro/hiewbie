//! Native geometry queries on an already opened device handle, and the list
//! of block devices that Files offers.
#![deny(unsafe_code)]

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod darwin;

#[cfg(target_os = "freebsd")]
#[allow(unsafe_code)]
pub mod freebsd;

#[cfg(target_os = "macos")]
pub use darwin::{disk_is_virtual, disk_is_writable, probe_disk, synchronize_disk_cache};

#[cfg(any(target_os = "macos", target_os = "freebsd"))]
#[allow(unsafe_code)]
mod mounts;

#[cfg(any(target_os = "macos", target_os = "freebsd"))]
pub use mounts::mounts;

pub mod block_devices;

pub use block_devices::BlockDevice;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
pub use block_devices::block_devices;

/// A mounted filesystem from the kernel mount table.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Mount {
    pub path: std::ffi::OsString,
    pub file_system: std::ffi::OsString,
    /// The system marks the mount as no place for user files.
    pub hidden: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Geometry {
    pub length: u64,
    pub logical_sector: u32,
    pub physical_sector: Option<u32>,
}
