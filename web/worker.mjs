import { readSnapshot, releaseAllSnapshots, releaseSnapshot, stageSnapshot } from "./edit-spool.mjs";

const PAGE_BYTES = 64 * 1024;
const CACHE_PAGES = 8;
const MAX_MACRO_BYTES = 512 * 1024;
const MAX_SIDECAR_BYTES = 8 * 1024 * 1024;
// Matches hiewbie_core::extensions::MAX_ARTIFACT_BYTES, including metadata.
const MAX_ARTIFACT_BYTES = 1024 * 1024 + 4096 + 27;
const MAX_LARGE_FILE_BYTES = 64 * 1024 * 1024;
const MAX_ANSWER_PART_BYTES = 64 * 1024;
const MAX_HEM_MODULE_BYTES = 16 * 1024 * 1024;
const HEM_MAX_FRAME = 4 * 1024 * 1024 + 64 * 1024;
const HEM_CONTROL_BYTES = 16;
const HEM_ACTIVE_TIMEOUT = 120_000;
// How long a server may take to answer a request, and for each part of it.
const ANSWER_TIMEOUT = 30_000;
// How long a scan works before it lets a key reach the worker, in milliseconds.
const SCAN_TURN = 24;
const MAX_FILE_BYTES = BigInt(Number.MAX_SAFE_INTEGER);
const encoder = new TextEncoder();
const decoder = new TextDecoder();
const cache = new Map();
let source;
let wasm;
let reader;
let operationTimer;
let macroActive = false;
let checksumActive = false;
let extensionActive = false;
// The analysis deadline runs on the worker's clock, from the first frame
// that shows the run. It stops while the user decides about a request.
let extensionClock;
// The request of the running extension that this worker sent.
let extensionRequest;
let followTimer;
let stringsActive = false;
let logicalActive = false;
let blockTransferActive = false;
let cryptActive = false;
let blockFillActive = false;
let blockImportReview;
let exportTask;
let frameId = 0;
let pointerView = 0;
let pointerFrame;
let acceptedHexEditStart;
let sessionModified = false;
let hemWorker;
let hemChannel;
let hemControl;
let hemShared;
let hemGeneration = 0;
let hemTicket;
let hemPending;
let hemClosing;
let hemClock;

function readLocalFile(offset, destination, length) {
    try {
        if (!source || offset < 0n || length < 0 || length > PAGE_BYTES ||
            offset + BigInt(length) > BigInt(source.size)) return -1;
        const start = destination >>> 0;
        const memory = wasm.memory.buffer;
        if (start + length > memory.byteLength) return -1;
        const output = new Uint8Array(memory, start, length);
        let copied = 0;
        while (copied < length) {
            // File sizes and offsets entered the adapter only as safe integers.
            const position = Number(offset + BigInt(copied));
            const page = position - position % PAGE_BYTES;
            let bytes = cache.get(page);
            if (!bytes) {
                const end = page + Math.min(PAGE_BYTES, source.size - page);
                bytes = new Uint8Array(reader.readAsArrayBuffer(source.slice(page, end)));
                if (bytes.length !== end - page) return -1;
                if (cache.size === CACHE_PAGES) cache.delete(cache.keys().next().value);
            }
            cache.delete(page);
            cache.set(page, bytes);
            const local = position - page;
            const take = Math.min(length - copied, bytes.length - local);
            if (take <= 0) return -1;
            output.set(bytes.subarray(local, local + take), copied);
            copied += take;
        }
        return copied;
    } catch {
        // A stale Blob can fail after it has been selected. Drop cached pages
        // so a later retry cannot paint a mixture from different observations.
        cache.clear();
        return -1;
    }
}

// The page compiles the editor module once and posts it as the first message.
let receiveModule;
const editorModule = new Promise((resolve, reject) => {
    receiveModule = (message) => {
        if (message.module instanceof WebAssembly.Module) resolve(message.module);
        else reject(new Error(message.error || "Could not load the hiewbie editor module."));
    };
});

const ready = (async () => {
    reader = new FileReaderSync();
    const instance = await WebAssembly.instantiate(await editorModule, {
        hiewbie: {
            read_local_file: readLocalFile,
            read_edit_snapshot(id, offset, destination, length) {
                try {
                    const start = destination >>> 0;
                    const memory = wasm.memory.buffer;
                    if (length < 0 || length > PAGE_BYTES || start + length > memory.byteLength) return -1;
                    return readSnapshot(id >>> 0, offset, new Uint8Array(memory, start, length));
                } catch {
                    return -1;
                }
            },
            release_edit_snapshot(id) { void releaseSnapshot(id >>> 0); },
            // The deadline of an extension's decoder batch.
            monotonic_ms() { return performance.now(); },
        },
    });
    wasm = instance.exports;
})();

function output() {
    return new Uint8Array(wasm.memory.buffer, wasm.hx_output() >>> 0, wasm.hx_output_length());
}

function request(command) {
    const encoded = JSON.stringify(command, (_key, value) => {
        if (command.action === "named" && typeof value === "number" && !Number.isSafeInteger(value)) {
            throw new Error("Use strings for command integers outside JavaScript's safe range.");
        }
        return value;
    });
    const input = encoder.encode(encoded);
    const pointer = wasm.hx_reserve(input.length) >>> 0;
    if (!pointer) throw new Error("Browser command exceeds the input limit.");
    new Uint8Array(wasm.memory.buffer, pointer, input.length).set(input);
    if (!wasm.hx_request()) throw new Error("Open a local file first.");
}

function reserveHem(bytes) {
    const pointer = wasm.hx_reserve_hem(bytes.length) >>> 0;
    if (!pointer && bytes.length) throw new Error("The HEM message exceeds the wire limit.");
    if (bytes.length) new Uint8Array(wasm.memory.buffer, pointer, bytes.length).set(bytes);
}

function hemMessage(bytes) {
    reserveHem(bytes);
    return wasm.hx_hem_message();
}

function resumeHem(bytes) {
    const pending = hemPending;
    if (!pending || pending.generation !== hemGeneration || pending.control !== hemControl ||
        Atomics.load(hemControl, 0) !== 1 || Atomics.load(hemControl, 2) !== hemGeneration) {
        throw new Error("The portable HEM request changed before its answer arrived.");
    }
    if (!bytes.length || bytes.length > hemShared.length) {
        throw new Error("The portable HEM reply exceeds the wire limit.");
    }
    hemShared.set(bytes);
    Atomics.store(hemControl, 1, bytes.length);
    Atomics.store(hemControl, 0, 2);
    hemPending = undefined;
    Atomics.notify(hemControl, 0, 1);
}

function stopHem(closeSession = true) {
    const ticket = hemTicket;
    hemGeneration = (hemGeneration + 1) >>> 0;
    clearTimeout(hemClock?.timer);
    hemClock = undefined;
    if (hemControl && Atomics.load(hemControl, 0) === 1) {
        Atomics.store(hemControl, 0, -1);
        Atomics.notify(hemControl, 0, 1);
    }
    hemWorker?.terminate();
    hemWorker = undefined;
    hemChannel = undefined;
    hemControl = undefined;
    hemShared = undefined;
    hemPending = undefined;
    hemTicket = undefined;
    hemClosing = undefined;
    if (closeSession && ticket && wasm) wasm.hx_hem_close(ticket);
}

function failHem(text) {
    stopHem();
    // The closed session publishes a generic "run stopped" status. Send the
    // actionable error last so the next frame does not immediately hide it.
    publish();
    postMessage({ kind: "error", text });
}

// Only the editor worker owns the clock. The HEM worker can block on Atomics,
// and time spent at a gateway question or edit review belongs to the user.
function timeHem(active) {
    const clock = hemClock;
    if (!clock || active === (clock.timer !== undefined)) return;
    if (active) {
        clock.started = performance.now();
        clock.timer = setTimeout(() => {
            if (hemClock === clock) failHem("The portable HEM worker timed out.");
        }, Math.max(0, clock.remaining));
    } else {
        clearTimeout(clock.timer);
        clock.timer = undefined;
        clock.remaining -= performance.now() - clock.started;
    }
}

function unloadHem(ticket) {
    if (!hemWorker || ticket !== hemTicket || hemClosing !== undefined) {
        throw new Error("The portable HEM run changed.");
    }
    hemClosing = ticket >>> 0;
    timeHem(true);
    hemWorker.postMessage({ kind: "unload" });
}

function receiveHemFrame(frame, exchange) {
    const bytes = frame instanceof ArrayBuffer ? new Uint8Array(frame) : frame;
    // Both immediate gateway replies and page-mediated answers resume the
    // same blocked guest call. Record the request before asking Rust to serve
    // it, so the immediate path has a valid generation and channel too.
    if (exchange) hemPending = { generation: hemGeneration, control: hemControl };
    const state = hemMessage(bytes);
    if (exchange) {
        if (state === 1) resumeHem(output().slice());
        else if (state === 2) {
            publish();
        } else {
            throw new Error("The portable HEM gateway did not produce a reply.");
        }
    } else {
        if (state !== 3) throw new Error("The portable HEM worker sent an unexpected frame.");
        publish();
    }
}

function startHem(file) {
    if (!source) throw new Error("Open a local file first.");
    if (!(file instanceof File) || !file.name.toLowerCase().endsWith(".hem")) {
        throw new Error("Choose one original HEM module (.hem). ");
    }
    if (!Number.isSafeInteger(file.size) || file.size <= 0 || file.size > MAX_HEM_MODULE_BYTES) {
        throw new Error(`Original HEM modules are limited to ${MAX_HEM_MODULE_BYTES >> 20} MiB.`);
    }
    if (typeof SharedArrayBuffer !== "function" || !self.crossOriginIsolated) {
        throw new Error("Portable HEM needs a cross-origin-isolated browser package.");
    }
    stopHem();
    // HiewGate names the document being edited, not the selected .hem module.
    // Browser File objects expose a basename but not an absolute local path.
    const path = encoder.encode(source.name);
    reserveHem(path);
    hemTicket = wasm.hx_hem_begin();
    if (!hemTicket) throw new Error("The editor could not begin the portable HEM run.");
    const start = output().slice();
    if (start.length !== 20) throw new Error("The portable HEM invocation is invalid.");
    const view = new DataView(start.buffer, start.byteOffset, start.byteLength);
    const invocation = {
        flags: view.getUint32(0, true),
        columns: view.getUint32(4, true),
        rows: view.getUint32(8, true),
        fileHash: view.getUint32(12, true),
    };
    if (!wasm.hx_hem_document_grant(hemTicket)) {
        throw new Error("The open document cannot be copied for this HEM run.");
    }
    const grant = output().slice().buffer;
    hemGeneration = (hemGeneration + 1) >>> 0;
    hemChannel = new SharedArrayBuffer(HEM_CONTROL_BYTES + HEM_MAX_FRAME);
    hemControl = new Int32Array(hemChannel, 0, 4);
    hemShared = new Uint8Array(hemChannel, HEM_CONTROL_BYTES);
    const worker = new Worker("./hem-worker.mjs", { type: "module" });
    hemWorker = worker;
    hemClock = { remaining: HEM_ACTIVE_TIMEOUT };
    const generation = hemGeneration;
    const bytes = reader.readAsArrayBuffer(file);
    worker.addEventListener("message", ({ data }) => {
        if (worker !== hemWorker || generation !== hemGeneration) return;
        try {
            if (data.kind === "ready") {
                worker.postMessage({
                    kind: "initialize", name: file.name, bytes, grant, channel: hemChannel, generation, invocation,
                }, [bytes, grant]);
            } else if (data.kind === "exchange") {
                if (data.generation !== generation || Atomics.load(hemControl, 0) !== 1) {
                    throw new Error("The portable HEM gateway request is stale.");
                }
                const length = Atomics.load(hemControl, 1);
                if (length <= 0 || length > hemShared.length) {
                    throw new Error("The portable HEM gateway request is invalid.");
                }
                receiveHemFrame(hemShared.slice(0, length), true);
            } else if (data.kind === "frame") {
                receiveHemFrame(data.frame, false);
                if (hemClosing !== undefined) {
                    const ticket = hemClosing;
                    if (!wasm.hx_hem_close(ticket)) {
                        throw new Error("The portable HEM run changed while it was unloading.");
                    }
                    stopHem(false);
                    publish();
                }
            } else if (data.kind === "error") {
                throw new Error(data.text || "The portable HEM worker failed.");
            }
        } catch (error) {
            failHem(String(error.message ?? error));
        }
    });
    worker.addEventListener("error", () => {
        if (worker === hemWorker) failHem("The portable HEM worker stopped.");
    });
    publish();
}

function samePointerRow(previous, row) {
    let index = 0;
    for (const { hit, text, style } of row) {
        // Hex editing splits the active byte into digit spans as the caret
        // moves. It still covers the same two cells and targets the same byte.
        if (hit?.column === "low") continue;
        if (previous[index]?.hit?.column === "low") index++;
        const cell = previous[index++];
        if (!cell || hit?.offset !== cell.hit?.offset || hit?.column !== cell.hit?.column
            || (style !== "edge" && hit?.column !== "high" && text !== cell.text)) return false;
    }
    return index === previous.length;
}

function samePointerLayout(previous, frame) {
    return previous && previous.generation === frame.generation && previous.mode === frame.mode
        && previous.editing === frame.editing && previous.insert_mode === frame.insert_mode
        && previous.profile === frame.profile && previous.file_offsets === frame.file_offsets
        && previous.display_base === frame.display_base && previous.columns === frame.columns
        && previous.searching === frame.searching && previous.replaying === frame.replaying
        && previous.lines.length === frame.lines.length
        && frame.lines.every((row, index) => samePointerRow(previous.lines[index], row));
}

// Step the extension that follows the cursor between other requests. A newer
// position replaces an unfinished run, so this never holds up input.
function scheduleFollow() {
    if (followTimer !== undefined) return;
    followTimer = setTimeout(() => {
        followTimer = undefined;
        try {
            let state = 1;
            let previous = 0;
            for (let step = 0; step < 8 && state === 1; step++) {
                const started = performance.now();
                state = wasm.hx_extension_follow_step(previous);
                previous = Math.max(0, Math.ceil(performance.now() - started));
            }
            if (state === 1) scheduleFollow();
            else if (state === 2) publish();
        } catch (error) {
            postMessage({ kind: "error", text: String(error.message ?? error) });
        }
    }, 16);
}

// Do what the running extension needs next: steps, a request, or more of the
// answer to one.
function driveExtension(run) {
    extensionActive = Boolean(run);
    const number = run?.request?.number;
    if (extensionRequest && (extensionRequest.ticket !== run?.ticket
        || (number !== undefined && extensionRequest.number !== number))) {
        extensionRequest.controller.abort();
        extensionRequest = undefined;
    }
    if (!run) return;
    const now = performance.now();
    if (extensionClock?.ticket !== run.ticket) extensionClock = { ticket: run.ticket, started: now };
    if (run.state === "asking") {
        extensionClock.paused ??= now;
        return;
    }
    if (extensionClock.paused !== undefined) {
        extensionClock.started += now - extensionClock.paused;
        extensionClock.paused = undefined;
    }
    if (run.state === "sending" && !extensionRequest) void sendExtensionRequest(run);
    else if (run.state === "receiving") void receiveExtensionAnswer(extensionRequest);
    // While the extension waits for a server, only its deadline can end it.
    stepExtension(run.ticket, run.state === "scanning" ? 16 : 250);
}

function stepExtension(ticket, delay) {
    if (operationTimer !== undefined) return;
    operationTimer = setTimeout(() => {
        operationTimer = undefined;
        try {
            // One fuel slice per call; yield after a bounded group so Esc
            // can reach the worker, and stop when the analysis ends or waits.
            let state = 1;
            for (let step = 0; step < 8 && state === 1; step++) {
                const elapsed = Math.min(0xffffffff, Math.max(0,
                    Math.round(performance.now() - extensionClock.started)));
                state = wasm.hx_extension_step(ticket, elapsed);
            }
            if (state === 3 && delay !== 16) stepExtension(ticket, delay);
            else publish();
        } catch (error) {
            postMessage({ kind: "error", text: String(error.message ?? error) });
        }
    }, delay);
}

// Send a request that the user allowed. Cookies stay here, and a redirect
// could lead to a server that nobody allowed.
async function sendExtensionRequest({ ticket, request: { number, method, url, headers, body_length: length } }) {
    const controller = new AbortController();
    const current = { ticket, number, controller };
    extensionRequest = current;
    const body = length && wasm.hx_extension_request_body(ticket) ? output().slice() : undefined;
    let outcome;
    try {
        const response = await answerInTime(current, fetch(url, {
            method, headers, body, signal: controller.signal, redirect: "manual",
            credentials: "omit", cache: "no-store", referrerPolicy: "no-referrer",
        }));
        current.body = response.body?.getReader();
        outcome = response.type === "opaqueredirect" ? "redirect" : { status: response.status };
    } catch {
        outcome = current.late ? "timeout" : "connection";
    }
    passExtensionAnswer(current, () => request({ action: "extension_request_answer", ticket, number, outcome }));
}

async function receiveExtensionAnswer(current) {
    if (!current || current.reading) return;
    current.reading = true;
    let part = current.rest;
    let outcome;
    try {
        // An empty part would end the answer.
        for (let done = !current.body; !part?.length && !done;) {
            ({ done, value: part } = await answerInTime(current, current.body.read()));
        }
        await undefined;
    } catch {
        outcome = current.late ? "timeout" : "connection";
    }
    current.reading = false;
    passExtensionAnswer(current, () => {
        const { ticket, number } = current;
        if (outcome) {
            request({ action: "extension_request_answer", ticket, number, outcome });
            return;
        }
        const now = part?.subarray(0, MAX_ANSWER_PART_BYTES) ?? new Uint8Array();
        current.rest = part?.subarray(MAX_ANSWER_PART_BYTES);
        const pointer = wasm.hx_reserve_extension_answer(now.length) >>> 0;
        if (!pointer) throw new Error("The answer exceeds the input limit.");
        new Uint8Array(wasm.memory.buffer, pointer, now.length).set(now);
        wasm.hx_add_extension_answer(ticket, number);
    });
}

async function answerInTime(current, answer) {
    const timer = setTimeout(() => {
        current.late = true;
        current.controller.abort();
    }, ANSWER_TIMEOUT);
    try {
        return await answer;
    } finally {
        clearTimeout(timer);
    }
}

// Go on with the extension at once instead of at the next check of its deadline.
function passExtensionAnswer(current, pass) {
    if (extensionRequest !== current) return;
    clearTimeout(operationTimer);
    operationTimer = undefined;
    try {
        pass();
        publish();
    } catch (error) {
        postMessage({ kind: "error", text: String(error.message ?? error) });
    }
}

function publish(requestId, startsHexEdit) {
    if (!wasm.hx_frame()) return;
    const frame = JSON.parse(decoder.decode(output()));
    timeHem(hemClosing !== undefined || frame.hem?.state === "loading" || frame.hem?.state === "running");
    frame.session_modified = sessionModified;
    if (!frame.editing || frame.mode !== "Hex") {
        acceptedHexEditStart = undefined;
    } else if (startsHexEdit && !pointerFrame?.editing && !frame.request_failed) {
        acceptedHexEditStart = requestId;
    }
    if (!samePointerLayout(pointerFrame, frame)) pointerView++;
    pointerFrame = frame;
    frame.pointer_view = pointerView;
    postMessage({ kind: "frame", frame, name: source.name, frameId: ++frameId, requestId });
    macroActive = frame.replaying;
    const referencesScanning = frame.reference_page?.state === "scanning";
    const checksumScanning = frame.checksum_review?.state === "scanning";
    const stringsScanning = frame.strings?.state === "scanning";
    const logicalScanning = frame.logical?.state === "scanning";
    const blockTransferScanning = frame.block_transfer?.state === "scanning";
    const textIndex = frame.text_index;
    const textPatch = frame.text_patch?.state === "preparing" ? frame.text_patch : null;
    blockFillActive = Boolean(frame.block_fill);
    blockImportReview = frame.block_import;
    checksumActive = checksumScanning;
    stringsActive = stringsScanning;
    logicalActive = logicalScanning;
    blockTransferActive = blockTransferScanning;
    cryptActive = frame.crypt?.state === "scanning";
    if (frame.extension_follow_pending) scheduleFollow();
    driveExtension(frame.extension_run);
    if ((frame.searching || referencesScanning || checksumScanning || stringsScanning || logicalScanning ||
        blockTransferScanning || cryptActive || blockFillActive || macroActive || textIndex || textPatch) &&
        operationTimer === undefined) {
        const action = macroActive ? "macro_step"
            : textIndex ? "text_index_step"
            : textPatch ? "text_patch_step"
            : cryptActive ? "crypt_step"
            : checksumScanning ? "checksum_step"
            : stringsScanning ? "strings_step"
            : logicalScanning ? "logical_step"
            : blockTransferScanning ? "block_transfer_step"
            : blockFillActive ? "block_fill_step"
            : referencesScanning ? "reference_step"
            : "search_step";
        const command = action === "text_index_step"
            ? { action, ticket: textIndex.ticket }
            : action === "text_patch_step"
            ? { action, ticket: textPatch.ticket }
            : cryptActive
            ? { action, ticket: frame.crypt.ticket }
            : checksumScanning
            ? { action, ticket: frame.checksum_review.ticket }
            : stringsScanning
                ? { action, ticket: frame.strings.ticket }
            : logicalScanning
                ? { action, ticket: frame.logical.ticket }
            : blockTransferScanning
                ? { action, ticket: frame.block_transfer.ticket }
            : { action };
        operationTimer = setTimeout(() => {
            operationTimer = undefined;
            try {
                // Yield after a bounded group so Esc can reach the worker.
                const steps = textIndex || textPatch || frame.decoder_indexing ? 1 : 8;
                // Eight steps take a scan 512 KiB further, and then it waits 16 ms.
                // Go on for a while, or the pauses take most of the time. A macro
                // shows its frames, and a single step is long enough by itself.
                const end = performance.now() + (steps === 1 || macroActive ? 0 : SCAN_TURN);
                do {
                    for (let step = 0; step < steps; step++) request(command);
                } while (performance.now() < end);
                publish();
            } catch (error) {
                postMessage({ kind: "error", text: String(error.message ?? error) });
            }
        }, 16);
    }
}

async function materializeEditedSource(operation) {
    if (!source) throw new Error("Open a local file first.");
    if (!wasm.hx_copy_start()) {
        postMessage({ kind: `${operation}_failed` });
        publish();
        return null;
    }
    const input = source;
    const header = output().slice();
    if (header.length !== 8) throw new Error("Invalid copy-export header.");
    const targetLength = new DataView(header.buffer, header.byteOffset, header.byteLength)
        .getBigUint64(0, true);
    const task = { canceled: false };
    exportTask = task;
    let keepTask = false;
    postMessage({ kind: operation === "commit" ? "committing" : "exporting" });
    try {
        const parts = [];
        const batches = [];
        let emitted = 0n;
        for (let entries = 0;; entries++) {
            if (entries % 64 === 0) {
                if (parts.length) batches.push(new Blob(parts.splice(0)));
                await new Promise((resolve) => setTimeout(resolve, 0));
                if (task.canceled) {
                    wasm.hx_copy_cancel();
                    return null;
                }
            }
            const result = wasm.hx_copy_step();
            if (!result) {
                postMessage({ kind: `${operation}_failed` });
                publish();
                return null;
            }
            if (result === 2) break;
            const record = output().slice();
            if (record[0] === 1) {
                if (record.length !== 17) throw new Error("Invalid source-range record.");
                const view = new DataView(record.buffer, record.byteOffset, record.byteLength);
                const offset = view.getBigUint64(1, true);
                const length = view.getBigUint64(9, true);
                if (!length || offset + length > BigInt(input.size)) {
                    throw new Error("Copy export references an invalid source range.");
                }
                parts.push(input.slice(Number(offset), Number(offset + length)));
                emitted += length;
            } else if (record[0] === 2) {
                if (record.length < 5) throw new Error("Invalid replacement record.");
                const length = new DataView(record.buffer, record.byteOffset, record.byteLength)
                    .getUint32(1, true);
                if (!length || record.length !== length + 5) {
                    throw new Error("Invalid replacement record length.");
                }
                parts.push(record.subarray(5));
                emitted += BigInt(length);
            } else {
                throw new Error("Unknown copy-export record.");
            }
        }
        const blob = new Blob([...batches, ...parts], { type: "application/octet-stream" });
        if (emitted !== targetLength || BigInt(blob.size) !== targetLength) {
            throw new Error("The materialized length differs from the edited document length.");
        }
        if (operation === "commit") keepTask = true;
        return { blob, input, task };
    } finally {
        if (!keepTask) {
            exportTask = undefined;
            if (task.canceled) postMessage({ kind: `${operation}_canceled` });
        }
    }
}

async function prepareDownload() {
    if (!source) throw new Error("Open a local file first.");
    if (!wasm.hx_dirty()) {
        if (!sessionModified) throw new Error("Stage or save a change before downloading a copy.");
        postMessage({ kind: "download", blob: source, name: source.name });
        return;
    }
    const materialized = await materializeEditedSource("export");
    if (materialized) {
        postMessage({ kind: "download", blob: materialized.blob, name: materialized.input.name });
    }
}

async function prepareBatchDownload(requestId) {
    if (!source) throw new Error("Open a local file first.");
    if (!wasm.hx_dirty()) {
        if (!sessionModified) throw new Error("Stage a change before exporting this file-set result.");
        postMessage({ kind: "batch_download", blob: source, name: source.name + ".patched", requestId });
        return;
    }
    const materialized = await materializeEditedSource("export");
    if (!materialized) {
        postMessage({ kind: "batch_export_failed", requestId });
        return;
    }
    postMessage({
        kind: "batch_download",
        blob: materialized.blob,
        name: materialized.input.name + ".patched",
        requestId,
    });
}

async function commitEdits() {
    if (!source) throw new Error("Open a local file first.");
    if (!wasm.hx_dirty()) {
        postMessage({ kind: "commit_canceled", unchanged: true });
        return;
    }
    const materialized = await materializeEditedSource("commit");
    if (!materialized) return;
    try {
        // Keep the task cancelable for one event-loop turn after the final
        // copy record. A same-keystroke Escape must win even for tiny files,
        // whose materialization otherwise finishes before the cancel message
        // crosses the worker boundary.
        await new Promise((resolve) => setTimeout(resolve, 16));
        if (materialized.task.canceled) return;
        const previous = source;
        const next = new File([materialized.blob], previous.name, {
            type: previous.type || "application/octet-stream",
            lastModified: Date.now(),
        });
        // The Blob has already been checked against the copy plan. Validate
        // the final File before changing either the reader or the edit session.
        if (next.size !== materialized.blob.size) {
            throw new Error("The materialized length differs from the edited document length.");
        }
        source = next;
        cache.clear();
        if (!wasm.hx_complete_save(BigInt(next.size))) {
            source = previous;
            cache.clear();
            throw new Error("The editor could not save the modified browser session.");
        }
        sessionModified = true;
        publish();
        postMessage({ kind: "committed" });
    } finally {
        exportTask = undefined;
        if (materialized.task.canceled) postMessage({ kind: "commit_canceled" });
    }
}

async function preparePatchDownload(ticket) {
    if (!source) throw new Error("Open a local file first.");
    if (!wasm.hx_patch_start(ticket)) {
        postMessage({ kind: "patch_export_failed" });
        publish();
        return;
    }
    const input = source;
    const task = { canceled: false };
    exportTask = task;
    postMessage({ kind: "patch_exporting" });
    try {
        const parts = [];
        const batches = [];
        for (let steps = 0;; steps++) {
            if (steps % 8 === 0) {
                if (parts.length) batches.push(new Blob(parts.splice(0)));
                if (steps) publish();
                await new Promise((resolve) => setTimeout(resolve, 0));
                if (task.canceled) {
                    wasm.hx_patch_cancel();
                    return;
                }
            }
            const result = wasm.hx_patch_step();
            if (!result) {
                postMessage({ kind: "patch_export_failed" });
                publish();
                return;
            }
            const chunk = output().slice();
            if (chunk.length) parts.push(chunk);
            if (result === 2) break;
        }
        const blob = new Blob([...batches, ...parts], { type: "application/octet-stream" });
        postMessage({ kind: "patch_download", blob, name: `${input.name}.hbp` });
    } finally {
        exportTask = undefined;
        if (task.canceled) postMessage({ kind: "patch_export_canceled" });
    }
}

async function transferAnnotations(file) {
    if (!source) throw new Error("Open a local file first.");
    const importing = file != null;
    if (importing) {
        if (!(file instanceof File) || file.size > MAX_SIDECAR_BYTES) {
            throw new Error("Choose an annotation sidecar of at most 8 MiB.");
        }
        const bytes = new Uint8Array(reader.readAsArrayBuffer(file));
        const pointer = wasm.hx_reserve_annotations(bytes.length) >>> 0;
        if (!pointer) throw new Error("The annotation sidecar exceeds the input limit.");
        new Uint8Array(wasm.memory.buffer, pointer, bytes.length).set(bytes);
    }
    cache.clear();
    if (!wasm.hx_annotations_start(importing)) {
        postMessage({ kind: "annotations_finished" });
        publish();
        return;
    }
    const task = { canceled: false };
    exportTask = task;
    try {
        for (;;) {
            await new Promise((resolve) => setTimeout(resolve, 0));
            if (task.canceled) {
                wasm.hx_annotations_cancel();
                postMessage({ kind: "annotations_finished" });
                publish();
                return;
            }
            let result = 1;
            for (let step = 0; step < 8 && result === 1; step++) {
                result = wasm.hx_annotations_step();
            }
            if (result === 1) continue;
            if (result === 2 && !importing) {
                postMessage({
                    kind: "annotations_download",
                    blob: new Blob([output()], { type: "application/json" }),
                    name: source.name + ".hiewbie-meta.json",
                });
            } else {
                postMessage({ kind: "annotations_finished" });
            }
            publish();
            return;
        }
    } finally {
        exportTask = undefined;
    }
}

async function importBlock(file, ticket) {
    const review = blockImportReview;
    if (!source || !(file instanceof File) || file === source || review?.ticket !== ticket) {
        throw new Error("The block import review or file selection changed.");
    }
    const { source_offset: offset, length } = review;
    if (!Number.isSafeInteger(file.size) || offset + length > file.size) {
        throw new Error("The selected import file is shorter than the reviewed range.");
    }
    const task = { canceled: false };
    exportTask = task;
    let id;
    try {
        id = await stageSnapshot(file, offset, length, task, (checked, total) => {
            postMessage({ kind: "block_import_progress", checked, total });
        });
        if (id == null || task.canceled) {
            if (id != null) await releaseSnapshot(id);
            request({ action: "block_import_cancel" });
            postMessage({ kind: "block_import_canceled" });
        } else if (wasm.hx_import_block(ticket, id, BigInt(length))) {
            postMessage({ kind: "block_import_finished" });
        } else {
            await releaseSnapshot(id);
            postMessage({ kind: "block_import_finished" });
        }
        publish();
    } finally {
        exportTask = undefined;
    }
}

function exportRawBlock() {
    if (!source || !wasm.hx_raw_block()) {
        postMessage({ kind: "export_failed" });
        publish();
        return;
    }
    const header = output();
    if (header.length !== 16) throw new Error("Invalid raw block header.");
    const view = new DataView(header.buffer, header.byteOffset, header.byteLength);
    const start = view.getBigUint64(0, true);
    const end = start + view.getBigUint64(8, true);
    if (end > BigInt(source.size)) throw new Error("The marked block exceeds the local source File.");
    const blob = source.slice(Number(start), Number(end), "application/octet-stream");
    postMessage({ kind: "raw_block_download", blob, name: source.name + ".block.bin" });
}

// Copy a file that the user chose for an extension into the memory of the
// session. False when the browser cannot read it, as after a change on disk.
function keepExtensionFile(file) {
    if (!source || !(file instanceof File)) throw new Error("Choose a file for the extension.");
    const pointer = file.size <= MAX_LARGE_FILE_BYTES ? wasm.hx_reserve_extension_file(file.size) >>> 0 : 0;
    if (!pointer) throw new Error(`${file.name} is too large.`);
    let bytes;
    try {
        bytes = new Uint8Array(reader.readAsArrayBuffer(file));
    } catch {
        return false;
    }
    new Uint8Array(wasm.memory.buffer, pointer, bytes.length).set(bytes);
    return true;
}

self.onmessage = async ({ data: message }) => {
    if (message.kind === "module") {
        receiveModule(message);
        return;
    }
    try {
        await ready;
        if (exportTask) {
            if (message.kind === "cancel") exportTask.canceled = true;
            return;
        }
        if (message.afterHexEditStart !== undefined && message.afterHexEditStart !== acceptedHexEditStart) {
            if (message.kind === "commit") {
                postMessage({ kind: "commit_canceled", message: "The Hex edit did not start. No changes were saved." });
            } else {
                postMessage({ kind: "request_skipped", requestId: message.requestId });
            }
            return;
        }
        switch (message.kind) {
        case "open": {
            if (macroActive) throw new Error("Finish or cancel the macro before opening another file.");
            const file = message.file;
            const mode = message.mode;
            if (mode !== "text" && mode !== "hex") {
                throw new Error("The browser startup mode must be Text or Hex.");
            }
            if (!(file instanceof File) || !Number.isSafeInteger(file.size) ||
                BigInt(file.size) > MAX_FILE_BYTES) throw new Error("The local file exceeds the browser offset limit.");
            if (source && wasm.hx_dirty() && !message.discard) {
                postMessage({ kind: "confirm_open", file, mode });
                return;
            }
            if (source) stopHem();
            if (!wasm.hx_open(BigInt(file.size))) throw new Error("The editor could not open the local file.");
            clearTimeout(operationTimer);
            operationTimer = undefined;
            clearTimeout(followTimer);
            followTimer = undefined;
            source = file;
            pointerFrame = undefined;
            sessionModified = false;
            cache.clear();
            postMessage({ kind: "opened" });
            request({ action: "file_name", name: file.name });
            // The core reads the new source for HIEW's open alerts only now
            // that `source` names it (HDR-08).
            request({ action: "open_alerts" });
            request({ action: "set_instruction_descriptions", enabled: message.instructionDescriptions !== false });
            request({ action: "mode", mode });
            request({ action: "resize", ...message.viewport });
            publish();
            break;
        }
        case "pointer":
            if (message.frameId !== frameId) {
                if (message.requestId !== undefined) throw new Error("The view changed. Open the context menu again.");
                return;
            }
            request(message.command);
            publish(message.requestId, message.startsHexEdit);
            break;
        case "gesture":
            if (message.pointerView !== pointerView) {
                if (message.requestId !== undefined) {
                    postMessage({ kind: "gesture_canceled", requestId: message.requestId });
                }
                return;
            }
            request(message.command);
            publish(message.requestId, message.startsHexEdit);
            break;
        case "command":
            request(message.command);
            publish(message.requestId, message.startsHexEdit);
            break;
        case "macro": {
            if (!source || macroActive) return;
            const file = message.file;
            if (!(file instanceof File) || file.size > MAX_MACRO_BYTES) {
                throw new Error("Choose a local macro of at most 512 KiB.");
            }
            const bytes = new Uint8Array(reader.readAsArrayBuffer(file));
            const pointer = wasm.hx_reserve_macro(bytes.length) >>> 0;
            if (!pointer) throw new Error("The macro exceeds the input limit.");
            new Uint8Array(wasm.memory.buffer, pointer, bytes.length).set(bytes);
            if (!wasm.hx_start_macro()) throw new Error("Open a local file first.");
            publish();
            break;
        }
        case "extension_load": {
            if (!source) throw new Error("Open a local file first.");
            const { file } = message;
            if (!(file instanceof File) || !file.name.toLowerCase().endsWith(".hxe")) {
                throw new Error("Choose one extension file (.hxe).");
            }
            if (file.size > MAX_ARTIFACT_BYTES) {
                throw new Error(`Extension files are limited to ${MAX_ARTIFACT_BYTES} bytes, including metadata.`);
            }
            const bytes = new Uint8Array(reader.readAsArrayBuffer(file));
            const pointer = wasm.hx_reserve_extension(bytes.length) >>> 0;
            if (!pointer) throw new Error("The extension exceeds the input limit.");
            new Uint8Array(wasm.memory.buffer, pointer, bytes.length).set(bytes);
            wasm.hx_register_extension();
            publish();
            break;
        }
        case "hem_load": {
            const previousTicket = hemTicket;
            try {
                startHem(message.file);
            } catch (error) {
                if (hemTicket && hemTicket !== previousTicket) {
                    stopHem();
                    publish();
                }
                throw error;
            }
            break;
        }
        case "hem_answer": {
            if (!hemPending || message.ticket !== hemTicket) {
                throw new Error("The portable HEM request changed.");
            }
            const bytes = message.bytes === undefined
                ? encoder.encode(message.text ?? "")
                : Uint8Array.from(message.bytes);
            reserveHem(bytes);
            if (!wasm.hx_hem_answer(
                message.ticket >>> 0,
                message.status | 0,
                message.key >>> 0,
                Number(Boolean(message.hex)),
            )) throw new Error("The portable HEM answer was refused.");
            resumeHem(output().slice());
            publish();
            break;
        }
        case "hem_apply":
            if (!wasm.hx_hem_apply(message.ticket >>> 0)) {
                throw new Error("The portable HEM proposal could not be applied.");
            }
            // Apply stages one undoable edit. Only a completed F9 save
            // replaces the browser's source and sets sessionModified.
            unloadHem(message.ticket);
            publish();
            break;
        case "hem_discard":
            if (!wasm.hx_hem_discard(message.ticket >>> 0)) {
                throw new Error("The portable HEM proposal could not be discarded.");
            }
            unloadHem(message.ticket);
            publish();
            break;
        case "hem_close":
            unloadHem(message.ticket);
            break;
        case "extension_file": {
            // The session checks the limit of this argument.
            const read = keepExtensionFile(message.file);
            if (read) wasm.hx_set_extension_file(message.index, message.argument);
            postMessage({ kind: "extension_file_read", requestId: message.requestId, read });
            break;
        }
        case "extension_screen_file": {
            const read = keepExtensionFile(message.file);
            if (read) {
                wasm.hx_answer_extension_screen(message.ticket);
                publish();
            }
            postMessage({ kind: "extension_file_read", requestId: message.requestId, read });
            break;
        }
        case "export":
            await prepareDownload();
            break;
        case "batch_export":
            await prepareBatchDownload(message.requestId);
            break;
        case "commit":
            await commitEdits();
            break;
        case "patch_export":
            await preparePatchDownload(message.ticket);
            break;
        case "annotations_transfer":
            await transferAnnotations(message.file);
            break;
        case "crypt_preview":
            if (!wasm.hx_crypt_preview(message.ticket)) {
                postMessage({ kind: "crypt_export_error", ticket: message.ticket });
                break;
            }
            postMessage({
                kind: "crypt_preview_download",
                ticket: message.ticket,
                blob: new Blob([output()], { type: "application/octet-stream" }),
            });
            break;
        case "extension_output": {
            const found = wasm.hx_extension_output(message.ticket);
            const type = message.text ? "text/plain;charset=utf-8" : "application/octet-stream";
            postMessage({
                kind: "extension_output_download",
                ticket: message.ticket,
                copy: message.copy,
                blob: found ? new Blob([output()], { type }) : undefined,
            });
            break;
        }
        case "block_import":
            await importBlock(message.file, message.ticket);
            break;
        case "raw_block":
            exportRawBlock();
            break;
        case "dispose":
            clearTimeout(operationTimer);
            operationTimer = undefined;
            clearTimeout(followTimer);
            followTimer = undefined;
            extensionRequest?.controller.abort();
            stopHem();
            try {
                await releaseAllSnapshots();
            } finally {
                postMessage({ kind: "disposed" });
                self.close();
            }
            break;
        case "screen": {
            const bytes = encoder.encode(JSON.stringify(message.body));
            const pointer = wasm.hx_reserve_screen(bytes.length) >>> 0;
            if (pointer) new Uint8Array(wasm.memory.buffer, pointer, bytes.length).set(bytes);
            if (!pointer || !wasm.hx_screen()) {
                postMessage({ kind: "screen_unavailable", version: message.version });
                break;
            }
            postMessage({
                kind: "screen_download",
                blob: new Blob([output()], { type: "application/octet-stream" }),
                name: source.name,
                version: message.version,
            });
            break;
        }
        case "cancel":
            // An extension that waits for a decision has no timer.
            if (operationTimer !== undefined || extensionActive || pointerFrame?.text_index) {
                clearTimeout(operationTimer);
                operationTimer = undefined;
                const textPatch = pointerFrame?.text_patch;
                request(textPatch?.state === "preparing" ? { action: "text_patch_cancel", ticket: textPatch.ticket }
                    : { action: macroActive ? "macro_cancel"
                    : extensionActive ? "extension_cancel"
                    : pointerFrame?.text_index ? "text_index_cancel"
                    : cryptActive ? "crypt_cancel"
                    : checksumActive ? "checksum_cancel"
                    : stringsActive ? "strings_cancel"
                    : logicalActive ? "logical_cancel"
                    : blockTransferActive ? "block_transfer_cancel"
                    : blockFillActive ? "block_fill_cancel"
                    : "search_cancel" });
                publish();
            }
            break;
        default:
            throw new Error("Unknown browser request.");
        }
    } catch (error) {
        postMessage({ kind: "error", text: String(error.message ?? error), requestId: message.requestId });
    }
};

ready.then(() => {
    if (!wasm.hx_command_catalog()) throw new Error("Could not load the command catalog.");
    const catalog = JSON.parse(decoder.decode(output()));
    if (!wasm.hx_encoding_catalog()) throw new Error("Could not load the native encoding catalog.");
    const encodings = JSON.parse(decoder.decode(output()));
    postMessage({ kind: "ready", catalog, encodings });
}).catch((error) => {
    postMessage({ kind: "error", text: String(error.message ?? error) });
});
