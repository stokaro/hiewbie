# Browser version qualification

This record covers the packaged editor from the development snapshot
`c4b5fba21a7409b43efc4860c84945b40020bad7` on 2026-12-07. The
[GitHub artifact](https://github.com/stokaro/hiewbie/actions/runs/47762272503/artifacts/16035575123)
contains `hiewbie-web.zip` with SHA-256
`9f5a38da7fe77f540c359787226a573d199b6f215dd22cb051c5a84fa264d93e`.
Its build metadata identifies the same commit, the development channel, and
Rust 1.100.1.

## Browser runs

| Browser | Host | Packaged replay |
| --- | --- | --- |
| Chrome 158.0.8127.88 | Linux x64 GitHub runner | Passed the complete [packaged editor job](https://github.com/stokaro/hiewbie/actions/runs/47762272503/job/146439282622). |
| Chrome for Testing 140.0.7339.207 | Linux x64, Debian 12 container | Passed the complete replay with a UTF-8 locale and networking disabled. |
| Chrome for Testing 120.0.6099.109 | Linux x64, Debian 12 container | Passed the complete replay with a UTF-8 locale and networking disabled. |
| Chrome for Testing 120.0.6099.109 | macOS ARM64 | The historical browser did not open its DevTools endpoint on the tested host. No application replay ran. |

Chrome 120.0.6099.109 is the oldest browser tested successfully in this
Linux x64 environment. The two Linux runs used Node 24.23.0, ephemeral Chromium
profiles, loopback HTTP, no host mounts, and no outbound network. On an
initial Chrome 120 run with the container's default locale, the two
same-name ASCII files opened and the generated Cyrillic filename was absent.
The three-session scenario passed when the replay used `C.UTF-8`.
All assertions completed before cleanup. The containers denied process signals
to Chromium, so each replay exited successfully after its private DevTools
endpoint received a graceful browser-close request.

Use the [Chrome for Testing milestone inventory](https://github.com/GoogleChromeLabs/chrome-for-testing/blob/main/data/latest-versions-per-milestone-with-downloads.json)
to obtain the named browser builds for version-specific compatibility runs.
Record the browser, host, locale, archive identity, and replay result together.
Version-specific development evidence informs the acceptance decision in
[#295](https://github.com/stokaro/hiewbie/issues/295). The published browser
support range and release-candidate evidence remain tracked there and in
[#98](https://github.com/stokaro/hiewbie/issues/98).

## Reproduce the replay

Use a checkout at the archive commit. The replay starts a static loopback
server over the extracted archive and reads `scripts/patch_verify.py` from the
checkout to verify a portable patch independently. Use a UTF-8 locale so the
file picker can open generated filenames containing Unicode.

```sh
LANG=C.UTF-8 LC_ALL=C.UTF-8 node scripts/web_smoke.mjs /path/to/hiewbie-web.zip /path/to/chrome
```

The replay verifies the notices and local startup, keyboard and menu routes,
focus and resizing, duplicate and Unicode file sessions, navigation, exact
local edit downloads, source preservation, and reopen. It compares the
downloaded patch and the reconstructed bytes, checks anonymous local
annotation transfer, and exercises Crypt and large block import, fill, and
raw export. The final request assertions constrain the application to
packaged assets and same-origin local downloads. The fixtures are generated
by the test.
