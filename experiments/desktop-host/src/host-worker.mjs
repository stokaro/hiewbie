
// A file that native code holds open. It has the parts of a Blob that the
// worker uses: a name, a size and ranges.
class HostRange {
    constructor(start, end) { Object.assign(this, { start, size: end - start }); }
}

class HostFile {
    constructor({ name, size }) { Object.assign(this, { name, size }); }
    slice(start, end) { return new HostRange(start, end); }
}

function hostFile(file) {
    block = undefined;
    return file?.hostFile ? new HostFile(file) : file;
}

function hostRequest(method, path, body = null) {
    // The engine reads inside a synchronous WebAssembly import, so the request
    // has to wait as well. Only this worker stops, never the page.
    const call = new XMLHttpRequest();
    call.open(method, path, false);
    call.responseType = "arraybuffer";
    call.send(body);
    if (call.status !== 200) throw new Error(new TextDecoder().decode(call.response) || "The native host refused a request.");
    return call.response;
}

// A scan reads page after page, and each request costs milliseconds. Once two
// pages follow each other, the next request takes a larger block.
const READ_AHEAD = 4 * 1024 * 1024;
let block;
let nextPage;

function readHost({ start, size }) {
    if (block && start >= block.start && start + size <= block.start + block.bytes.byteLength) {
        nextPage = start + size;
        return block.bytes.slice(start - block.start, start - block.start + size);
    }
    const length = start === nextPage ? Math.min(Math.max(READ_AHEAD, size), source.size - start) : size;
    nextPage = start + size;
    const bytes = hostRequest("GET", `/host/read?offset=${start}&length=${length}`);
    if (length === size) return bytes;
    block = { start, bytes };
    return bytes.slice(0, size);
}

function hostReader(browser) {
    return {
        readAsArrayBuffer: (range) => range instanceof HostRange ? readHost(range) : browser.readAsArrayBuffer(range),
    };
}

// The engine describes the edited document as ranges of the old file and new
// bytes. Only these records cross to the host, not the file.
function commitHostFile() {
    if (!wasm.hx_dirty()) {
        postMessage({ kind: "commit_canceled", unchanged: true });
        return;
    }
    if (!wasm.hx_copy_start()) throw new Error("The editor could not start the save.");
    const plan = [output().slice()];
    for (;;) {
        const result = wasm.hx_copy_step();
        if (!result) throw new Error("The editor could not describe the edited document.");
        if (result === 2) break;
        plan.push(output().slice());
    }
    const body = new Uint8Array(plan.reduce((length, part) => length + part.length, 0));
    plan.reduce((at, part) => { body.set(part, at); return at + part.length; }, 0);
    const { size } = JSON.parse(new TextDecoder().decode(hostRequest("POST", "/host/save", body)));
    source = new HostFile({ name: source.name, size });
    block = undefined;
    cache.clear();
    if (!wasm.hx_complete_save(BigInt(size))) throw new Error("The editor did not take over the saved file.");
    sessionModified = false;
    publish();
    postMessage({ kind: "committed" });
}
