import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const [, , wasmPath, chrome, mode] = process.argv;
assert(wasmPath && chrome && (mode === undefined || mode === "--lookup"), "Usage: node chrome.mjs WASM CHROME [--lookup]");
const lookup = mode === "--lookup";
const rounds = lookup ? 21 : 7;
const cases = lookup ? 12 : 16;
const wasm = await readFile(wasmPath);
const profile = await mkdtemp(join(tmpdir(), "hiewbie-decoder-index-chrome-"));
const server = createServer((request, response) => {
    if (request.method === "GET" && request.url === "/measure.wasm") {
        response.writeHead(200, { "Content-Type": "application/wasm" }).end(wasm);
    } else {
        response.writeHead(200, { "Content-Type": "text/html" }).end("<!doctype html><title>Decoder index measurement</title>");
    }
});

server.listen(0, "127.0.0.1");
await once(server, "listening");
const browser = spawn(chrome, ["--headless", "--no-first-run", "--disable-background-networking",
    "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank"], { stdio: "ignore" });
let socket;
try {
    let port;
    for (let attempt = 0; attempt < 200 && !port; attempt += 1) {
        const address = await readFile(join(profile, "DevToolsActivePort"), "utf8").catch(() => "");
        port = Number(address.split("\n")[0]);
        if (!port) await delay(50);
    }
    assert(port, "Chrome debugging port");
    const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
    const endpoint = new URL(pages.find((page) => page.type === "page").webSocketDebuggerUrl);
    assert.equal(endpoint.origin, `ws://127.0.0.1:${port}`);
    socket = new WebSocket(endpoint);
    await once(socket, "open", { signal: AbortSignal.timeout(10_000) });
    let nextId = 0;
    function cdp(method, params = {}) {
        const id = ++nextId;
        const controller = new AbortController();
        return new Promise((resolve, reject) => {
            const timeout = setTimeout(() => {
                controller.abort();
                reject(new Error(`Chrome did not respond to ${method}`));
            }, 20_000);
            socket.addEventListener("message", ({ data }) => {
                const message = JSON.parse(data);
                if (message.id !== id) return;
                controller.abort();
                clearTimeout(timeout);
                if (message.error) reject(new Error(`${method}: ${message.error.message}`));
                else resolve(message.result);
            }, { signal: controller.signal });
            socket.send(JSON.stringify({ id, method, params }));
        });
    }
    async function evaluate(expression) {
        const result = await cdp("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
        if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description);
        return result.result.value;
    }
    await cdp("Page.navigate", { url: `http://127.0.0.1:${server.address().port}/` });
    for (let attempt = 0; attempt < 200; attempt += 1) {
        if (await evaluate("document.title === 'Decoder index measurement'").catch(() => false)) break;
        await delay(25);
    }
    await evaluate("WebAssembly.instantiateStreaming(fetch('/measure.wasm')).then(result => { globalThis.measurement = result.instance.exports; })");
    await cdp("Performance.enable", { timeDomain: "threadTicks" });
    const taskSeconds = async () => {
        const { metrics } = await cdp("Performance.getMetrics");
        return metrics.find(({ name }) => name === "TaskDuration").value;
    };
    const results = [];
    for (let round = -1; round < rounds; round += 1) {
        for (let index = 0; index < cases; index += 1) {
            const scenario = ((round + 1) * 11 + index) % cases;
            await evaluate(`measurement.${lookup ? "prepare_lookup" : "prepare"}(${scenario})`);
            const cpuStart = await taskSeconds();
            const result = await evaluate(`(() => {
                const start = performance.now();
                measurement.${lookup ? "measure_lookup" : "measure"}(${scenario});
                const wallNs = Math.round((performance.now() - start) * 1e6);
                const metrics = Array.from({length: 9}, (_, index) => measurement.metric(index) >>> 0);
                return { case: ${scenario}, wall_ns: wallNs, metrics };
            })()`);
            const cpuNs = Math.round((await taskSeconds() - cpuStart) * 1e9);
            if (round >= 0) results.push({ ...result, cpu_ns: cpuNs });
        }
    }
    console.log(JSON.stringify({ userAgent: await evaluate("navigator.userAgent"), results }, null, 2));
} finally {
    socket?.close();
    browser.kill();
    server.close();
    if (browser.exitCode === null && browser.signalCode === null) await once(browser, "exit");
    await rm(profile, { force: true, recursive: true, maxRetries: 6, retryDelay: 100 });
}
