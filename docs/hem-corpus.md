# HEM corpus

The corpus is a fixed set of original HEM modules that compatibility checks
run. It has 35 variants. A plugin that exists as several builds has one
variant per build, and each variant is downloaded, unpacked and checked on its
own.

See the [HEM module inventory](hem-module-inventory.md) for the broader survey
of 52 named modules, their source availability, and qualification references.

| Collection | Variants | Source |
| --- | ---: | --- |
| `official-catalog` | 7 | SubBlock 1.00 and AddBlock 1.00 from one archive, each with a separate entry DLL, FileWalker 1.12, mbytes2csrc 1.00, CheckSumAdjust 1.33, LibView 1.01 and ElTorito 1.00 |
| `dosprog` | 20 | The dosprog collection on old-dos.ru, among them SECTOR; the modules that name an author name .SVD. |
| `svd-rebuild` | 3 | Compact rebuilds of CopyAs 1.00, Hashes 1.02 and KeyHelp 1.02 (fixed) on old-dos.ru |
| `author-release` | 4 | merces/hem-copyas 2.00, merces/hem-hashes 2.00, taviso/hiewkey 0.1 and taviso/kiewtai 0.5 on GitHub |
| `official-sdk` | 1 | Sample1 1.20 with its Hem2Hem provider Sample2 1.01 from the official HEM SDK 0.54 |

[The manifest](evidence/hem/corpus.json) lists each variant. These fields are
written by hand: the plugin and variant ids, the author and where that comes
from, rebuild details, the declared version and its source, the URL, and
whether hiewbie supports the variant. `pin` writes the measured fields:

- the archive's served name, format, size and SHA-256;
- each unpacked file with its size and SHA-256;
- for each PE file: its machine, whether it is a DLL and exports `Hem_Load`,
  its exports, imported DLLs, sections, packer and whether it is marked
  compatible with DEP;
- what the module reported about itself to the native Windows helper (name,
  HEM version, SDK version and its about text), looked up by SHA-256 in the
  [helper records](evidence/hem/), or `null` before the first run;
- documents in the archive, and the license that a file names, or
  `none found`.

The declared version and the reported one are separate fields, and they often
differ. For example, the dosprog modules report HEM version 1.00 while their
cards and about texts give 0.004a or 0.000a, and Locate's card says 0.001a while
its about text says 0.001b.

SECTOR is in the corpus but hiewbie does not support it: it reads sectors of a
disk, which needs administrator rights and raw disk access.

The pinned hashes describe what these URLs served when the variants were
pinned. They have not been compared with the Exetools attachments. old-dos.ru
answers HTTPS with a redirect to plain HTTP, so the pins are the only integrity
check of its archives.

## Get the corpus

Archives and the files in them stay in `target/hem-corpus`, which Git
ignores. The old-dos.ru archives are RAR 2.0, so unpacking needs `arcforge-cli`
from [ArcForge](https://github.com/stokaro/arcforge); ZIP archives need nothing
beyond Python.

```sh
cargo install --locked --git https://github.com/stokaro/arcforge \
  --rev 4e613aa0eeb97e415788cbb81ccbdaa89e76f446 arcforge-cli
python3 scripts/hem_corpus.py fetch
python3 scripts/hem_corpus.py prepare
```

The command pins the exact ArcForge revision reviewed for this corpus. ArcForge
is MIT-licensed and is only a preparation tool; its code and binary are not part
of hiewbie or its release archives. See the
[provenance record](references-and-reuse.md#hem-corpus-extraction-tool).

`fetch` is the only command that uses the network; it downloads the archives
the cache lacks. It rejects an HTML page served in place of an archive.
`prepare` works offline: it checks each archive against its pin, unpacks it
into `target/hem-corpus/variants/ID`, checks every file against the manifest,
and writes `target/hem-corpus/prepared.json` with the module paths of each
variant. A missing archive, a hash that differs, or a file that is missing or
extra is an error, and the command fails. `--variant ID` limits either command
to one variant; repeat it for more. `--arcforge PATH` or `HIEWBIE_ARCFORGE`
names `arcforge-cli` when it is not on `PATH`.

The portable HEM qualification runner uses `fetch --fail-fast`. Every selected
archive is required. If a connection or read times out, the runner waits two
seconds and retries that download once. After a second timeout it takes this
archive and the remaining ones of that host from the [mirror](#mirror). Without
a mirror copy it stops on the first unresolved error and reports the variant and
source host. Changed bytes still fail the pin check. A regular `fetch` continues
through the whole selection and reports all errors.

## Mirror

The project keeps the pinned archives in a private repository,
`stokaro/hiewbie-hem-mirror`, in case a source disappears. It is private
because most archives carry no license that allows redistribution; only the
two merces releases are GPL-3.0. With a clone of it:

```sh
python3 scripts/hem_corpus.py fetch --mirror ../hiewbie-hem-mirror
python3 scripts/hem_corpus.py fetch --mirror ../hiewbie-hem-mirror --offline
```

The first command takes an archive from the mirror only when its source fails
and says so; a source that now serves other bytes is still an error. The second
uses no network. The pins decide in both cases, so the mirror cannot change a
byte. After a pin changes, `python3 scripts/hem_corpus.py mirror --output DIR`
writes the pinned archives from the cache into a mirror folder, with
`sources.json` listing the source and license of each, for a commit there.

The macOS qualification jobs in `rust.yml` check the mirror out as a fallback,
because old-dos.ru at times does not answer GitHub's macOS runners for hours.
Each job gets a token from the `ptah-automation` GitHub App that can only read
the contents of the mirror and expires after an hour. The App credentials are
the organization's `CAPABILITY_MATRIX_APP_ID` variable and
`CAPABILITY_MATRIX_APP_KEY` secret. Pull requests from forks do not get the
secret, so their jobs depend on the public sources. The jobs must not put the
archives into an artifact or a cache.

## Update a pin

```sh
python3 scripts/hem_corpus.py fetch --refresh
python3 scripts/hem_corpus.py pin --variant ID
```

`fetch --refresh` downloads every archive again and compares it with its pin.
When a URL serves different bytes, it keeps them as `NAME.new` beside the
pinned copy and fails; `prepare` still uses the pinned copy. `pin` is the
explicit step that accepts the new bytes: it unpacks them, replaces the pinned
archive, and rewrites the measured fields of the manifest. Review the manifest
diff before committing it. To add a variant, add its hand-written fields to the
manifest, then run `fetch` and `pin` for it.

`python3 -m unittest discover -s scripts -p 'test_hem_corpus.py'` checks the
manifest and the commands without the network.

## Run the corpus

The [macOS catalog replay](evidence/hem/macos-catalog.md) documents the ZIP,
JPEG, arithmetic, C array and Base64 checks. The local runner verifies both Mach-O
slices and records the hashes of the editor and its adjacent helper. Run the
Python interpreter for the target architecture. An excluded variant requires
no download for the execution step.

`scripts/hem_corpus_run.py` runs every supported variant in hiewbie and writes
one result file per backend under `docs/evidence/hem/corpus-results/`;
[HEM corpus results](hem-corpus-results.md) is the report generated from them.
The corpus must be prepared first. The modules are third-party native code, so
the Windows run uses a disposable container with Hyper-V isolation and no
network:

```sh
cargo xwin build --release --target x86_64-pc-windows-msvc -p hiewbie
cargo xwin build --release --target i686-pc-windows-msvc -p hiewbie-hem-host
python3 scripts/hem_corpus_run.py windows --context buster-home-win --target target --commit "$(git rev-parse HEAD)"
python3 scripts/hem_corpus_run.py local --hiewbie target/debug/hiewbie --backend macos-arm64 --commit "$(git rev-parse HEAD)"
python3 scripts/hem_corpus_run.py report
```

`windows` builds a kit, copies it into a Windows Server Core container, runs it,
and reduces what comes back; `kit --target target --output DIR` writes the same
kit for a Windows x64 host of your own, where `run.cmd` writes `out\` for
`reduce --outputs DIR --backend windows-x64-hyperv`. `local` runs the scenarios
with the hiewbie of this host.

Each variant has one or more scenarios: hiewbie runs the module with
`--run-hem --json` on a generated input (bytes 00..FF, the PE32 program of the
HEM reference kit, the same program with a 64-byte overlay), answers its
questions, and a check compares the outcome with values computed by the script:

- edited copies: which fields changed and their new values (section flags,
  virtual sizes, the relocations-stripped flag, OS and subsystem versions,
  import hints against the export indices of the container's `kernel32.dll`);
- offsets the module sends the editor to, and the file time it sets;
- files it writes (a crack report, the overlay, a block, the DOS stub and a
  header map, a saved location) and the file after it strips the overlay;
- texts it shows (MD5, CRC-32, SHA-1, SHA-256, six copy formats, the tail of a
  section), the clipboard text it leaves, and key records it writes to the
  console input;
- Kiewtai's complete ordered set of PE field names and color ranges against
  the checked-in native Windows-helper result for the same generated input.

The runner first probes what the environment lets a check observe: text set on
the clipboard by a program without a window, and console input written and read
back. A check that needs a missing capability is `blocked`, not `passed`.

Each variant gets seven stages: archive verified, recognized as a 32-bit HEM
DLL, loaded, initialized, offered for the mode and the file, an operation ran,
and its result verified. A stage is `passed`, `failed`, `blocked` or `not_run`,
and the variant takes the status of its first stage that did not pass. A
failure or block whose cause is established names its category (`interface`,
`hiew-internals`, `backend`, and so on) and its issue; any other is reported as
not established. Results contain no local paths: the folder of the run is
written as `KIT`.

`python3 -m unittest discover -s scripts -p 'test_hem_corpus_run.py'` checks the
stages, the checks and the report offline, and
`python3 scripts/hem_corpus_run.py report --check` fails when the report differs
from the result files.

## Measure the portable production runtime

The portable crate includes an opt-in recorder for the production runtime and
child helper. It uses the exact public XorBlock 1.00 artifact and emits cold
helper readiness, retained-instance p50/p95, process RSS, cumulative guest
instruction/host-call/gateway/copy work, and forced child-termination latency.
Prompt wait is not included in the retained execution samples.

```sh
cargo build --release --locked -p hiewbie-hem-portable \
  --bin hiewbie-hem-portable-host --example portable_metrics
cargo run --release --locked -p hiewbie-hem-portable \
  --example portable_metrics -- \
  target/release/hiewbie-hem-portable-host /path/to/XorBlock.hem \
  "$(git rev-parse HEAD)"
```

The retained [macOS arm64 record](evidence/hem/portable-production-macos-arm64-metrics.json)
is a regression baseline, not a promise for unmeasured hosts. The recorder
checks the artifact identity before the first sample and keeps local paths out
of its JSON output.
