//! Native geometry queries on an already opened device handle.
#![deny(unsafe_code)]

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod darwin;

#[cfg(target_os = "freebsd")]
#[allow(unsafe_code)]
pub mod freebsd;

#[cfg(target_os = "macos")]
pub use darwin::{disk_is_virtual, disk_is_writable, probe_disk, synchronize_disk_cache};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Geometry {
    pub length: u64,
    pub logical_sector: u32,
    pub physical_sector: Option<u32>,
}
