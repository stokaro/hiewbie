import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, open, readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const [, , glue, guests, peModule, xorModule, chrome, mode] = process.argv;
assert(chrome, "Usage: node probe_retrowin32_chrome.mjs GLUE_DIR GUEST_DIR PE_HEM XOR_HEM CHROME [INTERACTIVE_GUEST_DIR | --editor-document]");
const liveDocument = mode === "--editor-document";
const interactiveGuests = liveDocument ? undefined : mode;
const modules = {
    pe: { filename: "peentrypointhere.hem.dll", path: peModule },
    xor: { filename: "xorblock.hem.dll", path: xorModule },
};
const here = (name) => new URL(name, import.meta.url);
const pins = JSON.parse(await readFile(here("inventory-inputs.json"), "utf8"));
const proposals = JSON.parse(await readFile(here("transaction-proposals.json"), "utf8"));
const native = JSON.parse(await readFile(here("linux-original-replay.json"), "utf8")).linux_cases;
const policies = ["accept", "cancel", "read-only"];
const sha = (data) => createHash("sha256").update(data).digest("hex");
const assets = new Map();
const inputHashes = {};
let snapshot;
if (liveDocument) {
    const bytes = Buffer.alloc(1024);
    let size = 0;
    for await (const chunk of process.stdin) {
        assert(chunk.length <= bytes.length - size, "Oversized HEM editor snapshot");
        chunk.copy(bytes, size);
        size += chunk.length;
    }
    assert.equal(size, bytes.length, "Short HEM editor snapshot");
    snapshot = bytes;
    assets.set("/hem-document", ["application/octet-stream", bytes]);
}

async function bounded(path, limit) {
    const file = await open(path, "r");
    try {
        const info = await file.stat();
        assert(info.isFile() && info.size > 0 && info.size <= limit, "Missing or oversized probe input");
        const data = Buffer.alloc(info.size);
        const { bytesRead } = await file.read(data);
        assert.equal(bytesRead, data.length, "Short probe input");
        return data;
    } finally {
        await file.close();
    }
}

for (const [kind, { filename, path }] of Object.entries(modules)) {
    const data = await bounded(path, 64 * 1024);
    const pin = pins.archives.flatMap((source) => source.members).find((member) => member.path.toLowerCase() + ".dll" === filename);
    assert.equal(sha(data), pin.sha256, `Expected original ${kind} module`);
    assets.set(`/${filename}`, ["application/octet-stream", data]);
    for (const [index] of policies.entries()) {
        const name = `${kind}-${index}.exe`;
        const exe = await bounded(join(guests, name), 64 * 1024);
        assets.set(`/${name}`, ["application/octet-stream", exe]);
        inputHashes[name] = sha(exe);
        if (interactiveGuests && index < 2) {
            const interactive = await bounded(join(interactiveGuests, name), 64 * 1024);
            const interactiveName = `interactive-${name}`;
            assets.set(`/${interactiveName}`, ["application/octet-stream", interactive]);
            inputHashes[interactiveName] = sha(interactive);
        }
    }
}
const wasmBytes = await bounded(join(glue, "glue_bg.wasm"), 16 * 1024 * 1024);
assets.set("/glue_bg.wasm", ["application/wasm", wasmBytes]);
assets.set("/glue.js", ["text/javascript", await bounded(join(glue, "glue.js"), 512 * 1024)]);
assets.set("/worker.mjs", ["text/javascript", await bounded(here("retrowin32-worker.mjs"), 32 * 1024)]);

async function page(config, interactiveEnabled, liveDocument) {
    const buffer = async (path) => {
        const response = await fetch(path);
        if (!response.ok) throw new Error(`Missing ${path}`);
        return new Uint8Array(await response.arrayBuffer());
    };
    const wasm = await WebAssembly.compileStreaming(fetch("/glue_bg.wasm"));
    const documentBytes = liveDocument ? await buffer("hem-document") : undefined;
    async function replay(executable, library, libraryName, { budget, action } = {}) {
        const worker = new Worker("/worker.mjs", { type: "module" });
        const promptBuffer = action ? new SharedArrayBuffer(Int32Array.BYTES_PER_ELEMENT) : undefined;
        const prompt = promptBuffer && new Int32Array(promptBuffer);
        let runTimer;
        let replyTimer;
        let activeStarted = performance.now();
        let activeBudget = 15_000;
        let prompts = 0;
        try {
            return await new Promise((resolve, reject) => {
                function startRunTimer() {
                    activeStarted = performance.now();
                    runTimer = setTimeout(() => reject(new Error("HEM worker deadline")), activeBudget);
                }
                startRunTimer();
                worker.onerror = (error) => reject(new Error(error.message));
                worker.onmessage = ({ data }) => {
                    if (data.phase !== "prompt") {
                        resolve({ ...data, prompts });
                        return;
                    }
                    prompts += 1;
                    if (!prompt || prompts !== 1) {
                        reject(new Error("Unexpected HEM prompt"));
                        return;
                    }
                    clearTimeout(runTimer);
                    activeBudget = Math.max(0, activeBudget - (performance.now() - activeStarted));
                    if (action === "timeout") {
                        replyTimer = setTimeout(() => reject(new Error("HEM worker did not report its prompt deadline")), 6_000);
                        return;
                    }
                    replyTimer = setTimeout(() => {
                        if (action === "abort") {
                            worker.terminate();
                            resolve({ status: "aborted", prompts });
                            return;
                        }
                        startRunTimer();
                        Atomics.store(prompt, 0, action === "accept" ? 1 : 2);
                        Atomics.notify(prompt, 0);
                    }, 40);
                };
                worker.postMessage({ wasm, executable, library, libraryName, budget, promptBuffer, documentBytes });
            });
        } finally {
            clearTimeout(runTimer);
            clearTimeout(replyTimer);
            worker.terminate();
        }
    }
    const results = {};
    const interactive = {};
    let instructionLimit;
    for (const [kind, libraryName] of Object.entries(config)) {
        const library = await buffer(libraryName);
        results[kind] = [];
        for (let index = 0; index < 3; index += 1) {
            const executable = await buffer(`${kind}-${index}.exe`);
            if (!instructionLimit) instructionLimit = await replay(executable, library, libraryName, { budget: 2 });
            results[kind].push(await replay(executable, library, libraryName));
        }
        if (interactiveEnabled) {
            if (!crossOriginIsolated) throw new Error("Interactive HEM requires a cross-origin isolated worker");
            const accept = await buffer(`interactive-${kind}-0.exe`);
            const cancel = await buffer(`interactive-${kind}-1.exe`);
            // Kill a waiting worker first, then use an independent replacement for the same guest.
            interactive[kind] = {
                abort: await replay(accept, library, libraryName, { action: "abort" }),
                timeout: await replay(accept, library, libraryName, { action: "timeout" }),
                accept: await replay(accept, library, libraryName, { action: "accept" }),
                cancel: await replay(cancel, library, libraryName, { action: "cancel" }),
            };
        }
    }
    return { browser: navigator.userAgent, imports: WebAssembly.Module.imports(wasm), instructionLimit, results, interactive };
}

const config = Object.fromEntries(Object.entries(modules).map(([name, { filename }]) => [name, filename]));
assets.set("/", ["text/html", "<!doctype html><meta charset=utf-8><title>HEM worker replay</title><script type=module src=/page.mjs></script>"]);
assets.set("/page.mjs", ["text/javascript", `(${page.toString()})(${JSON.stringify(config)}, ${Boolean(interactiveGuests)}, ${liveDocument})
    .catch(error => ({ error: String(error) }))
    .then(report => fetch('/report', { method: 'POST', body: JSON.stringify(report) }));`]);

const { promise: result, resolve: report, reject: fail } = Promise.withResolvers();
const server = createServer(async (request, response) => {
    response.setHeader("Content-Security-Policy", "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src 'self'");
    response.setHeader("Cross-Origin-Opener-Policy", "same-origin");
    response.setHeader("Cross-Origin-Embedder-Policy", "require-corp");
    try {
        if (request.method === "POST" && request.url === "/report") {
            let size = 0;
            const body = [];
            for await (const chunk of request) {
                size += chunk.length;
                assert(size <= 512 * 1024, "Oversized browser result");
                body.push(chunk);
            }
            response.writeHead(204).end();
            report(JSON.parse(Buffer.concat(body)));
            return;
        }
        const asset = request.method === "GET" && assets.get(request.url);
        if (asset) response.writeHead(200, { "Content-Type": asset[0] }).end(asset[1]);
        else response.writeHead(404).end();
    } catch (error) {
        response.destroy();
        fail(error);
    }
});

const profile = await mkdtemp(join(tmpdir(), "hiewbie-retrowin32-chrome-"));
let browser;
const deadline = new AbortController();
try {
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    browser = spawn(chrome, ["--headless", "--no-first-run", "--disable-background-networking",
        `--user-data-dir=${profile}`, `http://127.0.0.1:${server.address().port}/`], { stdio: "ignore" });
    const output = await Promise.race([
        result,
        once(browser, "exit", { signal: deadline.signal }).then(([code]) => { throw new Error(`Chrome exited (${code})`); }),
        delay(120_000, undefined, { signal: deadline.signal }).then(() => { throw new Error("Browser replay deadline"); }),
    ]);
    assert(!output.error, output.error);
    assert.equal(output.instructionLimit.status, "instruction-limit", JSON.stringify(output.instructionLimit));
    function verify(kind, policy, result, prompted = false) {
        const { stdout, status, exitCode, opened, denied, instructions, memoryBytes, wallMs, error, prompts, promptWaitMs } = result;
        assert(status === "exit" && exitCode === 0, `${kind}/${policy}: ${error ?? JSON.stringify(result)}`);
        const expectedFiles = ["probe.exe", modules[kind].filename];
        if (prompted) expectedFiles.push("hem-prompt");
        if (snapshot) expectedFiles.push("hem-document");
        assert.deepEqual([...opened].sort(), expectedFiles.sort());
        assert.deepEqual(denied, []);
        assert.equal(prompts, Number(prompted));
        const lines = stdout.trimEnd().split(/\r?\n/);
        const expected = native[kind][policy].expected;
        assert.deepEqual(lines.filter((line) => expected.includes(line)), expected);
        assert.equal(lines.at(-1), expected.at(-1));
        const baseline = snapshot ? snapshot.toString("hex") : proposals.baseline;
        assert.deepEqual(lines.filter((line) => line.startsWith("baseline ")), [`baseline ${baseline.toUpperCase()}`]);
        const changes = lines.filter((line) => line.startsWith("patch ")).map((line) => {
            const fields = /^patch ([0-9A-F]{8}) 0000([0-9A-F]{2})([0-9A-F]{2})$/.exec(line);
            assert(fields, "Invalid HEM patch record");
            const [offset, before, after] = fields.slice(1).map((field) => Number.parseInt(field, 16));
            return { offset, before, after };
        });
        const expectedChanges = proposals.cases[kind][policy].map(({ offset, before, after }) => {
            if (!snapshot) return { offset, before, after };
            before = snapshot[offset];
            return { offset, before, after: kind === "xor" ? before ^ 0x41 : after };
        });
        assert.deepEqual(changes, expectedChanges);
        const checked = { exitCode, instructions, memoryBytes, wallMs, matchesNativeTraceAndBytes: true };
        if (snapshot) return { passed: true, edit: { baseline, changes } };
        if (prompted) {
            assert(promptWaitMs > 0, "Expected the guest to wait for an asynchronous reply");
            checked.promptWaitMs = promptWaitMs;
        }
        return checked;
    }
    const verified = Object.fromEntries(Object.entries(output.results).map(([kind, cases]) => [kind,
        Object.fromEntries(policies.map((policy, index) => [policy, verify(kind, policy, cases[index])])),
    ]));
    assert.deepEqual(Object.keys(verified).sort(), ["pe", "xor"]);
    const interactive = {};
    if (interactiveGuests) {
        assert.deepEqual(Object.keys(output.interactive).sort(), ["pe", "xor"]);
        for (const [kind, cases] of Object.entries(output.interactive)) {
            assert.deepEqual(cases.abort, { status: "aborted", prompts: 1 });
            const timeout = cases.timeout;
            assert(timeout.status === "exit" && timeout.exitCode === 91 && timeout.promptTimedOut && timeout.prompts === 1,
                `${kind}/timeout: ${JSON.stringify(timeout)}`);
            assert(!timeout.stdout.split(/\r?\n/).some((line) => /^(patch |staged bytes match)/.test(line)),
                "A timed-out guest must not report a proposal");
            interactive[kind] = {
                abort: cases.abort,
                timeout: { status: "prompt-timeout", exitCode: timeout.exitCode, prompts: timeout.prompts,
                    promptWaitMs: timeout.promptWaitMs, reportedProposal: false },
                accept: verify(kind, "accept", cases.accept, true),
                cancel: verify(kind, "cancel", cases.cancel, true),
            };
        }
    }
    console.log(JSON.stringify(snapshot ? verified : {
        browser: output.browser, driverPlatform: process.platform, driverArchitecture: process.arch,
        wasmBytes: wasmBytes.length, wasmSha256: sha(wasmBytes), imports: output.imports, guestSha256: inputHashes,
        instructionLimit: { requestedInstructions: 2, observedInstructions: output.instructionLimit.instructions },
        results: verified, ...(interactiveGuests ? { interactive } : {}) }, null, 2));
} finally {
    deadline.abort();
    server.close();
    server.closeAllConnections();
    if (browser && browser.exitCode === null && browser.signalCode === null) {
        browser.kill();
        await once(browser, "exit", { signal: AbortSignal.timeout(3000) }).catch(() => undefined);
    }
    await rm(profile, { force: true, recursive: true, maxRetries: 6, retryDelay: 100 });
}
