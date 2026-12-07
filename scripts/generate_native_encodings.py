#!/usr/bin/env python3
"""Generate strict native mappings from pinned ICU UCM sources; no runtime downloads.

Usage: python3 scripts/generate_native_encodings.py UCM_DIRECTORY [--check]
The catalog's source_revision identifies the only accepted dataset. The manifest
records the SHA-256 of every byte-for-byte source, not a reversed best-fit table.
"""

import argparse
import hashlib
import json
import re
import struct
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CONFIG = ROOT / "data/encodings/catalog.json"
OUTPUT = ROOT / "crates/hiewbie-core/src/encoding"
UNDEFINED = 0xFFFFFFFF
DECODE_ONLY = 0x80000000
SBCS_STRIDE = 1282
MAPPING = re.compile(r"<U([0-9A-Fa-f]+)>\s+((?:\\x[0-9A-Fa-f]{2})+)\s+\|([0-4])(?:\s|$)")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read_ucm(path, multibyte=False):
    """Keep |0 for exact inversion and |3 for decode only; reject other structure."""
    raw = path.read_bytes()
    text = raw.decode("latin-1")
    header = text.split("CHARMAP", 1)[0]
    maximum = re.search(r"^<mb_cur_max>\s+(\d+)", header, re.MULTILINE)
    minimum = re.search(r"^<mb_cur_min>\s+(\d+)", header, re.MULTILINE)
    kind = re.search(r'^<uconv_class>\s+"([^"\n]+)"', header, re.MULTILINE)
    if not maximum or not minimum or not kind:
        raise ValueError(f"missing converter metadata in {path}")
    maximum = int(maximum[1])
    if not multibyte and (maximum != 1 or minimum[1] != "1" or kind[1] != "SBCS"):
        raise ValueError(f"{path} is not SBCS")
    if multibyte and (maximum not in (2, 3) or kind[1] not in ("MBCS", "DBCS")):
        raise ValueError(f"{path} is not a supported stateless 2/3-byte mapping")
    decode, encode = {}, {}
    ignored = {str(flag): 0 for flag in (1, 2, 4)}
    in_map = False
    for number, line in enumerate(text.splitlines(), 1):
        if line.strip() == "CHARMAP":
            in_map = True
            continue
        if line.strip() == "END CHARMAP":
            in_map = False
        if not in_map or not line.lstrip().startswith("<U"):
            continue
        match = MAPPING.match(line.strip())
        if not match:
            raise ValueError(f"unsupported mapping record {path}:{number}: {line}")
        scalar = int(match[1], 16)
        octets = bytes.fromhex(match[2].replace("\\x", ""))
        flag = int(match[3])
        if scalar > 0x10FFFF or 0xD800 <= scalar <= 0xDFFF:
            raise ValueError(f"invalid Unicode scalar {path}:{number}")
        if flag in (1, 2, 4):
            ignored[str(flag)] += 1
            continue
        if not 1 <= len(octets) <= maximum:
            raise ValueError(f"invalid byte count {path}:{number}")
        entry = scalar | (DECODE_ONLY if flag == 3 else 0)
        if octets in decode and decode[octets] != entry:
            raise ValueError(f"conflicting decode mapping {path}:{number}")
        decode[octets] = entry
        if flag == 0:
            if scalar in encode and encode[scalar] != octets:
                raise ValueError(f"conflicting exact inverse {path}:{number}")
            encode[scalar] = octets
    if not decode or len(decode) >= 65536:
        raise ValueError(f"unsupported mapping count in {path}: {len(decode)}")
    for octets in decode:
        if any(octets[:length] in decode for length in range(1, len(octets))):
            raise ValueError(f"non-prefix-free stateless mapping in {path}")
    for scalar, octets in encode.items():
        if decode[octets] != scalar:
            raise ValueError(f"non-roundtrip |0 entry in {path}")
    return raw, header, maximum, decode, encode, ignored


def key(octets):
    return len(octets) << 24 | int.from_bytes(octets, "big")


def pack_single(decode, encode):
    cells = [decode.get(bytes([byte]), UNDEFINED) for byte in range(256)]
    inverse = bytes(encode[scalar][0] for scalar in sorted(encode))
    return struct.pack("<256IH", *cells, len(inverse)) + inverse.ljust(256, b"\0")


def normalize(name):
    return name.lower().replace("-", "").replace("_", "").replace(" ", "")


def builtins():
    unicode_source = "Unicode scalar algorithms; RFC 3629 and Unicode encoding forms; explicit endian and BOM policy"
    result = []
    for id, name, aliases, backend in [
        ("ascii", "ASCII (strict)", ["us-ascii", "20127", "cp20127"], "Ascii"),
        ("utf-8", "UTF-8", ["utf8", "65001", "cp65001"], "Utf8"),
        ("utf-16le", "UTF-16LE", ["1200", "cp1200"], "Utf16Le"),
        ("utf-16be", "UTF-16BE", ["1201", "cp1201"], "Utf16Be"),
        ("utf-16", "UTF-16 (BOM; BE without BOM)", ["utf16"], "Utf16Bom"),
        ("utf-32le", "UTF-32LE", ["12000", "cp12000"], "Utf32Le"),
        ("utf-32be", "UTF-32BE", ["12001", "cp12001"], "Utf32Be"),
        ("utf-32", "UTF-32 (BOM; BE without BOM)", ["utf32"], "Utf32Bom"),
    ]:
        result.append(dict(id=id, name=name, aliases=aliases, family="Unicode", backend=backend,
                           provenance=unicode_source, capabilities="REVERSIBLE", bom_policy=id in ("utf-16", "utf-32")))
    return result


def web_profiles():
    result = []
    for id, name, aliases, backend in [
        ("whatwg-shift-jis", "Shift_JIS (WHATWG)", ["web-shift-jis"], "shift_jis"),
        ("whatwg-euc-jp", "EUC-JP (WHATWG)", ["web-euc-jp"], "euc-jp"),
        ("whatwg-iso-2022-jp", "ISO-2022-JP (WHATWG; view-only)", ["iso-2022-jp"], "iso-2022-jp"),
        ("whatwg-gb18030-2022", "GB18030-2022 (WHATWG)", ["gb18030", "gb18030-2022"], "gb18030"),
        ("whatwg-big5", "Big5-HKSCS (WHATWG)", ["web-big5"], "big5"),
        ("whatwg-euc-kr", "EUC-KR / UHC (WHATWG)", ["web-euc-kr"], "euc-kr"),
    ]:
        result.append(dict(id=id, name=name, aliases=aliases, family="EastAsian",
                           backend=f'EncodingRs({json.dumps(backend)})',
                           provenance="encoding_rs 0.8.44; WHATWG Encoding indexes; (MIT OR Apache-2.0) AND BSD-3-Clause",
                           capabilities="STATEFUL" if backend == "iso-2022-jp" else "REVERSIBLE", bom_policy=False))
    return result


def render_catalog(profiles, unique_count):
    result = ["// Generated by scripts/generate_native_encodings.py; do not edit.",
              f"pub const UNIQUE_MAPPING_COUNT: usize = {unique_count};", "#[rustfmt::skip]", "static PROFILES: &[EncodingProfile] = &["]
    for index, profile in enumerate(profiles):
        aliases = ", ".join(json.dumps(alias) for alias in profile["aliases"])
        result.extend([
            "    EncodingProfile {",
            f'        id: EncodingId::new({json.dumps(profile["id"])}, {index}),',
            f'        name: {json.dumps(profile["name"])},',
            f"        aliases: &[{aliases}],",
            f'        family: EncodingFamily::{profile["family"]},',
            f'        backend: CodecBackend::{profile["backend"]},',
            f'        capabilities: EncodingCapabilities::{profile["capabilities"]},',
            f'        provenance: {json.dumps(profile["provenance"])},',
            "    },",
        ])
    result.append("];\n")
    return "\n".join(result).encode()


def render_matrix(profiles, manifest, unique_count):
    result = ["# Native encoding support matrix", "",
        "Generated by `scripts/generate_native_encodings.py`; edit the source catalog and regenerate.", "",
        f"Catalog schema **1**: **{len(profiles)} selectable native profiles**, **{unique_count} distinct mappings**.",
        "Aliases and the two BOM-negotiating modes are not counted as additional mappings.",
        "Raw / As Is, Auto, and user XLT are separate view policies.", "",
        "Capabilities describe the shared codec contract. Search means strict query encoding with explicit byte boundaries;",
        "it does not imply Unicode full case folding. Edit means representable scalars can be encoded exactly;",
        "undefined and unrepresentable values fail without substitutions. ISO-2022-JP is view/export-only in the editor",
        "until context-preserving search and patch semantics are implemented. The standalone strict encoder is available.", "",
        "Generated UCM profiles use only `|0` for strict encoding. `|3` entries decode but do not enter the strict inverse.",
        "`|1`, `|2`, and `|4` never become implicit substitutions or best-fit encodings.",
        "The exact pinned source, source SHA-256, decode-only counts, and skipped flags are recorded in",
        "[`manifest.json`](../data/encodings/manifest.json). The independent CPython comparison and intentional source-variant",
        "differences are recorded in [`oracle-differences.json`](../data/encodings/oracle-differences.json).", "",
        "## Variant identity", "",
        "Windows profiles reproduce the ICU snapshot of Windows 2000 mappings, including documented C1/control or",
        "private-use assignments absent from some Python/IANA interpretations. They are named independently of standards profiles.",
        "Shift_JIS uses the JIS Roman yen/overline mapping; Windows-31J uses its own CP932 mapping. EUC-KR excludes the",
        "Windows-949 extension, and Big5 is distinct from Windows-950 and WHATWG Big5-HKSCS. GBK is a bounded one/two-byte",
        "codec; GB18030-2022 additionally supports four-byte sequences. The older ICU/Windows snapshot has its exact source",
        "version in the manifest. MacCyrillic and its pre-Euro predecessor remain separate mappings.",
        "OEM text decoding keeps C0 controls as defined by the mapping. Optional PC control glyphs are a separate display policy.",
        "No proprietary HIEW XLT data is included.", "",
        "Source selection corrected two misleading vendor names: Windows-21866 adds Belarusian letters to KOI8-U and",
        "therefore is not used as the KOI8-U mapping. CP864 uses the exact Arabic-percent mapping (`25` → U+066A) from",
        "the pinned glibc-generated UCM, rather than the Windows/IBM variant which maps `25` to ASCII percent.",
        "CP857 and CP869 also use the standard source maps with undefined bytes, rather than vendor private-use additions.",
        "Each of these four corrected P0 maps matches the independent strict CPython decoder and encoder exhaustively.", "",
        "| ID | Name | Family | Decode | Strict encode | Search | Edit | Export | Backend |",
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- |"]
    for profile in profiles:
        stateful = profile["capabilities"] == "STATEFUL"
        result.append(f'| `{profile["id"]}` | {profile["name"]} | {profile["family"]} | yes | yes | {"no" if stateful else "yes"} | {"no" if stateful else "yes"} | yes | `{profile["backend"]}` |')
    result.extend(["", "## Reproduction", "", "```sh",
        "git clone https://github.com/unicode-org/icu-data.git /tmp/hiewbie-icu-data",
        f'git -C /tmp/hiewbie-icu-data checkout {manifest["source_revision"]}',
        "python3 scripts/generate_native_encodings.py /tmp/hiewbie-icu-data/charset/data/ucm --check",
        "python3 scripts/generate_native_encodings.py /tmp/hiewbie-icu-data/charset/data/ucm --check --verify-python",
        "python3 -m unittest discover -s scripts -p 'test_native_encodings.py'", "```", "",
        "The application uses checked-in binary tables only. It needs no Python, ICU, platform iconv, Windows API, host locale,",
        "or network connection to decode and strictly encode these profiles.", ""])
    return "\n".join(result).encode()


def oracle_difference(profile, decode, encode):
    oracle = profile.get("oracle")
    if not oracle:
        return None
    decode_diff, encode_diff = [], []
    # All one-byte input values and every mapped multibyte sequence are compared.
    candidates = set(decode) | {bytes([byte]) for byte in range(256)}
    for octets in sorted(candidates):
        expected = decode.get(octets)
        expected = None if expected is None else chr(expected & ~DECODE_ONLY)
        try:
            actual = octets.decode(oracle, errors="strict")
        except UnicodeError:
            actual = None
        if actual != expected:
            decode_diff.append({"bytes": octets.hex(), "ucm": expected, "python": actual})
    for scalar, octets in sorted(encode.items()):
        try:
            actual = chr(scalar).encode(oracle, errors="strict")
        except UnicodeError:
            actual = None
        if actual != octets:
            encode_diff.append({"scalar": f"U+{scalar:04X}", "ucm": octets.hex(), "python": None if actual is None else actual.hex()})
    def summary(records):
        canonical = json.dumps(records, ensure_ascii=True, separators=(",", ":")).encode()
        return {"count": len(records), "sha256": digest(canonical), "examples": records[:16]}
    return {"id": profile["id"], "oracle": oracle, "decode": summary(decode_diff), "encode": summary(encode_diff)}


def generate(directory, verify_python=False):
    config = json.loads(CONFIG.read_text())
    if config["schema_version"] != 1:
        raise ValueError("unsupported catalog version")
    profiles = builtins()
    singles = bytearray(b"HBS1\0\0\0\0")
    multi_tables = []
    manifest = {"schema_version": 1, "generator": "scripts/generate_native_encodings.py v1",
                "source_repository": "https://github.com/unicode-org/icu-data", "source_revision": config["source_revision"],
                "license": "Unicode-3.0", "license_file": "data/encodings/ICU-LICENSE.txt",
                "license_sha256": digest((ROOT / "data/encodings/ICU-LICENSE.txt").read_bytes()), "profiles": []}
    differences = []
    single_count = 0
    mapping_hashes = set()
    notices = []
    for profile in config["profiles"]:
        raw, header, maximum, decode, encode, ignored = read_ucm(directory / profile["source"], profile.get("multibyte", False))
        if digest(raw) != profile["source_sha256"]:
            raise ValueError(f'wrong source checksum for {profile["source"]}; expected pinned revision {config["source_revision"]}')
        # Mapping identity excludes reverse flags: identical decoders are not counted twice.
        identity = digest(b"".join(struct.pack("<II", key(octets), scalar & ~DECODE_ONLY) for octets, scalar in sorted(decode.items())))
        if identity in mapping_hashes:
            raise ValueError(f'duplicate decoder mapping for {profile["id"]}; use an alias')
        mapping_hashes.add(identity)
        if profile.get("multibyte"):
            backend = f"MultiByte({len(multi_tables)})"
            entries = sorted((key(octets), scalar) for octets, scalar in decode.items())
            positions = {encoded: index for index, (encoded, _) in enumerate(entries)}
            multi_tables.append((entries, [positions[key(encode[scalar])] for scalar in sorted(encode)]))
        else:
            backend = f"SingleByte({single_count})"
            singles.extend(pack_single(decode, encode))
            single_count += 1
        source_url = f'https://github.com/unicode-org/icu-data/blob/{config["source_revision"]}/charset/data/ucm/{profile["source"]}'
        profiles.append(dict(profile, backend=backend, capabilities="REVERSIBLE", provenance=source_url, bom_policy=False))
        manifest["profiles"].append(dict(id=profile["id"], source=profile["source"], source_url=source_url,
            source_sha256=digest(raw), mapping_sha256=identity, max_bytes=maximum,
            decode_mappings=len(decode), strict_encode_mappings=len(encode),
            decode_only_mappings=sum(bool(value & DECODE_ONLY) for value in decode.values()), ignored_flags=ignored))
        notices.append(f'===== {profile["source"]} =====\n{header.rstrip()}\n')
        if verify_python and (comparison := oracle_difference(profile, decode, encode)) is not None:
            differences.append(comparison)
    singles[4:6] = struct.pack("<H", single_count)
    multi = bytearray(b"HBM1" + struct.pack("<H", len(multi_tables)) + b"\0\0" + b"\0" * (16 * len(multi_tables)))
    for index, (entries, inverse) in enumerate(multi_tables):
        start = len(multi)
        multi.extend(b"".join(struct.pack("<II", *entry) for entry in entries))
        inverse_start = len(multi)
        multi.extend(struct.pack(f"<{len(inverse)}H", *inverse))
        struct.pack_into("<IIII", multi, 8 + index * 16, start, len(entries), inverse_start, len(inverse))
    profiles.extend(web_profiles())
    aliases = {}
    for profile in profiles:
        for name in [profile["id"], *profile["aliases"]]:
            normalized = normalize(name)
            if normalized in aliases and aliases[normalized] != profile["id"]:
                raise ValueError(f'ambiguous alias {name}: {profile["id"]} / {aliases[normalized]}')
            aliases[normalized] = profile["id"]
    unique_count = len(profiles) - 2
    manifest.update(single_byte_count=single_count, table_multibyte_count=len(multi_tables),
                    selectable_profiles=len(profiles), unique_mappings=unique_count,
                    single_byte_sha256=digest(singles), multi_byte_sha256=digest(multi),
                    single_byte_bytes=len(singles), multi_byte_bytes=len(multi))
    artifacts = {
        OUTPUT / "single_byte.bin": bytes(singles), OUTPUT / "mapping.bin": bytes(multi),
        OUTPUT / "catalog_data.rs": render_catalog(profiles, unique_count),
        ROOT / "data/encodings/manifest.json": (json.dumps(manifest, indent=2) + "\n").encode(),
        ROOT / "data/encodings/source-notices.txt": "\n".join(notices).encode(),
        ROOT / "docs/encoding-support.md": render_matrix(profiles, manifest, unique_count),
    }
    if verify_python:
        artifacts[ROOT / "data/encodings/oracle-differences.json"] = (json.dumps({
            "oracle": "CPython standard-library codecs; strict errors; generated differences against pinned source variants",
            "policy": "Differences are explicit source-variant facts, not permission to change source mappings silently.",
            "comparison": "Every mapped byte sequence, every standalone byte, and every strict inverse scalar; hashes cover all differences; examples are capped at16.",
            "profiles": differences,
        }, ensure_ascii=True, indent=2) + "\n").encode()
    return artifacts, manifest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ucm_directory", type=Path)
    parser.add_argument("--check", action="store_true", help="compare every generated artifact without changing files")
    parser.add_argument("--verify-python", action="store_true", help="compare independent strict CPython codecs and recorded variant differences")
    args = parser.parse_args()
    artifacts, manifest = generate(args.ucm_directory, args.verify_python)
    for path, data in artifacts.items():
        if args.check:
            if not path.exists() or path.read_bytes() != data:
                raise SystemExit(f"stale or changed generated file: {path.relative_to(ROOT)}")
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
    print(f'{manifest["selectable_profiles"]} profiles; {manifest["unique_mappings"]} distinct mappings; '
          f'{manifest["single_byte_count"]} SBCS; {manifest["table_multibyte_count"]} stateless multibyte; '
          f'{manifest["single_byte_bytes"] + manifest["multi_byte_bytes"]} packed data bytes')


if __name__ == "__main__":
    main()
