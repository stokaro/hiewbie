import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, open, readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const [, , glue, guests, peModule, xorModule, chrome] = process.argv;
assert(chrome, "Usage: node probe_retrowin32_chrome.mjs GLUE_DIR GUEST_DIR PE_HEM XOR_HEM CHROME");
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
    }
}
const wasmBytes = await bounded(join(glue, "glue_bg.wasm"), 16 * 1024 * 1024);
assets.set("/glue_bg.wasm", ["application/wasm", wasmBytes]);
assets.set("/glue.js", ["text/javascript", await bounded(join(glue, "glue.js"), 512 * 1024)]);
assets.set("/worker.mjs", ["text/javascript", await bounded(here("retrowin32-worker.mjs"), 32 * 1024)]);

async function page(config) {
    const buffer = async (path) => {
        const response = await fetch(path);
        if (!response.ok) throw new Error(`Missing ${path}`);
        return new Uint8Array(await response.arrayBuffer());
    };
    const wasm = await WebAssembly.compileStreaming(fetch("/glue_bg.wasm"));
    async function replay(executable, library, libraryName, budget) {
        const worker = new Worker("/worker.mjs", { type: "module" });
        let timer;
        try {
            return await new Promise((resolve, reject) => {
                timer = setTimeout(() => reject(new Error("HEM worker deadline")), 15_000);
                worker.onerror = (error) => reject(new Error(error.message));
                worker.onmessage = ({ data }) => resolve(data);
                worker.postMessage({ wasm, executable, library, libraryName, budget });
            });
        } finally {
            clearTimeout(timer);
            worker.terminate();
        }
    }
    const results = {};
    let instructionLimit;
    for (const [kind, libraryName] of Object.entries(config)) {
        const library = await buffer(libraryName);
        results[kind] = [];
        for (let index = 0; index < 3; index += 1) {
            const executable = await buffer(`${kind}-${index}.exe`);
            if (!instructionLimit) instructionLimit = await replay(executable, library, libraryName, 2);
            results[kind].push(await replay(executable, library, libraryName));
        }
    }
    return { browser: navigator.userAgent, imports: WebAssembly.Module.imports(wasm), instructionLimit, results };
}

const config = Object.fromEntries(Object.entries(modules).map(([name, { filename }]) => [name, filename]));
assets.set("/", ["text/html", "<!doctype html><meta charset=utf-8><title>HEM worker replay</title><script type=module src=/page.mjs></script>"]);
assets.set("/page.mjs", ["text/javascript", `(${page.toString()})(${JSON.stringify(config)})
    .catch(error => ({ error: String(error) }))
    .then(report => fetch('/report', { method: 'POST', body: JSON.stringify(report) }));`]);

const { promise: result, resolve: report, reject: fail } = Promise.withResolvers();
const server = createServer(async (request, response) => {
    response.setHeader("Content-Security-Policy", "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src 'self'");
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
    const verified = {};
    for (const [kind, cases] of Object.entries(output.results)) {
        verified[kind] = {};
        for (const [index, policy] of policies.entries()) {
            const { stdout, status, exitCode, opened, denied, instructions, memoryBytes, wallMs, error } = cases[index];
            assert(status === "exit" && exitCode === 0, `${kind}/${policy}: ${error ?? JSON.stringify(cases[index])}`);
            assert.deepEqual([...opened].sort(), ["probe.exe", modules[kind].filename].sort());
            assert.deepEqual(denied, []);
            const lines = stdout.trimEnd().split(/\r?\n/);
            const expected = native[kind][policy].expected;
            assert.deepEqual(lines.filter((line) => expected.includes(line)), expected);
            assert.equal(lines.at(-1), expected.at(-1));
            assert.deepEqual(lines.filter((line) => line.startsWith("baseline ")), [`baseline ${proposals.baseline.toUpperCase()}`]);
            const hex = (value, digits) => value.toString(16).padStart(digits, "0").toUpperCase();
            const patchLines = proposals.cases[kind][policy].map(({ offset, before, after }) => `patch ${hex(offset, 8)} 0000${hex(before, 2)}${hex(after, 2)}`);
            assert.deepEqual(lines.filter((line) => line.startsWith("patch ")), patchLines);
            verified[kind][policy] = { exitCode, instructions, memoryBytes, wallMs, matchesNativeTraceAndBytes: true };
        }
    }
    assert.deepEqual(Object.keys(verified).sort(), ["pe", "xor"]);
    console.log(JSON.stringify({ browser: output.browser, driverPlatform: process.platform, driverArchitecture: process.arch,
        wasmBytes: wasmBytes.length, wasmSha256: sha(wasmBytes), imports: output.imports, guestSha256: inputHashes,
        instructionLimit: { requestedInstructions: 2, observedInstructions: output.instructionLimit.instructions }, results: verified }, null, 2));
} finally {
    deadline.abort();
    server.close();
    server.closeAllConnections();
    if (browser && browser.exitCode === null && browser.signalCode === null) {
        browser.kill();
        await once(browser, "exit", { signal: AbortSignal.timeout(3000) }).catch(() => undefined);
    }
    await rm(profile, { force: true, recursive: true });
}
