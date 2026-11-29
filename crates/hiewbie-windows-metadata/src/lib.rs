//! Read file stream and revision metadata through a live Windows handle.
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
    allocated_bytes, change_time, enable_sparse, open_for_timestamp_update, streams, write_streams,
};
#[cfg(windows)]
pub use security::SecuritySnapshot;
#[cfg(windows)]
pub use stream_info::StreamInfo;
