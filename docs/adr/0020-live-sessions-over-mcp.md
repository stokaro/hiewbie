# 0020. Live sessions over the Model Context Protocol

**Status: Proposed for [#262](https://github.com/stokaro/hiewbie/issues/262).** The owner has not decided yet.

## Problem

An AI assistant can read a file by itself, but it does not see what the user sees: the edits that are not saved, the
decoder that was chosen, the cursor, the marked block. The user wants to ask about the code on the screen and watch the
assistant work in the same session.

## Decision

The editor has an endpoint for one local program, and `hiewbie --mcp` is an MCP server that connects to it.

```mermaid
flowchart LR
    A["MCP client with a model"] -->|"standard streams"| B["hiewbie --mcp"]
    B -->|"loopback, with a token"| C["running editor"]
    C --> D["user sees each move and decides about each change"]
```

- **Off until the user shares the session.** The command `session.share` opens a window. F2 starts and ends it. The title
  says `MCP waiting` or `MCP connected` in the place of the version while it is on.
- **The server is a process of its own.** The terminal belongs to the editor, so its standard output cannot carry
  MCP messages. The client starts the server, which may run before the editor shares anything.
- **Loopback and a token.** The editor listens on a free port of 127.0.0.1. A file in the private state directory has the
  port and 32 random bytes. Only the user can read this file, and a program that does not send the token gets nothing. One
  program is connected at a time. The file goes away with the session.
- **Tools, not keys.** The tools read, search, disassemble, move the cursor and mark a block. They check their arguments and
  have limits. There is no tool that types keys, runs a command of the system, opens another file or saves.
- **Every change asks.** `propose_edit` takes the offset, the present bytes, the new bytes, a reason and the revision.
  The editor shows them in a question. Yes puts the change into the edit as one step of Undo. F3 in the window refuses
  all changes without a question. Only the user saves.
- **Revisions.** Each answer names the revision of the bytes that it describes. A call with an older one is refused as
  `stale`, so an answer does not meet bytes that the user changed meanwhile, and a change that is sent twice is not
  applied twice.
- **The user has priority.** A move is refused as `busy` while the user has a window open. Reading still works.

The server speaks the version 2026-07-28 of the protocol, which has no handshake, and 2025-11-25 and 2025-06-18, which begin with
`initialize`.

## Why not a plugin

#262 asked for an optional plugin. A WebAssembly plugin runs for one call, and it can neither wait for a program nor see the
state of the editor between its calls. To give it both would put a listener and the control of the editor into the plugin
contract for one user of it. So the endpoint is a part of the native editor, and it is off until the user shares a session. The
browser editor does not have it, because a page cannot listen.

## What it does not protect against

A program of the same user can read the token file, and it can read and change the file that is open without hiewbie too. The token keeps
out other users of the computer and web pages. What the assistant reads goes to its model, and the client decides where the model
runs. Names, strings and comments of an inspected file can have text that tries to give instructions to the model. The
instructions of the server say that they are data, which helps and is no guarantee. Therefore no tool can save or reach another
file, and the user decides about each change.

## Not in the first version

- Names and comments: the tools read the names of the program and add none.
- More than one client, and a client on another computer.
- Remembered permission for changes.
