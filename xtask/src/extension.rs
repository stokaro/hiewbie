//! Deterministic single-file HXE packaging and non-executing inspection.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use hiewbie_core::extensions::{
    Artifact, Descriptor, MAX_ARTIFACT_BYTES, MAX_MANIFEST_BYTES, pack,
};

use crate::Result;

#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Pack {
        manifest: PathBuf,
        module: Option<PathBuf>,
        output: PathBuf,
    },
    Inspect {
        artifact: PathBuf,
        json: bool,
    },
}

pub fn parse(args: &[String]) -> std::result::Result<Request, String> {
    match args {
        [command, rest @ ..] if command == "pack" => {
            let options = crate::parse_options(rest)?;
            if options.keys().any(|key| !matches!(key.as_str(), "--manifest" | "--module" | "--output")) {
                return Err("extension pack accepts --manifest, optional --module, and --output".into());
            }
            let required = |key| options.get(key).map(PathBuf::from).ok_or_else(|| format!("missing {key}"));
            Ok(Request::Pack {
                manifest: required("--manifest")?,
                module: options.get("--module").map(PathBuf::from),
                output: required("--output")?,
            })
        }
        [command, artifact] if command == "inspect" => Ok(Request::Inspect {
            artifact: artifact.into(),
            json: false,
        }),
        [command, artifact, flag] if command == "inspect" && flag == "--json" => Ok(Request::Inspect {
            artifact: artifact.into(),
            json: true,
        }),
        _ => Err("use extension pack --manifest <source> [--module <wasm>] --output <hxe>, or extension inspect <hxe> [--json]".into()),
    }
}

fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(format!("{} exceeds the {limit}-byte limit", path.display()).into());
    }
    Ok(bytes)
}

fn require_hxe(path: &Path) -> Result<()> {
    if !path
        .extension()
        .is_some_and(|suffix| suffix.eq_ignore_ascii_case("hxe"))
    {
        return Err("extension artifacts use the .hxe suffix".into());
    }
    Ok(())
}

pub fn run(request: Request) -> Result<()> {
    match request {
        Request::Pack {
            manifest,
            module,
            output,
        } => {
            require_hxe(&output)?;
            if output == manifest || module.as_ref() == Some(&output) {
                return Err("extension output must differ from its source inputs".into());
            }
            let source = read_bounded(&manifest, MAX_MANIFEST_BYTES)?;
            let metadata = std::str::from_utf8(&source)?;
            let module = module
                .as_deref()
                .map(|path| read_bounded(path, MAX_ARTIFACT_BYTES))
                .transpose()?;
            let bytes = pack(metadata, module.as_deref())?;
            fs::write(&output, &bytes)?;
            println!("{} ({} bytes)", output.display(), bytes.len());
        }
        Request::Inspect { artifact, json } => {
            require_hxe(&artifact)?;
            let bytes = read_bounded(&artifact, MAX_ARTIFACT_BYTES)?;
            let package = Artifact::parse(&bytes)?;
            let kind = match package.descriptor {
                Descriptor::Analysis(_) => "plugin",
                Descriptor::Operation(_) => "operation",
                Descriptor::Keys(_) => "key-map",
            };
            let digest: String = package
                .sha256()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            if json {
                let mut declarations: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
                for line in package.manifest().lines().skip(1) {
                    if let Some((key, value)) = line.split_once('=') {
                        declarations.entry(key).or_default().push(value);
                    }
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "schema": 4,
                        "kind": kind,
                        "id": package.descriptor.id(),
                        "name": package.descriptor.name(),
                        "artifact_sha256": digest,
                        "bytes": bytes.len(),
                        "manifest": package.manifest(),
                        "declarations": declarations,
                    }))?
                );
            } else {
                println!(
                    "{} ({kind}, {})\nSHA-256: {digest}\n\n{}",
                    package.descriptor.name(),
                    package.descriptor.id(),
                    package.manifest()
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_emits_a_single_renameable_artifact_without_a_companion() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("map.manifest");
        let output = directory.path().join("different-name.hxe");
        fs::write(
            &source,
            "hiewbie-extension 4\nkind=key-map\nid=keys\nname=Keys\nmap=a б\n",
        )
        .unwrap();
        run(Request::Pack {
            manifest: source.clone(),
            module: None,
            output: output.clone(),
        })
        .unwrap();
        let first = fs::read(&output).unwrap();
        run(Request::Pack {
            manifest: source,
            module: None,
            output: output.clone(),
        })
        .unwrap();
        assert_eq!(first, fs::read(&output).unwrap());
        let artifact = Artifact::parse(&first).unwrap();
        assert_eq!(artifact.descriptor.id(), "keys");
        assert!(matches!(artifact.descriptor, Descriptor::Keys(_)));
        run(Request::Inspect {
            artifact: output,
            json: true,
        })
        .unwrap();
    }

    #[test]
    fn extension_commands_do_not_accept_legacy_pair_options() {
        let args = [
            "pack",
            "--manifest",
            "source.manifest",
            "--module",
            "code.wasm",
            "--output",
            "ready.hxe",
        ]
        .map(str::to_owned);
        assert!(matches!(
            parse(&args),
            Ok(Request::Pack {
                module: Some(_),
                ..
            })
        ));
        assert!(parse(&["pack", "--manifest", "source.manifest"].map(str::to_owned)).is_err());
        assert!(parse(&["inspect", "a.hxe", "--module", "a.wasm"].map(str::to_owned)).is_err());
        assert!(require_hxe(Path::new("plugin.wasm")).is_err());
        assert!(require_hxe(Path::new("PLUGIN.HXE")).is_ok());
    }
}
