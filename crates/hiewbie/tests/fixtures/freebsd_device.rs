use std::{env, fs::File, io::ErrorKind, path::PathBuf};

use hiewbie::file::{DeviceOpenMode, FileSource};
use hiewbie_core::{
    ByteSource, FileOffset,
    device::{DeviceAccess, DeviceKind},
};

const DEVICE: &str = "HIEWBIE_FREEBSD_DEVICE_FIXTURE";

fn fixture() -> PathBuf {
    let path = PathBuf::from(env::var_os(DEVICE).expect("qualifier must create the memory disk"));
    let unit = path.to_str().unwrap().strip_prefix("/dev/md").unwrap();
    assert!(!unit.is_empty() && unit.bytes().all(|byte| byte.is_ascii_digit()));
    path
}

#[test]
#[ignore = "requires a disposable GEOM provider in the FreeBSD qualification guest"]
fn memory_disk_geometry_and_advisory_access() {
    let path = fixture();
    let mut reader = FileSource::open_device(&path, DeviceOpenMode::ReadOnly).unwrap();
    let access = reader.device_capabilities().unwrap();
    assert_eq!(access.kind, DeviceKind::Logical);
    assert_eq!(access.access, DeviceAccess::ReadOnly);
    assert_eq!(access.geometry.length(), 1024 * 1024);
    assert_eq!(access.geometry.logical_sector(), 512);
    assert_eq!(access.geometry.physical_sector(), None);
    assert!(!reader.supports_structural_edits());
    let mut bytes = [0; 6];
    assert_eq!(reader.read_at(FileOffset::new(1), &mut bytes).unwrap(), 6);
    assert_eq!(&bytes, b"IEWBIE");
    drop(reader);

    let raw = File::options().read(true).write(true).open(&path).unwrap();
    let busy = FileSource::open_device(&path, DeviceOpenMode::Write).unwrap_err();
    assert_eq!(busy.kind(), ErrorKind::ResourceBusy);
    drop(raw);

    let writer = FileSource::open_device(&path, DeviceOpenMode::Write).unwrap();
    assert_eq!(
        writer.device_capabilities().unwrap().access,
        DeviceAccess::AdvisoryWrite
    );
    let competing = FileSource::open_device(&path, DeviceOpenMode::Write).unwrap_err();
    assert_eq!(competing.kind(), ErrorKind::ResourceBusy);
    let reader = FileSource::open_device(&path, DeviceOpenMode::ReadOnly).unwrap();
    assert_eq!(reader.len(), writer.len());
}

#[test]
#[ignore = "requires an ordinary user and the disposable read-only FreeBSD fixture"]
fn memory_disk_write_denied_before_edit() {
    let path = fixture();
    assert!(FileSource::open_device(&path, DeviceOpenMode::ReadOnly).is_ok());
    let error = FileSource::open_device(&path, DeviceOpenMode::Write).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
}
