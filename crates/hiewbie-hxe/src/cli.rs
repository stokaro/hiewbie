use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::{error::Error, fmt};

/// A parsed request shared by the standalone binary and repository tooling.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Help(Option<String>),
    Version,
    Pack {
        manifest: PathBuf,
        module: Option<PathBuf>,
        output: PathBuf,
        force: bool,
        check: bool,
    },
    Unpack {
        artifact: PathBuf,
        output_dir: PathBuf,
        force: bool,
    },
    Validate {
        artifacts: Vec<PathBuf>,
        json: bool,
        probe_abi: bool,
    },
    Info {
        artifact: PathBuf,
        json: bool,
        manifest: bool,
    },
    Checksum {
        artifact: PathBuf,
        expect: Option<String>,
        json: bool,
    },
}

/// Incorrect command syntax. The standalone executable reports exit code 2.
#[derive(Debug)]
pub struct UsageError(String);

impl fmt::Display for UsageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for UsageError {}

fn usage(message: impl Into<String>) -> UsageError {
    UsageError(message.into())
}

struct Arguments {
    values: BTreeMap<String, OsString>,
    flags: BTreeSet<String>,
    paths: Vec<PathBuf>,
}

impl Arguments {
    fn parse(args: &[OsString], values: &[&str], flags: &[&str]) -> Result<Self, UsageError> {
        let mut parsed = Self {
            values: BTreeMap::new(),
            flags: BTreeSet::new(),
            paths: Vec::new(),
        };
        let mut options = true;
        let mut index = 0;
        while let Some(argument) = args.get(index) {
            index += 1;
            if options && argument == "--" {
                options = false;
                continue;
            }
            if !options || !argument.as_encoded_bytes().starts_with(b"-") {
                parsed.paths.push(argument.into());
                continue;
            }
            let name = argument
                .to_str()
                .ok_or_else(|| usage("option names must be UTF-8; use -- before a filename"))?;
            if name == "--help" || name == "-h" {
                if !parsed.flags.insert("--help".into()) {
                    return Err(usage("duplicate option --help"));
                }
            } else if flags.contains(&name) {
                if !parsed.flags.insert(name.to_owned()) {
                    return Err(usage(format!("duplicate option {name}")));
                }
            } else if values.contains(&name) {
                if parsed.values.contains_key(name) {
                    return Err(usage(format!("duplicate option {name}")));
                }
                let value = args
                    .get(index)
                    .filter(|value| !value.is_empty() && *value != "--")
                    .ok_or_else(|| usage(format!("missing value for {name}")))?;
                if value.as_encoded_bytes().starts_with(b"--") {
                    return Err(usage(format!(
                        "missing value for {name}; prefix an option-like path with ./"
                    )));
                }
                parsed.values.insert(name.to_owned(), value.clone());
                index += 1;
            } else {
                return Err(usage(format!("unknown option {name}; use --help")));
            }
        }
        Ok(parsed)
    }

    fn required_path(&self, option: &str) -> Result<PathBuf, UsageError> {
        self.values
            .get(option)
            .map(PathBuf::from)
            .ok_or_else(|| usage(format!("missing {option}")))
    }

    fn one_path(&self, command: &str) -> Result<PathBuf, UsageError> {
        match self.paths.as_slice() {
            [path] => Ok(path.clone()),
            _ => Err(usage(format!("{command} requires exactly one input file"))),
        }
    }

    fn flag(&self, option: &str) -> bool {
        self.flags.contains(option)
    }

    fn exclusive(&self, first: &str, second: &str) -> Result<(), UsageError> {
        if self.flag(first) && self.flag(second) {
            Err(usage(format!(
                "{first} and {second} are mutually exclusive"
            )))
        } else {
            Ok(())
        }
    }
}

/// Parse command arguments without converting filesystem paths to UTF-8.
pub fn parse(args: &[OsString]) -> Result<Request, UsageError> {
    let (command, rest) = args
        .split_first()
        .ok_or_else(|| usage("missing command; use hxe --help"))?;
    if matches!(command.to_str(), Some("--version" | "-V")) && rest.is_empty() {
        return Ok(Request::Version);
    }
    if matches!(command.to_str(), Some("--help" | "-h")) && rest.is_empty() {
        return Ok(Request::Help(None));
    }
    if command == "help" {
        return match rest {
            [] => Ok(Request::Help(None)),
            [name] if known_command(name) => {
                Ok(Request::Help(Some(name.to_string_lossy().into_owned())))
            }
            _ => Err(usage("use hxe help [pack|unpack|validate|info|checksum]")),
        };
    }
    let name = command
        .to_str()
        .filter(|_| known_command(command))
        .ok_or_else(|| {
            usage(format!(
                "unknown command {}; use hxe --help",
                command.display()
            ))
        })?;
    let (values, flags): (&[&str], &[&str]) = match name {
        "pack" => (
            &["--manifest", "--module", "--output"],
            &["--force", "--check"],
        ),
        "unpack" => (&["--output-dir"], &["--force"]),
        "validate" => (&[], &["--json", "--probe-abi"]),
        "info" | "inspect" => (&[], &["--json", "--manifest"]),
        "checksum" => (&["--expect"], &["--json"]),
        _ => unreachable!("known_command limits the command set"),
    };
    let parsed = Arguments::parse(rest, values, flags)?;
    if parsed.flag("--help") {
        return Ok(Request::Help(Some(name.to_owned())));
    }
    match name {
        "pack" => {
            if !parsed.paths.is_empty() {
                return Err(usage(
                    "pack takes --manifest, optional --module, and --output",
                ));
            }
            parsed.exclusive("--force", "--check")?;
            Ok(Request::Pack {
                manifest: parsed.required_path("--manifest")?,
                module: parsed.values.get("--module").map(PathBuf::from),
                output: parsed.required_path("--output")?,
                force: parsed.flag("--force"),
                check: parsed.flag("--check"),
            })
        }
        "unpack" => Ok(Request::Unpack {
            artifact: parsed.one_path(name)?,
            output_dir: parsed.required_path("--output-dir")?,
            force: parsed.flag("--force"),
        }),
        "validate" => {
            if parsed.paths.is_empty() {
                return Err(usage("validate requires at least one input file"));
            }
            Ok(Request::Validate {
                json: parsed.flag("--json"),
                probe_abi: parsed.flag("--probe-abi"),
                artifacts: parsed.paths,
            })
        }
        "info" | "inspect" => {
            parsed.exclusive("--json", "--manifest")?;
            Ok(Request::Info {
                artifact: parsed.one_path(name)?,
                json: parsed.flag("--json"),
                manifest: parsed.flag("--manifest"),
            })
        }
        "checksum" => {
            let expect = parsed
                .values
                .get("--expect")
                .map(|value| {
                    let value = value
                        .to_str()
                        .filter(|value| {
                            value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
                        })
                        .ok_or_else(|| usage("--expect needs exactly 64 hexadecimal digits"))?;
                    Ok(value.to_ascii_lowercase())
                })
                .transpose()?;
            Ok(Request::Checksum {
                artifact: parsed.one_path(name)?,
                expect,
                json: parsed.flag("--json"),
            })
        }
        _ => unreachable!("known_command limits the command set"),
    }
}

fn known_command(command: &OsStr) -> bool {
    matches!(
        command.to_str(),
        Some("pack" | "unpack" | "validate" | "info" | "inspect" | "checksum")
    )
}

pub(crate) fn help(command: Option<&str>) -> &'static str {
    match command {
        Some("pack") => {
            "Usage: hxe pack --manifest SOURCE [--module WASM] --output HXE [--force | --check]\n\nEmbed a schema 4 manifest and apply static loader checks without executing the guest.\nExecutable plugins require --module; operations and key maps may omit it.\nExisting outputs require --force. --check compares without writing.\nInput files are never overwritten. Optimize or strip the Wasm before packing.\n"
        }
        Some("unpack") => {
            "Usage: hxe unpack HXE --output-dir DIRECTORY [--force]\n\nExtract extension.manifest and module.wasm, preserving their exact bytes.\nBoth output paths are checked before either is published; --force replaces regular files.\nEach publication is atomic, but the pair is not a filesystem transaction.\nRepacking canonical HXE is byte-identical; external section framing may be canonicalized.\n"
        }
        Some("validate") => {
            "Usage: hxe validate HXE... [--probe-abi] [--json]\n\nValidate every file using the shared reader and static plugin loader checks.\nBy default no guest is instantiated or called. --probe-abi explicitly executes\nhiewbie_abi in a fresh instance with fixed fuel and resource limits, denying\nall host calls. It checks the returned ABI and declaration compatibility only;\nanalysis is not invoked. Data-only extensions have no guest ABI.\nExit 1 if any file fails. JSON uses output_schema 1 and includes abi_probe\nwith status and guest_abi (null unless the ABI function returned a value).\n"
        }
        Some("info" | "inspect") => {
            "Usage: hxe info HXE [--json | --manifest]\n\nRead metadata, sizes and whole-artifact SHA-256 without executing code.\n--manifest writes only the exact manifest bytes. --json uses output_schema 1.\nInfo accepts structurally valid HXE even when the static plugin loader would reject it.\nThe guest ABI is not evaluated. inspect is an alias of info.\n"
        }
        Some("checksum") => {
            "Usage: hxe checksum FILE [--expect SHA256] [--json]\n\nStream SHA-256 over every file byte, independently of HXE validity.\n--expect requires 64 hexadecimal digits; a mismatch exits with status 1.\nJSON uses output_schema 1. A checksum is not an author signature.\n"
        }
        _ => {
            "Usage: hxe COMMAND [OPTIONS]\n\nCommands:\n  pack       Embed a manifest into a Core Wasm module\n  unpack     Extract the original manifest and module\n  validate   Check HXE and loader compatibility; optionally probe the guest ABI\n  info       Show metadata and artifact identity (alias: inspect)\n  checksum   Compute or compare whole-file SHA-256\n\nUse hxe COMMAND --help for command details.\n--help, -h       Show help\n--version, -V    Show the utility version\n--               End options before option-like input filenames\n\nExit codes: 0 success, 1 validation/check/I/O failure, 2 usage error.\nOnly validate --probe-abi executes guest code. No command installs extensions.\n"
        }
    }
}
