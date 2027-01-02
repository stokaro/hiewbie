# 0022. Detect It Easy

**Status: Proposed for [#258](https://github.com/stokaro/hiewbie/issues/258).** The owner deferred the decision on 2027-01-02.

## Problem

Users want to see the compiler, the packer and the protector of a file. Detect It Easy (DIE) has the largest open database for this.
#258 prefers the analyzer inside a portable WebAssembly plugin, with its database and without an installed program, and asks first
whether that is possible.

## What the sources say

Nothing was downloaded or built for this record. The numbers come from the public file lists and sources at these commits:
[die_library fb05586](https://github.com/horsicq/die_library/tree/fb055865c05dc9aa9b69d43d49c7a1017ab284cc),
[DIE-engine 852938e](https://github.com/horsicq/DIE-engine/tree/852938e8e7b55e92dffc0b728c76d63c876fa290) and
[Detect-It-Easy 45189eb](https://github.com/horsicq/Detect-It-Easy/tree/45189eb179ce55e0a290466237f4ca060ed7dd68). All three are
under the MIT license.

| Part | What it needs | What a plugin has |
| --- | --- | --- |
| Engine | Qt Core, Concurrent, and the JavaScript engine of Qt (Script or Qml), Capstone, and libraries for formats and archives, in C++ | No C++ runtime, no threads, and only the imports of [ADR 0008](0008-wasm-plugin-runtime.md) |
| Size | The signatures alone are 3,618 scripts with 2.1 MB in the small form of the database | 1 MiB for the module ([ADR 0014](0014-single-file-hxe.md)) and 16 MiB of memory |
| Signatures | Programs in JavaScript that call functions of the engine such as `PE.compareEP` and `PE.getImportFunctionName`. Their documentation has 175 KB | No JavaScript |

So the engine cannot be a plugin under the present limits, whatever a compiler for WebAssembly can do with Qt. Larger limits for one
plugin would still leave Qt and its JavaScript engine to be ported to a module without an operating system. This is an
argument from the sources, and no build proves it.

## Proposed decision: narrow

1. **No port of the engine.**
2. **A plugin for an installed `diec` now.** [`detect-it-easy`](../../plugins/detect-it-easy/README.md) runs it after a question and
   shows its findings with the parts of the file. It uses the original engine and database, so its results are right by definition. It is not
   portable analysis, and it does not count as such.
3. **A portable analyzer is a project of its own** and is deferred. It would be a small JavaScript interpreter and a
   new implementation of the functions that the scripts call, with the database as a file that the user
   gives. It needs a larger limit for one module or a way to load data, and a comparison with `diec` over many files. The first step is a
   count of the functions that the scripts of one format use.

## Alternatives

- **The general example [`file-type`](../../examples/plugins/file-type/README.md)** already runs `diec` and shows its text. It has no places, no
  deep scan and no difference between signatures and guesses.
- **A native plugin with die_library.** It would avoid a process, and bring Qt and a build for each system into a release.
- **The HEM module of DIE.** It runs on Windows already (#856) and shows its own windows.

## Limits

- `diec` prints no offset for a finding, and no version of its engine or database in the JSON text.
- The plugin reads the JSON form of the sources above and the older one without offsets. The tests use a program that prints this form,
  and **no real `diec` was run**, because none is installed here.
