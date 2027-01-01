# ADR 0020: A desktop application around the browser editor

- Status: Proposed for [#504](https://github.com/stokaro/hiewbie/issues/504). The owner has not
  decided it. The issue is deferred, and nothing here is part of a release.
- Related: [#503](https://github.com/stokaro/hiewbie/issues/503) for plugins,
  [#505](https://github.com/stokaro/hiewbie/issues/505) for Linux,
  [architecture section 6](../architecture.md#6-frontend-behavior) for the browser editor and
  [ADR 0001](0001-document-storage.md) for storage.

## Context

#504 asks for a commercial application for macOS and Windows that looks like
[Hiewbie Online](https://online.hiewbie.com) and works with local files. It needs native menus and
dialogs, a real save, large files, accessibility, and packages for two stores and direct sale.

The browser editor already has the look, the commands, the plugin views and the keyboard. Its page talks to the
engine through messages to a worker. The engine reads the file in ranges through one imported function.
It cannot write the file of the user, and a page has no native menus.

## Options

| Option | The look and the plugin views | Size of the runtime | Stores | License | Main risk |
| --- | --- | --- | --- | --- | --- |
| **1. System WebView from Rust** ([Tauri](https://github.com/tauri-apps/tauri) or its library wry) | The existing page | None. WebKit and WebView2 belong to the system | Mac App Store: yes. Microsoft Store: as EXE or MSI, MSIX needs a build step of our own | MIT or Apache-2.0 | Two web engines, and WebKit changes with macOS |
| **2. Electron** | The existing page | 115 to 151 MiB of archive per platform (45.8.3) | Both, with a separate build for the Mac App Store | MIT | Size and memory, a Node process, and security updates of Chromium become our releases |
| **3. Rust toolkit**: egui, iced or Slint | To write again, about 8,000 lines of page code and every plugin view | Small | Both | MIT or Apache-2.0. Slint: GPL, or its own royalty-free or paid license | Text, accessibility and native behavior need much work. egui announces breaking changes in new releases |
| **4. Qt** | To write again | Tens of MiB | Both | LGPL with the right to relink, which is hard to keep in a sandboxed store package, or a paid license | C++ beside Rust, and the license |
| **5. SwiftUI and WinUI** | To write twice | None | Both | Part of the systems | Two user interfaces to keep equal, and none for Linux |

Options 3 to 5 lose the main reason of the issue, the look and the behavior of the browser editor. They would
also need their own views for each plugin contract.

## What the probe shows

[`experiments/desktop-host`](../../experiments/desktop-host/README.md) opens the packaged browser editor in a window of the
system WebView and reads and writes the file in Rust. It changes four places in `worker.mjs` and adds 79
lines there. A fifth change is not about files: it tries the faster scheduling of the table. The page and the engine stay as they are.

The scenario opens a file, jumps through it, loads an HXE plugin whose list follows the cursor, edits a byte, saves, reopens and
searches. It ran on hosted runners on 2027-01-01, and the bytes on the disk were compared after each run.

| Measure | macOS 15, ARM64 | Windows Server 2025, x64 |
| --- | --- | --- |
| The scenario, with the right bytes on the disk | Passed | Passed |
| The same in the App Sandbox, ad hoc signature | Passed | Not applicable |
| First view of a file of 1 KiB, 1 GiB and 4 GiB | 0.2 to 0.4 s | 0.1 s |
| 200 jumps through 1 GiB | 3.5 s | 4.3 s |
| Highest memory of all processes, 1 KiB, 1 GiB with the search, and 4 GiB | 355, 402 and 372 MiB | 459, 585 and 489 MiB |
| Search of 1 GiB in the page, with the scheduling of today | 61 s | 62 s |
| The same with a worker that works for 24 ms before each pause | 14 s | 33 s |
| The same search by the engine as native code | 6 s | 6 s |
| Shared memory for portable HEM modules | No. Yes on macOS 27 | Yes |
| Program without the page, and the page | 7 and 19 MiB | 6 and 19 MiB |

- **The size of the file does not matter for navigation**, and the memory does not grow with it. Only the ranges on the screen cross from
  native code to the page.
- **Scans are the weak side.** Today the worker pauses for 16 ms after every 512 KiB, also in the ordinary browser. Without that the
  page is still two to six times slower than the engine as native code. This is the reason for the second step below.
- The save of the probe copies the whole file, which took 2 s for 1 GiB on macOS and 11 to 26 s on Windows. It says nothing about the writer of the terminal editor.
- The native search ran after the one in the page, so the file was in the cache of the system.

Not tested: VoiceOver and Narrator, native menus and dialogs, more than one window, Intel Macs, Windows on ARM64, a real
store package, and recovery after a crash.

## Proposed decision

Option 1, in two steps.

1. **Shell.** Tauri 2 around the existing page, for windows, menus, dialogs, file associations and packages. The page learns
   about a native file at the seams of the probe. Saving uses the staged writer of the crate `hiewbie`
   (`hiewbie::file`), which the terminal editor already has, with its checks for external changes, its recovery
   journal and its metadata rules. The writer of the probe is only a stand-in.
2. **Native engine.** The session crate of the browser editor runs in the process of the application, and the page
   sends it the same messages. Its unit tests already run as native code. This is the way to searches at
   full speed, to files without the limit of safe integers in JavaScript, and to archives and native plugins. The
   bridge is not built, so this step needs a probe of its own.

The browser editor stays the only user interface to maintain. A change of a view reaches both products.

Electron is the fallback if WebKit blocks a required function. The seams are the same there.

## Consequences

- The minimum system is that of its WebView. Each supported macOS version needs a run of the browser scenarios, because
  WebKit comes with the system and cannot be pinned.
- On Windows the installer must bring the WebView2 runtime for systems without it.
- Portable HEM modules need shared memory, which WebKit gave the page on macOS 27 but not on macOS 15. With the native engine
  they can run in the helper process of the terminal editor instead. A sandboxed store build has to show that it may start it.
- A page of a custom scheme must not use a name with forced HTTPS. The probe uses `localhost`.

### What the stores decide

| Rule | Effect |
| --- | --- |
| [App Review 2.5.2 and 2.4.5 (iv)](https://developer.apple.com/app-store/review/guidelines/): no code from outside the bundle that adds functions | The edition in the Mac App Store can have bundled HXE plugins. Loading others is not safe to promise. HEM modules are not either |
| App Review 2.4.5 (vi) and 3.1.1: no license keys, and purchases inside the application only through the store | The store edition and the direct edition need different purchase code. A license of the direct edition cannot unlock the store edition |
| App Review 2.4.5 (vii): updates only through the store | The updater belongs to the direct edition |
| [Microsoft Store](https://learn.microsoft.com/en-us/windows/apps/distribute-through-store/how-to-distribute-your-win32-app-through-microsoft-store): MSIX brings hosting, signing, updates and purchases. An EXE or MSI needs all four from us | MSIX is less work to run, and Tauri does not build it |
| Microsoft Store policy 10.2.2: no dynamic code that changes the described functions | Plugins belong in the description of the product |

The rules were read on 2027-01-01.

## Open decisions of the owner

None of these follows from the code.

1. When the work starts. The issue is deferred until the first tier is accepted.
2. The price and the model: one payment, paid upgrades or a subscription, and a trial.
3. Whether a purchase is valid in one channel only. The rules above suggest this.
4. Whether the edition of the Mac App Store may have fewer functions: bundled plugins only, no HEM.
5. MSIX or EXE for the Microsoft Store.
6. The license of the new components. The engine and the page stay under MIT.
7. The accounts that only the owner can open: Apple Developer Program, Partner Center and a payment provider.

## Next steps after a decision

1. A probe of the native engine behind the same messages, with the search and a file of several gigabytes as the measure.
2. The seams in `web/` with tests in the browser scenario, so that both products use one worker.
3. A Tauri shell with open, recent files, save, external changes and crash recovery, on macOS and Windows.
4. Accessibility with VoiceOver and Narrator, before any work on a store.
5. Packages, signing and the stores.
