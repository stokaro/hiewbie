# Python scripts

Run a Python script of yours on the open file, and see its text, its places and the document that it makes.

Load [python.hxe](python.hxe) with F11 and F2 or put it in your
[extensions folder](https://docs.hiewbie.com/edge/plugins/use/). Mark a block if the script needs one, choose
**Run a Python script** in the command index (F1), and name the script. The editor asks before it starts
`python3`, or `py -3` on Windows when there is no `python3`. Python 3.9 or later has to be installed.

Two scripts show the idea:

- [inflate.py](scripts/inflate.py) unpacks the zlib stream in the marked block. Enter opens the result as a
  read-only document, and F2 saves it as a file.
- [copy-as.py](scripts/copy-as.py) writes the block as source text. Put `C`, `Python` or `Pascal` in the field **Answers**.

[Change bytes with Python](../python-edit/README.md) is the plugin for a script that changes the file.

## What the result has

| The script | The result |
| --- | --- |
| prints text | Rows, up to 2,000 |
| writes a file into the current folder, or calls `hiewbie.derive` | A row that opens the bytes, up to 15 MiB. They are a document of their own: its offsets begin at 0 and are not offsets of the file. When there are several files, the first one by name opens |
| calls `hiewbie.mark` or adds a name or a comment | A row that goes to the place |
| ends with an error | The error with its line. No document opens |

The script gets a copy of the open file. Finish an edit before you run one, because the editor starts no plugin during an
edit. Escape ends the script, and after ten minutes it ends by itself.

A script is an ordinary program: it can read and write all that you can. **Run only a script that you know.**

## The module `hiewbie`

| Name | Meaning |
| --- | --- |
| `read(offset, size)` | Bytes of the file |
| `length`, `cursor` | The length of the file and the offset of the cursor |
| `block` | The offset and the length of the marked block, or `None` |
| `mark(offset, size, text)` | Adds a row that goes to these bytes |
| `derive(name, data)` | Opens the bytes as a document |
| `ask(title, default)` | The next of the **Answers**, which have `\|` between them |
| `write(offset, data)` | Only in [Change bytes with Python](../python-edit/README.md) |

## The module `hiew`

Scripts for [PyHiew](https://github.com/0xeb/pyhiew) 0.5 use a module with this name. Here it is a new implementation of
the part that works without the windows of HIEW:

| Name | Here |
| --- | --- |
| `Data.GetSelData`, `GetSel`, `GetCurrentOffset`, `GetFileName`, `GetData` | The same. The file is the copy that the script reads |
| `FileRead`, `Find`, `FindNext` | The same, without a mask |
| `FileOpenForWrite`, `FileWrite` | Only in [Change bytes with Python](../python-edit/README.md) |
| `Message`, `MessageBox`, `Window`, `dbg` | The text becomes rows |
| `Menu.Show`, `GetString`, `GetFilename` | Take the next of the **Answers**: the number of a line from 1, its text, or the value. Without an answer, or with an empty one, a menu shows its lines and returns -1, and the others return their default |
| `Names.AddLocal`, `AddGlobal`, `AddLocalComment`, `AddGlobalComment` | Add a row that goes to the place. F4 does not keep it |
| `SetErrorMsg`, `ReturnOffset` | The message, and a row that goes to the offset |
| `MessageWaitOpen`, `MessageWaitClose`, `IsKeyBreak`, `ReturnMode`, `ReturnReload`, `ReturnCode` | Do nothing |
| all others | `hiewbie.Unavailable` with the name of the function |

`ClipText.py` and `Decompress.py` of PyHiew 0.5.1 run unchanged. `import pyperclip` works without this package: the text then
opens as the document `clipboard.txt`. Scripts with function keys, callbacks or windows of their own, such as the script
browser, do not run. Neither do scripts for Python 2, such as the ones of PyHiew 0.30.

## On the command line

```sh
hiewbie --run-extension plugins/python/python.hxe --extension-allow python3 \
  --extension-argument script=my.py --extension-output made.bin input.bin
```

There is no marked block on the command line, and a script can use the offsets of the file.

A browser cannot start a program, so this plugin needs the terminal editor. Build with `plugins/build.sh python`.
