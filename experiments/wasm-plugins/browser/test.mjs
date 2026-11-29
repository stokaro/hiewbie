const reporter = new TextEncoder();
const before = [0, 255, 18, 128, 90];
const expected = [255, 0, 237, 127, 165];

function check(condition, message) {
    if (!condition) throw new Error(message);
}

function bytesMatch(actual, expectedBytes) {
    return actual.length === expectedBytes.length && expectedBytes.every((byte, index) => actual[index] === byte);
}

async function sha256(bytes) {
    const digest = await crypto.subtle.digest("SHA-256", bytes);
    return Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, "0")).join("");
}

async function load(path) {
    const response = await fetch(path);
    if (!response.ok) throw new Error(path + ": " + response.status);
    return new Uint8Array(await response.arrayBuffer());
}

// The owner controls both deadlines and cancellation. Each run has its own
// worker so queued or late messages cannot become an editor proposal.
function runWorker(path, data, { signal, timeoutMs = 5000, onActive } = {}) {
    const started = performance.now();
    return new Promise((resolve, reject) => {
        if (signal?.aborted) {
            reject(new Error("canceled"));
            return;
        }
        const worker = new Worker(path, { type: "module" });
        function finish(value, error) {
            worker.onmessage = null;
            worker.onerror = null;
            clearTimeout(timer);
            signal?.removeEventListener("abort", cancel);
            worker.terminate();
            if (error) reject(error);
            else resolve({ ...value, elapsedMs: performance.now() - started });
        }
        const cancel = () => finish(undefined, new Error("canceled"));
        const timer = setTimeout(() => finish(undefined, new Error("deadline")), timeoutMs);
        signal?.addEventListener("abort", cancel, { once: true });
        worker.onerror = (error) => finish(undefined, new Error(error.message));
        worker.onmessage = (event) => {
            if (event.data.active) onActive?.();
            else finish(event.data);
        };
        if (data) worker.postMessage(data);
    });
}

async function expectTerminated(result, expectedError) {
    try {
        await result;
        throw new Error("worker returned a proposal");
    } catch (error) {
        check(error.message === expectedError, "unexpected termination: " + error.message);
    }
}

async function tests() {
    // Build one logical 4 GiB file using shared Blob parts. Read only the
    // selected five-byte slice above 4 GiB. The worker receives that copy.
    const part = new Blob([new Uint8Array(4 * 1024 * 1024)]);
    const offset = 0x100000010;
    const fixture = new File([
        ...Array(1024).fill(part), new Uint8Array(16), Uint8Array.from(before),
    ], "generated.bin");
    const input = new Uint8Array(await fixture.slice(offset, offset + before.length).arrayBuffer());
    check(bytesMatch(input, before), "large-file slice mismatch");

    const guests = [];
    for (const language of ["c", "rust"]) {
        const module = await load("/" + language + ".wasm");
        const proposal = await runWorker("/worker.mjs", { module, input });
        check(proposal.output && bytesMatch(proposal.output, expected), language + " output mismatch: " + proposal.error);
        check(bytesMatch(input, before), language + " changed the editor snapshot");
        guests.push({
            language, size: module.byteLength, elapsedMs: proposal.elapsedMs, workMs: proposal.workMs,
            sha256: await sha256(module),
        });
    }

    const rejectionCases = {
        "wrong-version": "incompatible ABI",
        "capability": "unavailable capability",
        "start": "without a start function",
        "memory": "invalid span",
        "grow": "invalid span",
        "bad-pointer": "invalid span",
        "bad-length": "different length",
        "trap": "trapped",
        "spin": "instruction budget",
        "missing-entry": "required ABI functions",
    };
    for (const [name, expectedError] of Object.entries(rejectionCases)) {
        const module = await load("/" + name + ".wasm");
        const rejected = await runWorker("/worker.mjs", { module, input });
        check(rejected.error?.includes(expectedError) && !rejected.output, name + ": " + JSON.stringify(rejected));
        check(bytesMatch(input, before), name + " changed the editor snapshot");
    }
    const oversized = await runWorker("/worker.mjs", { module: new Uint8Array(65537), input });
    check(oversized.error?.includes("loading budget"), "unbounded module input");

    const control = new AbortController();
    let active = false;
    await expectTerminated(runWorker("/cancel.mjs", null, {
        signal: control.signal,
        onActive: () => {
            active = true;
            setTimeout(() => control.abort(), 25);
        },
    }), "canceled");
    check(active, "cancel ran before guest execution");
    active = false;
    await expectTerminated(runWorker("/cancel.mjs", null, {
        timeoutMs: 1000,
        onActive: () => { active = true; },
    }), "deadline");
    check(active, "deadline elapsed before guest execution");
    const module = await load("/c.wasm");
    const rerun = await runWorker("/worker.mjs", { module, input });
    check(rerun.output && bytesMatch(rerun.output, expected), "recovery worker failed");
    const original = new Uint8Array(await fixture.slice(offset, offset + before.length).arrayBuffer());
    check(bytesMatch(original, before), "guest execution changed the input file");

    const component = await load("/component.wasm");
    check(!WebAssembly.validate(component), "browser accepted the component as raw Core Wasm");
    const started = performance.now();
    const { propose } = await import("/adapted/component.js");
    check(bytesMatch(propose(input), expected), "browser component adapter output mismatch");
    return {
        browser: navigator.userAgent,
        fileSize: fixture.size, offset, readSize: input.byteLength,
        guests, rejected: Object.keys(rejectionCases), cancellation: "explicit and deadline",
        componentBytes: component.byteLength, componentDirect: false,
        adapterMs: performance.now() - started, componentSha256: await sha256(component),
    };
}

let report;
try {
    report = { ok: true, ...await tests() };
} catch (error) {
    report = { ok: false, error: error.stack ?? String(error) };
}
await fetch("/result", { method: "POST", body: reporter.encode(JSON.stringify(report)) });
