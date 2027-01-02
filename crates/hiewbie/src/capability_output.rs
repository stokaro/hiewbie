//! Report portable operations and capabilities provided by the native frontend.

use std::io::{self, Write};

use hiewbie_core::capabilities::{self, Backend, Capability, Category, Registry, Status};

const SAVE_METADATA: &str = if cfg!(windows) {
    "Windows saves check the owner, primary group, DACL, integrity label, and bounded named streams. Sparse allocation is probed on the destination. With SeSecurityPrivilege, audit SACL entries are copied and verified; without it, replacement can lose per-file audit entries and SACL protection. When unverifiable, F9 requires Y to replace. Esc cancels. Alt+S (Save Copy As) leaves the source intact."
} else if cfg!(target_os = "freebsd") {
    "FreeBSD saves check ownership, modes, user xattrs, and POSIX.1e or NFSv4 access ACLs. Without permission to list system xattrs, replacement can lose hidden attributes. When unverifiable, F9 requires Y to replace. Esc cancels. Alt+S (Save Copy As) leaves the source intact."
} else if cfg!(target_os = "macos") {
    "macOS saves check ownership, modes, extended ACLs, and supported visible xattrs."
} else if cfg!(target_os = "linux") {
    "Linux saves check ownership, modes, POSIX access ACLs, and supported visible xattrs."
} else {
    "Metadata checks depend on the host platform and filesystem."
};

const SAVE_PUBLICATION: &str = if cfg!(windows) {
    "NTFS saves lock the original and check its identity and length. Existing writable mappings can bypass the lock."
} else if cfg!(target_os = "freebsd") {
    "FreeBSD requires a vnode watch for local changes. Remote writes may escape the watch."
} else if cfg!(any(target_os = "linux", target_os = "macos")) {
    "F9 uses atomic exchange when supported. Without exchange it requires a local source watch."
} else {
    "F9 refuses replacement without a supported source check."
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
        "In a file of at least 32 MiB F9 writes only the changed bytes, at most 4 MiB, when the edit keeps the length. After an interruption, --recovery shows what was written and --restore-original puts the original bytes back.",
        "View Esc restores the opening modification time after a verified save. F10 keeps the saved time.",
        SAVE_METADATA,
        SAVE_PUBLICATION,
        "Without atomic exchange F9 requires hard links and briefly leaves the path absent. Publication and restoration refuse occupied paths. After interruption, opening the path or --recovery offers to move .hiewbie-reserve-*/original back. Save Copy As writes a separate file.",
        "Filesystem capabilities, access rights, and concurrent changes can prevent replacement. Power-loss qualification is pending.",
    ],
    evidence: &[
        "crates/hiewbie/tests/persistence.rs",
        "scripts/pty_smoke.py",
        "docs/adr/0001-document-storage.md",
    ],
};

const NATIVE_REBUILT_HEM: Capability<'static> = Capability {
    id: "extensions.hem-source",
    category: Category::Extensions,
    status: Status::Limited,
    backend: Some(Backend {
        name: "hiewbie",
        version: env!("CARGO_PKG_VERSION"),
    }),
    modes: &[],
    byte_orders: &[],
    limitations: &[
        "Runs HEM modules that were built from source for this system with the header of hiewbie, from F11 and --run-hem.",
        "A module has the rights of the user. Its process does not contain it.",
        "The modules do not see each other through Hem2Hem, and the browser build runs none.",
    ],
    evidence: &[
        "examples/hem-modules/README.md",
        "crates/hiewbie-native-plugin/tests/rebuilt_hem.rs",
        "scripts/replay_rebuilt_hem.py",
    ],
};

const NATIVE_LIVE: Capability<'static> = Capability {
    id: "session.mcp",
    category: Category::Extensions,
    status: Status::Limited,
    backend: Some(Backend {
        name: "hiewbie",
        version: env!("CARGO_PKG_VERSION"),
    }),
    modes: &[],
    byte_orders: &[],
    limitations: &[
        "One MCP client of the same user works in a running editor after the user shared the session.",
        "It reads, searches, disassembles and moves. Each change of the bytes asks the user, and no tool saves.",
        "MCP 2026-07-28, 2025-11-25 and 2025-06-18 over the standard streams of hiewbie --mcp. The browser build has no such session.",
    ],
    evidence: &[
        "docs/adr/0020-live-sessions-over-mcp.md",
        "crates/hiewbie/src/mcp_tests.rs",
        "scripts/pty_smoke.py",
    ],
};

const NATIVE_ARCHIVES: Capability<'static> = Capability {
    id: "format.archive",
    category: Category::Format,
    status: Status::Limited,
    backend: Some(Backend {
        name: "arcforge-core",
        version: hiewbie_archive::READER_VERSION,
    }),
    modes: &[],
    byte_orders: &[],
    limitations: &[
        "Lists the members of ZIP, 7z, RAR, TAR, AR, CPIO, XAR and single-file streams and opens one read-only. Nothing writes to an archive.",
        "Archives open up to 8 levels deep, with up to 500000 members each and 64 GiB per member. The names of an archive can use 512 MiB.",
        "An encrypted archive needs a terminal to ask for its password.",
        "The browser build has no archive reader and opens the bytes.",
    ],
    evidence: &[
        "docs/adr/0019-archive-members.md",
        "crates/hiewbie/tests/archive_cli.rs",
        "scripts/pty_smoke.py",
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
const HEM_SCOPE: &str = "F11 lists the modules in the Hem folder next to hiewbie.exe, and --run-hem runs one without a terminal. The Windows x64 and ARM64 archives include hiewbie-hem-host.exe. This 32-bit helper loads each original x86 DLL and serves its gateway calls.";

#[cfg(not(windows))]
const HEM_SCOPE: &str = "F11 lists the modules in the Hem folder next to hiewbie, and --run-hem runs one without a terminal. The hiewbie-hem-portable-host child interprets each original x86 DLL and serves its gateway calls. Qualified macOS, GNU/Linux, and FreeBSD packages carry the same-target helper next to the editor.";

#[cfg(windows)]
const HEM_AUTHORIZATION: &str = "A module runs only after a grant for its SHA-256. Its native code then runs with the user's rights, outside any sandbox, and can change files itself. The helper turns data execution prevention off for a module not marked compatible with it.";

#[cfg(not(windows))]
const HEM_AUTHORIZATION: &str = "A module runs only after a grant for its SHA-256. Every validated PE32 x86 HEM gets the same generic restricted policy: checked editor operations and safe compiler-runtime shims, without arbitrary file, network, process, device, console, GUI, or dynamic-dependency authority. A qualified digest carries recorded evidence; another artifact runs best effort without a parity or support claim. The child is a failure boundary, not an operating-system sandbox; document edits still wait for review.";

#[cfg(windows)]
const HEM_COVERAGE: &str = "The Windows x64 reference covers the modules listed in ADR 0012. The ARM64 package replay covers the ABI fixture, XorBlock 1.00 and PeEntryPointHere 1.05. Modules that need an interactive desktop have separate requirements. A run notes the services it asked for that hiewbie does not provide.";

#[cfg(not(windows))]
const HEM_QUALIFICATION: &str = "Thirty-seven exact SHA-256-bound artifacts are qualified: PeEntryPointHere 1.05, XorBlock 1.00, SubBlock 1.00, AddBlock 1.00, FileWalker 1.12, mbytes2csrc 1.00, CheckSumAdjust 1.33, LibView 1.01, ElTorito 1.00, 19 dosprog modules, Kiewtai 0.5, SDK Sample1 1.20 and Sample2 1.01, Merces CopyAs 2.00 and Hashes 2.00, SVD CopyAs 1.00, SVD Hashes 1.02, SVD Keyhelp, and Taviso hiewkey. CI compares reached calls; a new safe call does not block the user's run. See docs/evidence/hem/portable-qualified-traces.json.";

#[cfg(not(windows))]
const HEM_COVERAGE: &str = "Thirty-four included public-corpus variants pass on macOS arm64 and with x86-64 binaries under Rosetta 2 on Apple silicon; SECTOR is excluded and Intel Mac hardware is untested. Linux and FreeBSD package gates execute the child protocol; their public-module workflows remain untested. Browser delivery and deeper callback patterns remain unverified under #517.";

#[cfg(windows)]
const HEM_EVIDENCE: &[&str] = &[
    "docs/adr/0012-windows-hem-helper.md",
    "docs/evidence/hem/windows-helper-reference.json",
    "scripts/qualify_windows_hem.py",
    "crates/hiewbie/tests/hem_cli.rs",
    "crates/hiewbie/src/terminal/hem_tests.rs",
];

#[cfg(not(windows))]
const HEM_EVIDENCE: &[&str] = &[
    "docs/adr/0011-portable-hem-runtime.md",
    "docs/evidence/hem/corpus-results/macos-arm64.json",
    "docs/evidence/hem/corpus-results/macos-x86_64.json",
    "docs/evidence/hem/macos-x86_64-qualification.json",
    "docs/evidence/hem/portable-hiew-comparison.json",
    "docs/evidence/hem/portable-qualified-traces.json",
    "docs/evidence/hem/svd-copyas-hiew-863.json",
    "docs/evidence/hem/svd-hashes-hiew-863.json",
    "build/targets.json",
    "scripts/linux_guest_smoke.py",
    "build/freebsd/guest.sh",
    "crates/hiewbie-hem-portable/tests/portable_host.rs",
    "crates/hiewbie/tests/hem_cli.rs",
];

#[cfg(windows)]
const HEM_BACKEND: &str = "hiewbie-hem-host";

#[cfg(not(windows))]
const HEM_BACKEND: &str = "hiewbie-hem-portable-host";

#[cfg(windows)]
const HEM_MISSING: &str = "hiewbie-hem-host.exe is not next to hiewbie.exe. Restore it from the same Windows package to run original HEM DLLs.";

#[cfg(not(windows))]
const HEM_MISSING: &str = "hiewbie-hem-portable-host is not next to hiewbie, so original HEM DLLs cannot run in this installation. Reinstall the native package for this platform.";

/// Original HEM DLLs, where the helper is present.
const INSTALLED_HEM: Capability<'static> = Capability {
    id: "extensions.hem",
    category: Category::Extensions,
    status: Status::Limited,
    backend: Some(Backend {
        name: HEM_BACKEND,
        version: env!("CARGO_PKG_VERSION"),
    }),
    modes: &[],
    byte_orders: &[],
    limitations: &[
        HEM_SCOPE,
        HEM_AUTHORIZATION,
        #[cfg(not(windows))]
        HEM_QUALIFICATION,
        HEM_COVERAGE,
    ],
    evidence: HEM_EVIDENCE,
};

/// Original HEM DLLs, where the helper is missing.
const MISSING_HEM: Capability<'static> = Capability {
    id: "extensions.hem",
    category: Category::Extensions,
    status: Status::Unavailable,
    backend: None,
    modes: &[],
    byte_orders: &[],
    limitations: &[
        HEM_MISSING,
        HEM_SCOPE,
        HEM_AUTHORIZATION,
        #[cfg(not(windows))]
        HEM_QUALIFICATION,
        HEM_COVERAGE,
    ],
    evidence: HEM_EVIDENCE,
};

/// The HEM entry of this installation: the helper that F11 and `--run-hem`
/// would start, if it is there.
fn hem() -> Capability<'static> {
    match crate::hem_run::helper_path() {
        Ok(path) if path.is_file() => INSTALLED_HEM,
        _ => MISSING_HEM,
    }
}

pub(super) fn write(json: bool, output: &mut impl Write) -> io::Result<()> {
    let hem = hem();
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
    registry
        .register(NATIVE_REBUILT_HEM)
        .map_err(io::Error::other)?;
    registry.register(NATIVE_LIVE).map_err(io::Error::other)?;
    registry
        .register(NATIVE_ARCHIVES)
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
    fn the_portable_entry_describes_binary_artifacts_and_supported_abis() {
        let text = limitations("extensions.portable");
        assert!(text.contains(".hxe"), "{text}");
        assert!(text.contains("hiewbie.manifest"), "{text}");
        for version in 1..=3 {
            assert!(
                !text.contains(&format!("Version {version} manifests")),
                "{text}"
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
