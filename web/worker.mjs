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
let exportTask;
let frameId = 0;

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
    postMessage({ kind: "frame", frame, name: source.name, frameId: ++frameId, requestId });
    macroActive = frame.replaying;
    const referencesScanning = frame.reference_page?.state === "scanning";
    if ((frame.searching || referencesScanning || macroActive) && operationTimer === undefined) {
        const action = macroActive ? "macro_step" : referencesScanning ? "reference_step" : "search_step";
        operationTimer = setTimeout(() => {
            operationTimer = undefined;
            try {
                // Yield after a bounded group so Esc can reach the worker.
                for (let step = 0; step < 8; step++) request({ action });
                publish();
            } catch (error) {
                postMessage({ kind: "error", text: String(error.message ?? error) });
            }
        }, 16);
    }
}

function* patchLayout(bytes, fileSize) {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    let previousEnd = 0n;
    for (let index = 0; index < bytes.length;) {
        if (bytes.length - index < 12) throw new Error("Truncated patch snapshot.");
        const start = view.getBigUint64(index, true);
        const length = view.getUint32(index + 8, true);
        index += 12;
        const end = start + BigInt(length);
        if (start < previousEnd || end > fileSize || !length || length > bytes.length - index) {
            throw new Error("Invalid patch snapshot.");
        }
        yield { start: Number(start), end: Number(end), bytes: bytes.subarray(index, index + length) };
        previousEnd = end;
        index += length;
    }
}

async function prepareDownload() {
    if (!source) throw new Error("Open a local file first.");
    if (!wasm.hx_export()) {
        postMessage({ kind: "export_failed" });
        publish();
        return;
    }
    const input = source;
    const task = { canceled: false };
    exportTask = task;
    postMessage({ kind: "exporting" });
    try {
        const snapshot = output().slice();
        // Reuse the original Blob's ranges. Only pending overwrite bytes are
        // copied to JavaScript; untouched source bytes stay in Blob storage.
        const parts = [];
        const batches = [];
        let position = 0;
        let entries = 0;
        for (const patch of patchLayout(snapshot, BigInt(input.size))) {
            if (entries++ % 128 === 0) {
                if (parts.length) batches.push(new Blob(parts.splice(0)));
                await new Promise((resolve) => setTimeout(resolve, 0));
                if (task.canceled) return;
            }
            if (position < patch.start) parts.push(input.slice(position, patch.start));
            parts.push(patch.bytes);
            position = patch.end;
        }
        if (position < input.size) parts.push(input.slice(position));
        const blob = new Blob([...batches, ...parts], { type: "application/octet-stream" });
        if (blob.size !== input.size) throw new Error("The download length differs from the file length.");
        postMessage({ kind: "download", blob, name: input.name });
    } finally {
        exportTask = undefined;
        if (task.canceled) postMessage({ kind: "export_canceled" });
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
            cache.clear();
            postMessage({ kind: "opened" });
            request({ action: "resize", ...message.viewport });
            publish();
            break;
        }
        case "pointer":
            if (message.frameId !== frameId) return;
            request(message.command);
            publish();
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
                request({ action: macroActive ? "macro_cancel" : "search_cancel" });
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
