# Third-party notices

hiewbie's original application code and documentation remain MIT-licensed.

## Application and workspace dependencies

The native application and portable analysis core use the locked packages
below. These licenses apply to the dependencies themselves. Exact source revisions, purposes,
inspected license files, and the native/core boundary are recorded in the
[dependency inventory](docs/dependencies.md).

| Component | Locked version | Published license options |
| --- | --- | --- |
| Ratatui | `0.30.2` | MIT |
| [Crossterm, through Ratatui](vendor/crossterm/UPSTREAM.md) | `0.29.0` | MIT |
| tempfile | `3.27.0` | MIT OR Apache-2.0 |
| same-file | `1.0.6` | Unlicense OR MIT; the older manifest spells this `Unlicense/MIT`, and `COPYING` confirms the choice |
| time and its date conversion dependencies | `0.3.55` | MIT OR Apache-2.0 |
| libc, Unix only | `0.2.191` | MIT OR Apache-2.0 |
| winapi-util, Windows only | `0.1.11` | Unlicense OR MIT |
| winconsole, Windows only | `0.11.1` | MIT OR Apache-2.0 |
| rgb, through winconsole | `0.8.53` | MIT |
| bytemuck, through rgb | `1.25.2` | Zlib OR Apache-2.0 OR MIT |
| iced-x86, portable core | `1.23.0` | MIT |
| yaxpeax-arm, portable core | `0.5.0` | 0BSD |
| yaxpeax-arch, portable core | `0.3.4` | 0BSD |
| flate2, portable ELF zlib decoder | `1.1.11` | MIT OR Apache-2.0 |
| miniz_oxide, Rust backend for flate2 | `0.9.1` | MIT OR Zlib OR Apache-2.0 |
| ruzstd, portable ELF Zstandard decoder | `0.9.1` | MIT |
| twox-hash, Zstandard content checksum | `2.1.5` | MIT |
| regex-lite, portable core | `0.1.9` | MIT OR Apache-2.0 |
| rustc-demangle, portable Decode listing | `0.1.28` | MIT OR Apache-2.0 |
| demangler, selected portable Decode symbol ABIs | `0.6.4` | MIT OR Apache-2.0 |
| Serde, portable core and adapters | `1.0.230` | MIT OR Apache-2.0 |
| Serde JSON, `xtask` and browser adapter | `1.0.157` | MIT OR Apache-2.0 |

The complete transitive graph is not exclusively MIT. Notable distinctions are
`foldhash 0.1.5` (Zlib), `unicode-ident 1.0.27` (`(MIT OR Apache-2.0) AND
Unicode-3.0`), and `ryu 1.0.23` (`Apache-2.0 OR BSL-1.0`). Their inspected notices
and dependency paths are documented in the inventory.

The decoder dependencies additionally resolve `lazy_static 1.5.1` (MIT OR
Apache-2.0), `bitvec 1.1.1`, `funty 2.0.0`, `wyz 0.5.1`, `tap 1.0.1`, and
`radium 0.7.0` (each MIT), `num-traits 0.2.19` (MIT OR Apache-2.0), and
`autocfg 1.5.1` (Apache-2.0 OR MIT). The inventory records their exact upstream
revisions and inspected package license files.

The iced-x86 license was inspected in the upstream repository at the package's
reported revision because its crate archive omits that file. yaxpeax-arm declares
`0BSD` in its pinned manifest; no standalone license file was found in the archive
or at the inspected revision. yaxpeax-arch includes its 0BSD license and iximeow
notice. These are distinct dependency licenses; hiewbie's MIT license does not
relicense them. The analysis dependencies use the published decoder and x86
encoder code. The AArch64 production encoder is part of hiewbie. The standalone
assembler evaluation has its own dependency manifest.

The web archive includes the resolved WebAssembly dependency inventory and its
redistributed notices. The pinned upstream [iced-x86 notice](web/notices/iced-x86-1.23.0-LICENSE.txt)
matches [the license in the reported source revision](https://github.com/icedland/iced/blob/78ec34b1cc57494c68291e357982378bf62e0e37/LICENSE.txt).
The Wasmi and wasmparser crate archives used by the native plugin runtime
also omit their license files. Copies from their reported source revisions
are in [data/notices](data/notices/README.md), and the notice collector adds
them to each package.
Native packages and the browser archive collect these notices with the same
target-specific collector, described in the
[build and release guide](docs/build-and-release.md#4-portable-orchestration-and-repository-structure).

### Crossterm license

MIT License

Copyright (c) 2019 Timon

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Browser presentation assets and deployment tools

The browser workbench self-hosts Instrument Sans and IBM Plex Mono. The WOFF2
files are copied unchanged from
[`stokaro/hiewbie.com` at `a63bf086`](https://github.com/stokaro/hiewbie.com/tree/a63bf086d1364920be52631f5a8db3bed8bb284f/public/fonts).
The retained font notices were inspected and are included in every browser archive:

| Asset | License and retained notice |
| --- | --- |
| `web/assets/instrument-sans-var-latin.woff2` | SIL Open Font License 1.1; Copyright 2022 The Instrument Sans Project Authors; [notice](web/assets/OFL-Instrument-Sans.txt) |
| `web/assets/ibm-plex-mono-400-latin.woff2` and `ibm-plex-mono-400-symbols.woff2` | SIL Open Font License 1.1; Copyright 2017 IBM Corp., Reserved Font Name “Plex”; [notice](web/assets/OFL-IBM-Plex.txt) |

These fonts retain their own licenses. They are bundled for use with the editor,
not relicensed as MIT. The favicon, interface icons, and deterministic ELF
sample generator are original hiewbie source under the project's MIT license.

The online deployment's Node tooling is pinned in `package-lock.json`.
Wrangler `4.173.1` declares MIT OR Apache-2.0; the inspected upstream revision is
[`8ec5f3dd`](https://github.com/cloudflare/workers-sdk/tree/8ec5f3dd6ed1492198b961ce5ebe51b269fecb86),
with `LICENSE-MIT` and `LICENSE-APACHE`. `@sparticuz/chromium` `158.0.1` declares
MIT for its distribution code; its inspected [license at `3c846b31`](https://github.com/Sparticuz/chromium/blob/3c846b31d319d38bbc381cf01ddaacdf20de8035/LICENSE)
retains the Alix Axel and Kyle McNally notices. The Chromium binary has separate
Chromium and third-party licenses; the wrapper's MIT license does not replace them.
These are build/test tools; neither Wrangler nor the Chromium browser binary is
shipped in the static editor archive. The browser runtime remains the packaged
Rust/WASM core and the same-origin frontend.

## Optional agent-development material

The following optional agent-development material retains its upstream license.
No component in this section is an application runtime dependency.

| Destination | Source revision | License and retained notice |
| --- | --- | --- |
| `.agents/skills/rust-best-practices/` | [Apollo skills at 8d0129fd](https://github.com/apollographql/skills/tree/8d0129fdc96a1b80d999a6682e48fc11e137dc09/skills/rust-best-practices) | [MIT; Apollo Graph, Inc.](.agents/skills/rust-best-practices/LICENSE) |
| `.agents/skills/gh-fix-ci/` | [OpenAI skills at 49f948fa](https://github.com/openai/skills/tree/49f948faa9258a0c61caceaf225e179651397431/skills/.curated/gh-fix-ci) | [Apache-2.0](.agents/skills/gh-fix-ci/LICENSE.txt) |
| `.agents/skills/systematic-debugging/` | [Superpowers at 22f0b463](https://github.com/obra/superpowers/tree/22f0b463e7a5e579904dd6211a520321035526f7/skills/systematic-debugging) | [MIT; Jesse Vincent](.agents/skills/systematic-debugging/LICENSE) |

Each skill's `UPSTREAM.md` records its source paths and local adaptations. The
Apollo reference chapters are unchanged; entry procedures are adapted for
focused reads and bounded validation. The GitHub diagnostic helper includes
correctness and output-volume fixes with offline regression coverage. These are
local adaptations, not upstream releases or endorsements.

The `.claude/skills/` entries are small hiewbie-authored adapters pointing to the
canonical `.agents/skills/` procedures. Keep the canonical license and provenance
files with any redistributed skill. Optional RTK binaries are not vendored;
their distribution and edition licenses are documented in [agent tools](docs/agent-tools.md).


## ICU code-page data

The generated Windows UCM mapping data in
`crates/hiewbie-core/src/codepage/windows.bin`, and the separately generated strict
native tables `crates/hiewbie-core/src/encoding/single_byte.bin` and
`crates/hiewbie-core/src/encoding/mapping.bin`, come from
[unicode-org/icu-data at 6eac2f4d](https://github.com/unicode-org/icu-data/tree/6eac2f4d349d9f4a0825103bb41845d8e5ab7add).
The source table notices include Copyright (C) 2001, 2001-2002, 2001-2007,
and 2011, International Business Machines Corporation and others.
All rights reserved. The native table source inventory and per-file SHA-256
checksums are in [`data/encodings/manifest.json`](data/encodings/manifest.json).
Each original source header is retained in
[`data/encodings/source-notices.txt`](data/encodings/source-notices.txt); the full
pinned repository license, including historical ICU terms, is retained in
[`data/encodings/ICU-LICENSE.txt`](data/encodings/ICU-LICENSE.txt). The selected
`glibc-*.ucm` files are IBM-authored published conversion observations, not
copies of the glibc converter implementation. No HIEW XLT data is included.
Native and browser packages include these three files under
`notices/native-encodings/`. The mapping data is distributed under the following
upstream terms.

```text
UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 2016-2024 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.

SPDX-License-Identifier: Unicode-3.0
```

## Native multibyte codec backend

`encoding_rs 0.8.44` is pinned at the crate archive's reported source revision
[`8e8556af3cf976392b993a9dbe07456a5ef58469`](https://github.com/hsivonen/encoding_rs/tree/8e8556af3cf976392b993a9dbe07456a5ef58469).
It supplies the explicitly named WHATWG variants, including GB18030-2022 and
ISO-2022-JP. Copyright is held by the Mozilla Foundation. Its code is available
under MIT OR Apache-2.0; its bundled WHATWG mapping data additionally requires
BSD-3-Clause. These data terms are not replaced by hiewbie's MIT license.

The exact archive's [`COPYRIGHT`](data/encodings/encoding_rs-0.8.44/COPYRIGHT),
[`LICENSE-MIT`](data/encodings/encoding_rs-0.8.44/LICENSE-MIT),
[`LICENSE-APACHE`](data/encodings/encoding_rs-0.8.44/LICENSE-APACHE), and
[`LICENSE-WHATWG`](data/encodings/encoding_rs-0.8.44/LICENSE-WHATWG) are retained.
The native and browser dependency-notice collectors include all four original
files in release packages. The same locked dependency inventory retains the
actual helper dependencies: `cfg-if 1.0.5`, `multiversion_no_op 1.0.0`,
`rustversion 1.0.23`, `scopeguard 1.2.0`, and, on applicable targets,
`core_detect 1.0.0` and `simdutf8 0.1.5`. Each offers MIT OR Apache-2.0.
Their exact source revisions, target predicates, and inspected notice filenames
are recorded in the [dependency inventory](docs/dependencies.md#native-character-encodings-2026-12-07).
Native and browser packages collect their original license and copyright files
from the target-filtered locked graph, including build dependencies.

## Rules of the file(1) magic database

`hiewbie --identify` contains the rules of
[`file` 5.48](https://github.com/file/file/tree/eb754ace19fed5481d8142426543100a2d6bae4e)
at commit `eb754ace19fed5481d8142426543100a2d6bae4e`, without their comments. The
[data directory](data/magic/README.md) records what the import changes. The
interpreter follows the control flow of the same project. Both are used under
this license:

```text
Copyright (c) Ian F. Darwin 1986, 1987, 1989, 1990, 1991, 1992, 1994, 1995.
Software written by Ian F. Darwin and others;
maintained 1994- Christos Zoulas.

This software is not subject to any export provision of the United States
Department of Commerce, and may be exported to any country or planet.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:
1. Redistributions of source code must retain the above copyright
   notice immediately at the beginning of the file, without modification,
   this list of conditions, and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in the
   documentation and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE AUTHOR AND CONTRIBUTORS ``AS IS'' AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
ARE DISCLAIMED. IN NO EVENT SHALL THE AUTHOR OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS
OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION)
HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT
LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY
OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF
SUCH DAMAGE.
```

The rules for OS-9 modules have a notice of their own:

```text
Copyright (c) 1996 Ignatios Souvatzis. All rights reserved.
Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:
1. Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in the
   documentation and/or other materials provided with the distribution.
THIS SOFTWARE IS PROVIDED BY THE AUTHOR ``AS IS'' AND ANY EXPRESS OR
IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES
OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED.
IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS;
OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR
OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF
ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

The rules for rzip are "Copyright (C) 2003 by Andrew Tridgell. You may do
whatever you want with this file." The rules for librsync are "Copyright (C) 2001
by Martin Pool. You may do whatever you want with this file." The rules for
biomedical signal formats are copyright (C) 2018 Alois Schloegl, and the rules
for the data files of R are copyright (C) 2025 Gert Hulselmans.

## Statistical Text detection

`chardetng 1.0.0` is copyright Mozilla Foundation, under MIT OR Apache-2.0.
Native and browser packages include its original `COPYRIGHT`, `LICENSE-MIT`,
and `LICENSE-APACHE`. The upstream generated `src/data.rs` tables are
dedicated to the public domain under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).
The [dependency inventory](docs/dependencies.md#statistical-text-detection)
records the exact source revision and runtime graph.

## Known answers for EFI Byte Code

`tests/fixtures/ebc-decode.tsv` contains 493 instructions and texts from the
tests of [Spore](https://crates.io/crates/spore-disassembler/0.1.1) 0.1.1
(`src/tests/mod.rs`). This is an altered version:
`scripts/generate_ebc_vectors.py` changed the texts to the syntax of the UEFI
Specification and left out 43 answers. The file is test data and is not in the
packages.

```text
zlib License

(C) Copyright 2021 Samuel Wilder

This software is provided 'as-is', without any express or implied
warranty.  In no event will the authors be held liable for any damages
arising from the use of this software.

Permission is granted to anyone to use this software for any purpose,
including commercial applications, and to alter it and redistribute it
freely, subject to the following restrictions:

1. The origin of this software must not be misrepresented; you must not
   claim that you wrote the original software. If you use this software
   in a product, an acknowledgment in the product documentation would be
   appreciated but is not required.
2. Altered source versions must be plainly marked as such, and must not be
   misrepresented as being the original software.
3. This notice may not be removed or altered from any source distribution.
```
