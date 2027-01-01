//! Masks such as `*.dll` on the command line. Windows shells pass them to the
//! program as they are. The caller escapes the messages, which have names of files.

use std::borrow::Cow;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

use super::multi_search::{glob_matches, is_link};

/// The files of all masks of one command line.
const MAX_FILES: usize = 10_000;
/// Names read in folders for one mask.
const MAX_ENTRIES: usize = 1_000_000;
const MAX_DEPTH: usize = 64;

/// A file or a mask as the user wrote it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FileArgument {
    /// A name behind `--`, which is never a mask.
    Exact(PathBuf),
    /// A name or a mask. `subfolders` also looks for a mask in the folders below.
    Name { path: PathBuf, subfolders: bool },
}

impl FileArgument {
    /// Whether `argument` asks for subfolders. HIEW 8.63 has `/s`, which is a path on Unix.
    #[must_use]
    pub fn is_subfolder_switch(argument: &str) -> bool {
        argument == "--subfolders" || cfg!(windows) && argument.eq_ignore_ascii_case("/s")
    }
}

/// Replace each mask by the files that it matches, in the order of the arguments.
/// A file that two masks match counts once. `warn` gets the folders below the
/// one of the mask that cannot be read.
pub fn expand(
    arguments: Vec<FileArgument>,
    warn: &mut dyn FnMut(String),
) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::with_capacity(arguments.len());
    let mut matched = HashSet::new();
    for argument in arguments {
        let (path, subfolders) = match argument {
            FileArgument::Name { path, subfolders } if is_mask(&path) => (path, subfolders),
            FileArgument::Name { path, .. } | FileArgument::Exact(path) => {
                paths.push(path);
                continue;
            }
        };
        let shown = path.to_string_lossy();
        let mut walk = Walk {
            mask: Mask::new(path.file_name().unwrap_or_default()),
            subfolders,
            entries: 0,
            found: 0,
            shown: &shown,
            matched: &mut matched,
            paths: &mut paths,
            warn,
        };
        let folder = path.parent().unwrap_or(Path::new(""));
        walk.folder(folder, 0)?;
        if walk.found == 0 {
            return Err(format!("no file matches {shown}"));
        }
    }
    Ok(paths)
}

/// Only the last part of a path can have a mask, as in HIEW 8.63. A file with
/// exactly this name, which Unix allows, is no mask.
fn is_mask(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        name.as_encoded_bytes()
            .iter()
            .any(|byte| matches!(byte, b'*' | b'?'))
    }) && fs::symlink_metadata(path).is_err()
}

struct Mask {
    pattern: Vec<char>,
    dot_files: bool,
}

impl Mask {
    fn new(name: &OsStr) -> Self {
        let name = name.to_string_lossy();
        // Names without a dot match too, as for all programs of Windows.
        let name = if cfg!(windows) && name == "*.*" {
            "*".into()
        } else {
            name
        };
        Self {
            pattern: fold(&name).chars().collect(),
            dot_files: cfg!(windows) || name.starts_with('.'),
        }
    }

    fn matches(&self, name: &OsStr) -> bool {
        let name = name.to_string_lossy();
        (self.dot_files || !name.starts_with('.')) && glob_matches(&self.pattern, &fold(&name))
    }
}

/// Windows ignores the letter case of a name.
fn fold(name: &str) -> Cow<'_, str> {
    if cfg!(windows) {
        name.to_lowercase().into()
    } else {
        name.into()
    }
}

struct Walk<'a> {
    mask: Mask,
    subfolders: bool,
    entries: usize,
    found: usize,
    shown: &'a str,
    matched: &'a mut HashSet<PathBuf>,
    paths: &'a mut Vec<PathBuf>,
    warn: &'a mut dyn FnMut(String),
}

impl Walk<'_> {
    /// Take the files of `folder` in the order of their names, and then the
    /// files of its subfolders.
    fn folder(&mut self, folder: &Path, depth: usize) -> Result<(), String> {
        let here = if folder.as_os_str().is_empty() {
            Path::new(".")
        } else {
            folder
        };
        let unreadable = |error: std::io::Error| format!("cannot read {}: {error}", here.display());
        let entries = match fs::read_dir(here) {
            Ok(entries) => entries,
            Err(error) if depth == 0 => return Err(unreadable(error)),
            Err(error) => {
                (self.warn)(unreadable(error));
                return Ok(());
            }
        };
        let mut names: Vec<OsString> = Vec::new();
        for entry in entries {
            self.entries += 1;
            if self.entries > MAX_ENTRIES {
                return Err(format!(
                    "{} needs more than {MAX_ENTRIES} names; use a smaller folder",
                    self.shown
                ));
            }
            match entry {
                Ok(entry) => names.push(entry.file_name()),
                Err(error) => (self.warn)(unreadable(error)),
            }
        }
        names.sort_by_cached_key(|name| (name.to_string_lossy().to_lowercase(), name.clone()));
        let mut folders = Vec::new();
        for name in names {
            let path = folder.join(&name);
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            let link = is_link(&metadata);
            // A link to a file counts as the file. A link to a folder could
            // lead back to a folder above it.
            if metadata.is_dir() && !link {
                let hidden = !cfg!(windows) && name.as_encoded_bytes().first() == Some(&b'.');
                if self.subfolders && !hidden {
                    folders.push(path);
                }
            } else if self.mask.matches(&name)
                && (!link || fs::metadata(&path).is_ok_and(|target| target.is_file()))
            {
                self.found += 1;
                if self.matched.insert(path.clone()) {
                    if self.matched.len() > MAX_FILES {
                        return Err(format!(
                            "{} matches more than {MAX_FILES} files",
                            self.shown
                        ));
                    }
                    self.paths.push(path);
                }
            }
        }
        for path in folders {
            if depth == MAX_DEPTH {
                (self.warn)(format!(
                    "{} is more than {MAX_DEPTH} folders deep and was skipped",
                    path.display()
                ));
            } else {
                self.folder(&path, depth + 1)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::{FileArgument, expand};

    fn folder(names: &[&str]) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for name in names {
            let path = root.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, name).unwrap();
        }
        root
    }

    fn names(
        root: &Path,
        arguments: &[(&str, bool)],
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let arguments = arguments
            .iter()
            .map(|(name, subfolders)| FileArgument::Name {
                path: root.join(name),
                subfolders: *subfolders,
            })
            .collect();
        let mut warnings = Vec::new();
        let paths = expand(arguments, &mut |warning| warnings.push(warning))?;
        let names = paths
            .iter()
            .map(|path| {
                let name = path.strip_prefix(root).unwrap();
                name.to_str().unwrap().replace('\\', "/")
            })
            .collect();
        Ok((names, warnings))
    }

    #[test]
    fn masks_give_files_in_the_order_of_names_and_folders() {
        let root = folder(&[
            "b.bin",
            "A.bin",
            "c.txt",
            "noext",
            "sub/d.bin",
            "sub/deep/e.bin",
            "also/f.bin",
        ]);
        let root = root.path();
        let found = |arguments: &[(&str, bool)]| names(root, arguments).unwrap().0;
        assert_eq!(found(&[("*.bin", false)]), ["A.bin", "b.bin"]);
        assert_eq!(
            found(&[("*.bin", true)]),
            [
                "A.bin",
                "b.bin",
                "also/f.bin",
                "sub/d.bin",
                "sub/deep/e.bin"
            ]
        );
        assert_eq!(found(&[("sub/?.bin", false)]), ["sub/d.bin"]);
        // A name between two masks keeps its place, also when a mask has it.
        assert_eq!(
            found(&[
                ("c.txt", true),
                ("b*", false),
                ("b.bin", false),
                ("*.bin", false),
                ("missing.bin", true),
            ]),
            ["c.txt", "b.bin", "b.bin", "A.bin", "missing.bin"]
        );
        let all = found(&[("*.*", false)]);
        assert_eq!(all.contains(&"noext".to_owned()), cfg!(windows), "{all:?}");
        let upper = names(root, &[("*.BIN", false)]);
        assert_eq!(upper.is_ok(), cfg!(windows), "{upper:?}");
    }

    #[test]
    fn a_mask_without_a_file_or_folder_is_an_error_with_its_name() {
        let root = folder(&["a.bin", "sub/b.txt"]);
        let error = |name: &str, subfolders| {
            names(root.path(), &[("a.bin", false), (name, subfolders)]).unwrap_err()
        };
        assert!(error("*.txt", false).starts_with("no file matches "));
        assert!(error("*.txt", false).ends_with("*.txt"));
        // A folder is no file.
        assert!(error("su?", true).starts_with("no file matches "));
        assert!(error("none/*.bin", false).starts_with("cannot read "));
        // Only the last part is a mask.
        assert!(error("s*/b.txt?", false).starts_with("cannot read "));
    }

    #[test]
    fn a_name_behind_two_dashes_is_no_mask() {
        let path = PathBuf::from("*.bin");
        let exact = FileArgument::Exact(path.clone());
        assert_eq!(expand(vec![exact], &mut |_| {}), Ok(vec![path]));
    }

    #[cfg(unix)]
    #[test]
    fn unix_names_links_and_unreadable_folders_follow_their_rules() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::{PermissionsExt, symlink};

        let root = folder(&[
            "a*.bin",
            "ab.bin",
            ".hidden.bin",
            "sub/c.bin",
            "closed/d.bin",
        ]);
        let root = root.path();
        // A file with exactly this name opens, and other files do not.
        assert_eq!(names(root, &[("a*.bin", false)]).unwrap().0, ["a*.bin"]);
        // Names that begin with a dot need a mask that does too, as in a shell.
        assert_eq!(names(root, &[(".h*", false)]).unwrap().0, [".hidden.bin"]);

        symlink(root.join("sub/c.bin"), root.join("link.bin")).unwrap();
        symlink(root.join("none"), root.join("broken.bin")).unwrap();
        symlink(root, root.join("sub/loop.bin")).unwrap();
        fs::set_permissions(root.join("closed"), fs::Permissions::from_mode(0o000)).unwrap();
        let (found, warnings) = names(root, &[("*.bin", true)]).unwrap();
        fs::set_permissions(root.join("closed"), fs::Permissions::from_mode(0o700)).unwrap();
        if warnings.is_empty() {
            // The superuser reads every folder.
            assert!(found.contains(&"closed/d.bin".to_owned()));
        } else {
            assert!(warnings[0].starts_with("cannot read ") && warnings[0].contains("closed"));
            assert_eq!(found, ["a*.bin", "ab.bin", "link.bin", "sub/c.bin"]);
        }

        // macOS has no such names.
        let name = root.join(OsStr::from_bytes(b"odd\xff.dat"));
        if fs::write(&name, b"x").is_ok() {
            let mask = FileArgument::Name {
                path: root.join("odd?.dat"),
                subfolders: false,
            };
            assert_eq!(expand(vec![mask], &mut |_| {}), Ok(vec![name]));
        }
    }
}
