use std::{
    collections::{BTreeSet, HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde::{Deserialize, Serialize};

use crate::{Result, manifest::Helper};

use super::{Files, MAX_NOTICE_BYTES, read_file};

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    resolve: Resolve,
    workspace_members: Vec<String>,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    source: Option<String>,
    license: Option<String>,
    license_file: Option<PathBuf>,
    manifest_path: PathBuf,
}

#[derive(Deserialize)]
struct Resolve {
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    deps: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    pkg: String,
    dep_kinds: Vec<Kind>,
}

#[derive(Deserialize)]
struct Kind {
    kind: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Record {
    package: String,
    version: String,
    license: String,
    locked_source: String,
    source_revision: Option<String>,
    notices: Vec<String>,
}

/// The fixed notice files every package carries besides per-package records.
const ENCODING_NOTICES: [&str; 3] = ["ICU-LICENSE.txt", "source-notices.txt", "manifest.json"];
const RUST_NOTICE: &str = "notices/rust/COPYRIGHT-library.html";
/// One page with the licenses of everything in the standard library. It has 2.5 MiB in
/// Rust 1.101 and grows with the library.
const MAX_RUST_NOTICE_BYTES: u64 = 8 * 1024 * 1024;
const INVENTORY: &str = "notices/inventory.json";

#[derive(Deserialize)]
struct Inventory {
    target: String,
    registry_packages: Vec<Record>,
    native_encoding_data: String,
    rust_standard_library: String,
}

/// Collect notices for the editor's graph and the graphs of the helpers that
/// ship next to it.
pub fn collect(root: &Path, target: &str, helpers: &[Helper]) -> Result<Files> {
    collect_graphs(root, target, "hiewbie", helpers)
}

/// Collect notices for `application`'s locked, target-filtered dependency graph.
pub fn collect_for(root: &Path, target: &str, application: &str) -> Result<Files> {
    collect_graphs(root, target, application, &[])
}

fn collect_graphs(
    root: &Path,
    target: &str,
    application: &str,
    helpers: &[Helper],
) -> Result<Files> {
    let mut files = Files::new();
    // These checked-in UCM tables are not Cargo registry packages. Retain their
    // exact source headers and license alongside the automatically collected
    // encoding_rs code and WHATWG data notices.
    for name in ENCODING_NOTICES {
        files.insert(
            format!("notices/native-encodings/{name}"),
            read_file(&root.join("data/encodings").join(name), MAX_NOTICE_BYTES)?,
        );
    }
    let mut records = Vec::new();
    let application = dependency_records(root, target, application, &mut files, &mut records)?;
    for helper in helpers {
        // A package both programs use is recorded once.
        dependency_records(
            root,
            &helper.target,
            &helper.package,
            &mut files,
            &mut records,
        )?;
    }
    records.sort_by(|a, b| (&a.package, &a.version).cmp(&(&b.package, &b.version)));
    let mut inventory = serde_json::json!({
        "schema_version": 1,
        "target": target,
        "lockfile": "Cargo.lock",
        "application": application,
        "dependency_scope": "locked application graph, including build edges and excluding dev edges",
        "registry_packages": records,
        "native_encoding_data": "notices/native-encodings/manifest.json",
        "rust_standard_library": RUST_NOTICE,
    });
    if !helpers.is_empty() {
        inventory["helpers"] = helpers
            .iter()
            .map(|helper| {
                serde_json::json!({
                    "file": helper.file,
                    "application": helper.package,
                    "target": helper.target,
                })
            })
            .collect();
    }
    files.insert(INVENTORY.into(), serde_json::to_vec_pretty(&inventory)?);

    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let sysroot = Command::new(rustc).args(["--print", "sysroot"]).output()?;
    if !sysroot.status.success() {
        return Err("cannot determine Rust standard-library notice location".into());
    }
    let rust_docs = Path::new(std::str::from_utf8(&sysroot.stdout)?.trim()).join("share/doc/rust");
    files.insert(
        RUST_NOTICE.into(),
        read_file(
            &rust_docs.join("COPYRIGHT-library.html"),
            MAX_RUST_NOTICE_BYTES,
        )?,
    );
    Ok(files)
}

/// Add the packages of the application's locked, target-filtered graph that
/// `records` lacks, with their notice files, and return the application's name.
fn dependency_records(
    root: &Path,
    target: &str,
    application: &str,
    files: &mut Files,
    records: &mut Vec<Record>,
) -> Result<String> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .current_dir(root)
        .args([
            "metadata",
            "--locked",
            "--offline",
            "--format-version=1",
            "--filter-platform",
            target,
        ])
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "cannot resolve offline notice inventory (run `cargo fetch --locked` first): {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let metadata: Metadata = serde_json::from_slice(&output.stdout)?;
    let members: HashSet<_> = metadata
        .workspace_members
        .iter()
        .map(String::as_str)
        .collect();
    let application = metadata
        .packages
        .iter()
        .find(|package| {
            package.source.is_none()
                && package.name == application
                && members.contains(package.id.as_str())
        })
        .ok_or("missing application in locked inventory")?;
    let packages: HashMap<_, _> = metadata
        .packages
        .iter()
        .map(|package| (package.id.as_str(), package))
        .collect();
    let nodes: HashMap<_, _> = metadata
        .resolve
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let mut visited = HashSet::new();
    let mut pending = vec![application.id.as_str()];
    while let Some(id) = pending.pop() {
        if !visited.insert(id) {
            continue;
        }
        let package = packages
            .get(id)
            .ok_or("unresolved package in notice graph")?;
        let node = nodes
            .get(id)
            .ok_or("unresolved dependency node in notice graph")?;
        pending.extend(
            node.deps
                .iter()
                .filter(|dep| {
                    dep.dep_kinds
                        .iter()
                        .any(|kind| kind.kind.as_deref() != Some("dev"))
                })
                .map(|dep| dep.pkg.as_str()),
        );
        if records
            .iter()
            .any(|record| record.package == package.name && record.version == package.version)
        {
            continue;
        }
        if let Some(source) = &package.source {
            records.push(package_record(root, package, source, files)?);
        } else if !members.contains(id) {
            // A path package outside the workspace is vendored upstream code.
            records.push(vendored_record(root, package, files)?);
        }
    }
    Ok(application.name.clone())
}

/// License files for packages whose crate archives omit them, copied from the
/// source revision each archive reports. See data/notices/README.md.
const UPSTREAM_NOTICES: &[(&str, &str, &str)] = &[
    (
        "iced-x86",
        "1.22.0",
        "web/notices/iced-x86-1.22.0-LICENSE.txt",
    ),
    ("wasmi", "2.0.6", "data/notices/wasmi-2.0.6/LICENSE-MIT"),
    ("wasmi", "2.0.6", "data/notices/wasmi-2.0.6/LICENSE-APACHE"),
    (
        "wasmi_core",
        "2.0.6",
        "data/notices/wasmi_core-2.0.6/LICENSE-MIT",
    ),
    (
        "wasmi_core",
        "2.0.6",
        "data/notices/wasmi_core-2.0.6/LICENSE-APACHE",
    ),
    (
        "wasmi_ir",
        "2.0.6",
        "data/notices/wasmi_ir-2.0.6/LICENSE-MIT",
    ),
    (
        "wasmi_ir",
        "2.0.6",
        "data/notices/wasmi_ir-2.0.6/LICENSE-APACHE",
    ),
    (
        "wasmi_collections",
        "2.0.6",
        "data/notices/wasmi_collections-2.0.6/LICENSE-MIT",
    ),
    (
        "wasmi_collections",
        "2.0.6",
        "data/notices/wasmi_collections-2.0.6/LICENSE-APACHE",
    ),
    (
        "wasmparser",
        "0.228.0",
        "data/notices/wasmparser-0.228.0/LICENSE-MIT",
    ),
    (
        "wasmparser",
        "0.228.0",
        "data/notices/wasmparser-0.228.0/LICENSE-APACHE",
    ),
    (
        "wasmparser",
        "0.228.0",
        "data/notices/wasmparser-0.228.0/LICENSE-Apache-2.0_WITH_LLVM-exception",
    ),
    (
        "typed-path",
        "0.9.3",
        "data/notices/wasmi-2.0.6/LICENSE-APACHE",
    ),
    (
        "alloc-stdlib",
        "0.3.0",
        "data/notices/alloc-stdlib-0.3.0/LICENSE",
    ),
    (
        "blake2s_simd",
        "1.0.5",
        "data/notices/blake2s_simd-1.0.5/LICENSE",
    ),
    ("objc2", "0.6.5", "data/notices/objc2-0.6.5/LICENSE.md"),
    ("objc2", "0.6.5", "data/notices/objc2-0.6.5/LICENSE-MIT.txt"),
    (
        "objc2-core-foundation",
        "0.3.2",
        "data/notices/objc2-core-foundation-0.3.2/LICENSE.md",
    ),
    (
        "objc2-core-foundation",
        "0.3.2",
        "data/notices/objc2-core-foundation-0.3.2/LICENSE-MIT.txt",
    ),
    (
        "objc2-encode",
        "4.1.0",
        "data/notices/objc2-encode-4.1.0/LICENSE.md",
    ),
    (
        "objc2-encode",
        "4.1.0",
        "data/notices/objc2-encode-4.1.0/LICENSE-MIT.txt",
    ),
    (
        "objc2-foundation",
        "0.3.2",
        "data/notices/objc2-foundation-0.3.2/LICENSE.md",
    ),
    (
        "objc2-foundation",
        "0.3.2",
        "data/notices/objc2-foundation-0.3.2/LICENSE-MIT.txt",
    ),
];

fn package_record(
    root: &Path,
    package: &Package,
    source: &str,
    files: &mut Files,
) -> Result<Record> {
    let directory = package
        .manifest_path
        .parent()
        .ok_or("package has no root directory")?;
    let license = package
        .license
        .as_deref()
        .ok_or("registry package has no declared license")?;
    let mut notice_files = notice_files(directory)?;
    // A Git workspace may declare one license for every member while keeping
    // the license and fork notice only at the repository root. Cargo metadata
    // still reports the inherited expression for each member. Retain those
    // root files for each packaged member instead of inventing a per-crate
    // notice or silently omitting the workspace terms.
    if source.starts_with("git+") {
        let checkout = git_checkout_root(directory)?.ok_or_else(|| {
            format!(
                "git package {} has no identifiable checkout root",
                package.name
            )
        })?;
        notice_files.extend(self::notice_files(checkout)?);
    }
    if let Some(path) = &package.license_file {
        notice_files.insert(directory.join(path));
    }
    for (name, version, path) in UPSTREAM_NOTICES {
        if (package.name.as_str(), package.version.as_str()) == (*name, *version) {
            notice_files.insert(root.join(path));
        }
    }
    let mut record = Record {
        package: package.name.clone(),
        version: package.version.clone(),
        license: license.into(),
        locked_source: source.into(),
        source_revision: if source.starts_with("git+") {
            Some(git_source_revision(source)?)
        } else {
            source_revision(directory)?
        },
        notices: Vec::new(),
    };
    let prefix = format!("notices/{}-{}", package.name, package.version);
    for path in notice_files {
        add_notice(
            &mut record,
            files,
            format!("{prefix}/{}", notice_name(&path)?),
            read_file(&path, MAX_NOTICE_BYTES)?,
        )?;
    }
    if record.notices.is_empty()
        && (package.name.as_str(), package.version.as_str(), license)
            == ("yaxpeax-arm", "0.5.0", "0BSD")
        && record.source_revision.as_deref() == Some("a2723ae2043777472dd373feef4b9c40d52569bb")
    {
        add_notice(
            &mut record, files, format!("{prefix}/DECLARED-LICENSE.txt"),
            b"yaxpeax-arm 0.5.0 declares 0BSD at source revision a2723ae2043777472dd373feef4b9c40d52569bb.\nNo standalone license was present in its crate archive or inspected upstream revision.\nhttps://github.com/iximeow/yaxpeax-arm/blob/a2723ae2043777472dd373feef4b9c40d52569bb/Cargo.toml\n".to_vec(),
        )?;
    }
    if (package.name.as_str(), package.version.as_str(), license)
        == ("typed-path", "0.9.3", "MIT OR Apache-2.0")
        && record.source_revision.as_deref() == Some("08cae85913d37b862b1d0e1aa2fa9e3857e9312e")
    {
        add_notice(
            &mut record,
            files,
            format!("{prefix}/DECLARED-LICENSE.txt"),
            b"typed-path 0.9.3 declares MIT OR Apache-2.0 at source revision 08cae85913d37b862b1d0e1aa2fa9e3857e9312e.\nThat revision and its crate archive contain no standalone license file. This distribution selects the Apache-2.0 option and retains its standard text as LICENSE-APACHE.\nhttps://github.com/chipsenkbeil/typed-path/blob/08cae85913d37b862b1d0e1aa2fa9e3857e9312e/Cargo.toml\n".to_vec(),
        )?;
    }
    if record.notices.is_empty() {
        return Err(format!(
            "unresolved notices for {} {}",
            package.name, package.version
        )
        .into());
    }
    Ok(record)
}

fn git_checkout_root(directory: &Path) -> Result<Option<&Path>> {
    for ancestor in directory.ancestors() {
        if ancestor.join(".git").try_exists()? {
            return Ok(Some(ancestor));
        }
    }
    Ok(None)
}

fn git_source_revision(source: &str) -> Result<String> {
    let revision = source
        .rsplit_once('#')
        .map(|(_, revision)| revision)
        .ok_or("git package source has no locked revision")?;
    if !crate::inspection::hex_identifier(revision, 40) {
        return Err("git package source has an invalid locked revision".into());
    }
    Ok(revision.to_owned())
}

fn vendored_record(root: &Path, package: &Package, files: &mut Files) -> Result<Record> {
    let directory = package
        .manifest_path
        .parent()
        .ok_or("vendored package has no root directory")?;
    let relative = directory
        .canonicalize()?
        .strip_prefix(root.canonicalize()?)
        .map_err(|_| format!("path package {} is outside the workspace", package.name))?
        .to_str()
        .ok_or("vendored package path is not UTF-8")?
        .replace('\\', "/");
    let license = package
        .license
        .as_deref()
        .ok_or_else(|| format!("vendored package {} has no declared license", package.name))?;
    let upstream = directory.join("UPSTREAM.md");
    let statement = read_file(&upstream, MAX_NOTICE_BYTES)
        .map_err(|_| format!("vendored package {} needs UPSTREAM.md", package.name))?;
    let revision = upstream_revision(std::str::from_utf8(&statement)?).ok_or_else(|| {
        format!(
            "{} must name one 40-digit upstream revision",
            upstream.display()
        )
    })?;
    let mut record = Record {
        package: package.name.clone(),
        version: package.version.clone(),
        license: license.into(),
        locked_source: format!("path+{relative}"),
        source_revision: Some(revision),
        notices: Vec::new(),
    };
    let prefix = format!("notices/{}-{}", package.name, package.version);
    let notice_files = notice_files(directory)?;
    if notice_files.is_empty() {
        return Err(format!("unresolved notices for vendored {}", package.name).into());
    }
    for path in notice_files {
        add_notice(
            &mut record,
            files,
            format!("{prefix}/{}", notice_name(&path)?),
            read_file(&path, MAX_NOTICE_BYTES)?,
        )?;
    }
    // The statement records the exact upstream revision and every local change.
    add_notice(
        &mut record,
        files,
        format!("{prefix}/UPSTREAM.md"),
        statement,
    )?;
    Ok(record)
}

/// The single upstream commit a vendoring statement links to.
fn upstream_revision(statement: &str) -> Option<String> {
    let mut found = BTreeSet::new();
    for marker in ["/tree/", "/commit/", "/blob/"] {
        for (index, _) in statement.match_indices(marker) {
            let start = index + marker.len();
            let Some(candidate) = statement.get(start..start + 40) else {
                continue;
            };
            if crate::inspection::hex_identifier(candidate, 40) {
                found.insert(candidate.to_owned());
            }
        }
    }
    let mut revisions = found.into_iter();
    match (revisions.next(), revisions.next()) {
        (Some(revision), None) => Some(revision),
        _ => None,
    }
}

/// Check that a package's notice files are complete and consistent with its inventory.
pub fn verify(files: &Files) -> Result<()> {
    let inventory: Inventory = serde_json::from_slice(
        files
            .get(INVENTORY)
            .ok_or("package lacks its notice inventory")?,
    )?;
    let present = |name: &str| files.get(name).is_some_and(|bytes| !bytes.is_empty());
    let mut listed = BTreeSet::from([INVENTORY.to_owned()]);
    let encoding = ENCODING_NOTICES.map(|name| format!("notices/native-encodings/{name}"));
    for name in encoding.iter().chain([
        &inventory.native_encoding_data,
        &inventory.rust_standard_library,
    ]) {
        if !present(name) {
            return Err(format!("package lacks required notice {name}").into());
        }
        listed.insert(name.clone());
    }
    for record in &inventory.registry_packages {
        let id = format!("{} {}", record.package, record.version);
        if record.notices.is_empty() {
            return Err(format!("{id} has no retained notice").into());
        }
        if record.locked_source.starts_with("path+") && record.source_revision.is_none() {
            return Err(format!("vendored {id} has no upstream revision").into());
        }
        for name in &record.notices {
            if !present(name) || !listed.insert(name.clone()) {
                return Err(format!("{id} notice {name} is missing, empty or shared").into());
            }
        }
    }
    if let Some(extra) = files
        .keys()
        .find(|name| name.starts_with("notices/") && !listed.contains(*name))
    {
        return Err(format!(
            "{extra} is not listed in the {} notice inventory",
            inventory.target
        )
        .into());
    }
    Ok(())
}

/// The notice files of a package: those in its root, and every file of a
/// `licenses` folder, where a package keeps the terms of code it adapted.
fn notice_files(directory: &Path) -> Result<BTreeSet<PathBuf>> {
    let mut found = BTreeSet::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let name = entry.file_name();
        if kind.is_file() && name.to_str().is_some_and(is_notice) {
            found.insert(entry.path());
        } else if kind.is_dir() && name.to_str().is_some_and(is_license_folder) {
            for entry in fs::read_dir(entry.path())? {
                let entry = entry?;
                if entry.file_type()?.is_file() {
                    found.insert(entry.path());
                }
            }
        }
    }
    Ok(found)
}

/// The name of a notice file in the package: its own, after `licenses/` for a
/// file of such a folder.
fn notice_name(path: &Path) -> Result<String> {
    let name = |path: &Path| path.file_name()?.to_str().map(str::to_owned);
    let file = name(path).ok_or("invalid notice filename")?;
    Ok(match path.parent().and_then(name) {
        Some(folder) if is_license_folder(&folder) => format!("licenses/{file}"),
        _ => file,
    })
}

fn is_license_folder(name: &str) -> bool {
    name.eq_ignore_ascii_case("licenses")
}

fn is_notice(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "license",
        "copying",
        "notice",
        "copyright",
        "unlicense",
        "third_party",
        "third-party",
        "thirdparty",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
}

fn add_notice(record: &mut Record, files: &mut Files, name: String, bytes: Vec<u8>) -> Result<()> {
    if bytes.is_empty() || files.insert(name.clone(), bytes).is_some() {
        return Err(format!("empty or duplicate notice {name}").into());
    }
    record.notices.push(name);
    Ok(())
}

fn source_revision(path: &Path) -> Result<Option<String>> {
    #[derive(Deserialize)]
    struct Source {
        git: Option<Git>,
    }
    #[derive(Deserialize)]
    struct Git {
        sha1: String,
    }

    let path = path.join(".cargo_vcs_info.json");
    if !path.try_exists()? {
        return Ok(None);
    }
    let source: Source = serde_json::from_slice(&read_file(&path, MAX_NOTICE_BYTES)?)?;
    let sha = source.git.map(|git| git.sha1);
    if sha
        .as_deref()
        .is_some_and(|id| !crate::inspection::hex_identifier(id, 40))
    {
        return Err("invalid registry source revision".into());
    }
    Ok(sha)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REVISION: &str = "36d95b26a26e64b0f8c12edfe11f410a6d56a812";

    #[test]
    fn a_vendoring_statement_names_exactly_one_revision() {
        let link = format!(
            "[revision](https://github.com/o/r/tree/{REVISION}) and [file](https://github.com/o/r/blob/{REVISION}/LICENSE)"
        );
        assert_eq!(upstream_revision(&link).as_deref(), Some(REVISION));
        assert_eq!(upstream_revision("no revision /tree/abc"), None);
        let other = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(upstream_revision(&format!("{link} /commit/{other}")), None);
    }

    #[test]
    fn a_package_retains_its_third_party_notices_and_license_folder() {
        let temporary = tempfile::tempdir().unwrap();
        let package = temporary.path().join("package");
        fs::create_dir_all(package.join("licenses/nested")).unwrap();
        fs::create_dir(package.join("src")).unwrap();
        for name in [
            "COPYING",
            "THIRD_PARTY_NOTICES.md",
            "README.md",
            "licenses/adapted-ISC.txt",
            "licenses/nested/deeper.txt",
            "src/license.rs",
        ] {
            fs::write(package.join(name), name).unwrap();
        }
        let names = notice_files(&package)
            .unwrap()
            .iter()
            .map(|path| notice_name(path).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            [
                "COPYING",
                "THIRD_PARTY_NOTICES.md",
                "licenses/adapted-ISC.txt"
            ]
        );
    }

    #[test]
    fn a_git_workspace_member_retains_root_license_and_fork_notice() {
        let temporary = tempfile::tempdir().unwrap();
        let checkout = temporary.path();
        fs::create_dir(checkout.join(".git")).unwrap();
        fs::create_dir(checkout.join("member")).unwrap();
        fs::write(checkout.join("LICENSE"), b"license").unwrap();
        fs::write(checkout.join("NOTICE-FORK.md"), b"changed").unwrap();
        let manifest = checkout.join("member/Cargo.toml");
        fs::write(&manifest, b"[package]\n").unwrap();
        let package = Package {
            id: "member 0.1.0".into(),
            name: "member".into(),
            version: "0.1.0".into(),
            source: None,
            license: Some("Apache-2.0".into()),
            license_file: None,
            manifest_path: manifest,
        };
        let source = format!("git+https://example.invalid/repo#{}", REVISION);
        let mut files = Files::new();
        let record = package_record(checkout, &package, &source, &mut files).unwrap();
        assert_eq!(record.source_revision.as_deref(), Some(REVISION));
        assert_eq!(
            record.notices,
            [
                "notices/member-0.1.0/LICENSE",
                "notices/member-0.1.0/NOTICE-FORK.md"
            ]
        );
    }

    fn notice_set() -> Files {
        let record = serde_json::json!({
            "package": "dep", "version": "1.0.0", "license": "MIT",
            "locked_source": "path+vendor/dep", "source_revision": REVISION,
            "notices": ["notices/dep-1.0.0/LICENSE", "notices/dep-1.0.0/UPSTREAM.md"],
        });
        let inventory = serde_json::json!({
            "target": "x86_64-unknown-linux-gnu", "registry_packages": [record],
            "native_encoding_data": "notices/native-encodings/manifest.json",
            "rust_standard_library": RUST_NOTICE,
        });
        let mut files = Files::new();
        files.insert(INVENTORY.into(), serde_json::to_vec(&inventory).unwrap());
        for name in ENCODING_NOTICES {
            files.insert(
                format!("notices/native-encodings/{name}"),
                b"notice".to_vec(),
            );
        }
        for name in [
            RUST_NOTICE,
            "notices/dep-1.0.0/LICENSE",
            "notices/dep-1.0.0/UPSTREAM.md",
        ] {
            files.insert(name.into(), b"notice".to_vec());
        }
        files
    }

    #[test]
    fn notice_sets_must_match_their_inventory() {
        assert!(verify(&notice_set()).is_ok());
        let mut missing = notice_set();
        missing.remove("notices/dep-1.0.0/LICENSE");
        assert!(verify(&missing).is_err());
        let mut empty = notice_set();
        empty.insert(RUST_NOTICE.into(), Vec::new());
        assert!(verify(&empty).is_err());
        let mut unlisted = notice_set();
        unlisted.insert("notices/other/LICENSE".into(), b"x".to_vec());
        assert!(verify(&unlisted).is_err());
        let mut unpinned = notice_set();
        let mut inventory: serde_json::Value =
            serde_json::from_slice(&unpinned[INVENTORY]).unwrap();
        inventory["registry_packages"][0]["source_revision"] = serde_json::Value::Null;
        unpinned.insert(INVENTORY.into(), serde_json::to_vec(&inventory).unwrap());
        assert!(verify(&unpinned).is_err());
    }
}
