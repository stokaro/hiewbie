# Post-8.63 compatibility inventory

HIEW 8.63 is hiewbie's permanent compatibility baseline. Later releases are
best effort parity targets based on published announcements. Where those
announcements leave behavior unspecified, hiewbie defines a consistent UX;
differences from later HIEW versions are acceptable. This inventory does not
change the 8.63 acceptance state. The entries belong to
[#187](https://github.com/stokaro/hiewbie/issues/187) and
the parent [#183](https://github.com/stokaro/hiewbie/issues/183).

| Source and version | Implemented behavior | Evidence and design boundary |
| --- | --- | --- |
| [8.73](https://eugenys.blogspot.com/2021/04/873-30.html), [8.76](https://eugenys.blogspot.com/2022/04/876.html) | Viewing `$` copies the current displayed address; Code uses the current instruction address. The copied text has no leading whitespace. | Core raw, mapped, positive/negative Base and high-64-bit tests; native clipboard success/failure tests. A negative Base label is copied as shown; Goto's minus sign remains relative. |
| [8.89](https://eugenys.blogspot.com/2026/04/889.html) | Assembly `$` resolves to the current instruction address for each assembly operation. | Core x86 encoding tests at two addresses. The address is resolved per operation, including AArch64 assembly. |
| [8.89F/8.90C](https://eugenys.blogspot.com/2026/09/889f890c.html) | Goto `$` uses the last valid 64-bit Calculator result through checked raw/Base navigation. | Core, native and browser tests cover no result, invalid result, cursor and return state. The Calculator result is an unsigned hexadecimal address, with the current Base applied. |
| [8.83](https://eugenys.blogspot.com/2024/10/883.html) | `#b`, `#w`, `#d`, `#q` read big-endian signed values through the existing typed-read evaluator. The explicit `@*:le` and `@*:be` forms remain available. | Core tests cover widths, signs, EOF and invalid tags. The announcement establishes byte order; signedness and rejection of uppercase or order-suffixed `#` forms are hiewbie choices. |
| [8.82](https://eugenys.blogspot.com/2024/07/882.html), [8.83](https://eugenys.blogspot.com/2024/10/883.html) | Complete numeric clipboard values lose a leading `0x`/`0X` in native value and numeric prompts and browser Goto/value entry. Dotted Goto input retains its dot. | Native field and Goto paste regressions. Other text fields retain their bytes. The browser applies the same normalization only to numeric fields. |
| [8.87](https://eugenys.blogspot.com/2025/06/887.html) | Strings F5 opens Goto for any checked address and leaves the list available on Backspace. Esc returns to the list; invalid input preserves the prompt and cursor. | Native and browser regressions cover successful navigation, failure and return. The announcement names Goto but does not specify the flow; this is hiewbie's chosen UX. |
| [8.73](https://eugenys.blogspot.com/2021/04/873-30.html), [8.74](https://eugenys.blogspot.com/2021/07/874.html), [8.87](https://eugenys.blogspot.com/2025/06/887.html) | Existing checked Refer, GoCurs and Hex data-reference paths remain in place. | [#75](https://github.com/stokaro/hiewbie/issues/75) owns bounded reference analysis; [#185](https://github.com/stokaro/hiewbie/issues/185) owns the later Hex Jump key conflict. Raw-file references never infer a target from unavailable data. |

The focused checks and `cargo xtask check` for this change belong to its
implementing commit. Host qualification and the exact commit remain separate
from this source-level inventory. Neither #1 nor #98 is closed by this work.
