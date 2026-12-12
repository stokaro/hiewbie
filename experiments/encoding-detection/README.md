# Encoding detection evaluation inputs

`generate_controls.py` creates the synthetic control split. It covers byte
signatures, malformed or incomplete Unicode, embedded text, and non-text input.

`gutenberg-v1.json` freezes the first document cohort. The twelve editions have
distinct source identities and authors across the calibration and holdout
splits. Each split contains English, Czech, Polish, Russian, Japanese, and
Chinese. Every byte representation, cutoff, and short fragment from an edition
inherits its document's split. Each catalog entry records United States public
domain status. The [archive's license page](https://www.gutenberg.org/policy/license.html)
describes the scope of that status and the archive's trademark terms.

The repository contains source pins and generation code. To reproduce the
cohort, download the pinned UTF-8 editions and generate the inputs in a new
directory. The generator rejects missing or changed source bytes. Archive
updates require new reviewed pins and a new corpus version.

```sh
mkdir -p corpus-inputs
for id in 11 1342 13083 59765 28014 27178 14741 16527 1982 31617 23950 23962; do
  curl --fail --silent --show-error --max-time 60 \
    --output "corpus-inputs/pg${id}.txt" \
    "https://www.gutenberg.org/cache/epub/${id}/pg${id}.txt" || exit 1
done
python3 experiments/encoding-detection/generate_documents.py corpus-inputs corpus-documents
python3 experiments/encoding-detection/generate_controls.py corpus-controls
```

The optional `hiewbie-document-seed-v2` cohort adds two Korean poems from
fixed Wikisource revisions, one per split. Their authors and publication
metadata are recorded in `korean-wikisource-v1.json`. The generator extracts
the original text within each poem and excludes the surrounding page markup.
It adds UTF-8, EUC-KR, Windows-949, and Johab samples. The original seed
remains byte-identical when generated without `--korean`.

```sh
mkdir -p corpus-korean-inputs
for revision in 203679 212246; do
  curl --fail --silent --show-error --max-time 60 \
    --output "corpus-korean-inputs/${revision}.wikitext" \
    "https://ko.wikisource.org/w/index.php?oldid=${revision}&action=raw" || exit 1
done
python3 experiments/encoding-detection/generate_documents.py \
  corpus-inputs corpus-documents-v2 --korean corpus-korean-inputs
```

The generator takes fixed excerpts from the edition bodies and normalizes CRLF
to LF. It leaves spelling and characters intact. Python's standard codecs must
round-trip each complete excerpt, including the OEM, Mac, EBCDIC, CJK, and
stateful encodings. Each profile has a 96-character complete fragment, the
1,024-character complete excerpt, and a 256-byte non-EOF sample cut from the
encoded excerpt. A sample records the independent encoder and the canonical
native profile expected to agree on those bytes. The UTF-8 reference for the
cutoff uses the independent streaming decoder without an EOF flush. A compatible
result must produce the same text through the native decoder with the sample's
actual EOF status. Keep ASCII ambiguity and indistinguishable representations
visible when reporting results. Count source documents alongside sample counts.

Run the production deterministic detector on a selected split. The output
includes evidence and decoded-text agreement for each sample. It records
label-to-native-decoder mismatches separately from candidate decisions.

```sh
cargo run --release --locked -p hiewbie-core --example detection_baseline -- \
  corpus-documents calibration > baseline-calibration.json
cargo run --release --locked -p hiewbie-core --example detection_baseline -- \
  corpus-controls control > baseline-controls.json
```

The first native debug run used the six calibration documents. It agreed with every
independent source mapping. Of 78 text samples with evidence beyond ordinary
ASCII, the detector returned 15 exact and text-compatible results, 60 unknowns,
and three ASCII-compatible results for ISO-2022-JP. All nine ambiguous ASCII
samples reported ASCII compatibility. The detector suggested no text profile for
the six binary controls. These counts establish a baseline for this seed. The
holdout remains reserved for evaluation after candidate policy is fixed.

### Python comparison

Verify the [chardet 7.7.0 source archive](https://pypi.org/project/chardet/7.7.0/#files)
against the [ADR pin](../../docs/adr/0010-bounded-encoding-detection.md#candidate-inputs)
before extracting it. Set `PYTHONPATH` to the extracted `src` directory and
run `run_chardet.py corpus-documents calibration` and
`run_chardet.py corpus-controls control` with Python 3.10 or later. This
captures rankings from the source distribution separately from the native
baseline and retains each sample's EOF status. The candidate API receives the
same byte window and has no separate EOF input.

The first run ranked `cp500` first on both IBM037 and IBM500 inputs and ranked
`cp932` first on both Shift_JIS and Windows-932 inputs. It returned the same
`big5hkscs` label for Big5 and Windows-950. Record these labels before deciding
which native profiles are compatible. With upstream threshold filtering
disabled, the `0xff` padding control returned `cp1251` as its top result with
a raw score of approximately 0.00171. Five other binary controls returned no
encoding. The run did not calibrate upstream scores or apply a selection policy.

### Rust comparisons

The standalone probe uses the exact crate versions in the ADR. Its own lockfile
records the development dependency graph. Each sample starts a separate
process, so these runs measure classification. They do not measure runtime
latency.

```sh
cargo build --release --locked \
  --manifest-path experiments/encoding-detection/rust-detectors/Cargo.toml \
  --features chardetng,charset-normalizer
probe="${CARGO_TARGET_DIR:-experiments/encoding-detection/rust-detectors/target}/release/hiewbie-detection-probe"
for detector in chardetng charset-normalizer; do
  python3 experiments/encoding-detection/run_rust_detectors.py "$probe" \
    "$detector" corpus-documents calibration > "${detector}-calibration.json"
  python3 experiments/encoding-detection/run_rust_detectors.py "$probe" \
    "$detector" corpus-controls control > "${detector}-controls.json"
done
```

chardetng produced a single guess for every input, including all six binary
controls. The probe passes through the actual EOF flag, supplies no TLD, and
enables UTF-8 and ISO-2022-JP. Charset Normalizer returned ranked groups, with
alternative labels that its own decoder considered equivalent. It proposed text
on four of the six binary controls. It returned an empty ranking on nine of
the 87 calibration samples. An independent streaming decoder confirmed a
partial final character in each of those nine prefixes. A diagnostic replay
with the trailing one or two bytes removed returned a ranking in all nine.
The baseline keeps the original bytes. Charset Normalizer's API has no EOF
parameter, so the recorded EOF flag belongs to the corpus, not the library.

Both candidates passed the combined native build and separately passed
`cargo check` for `wasm32-unknown-unknown`. The lockfile and target-specific
trees expose the Rust ICU normalization and property data used by Charset
Normalizer even without its CLI and performance features. The two WASM checks
cover compilation. Runtime measurements require a browser runner.

```sh
manifest=experiments/encoding-detection/rust-detectors/Cargo.toml
for detector in chardetng charset-normalizer; do
  cargo tree --locked --manifest-path "$manifest" --features "$detector" \
    --edges normal --target aarch64-apple-darwin
  cargo tree --locked --manifest-path "$manifest" --features "$detector" \
    --edges normal --target wasm32-unknown-unknown
  cargo check --locked --manifest-path "$manifest" --features "$detector" \
    --target wasm32-unknown-unknown
done
```

The two cohorts cover a limited range of genres. They are suitable for
exercising the evaluation pipeline. Release gates also need broader independent
text and binary sources, longer samples, and variant-specific evidence. In the
Korean additions, the EUC-KR and Windows-949 samples share bytes. These excerpts
can test text recovery and recognition of the family. Distinguishing its
variants requires additional documents with Windows-949-only characters.

Hiewbie's native decoders agreed with all 12 Korean calibration samples.
The two Rust candidates labeled the six EUC-KR and Windows-949 samples
EUC-KR, while Python chardet labeled all six CP949. On the three Johab
samples, chardetng suggested Windows-1252, Charset Normalizer returned GBK
once and abstained twice, and Python chardet returned Johab three times.
The v2 holdout detector outputs remain unevaluated.

### Native decoder agreement on calibration and controls

Generate the native decoder matrix with the same corpus and split used by
the candidates, then score the candidate reports from the commands above.
The scorer checks sample IDs, digests, EOF status, and source labels before
joining the reports.

```sh
cargo run --release --locked -p hiewbie-core --example detection_baseline -- \
  corpus-documents calibration --profile-matrix > calibration-matrix.json
python3 experiments/encoding-detection/score_candidates.py calibration-matrix.json \
  chardetng-calibration.json charset-normalizer-calibration.json chardet-calibration.json
```

A top result is text-compatible when the mapped native decoder produces the
complete reference output for the original sample, including the actual EOF
status. An exact match also requires an eligible primary label for the source
profile. The scorer maps WHATWG labels to their native counterpart. For variant
names without an established exact match it uses the named native profile only
for text agreement. The confusion table counts unmapped labels and abstentions
separately. For ranked detectors, alternative labels within the same result
share its rank. The six binary controls have no independent text reference.
Their counts cover raw proposals. The nine ambiguous ASCII samples are tracked
separately from these 90 text samples from seven source documents.

| Candidate | Exact top result | Text-compatible top result | Exact within first three ranks | Raw binary proposals |
| --- | ---: | ---: | ---: | ---: |
| chardetng 1.0.0 | 39/90 | 66/90 | Single guess | 6/6 |
| Charset Normalizer 1.1.0 | 38/90 | 59/90 | 39/90 | 4/6 |
| chardet 7.7.0 | 66/90 | 90/90 | 69/90 | 1/6 |

The binary UTF proposals were 3/6, 1/6, and 0/6 respectively. These are raw
calibration observations with no confidence or admission gate. Holdout and
cross-platform runtime qualification remain open.

### Binary calibration and holdout controls

`generate_controls.py --binary-v2` preserves the first 21 controls and adds
18 samples per binary split. Each of the six byte-stream families contributes
64-byte and 256-byte non-EOF prefixes and one complete stream. The families
cover random bytes, encrypted-like output, compression, binary records with
text names, padding, and executable signatures. These are generated controls.
Related streams share one of three source groups per split. In particular,
compression and encrypted-like output share source text, while the random,
padding, and signature inputs share their source of noise. Each split uses
distinct source text, noise and records. Compression, signature and padding
also vary across the splits.

```sh
python3 experiments/encoding-detection/generate_controls.py corpus-controls-v2 --binary-v2
```

Repeat the native matrix, raw candidate and scoring commands with
`corpus-controls-v2 binary-calibration`. The native baseline classified 13
of these 18 samples as binary and abstained on the other five. Neither the
binary nor the ordinary document holdout was evaluated in this run.

| Candidate | Raw text proposals on binary calibration | Raw UTF proposals | Raw text proposals on the five native abstentions |
| --- | ---: | ---: | ---: |
| chardetng 1.0.0 | 18/18 | 1/18 | 5/5 |
| Charset Normalizer 1.1.0 | 5/18 | 0/18 | 4/5 |
| chardet 7.7.0 | 5/18 | 1/18 | 4/5 |

On the five native abstentions, chardetng guessed Windows-1252 four times and
Windows-1258 once. On v2 document calibration, for native abstentions of at
least 256 bytes, its Windows-1250 and ISO-8859-2 proposals each matched the
source profile and reference text on four samples from two distinct editions.
Windows-1251 matched two of its four proposals from one edition. The WHATWG
CJK labels supplied compatible text but no exact matches to the expected
profiles in this cohort. These data identify candidates for a policy with
native validation and abstention. Auto selection and confidence calibration
remain open.

### Frozen Central European admission policy

The [ADR](../../docs/adr/0010-bounded-encoding-detection.md#first-v2-qualification-policy)
defines the v2 gate. Build the development probe with its `policy` feature and
record results on both v2 datasets. Set `split` to `calibration` or `holdout`,
`binary` to the v2 controls directory, and `documents` to the v2 document
directory. This runs the actual native validation on every input; the scorer
then joins its results to the independent source labels and decoder matrix.

```sh
cargo build --release --locked \
  --manifest-path experiments/encoding-detection/rust-detectors/Cargo.toml \
  --features policy
probe="${CARGO_TARGET_DIR:-experiments/encoding-detection/rust-detectors/target}/release/hiewbie-detection-probe"
for corpus in documents binary; do
  if [ "$corpus" = documents ]; then
    input="$documents"; cohort="$split"
  else
    input="$binary"; cohort="binary-$split"
  fi
  cargo run --release --locked -p hiewbie-core --example detection_baseline -- \
    "$input" "$cohort" --profile-matrix > "$corpus-native-$split.json"
  python3 experiments/encoding-detection/run_rust_detectors.py "$probe" \
    chardetng-policy "$input" "$cohort" > "$corpus-policy-$split.json"
done
python3 experiments/encoding-detection/qualify_policy.py \
  "documents-native-$split.json" "documents-policy-$split.json" \
  "binary-native-$split.json" "binary-policy-$split.json"
```

The calibration gate passed. The deterministic baseline identified 18 exact
profiles, and the policy added eight correct results. Four were Windows-1250
and four were ISO-8859-2. Each profile added two complete samples and two
sample-limited prefixes, spanning two source documents. It added zero binary
proposals on the 18 calibration controls.

The first holdout run evaluated the policy and thresholds frozen in `5a196dbe`.
It failed both document gates. Each eligible profile returned two exact
results from one Polish edition, below the required two distinct documents.
On the Czech edition, the candidate abstained on four Windows-1250 and
ISO-8859-2 inputs because both native profiles produced identical text. It
admitted one 256-byte CP852 prefix as Windows-1250. CP852 was the only profile
that reproduced the independently decoded reference for that sample. The
deterministic detector returned 18 exact results, and the policy added four
correct and one incorrect result. It added zero false positives on the 18
binary controls. Auto retains deterministic detection.

| Source profile | Windows-1250 admitted | ISO-8859-2 admitted | Policy abstained |
| --- | ---: | ---: | ---: |
| Windows-1250 | 2 | 0 | 4 |
| ISO-8859-2 | 0 | 2 | 4 |
| CP852 | 1 | 0 | 5 |
| Other text or ambiguous ASCII | 0 | 0 | 81 |

The same holdout also measured the unfiltered comparators on 90 text samples
from seven works. Nine ambiguous ASCII samples were scored separately. UTF
false positives count raw labels that start with UTF.

| Candidate | Exact top result | Text-compatible top result | Exact within first three ranks | Raw binary proposals | Raw UTF proposals on binary |
| --- | ---: | ---: | ---: | ---: | ---: |
| chardetng 1.0.0 | 35/90 | 64/90 | Single guess | 18/18 | 3/18 |
| Charset Normalizer 1.1.0 | 34/90 | 59/90 | 40/90 | 3/18 | 0/18 |
| chardet 7.7.0 | 56/90 | 81/90 | 62/90 | 1/18 | 1/18 |

Future admission rules need a fresh document holdout. The v2 holdout results
can inform development and serve as regressions for the ambiguity and CP852
cases.

### Independent Central European v3 cohort

[`central-europe-v3.json`](central-europe-v3.json) freezes eight works by
distinct authors. Each split contains two Czech and two Polish works. The
calibration set includes ethics, religious verse, a lecture and poetry. The
holdout contains prose, including the Czech translation by H. Jaroš and the
pinned Wikisource transcription of Božena Němcová. The repository records the
source revision, attribution, rights and SHA-256 for each edition. Obtain the
original sources separately under the cited terms.

Select the first 1,024-character window, starting on a 1,024-character
boundary after the first block of the Gutenberg body, with at least 16
non-ASCII letters and a strict round trip in every tested profile. The
Wikisource excerpt uses the first matching plain prose window on a
256-character boundary in the pinned raw revision. Selection used the
independent encoders only. Code page detection results played no part in
selecting excerpts or assigning splits.

Each edition contributes four conditions in UTF-8, Windows-1250, ISO-8859-2,
CP852 and Mac Central European. They are a complete 96-character fragment,
the complete 1,024-character excerpt, and non-EOF prefixes of 256 and 768
bytes. This yields 80 samples from four works in each split. Multiple variants
or prefixes of one edition remain in its own split. The v3 cohort is independent
of v2. V2 can now serve as development evidence.

```sh
mkdir -p corpus-central-europe-inputs
for id in 68828 16843 27871 30407 34225 38459 34635; do
  curl --fail --silent --show-error --max-time 60 \
    --output "corpus-central-europe-inputs/pg${id}.txt" \
    "https://www.gutenberg.org/cache/epub/${id}/pg${id}.txt" || exit 1
done
curl --fail --silent --show-error --max-time 60 \
  --output corpus-central-europe-inputs/276581.wikitext \
  'https://cs.wikisource.org/w/index.php?oldid=276581&action=raw'
python3 experiments/encoding-detection/generate_documents.py \
  corpus-central-europe-inputs corpus-central-europe-v3 --central-europe
```

The corresponding `--binary-v3` controls create 28 samples per split from
four source groups. The calibration and holdout use independent text and
noise sources, NUL-delimited records, padding, and different executable or
container signatures. A new headerless indexed raster stresses the detector
with printable and high bytes. Each stream has 64-, 256-, and 768-byte
prefixes and a complete sample.

```sh
python3 experiments/encoding-detection/generate_controls.py corpus-controls-v3 --binary-v3
```

Use the frozen-evaluation commands above with the v3 paths and
`chardetng-policy-v2`. Pass `--policy central-europe-v2` to `qualify_policy.py`.
The second rule abstains when CP852 or Mac Central European decodes the
sample with fewer atypical symbols. V3 calibration admitted 24 exact results
from all four works and added no binary proposals. The prior CP852 mismatch
and the Mac Central European mismatch in the new calibration both became
abstentions.

The v3 holdout passed with the policy and thresholds frozen in `0fd24471`.
It added 12 exact and text-compatible results per profile. Each profile added
four complete samples and eight prefixes, spanning all four held-out works.
The guard also rejected a Windows-1250 proposal for the held-out Mac Central
European excerpt from *Divá Bára*. The deterministic baseline identified 16
exact profiles. The policy changed no deterministic result and added zero
incorrect proposals on 80 document samples and 28 binary controls.

| Source profile | Windows-1250 admitted | ISO-8859-2 admitted | Policy abstained |
| --- | ---: | ---: | ---: |
| Windows-1250 | 12 | 0 | 4 |
| ISO-8859-2 | 0 | 12 | 4 |
| CP852 | 0 | 0 | 16 |
| Mac Central European | 0 | 0 | 16 |
| UTF-8 | 0 | 0 | 16 |

| Unfiltered candidate | Exact top result | Text-compatible top result | Exact within first three ranks | Raw binary proposals | Raw UTF proposals on binary |
| --- | ---: | ---: | ---: | ---: | ---: |
| chardetng 1.0.0 | 47/80 | 48/80 | Single guess | 28/28 | 4/28 |
| Charset Normalizer 1.1.0 | 46/80 | 47/80 | 48/80 | 5/28 | 0/28 |
| chardet 7.7.0 | 79/80 | 80/80 | 80/80 | 8/28 | 2/28 |

The result qualifies this candidate for cost measurement and editor integration
tests. Auto still uses deterministic detection.
