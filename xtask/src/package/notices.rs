use std::{
    collections::{BTreeSet, HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde::{Deserialize, Serialize};

use crate::Result;

use super::{Files, MAX_NOTICE_BYTES, read_file};

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    resolve: Resolve,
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

#[derive(Serialize)]
struct Record {
    package: String,
    version: String,
    license: String,
    locked_source: String,
    source_revision: Option<String>,
    notices: Vec<String>,
}

pub fn collect(root: &Path, target: &str) -> Result<Files> {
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
            "cannot resolve offline notice inventory: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let metadata: Metadata = serde_json::from_slice(&output.stdout)?;
    let application = metadata
        .packages
        .iter()
        .find(|package| package.source.is_none() && package.name == "hiewbie")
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
    let mut records = Vec::new();
    let mut files = Files::new();
    // These checked-in UCM tables are not Cargo registry packages. Retain their
    // exact source headers and license alongside the automatically collected
    // encoding_rs code and WHATWG data notices.
    for name in ["ICU-LICENSE.txt", "source-notices.txt", "manifest.json"] {
        files.insert(
            format!("notices/native-encodings/{name}"),
            read_file(&root.join("data/encodings").join(name), MAX_NOTICE_BYTES)?,
        );
    }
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
        if let Some(source) = &package.source {
            records.push(package_record(root, package, source, &mut files)?);
        }
    }
    records.sort_by(|a, b| (&a.package, &a.version).cmp(&(&b.package, &b.version)));
    files.insert(
        "notices/inventory.json".into(),
        serde_json::to_vec_pretty(&serde_json::json!({
            "schema_version": 1,
            "target": target,
            "lockfile": "Cargo.lock",
            "dependency_scope": "locked application graph, including build edges and excluding dev edges",
            "registry_packages": records,
            "native_encoding_data": "notices/native-encodings/manifest.json",
            "rust_standard_library": "notices/rust/COPYRIGHT-library.html",
        }))?,
    );

    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let sysroot = Command::new(rustc).args(["--print", "sysroot"]).output()?;
    if !sysroot.status.success() {
        return Err("cannot determine Rust standard-library notice location".into());
    }
    let rust_docs = Path::new(std::str::from_utf8(&sysroot.stdout)?.trim()).join("share/doc/rust");
    files.insert(
        "notices/rust/COPYRIGHT-library.html".into(),
        read_file(&rust_docs.join("COPYRIGHT-library.html"), MAX_NOTICE_BYTES)?,
    );
    Ok(files)
}

/// License files for packages whose crate archives omit them, copied from the
/// source revision each archive reports. See data/notices/README.md.
const UPSTREAM_NOTICES: &[(&str, &str, &str)] = &[
    (
        "iced-x86",
        "1.22.0",
        "web/notices/iced-x86-1.22.0-LICENSE.txt",
    ),
    ("wasmi", "2.0.4", "data/notices/wasmi-2.0.4/LICENSE-MIT"),
    ("wasmi", "2.0.4", "data/notices/wasmi-2.0.4/LICENSE-APACHE"),
    (
        "wasmi_core",
        "2.0.5",
        "data/notices/wasmi_core-2.0.5/LICENSE-MIT",
    ),
    (
        "wasmi_core",
        "2.0.5",
        "data/notices/wasmi_core-2.0.5/LICENSE-APACHE",
    ),
    (
        "wasmi_ir",
        "2.0.5",
        "data/notices/wasmi_ir-2.0.5/LICENSE-MIT",
    ),
    (
        "wasmi_ir",
        "2.0.5",
        "data/notices/wasmi_ir-2.0.5/LICENSE-APACHE",
    ),
    (
        "wasmi_collections",
        "2.0.5",
        "data/notices/wasmi_collections-2.0.5/LICENSE-MIT",
    ),
    (
        "wasmi_collections",
        "2.0.5",
        "data/notices/wasmi_collections-2.0.5/LICENSE-APACHE",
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
    let mut notice_files = BTreeSet::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if entry.file_type()?.is_file() && entry.file_name().to_str().is_some_and(is_notice) {
            notice_files.insert(entry.path());
        }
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
        source_revision: source_revision(directory)?,
        notices: Vec::new(),
    };
    let prefix = format!("notices/{}-{}", package.name, package.version);
    for path in notice_files {
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("invalid notice filename")?;
        add_notice(
            &mut record,
            files,
            format!("{prefix}/{filename}"),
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
    if record.notices.is_empty() {
        return Err(format!(
            "unresolved notices for {} {}",
            package.name, package.version
        )
        .into());
    }
    Ok(record)
}

fn is_notice(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["license", "copying", "notice", "copyright", "unlicense"]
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
