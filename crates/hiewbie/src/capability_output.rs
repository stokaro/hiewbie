//! Report portable operations and capabilities provided by the native frontend.

use std::io::{self, Write};

use hiewbie_core::capabilities::{self, Backend, Capability, Category, Registry, Status};

const SAVE_METADATA: &str = if cfg!(windows) {
    "Windows saves check the owner, primary group, DACL, integrity label, and bounded named streams. Sparse allocation is probed on the destination. With SeSecurityPrivilege, audit SACL entries are copied and verified; without it, the replacement keeps only audit entries inherited from its directory."
} else if cfg!(target_os = "freebsd") {
    "FreeBSD saves check ownership, modes, user xattrs, and POSIX.1e or NFSv4 access ACLs. Privileges can hide system xattrs."
} else if cfg!(target_os = "macos") {
    "macOS saves check ownership, modes, extended ACLs, and supported visible xattrs."
} else if cfg!(target_os = "linux") {
    "Linux saves check ownership, modes, POSIX access ACLs, and supported visible xattrs."
} else {
    "Metadata checks depend on the host platform and filesystem."
};

const NATIVE_SAVE: Capability<'static> = Capability {
    id: "raw.native-save",
    category: Category::Raw,
    status: Status::Limited,
    backend: Some(Backend {
        name: "hiewbie",
        version: env!("CARGO_PKG_VERSION"),
    }),
    modes: &[],
    byte_orders: &[],
    limitations: &[
        "Replacement requires a writable, single-link regular file. Save Copy As can export logical bytes to a new path.",
        "View Esc restores the opening modification time after a verified save. F10 keeps the saved time.",
        SAVE_METADATA,
        "Filesystem capabilities, access rights, and concurrent changes can prevent replacement. Power-loss qualification is pending.",
    ],
    evidence: &[
        "crates/hiewbie/tests/persistence.rs",
        "scripts/pty_smoke.py",
        "docs/adr/0001-document-storage.md",
    ],
};

const NATIVE_ANNOTATIONS: Capability<'static> = Capability {
    id: "raw.native-annotations",
    category: Category::Raw,
    status: Status::Available,
    backend: Some(Backend {
        name: "hiewbie",
        version: env!("CARGO_PKG_VERSION"),
    }),
    modes: &["text", "hex", "code"],
    byte_orders: &[],
    limitations: &[
        "Native UTF-8 annotation sidecars require a matching file identity and SHA-256.",
        "Bookmark persistence is opt-in. HIEW .names and map interchange are separate capabilities.",
    ],
    evidence: &[
        "docs/annotations.md",
        "crates/hiewbie/src/file/annotations.rs",
        "scripts/pty_smoke.py",
    ],
};

#[cfg(target_os = "linux")]
const NATIVE_DEVICE: Capability<'static> = Capability {
    id: "devices.raw",
    category: Category::Devices,
    status: Status::Limited,
    backend: Some(Backend {
        name: "Linux block devices",
        version: env!("CARGO_PKG_VERSION"),
    }),
    modes: &[],
    byte_orders: &[],
    limitations: &[
        "Open an explicit device path. Read access depends on node permissions.",
        "Writes require an exclusive device claim and a kernel disk sequence identifier. Only fixed-size overwrites are supported.",
        "Device persistence is in place. A failed transfer can partially change the medium.",
    ],
    evidence: &[
        "crates/hiewbie/src/device/linux.rs",
        "scripts/linux_device_fixture.py",
        "docs/architecture.md",
    ],
};

#[cfg(windows)]
const NATIVE_DEVICE: Capability<'static> = Capability {
    id: "devices.raw",
    category: Category::Devices,
    status: Status::Limited,
    backend: Some(Backend {
        name: "Windows disk and volume handles",
        version: env!("CARGO_PKG_VERSION"),
    }),
    modes: &[],
    byte_orders: &[],
    limitations: &[
        "Open an explicit physical disk or volume path. Direct access depends on Windows privileges.",
        "Writes require fixed media with an identity, plus an offline physical disk with exclusive access or a locked volume.",
        "Device persistence is in place. A failed transfer can partially change the medium.",
    ],
    evidence: &[
        "crates/hiewbie/src/device/windows.rs",
        "crates/hiewbie-windows-metadata/src/device.rs",
        "docs/architecture.md",
    ],
};

#[cfg(target_os = "macos")]
const NATIVE_DEVICE: Capability<'static> = Capability {
    id: "devices.raw",
    category: Category::Devices,
    status: Status::Limited,
    backend: Some(Backend {
        name: "macOS BSD disk devices",
        version: env!("CARGO_PKG_VERSION"),
    }),
    modes: &[],
    byte_orders: &[],
    limitations: &[
        "Open an explicit block or raw disk node. Access depends on macOS device permissions.",
        "Writes require an exclusive I/O Kit storage lock and use fixed-size sector overwrites.",
        "Device persistence is in place. A failed transfer can partially change the medium.",
    ],
    evidence: &[
        "crates/hiewbie/src/device/macos.rs",
        "crates/hiewbie-unix-device/src/darwin.rs",
        "scripts/macos_device_fixture.py",
        "docs/architecture.md",
    ],
};

#[cfg(target_os = "freebsd")]
const NATIVE_DEVICE: Capability<'static> = Capability {
    id: "devices.raw",
    category: Category::Devices,
    status: Status::Limited,
    backend: Some(Backend {
        name: "FreeBSD GEOM providers",
        version: env!("CARGO_PKG_VERSION"),
    }),
    modes: &[],
    byte_orders: &[],
    limitations: &[
        "Open a canonical provider under /dev in the disk-backed GEOM topology.",
        "Write access is advisory and limited to DISK, MD, and PART. Active writers and exclusive consumers prevent access.",
        "Device persistence is in place. A failed transfer can partially change the medium.",
    ],
    evidence: &[
        "crates/hiewbie/src/device/freebsd.rs",
        "crates/hiewbie-unix-device/src/freebsd.rs",
        "docs/architecture.md",
    ],
};

#[cfg(windows)]
const HEM_SCOPE: &str = "F11 lists the modules in the Hem folder next to hiewbie.exe, and --run-hem runs one without a terminal. A 32-bit helper process, hiewbie-hem-host.exe, loads each original x86 DLL and serves its gateway calls. The Windows x64 archive carries the helper.";

#[cfg(windows)]
const HEM_AUTHORIZATION: &str = "A module runs only after a grant for its SHA-256. Its native code then runs with the user's rights, outside any sandbox, and can change files itself. The helper turns data execution prevention off for a module not marked compatible with it.";

#[cfg(windows)]
const HEM_COVERAGE: &str = "Tests run the fixture and the public modules that ADR 0012 lists in Hyper-V isolated Windows Server 2022 containers. Modules that need an interactive desktop and Windows ARM64 (#572) are not verified. A run notes the services it asked for that hiewbie does not provide.";

#[cfg(windows)]
const HEM_EVIDENCE: &[&str] = &[
    "docs/adr/0012-windows-hem-helper.md",
    "docs/evidence/hem/windows-helper-reference.json",
    "crates/hiewbie/tests/hem_cli.rs",
    "crates/hiewbie/src/terminal/hem_tests.rs",
];

/// Original HEM DLLs, where the helper is present.
#[cfg(windows)]
const NATIVE_HEM: Capability<'static> = Capability {
    id: "extensions.hem",
    category: Category::Extensions,
    status: Status::Limited,
    backend: Some(Backend {
        name: "hiewbie-hem-host",
        version: env!("CARGO_PKG_VERSION"),
    }),
    modes: &[],
    byte_orders: &[],
    limitations: &[HEM_SCOPE, HEM_AUTHORIZATION, HEM_COVERAGE],
    evidence: HEM_EVIDENCE,
};

/// Original HEM DLLs, where the helper is missing.
#[cfg(windows)]
const NATIVE_HEM_MISSING: Capability<'static> = Capability {
    id: "extensions.hem",
    category: Category::Extensions,
    status: Status::Unavailable,
    backend: None,
    modes: &[],
    byte_orders: &[],
    limitations: &[
        "hiewbie-hem-host.exe is not next to hiewbie.exe, so original HEM DLLs cannot run in this installation. Only the Windows x64 archive carries the helper.",
        HEM_SCOPE,
        HEM_AUTHORIZATION,
        HEM_COVERAGE,
    ],
    evidence: HEM_EVIDENCE,
};

/// The HEM entry of this installation: the helper that F11 and `--run-hem`
/// would start, if it is there.
#[cfg(windows)]
fn native_hem() -> Capability<'static> {
    match crate::hem_run::helper_path() {
        Ok(path) if path.is_file() => NATIVE_HEM,
        _ => NATIVE_HEM_MISSING,
    }
}

pub(super) fn write(json: bool, output: &mut impl Write) -> io::Result<()> {
    #[cfg(windows)]
    let hem = native_hem();
    let mut registry = Registry::new();
    for capability in capabilities::current().capabilities {
        #[cfg(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "freebsd",
            windows
        ))]
        let capability = if capability.id == NATIVE_DEVICE.id {
            &NATIVE_DEVICE
        } else {
            capability
        };
        #[cfg(windows)]
        let capability = if capability.id == hem.id {
            &hem
        } else {
            capability
        };
        registry.register(*capability).map_err(io::Error::other)?;
    }
    registry.register(NATIVE_SAVE).map_err(io::Error::other)?;
    registry
        .register(NATIVE_ANNOTATIONS)
        .map_err(io::Error::other)?;
    let report = registry.report();
    if json {
        serde_json::to_writer_pretty(&mut *output, &report).map_err(|error| {
            io::Error::new(error.io_error_kind().unwrap_or(io::ErrorKind::Other), error)
        })?;
        return writeln!(output);
    }
    writeln!(
        output,
        "hiewbie {} capabilities (schema {})",
        report.version, report.schema_version
    )?;
    writeln!(output, "{}\n", report.scope)?;
    writeln!(output, "{:<26} {:<11} BACKEND", "CAPABILITY", "STATUS")?;
    for entry in report.capabilities {
        write!(output, "{:<26} {:<11} ", entry.id, entry.status.to_string())?;
        match entry.backend {
            Some(backend) => writeln!(output, "{} {}", backend.name, backend.version)?,
            None => writeln!(output, "none")?,
        }
        if !entry.modes.is_empty() {
            writeln!(
                output,
                "  Modes: {}; byte order: {}",
                entry.modes.join(", "),
                entry.byte_orders.join(", ")
            )?;
        }
        for limitation in entry.limitations {
            writeln!(output, "  Limit: {limitation}")?;
        }
    }
    writeln!(
        output,
        "\nResearch probes, host targets, and browser availability are separate; see docs/capabilities.md."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The limitations of an entry of the report this executable writes.
    fn limitations(id: &str) -> String {
        let mut output = Vec::new();
        write(true, &mut output).unwrap();
        let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
        let entry = report["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["id"] == id)
            .unwrap()
            .clone();
        entry["limitations"].to_string()
    }

    #[test]
    fn the_portable_entry_names_every_manifest_version_and_abi_the_editor_accepts() {
        use hiewbie_core::extensions::Descriptor;
        let text = limitations("extensions.portable");
        for version in 1..=9 {
            // A header alone is refused, but only an unknown version is
            // refused for its version.
            let accepted = match Descriptor::parse(&format!("hiewbie-extension {version}\n")) {
                Ok(_) => true,
                Err(error) => !error.to_string().contains("unsupported version"),
            };
            assert_eq!(
                text.contains(&format!("Version {version} manifests")),
                accepted,
                "version {version}: {text}"
            );
        }
        for abi in 1..=9 {
            let accepted = (hiewbie_plugin::ABI..=hiewbie_plugin::INTEGRATED_ABI).contains(&abi);
            assert_eq!(
                text.contains(&format!("plugin ABI {abi}"))
                    || text.contains(&format!("Plugin ABI {abi}")),
                accepted,
                "ABI {abi}: {text}"
            );
        }
    }

    #[test]
    fn output_failures_are_reported_without_terminal_initialization() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        for json in [false, true] {
            assert_eq!(
                write(json, &mut Broken).unwrap_err().kind(),
                io::ErrorKind::BrokenPipe
            );
        }
    }
}
