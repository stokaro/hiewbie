//! Extensions that load because the open file needs them. The rest of the
//! extension directory waits for the first F8, F11, F1 or Ctrl+A list.

use std::path::{Path, PathBuf};

use hiewbie_core::ByteSource;
use hiewbie_core::extensions::{AnalysisManifest, Artifact, Descriptor};
use hiewbie_core::instructions::MachineFacts;

use super::artifact_paths;
use crate::extension_run::read_artifact;
use crate::terminal::Ui;

/// Bytes of packages that one session reads while a file opens. The packages
/// after them wait for the first list, so a full directory cannot hold up a
/// file. The largest plugin of this repository has less than 100 KiB.
const MAX_SCANNED_BYTES: usize = 32 * 1024 * 1024;

/// A plugin of the extension directory that can claim a file.
pub(super) struct Package {
    path: PathBuf,
    manifest: Box<AnalysisManifest>,
}

/// The machine for which the packages were compared with the open file.
#[derive(Eq, PartialEq)]
pub(in crate::terminal) struct Checked(Option<MachineFacts>);

/// Read the manifests of the directory, in the order of the file names,
/// without compiling a module. A package or a directory that cannot be read
/// is left out: the first list tries it again and shows the reason. `limit`
/// bounds the bytes of all packages.
fn read_packages(directory: &Path, limit: usize) -> Vec<Package> {
    let mut packages = Vec::new();
    let mut left = limit;
    for path in artifact_paths(directory).unwrap_or_default() {
        let Ok(bytes) = read_artifact(&path) else {
            continue;
        };
        let Some(rest) = left.checked_sub(bytes.len()) else {
            break;
        };
        left = rest;
        let Ok(artifact) = Artifact::parse(&bytes) else {
            continue;
        };
        if let Descriptor::Analysis(manifest) = artifact.descriptor
            && (!manifest.formats.is_empty() || manifest.contributions.binds_machines())
        {
            packages.push(Package { path, manifest });
        }
    }
    packages
}

impl<S: ByteSource> Ui<S> {
    /// Load the installed plugins that claim the open file, and no others.
    /// The event loop calls this before it draws. A second call does nothing
    /// until the header, a slice or raw bytes name another machine.
    pub(in crate::terminal) fn load_claiming_extensions(&mut self) {
        let checked = Checked(self.editor.machine_facts());
        if self.extension_discovery.done || self.extension_claims.as_ref() == Some(&checked) {
            return;
        }
        self.extension_claims = Some(checked);
        let Some(directory) = &self.extension_directory else {
            return;
        };
        let packages = self
            .extension_discovery
            .packages
            .get_or_insert_with(|| read_packages(directory, MAX_SCANNED_BYTES));
        let extensions = &self.extensions;
        let editor = &mut self.editor;
        let claiming: Vec<PathBuf> = packages
            .iter()
            .filter(|package| {
                extensions.position(&package.manifest.id).is_none()
                    && editor.is_claimed_by(&package.manifest)
            })
            .map(|package| package.path.clone())
            .collect();
        if claiming.is_empty() {
            return;
        }
        for path in claiming {
            // The first list tries a failed package again and shows why.
            let _ = self.load_from_directory(&path);
        }
        self.sort_installed_extensions();
    }

    /// Apply the address map of a loaded plugin before the next screen. The
    /// event loop reads a header in the background, and that step calls no
    /// plugin. While the header is not read, or bytes of it are being edited,
    /// the screen keeps the map that it has.
    pub(in crate::terminal) fn refresh_plugin_map(&mut self) {
        if !self.editor.analysis_preparation_needed(false) {
            self.editor.refresh_address_map();
        }
    }

    /// Load a package and note that it came from the extension directory.
    pub(super) fn load_from_directory(&mut self, path: &Path) -> Result<(), String> {
        let index = self.load_extension(path)?;
        if let Some(id) = self.extensions.id(index) {
            self.extension_discovery.loaded.push(id.to_owned());
        }
        Ok(())
    }

    /// Whether the extension of this file is loaded from the directory.
    pub(super) fn is_loaded_from(&self, path: &Path) -> bool {
        let discovery = &self.extension_discovery;
        discovery
            .loaded
            .iter()
            .any(|id| discovery.path(id) == Some(path))
    }

    /// Put the extensions in the order of their file names, also when a file
    /// loaded a later one first. Of two that claim a file the first one wins,
    /// so the answer must not depend on the files of the session.
    pub(super) fn sort_installed_extensions(&mut self) {
        let discovery = &mut self.extension_discovery;
        let mut order = std::mem::take(&mut discovery.order);
        order.sort_by(|left, right| discovery.path(left).cmp(&discovery.path(right)));
        discovery.order = order;
        let discovery = &self.extension_discovery;
        self.extensions
            .sort_local_by(|left, right| discovery.path(left).cmp(&discovery.path(right)));
        self.extension_plugins
            .sort_by(|left, right| discovery.path(&left.id).cmp(&discovery.path(&right.id)));
        self.install_contributions();
    }

    /// Give the loaded extensions and the decisions about them to the next
    /// file of the session, before its startup options use them. Marks stay
    /// behind: they describe the previous document.
    pub(in crate::terminal) fn hand_over_extensions(&mut self, next: &mut Self) {
        next.extensions = std::mem::take(&mut self.extensions);
        next.extension_plugins = std::mem::take(&mut self.extension_plugins);
        next.extension_discovery = std::mem::take(&mut self.extension_discovery);
        next.extension_grants = std::mem::take(&mut self.extension_grants);
        next.extension_directory = self.extension_directory.take();
        next.extension_grants_path = self.extension_grants_path.take();
        next.extension_data_directory = self.extension_data_directory.take();
        next.install_contributions();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scan_keeps_claims_in_name_order_and_stops_at_its_limit() {
        let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
        let directory = tempfile::tempdir().unwrap();
        let mut sizes = Vec::new();
        for (file, plugin) in [("b.hxe", "riscv"), ("a.HXE", "mips"), ("c.hxe", "alpha")] {
            let from = plugins.join(plugin).join(plugin).with_extension("hxe");
            let size = std::fs::copy(from, directory.path().join(file)).unwrap();
            sizes.push(usize::try_from(size).unwrap());
        }
        std::fs::write(directory.path().join("0.hxe"), "damaged").unwrap();
        let ids = |limit| {
            read_packages(directory.path(), limit)
                .iter()
                .map(|package| package.manifest.id.clone())
                .collect::<Vec<_>>()
        };
        let damaged = "damaged".len();
        assert_eq!(ids(MAX_SCANNED_BYTES), ["mips", "riscv", "alpha"]);
        assert_eq!(ids(damaged + sizes[0] + sizes[1]), ["mips", "riscv"]);
        assert_eq!(ids(damaged + sizes[0] + sizes[1] - 1), ["mips"]);
        assert!(ids(0).is_empty());
    }
}
