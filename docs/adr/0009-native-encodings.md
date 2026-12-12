# ADR 0009: Portable native encodings with original byte spans

- Date: 2026-12-07
- Related requirements: EDIT-001, EDIT-008, EDIT-012, EDIT-022, ADDR-002,
  IO-001 through IO-006, SEARCH-001 and SEARCH-003.
- Tracking: [#169](https://github.com/stokaro/hiewbie/issues/169), with shared
  consumers in [#31](https://github.com/stokaro/hiewbie/issues/31),
  [#50](https://github.com/stokaro/hiewbie/issues/50),
  [#51](https://github.com/stokaro/hiewbie/issues/51),
  [#43](https://github.com/stokaro/hiewbie/issues/43), and
  [#97](https://github.com/stokaro/hiewbie/issues/97).

## Problem and audit

The existing seven-entry Text chooser combined view policies, two OEM maps,
Unicode modes, and optional HIEW XLT tables. A separate 117-ID Windows converter
provided Unicode-to-byte best-fit conversion for the historical Unicode display
workflow. Those IDs did not supply 117 strict bidirectional codecs. Reversing
its generated `windows.bin` would incorrectly treat fallback substitutions as
exact mappings, because the old generator discarded the original UCM precision.

Search, Strings, translated export, and the browser needed one portable source
of encoding identity, capabilities, and byte provenance. Unicode rendering must
not turn UTF-8 string indices or cell widths into file offsets. Selecting an
encoding must not change source bytes, modification time, dirty state, or undo
history.

## Decision and backend evaluation

Use original Rust Unicode wrappers, generated original UCM mapping data, and
one exact-pinned Rust library for explicitly named WHATWG variants. Keep the
legacy best-fit converter available only to its existing, separately identified
compatibility workflow. It is not the native strict encoder.

| Candidate | Observed coverage and limitation | Decision |
| --- | --- | --- |
| Rust scalar and UTF primitives | Exact UTF-8/16/32 serialization, checked scalar validity, explicit endian selection; no external mapping dataset | Use for strict ASCII, UTF-8, UTF-16LE/BE, UTF-32LE/BE, and BOM-negotiating modes |
| Pinned ICU UCM | Existing independently licensed source; preserves `|0` round trips and `|3` decode-only mappings when read from original records | Generate 85 SBCS and 10 stateless multibyte profiles, retaining exact source versions and checksums |
| `encoding_rs 0.8.44` | WHATWG codecs, GB18030-2022, ISO-2022-JP, and complex Big5 behavior; web labels are not exact aliases for every Windows/IANA variant; no UTF-32 or UTF-16 encoder | Use six explicitly named WHATWG profiles; do not delegate the entire catalog to its label resolver |
| `oem_cp` | Useful independent OEM reference but only a subset of the required catalog | Do not ship a second copy of the same OEM tables |
| Historical `encoding` / platform iconv / ICU4C | Additional maintenance, native deployment, or a duplicate conversion engine; unnecessary for audited mappings | Not runtime dependencies |
| CPython codecs | Independently implemented strict mappings with known vendor/version differences | Development oracle only; never needed by an installed application |

The runtime data is 1,638,940 bytes before linker/archive compression:
108,978 bytes of SBCS data and 1,529,962 bytes of multibyte data. A sorted
16-bit inverse index reuses each multibyte decoding record, avoiding a second
full scalar/byte record. Runtime lookup allocates no mapping tables. The
[measurement report](../encoding-benchmarks.md) distinguishes original lookup,
span-aware decoding, strict encoding, random-access reconstruction, and actual
native/WASM artifact size. Measurements describe this implementation and runner,
not unmeasured alternatives.

### Source and alias corrections

The generated [catalog](../../data/encodings/catalog.json) identifies each
original UCM by filename and SHA-256. All files come from ICU data revision
`6eac2f4d349d9f4a0825103bb41845d8e5ab7add`. The generator validates those hashes
before publishing artifacts. Every original header and the full repository
license remain in `data/encodings/` and release notices.

Independent comparisons identified misleading vendor names:

- Windows-21866 adds Belarusian letters to KOI8-U. It is not the canonical KOI8-U
  mapping; native KOI8-U uses the pinned `glibc-KOI8_U-2.3.3.ucm` observation.
- CP864's Arabic percent at byte `25` differs from the Windows/IBM variant's
  ASCII percent. Native CP864 uses `glibc-IBM864-2.3.3.ucm`.
- CP857 and CP869 use the standard undefined-byte repertoire, excluding vendor
  private-use additions.
- MacCyrillic's Euro and pre-Euro mappings are separate profiles. Other historic
  Mac/IBM/Windows snapshots retain their published differences; they are not
  silently normalized to the host's current converter.

All four corrected P0 maps above exactly match the independent CPython strict
oracle on every input byte and representable scalar. Other documented vendor
versions may differ. The [oracle report](../../data/encodings/oracle-differences.json)
contains counts, hashes over every difference, and bounded examples. The
comparison covers every mapped multibyte sequence, every standalone byte, and
every strict inverse scalar for available oracle profiles.

Shift_JIS and Windows-31J/CP932 are separate maps; JIS Roman yen/overline must not
be silently replaced by the Windows ASCII interpretation. EUC-KR and Windows-949
have separate repertoires. Big5, Windows-950, and WHATWG Big5-HKSCS remain distinct.
GBK permits only its one/two-byte sequences; GB18030-2022 additionally supports
four-byte sequences. The older ICU and Windows tables have explicit versioned
provenance. No system locale or converter determines runtime behavior.

## Registry and data flow

`EncodingId` exposes a stable canonical string. Its private index is only an
in-process lookup optimization and must not be persisted. Alias matching ignores
ASCII case, hyphens, underscores, and spaces; only explicit, unambiguous aliases
are accepted. OS-default aliases are intentionally absent.

The generated catalog has **109 selectable native profiles and 107 distinct
mappings**. Two generic BOM-negotiating modes are not additional mappings.
Aliases, Auto, As Is, and imported XLT files are not included in the count.
An exhaustive table identity check rejects duplicate generated decoders. A core
test gives every counted profile a distinct valid-decoding witness, ignoring
reverse precision flags and different error classifications. A different strict
inverse alone cannot inflate the count.

```mermaid
flowchart TD
    Catalog["Canonical registry and capabilities"] --> Unicode["Strict Unicode algorithms"]
    Catalog --> Tables["Pinned UCM maps"]
    Catalog --> WebCodecs["Pinned WHATWG codecs"]
    Unicode --> Spans["Source byte spans and status"]
    Tables --> Spans
    WebCodecs --> Spans
    Spans --> Consumers["Text, Search, Strings, export and Web"]
    XLT["User XLT input, output and case maps"] --> Console["Explicit console target"]
    Console --> Consumers
```

Capabilities are individual decode, strict encode, search, edit, and export
flags. ISO-2022-JP offers view, export, standalone strict encoding, and exact
decoded Text search. Search retains the original byte span across legal state
transitions. Its edit flag covers the checked patch workflow for replacement,
insertion, and deletion. The preview proves both decoder boundaries, shows
every replacement byte, and retains the interpretation of the untouched suffix.
Direct character entry remains available for stateless profiles. Exact native
search and ASCII semantic folding are distinct policies in the support report.

## Decoder and source ownership

A decoded unit owns an original nonempty `u64` byte range, inline UTF-8 text,
and status: valid, malformed, incomplete, BOM, conflicting BOM, or state control.
The inline text buffer holds the two Unicode scalars emitted by the exceptional
WHATWG Big5 mappings without allocating a `String` per source unit.

The incremental decoder consumes bounded contiguous chunks. It retains at most
eight source bytes plus codec state; callback output allows callers to avoid a
unit vector. Convenience collection and each feed step have explicit 65,536
input/output budgets. Unconsumed input is reported to the caller. Offset
arithmetic is checked before a range can exceed `u64`.

Malformed and incomplete source bytes remain visible through their spans and
are never rewritten. UCM `|3` mappings decode but do not enter the strict inverse.
`|1`, `|2`, and `|4` are excluded from implicit encoding. Undefined bytes are
stored as undefined, not as U+FFFD in the mapping data. PC control-glyph emulation
is a presentation policy separate from the character mapping.

ISO-2022 designation/control bytes own units even when they emit no text. A
checkpoint includes the current codec state and pending prefix. Callers must
keep checkpoint identity tied to the document generation and active encoding.
Terminal controls, bidi controls, zero-width text, and wide graphemes require
safe frontend presentation without changing these original byte spans.

### Unicode and BOM policy

Auto checks the four-byte UTF-32 signatures before their two-byte UTF-16 prefixes.
Explicit LE/BE modes always keep their selected byte order. A conflicting leading
marker is diagnosed; it cannot switch an explicit mode silently. BOM units retain
their bytes and U+FEFF. Generic UTF-16 and UTF-32 negotiate a leading marker and use
big endian when it is absent, independently of the host CPU.

Strict encoding adds no marker unless `BomPolicy::Add` is requested. It does not
remove an explicitly supplied U+FEFF. Editing must resolve a generic mode against
the document marker before serializing replacement bytes. Valid non-BMP UTF-16
uses a four-byte source span; lone surrogates, invalid UTF-32 scalars, unaligned
starts, and trailing code units retain explicit error spans.

### Random access and cancellation

`decoder_at` uses bounded look-behind: zero for SBCS, at most three preceding
bytes for UTF-8, and code-unit-aware UTF-16/32 recovery. Stateless CJK recovery
uses a known safe reset byte or an earlier checkpoint. The generated-map tests
prove NUL, CR, LF, and space never occur as trail bytes. ISO-2022 recovery uses a
verified designation or a saved state.

A context probe reads at most 65,536 bytes. When it cannot prove the state at
the requested offset, `index_decoder_step` resumes from the nearest retained
state or starts at the beginning of the document. Each step reads at most
65,536 bytes and publishes a checkpoint only after it finishes successfully.
Text navigation, Search, Strings, and UTF-8 export share those checkpoints.
Cancellation keeps completed steps available, and Text can show raw bytes at
the requested offset while the context is still unproven.

Each document retains up to 256 recently used checkpoints in memory. A cache
entry holds the canonical profile, decoder offset, alignment, resolved byte
order, pending bytes, and codec state. A document generation change retires
the entries. Replacement documents begin with an empty cache. The cache uses
the active decoder and catalog implementation and has no serialized backing
store. [Native and WASM measurements](../encoding-benchmarks.md#shared-decoder-checkpoint-navigation)
cover continuous runs without reset points and seeks above 4 GiB and near 1 TiB.

## Strict writes and shared consumers

`encode` either returns exact bytes or a located unmappable/non-round-trip error.
There is no default question mark, transliteration, normalization, or whole-file
transcode on selection. A native character write uses the existing checked
single-transaction document command and remains reversible. Search encodes the
query through the same ID and checks original source boundaries. Strings and
translated UTF-8 block export reuse streaming decoding and physical source spans.
Raw export retains its existing byte-exact behavior.

Optional HIEW XLT remains a separate byte-to-byte compatibility model, including
its independent input and case maps. Its output bytes use an explicit configured
SBCS console target instead of always assuming CP437. No original `hiew.xlt`,
proprietary mapping table, or derivative HIEW test data is redistributed.

## Detection scope and remaining qualification

The detector starts with bounded deterministic evidence: Unicode BOM, strict UTF-8,
conservative no-BOM UTF-16/32 structure, a binary gate, ASCII-compatible ambiguity,
and Unknown. Manual selection wins. A selected text region may be interpreted
separately from a binary container; a file's magic bytes are not proof that all
embedded regions are nontext.

After deterministic abstention, Auto can propose Windows-1250 or ISO-8859-2
using the qualified native validation rule. Explicit detection can inspect a
marked range with its own end boundary. [ADR 0010](0010-bounded-encoding-detection.md)
records the resource bounds, independent holdout, supported automatic profiles,
and abstention policy. The report presents evidence without a confidence score.

The original issue remains an umbrella for full platform qualification,
context-preserving stateful editing ([#288](https://github.com/stokaro/hiewbie/issues/288)),
shared sparse checkpoints ([#289](https://github.com/stokaro/hiewbie/issues/289)),
statistical-detector evidence ([#290](https://github.com/stokaro/hiewbie/issues/290)),
and measured allocation profiling. The browser's Text character entry uses
the shared edit transaction for editable source profiles
([#316](https://github.com/stokaro/hiewbie/issues/316)). Catalog capabilities
describe the engine. Frontend controls and evidence are recorded in the
[compatibility ledger](../compatibility-status.md). Local portable
core tests and a WASM build do not establish native macOS/Windows/FreeBSD runtime
evidence. The support matrix and PR verification record must name checks actually
run rather than promoting these remaining requirements to complete.

## Reproduction and primary references

See the [generated support matrix](../encoding-support.md) for regeneration and
independent comparison commands. Parser tests exercise precision separation,
conflicts, invalid scalars, unsupported multi-scalar records, prefix-free tables,
and exact three-byte EUC mappings. Core tests exhaustively check table inverses,
undefined bytes, unique IDs/aliases, mapping-count witnesses, and known-answer
Unicode/OEM/CJK/EBCDIC examples. The shared consumer corpus covers chunk splits,
large offsets, original-byte spans, and side-effect-free inspection.

The [portable known-answer fixture](../../tests/fixtures/native_encoding_golden.rs)
specifies expected bytes for every selectable profile and checks text, status,
and source spans at every possible chunk split. For each profile it also checks
incremental Search and Strings spans, selected-range UTF-8 export, and the
advertised edit route through one exact replacement and Undo. The native
integration test and the WebAssembly replay execute the same fixture. Both
FreeBSD guest qualifiers run that integration test and the encoding consumer
suite.

At `65fb37d5`, both FreeBSD 14.5 guests printed the 121-vector success marker
and passed all 20 encoding tests and six consumer tests. The identical corpus
also passed the hosted Node WebAssembly replay at that revision.
[FreeBSD x86-64](https://github.com/stokaro/hiewbie/actions/runs/48987270035/job/150673530007)
· [FreeBSD ARM64](https://github.com/stokaro/hiewbie/actions/runs/48987270035/job/150673530282)
· [Node WebAssembly](https://github.com/stokaro/hiewbie/actions/runs/48987270010).

The PR workflow for `acc5163d` passed the workspace gate that runs the same
integration corpus on native x86-64 and ARM64 macOS, GNU Linux, and Windows.
That result covers the workspace test step. The workflow's separate terminal
and packaging steps qualify different behavior.
[Native CI matrix](https://github.com/stokaro/hiewbie/actions/runs/48989578132).

- [ICU UCM format and precision](https://unicode-org.github.io/icu/userguide/conversion/data.html)
- [Pinned ICU data](https://github.com/unicode-org/icu-data/tree/6eac2f4d349d9f4a0825103bb41845d8e5ab7add/charset/data/ucm)
- [Pinned encoding_rs source](https://github.com/hsivonen/encoding_rs/tree/8e8556af3cf976392b993a9dbe07456a5ef58469)
- [WHATWG Encoding Standard](https://encoding.spec.whatwg.org/)
- [Unicode BOM and UTF FAQ](https://www.unicode.org/faq/utf_bom.html)
- [IANA Character Sets](https://www.iana.org/assignments/character-sets)
