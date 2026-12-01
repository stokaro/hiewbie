//! Read Windows filesystem metadata and enumerate assigned drive letters.
#![deny(unsafe_code)]

#[cfg(any(windows, test))]
mod stream_info;

#[cfg(windows)]
#[allow(unsafe_code)]
mod native;

#[cfg(windows)]
#[allow(unsafe_code)]
mod security;

#[cfg(windows)]
pub use native::{
    allocated_bytes, change_time, drive_target, enable_sparse, logical_drive_mask,
    open_for_timestamp_update, streams, write_streams,
};
#[cfg(windows)]
pub use security::SecuritySnapshot;
#[cfg(windows)]
pub use stream_info::StreamInfo;
