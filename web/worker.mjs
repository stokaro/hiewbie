const PAGE_BYTES = 64 * 1024;
const CACHE_PAGES = 8;
const MAX_MACRO_BYTES = 512 * 1024;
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
let stringsActive = false;
let logicalActive = false;
let blockTransferActive = false;
let exportTask;
let frameId = 0;
let sessionModified = false;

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

const ready = (async () => {
    reader = new FileReaderSync();
    const response = await fetch("./hiewbie_web.wasm");
    if (!response.ok) throw new Error("Could not load the hiewbie editor module.");
    const module = await WebAssembly.instantiate(await response.arrayBuffer(), {
        hiewbie: { read_local_file: readLocalFile },
    });
    wasm = module.instance.exports;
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

function publish(requestId) {
    if (!wasm.hx_frame()) return;
    const frame = JSON.parse(decoder.decode(output()));
    frame.session_modified = sessionModified;
    postMessage({ kind: "frame", frame, name: source.name, frameId: ++frameId, requestId });
    macroActive = frame.replaying;
    const referencesScanning = frame.reference_page?.state === "scanning";
    const checksumScanning = frame.checksum_review?.state === "scanning";
    const stringsScanning = frame.strings?.state === "scanning";
    const logicalScanning = frame.logical?.state === "scanning";
    const blockTransferScanning = frame.block_transfer?.state === "scanning";
    checksumActive = checksumScanning;
    stringsActive = stringsScanning;
    logicalActive = logicalScanning;
    blockTransferActive = blockTransferScanning;
    if ((frame.searching || referencesScanning || checksumScanning || stringsScanning || logicalScanning ||
        blockTransferScanning || macroActive) &&
        operationTimer === undefined) {
        const action = macroActive ? "macro_step"
            : checksumScanning ? "checksum_step"
            : stringsScanning ? "strings_step"
            : logicalScanning ? "logical_step"
            : blockTransferScanning ? "block_transfer_step"
            : referencesScanning ? "reference_step"
            : "search_step";
        const command = checksumScanning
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
                for (let step = 0; step < 8; step++) request(command);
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

async function commitEdits() {
    if (!source) throw new Error("Open a local file first.");
    if (!wasm.hx_dirty()) throw new Error("Stage a change before saving the browser session.");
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

self.onmessage = async ({ data: message }) => {
    try {
        await ready;
        if (exportTask) {
            if (message.kind === "cancel") exportTask.canceled = true;
            return;
        }
        switch (message.kind) {
        case "open": {
            if (macroActive) throw new Error("Finish or cancel the macro before opening another file.");
            const file = message.file;
            if (!(file instanceof File) || !Number.isSafeInteger(file.size) ||
                BigInt(file.size) > MAX_FILE_BYTES) throw new Error("The local file exceeds the browser offset limit.");
            if (source && wasm.hx_dirty() && !message.discard) {
                postMessage({ kind: "confirm_open", file });
                return;
            }
            if (!wasm.hx_open(BigInt(file.size))) throw new Error("The editor could not open the local file.");
            clearTimeout(operationTimer);
            operationTimer = undefined;
            source = file;
            sessionModified = false;
            cache.clear();
            postMessage({ kind: "opened" });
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
            publish(message.requestId);
            break;
        case "command":
            request(message.command);
            publish(message.requestId);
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
        case "export":
            await prepareDownload();
            break;
        case "commit":
            await commitEdits();
            break;
        case "patch_export":
            await preparePatchDownload(message.ticket);
            break;
        case "screen":
            if (message.frameId !== frameId || !wasm.hx_screen()) {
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
        case "cancel":
            if (operationTimer !== undefined) {
                clearTimeout(operationTimer);
                operationTimer = undefined;
                request({ action: macroActive ? "macro_cancel"
                    : checksumActive ? "checksum_cancel"
                    : stringsActive ? "strings_cancel"
                    : logicalActive ? "logical_cancel"
                    : blockTransferActive ? "block_transfer_cancel"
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
    postMessage({ kind: "ready", catalog });
}).catch((error) => {
    postMessage({ kind: "error", text: String(error.message ?? error) });
});
