# Detect It Easy

Show the file type, compiler, packer and protector that an installed
[Detect It Easy](https://github.com/horsicq/Detect-It-Easy) finds in the open file.

Install Detect It Easy yourself. The plugin runs its command line program `diec`, which has to be in a directory of `PATH`. Load
[detect-it-easy.hxe](detect-it-easy.hxe) with F11 and F2 or put it in your
[extensions folder](https://docs.hiewbie.com/edge/plugins/use/). Choose **Detect It Easy** in the command index (F1)
and a scan. The editor asks before it runs the program.

```text
PE64
  Linker: Microsoft Linker(14.29)
  (Heur)Packer: Compressed or packed data
  Binary in Overlay
    Format: zlib archive
```

| Row | Meaning |
| --- | --- |
| A part of the file, such as `PE64` or `Binary in Overlay` | Enter goes to it, when `diec` says where it is and the bytes are in the file as they are. A file inside an archive has no place |
| A finding | The text of `diec`. It names no offset for a finding |
| `(Heur)` | A guess of the heuristic scan. The other findings come from the signature database |

**Normal** runs `diec -j`, and **Deep and heuristic** runs `diec -j -d -u`, which takes longer and can guess wrong. The program gets
a copy of the open file. Finish an edit before you run it. Escape ends the scan, and after ten minutes it ends by itself.

`diec` is not a part of hiewbie. It has all your rights, and what it finds depends on its version and its
database, which its output does not name. `diec --showdatabase` in a terminal shows them.

Without a terminal:

```sh
hiewbie --run-extension plugins/detect-it-easy/detect-it-easy.hxe --extension-allow diec --json program.exe
```

A browser cannot run a program, so this plugin needs the terminal editor. [ADR 0022](../../docs/adr/0022-detect-it-easy.md) says
why Detect It Easy itself is not a plugin in WebAssembly.

Build with `plugins/build.sh detect-it-easy`.
