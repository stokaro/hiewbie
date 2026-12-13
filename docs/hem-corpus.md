# HEM corpus

The corpus is a fixed set of original HEM modules that compatibility checks
run. It has 25 variants. A plugin that exists as several builds has one
variant per build, and each variant is downloaded, unpacked and checked on its
own.

| Collection | Variants | Source |
| --- | ---: | --- |
| `dosprog` | 19 | The dosprog collection on old-dos.ru, among them SECTOR; the modules that name an author name .SVD. |
| `svd-rebuild` | 3 | Compact rebuilds of CopyAs 1.00, Hashes 1.02 and KeyHelp 1.02 (fixed) on old-dos.ru |
| `author-release` | 3 | merces/hem-copyas 2.00, merces/hem-hashes 2.00 and taviso/hiewkey 0.1 on GitHub |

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

The runs of each variant on each backend and their report are tracked in
[#586](https://github.com/stokaro/hiewbie/issues/586).
