//! Read Windows filesystem metadata and enumerate assigned drive letters.
#![deny(unsafe_code)]

#[cfg(any(windows, test))]
mod stream_info;

#[cfg(windows)]
#[allow(unsafe_code)]
mod device;

#[cfg(windows)]
#[allow(unsafe_code)]
mod native;

#[cfg(windows)]
#[allow(unsafe_code)]
mod security;

#[cfg(windows)]
#[allow(unsafe_code)]
mod write_watch;

#[cfg(windows)]
pub use device::{
    DeviceProbe, allow_device_volume_tail, check_offline_disk, lock_device_volume,
    open_device_handle, probe_device,
};
#[cfg(windows)]
pub use native::{
    allocated_bytes, change_time, drive_target, enable_sparse, logical_drive_mask,
    open_for_timestamp_update, remove_name_now, streams, write_streams,
};
#[cfg(windows)]
pub use security::SecuritySnapshot;
#[cfg(windows)]
pub use stream_info::StreamInfo;
#[cfg(windows)]
pub use write_watch::WriteWatch;
