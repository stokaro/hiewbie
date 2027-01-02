# Change bytes with Python

Run a Python script of yours that proposes other bytes for the open file.

Load [python-edit.hxe](python-edit.hxe) with F11 and F2 or put it in your
[extensions folder](https://docs.hiewbie.com/edge/plugins/use/). Choose **Change bytes with Python** in the command index
(F1) and name the script. [xor.py](scripts/xor.py) is an example: mark a block and put the key into the field **Answers**,
such as `DE AD`.

The script calls `hiew.FileWrite(offset, data)` or `hiewbie.write(offset, data)`. A later read of the script sees the new
bytes. When the script ends, the editor shows the changes and asks you. Yes puts all of them into the edit as one step of
Undo, and only F9 saves the file.

- The file keeps its length, so a write past the end is an error.
- A script that ends with an error changes nothing.
- A script can change up to 256 separate places and 1 MiB.
- In a file that is open only for reading, the editor does not start the script.

[Python scripts](../python/README.md) describes the modules `hiewbie` and `hiew`, the **Answers**, and what a script can do
on your computer. **Run only a script that you know.** This plugin opens no document that a script makes.

Build with `plugins/build.sh python-edit`.
