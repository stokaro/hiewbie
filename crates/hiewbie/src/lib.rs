//! Native file storage and persistence for the portable editor core.

#[cfg(target_os = "linux")]
pub mod device;
pub mod file;
