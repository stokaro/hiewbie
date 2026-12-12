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

The generator takes fixed excerpts from the edition bodies and normalizes CRLF
to LF. It leaves spelling and characters intact. Python's standard codecs must
round-trip each complete excerpt, including the OEM, Mac, EBCDIC, CJK, and
stateful encodings. Each profile has a 96-character complete fragment, the
1,024-character complete excerpt, and a 256-byte non-EOF sample cut from the
encoded excerpt. A sample's `exact_profile` records the independent encoder's
identity. A compatible result needs to produce the same text through the
native decoder using the referenced UTF-8 text and the sample's actual EOF
status. Keep ASCII ambiguity and indistinguishable byte representations visible
when reporting results. Count source documents alongside sample counts.

This seed covers one archive and a limited range of genres. It is suitable for
exercising the evaluation pipeline. Release gates also need broader independent
text and binary sources, longer samples, and evidence for families absent from
this cohort, including Korean text.
