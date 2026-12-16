// Dedicated original-HEM worker. Only this worker may block on Atomics while
// the editor worker or the page answers a synchronous HiewGate call.

const MAX_FRAME = 4 * 1024 * 1024 + 64 * 1024;
const CONTROL_BYTES = 16;
let wasm;
let channel;
let control;
let shared;
let generation = 0;

function copiedFrame(pointer, length) {
    const start = pointer >>> 0;
    if (!wasm || length < 0 || length > MAX_FRAME || start + length > wasm.memory.buffer.byteLength) {
        return null;
    }
    return new Uint8Array(wasm.memory.buffer, start, length).slice();
}

function exchange(request, requestLength, reply, replyCapacity) {
    const frame = copiedFrame(request, requestLength);
    const output = reply >>> 0;
    if (!frame || !control || frame.length > shared.length || replyCapacity > shared.length ||
        output + replyCapacity > wasm.memory.buffer.byteLength || Atomics.load(control, 0) !== 0) return -1;
    shared.set(frame);
    Atomics.store(control, 1, frame.length);
    Atomics.store(control, 2, generation);
    Atomics.store(control, 0, 1);
    postMessage({ kind: "exchange", generation });
    Atomics.wait(control, 0, 1);
    if (Atomics.load(control, 0) !== 2 || Atomics.load(control, 2) !== generation) return -1;
    const length = Atomics.load(control, 1);
    if (length <= 0 || length > replyCapacity || length > shared.length) return -1;
    new Uint8Array(wasm.memory.buffer, output, length).set(shared.subarray(0, length));
    Atomics.store(control, 0, 0);
    return length;
}

function notify(message, length) {
    const frame = copiedFrame(message, length);
    if (frame) postMessage({ kind: "frame", frame: frame.buffer }, [frame.buffer]);
}

async function instantiate() {
    const response = await fetch("./hiewbie_hem_browser.wasm", { cache: "no-store" });
    if (!response.ok) throw new Error(`Could not load the portable HEM runtime (${response.status}).`);
    const module = await WebAssembly.compile(await response.arrayBuffer());
    const instance = await WebAssembly.instantiate(module, {
        hiewbie: { hem_exchange: exchange, hem_notify: notify },
    });
    wasm = instance.exports;
}

function outputFrame() {
    const frame = copiedFrame(wasm.hb_output(), wasm.hb_output_length());
    if (!frame) throw new Error("The portable HEM runtime returned an invalid frame.");
    postMessage({ kind: "frame", frame: frame.buffer }, [frame.buffer]);
}

const ready = instantiate();

self.onmessage = async ({ data: message }) => {
    try {
        await ready;
        if (message.kind === "initialize") {
            if (!(message.channel instanceof SharedArrayBuffer) ||
                message.channel.byteLength !== CONTROL_BYTES + MAX_FRAME) {
                throw new Error("The portable HEM channel has an invalid size.");
            }
            const bytes = new Uint8Array(message.bytes);
            const name = new TextEncoder().encode(message.name);
            if (!bytes.length) throw new Error("Choose one original HEM module.");
            channel = message.channel;
            control = new Int32Array(channel, 0, 4);
            shared = new Uint8Array(channel, CONTROL_BYTES);
            generation = message.generation >>> 0;
            Atomics.store(control, 0, 0);
            const pointer = wasm.hb_reserve(bytes.length) >>> 0;
            if (!pointer) throw new Error("The HEM module exceeds the portable input limit.");
            new Uint8Array(wasm.memory.buffer, pointer, bytes.length).set(bytes);
            const namePointer = wasm.hb_reserve_name(name.length) >>> 0;
            if (!namePointer) throw new Error("The HEM module name exceeds the portable limit.");
            new Uint8Array(wasm.memory.buffer, namePointer, name.length).set(name);
            if (!wasm.hb_initialize()) {
                outputFrame();
                return;
            }
            outputFrame();
            const grant = new Uint8Array(message.grant);
            if (!grant.length || grant.length > MAX_FRAME) {
                throw new Error("The portable HEM document grant is invalid.");
            }
            const grantPointer = wasm.hb_reserve(grant.length) >>> 0;
            if (!grantPointer) throw new Error("The portable HEM document grant exceeds the wire limit.");
            new Uint8Array(wasm.memory.buffer, grantPointer, grant.length).set(grant);
            if (!wasm.hb_grant()) {
                outputFrame();
                return;
            }
            const { flags, columns, rows, fileHash } = message.invocation;
            wasm.hb_invoke(flags >>> 0, columns >>> 0, rows >>> 0, fileHash >>> 0);
            outputFrame();
            return;
        }
        if (message.kind === "unload") {
            wasm.hb_unload();
            outputFrame();
            return;
        }
        throw new Error("Unknown portable HEM worker request.");
    } catch (error) {
        postMessage({ kind: "error", text: String(error.message ?? error), generation });
    }
};

ready.then(() => postMessage({ kind: "ready" })).catch((error) => {
    postMessage({ kind: "error", text: String(error.message ?? error), generation });
});
