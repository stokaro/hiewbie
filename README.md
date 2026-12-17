# Article images

Cover and screenshots of hiewbie built from main at
`553447cb181bd98bef5fda32dbd23be4d5b964a9`.

- `cover-780x440*.png`: article cover, Russian and English captions, at 1x and 2x.
- `terminal/`: native macOS arm64 editor, captured through the Unix PTY
  harness in `scripts/pty_smoke.py` and rendered at 2x with the README
  screencast palette.
- `web/`: packaged browser build (`scripts/build_web.py`) in headless Chrome,
  1440x900 at device scale 2. The NES screens load
  `plugins/nes-cartridge/nes-cartridge.hxe` first.

Inputs:

- `crc32-x64`: a small x86-64 Mach-O compiled from original code for these images.
- `firmware.bin`: 8 KiB copied from the hiewbie arm64 executable at its entry point.
- `hiewbie-macos`: the hiewbie arm64 executable itself.
- `void-lancer.nes`: [VOID LANCER](https://github.com/Riyoway/void-lancer-nes/tree/f936b33073cb40915e3195a653710d6f3ec767b5)
  built at f936b33, SHA-256 `5eb801aca68131a3d17fa82d8901d46f6098b878d1e00cd1c47d00c001c2405a`.
  Its graphics appear under the [MIT notice](nes-void-lancer-LICENSE.txt).
  No ROM is included here.
