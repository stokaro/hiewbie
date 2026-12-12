import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";

const [, , chrome, baselinePath, policyPath, samplePath, boundary] = process.argv;
assert(chrome && baselinePath && policyPath && samplePath && ["eof", "prefix"].includes(boundary),
    "Usage: node measure_browser.mjs CHROME BASELINE_WASM POLICY_WASM SAMPLE eof|prefix");
const [baseline, policy, sample] = await Promise.all([baselinePath, policyPath, samplePath].map(path => readFile(path)));
assert(sample.length <= 65536, "sample exceeds the probe's bound");

const page = `<!doctype html><meta charset="utf-8"><script>
const worker = new Worker('/benchmark.mjs', {type: 'module'});
function send(result) { fetch('/result', {method: 'POST', body: JSON.stringify(result)}); }
worker.onmessage = event => send(event.data);
worker.onerror = event => send({error: event.message});
</script>`;
const worker = `
const repetitions = 64;
const batches = 31;
const sample = new Uint8Array(await (await fetch('/sample')).arrayBuffer());
if (!crossOriginIsolated) throw new Error('benchmark worker requires cross-origin isolation');
const measurements = {};
for (const name of ['baseline', 'policy']) {
    const response = await fetch('/' + name + '.wasm');
    const {instance} = await WebAssembly.instantiateStreaming(response);
    const exports = instance.exports;
    const pointer = exports.measure_buffer();
    new Uint8Array(exports.memory.buffer, pointer, sample.length).set(sample);
    const run = () => exports.measure_batch(sample.length, ${Number(boundary === "eof")}, repetitions);
    for (let i = 0; i !== 8; ++i) run();
    const times = [];
    let suggestions = 0;
    let allocations = 0;
    let bytes = 0;
    for (let i = 0; i !== batches; ++i) {
        const start = performance.now();
        const found = run();
        times.push(Math.round((performance.now() - start) * 1e6 / repetitions));
        if (found < 0 || found > repetitions) throw new Error('benchmark rejected the input');
        suggestions += found;
        allocations += exports.measure_allocations();
        bytes += exports.measure_bytes();
    }
    times.sort((a, b) => a - b);
    measurements[name] = {p50_ns: times[Math.ceil(batches / 2) - 1],
        p95_ns: times[Math.ceil(batches * .95) - 1], invocations: repetitions * batches,
        suggestions, allocations, bytes_requested: bytes};
}
postMessage({browser: navigator.userAgent, measurements});`;

const result = Promise.withResolvers();
const assets = new Map([
    ["/", ["text/html", page]], ["/benchmark.mjs", ["text/javascript", worker]],
    ["/sample", ["application/octet-stream", sample]], ["/baseline.wasm", ["application/wasm", baseline]],
    ["/policy.wasm", ["application/wasm", policy]],
]);
const server = createServer(async (request, response) => {
    try {
        if (request.method === "POST" && request.url === "/result") {
            let body = "";
            for await (const chunk of request) {
                body += chunk;
                assert(body.length < 65536, "oversized benchmark result");
            }
            response.writeHead(204).end();
            result.resolve(JSON.parse(body));
            return;
        }
        const asset = assets.get(request.url);
        if (request.method !== "GET" || !asset) {
            response.writeHead(404).end();
            return;
        }
        response.writeHead(200, {"Content-Type": asset[0],
            "Cross-Origin-Opener-Policy": "same-origin", "Cross-Origin-Embedder-Policy": "require-corp"}).end(asset[1]);
    } catch (error) {
        response.destroy();
        result.reject(error);
    }
});

const profile = await mkdtemp(join(tmpdir(), "hiewbie-detector-bench-"));
let browser;
const timer = setTimeout(() => result.reject(new Error("benchmark worker timed out")), 30000);
try {
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    const url = `http://127.0.0.1:${server.address().port}/`;
    browser = spawn(chrome, ["--headless", "--no-first-run", "--disable-background-networking",
        `--user-data-dir=${profile}`, url], {stdio: "ignore"});
    browser.on("error", result.reject);
    browser.on("exit", code => result.reject(new Error(`Chromium exited before measuring (${code})`)));
    const report = await result.promise;
    assert(!report.error, report.error);
    assert(report.measurements?.baseline?.invocations === 1984 && report.measurements?.policy?.invocations === 1984);
    console.log(JSON.stringify({wasm_bytes: {baseline: baseline.length, policy: policy.length}, ...report}, null, 2));
} finally {
    clearTimeout(timer);
    if (browser?.pid && browser.exitCode === null && browser.signalCode === null) {
        browser.kill();
        await once(browser, "exit");
    }
    server.closeAllConnections();
    await new Promise(resolve => server.close(resolve));
    await rm(profile, {recursive: true, force: true});
}
