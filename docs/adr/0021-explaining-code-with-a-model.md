# 0021. Explaining code with a model

**Status: Proposed for [#261](https://github.com/stokaro/hiewbie/issues/261).** The owner deferred the decision on 2027-01-02.

## Problem

A user who stands on an instruction wants to ask what the code does here. The answer needs more than this row, and an
editor without a decompiler has to find out which rows, texts and tables matter. The question can go to a program that the user has,
or to a service with the user's key.

## What the experiment shows

[`experiments/explain`](../../experiments/explain/README.md) compares six ways to choose the context for 16 questions whose needed
facts are known.

- Up to 25 rows around the cursor have 58 of 64 facts, and 130 of the 295 rows are data or code that control does not reach
  from this function.
- The reachable rows of the function have all facts. For a function of 430 rows this takes 11,340 characters.
- Blocks around the cursor together with the rows that produce its values, both ways of each branch, and the referenced
  texts have all facts in at most 625 characters.

These numbers are about the context and not about answers. **No model was asked**, so the experiment does not show yet
that the explanations are right or useful.

Both ways to send a question work, with one small interface for both: a text goes out, a text comes back. The
hard part is the same for both: the answer has to point to places of the context, and a fact without a place is marked.

## Proposed decision: narrow

1. **The editor gets no client of a provider, no keys and no key bindings for this.** An assistant of the user can work in the shared session
   ([ADR 0020](0020-live-sessions-over-mcp.md)). It sees the cursor, asks for more rows when it needs them, and
   moves the editor to the place that it talks about. This is the follow-up that one prepared request cannot do.
2. **The context is worth keeping.** If the owner approves, the next step is one more tool of the shared session, `explain_context`. It
   returns what `auto` collects, with its list of unknown things. Then each assistant gets the right rows with
   one call, and the editor still knows nothing about models.
3. **A command that asks a model by itself is deferred** until an evaluation with real models shows that the answers are right often
   enough. `evaluate.py` is ready for it and needs a model, a budget and a reader.

## Alternatives

- **A WebAssembly plugin with `program=` or `http=`.** The questions and saved decisions for programs and servers exist
  already. But a plugin gets bytes and names, and not the rows of the decoder that the user has chosen. It would need a
  decoder of its own.
- **A command in the editor with a configured program.** It is the shortest way for the user. It brings prompts, languages, time
  limits and errors of other programs into the editor, for a use that is not proven yet.
- **Nothing.** An assistant in a shared session finds the rows by itself, with more calls and without the list of unknown things.

## Limits that stay

- A program that gets a question has all rights of the user, also when a plugin asked for it. Only the question is limited.
- Texts of an inspected file can try to instruct a model. The request calls them data, which helps and is no guarantee.
- Without a symbol the start of a function is not known, and the context says so.
- Only x86-64 and AArch64 have rules for what a row reads and writes.

## After a decision

If this is accepted, two issues follow: the tool `explain_context`, and the evaluation with real models. Until then there are none.
