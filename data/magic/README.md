# Rules of the file(1) magic database

`magic.txt` holds the rules that `hiewbie --identify` uses to describe a file.
They come from [`file` 5.48](https://github.com/file/file/tree/eb754ace19fed5481d8142426543100a2d6bae4e/magic),
commit `eb754ace19fed5481d8142426543100a2d6bae4e`.

The script joins the files of `magic/Magdir` in name order and drops what
hiewbie does not use: comments, empty lines, and the `!:mime`, `!:ext` and
`!:apple` lines. A `#: name` line starts the rules of each source file. Comments
with a separate copyright notice stay. The rules themselves are not changed.

[`COPYING`](COPYING) is the license of the project. `manifest.json` records the
version, the commit and the SHA-256 of the sources and of `magic.txt`. A core
test compares the last one with the file.

To update, get the sources of a release and run:

```sh
python3 -I scripts/update_magic_database.py FILE_SOURCE VERSION COMMIT
python3 -I scripts/update_magic_database.py --check FILE_SOURCE
cargo test --locked --package hiewbie-core magic::
```

The tests refuse a rule that the interpreter does not know. Then follow
[ADR 0018](../../docs/adr/0018-file-type-rules.md#checking-the-answers) to compare
the answers with that release, and update the version in the
[reference list](../../docs/references-and-reuse.md#file-type-rules) and the
[notices](../../THIRD_PARTY_NOTICES.md#rules-of-the-file1-magic-database).
