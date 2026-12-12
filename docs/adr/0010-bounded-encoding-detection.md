# ADR 0010: Bounded encoding detection with abstention

- Status: Accepted for Windows-1250 and ISO-8859-2
- Tracking: [#290](https://github.com/stokaro/hiewbie/issues/290)
- Base contract: [ADR 0009](0009-native-encodings.md)

## Evidence order

The selected Text profile has precedence. Auto may interpret evidence from the
current document prefix. An explicit detection command may examine a selected
physical range and show a result before the user changes its profile. A range
inside a container has its own sample and end boundary.

The shared deterministic detector supplies the first decision. A BOM identifies
the encoding and can also report malformed content. A binary signature or
control-byte pattern blocks an automatic legacy guess for that sample. Existing
UTF-8 and UTF-16/32 evidence remains authoritative. ASCII-compatible input
retains its ambiguity. A statistical candidate may run on a sufficiently large
unresolved sample. It may return an eligible profile or abstain.

Eligible profiles use exact identities in the native catalog. Record which
candidate labels identify a single profile, which identify a compatible family,
and which have no supported mapping. Use the independent evaluation to qualify
each eligible profile for Auto. Report manual decoder availability separately.

## Scope and resource bounds

Native and browser use the same decision function. Benchmark candidates on the
same bounded input, including a partial final unit at the sampling boundary.
Auto retains the existing frontend read budget while the core enforces its
64 KiB sample ceiling. A candidate must fit within explicit memory and elapsed
work budgets measured on the production native and WASM builds. Keep network
access and platform-specific detection services outside the runtime.

A result carries the document revision, the physical sample range, and the
profile selection active when detection began. An edit, file change, canceled
request, or later manual profile selection retires the outstanding result.
Neither sampling nor presenting a guess may change file bytes, cursor position,
dirty state, history, or timestamps.

## Candidate inputs

The evaluation starts with these published artifacts. Their identities come
from the registry files and, for the Rust crates, the packaged VCS records.
The package licenses describe the code. Review model and reference-data
provenance and the locked dependency tree before choosing a runtime dependency.

| Candidate | Source revision | Registry artifact SHA-256 | Initial role |
| --- | --- | --- | --- |
| [chardetng 1.0.0](https://docs.rs/crate/chardetng/1.0.0) | `4a53a99e07e418ceb91e0049580e6bbcb2df0591` | `13de944a44b5064ee5d3a5ceccc49a41bfec50f2580e66f82e87703acdb88b53` | Evaluate the Rust library without optional multithreading. Its manifest declares Rust 1.40 and an Apache-2.0 or MIT license. |
| [charset-normalizer-rs 1.1.0](https://docs.rs/crate/charset-normalizer-rs/1.1.0) | `1bcded52e1791e12f57d3cae6758bbc4718ae038` | `2f222a8380768a3f6cd3fb0a77f710e6e08113c815399b8609d1f1d18db40640` | Compare the MIT-licensed byte-input library with CLI and performance features disabled. The published manifest has no minimum Rust declaration. |
| [chardet 7.7.0](https://github.com/chardet/chardet/releases/tag/7.7.0) | `7a87294fc93a72ef82d4ab1ef18d35e3abf061e7` | `0ba38a05201b0abf7570c12d8af45c30b2af835bd5cc52bfc7105082eda82c1e` | Compare the source distribution as a Python 3.10+ development baseline. The project identifies the rewrite as 0BSD. |

An initial native chardetng run used its single-guess API on the exact
calibration and synthetic control windows, with no TLD hint and with UTF-8
and ISO-2022-JP enabled. It returned an encoding on all six binary controls.
It also returned the same label for the two Shift JIS profiles and another
shared label for the two Big5 profiles. Evaluate this candidate behind the
shared evidence and native decoding checks. Report exact and compatible
mapping outcomes separately. A raw guess alone supplies no abstention policy.

The checked chardetng archive marks its generated `src/data.rs` tables CC0.
The author's [technical report](https://hsivonen.fi/chardetng/) describes how
Wikipedia dumps supplied character-pair frequencies and how the training tool
maps modern orthography to legacy encodings. The report also documents reuse
of its Wikipedia data for the upstream accuracy estimate. The hiewbie corpus
uses separately sourced documents to evaluate the detector. The pinned
charset-normalizer-rs source contains letter-frequency orderings in
`src/assets.rs`. The archive identifies the software license and leaves the
source documents for those orderings unspecified. The chardet 7.7.0 source
distribution identifies CulturaX, MADLAD-400, and Wikipedia as text sources
for its model and includes the training pipeline. The comparison records use
the published candidates as development tools.

## Evaluation and acceptance

Freeze the corpus and its split before tuning. Record the original document
identity, immutable source revision, redistribution license, independent encoder
or source label, eligible compatible profiles, sampling condition, and expected
category. Keep all versions, encodings, and fragments from one document in the
same split. Keep random or compressed derivatives with their source group.

The [synthetic control generator](../../experiments/encoding-detection/generate_controls.py)
produces byte-exact inputs for Unicode boundaries, padding, random bytes,
compression, and text inside a binary. These samples have their own control
split. Measure classification accuracy on independently sourced documents.

The [first document cohort](../../experiments/encoding-detection/README.md)
pins twelve public-domain editions by content hash, with distinct editions and
authors assigned to calibration and holdout. Its generator records independent
codec identities, complete and sample-limited byte ranges, and reference text.

An initial check of the first 128 KiB of each UD 2.19 test file found document
markers in English EWT and Czech CAC. Russian GSD, Chinese GSD, and Korean GSD
had no document markers in the inspected prefixes. Japanese GSD marked each
inspected sentence as a new document. Use verified original document identity
for corpus grouping. A sentence ID alone cannot establish that identity.
[Universal Dependencies releases](https://universaldependencies.org/#download)

Evaluate the current deterministic detector and each pinned candidate using
identical samples. Report exact-profile accuracy, compatible-profile accuracy,
abstention, and confusion by family. Report binary false positives separately,
including Unicode guesses, and report both short and sample-limited text.
Use calibration documents to choose the abstention policy. Freeze the policy
before the held-out run. Any confidence shown to the user needs a measured
relationship to held-out correctness.

The report must include corpus membership, candidate revisions and licenses,
native and WASM measurements, and reproduction commands. Set the thresholds
for coverage and false positives from the deterministic baseline and the
calibration results. A candidate that misses those thresholds remains out of
Auto. Record that result and retain deterministic detection.

## First v2 qualification policy

`central-europe-v1` evaluates the pinned chardetng candidate against both v2
splits before any adoption. On calibration the candidate identified Windows-1250
and ISO-8859-2 on four native abstentions from two editions per profile, using
inputs of at least 256 bytes. Windows-1251 had mismatches and the WHATWG CJK
labels identified compatible representations without exact profile coverage.
The binary calibration controls also produced unsupported raw guesses after
deterministic abstention. The first experiment therefore admits only the two
exact profile names supported by this calibration evidence.

1. Run the existing deterministic detector on the same contiguous sample, with
   its actual end flag. Run chardetng only when the evidence is `Unknown` and
   the sample contains 256 to 65,536 bytes.
2. Recognize Windows-1250 and ISO-8859-2 by their canonical names. Validate
   each byte through that native single-byte profile. Reject undefined bytes
   and decoded controls other than CR, LF and tab.
3. Require at least one byte that decodes differently in the other eligible
   profile. An indistinguishable pair yields abstention. Other families remain
   manual under this policy. The report records the admission reason and
   carries no numeric confidence.

Qualification uses all 99 document samples and all 18 binary samples in each
v2 split. On both calibration and holdout every admitted document sample must
match its exact source profile and independent decoded text. Each eligible
profile must contribute exact admissions from at least two distinct source
documents, including at least one complete sample and one prefix. No binary
sample may receive an extra proposal from this policy. The deterministic
result must remain unchanged across the joined reports. Preserve all reasons
for abstention and keep compatible-only outcomes separately visible. A passing
policy still requires native and browser cost measurements, product wiring,
and revision and file-state integration tests before adoption.

The frozen policy failed v2 holdout coverage for both profiles and incorrectly
admitted a CP852 prefix as Windows-1250. The holdout recorded zero additional
binary proposals. The first policy stayed out of Auto. Further admission
experiments require a new independent holdout. [Detailed measurements](../../experiments/encoding-detection/README.md#frozen-central-european-admission-policy)

## Second qualification policy

`central-europe-v2` retains the v1 bounds, deterministic precedence, profile
choices, byte validation, and Windows-1250 versus ISO-8859-2 distinction. It
adds a comparison with the native CP852 and Mac Central European decoders.
V3 calibration reproduced a Mac Central European sample identified as
Windows-1250, alongside the CP852 failure already observed in v2.

Count decoded non-ASCII symbols other than letters, a fixed list of prose
punctuation, the nonbreaking space and the soft hyphen. If the admitted
candidate has any such symbols, check both alternative profiles over the same
sample. Abstain if either alternative decodes every byte without a disallowed
control and produces fewer such symbols. The resulting evidence can veto a
proposal. Only the original two exact labels can be proposed.

Freeze this rule against the new v3 splits. Each has 80 document samples from
four works with disjoint authors and 28 binary inputs from distinct source
groups. The same coverage gate requires at least two document sources per
profile, each profile represented among the complete samples and prefixes,
and zero added incorrect document or binary proposals. The earlier v2 reports
remain separate regression evidence. A passing result still requires native
and browser cost measurements and editor integration checks before adoption.

The rule passed both v3 gates. On holdout it added 24 exact, text-compatible
proposals from all four document sources and zero incorrect document or binary
proposals. [Detailed measurements](../../experiments/encoding-detection/README.md#independent-central-european-v3-cohort)

The [release cost measurements](../encoding-benchmarks.md#statistical-detection-admission-costs)
cover macOS arm64 and a Chrome worker, with samples up to 64 KiB. No measured
decision requested heap allocation. The longest observed p95 was 6.403 ms
on macOS and 5.207 ms in Chrome.

## Runtime integration

Native and browser Auto admit the qualified rule on the first 4 KiB of the
current logical document. Native retains its existing eight-byte layout
lookahead outside that sample. Browsing reuses the result for that revision.
An active Text edit keeps its initial decoder. A manual selection stays active
until explicitly changed.

Native F7 in the Text encoding picker inspects the marked block, or the file
prefix if no fixed block is marked. The browser's Text presentation panel offers
Detect file and Detect selection. Explicit inspection reads up to 64 KiB from
one scope and reports the range, sampled byte count, whether it reached the end,
and the reason for an encoding proposal or abstention. The result is bound to the
revision, scope, and active profile. It is advisory, so changing the profile
still requires the ordinary picker action. These controls are hiewbie additions.

The statistical policy covers Windows-1250 and ISO-8859-2. Other Western and
Central European pages, Cyrillic, DOS/OEM, Mac, EBCDIC and East Asian or stateful
legacy encodings remain manual. Unicode structural evidence retains precedence.
See the [manual catalog](../encoding-support.md) for codec availability and the
[dependency inventory](../dependencies.md#statistical-text-detection) for the
runtime graph and license notices.
