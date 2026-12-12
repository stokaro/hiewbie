#!/usr/bin/env python3
"""Build a pinned document corpus for encoding detection evaluation."""

import argparse
import codecs
import hashlib
import json
import re
from pathlib import Path


SPEC = Path(__file__).with_name("gutenberg-v1.json")
KOREAN_SPEC = Path(__file__).with_name("korean-wikisource-v1.json")
CENTRAL_EUROPE_SPEC = Path(__file__).with_name("central-europe-v3.json")
START = "*** START OF THE PROJECT GUTENBERG EBOOK "
END = "*** END OF THE PROJECT GUTENBERG EBOOK "
WINDOW = 1024
SHORT = 96
SAMPLE_LIMIT = 256

PROFILES = {
    "en": {
        "ibm037": "cp037", "ibm500": "cp500", "mac-roman": "mac_roman", "windows-1252": "cp1252",
    },
    "cs": {
        "windows-1250": "cp1250", "cp852": "cp852", "iso-8859-2": "iso8859_2",
        "mac-centraleurope": "mac_latin2",
    },
    "pl": {
        "windows-1250": "cp1250", "cp852": "cp852", "iso-8859-2": "iso8859_2",
        "mac-centraleurope": "mac_latin2",
    },
    "ru": {
        "windows-1251": "cp1251", "cp866": "cp866", "koi8-r": "koi8_r", "mac-cyrillic": "mac_cyrillic",
    },
    "ja": {
        "shift-jis": "shift_jis", "windows-932": "cp932", "euc-jp": "euc_jp",
        "whatwg-iso-2022-jp": "iso2022_jp",
    },
    "zh": {"big5": "big5", "windows-950": "cp950", "gbk": "gbk"},
    "ko": {"euc-kr": "euc_kr", "windows-949": "cp949", "johab": "johab"},
}


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def source_excerpt(book, inputs):
    book_id = book["book_id"]
    data = (inputs / f"pg{book_id}.txt").read_bytes()
    if sha256(data) != book["source_sha256"]:
        raise ValueError(f"Gutenberg {book_id}: source bytes differ from the pinned edition")

    lines = data.decode("utf-8-sig").replace("\r\n", "\n").split("\n")
    starts = [index for index, line in enumerate(lines) if line.startswith(START)]
    ends = [index for index, line in enumerate(lines) if line.startswith(END)]
    if len(starts) != 1 or len(ends) != 1 or starts[0] >= ends[0]:
        raise ValueError(f"Gutenberg {book_id}: expected one ordered pair of body markers")

    body = "\n".join(lines[starts[0] + 1:ends[0]]).strip("\n")
    start = book["start_character"]
    excerpt = body[start:start + WINDOW]
    if len(excerpt) != WINDOW:
        raise ValueError(f"Gutenberg {book_id}: excerpt exceeds the document body")
    return excerpt


def korean_excerpt(book, inputs):
    revision = book["revision"]
    data = (inputs / f"{revision}.wikitext").read_bytes()
    if sha256(data) != book["source_sha256"]:
        raise ValueError(f"Wikisource {revision}: source bytes differ from the pinned revision")
    text = data.decode("utf-8").replace("\r\n", "\n")
    poems = re.findall(r"<poem(?: [^>]*)?>\n(.*?)\n</poem>", text, re.DOTALL)
    if len(poems) != 1 or len(poems[0]) != book["body_characters"]:
        raise ValueError(f"Wikisource {revision}: expected one poem of the pinned length")
    if any(character in poems[0] for character in "<>[]{}&"):
        raise ValueError(f"Wikisource {revision}: unexpected markup in the poem")
    return poems[0]


def wikisource_prose_excerpt(book, inputs):
    revision = book["revision"]
    data = (inputs / f"{revision}.wikitext").read_bytes()
    if sha256(data) != book["source_sha256"]:
        raise ValueError(f"Wikisource {revision}: source bytes differ from the pinned revision")
    start = book["start_character"]
    excerpt = data.decode("utf-8")[start:start + WINDOW]
    if len(excerpt) != WINDOW or any(character in excerpt for character in "{}<>[]&"):
        raise ValueError(f"Wikisource {revision}: expected a plain prose excerpt of the pinned length")
    return excerpt


def documents(spec, inputs, korean_inputs):
    for book in spec["documents"]:
        if "book_id" in book:
            book_id = book["book_id"]
            yield (f"gutenberg-{book_id}", f"https://www.gutenberg.org/ebooks/{book_id}",
                   spec["rights"], book, source_excerpt(book, inputs))
        else:
            revision = book["revision"]
            yield (f"cs-wikisource-{revision}", f"https://cs.wikisource.org/w/index.php?oldid={revision}",
                   book["rights"], book, wikisource_prose_excerpt(book, inputs))
    if korean_inputs is not None:
        korean = json.loads(KOREAN_SPEC.read_text(encoding="utf-8"))
        for book in korean["documents"]:
            revision = book["revision"]
            yield (f"ko-wikisource-{revision}", f"https://ko.wikisource.org/w/index.php?oldid={revision}",
                   korean["rights"], book, korean_excerpt(book, korean_inputs))


def encode(text, codec):
    data = text.encode(codec)
    if data.decode(codec) != text:
        raise ValueError(f"{codec}: the independent codec did not round-trip the source")
    return data


def samples(book, text, prefixes):
    encoders = {"utf-8": "utf-8", **PROFILES[book["language"]]}
    for profile, codec in encoders.items():
        data = encode(text, codec)
        short = encode(text[:SHORT], codec)
        yield profile, codec, "short", short, text[:SHORT], True
        yield profile, codec, "excerpt", data, text, True
        for condition, limit in prefixes:
            limited = data[:limit]
            if len(limited) == len(data):
                raise ValueError(f"{codec}: the {condition} window must end before the source")
            partial_text = codecs.getincrementaldecoder(codec)().decode(limited, final=False)
            yield profile, codec, condition, limited, partial_text, False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path, help="directory containing the pinned source files")
    parser.add_argument("output", type=Path, help="directory to create for the corpus")
    cohort_choice = parser.add_mutually_exclusive_group()
    cohort_choice.add_argument("--korean", type=Path, help="add the pinned Korean Wikisource revisions")
    cohort_choice.add_argument("--central-europe", action="store_true", help="use the independent Central European v3 cohort")
    args = parser.parse_args()
    spec_path = CENTRAL_EUROPE_SPEC if args.central_europe else SPEC
    spec = json.loads(spec_path.read_text(encoding="utf-8"))
    cohort = list(documents(spec, args.inputs, args.korean))
    if len({group for group, *_ in cohort}) != len(cohort):
        raise ValueError("a document may occur only once in the frozen split")

    args.output.mkdir()
    records = []
    prefixes = [("limited", SAMPLE_LIMIT)]
    if args.central_europe:
        prefixes.append(("long-prefix", 768))
    for group, source, rights, book, excerpt in cohort:
        for condition, reference in (("excerpt", excerpt), ("short", excerpt[:SHORT])):
            (args.output / f"{group}-{condition}.utf8").write_bytes(reference.encode("utf-8"))

        for profile, codec, condition, data, reference, complete in samples(book, excerpt, prefixes):
            sample_id = f"{group}-{profile}-{condition}"
            file_name = f"{sample_id}.bin"
            (args.output / file_name).write_bytes(data)
            utf8 = reference.encode("utf-8")
            reference_file = f"{group}-{condition}.utf8"
            if not complete:
                reference_file = f"{sample_id}.utf8"
                (args.output / reference_file).write_bytes(utf8)
            # ISO-2022-JP has seven-bit bytes even when its decoded text is Japanese.
            is_ascii_text = data.isascii() and data == utf8
            records.append({
                "id": sample_id,
                "source_group": group,
                "split": book["split"],
                "language": book["language"],
                "source": source,
                "source_sha256": book["source_sha256"],
                "license": rights,
                "file": file_name,
                "bytes": len(data),
                "sha256": sha256(data),
                "condition": condition,
                "complete_sample": complete,
                "expected_class": "ambiguous" if is_ascii_text else "text",
                "exact_profile": profile,
                "reference_encoder": codec,
                "reference_utf8_file": reference_file,
                "reference_utf8_sha256": sha256(utf8),
            })

    corpus = spec["corpus"] if args.korean is None else "hiewbie-document-seed-v2"
    manifest = {"schema": 1, "corpus": corpus, "samples": records}
    (args.output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
