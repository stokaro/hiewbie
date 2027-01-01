# Fields of an external parser

Show the fields that a parser of your own finds, and go to their bytes.

The plugin runs the program `hiewbie-parser` from `PATH`. That can be any program or script: a few lines
around a parser that you have already. The editor asks before it runs it.

Load [parser-output.hxe](parser-output.hxe) with F11 and F2 or put it in your
[extensions folder](https://docs.hiewbie.com/edge/plugins/use/). Then choose
**Fields of an external parser** in the command index (F1). Enter goes to the
bytes of a field, and `n` and `p` turn pages. The list begins at the smallest field with the byte at the cursor.

## What the program does

It gets one argument, the path of a copy of the open file with the changes that are not saved yet.
It prints lines of UTF-8 text with a tab between the parts:

```text
hiewbie-fields	1	wav.py	1.0
0	4	riff	id	RIFF
12	24	chunks[0]	chunk	fmt
0x14	2	chunks[0].format	u2le	1
end
```

- The first line has the word `hiewbie-fields`, the version 1 of these lines, and the name and the version of the parser.
- A field has an offset, a length, a path, a type and a value. The offset is in the file, also when the parser
  calls it an address. Numbers are decimal, or hexadecimal after `0x`. The length is 0 for a field without bytes.
- A path is unique. `chunks[0].format` stands below `chunks[0]` in the list when the parser printed that one before.
- `end` is the last line. A parser that gives up prints `stopped`, a tab and the reason instead.

Without `end`, after `stopped`, and with an exit status other than 0 the fields are shown as `Incomplete`. A line
that is not as described, or a field outside the file, refuses the whole output and names the line.
The plugin takes up to 2 MiB of text and 16,384 fields.

The fields belong to the contents that the program got. After an edit, run the command again.

[tests/hiewbie-parser](tests/hiewbie-parser) is an example in Python for WAV files. To try it without the editor:

```sh
PATH="$PWD/plugins/parser-output/tests:$PATH" hiewbie --run-extension plugins/parser-output/parser-output.hxe \
  --extension-allow hiewbie-parser --json tone.wav
```

[Parsed fields](../../docs/adr/0008-wasm-plugin-runtime.md#parsed-fields) describes the JSON report. A browser cannot run a program,
so this plugin needs the terminal editor.

Build with `plugins/build.sh parser-output`.
