# HXE authoring utility

`hxe` packages, extracts and inspects Hiewbie's portable extensions. An installed
extension is one `.hxe` file containing a Core WebAssembly module and its
`hiewbie.manifest` custom section. Editable `.manifest` and `.wasm` files are
authoring inputs. See [ADR 0014](adr/0014-single-file-hxe.md) for the binary and
manifest grammar, and [portable extensions](commands.md#portable-extensions)
for loading an extension in the editor.

## Build and install

From a repository checkout with its pinned Rust toolchain:

```sh
cargo install --locked --path crates/hiewbie-hxe
hxe --help
hxe --version
```

The installed executable is `hxe` (`hxe.exe` on Windows). It runs independently
of the editor and source checkout. To run it without installation:

```sh
cargo run --locked -p hiewbie-hxe -- info examples/plugins/block-sum/block-sum.hxe
```

`cargo xtask extension ...` delegates to the same command implementation.
`inspect` remains an alias of `info`. The standalone tool is source-installable;
this does not publish prebuilt releases or change the editor's archive format.
The existing [required host matrix](build-and-release.md#3-required-build-matrix)
remains in force. Native workspace CI includes the utility and its process-level
tests, and the existing FreeBSD/RISC-V cross-target jobs also check its compilation.
Successful verification still belongs to the particular commit and host.

## Commands

| Command | Purpose |
| --- | --- |
| `pack` | Combine source declarations and an optional module into a validated HXE |
| `unpack` | Extract the original declarations and module bytes |
| `validate` | Check structure and static loader compatibility, with an optional ABI probe |
| `info` | Show metadata, size and digest without requiring loader compatibility |
| `checksum` | Compute or compare the SHA-256 of every byte in a file |

Every command supports `--help`. Paths may contain spaces and Unicode. Use `--`
before positional filenames that start with a hyphen, for example
`hxe info -- -plugin.hxe`. Quote paths containing spaces as required by the shell.

### Pack

Compile and optimize the guest before adding the manifest:

```sh
hxe pack --manifest plugin.manifest --module plugin.wasm --output plugin.hxe
hxe pack --manifest keys.manifest --output keys.hxe
hxe pack --manifest plugin.manifest --module plugin.wasm --output plugin.hxe --force
hxe pack --manifest plugin.manifest --module plugin.wasm --output plugin.hxe --check
```

`kind=plugin` requires `--module`. For `kind=operation` and `kind=key-map`, omitting
it supplies the eight-byte Wasm header. Data-only modules may contain other custom
sections but no standard sections.

Packing preserves the manifest text exactly, including its line endings, and
retains all original module bytes. It appends the single manifest section using
canonical length encoding. Identical inputs produce identical HXE bytes. A module
that already contains `hiewbie.manifest` is rejected; unpack it before editing and
repacking. The completed artifact passes the same static checks as `validate`
before it is written.

Existing output files require `--force`. Inputs cannot also be outputs, including
equivalent paths and existing hardlink aliases. Symlink destinations are rejected.
`--check` compares the expected bytes with an existing output and writes nothing;
a missing or different file fails. It cannot be combined with `--force`.

Optimizers and stripping tools can remove custom sections. Apply them before
packing, or explicitly preserve `hiewbie.manifest` and validate the final artifact
again afterward.

### Unpack

```sh
hxe unpack plugin.hxe --output-dir extracted
hxe unpack plugin.hxe --output-dir extracted --force
hxe pack --manifest extracted/extension.manifest --module extracted/module.wasm \
  --output rebuilt.hxe
```

After structural validation, extraction writes two fixed filenames:

- `extension.manifest`: exact UTF-8 bytes from the embedded manifest.
- `module.wasm`: original module bytes with only the manifest section removed.

The module is emitted for all kinds. A key map may contain unrelated custom
sections, so extraction does not replace it with a synthesized empty module.
Embedded IDs and names never become output paths. Both destinations are checked
before either is written, and unrelated files in the output directory remain
untouched. Existing outputs require `--force`; symlink outputs and aliases of the
source are rejected.

A pack → unpack → pack cycle reproduces an artifact made by this packer exactly.
For externally produced HXE, the extracted module and manifest bytes are still
exact, but repacking may move the manifest to the end or canonicalize its length
encoding. The complete artifact digest can therefore change even when its
declarations and executable content do not.

Writes are staged in the destination directory and each complete file is
published atomically. The two extracted files are not a single filesystem
transaction: an I/O failure during publication may leave one file published.

### Validate

```sh
hxe validate plugin.hxe keys.hxe
hxe validate plugin.hxe keys.hxe --json
hxe validate plugin.hxe keys.hxe --probe-abi
hxe validate plugin.hxe keys.hxe --probe-abi --json
```

Every input is examined, and any failure makes the command fail. Validation checks
the whole Wasm binary, supported features, exactly one manifest, its schema and
declarations, kind rules and existing size budgets. Executable plugins also pass
the loader's static checks for imports, export signatures, memory and start-function
rules, and consistency between requested capabilities and module imports. Data-only
extensions never enter the plugin loader.

Without `--probe-abi`, validation does not instantiate a guest or invoke an export.
The value returned by `hiewbie_abi()` remains unevaluated. Schema version 4 is
independent of the guest ABI and of the author's `version=`.

#### ABI probe

`--probe-abi` adds an explicit execution step after static validation. For each
executable plugin, the runtime creates a fresh temporary Wasmi instance from the
same validated artifact snapshot and calls `hiewbie_abi() -> i32`. The returned
version must be supported (1 or 2), and the imports and contribution declarations
must satisfy the same ABI compatibility checks used before a real analysis.
For example, resident views require ABI 2. Operations and key maps have no guest
ABI; they succeed after static validation and report `not_applicable`.

The probe has a fixed budget of 10,000,000 fuel units shared by instantiation and
the ABI call, with at most one 16 MiB memory, one table of 65,536 elements and one
instance. `run=long` does not enlarge these limits. Start functions remain
prohibited. The host calls no input, analysis, output, event or update entry point.
These are Wasm execution and allocation budgets, not a wall-clock timeout or a
limit on total process memory.
All otherwise supported host imports are replaced with rejecting stubs, including
context getters. No document, stored extension data, service plugins, file access,
network access or program execution is provided. The temporary instance is
discarded after the probe; no guest state or cached compatibility result is
carried into a later real invocation.

A failed probe makes that input invalid without preventing checks of subsequent
batch inputs. Passing establishes the reported ABI and the checkable interface
contract; it does not establish that the plugin's analysis will succeed or produce
correct results. Only `validate` accepts `--probe-abi`. `info`, `pack`, ordinary
validation and editor catalog discovery continue to execute no guest code.

### Info

```sh
hxe info plugin.hxe
hxe info plugin.hxe --json
hxe info plugin.hxe --manifest
```

`info` requires valid HXE structure and declarations, but does not apply the
narrower executable loader checks. It can inspect a structurally valid plugin
whose exports need fixing.

The report includes kind, ID, name, optional author release version, Wasm binary
version, manifest schema, whole-artifact SHA-256 and artifact/module/manifest byte
counts. It also includes the original manifest and declarations. Repeated fields
remain ordered arrays in JSON. Guest ABI is reported as unevaluated (`null` in
JSON).

`--manifest` emits only the exact manifest bytes, with no added newline, for
redirection or authoring pipelines. It cannot be combined with `--json`.

### Checksum

```sh
hxe checksum plugin.hxe
hxe checksum plugin.hxe --json
hxe checksum plugin.hxe --expect 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
```

Replace the example digest with the expected SHA-256. `--expect` accepts exactly
64 hexadecimal digits, case-insensitively. A mismatch fails and reports the
expected and actual values. Normal text output uses a digest/path line.

The digest covers every byte, including the manifest and unrelated custom
sections. It matches Hiewbie's artifact identity: renaming unchanged bytes leaves
the digest unchanged, while editing metadata changes it. Hashing streams a regular
file with bounded memory and is independent of validation, so damaged downloads
can still be compared. A checksum neither proves author identity nor makes an
invalid extension valid; no digest is embedded into the artifact itself.

## Automation and limits

`info`, `validate` and `checksum` support `--json`. Each successful report is one
JSON document on stdout with `output_schema: 1`; this is the report format version,
not the embedded manifest schema. Validation reports contain a `files` array and
an aggregate `valid` flag, including when some files fail. Checksum comparison
reports include the actual digest, expected digest and match result. Diagnostics
go to stderr.

Each validation file also has an `abi_probe` object, for example
`{"status": "supported", "guest_abi": 2}`. These fields are additive to report
schema 1; the existing `path`, `valid`, `error` and `artifact_sha256` fields remain.

| `abi_probe.status` | Meaning |
| --- | --- |
| `not_requested` | No `--probe-abi` flag, including when an input is invalid |
| `not_run` | Probing was requested, but reading, format validation or static loader checks failed |
| `not_applicable` | A valid operation or key map has no guest ABI |
| `supported` | The returned ABI is supported and its declarations are compatible |
| `unsupported` | The guest returned a version the runtime does not support |
| `incompatible` | The returned version conflicts with the manifest or ABI-specific imports |
| `host_call` | The ABI export attempted to call a host import |
| `fuel_exhausted` | The fixed probe fuel budget was exhausted |
| `resource_limit` | A memory, table or instance resource limit prevented the probe |
| `trap` | Guest execution trapped |
| `instantiation_failed` | The instance could not be initialized for another reason |

`guest_abi` contains the actual returned integer for `supported`, `unsupported`
and `incompatible`; it is `null` in every other state. A failed input's `error`
contains its diagnostic. `artifact_sha256` is retained when static validation
passed and the probe failed, so that the failure identifies the exact bytes
checked. Earlier read, format or static loader failures report a null digest.
The top-level `valid` flag and exit status include probe failures.

| Standalone exit code | Meaning |
| --- | --- |
| `0` | Success, including help/version or a matching check |
| `1` | Invalid artifact, failed ABI probe, I/O error, checksum mismatch or differing `pack --check` output |
| `2` | Invalid command or options |

Artifact reads retain the shared limits: a 1 MiB module, a 4,096-byte manifest and
a maximum complete artifact of 1,052,699 bytes, including framing. Non-regular
files are rejected. Commands do not contact a network, install an extension,
or request editor grants. Guest code runs only when `validate --probe-abi` is
explicitly selected, within the probe limits described above.

The repository's example build uses explicit `--force` when regenerating outputs
and `--check` when comparing checked-in artifacts:

```sh
examples/plugins/build.sh
examples/plugins/build.sh --check
```

The latter still compiles guest intermediates in the build directory, but never
rewrites the checked-in HXE files or source manifests. It also checks the example
inventory and demonstration hashes.
