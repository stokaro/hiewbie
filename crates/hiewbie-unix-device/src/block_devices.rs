//! The block devices that the Files Devices list offers. Nothing here opens a
//! device: the listing reads directory names and, on Linux, the size that
//! sysfs reports.

use std::cmp::Ordering;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// The most directory entries one listing reads.
const MAX_ENTRIES: usize = 4096;

/// A device node that the Devices list shows and opens read-only on Enter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BlockDevice {
    /// The node name without `/dev/`, such as `disk3s1`.
    pub name: String,
    pub path: PathBuf,
}

/// List the whole disks and partitions of this host, at most `limit` of them.
#[cfg(target_os = "macos")]
pub fn block_devices(limit: usize) -> io::Result<Vec<BlockDevice>> {
    dev_nodes(Path::new("/dev"), limit, is_darwin_disk)
}

/// List the whole disks and partitions of this host, at most `limit` of them.
#[cfg(target_os = "freebsd")]
pub fn block_devices(limit: usize) -> io::Result<Vec<BlockDevice>> {
    dev_nodes(Path::new("/dev"), limit, is_freebsd_disk)
}

/// List the whole disks and partitions of this host, at most `limit` of them.
#[cfg(target_os = "linux")]
pub fn block_devices(limit: usize) -> io::Result<Vec<BlockDevice>> {
    sysfs_block(Path::new("/sys/class/block"), Path::new("/dev"), limit)
}

/// The `/dev` nodes whose names `accept` takes, in natural order.
pub fn dev_nodes(
    dev: &Path,
    limit: usize,
    accept: fn(&str) -> bool,
) -> io::Result<Vec<BlockDevice>> {
    let mut devices = Vec::new();
    for entry in fs::read_dir(dev)?.take(MAX_ENTRIES) {
        let Ok(name) = entry?.file_name().into_string() else {
            continue;
        };
        if accept(&name) {
            devices.push(BlockDevice {
                path: dev.join(&name),
                name,
            });
        }
    }
    Ok(sorted(devices, limit))
}

/// The entries of `/sys/class/block` that hold data, with their `/dev`
/// nodes. sysfs writes `!` for a `/` in a node name, as in `cciss!c0d0`.
pub fn sysfs_block(sys: &Path, dev: &Path, limit: usize) -> io::Result<Vec<BlockDevice>> {
    let mut devices = Vec::new();
    for entry in fs::read_dir(sys)?.take(MAX_ENTRIES) {
        let Ok(raw) = entry?.file_name().into_string() else {
            continue;
        };
        if raw.is_empty()
            || raw.starts_with('.')
            || !raw
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"!-_.:".contains(&byte))
        {
            continue;
        }
        // An unused loop or RAM disk reports no sectors and holds nothing to inspect.
        if sectors(&sys.join(&raw).join("size")) == Some(0) {
            continue;
        }
        let name = raw.replace('!', "/");
        devices.push(BlockDevice {
            path: dev.join(&name),
            name,
        });
    }
    Ok(sorted(devices, limit))
}

/// The sector count in a sysfs `size` file, or `None` when it cannot be read.
fn sectors(path: &Path) -> Option<u64> {
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(32)
        .read_to_string(&mut text)
        .ok()?;
    text.trim().parse().ok()
}

/// A macOS whole disk `diskN` or slice `diskNsM`.
pub fn is_darwin_disk(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("disk") else {
        return false;
    };
    let mut parts = rest.split('s');
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    parts.next().is_some_and(digits) && parts.next().is_none_or(digits) && parts.next().is_none()
}

/// A FreeBSD ATA, SCSI or USB, NVMe or VirtIO disk and its partitions, such
/// as `ada0`, `da1p2`, `nvd0`, `nda0s1a` or `vtbd0`.
pub fn is_freebsd_disk(name: &str) -> bool {
    ["ada", "da", "nvd", "nda", "vtbd"].iter().any(|prefix| {
        name.strip_prefix(prefix).is_some_and(|rest| {
            rest.starts_with(|c: char| c.is_ascii_digit())
                && rest.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
    })
}

fn sorted(mut devices: Vec<BlockDevice>, limit: usize) -> Vec<BlockDevice> {
    devices.sort_by(|a, b| natural(&a.name, &b.name));
    devices.dedup();
    devices.truncate(limit);
    devices
}

/// Compare names so that `disk2` comes before `disk10`.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    loop {
        match (a.first(), b.first()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let run = |s: &[u8]| s.iter().take_while(|c| c.is_ascii_digit()).count();
                let (left, right) = (run(a), run(b));
                let trim = |s: &[u8]| {
                    let zeros = s.iter().take_while(|&&c| c == b'0').count();
                    s[zeros..].to_vec()
                };
                let (x, y) = (trim(&a[..left]), trim(&b[..right]));
                let order = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
                if order != Ordering::Equal {
                    return order;
                }
                a = &a[left..];
                b = &b[right..];
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(y);
                }
                a = &a[1..];
                b = &b[1..];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A generated directory under the system temporary directory.
    struct Fixture(PathBuf);

    impl Fixture {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("hiewbie-unix-device-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self, name: &str, contents: &str) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names(devices: &[BlockDevice]) -> Vec<&str> {
        devices.iter().map(|device| device.name.as_str()).collect()
    }

    #[test]
    fn macos_lists_disks_and_slices_in_natural_order() {
        let dev = Fixture::new("darwin");
        for name in [
            "disk10",
            "disk2s1",
            "disk0",
            "disk2",
            "rdisk0",
            "disk3s1s1",
            "disk",
            "disks1",
            "tty",
            "null",
        ] {
            dev.file(name, "");
        }
        let devices = dev_nodes(&dev.0, 16, is_darwin_disk).unwrap();
        assert_eq!(names(&devices), ["disk0", "disk2", "disk2s1", "disk10"]);
        assert_eq!(devices[0].path, dev.0.join("disk0"));
        assert_eq!(
            names(&dev_nodes(&dev.0, 2, is_darwin_disk).unwrap()),
            ["disk0", "disk2"]
        );
    }

    #[test]
    fn freebsd_lists_the_disk_drivers_and_their_partitions() {
        let dev = Fixture::new("freebsd");
        for name in [
            "ada0", "ada0p1", "da1", "da10", "nvd0", "nda0s1a", "vtbd0", "dax", "cd0", "ada",
            "ttyu0", "da0.eli",
        ] {
            dev.file(name, "");
        }
        let devices = dev_nodes(&dev.0, 16, is_freebsd_disk).unwrap();
        assert_eq!(
            names(&devices),
            ["ada0", "ada0p1", "da1", "da10", "nda0s1a", "nvd0", "vtbd0"]
        );
    }

    #[test]
    fn linux_skips_empty_devices_and_maps_sysfs_names_to_dev_nodes() {
        let sys = Fixture::new("sysfs");
        sys.file("sda/size", "2048\n");
        sys.file("sda1/size", "1024\n");
        sys.file("nvme0n1/size", "4096\n");
        sys.file("loop0/size", "0\n");
        sys.file("cciss!c0d0/size", "8\n");
        sys.file("sr0/missing", "");
        sys.file("bad name/size", "8\n");
        let devices = sysfs_block(&sys.0, Path::new("/dev"), 16).unwrap();
        assert_eq!(
            names(&devices),
            ["cciss/c0d0", "nvme0n1", "sda", "sda1", "sr0"]
        );
        assert_eq!(devices[0].path, Path::new("/dev/cciss/c0d0"));
        assert_eq!(devices[2].path, Path::new("/dev/sda"));
    }

    #[test]
    fn a_missing_directory_is_an_error() {
        let missing = std::env::temp_dir().join("hiewbie-unix-device-missing-directory");
        assert!(dev_nodes(&missing, 4, is_darwin_disk).is_err());
        assert!(sysfs_block(&missing, Path::new("/dev"), 4).is_err());
    }

    #[test]
    fn natural_order_compares_digit_runs_by_value() {
        let mut names = vec!["disk10", "disk9", "disk009s1", "disk1s10", "disk1s2", "da"];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(
            names,
            ["da", "disk1s2", "disk1s10", "disk9", "disk009s1", "disk10"]
        );
    }
}
