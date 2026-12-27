//! Native file storage and persistence for the portable editor core.

pub mod archive;
pub mod device;
pub mod file;
mod version;

pub use version::version;
