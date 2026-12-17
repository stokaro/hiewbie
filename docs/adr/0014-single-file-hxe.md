# 0014. Single-file HXE extensions

**Decision:** implement [#603](https://github.com/stokaro/hiewbie/issues/603).
Distribute and install one `.hxe` file per portable extension. Remove the old
text-manifest plus adjacent-Wasm contract without a compatibility loader or
automatic conversion. This supersedes the packaging clauses of ADRs 0007, 0008
and 0013. It does not change original Windows HEM loading or its emulation work.

## Binary and metadata contract

An HXE file is a standard version 1 Core WebAssembly binary with its normal
eight-byte magic/version header. It is not a ZIP, a Component Model binary, a
text file, or a new executable wrapper. It contains exactly one custom section
named `hiewbie.manifest` (case-sensitive). The custom section's data, after its
standard Wasm name, is the UTF-8 manifest. Other custom sections are retained.
The named section may appear at any legal section boundary; the reader scans
the whole artifact, so a second section cannot hide after the first.

The original module budget remains 1 MiB, excluding the one metadata section.
The embedded manifest is limited to 4,096 bytes. The entire artifact is limited
to 1,052,699 bytes: the module budget plus the manifest and 27 bytes for the
section ID, two maximum-width LEB128 lengths and section name. Canonical packing
uses less framing; the allowance also covers valid nonminimal length encodings.
All limits are checked before runtime loading, so a valid near-limit guest
retains its previous code budget after packaging.
Section lengths use Wasm unsigned LEB128. Truncated sections, invalid lengths,
bad names, invalid Wasm, duplicate or absent metadata, invalid UTF-8, unknown
schemas/kinds and invalid declarations fail with a diagnostic. Nothing is
registered on failure. The common reader validates the whole binary without
instantiating or invoking any guest export.

The required first lines are:

```text
hiewbie-extension 4
kind=plugin
id=int3-runs
name=Int3 padding runs
version=1.0.0
input=window
```

The existing ordered optional declarations follow: services, formats, reads,
storage, outputs, long runs, arguments, HTTP origins, links, programs, keys,
commands, placements, applicability, shortcuts, views, subscriptions, writes,
edit capabilities and help. Existing validation and limits still apply.
`module=` and `sha256=` are not legal fields. The metadata cannot point to an
adjacent executable or supply its own trusted identity.

The complete group order is:

```text
header, kind, id, name, version, input,
provides?, format*, contributes*, decoder*, cpu*, reads=names?, reads=image?, reads=view?, storage?, output?, run?,
uses*, argument*, http*, link*, program*, key*, asks*,
command*, placement*, applies*, shortcut*, view*, subscribe*,
writes?, capability?, help*
```

Here `?` means at most one declaration and `*` means a bounded repeated group.
`contributes`, `decoder` and `cpu` are the decoder point of
[ADR 0015](0015-extension-contribution-points.md#decoder).
`input` is `block`, `window`, `document` or `request`. The existing per-field
grammar, bounds and cross-field rules are specified in the
[command reference](../commands.md#analysis-extensions) and
[integration contract](0013-integrated-plugin-workflows.md#identity-and-declarations).
Repeated groups must stay contiguous and retain that order. Repeating a
singleton, introducing an unknown field, or putting a recognized field after
its group fails. Repeated values still obey each field's existing uniqueness
rules: duplicate IDs, incompatible capabilities and conflicting contribution
declarations fail rather than using a first/last-wins policy. Both LF and CRLF
line endings work; blank lines and BOMs are not part of the grammar.
`input=request` requires one `provides=name:version` declaration and permits
only optional help after it; a service cannot also contribute commands or
request host capabilities. Other input kinds cannot declare `provides=`.

Three versions remain distinct: Wasm binary version 1, metadata schema 4 and
the guest's plugin ABI 1 or 2. A plugin's `version=` is a fourth, author-owned
release identifier. Changing the container does not require recompiling guest
algorithms or changing their imported/exported ABI.

### Data-only kinds

`kind=operation` has `id=`, `name=` and one `operation=first-block-byte` or
`operation=invert-block`. `kind=key-map` has `id=`, `name=` and its `map=` lines.
Neither kind has `version=`, `input=` or a guest ABI. The packer supplies the
minimal Wasm header when no module is given. These kinds permit custom sections
only; standard sections, including imports or code, are rejected. The catalog
dispatches their existing host behavior without creating a Wasm instance.

## Loading and identity

The native picker, installed-directory scan and CLI read a bounded file into one
immutable byte snapshot. The browser chooser takes one `.hxe` `File`, the worker
reads it once, copies its bytes through `hx_reserve_extension`, and calls
`hx_register_extension()` without a separate JSON manifest. Empty or generic
browser MIME types are accepted. Suffix matching is case-insensitive; a suffix
alone does not make invalid contents valid.

All frontends use `hiewbie_core::extensions::Artifact::parse`. Its descriptor,
metadata and SHA-256 come from the same complete snapshot. The plugin runtime
rechecks the embedded descriptor and whole-file identity before compiling those
same bytes. Loading checks imports and export signatures without instantiation.
Each real invocation checks the guest-reported ABI 1/2 and contribution constraints
before entering analysis. Authors can separately request a bounded ABI probe with
`hxe validate --probe-abi`; its temporary instance is discarded and its result
does not replace the check during a later real invocation. An ABI function that
traps cannot run merely because a catalog or command index opens. Source-only
descriptors have an unbound identity and cannot stand in for an installed artifact.
There is no second disk read or sibling-path resolution between metadata validation
and module execution.

Saved permission decisions bind to the SHA-256 of every byte in the final
artifact, alongside the existing plugin ID and capability scope. The plugin version is
already included in the embedded metadata and therefore in the digest. A
change to code, a command label, a requested origin, help, or another custom
section produces a new identity. A rename or move of unchanged bytes does not.
Old module-only saved identities do not authorize a newly packaged extension.
Private plugin data stays keyed by plugin ID, as before; stored data grants no
authority and can survive an update.

## Authoring and packaging

Authors keep editable declarations in `<plugin>.manifest`; these source files
are not installed extensions and are not read by runtime loaders. Compile and
perform all optimization/stripping first, then embed the manifest. The standalone
[`hxe` utility](../hxe.md), delivered by [#606](https://github.com/stokaro/hiewbie/issues/606),
shares its implementation with `cargo xtask extension`:

```sh
hxe pack --manifest plugin.manifest --module target/plugin.wasm --output plugin.hxe
hxe unpack plugin.hxe --output-dir extracted
hxe validate plugin.hxe
hxe validate plugin.hxe --probe-abi --json
hxe info plugin.hxe --json
hxe checksum plugin.hxe
```

For data-only extensions omit `--module`. Equal metadata and module inputs give
byte-identical output. The packer validates both inputs, appends the section,
preserves the original module and all other sections verbatim, and rejects an
input already carrying `hiewbie.manifest`. Before publication it also applies the
non-executing loader checks used by `validate`. An existing destination requires
`--force`; `--check` compares expected artifact bytes without changing the output
and cannot be combined with `--force`.

`unpack` writes `extension.manifest` and `module.wasm`, retaining the exact manifest
text and every module byte outside the removed metadata section. This includes
custom sections in data-only artifacts. The canonical packer's roundtrip is
byte-identical. An external artifact with metadata at another legal position or
nonminimal section framing still extracts its original module and metadata bytes,
but canonical repacking may change its complete digest. Extraction preflights
both fixed output paths and stages complete files before publication. Publication
is atomic per file, not a transaction covering both files. Existing outputs
require `--force`; source aliases and symlink destinations are rejected.

The utility does not replace metadata silently, hash itself into metadata, add
timestamps or execute plugin code implicitly. `info --manifest` emits the exact
source declarations. `info`, `validate` and `checksum` offer versioned JSON reports;
`inspect` is an alias of `info`. Schema 4 and the guest ABI remain distinct;
`info` always reports the guest ABI as unevaluated.

Optimizers and strip tools may remove custom sections. Apply them before
packaging; if used afterward, explicitly preserve `hiewbie.manifest` and inspect
the final artifact again. The final bytes are the object identified in grants
and distribution checksums. `info` checks format and metadata; `validate` also
checks imports, export signatures and other static loader constraints without
invoking `hiewbie_abi()` by default. The explicit `validate --probe-abi` mode from
[#611](https://github.com/stokaro/hiewbie/issues/611) additionally calls that export
in a fresh Wasmi instance with fixed fuel and resource limits. Every host import
is a rejecting stub, including context getters. The host calls no analysis,
input, output, event or update entry point. The returned ABI and its declarations
must satisfy the same compatibility predicate used by normal execution. Data-only
kinds have no ABI to probe. Neither static validation nor a successful probe
establishes the correctness of later analysis. See the [command reference](../hxe.md#validate)
for probe limits and structured results. `checksum` streams every file byte
independently of parsing, with optional `--expect` comparison; it is an integrity
check, not an author signature.

`examples/plugins/build.sh` compiles all 25 guests and packs each from its
source manifest with the Rust packer. It also packages all three key maps.
Normal rebuilds pass `--force`; `--check` compares complete artifacts byte for
byte without rewriting them and validates the inventory and demonstration
evidence. Standalone guest `.wasm` files remain intermediate build outputs in
`target`; only `.hxe` files are installed or distributed.

## Regression and acceptance coverage

- The shared parser and independent fixture encoders cover metadata placement,
  exactly-one-section semantics, unknown custom sections, malformed/truncated
  envelopes, size limits, schema/kind validation and deterministic packaging.
- All 25 executable examples load through the public runtime boundary; ABI 1
  and ABI 2, services, commands, edits and resident views remain covered.
- Explicit ABI-probe regressions cover supported and incompatible versions,
  guest traps, forbidden host calls, fixed fuel and resource limits, fresh
  instances and mixed JSON batches. Ordinary validation and inspection remain
  non-executing even when the ABI export would trap.
- Native CLI, installed discovery and terminal tests load a single copied or
  renamed artifact. Permission tests preserve decisions on a rename and require
  another decision after a metadata-only change.
- Browser unit tests cover the same binary boundary and data-only execution.
  Packaged Chromium checks the real chooser/worker/Wasm route, including generic
  MIME, renamed artifacts, operations, key maps and executable examples.
- The offline extension replay now exercises embedded envelopes and packaged
  guest inputs. Existing report and host-call models remain in place.
- Native PTY recordings are regenerated against the implementation commit. Their
  JSON records identify each whole `.hxe` with `artifact_sha256`; legacy
  manifest/module hash pairs are removed from current recording provenance.

These are shared implementation and automated behavior requirements. Running
tests on Linux or a browser does not by itself qualify native macOS, Windows,
FreeBSD, other CPU architectures, signing or the entire release matrix. The
repository's existing platform CI and release qualification remain required.
