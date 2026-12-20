# ADR 0011: Restricted portable execution of original HEM modules

- Status: Accepted; restricted macOS product adapter, broader qualification remains open
- Tracking: [#159](https://github.com/stokaro/hiewbie/issues/159)
- Production delivery: [#253](https://github.com/stokaro/hiewbie/issues/253),
  [#516](https://github.com/stokaro/hiewbie/issues/516), and
  [#517](https://github.com/stokaro/hiewbie/issues/517)
- Previous decision: [ADR 0007](0007-extension-boundary.md)

## Decision

Select a **restricted portable interpreter adapter** for
unchanged x86 PE32 HEM DLLs. The research used the pure-Rust retrowin32
interpreter at upstream revision
`7c9243072755da54054bcaa9e1351371af638ded`, which is the upstream project's
abandonment commit. Production development now uses the hiewbie-owned
[`stokaro/retrowin32`](https://github.com/stokaro/retrowin32) fork, initially
pinned at `b791f836e0f637bbf401734b933e5cd16c28c170` and currently pinned at
`5e63ef66ca64e60d4c8d13ddc3f8801f1319d050`. Maintaining the narrow fork
was selected over copying interpreter files into the MIT workspace: it preserves
the Apache-2.0 boundary and history while the required subset and its notices are
still being established. Reconsider extraction only if the maintained surface
becomes smaller and its file-level provenance is complete.

The fork enters the workspace only through the separate
`hiewbie-hem-portable` crate. The ordinary editor library does not depend on
that crate or on retrowin32; qualified release builds place its child executable
next to the editor instead. The macOS product adapter loads, registers, and
invokes the generated PE32 fixture and user-supplied original modules. The
native Windows helper and portable interpreter share the checked SDK packet
translator in `hiewbie-hem`. The editor uses the shared transaction and F11
paths, while the child process provides the failure and cancellation boundary.
Browser integration and the complete target matrix remain production gates.

Portable admission and compatibility qualification are separate decisions.
Every validated PE32 x86 HEM image may use one generic bounded policy. It
contains checked document reads and proposed writes, editor-owned dialogs,
names, comments, colors and HEM-to-HEM calls, plus the independently safe union
of memory, string, synchronization, time, and compiler-runtime Win32 shims
needed by the qualified artifacts and the generated fixture. It does not grant
ambient filesystem, network, process, device, raw-disk, console, GUI,
dynamic-dependency, managed-runtime, scripting, or unknown-shim authority.
Those operations fail visibly with the module, phase and denied operation.
The narrow `WriteConsoleInputA` bridge accepts at most 256 ASCII key records
into a child-owned queue. Only a completed invocation returns that queue;
the editor delivers its keys after closing the module dialog. It cannot read
the physical console or inject host input directly. Finite guest sleeps advance
the guest's virtual clock, and a bounded background-thread pass lets a
module's queued key reach the bridge before its invocation returns.
Before each invocation the editor may copy the current logical document,
including pending edits, into the child under the exact path returned by
`GetData`. This snapshot uses the same 4 MiB direct-file ceiling and never
opens the host path. A read-only editor grants only reads. Otherwise, the
module may write or truncate its private copy. On successful return, the editor
diffs the result against the unchanged document revision and offers one edit
for review and undo. No guest write reaches the host path before review.
When a legacy text dialog explicitly names a regular file, the editor may copy
at most 4 MiB into one invocation as a read-only grant. A missing named path may
instead become an empty create-only output grant. The child sees only these
in-memory bytes; a successful invocation returns one complete bounded output,
which the editor stages beside the destination and publishes without replacing
a file that appeared after the grant. Direct enumeration, arbitrary paths,
directories, oversized files and overwriting an existing file remain denied.
Modules that generate sibling files without a text prompt may create up to
eight simple-name outputs in private memory, each at most 4 MiB. They may also
append a simple suffix to the exact open-document path. The parent checks
every returned path again and publishes it only beside that document after a
successful invocation, without replacing an existing file. A missing output
may be deleted in the guest without granting deletion of a host file.

A qualification record is evidence for an immutable SHA-256 artifact and one
bounded scenario. Pairing with HIEW or the native helper is stated per
workflow; missing original outputs use an explicit independent model.
Thirty-seven public artifacts currently have such records. F11
offers exact matches as **Qualified** and other validated artifacts as
**Best effort**, with no parity or support claim. F11 and headless may run
either under the same restricted policy. Qualification never
changes runtime authority or a resource ceiling. CI replays all
thirty-seven artifacts when the retrowin32 pin changes and compares
deterministic HEM and Win32 reached-operation traces. A newly reached operation
that is already safe is qualification drift for developers to replay against the applicable
versioned licensed-HIEW reference; it is
not a reason to interrupt the user's command. Adding authority remains a
separate security decision.

Defer static x86-to-Wasm translation. The pinned ARET route failed at its
shared WASI runtime before producing a Wasm artifact. The pinned Theseus
browser example ran, but it did not translate a HEM DLL or exercise the HEM
callback ABI. Reconsider translation only when a pinned tool can run the
generated ABI fixture and one original module through the same review and
failure contract without binary-specific patches.

Retain Unicorn 2.1.4 only as a development oracle. Its independent probe shows
that batching ordinary host calls is effective, but Unicorn is GPLv2, uses a
native library, has no qualified browser path here, and trapped when the test
sandbox denied its macOS cache-line query. It is not selected for an MIT
hiewbie distribution.

This ADR accepts and ships the generic restricted policy and the separate
qualification registry described above. Qualified macOS, GNU/Linux, and
FreeBSD packages carry their same-target
helper; macOS arm64 and an x86-64 process under Rosetta 2 on Apple silicon now
have public-module workflow evidence. Intel Mac hardware, GNU/Linux, and FreeBSD
per-module rows remain untested. An archive built without `--legacy-hem`
reports original HEM loading as unavailable. An opt-in archive now carries a
separate portable worker; its packaged Chrome replay covers PeEntryPointHere
1.05 and XorBlock 1.00 with generated inputs, reviewed edits, Undo/Redo, and
unchanged source files. Broader browser and module qualification remains in
#517.

## Evidence

The experiment separates four claims:

1. Independently generated PE32 hosts and DLLs validate lifecycle, packed
   structures, `_cdecl` callbacks, 64-bit document offsets, relocation, and
   retained guest state.
2. The unchanged original PeEntryPointHere and XorBlock DLLs perform useful
   operations through the fixture gateway. Accepted, canceled, and read-only
   cases have independently expected complete byte results.
3. The shared editor consumes only a reviewed proposal bound to document
   identity, revision, original bytes, and granted ranges. Approval is one
   Undo/Redo command; rejection, cancellation, stale replies, failure, and
   read-only mode change nothing.
4. Native and browser execution are separate. A native interpreter result is
   not a browser result, and a Wasm artifact that requires JavaScript imports
   is not an import-free Wasmi plugin.

The exact probe commands, source revisions, hashes, traces, and limitations are
in the [HEM experiment](../../experiments/hem-loader/README.md). Original HIEW
and HEM binaries are not stored in the repository or CI artifacts.

A separate opt-in production-crate test uses user-supplied PeEntryPointHere
1.05 and XorBlock 1.00 files with one independently generated 1,024-byte PE32
document. It exercises accepted, canceled, and read-only outcomes through the
same packet translator and owned request/reply boundary as the Windows helper.
Under the user's authorization, licensed HIEW 8.63 ran the same original
modules and generated accept-case input. PeEntryPointHere changed the entry RVA
from `0x1000` to `0x1010`, and XorBlock changed `AA BB CC DD` to
`EB FA 8D 9C` for ASCII `A`; both match the portable test exactly. The private
runtime files, license material, local paths, and fingerprints are not retained
in the repository. Cancellation and read-only parity with licensed HIEW remain
unobserved; those two portable cases use independently asserted expected state.

### Route outcomes

| Route | Executed evidence | Decision |
| --- | --- | --- |
| ARET static translation | All seven upstream fixtures failed at the shared WASI runtime. The generated HEM DLL was then accepted by the PE loader, but its exported `Hem_Load` was not recovered and the `--entry` Wasm attempt stopped before C generation | Defer |
| Theseus static translation | Its previously translated WinAPI example printed `hello` in Chromium 159. Feeding the generated HEM DLL to `tc` stopped at the command boundary because `.dll` is not an accepted input suffix | Defer |
| retrowin32 pure-Rust interpreter | Generated HEM ABI fixture, unchanged PeEntryPointHere and XorBlock, native hosts and Chromium worker; the maintained fork separately loads, registers, invokes, runs the HEM unload callback and `DLL_PROCESS_DETACH`, and retires the generated fixture and user-supplied original modules on macOS arm64 | Selected restricted production foundation; frontend and broader corpus qualification remain open |
| Unicorn 2.1.4 | Unchanged PeEntryPointHere on macOS arm64 and Linux x86-64 through six implemented gateway operations; an accepted run makes seven calls | Development oracle only |

### Production implementation

The first production-code checkpoint is deliberately smaller than an editor
adapter. `hiewbie-hem-portable` loads PE32 `.hem` files, runs `DllMain` and
`Hem_Load`, parses the SDK 0.54 registration, and verifies that the registration
record and every returned callback lie inside the loaded module image. The
generated fixture and the two opt-in original modules ran in a native macOS
arm64 process while the fork interpreted the guest x86-32 code; it used no
Windows, Wine, Rosetta, or guest OS.

The runtime exposes only in-memory, read-only copies of the selected modules.
It also accepts bounded copies for exact paths that the user entered in a
legacy text dialog: existing regular files are read-only and missing paths are
create-only outputs. The child never opens the host filesystem. A dirty output
crosses the process boundary only after the guest call succeeds, is staged and
synced in the destination directory, and is published with no-clobber
semantics. A failed, canceled or crashed call publishes no output. The runtime
also accepts `SetFileTime` for the modification time of an existing writable
document grant. It records the value in the guest, sends a bounded metadata
result after a successful call, and applies it only if the editor still sees
the same file identity and revision. Creation and access time changes return
`ERROR_NOT_SUPPORTED`; read-only grants return `ERROR_ACCESS_DENIED`. The
local corpus runner records the input's post-run modification time on the same
terms as the Windows runner, so PE_TIME can be checked against its PE link time.
The runtime denies other filesystem access and enumeration, GUI,
audio, and other host authority through the engine host. The child parses one
versioned resource-policy argument before it opens an image, checks the path
count and reads through absolute bounded readers, then repeats the selected
limits inside the runtime before PE mapping. Defaults remain 16 MiB for each
raw module, 64 MiB for aggregate raw input, nine modules, and a 64 MiB guest
allocation budget; the guest address space defaults to 1 GiB. Native settings
can explicitly select 1 byte–256 MiB per module, 1 byte–512 MiB aggregate
input, one through 64 modules, and 2 MiB–1 GiB of 4096-byte-aligned guest
budget and address space. A complete module SHA-256 can override fields;
its per-module value applies as primary or peer, while one primary artifact
owns the shared aggregate, count, budget, and address-space values. F11, `--run-hem`,
the child reader, and the runtime use the same immutable snapshot. The policy
does not widen the generic HEM/Win32 admission set or the instruction and
host-call ceilings. Native Windows DLL execution does not use this interpreter
policy, and the browser remains under #517.

Guest memory is one flat buffer, which the fork zero-fills on demand: the host
commits a page only when the guest touches it, and an allocation that the host
refuses is an error rather than an abort. Before it maps any image, the runtime
lays out the guest from the PE headers of the module and its peers. An image
whose base is 64 KiB aligned and at or above the budget, and whose page-rounded
end fits the address space, keeps its preferred range. The guest ends at the
highest such end, or at the budget when there is none, and the runtime reserves
everything else above the budget through the fork's `reserve_guest_range`.
The fork's allocator never hands out a reserved range, so stacks, process and
gateway heaps, `VirtualAlloc`, file views, and relocated images stay below the
budget, which still bounds what the guest allocates. The loader takes the
preferred base of an image below the budget when that range is free and
relocates the image otherwise; an image without relocations that cannot load
at its base fails, as on Windows. Under the built-in policy every one of the
37 qualified artifacts loads at its preferred base, from `10000000` to
`2B000000`, where HIEW maps them, and the largest guest is ElTorito's
`2B003000` bytes (688 MiB). An address space at or below the budget keeps the
previous layout, with every image relocated into the budget.

A reservation stops allocation, not access. Guest code can read and write any
address of its flat guest, as it already could below the budget, and the
bulk-memory counter bounds only `REP` string instructions, so ordinary stores
within the instruction budget can touch every page. The worst-case guest
memory of one portable session is therefore the larger of the budget and the
address space: 1 GiB under the built-in policy, reached only by a module whose
preferred image ends near 1 GiB and that touches every page. That is also the
largest guest that settings could select before this layout. The owner chose
this separate ceiling on 2026-12-19 (#1041): the budget stays 64 MiB and the
address space defaults to 1 GiB. The alternatives were to keep the guest at
its budget, with a 64 MiB worst case and every qualified artifact relocated
away from the address HIEW uses, or to raise the budget itself to 1 GiB. The
default address space is one constant, `portable::DEFAULT_ADDRESS_SPACE_BYTES`.

Other current default ceilings include a separate 8 MiB gateway heap,
256 MiB of cumulative requested document reads and writes, 10,000,000 guest
instructions, 16,384 total host calls, 64 MiB of cumulative x86 string-operation
memory work, 16,384 HEM gateway callbacks, 16,384 guest line callbacks,
10,016,385 scheduler steps in each of the initialization, command-execution,
and teardown phases, and 64 KiB of captured stdout. The generic production
policy uses the larger measured Kiewtai instruction, host-call, and
execution-step ceilings for qualified and best-effort modules alike;
qualification does not select a larger budget. Initialization shares one
cumulative phase budget between DLL loading and `Hem_Load`; each command gets
one execution budget, and explicit unload gets a separate teardown budget.
Limit diagnostics name the phase that stopped. The gateway heap is
configurable only from one byte through 8 MiB and uses at most one quarter of
the selected guest-memory budget; cumulative I/O ranges from one
byte through 256 MiB, and both gateway and guest callback calls from one through
65,536. Gateway callback depth is one: a recursive entry is rejected before its
packet pointer is read. Guest line callback depth is also one, and an entry
address outside every registered module image is rejected before execution.
The gateway heap uses a separate guest mapping because retrowin32's process
heap is 1 MiB. The larger bounded mapping accommodates the 4 MiB GetMemory
chunk used by Hashes 1.02 when hashing a complete file. Smaller guest-memory
policies scale the mapping down. The heap zeroes new and grown storage,
tracks exact allocation ownership, preserves a block when reallocation fails,
and coalesces released space. Guest memory access and callback invocation use
checked safe interfaces, and the crate forbids unsafe code.

The [resource sizing record](../evidence/hem/portable-resource-sizing-macos-arm64.json)
separates raw file bytes, PE `SizeOfImage`, the configured budget and address
space, the actual guest size and load address, process RSS, and logical
document size. The checked public inventory still gives no reason to raise the
input defaults: its 29 files total 5,541,376 bytes and its largest file is
Kiewtai at 4,453,888 bytes. A redistributable generated fixture qualifies the
higher supported ranges: one 17 MiB overlay crosses the old file ceiling,
four such modules cross the old 64 MiB aggregate ceiling, and the same run
delegates a Find operation over an 8 GiB logical document. The overlay changes
bounded raw input without changing the fixture's mapped image. The dedicated
Windows CI acceptance builds the fixture and runs this workflow; ordinary unit
tests use small below/at/above budgets. The measured macOS arm64 record reports
first and repeated initialization, retained invocation, and process RSS. With
demand-zero guest memory, the fixture loads at its preferred `10000000` in a
268,697,600-byte guest under the built-in policy. Its one loaded runtime raised
process RSS from 24,199,168 to 36,061,184 bytes, where the zero-filled 64 MiB
guest of the previous record reached 94,306,304 bytes; a guest held at its
64 MiB budget measured 36,028,416 bytes with the image relocated to
`00A16000`. The
four-module case initialized first in 56.231 ms, repeated at p50 57.963 ms,
served a retained invocation at p50 71 us, and its loaded runtime used
302,710,784 bytes of RSS from a 77,758,464-byte process holding the raw inputs,
down from 427,294,720 bytes. Repeated initialization of the small case slowed
from p50 0.996 ms to 2.717 ms in the grown guest and 1.131 ms at the budget; the
production child initializes once, and its first initialization took 3.495 ms
against 5.404 ms before. The much larger RSS after repeated create/destroy
loops is recorded as allocator-retention stress evidence, not as the
production child path, which creates one runtime and exits. retrowin32 does not
expose committed guest pages, so the record keeps the configured and actual
guest sizes apart from RSS rather than inventing a peak guest-use measurement.
Headless replays of all 70 qualification scenarios on macOS 26.6 arm64 in a VM
had the same peak RSS (median 19.0 MiB, Kiewtai 39.5 MiB, the larger of hiewbie
and its helper) with the guest held at a 64 MiB budget, grown to the preferred
bases, and at a 1 GiB budget. `scripts/check_hem_peak_rss.py` keeps this in CI:
XorBlock in a 64 MiB guest, in a guest grown to `2600C000`, and in a 1 GiB
guest must stay within 64 MiB of the first and under 256 MiB. A probe host
that touched every guest page failed it at 618.8 and 1,034.8 MiB.

The first production checkpoint used the same checked packet translator and
owned `Request`/`Reply` values as the native Windows helper. The generated
fixture completes calls across `GetData`, `Menu`, `GetString`, `Find`,
`MarkBlock`, and `Message`; PeEntryPointHere and XorBlock exercise the same
bounded guest heap through unchanged public binaries. The current runtime
builds one generic admission set from the safe HEM bridge and implemented
compiler-runtime shims reached across the qualified scenarios and fixture.
The file name and artifact digest do not select or widen that set. A denied
host operation, a Win32 service outside the generic set, an unknown shim
reference, or a machine with no runnable CPU produces a stable error before an
incomplete handler can run.

The separate `hiewbie-hem-portable-host` binary now owns the interpreter in a
child process and speaks the same framed `FromHelper`/`ToHelper` protocol as
the native Windows helper. It emits only owned requests and blocks the guest
until the parent sends the corresponding typed reply. The child gives image
selection and bounded reads, initialization, each entry call, and teardown 120
seconds of cumulative active execution. Typed gateway round trips pause that
active budget and have a
separate 600-second reply deadline. Either deadline emits a stable diagnostic
and exits the child with status 124, so a stuck guest cannot retain the editor's
runtime boundary. A default regression
proves that a malformed unqualified artifact produces `LoadFailed` without
echoing its bytes or observed fingerprint. A valid byte-distinct artifact is
offered as best effort instead. An opt-in process regression runs the exact
XorBlock 1.00 artifact through load, one prompt, document reads and writes,
return, and unload; the existing headless editor also completed that workflow
through this child and produced the expected 16-byte XOR proposal. Ending the
child owns and discards all interpreter state; the parent can still terminate
that boundary earlier when the user cancels.

The qualification registry records measured coverage independently of
runtime permissions. Thirty-seven exact public artifact identities now cover
PeEntryPointHere 1.05, XorBlock 1.00, AddBlock 1.00, SubBlock 1.00,
FileWalker 1.12, mbytes2csrc 1.00, CheckSumAdjust 1.33, LibView 1.01,
ElTorito 1.00, nineteen dosprog modules (GOTO 0.001a,
BLOCK 1.00, BL_MD5 1.00, MBYTES2 1.00, CRACK 0.004a, PE_SPLIT 1.00,
PE_WIN9X 1.00, KBD_CYR 0.001a, CURSOR 0.001a, BL_FILE 1.00, LOCATE 0.001a,
PE_TAIL 1.00, PE_TIME 1.00, PE_RWE 1.00,
PE_TAILS 1.00, PE_HINTS 1.00, PE_OVL 1.00, PE_ASLR 1.00, and BASE64 1.00),
Kiewtai 0.5,
HEM SDK Sample1 1.20 plus Sample2 1.01, Merces CopyAs 2.00 plus Hashes 2.00,
the SVD CopyAs 1.00, Hashes 1.02, and Keyhelp 1.02 rebuilds, and the Taviso
hiewkey 0.1 author release. The CopyAs marked-block
clipboard matches the [same-artifact HIEW 8.63 run](../evidence/hem/svd-copyas-hiew-863.json),
and the Hashes complete-file and block digests match their
[same-artifact HIEW run](../evidence/hem/svd-hashes-hiew-863.json).
The [SVD Keyhelp same-artifact run](../evidence/hem/svd-keyhelp-hiew-863.json)
selects Ctrl+Backspace and opens HIEW's file history; the portable guest
returns the same key record through the owned protocol and leaves bytes
unchanged.
The [author-release Keyhelp run](../evidence/hem/taviso-hiewkey-hiew-863.json)
confirms the same selection and visible file-history effect for its distinct
public artifact on the same input. Its `InitOnceExecuteOnce` import runs through
the general fork implementation, without a module-specific emulator shortcut.
The [KBD_CYR hook replay](../evidence/hem/kbd-cyr-portable.md) uses an
independently generated PE32 program image and the general fork's console
input API. Its modified key records match the native helper; the licensed
HIEW 8.63 Hex-edit run separately confirms the visible `A0` byte. The
[CURSOR screen-hook replay](../evidence/hem/cursor-portable.md) passes bounded
`CHAR_INFO` cells through the resident guest and matches three exact attribute
spans reported by the native helper; licensed HIEW 8.63 separately shows the
recolored row. The helper
captures bounded text clipboard data as an owned protocol value instead of
exposing the host clipboard. Sample1 and Sample2 remain loaded in one interpreter instance;
Sample1 obtains Sample2's gate by short name and invokes it through the checked
packet translator. A process regression proves that provider path through the
same framed protocol used by the editor.
Kiewtai's current CRT discovers the fork's implemented fiber-local storage and
SList operations through `GetProcAddress`; the generic safe shim set includes
those late-bound calls and `FreeLibrary` through clean process detach. The macOS
CI jobs download every digest-pinned artifact, run all seventy scenarios
covering the thirty-seven artifacts, and compare their HEM/Win32 traces. At
the `5e63ef66` pin, which maps modules at their preferred bases, every trace
matched the previous record; only the engine revision changed. BL_FILE
replays the marked block and checks that its sibling output bytes match the
licensed HIEW 8.63 and native-helper record. A declined file prompt produces
no output; the successful call then starts a clean child. PE_TAIL identifies
the first PE32 section tail at file offset 704 with the same dialog text as
licensed HIEW 8.63 and the native helper. CopyAs replays its
marked-block menu and checks the exact owned clipboard text under the default
resource profile. A separate [Windows clipboard observation](../evidence/hem/copyas-clipboard-oracle.json)
confirms that licensed HIEW 8.63 copies the same 47-character text for this
block. The public [CopyAs screenshot](https://github.com/merces/hem-copyas/blob/main/assets/hem-copyas_200.png)
provides additional visual reference for the choice list, without being
redistributed here. [LOCATE](../evidence/hem/locate-portable-hiew-863.md)
checks the saved offset and comment against the licensed HIEW 8.63 and native
helper records while normalizing only the open document's absolute path.
The [PE_TIME replay](../evidence/hem/pe-time-portable-hiew-863.md) matches the
recorded dialogs. A [paired HIEW 8.63 metadata replay](../evidence/hem/pe-time-mtime-hiew-863.json)
also confirms that the unchanged generated input receives the PE link time as
its file modification time.
The [PE_RWE replay](../evidence/hem/pe-rwe-portable.md) checks all four section
flags on a reviewed copy against the generated PE model, the native Windows
helper's corpus result, and a paired licensed HIEW 8.63 run on the same input.
The [PE_TAILS replay](../evidence/hem/pe-tails-portable.md) checks all four
section virtual sizes against their raw sizes, the helper's corpus result, and
a paired licensed HIEW run on the same generated input.
The [PE_HINTS replay](../evidence/hem/pe-hints-portable.md) confirms the same
two dialogs and writes import hints from the active host's `kernel32` export
table. The native Windows and portable emulated tables have different export
indices, so their output PE bytes are recorded separately.
The [PE_OVL replay](../evidence/hem/pe-ovl-portable.md) checks Goto, Save,
and Strip against the paired licensed HIEW 8.63 run on one generated PE32 file
with a 64-byte overlay. The portable editor stages Strip as a reviewed copy.
The [bounded-decoder follow-up](../evidence/hem/portable-unload-711.md) removes
the five-second portable-child unload timeout observed after PE_RWE,
PE_TAILS, and PE_HINTS and reports the specific failing teardown stage.
The [self-modifying-code follow-up](../evidence/hem/portable-self-modifying-714.md)
then revalidates decoded blocks against guest bytes and checks clean detach
for all three modules on macOS arm64.
Kiewtai's F11 regression separately repeats Kiewtai's names/color workflow. A second exact
Kiewtai regression selects its GIF parser, which is not part of the recorded
qualification trace, and proves that a safe unrecorded scenario is admitted
instead of being blocked by qualification evidence.

The lifecycle test invokes one initialized module twice, runs its optional
`_cdecl` unload callback exactly once, rejects later calls, and starts a clean
successor instance. The runtime keeps all guest pointers on its side of that
boundary. A failed guest call retires that instance: later entry and unload
calls are rejected without re-entering the guest, while a separately created
successor starts with fresh machine and gateway state. The original XorBlock
regression also sets a three-byte cumulative I/O ceiling: its first four-byte
read stops the call before the exchange can publish bytes, retires the
instance, and leaves a clean successor able to complete the operation. A
separate one-call profile stops XorBlock's next gateway entry before packet
decoding and likewise publishes no bytes.

The successor regression additionally injects each error that can escape one
loaded command through the portable wrapper: an invalid guest span, denied
host authority, cumulative gateway I/O, gateway call count, gateway reentry,
the scheduler, and an interpreter error. Every case retires the instance,
rejects later entry and unload, and leaves a new instance able to run and
unload. Separate teardown cases cover a rejected Win32 call and a scheduler
limit; both end the old instance before the same clean-successor check. Empty,
truncated, and overflowing DOS-header inputs fail during loading before guest
entry and do not poison a later instance.

The macOS, GNU/Linux, and FreeBSD packages place a same-target child next to the
editor. Normal F11 and `--run-hem` startup select it without an environment
override, use the same editor-owned dialogs and transaction review as the
Windows helper, and let the user terminate the child without terminating the
editor. Each thin macOS helper is signed and notarized separately; the
universal candidate joins and revalidates the tested slices. Linux and FreeBSD
minimum-runtime guests execute the typed child protocol with an unqualified
generated module, without claiming a public-module replay. The child now owns
automatic active-execution and gateway-reply deadlines for initialization,
entry, and teardown. The #516 runtime regressions cover every admitted failure
class and the bounded DLL process-detach lifecycle. #517 owns the browser worker
and repeated-prompt/cross-boundary callback qualification. #609 recorded
the macOS corpus, per-module results and profile counts.

### Original-module results

At each positive host, PeEntryPointHere changed only the generated PE entry
point from RVA `0x1000` to `0x1010` in the retrowin32 replay. XorBlock changed
the four-byte marked block with ASCII mask `A`. Decline/cancel and write-denial
cases preserved every byte. Machine-readable native macOS, Linux, and Chromium
worker records agreed for the retrowin32 cases. A separate machine-readable
[Windows helper reference](https://github.com/stokaro/hiewbie/blob/0f71ef1e/docs/evidence/hem/windows-helper-reference.json)
records 14 scenarios over nine modules on Windows Server 2022 under WOW64.
Its PeEntryPointHere and XorBlock inputs differ from the portable replay, so it
is an ABI and behavior reference rather than a byte-for-byte cross-host
agreement claim. The independent Unicorn probe uses a separately generated
document and changes only the entry point from RVA `0x1000` to `0x1040`.

The production [corpus records](../hem-corpus-results.md) have all 34 included
variants passing on macOS arm64 and with x86-64 binaries under Rosetta 2 on
Apple silicon; SECTOR is excluded. The [qualification record](../evidence/hem/portable-qualified-traces.json)
binds 37 exact public artifacts and 70 behavioral scenarios to their digests,
reached services, and resource profiles. The [catalog replay](../evidence/hem/macos-catalog.md)
checks SubBlock, AddBlock, FileWalker, mbytes2csrc, BASE64, CheckSumAdjust,
LibView and ElTorito through the CLI and F11. The catalog mbytes2csrc artifact has a different identity and menu
from MBYTES2. Six additional runtime calls use the existing virtual clock,
guest module and heap metadata, reversible guest pointer values and
single-processor critical section initialization. They grant no host clock,
library loading or file access. CheckSumAdjust, LibView and ElTorito add
unnamed file views, `wsprintfA` and complete pointer probes. A view is a
private copy of a granted file; a writable view also needs a write grant and a
handle opened for writing, and its bytes return as a proposal for review.
HIEW lets CheckSumAdjust write the file itself. With a read-only document
hiewbie denies the writable view and stops the module, which is stricter than
HIEW. The dialog names the module and the refused change; the owner approved
this difference as [HEM-01](../ux-deviations.md#hem-01). On input that is not
a COFF library LibView throws a C++ exception. The fork dispatches it through
the guest's own handler chain with `RaiseException` and `RtlUnwind`, and the
module reports "This is not a valid LIB file" as
[licensed HIEW 8.63](../evidence/hem/libview-invalid-hiew-863.json) does. GOTO,
BLOCK, and BL_MD5 match direct
licensed-HIEW replays. PE_SPLIT matches the six files created by licensed HIEW 8.63
on the same generated input while leaving the source unchanged.
PE_WIN9X matches the [licensed HIEW 8.63 byte result](../evidence/hem/windows-hiew-comparison.json)
on the same generated PE32 input: only the OS-major and subsystem-major fields
change to 1 and 4. Separate declined and read-only invocations leave the source intact;
the following successful invocation publishes a reviewable copy. LOCATE now
passes its generated-input corpus checks, including the saved offset and comment;
its original run is also in the linked HIEW comparison record.
The separate [macOS x86-64 record](../evidence/hem/corpus-results/macos-x86_64.json)
uses x86-64 editor and child binaries under Rosetta 2. This is target-binary
evidence, not an Intel Mac hardware result.
The [MBYTES2 live clipboard replay](../evidence/hem/mbytes2-live-clipboard.md)
reads the complete text while HIEW is running and matches the portable
Byte-to-C result exactly on the same generated block. The earlier post-exit
snapshot had missed this text. PE_TAIL's separate document-snapshot scenario still
uses an independent model. The [PE_HINTS paired replay](../evidence/hem/pe-hints-portable.md)
checks that only the two import-hint words change and records the different
export indices used by native Windows and the pinned builtin `KERNEL32.dll`. The
[PE_OVL paired replay](../evidence/hem/pe-ovl-hiew-863.json) on the same generated input confirms
the `E00` goto destination, exact 64-byte export, and 3584-byte result after
strip. HIEW changes its open file directly; the portable backend stages the
same bytes for review and leaves its source unchanged until approval. This is
output agreement for three operations, not a claim of full dialog parity. Kiewtai and
the SDK pair match
native-helper records that independently match licensed HIEW 8.63. CRACK writes
the same three byte-difference rows as its native-helper and licensed-HIEW
scenario through a bounded input copy and create-only output grant. For other
platforms, corpus rows remain untested or blocked with an explicit reason;
SECTOR remains excluded. A passed best-effort variant is
still not called **Qualified** until its exact reached-operation trace is
reviewed and recorded.

The production [macOS arm64 metrics](../evidence/hem/portable-production-macos-arm64-metrics.json)
separate child startup from retained execution and prompt wait. They record 100
samples for cold helper readiness, warm invocation, and forced child
termination, plus process RSS and cumulative instruction, host-call, gateway,
and copied-byte counters. The checked-in recorder and exact public artifact
identity make the baseline reproducible; it is not evidence for another host.

The shared-editor replay starts from a logical snapshot containing pending
edits. It accepts a PE-header write outside the current section and a bounded
marked-block write, but only within the host grant. Twenty browser fault cases
publish no proposal and retire their review tickets; a fresh worker must then
produce the validated normal result.

### HEM service matrix

This matrix covers all 24 meaningful gateway services in SDK 0.54 plus the
reserved null service. “Fixture exact” means exact only within the generated,
bounded document model. “Scripted” or “no-op” is an emulation difference, not
compatibility. A service may enter the generic runtime policy only after an
independent safety review; reaching it in a qualified workflow records evidence
but does not grant it. Unlisted behavior is never inferred from a zero return
value.

| ID | HEM gateway service | Experimental behavior | Evidence status |
| ---: | --- | --- | --- |
| 0 | `Null` | Fixture rejects it with `-1` | Denied by code; not dynamically reached |
| 1 | `GetData` | Returns bounded synthetic or shared-editor snapshot metadata with 64-bit fields | Fixture exact; both original modules reached it |
| 2 | `GetHem2HemGate` | Returns the checked gate of an already loaded, qualified peer with the requested short name; otherwise reports not found | Production exact for SDK Sample1 1.20 calling Sample2 1.01 in one guest |
| 3 | `GetMemory` | Returns zeroed, four-byte-aligned storage from a bounded gateway heap; exhaustion and oversized requests fail with `-1` | Production-crate allocator; XorBlock reached it |
| 4 | `FreeMemory` | Releases only an exact live allocation and coalesces adjacent space; foreign or repeated pointers fail with `-10` | Production-crate allocator; XorBlock reached it |
| 5 | `FileOpenForWrite` | Grants staged writes or returns `-17` in the read-only case | Fixture exact; both original modules reached it |
| 6 | `FileRead` | Copies only a checked range from the private staged document; bad ranges and pointers return `-1` | Fixture exact; both original modules reached it |
| 7 | `FileWrite` | Updates only the private staged document and returns zero; bad range, pointer, or grant returns `-1` | Fixture exact; both original modules reached it |
| 8 | `Message` | Production profiles forward an owned request to the parent and copy back the typed reply | PeEntryPointHere and both SDK samples reached it; research browser probe remains scripted |
| 9 | `Window` | Production profiles forward the bounded rows and typed reply | SDK Sample1 reached it |
| 10 | `Menu` | Production profiles forward the bounded choices and typed reply | dosprog GOTO, BLOCK and MBYTES2, Kiewtai, and SDK Sample1 reached it |
| 11 | `GetString` | Production profiles forward bounded text input and copy back the reply | dosprog BL_MD5 and SDK Sample1 reached it |
| 12 | `MessageWaitOpen` | Fixture returns zero without opening or updating a wait UI | Simulated success; XorBlock reached it |
| 13 | `MessageWaitClose` | Fixture returns zero without closing or updating a wait UI | Simulated success; XorBlock reached it |
| 14 | `IsKeyBreak` | Fixture always returns zero instead of polling host input | Simulated success; XorBlock reached it |
| 15 | `SetErrorMsg` | Production profiles forward the bounded error text as an owned note | dosprog GOTO reached it |
| 16 | `GetStringDual` | Production profiles forward bounded text/byte input and copy back the reply | XorBlock and dosprog BLOCK reached it; research browser probe remains scripted |
| 17 | `GetFilename` | Fixture rejects it with `-1` | Deferred; not dynamically reached |
| 18 | `ReallocMemory` | Grows, shrinks, or moves an owned allocation, zeroes growth, preserves the old block on failure, and rejects foreign pointers with `-1` | Production-crate allocator; not dynamically reached by the two original modules |
| 19 | `MarkBlock` | Fixture rejects it with `-1` | Deferred; not dynamically reached |
| 20 | `Names` | Production profiles translate bounded name operations to owned requests and proposals | Kiewtai reached it |
| 21 | `Global2Local` | Maps only the generated PE section range; outside addresses fail | One direction reached by PeEntryPointHere; generated round-trip only |
| 22 | `Local2Global` | Maps only the generated PE section range; outside addresses fail | Generated round-trip only |
| 23 | `Find` | Fixture rejects it with `-1` | Deferred; not dynamically reached |
| 24 | `ColorMarker` | Production profiles translate bounded colored ranges to owned proposals | Kiewtai reached it |

The generated ABI fixture separately covers initialization and unload, packed
structures, `_cdecl` callbacks, retained globals, relocation, and two 64-bit
gateway round trips. The original modules also set a reload return flag. The
fixture records it, but only the shared-editor test scaffolding proves that a
canceled or rejected review does not apply the staged bytes. Static Win32
imports outside the calls dynamically reached by these scenarios remain
unqualified even when the interpreter supplies a shim.

### Static Win32 import classification

XorBlock imports 50 named `KERNEL32.dll` symbols. Inspection of the exact
retrowin32 revision finds ordinary, non-`todo!` handlers for 43 names and seven
handlers that still panic through `todo!()`:

| Panic-stub import | Consequence |
| --- | --- |
| `TerminateProcess` | A guest call can terminate the interpreter path through an unhandled stub |
| `GetOEMCP` | Locale initialization may reach an unimplemented code-page query |
| `RtlUnwind` | Exception unwinding is unimplemented |
| `LCMapStringA`, `LCMapStringW` | Locale string mapping is unimplemented |
| `GetStringTypeA`, `GetStringTypeW` | Locale character classification is unimplemented |

The checked dynamic trace instruments the single emulator shim dispatcher and
records both the guest return address and `Shim.name` immediately before each
call. The pinned loader relocated XorBlock to `0x00210000..0x0021c000`, allowing
the reducer to separate module-origin calls from the generated host's calls.
All three accept, cancel, and read-only scenarios completed their exact guest
contract. Each made 40 module-origin Win32 calls across the same 22 unique
imports. All 22 reached ordinary shims; none reached the seven panic stubs.
The generated host's five unique calls were retained separately and are not
attributed to XorBlock.

The [50-row import matrix](../evidence/hem-retrowin32-xor-win32-trace.json)
classifies 22 shimmed/reached imports, 21 shimmed/unreached imports, and seven
panic-stub/unreached imports. An unreached shim remains unqualified for a future
scenario, and the seven panic stubs remain explicitly unsupported even though
the three recorded scenarios avoided them.

That matrix describes the inspected upstream research revision. The maintained
fork implements `GetOEMCP`, replaces the ASCII-only conversion path with
bounded Windows-1252 and UTF-8 conversion, and corrects the `NEG` sign and
overflow flags reached by the generated fixture's signed decimal formatter. It
also implements and unit-tests the fixture-reached XMM operations `MOVUPS`,
`MOVDQA`, `PXOR`, `MOVQ`, `PCMPEQB`, `PAND`, `PANDN`, `POR`, `MOVDQU`, `MOVSS`,
`MOVLHPS`, and `SHUFPS`. Its x86 dispatcher now has a host-selected Win32
allowlist and turns unlisted services and unknown shim references into stable
errors before dispatch. Hiewbie supplies one generic allowlist assembled from
independently safe compiler-runtime services; it is not selected by artifact
identity. The historical panic-stub imports remain unsupported and unreachable;
they are not qualified as implementations.
The newer fork also makes its implemented fibers, SList, and DLL-lifecycle
services visible to guests that probe them dynamically. Kiewtai therefore takes
that modern CRT route instead of the legacy fallback used by the earlier fork
revision; the exact-artifact regression covers both the result and unload.

Before mapping an external PE image, the fork validates the DOS and PE headers,
optional header, data directories, section raw and image ranges, entry point,
import descriptors and thunks, IAT slots, symbol strings, and relocation blocks
and targets. Invalid or overlapping external layout is rejected before guest
memory is changed. The Windows fibers API-set contract reached by the generated
fixture is resolved internally to the existing `kernel32` implementation; it
does not grant a filesystem read for the API-set DLL name.

The fork's process heap records exact live allocations. Exhaustion, oversized
requests, invalid pointers, and double frees now return Win32 failure values
without panicking or reading an attacker-selected header. A failed
`HeapReAlloc` preserves the old allocation, and released neighbors coalesce for
reuse. This bounds the original-module `HeapAlloc`/`HeapFree` path and the
generated fixture's `HeapReAlloc` path to the configured guest memory.

### Host matrix

The table includes research and production checkpoints. Per-variant
corpus results on both macOS targets advanced from
[20 of 26 at `7c68dbaa`](https://github.com/stokaro/hiewbie/blob/b0e828fb/docs/hem-corpus-results.md)
to [22 at `9a7dfef0`](https://github.com/stokaro/hiewbie/blob/710cd90f/docs/hem-corpus-results.md)
and [25 at `98068305`](https://github.com/stokaro/hiewbie/blob/2786d041/docs/hem-corpus-results.md).
The [CURSOR replay](../evidence/hem/cursor-portable.md) resolved the last
failed row. The [generated matrix](../hem-corpus-results.md) at `5e01a543`
reported 26 passes on each target. The [catalog replay](../evidence/hem/macos-catalog.md)
adds five passing variants to both columns. Count trace profiles separately. The
x86-64 [11-profile record](../evidence/hem/macos-x86_64-qualification.json)
at `699c55eb` and the [30-profile replay](https://github.com/stokaro/hiewbie/pull/748)
are earlier checkpoints of the trace suite. See the [F11 comparison](../evidence/extension-discovery.md)
for the scope of each frontend and helper.

At `0f484e99`, the [Intel](https://github.com/stokaro/hiewbie/actions/runs/50670120963/job/156352101025)
and [ARM64](https://github.com/stokaro/hiewbie/actions/runs/50670120963/job/156352101083)
macOS jobs each replayed
[70 profiles covering 37 artifacts](../evidence/hem/portable-qualified-traces.json)
without trace drift. These hosted jobs have a different scope from the
public-corpus matrix, the earlier Rosetta run and testing on physical
Intel Mac hardware.

| Host | Interpreter evidence | Other evidence | Status for this decision |
| --- | --- | --- | --- |
| macOS arm64 | retrowin32 native and Chromium 159 worker passed both modules; the maintained fork loaded, registered, repeatedly invoked, and unloaded the generated Rust fixture and locally supplied original modules through the shared typed gateway in production Rust code, then started a clean fixture successor | Unicorn native passed PeEntryPointHere; licensed HIEW 8.63 accept-case output matched both original-module runs | Research executed; production loader/lifecycle/gateway checkpoint executed locally |
| Linux x86-64 | retrowin32 native passed both modules; the production package gate executes the child protocol | Unicorn native passed PeEntryPointHere | Research modules executed; production package and protocol startup executed; production module replay untested |
| Windows x86 under WOW64 on x64 | The machine-readable helper record covers 14 scenarios over nine modules on Windows Server 2022 10.0.20348.5499 | Native x86 helper reference; not the portable interpreter | Executed ABI reference |
| Browser | Chromium 159 worker passed both modules through a JavaScript-importing Wasm artifact | Wasmi validation passed; empty instantiation failed on imports | Executed browser research |
| macOS x86-64 | An earlier run passed 69 qualification scenarios. All 34 included public-corpus variants passed under Rosetta 2. See the hosted replay above for current trace coverage. | No physical Intel Mac run | Target binary executed under Rosetta and on a hosted Intel runner |
| Windows x64 portable interpreter | [Generated fixture, CLI and F11](https://github.com/stokaro/hiewbie/actions/runs/50670120963/job/156352101265) at `0f484e99` | Native WOW64 evidence is separate | Generated tests passed. No public corpus replay through this interpreter. |
| Windows arm64 portable interpreter | [Generated fixture, CLI and F11](https://github.com/stokaro/hiewbie/actions/runs/50670120963/job/156352101098) at `0f484e99` | [The ARM64 editor with the i686 Windows helper](0012-windows-hem-helper.md#packaged-windows-arm64-replay) passed XorBlock and PeEntryPointHere under #572 | Generated tests passed. No public corpus replay through this interpreter. |
| Linux arm64 / RISC-V | Production release guests execute the packaged child protocol | No public module replay | Package and protocol startup executed; production module replay untested |
| FreeBSD x86-64 / arm64 | Production release guests execute the packaged child protocol | No public module replay | Package and protocol startup executed; production module replay untested |

Untested portable-interpreter rows remain visible and are not silently removed
because a dependency or hosted runner lacks support.
[#609](https://github.com/stokaro/hiewbie/issues/609#issuecomment-7775629971)
closed on the macOS corpus. The Windows ARM64 helper and the
[interactive Windows desktop](0012-windows-hem-helper.md#desktop-qualification)
have their own evidence under #572 and #574.

## Required production adapter and transaction boundary

The current shared-editor replay is test scaffolding for the contract below,
not an implemented product adapter. In particular, it checks document
identity, revision, original bytes, grants, limits, and read-only state, but it
does not yet authenticate or bind a module identity. The following paragraphs
are production requirements rather than present-tense capability claims.

The interpreter must own 32-bit guest addresses, module globals, Win32 handles,
the PE image, stack, heap, and callbacks. No guest pointer crosses into Rust or
JavaScript as a host pointer. The adapter decodes each one-byte-packed request,
validates its version and size, then copies only bounded values or buffers.
Document offsets remain 64-bit.

Each invocation must read one immutable logical document revision, including
pending editor changes, and writes into a private read-your-writes view. The
guest can propose changes but cannot publish them. The host validates the
module identity, ticket, document identity and revision, grant, original bytes,
limits, and read-only state before presenting the review. User approval applies
all effective bytes as one ordinary editor transaction. Navigation, reload,
names, comments, colors, and UI effects need separate typed proposals; a reload
flag cannot commit a canceled write.

The browser fixture demonstrates one scripted interactive prompt per original
module invocation. It suspends guest progress in a worker while a host-owned
page accepts, cancels, aborts, or withholds the reply until timeout. Cancellation
resumes the active invocation and publishes no byte proposal; abort and timeout
retire the worker and a clean successor still completes. A research PE32
fixture also invokes a guest callback before its containing HEM gateway returns
and validates the callback return and payload. That older callback remains
entirely inside the emulated x86 address space and is retained as ABI evidence.
[Nested-callback evidence](../evidence/hem-retrowin32-nested-callback.json)
records the exact generated artifacts and result.

The production generated Rust fixture now exercises the other boundary. Its
60-byte Menu packet supplies no line table and instead names a guest `_cdecl`
line callback plus an opaque data value. The shared Rust gateway suspends packet
translation, asks the maintained retrowin32 machine to run that callback on the
current guest thread, reads the returned guest string, and then resumes the
original HiewGate call. The regression obtains every generated menu line this way on
two retained invocations, records 50 line calls, unloads the module, and starts
a clean successor. The first line calls HiewGate again while the outer Menu
request is active. The retrowin32 regression separately proves that the same
installed host callback can be reentered through guest code. A separate
one-call profile returns a stable service error on the second line and unloads
normally.

The production profile permits one nested HiewGate entry from one registered
guest callback and rejects a third gateway depth or a second nested guest
callback. The generated fixture also asks two sequential questions in one
invocation through the portable child; the headless adapter and native F11 test
accept the first and cancel the second without changing the document. #517
still owns the browser path, late replies to retired workers or tickets, and
qualification of any deeper callback pattern. The restricted runtime already
separates gateway wait from active execution, retains module state only within
an explicit child instance, and resets that state when the child ends. Document
rollback does not pretend to roll back module globals.

## Decision adoption

The research decision adopts a deliberately narrow profile because unchanged
modules completed useful operations, the single-prompt worker path has explicit
accept/cancel/abort/timeout evidence, unsupported service and continuation
boundaries are recorded instead of simulated, and concrete implementation
ownership is assigned below. Browser prompts and callback patterns beyond the
single bounded nested gateway entry remain deferred production acceptance, so
this adoption does not
qualify a production backend or relax any untested host-matrix row.

## Enforced experimental limits

The native fixture supervisor uses a 15-second process deadline, 500,000 guest
steps, and 64 KiB of combined output. The browser worker separates an eight-
second initialization budget, 15 seconds of active execution, five seconds of
prompt wait, 500,000 guest instructions, 64 KiB of combined output/logging,
4 KiB of returned diagnostics, 64 KiB per virtual file, 192 KiB of aggregate
reads, and 32 open callbacks. Its Wasm memory maximum is 320 MiB.

These are experiment limits, not automatically sufficient production limits.
The production-crate checkpoint now separately bounds input images, guest
memory, gateway heap, cumulative requested document I/O, instructions, host
calls, x86 string operation memory work, scheduler steps for initialization/execution/teardown,
gateway callback count/depth, and captured stdout. The child additionally
enforces separate active-execution and gateway-reply deadlines; frontend
cancellation and late-ticket handling remain under #517. The bulk-memory
counter is shared by every guest thread and charges each byte read or written
by `REP` string instructions before the next iteration. This closes the gap demonstrated by a
2 MiB `REP STOSB`, which one instruction counter could not bound.
The browser artifact is 2,075,504 bytes and used about 258 MiB of Wasm linear
memory in the six original-module cases. The production path uses a 64 MiB
guest allocation budget within an address space that grows only to the modules'
preferred bases, rejects malformed loader inputs, bounds callback
depth, recovers from teardown failures, runs both the HEM unload callback and
Windows process detach, and packages same-target helpers on the supported Unix
targets. #517 owns the remaining native/browser UI bridge, browser prompts,
deeper gateway reentry and browser measurements. #609 recorded the macOS
corpus qualification.

The generated native HEM lifecycle was also measured through the exact
retrowin32 x86-emu CLI on macOS arm64. A cold process took 83.5 ms; 100
subsequent new-process runs had p50 15.4 ms and p95 30.9 ms, with 9.24 MB peak
RSS in a separate timed run. These are end-to-end process starts, not command
latency for a retained plugin instance. A clean target build with a warm Cargo
registry took 56.06 seconds and reached 616 MB maximum RSS. The raw samples and
build scope are retained in the evidence records.

The Unicorn oracle maps 144 KiB of guest memory. With ordinary gateway calls
handled inside the callback, 200 warm PeEntryPointHere operations at each base
had p50 0.449–0.452 ms and p95 1.714–19.110 ms on the measured macOS run, and
p50 0.513–0.557 ms and p95 0.807–0.858 ms on Linux. Peak process RSS was 35.0
MB and 35.9 MB. The large macOS p95 spread is retained rather than discarded;
these measurements include Python and the emulator, exclude real UI and disk
I/O, and have no native Windows timing baseline. The compact record is produced
from both complete raw reports by a checked deterministic reducer.

## Licensing and provenance

retrowin32's top-level repository at the inspected upstream revision declares
Apache-2.0. That revision is the upstream abandonment commit. The exact native
`x86-emu` CLI research graph has 62 packages: 27 workspace packages and 35
registry packages. All registry license expressions provide permissive terms;
the graph contains neither `unicorn-engine` nor SDL. The maintained fork retains
the Apache-2.0 license and upstream history. Its initial locked
`hiewbie-hem-portable` normal/build graph has 59 unique package/version lines
and also excludes `unicorn-engine` and SDL.

The upstream workspace package manifests do not declare package-level licenses
and rely on the root Apache-2.0 file. The hiewbie-owned fork retains that root
license, file-level provenance, and an alteration statement. Each qualified
macOS, GNU/Linux, and FreeBSD package includes the locked target-specific helper
graph and retained notices; every target passes the same inventory and packaging
gates.
The browser experiment uses an explicit external patch and does not add its
source or binary to a hiewbie release.

Unicorn is GPLv2 and remains an external development tool. pefile 2024.8.26 is
MIT and is used only by the opt-in inventory and Unicorn probes. ARET and
Theseus are external research inputs with their own dependency graphs; their
licenses do not transfer to hiewbie's independently written fixtures.

Original modules retain their authors' terms. Public download does not establish
redistribution permission. Replays accept user-supplied paths, verify exact
hashes, and retain only metadata and independently generated expected results.

## Production follow-up ownership

- [ADR 0012](0012-windows-hem-helper.md) covers the shipped Windows x64
  adapter. [#253](https://github.com/stokaro/hiewbie/issues/253) schedules
  the native SDK, source-compatible rebuilds and broader original-module
  support after the required #1 outcomes and evidenced #98 acceptance.
- [#516](https://github.com/stokaro/hiewbie/issues/516) delivered the restricted
  portable x86/PE runtime, HEM gateway, optional packaging/provenance, bounded
  lifecycle, and visible native-host evidence matrix.
- [#517](https://github.com/stokaro/hiewbie/issues/517) owns the shared native
  terminal and browser transaction/UI bridge, asynchronous dialogs, F11
  diagnostics, browser worker/packaging, and frontend runtime qualification.
- [#250](https://github.com/stokaro/hiewbie/issues/250) tracks the HEM
  inventory and source availability. [#98](https://github.com/stokaro/hiewbie/issues/98)
  owns final acceptance across shipped artifacts. Both remain open.
  The completed #83, #97, #82 and #96 contracts remain inputs for future work.

The implementation stories have explicit production outcomes and automated
acceptance criteria; they are not research placeholders. #159 owns this
completed research decision. The restricted #516 runtime and #609 macOS
corpus each have independent results. #253 and #517 remain separate.

## Consequences

- Useful unchanged original HEM execution is demonstrated without Windows,
  Wine, Rosetta, or a full guest OS on the tested macOS, Linux, and browser
  paths.
- The selected direction uses a hiewbie-owned retrowin32 fork as the portable
  pure-Rust CPU/PE foundation and one host-owned transaction model. It does not
  reproduce original HIEW UI.
- Static conversion remains available for future reconsideration but is not a
  dependency of production HEM work.
- The initial compatibility claim stays narrow and module/service-specific.
  Unsupported modules remain visible with actionable diagnostics.
- Legacy file workflows receive only user-named, per-invocation copies. They do
  not gain ambient filesystem authority, and an output cannot replace a path
  that already exists or appears while the module runs.
- A native package reports the production capability as limited only when its
  same-target helper is installed. Module and platform evidence remains narrower
  than that installation status and is reported separately.
