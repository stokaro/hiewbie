# Explain the code at the cursor

An experiment for [#261](https://github.com/stokaro/hiewbie/issues/261): which context a question about one instruction
needs, and how the question and the answer travel. It is not a part of the editor.
[ADR 0021](../../docs/adr/0021-explaining-code-with-a-model.md) has the proposed decision.

## Try it

Share the session in the editor (F1, `/`, `session.share`, F2), put the cursor on an instruction, and run in another terminal:

```sh
python3 experiments/explain/explain.py --show                     # the request, sends nothing
python3 experiments/explain/explain.py --program -- claude -p     # a program that reads a prompt
python3 experiments/explain/explain.py --api openai --url http://127.0.0.1:11434/v1/chat/completions --model NAME
python3 experiments/explain/explain.py --api anthropic --model NAME --key-variable ANTHROPIC_API_KEY
```

A number goes to the place of a statement in the editor, `+` asks again with more context, and an empty line ends. A marked
block is added to the context. The request has the code with the edits that are not saved.

## Context

`context.py` starts at the function symbol before the cursor and follows control flow. It knows enough about x86-64 and
AArch64 instructions to find which row gives a register its value.

| Strategy | What it takes |
| --- | --- |
| `window` | 12 rows before and after the cursor in the order of the file |
| `blocks` | The basic block of the cursor and its neighbors, up to 12 rows of each |
| `slice` | The rows that give the instruction its values, and the first uses of its result |
| `function` | All rows that control can reach |
| `combined` | `blocks`, `slice`, and the first rows of both ways of each branch |
| `auto` | `function` up to 120 rows, and `combined` for a larger one |

Each one adds the texts and tables whose address is in a row, and the names of called functions. Lines with `unknown:` name what
it does not know: the target of an indirect call, a register that the function does not set, the rows that it left out.

### Result without a model

The corpus has eight small functions for each of the two architectures: a comparison with a text, a loop over a table, a jump table, the
arguments of a call, a constant set far before its use, data between code, a call through an object, and a function of more than
300 rows. `facts.json` says what an explanation needs. `measure.py` checks whether the bytes that prove a fact are in the context.

| Strategy | Facts | Cases with all facts | Characters, median and largest | Rows that are no code or not reached |
| --- | --- | --- | --- | --- |
| `window` | 58 of 64 | 11 of 16 | 631, 844 | 130 |
| `blocks` | 56 of 64 | 10 of 16 | 323, 518 | 0 |
| `slice` | 46 of 64 | 6 of 16 | 326, 392 | 0 |
| `function` | 64 of 64 | 16 of 16 | 386, 11340 | 0 |
| `combined` | 64 of 64 | 16 of 16 | 463, 625 | 0 |
| `auto` | 64 of 64 | 16 of 16 | 386, 1245 | 0 |
| `window without references` | 53 of 64 | 8 of 16 | 582, 844 | 130 |
| `blocks without references` | 46 of 64 | 4 of 16 | 306, 518 | 0 |

- A linear window costs more than `auto` and has less. In the corpus it loses the producer of a value in a long function, and it loses
  the rows before the cursor when data stands between code. It also shows data and other functions as code.
- References matter more than more rows. Without them `blocks` has all facts in 4 cases, and with them in 10.
- A slice alone is the shortest context and does not say what a loop or a check is for.
- Whole functions have everything here, but one of 430 rows takes 11,340 characters, and `combined` needs 522 for the same facts.

`combined` was changed twice after a look at these numbers, so they say that the idea can work and not how good it is for
other programs. The corpus is small and was written for this experiment.

A context from a recording takes a few milliseconds. In a session it takes some calls to the editor.

## The request and the answer

The request is one text. Each line of the listing begins with a bar, so a text of the file cannot look like a part of the question, and
the request says that the listing is data. The answer is JSON with a summary and statements of four kinds: what an
instruction does, a fact about this program, a probable purpose, and what one cannot know. A statement names
addresses. `ask.py` removes control characters, drops addresses that are not in the context, and marks a fact without a
place as not proven. When the bytes, the decoder or the file changed since the question, the answer says so.

This does not make a model right. It shows the user where to look.

| | Program | API |
| --- | --- | --- |
| Setup | One that the user has and that is logged in | An address, a model, and the name of the variable with the key |
| Rights | All rights of the user. Time limit, output limit, and its children end with it | Only the request leaves. No redirects, `https` except for this computer |
| Secrets | The program has its own | Read from the environment, never in an argument, a file or a message |
| Failures that the tests cover | Not found, an exit status with a reason, no answer in time, too much output | A wrong key, too many requests with the time to wait, overload, a redirect, no connection, another form, an early stop |
| Systems | Each one that the program supports | Each one with Python |

A program may use a service in the network too, so neither way is called local here.

## Files and checks

| File | |
| --- | --- |
| `corpus/*.s`, `facts.json` | The sources and the facts, written for this experiment under the MIT license |
| `build.py` | Assembles them with clang, without the labels that would tell a model the answers |
| `record.py` | Records what a real session says about the two programs. `--check` compares |
| `measure.py` | The table above |
| `test_explain.py` | Tests without an editor, a model or a network |
| `replay.py` | `explain.py` beside a real editor, with a small program in the place of a model |
| `evaluate.py` | Asks a real model about each case. **Nobody ran it yet**, because it can cost money |

`evaluate.py` counts facts with a right place, made-up addresses and facts without proof. For each answer a reader decides:
Is each statement true? Is a guess called a guess? Does it say what is missing? Would it have helped somebody who does not know the code?

## Other tools

Their descriptions, read on 2027-01-02:

| Tool | Context | What hiewbie can use of it |
| --- | --- | --- |
| [r2ai](https://github.com/radareorg/r2ai/tree/4e11352774829ff5098e960259e53fe215301b73) (MIT) | The output of radare2 commands that the user or the model chooses, whole functions, and a decompiler in a second plugin | A question over the output of a command, and keys in variables of the environment. It also points to MCP servers for other assistants |
| [GhidrAssist](https://github.com/symgraph/GhidrAssist/tree/1b5416dda3aaf38eb2baaf05d6cceadc3e500edc) (MIT) | Functions and instructions, as code or decompiled, and a graph with summaries of the whole program | An explanation of the current place. The graph needs an analysis of the whole file, which hiewbie does not do |
| [Gepetto](https://github.com/JusticeRage/Gepetto/tree/f98e4c12decf86eae76ece9d6955bb6dfe472190) (GPL-3.0) | The decompiled function of IDA | Nothing of the context, because hiewbie has no decompiler |

No code of them is here.
