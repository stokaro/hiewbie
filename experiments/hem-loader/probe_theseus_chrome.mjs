import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const [, , root, chrome, portArgument = "41795"] = process.argv;
assert(root && chrome, "Usage: node probe_theseus_chrome.mjs THESEUS_WEB CHROME [PORT]");
const port = Number(portArgument);
assert(Number.isInteger(port) && port > 1023 && port <= 65535, "Invalid loopback port");
const dir = await mkdtemp(join(tmpdir(), "hiewbie-theseus-chrome-"));
const url = `http://127.0.0.1:${port}/?exe=winapi`;
const config = join(dir, "vite.config.mjs");
await writeFile(config, `export default { server: { headers: {
    'Cross-Origin-Opener-Policy': 'same-origin',
    'Cross-Origin-Embedder-Policy': 'require-corp',
} } };\n`);
const server = spawn(process.execPath, ["node_modules/vite/bin/vite.js", "--host", "127.0.0.1", "--port", String(port), "--strictPort", "--config", config], { cwd: root });
server.stderr.on("data", (value) => process.stderr.write(value));
let browser;
let socket;
const errors = [];

async function poll(check, description, attempts = 220) {
    for (let attempt = 0; attempt < attempts; ++attempt) {
        const value = await check().catch(() => undefined);
        if (value) return value;
        await delay(50);
    }
    throw new Error(description);
}

try {
    await poll(async () => (await fetch(url)).ok, "Vite did not serve the upstream page");
    const localWasm = await readFile(join(root, "exe/winapi/winapi_bg.wasm"));
    const servedWasm = await fetch(new URL("/exe/winapi/winapi_bg.wasm", url));
    assert(servedWasm.ok);
    assert.deepEqual(Buffer.from(await servedWasm.arrayBuffer()), localWasm);
    browser = spawn(chrome, ["--headless", "--no-first-run", "--disable-background-networking",
        "--remote-debugging-port=0", `--user-data-dir=${dir}`, "about:blank"], { stdio: "ignore" });
    const debugPort = await poll(async () => Number((await readFile(join(dir, "DevToolsActivePort"), "utf8")).split("\n")[0]), "Chrome debug port is unavailable");
    const pages = await (await fetch(`http://127.0.0.1:${debugPort}/json/list`)).json();
    const endpoint = new URL(pages.find((page) => page.type === "page").webSocketDebuggerUrl);
    assert.equal(endpoint.origin, `ws://127.0.0.1:${debugPort}`);
    socket = new WebSocket(endpoint);
    await once(socket, "open", { signal: AbortSignal.timeout(10_000) });
    let id = 0;
    const calls = new Map();
    socket.addEventListener("message", ({ data }) => {
        const message = JSON.parse(data);
        if (message.method === "Runtime.exceptionThrown") errors.push(message.params.exceptionDetails.exception?.description ?? message.params.exceptionDetails.text);
        if (message.method === "Log.entryAdded" && message.params.entry.level === "error") errors.push({text: message.params.entry.text, url: message.params.entry.url});
        if (message.method === "Runtime.consoleAPICalled" && message.params.type === "error") errors.push(message.params.args.map((arg) => arg.description ?? arg.value));
        if (!Number.isSafeInteger(message.id)) return;
        const pending = calls.get(message.id);
        if (!pending) return;
        calls.delete(message.id);
        clearTimeout(pending.timeout);
        if (message.error) pending.reject(new Error(message.error.message));
        else pending.resolve(message.result);
    });
    function cdp(method, params = {}) {
        const ownId = ++id;
        return new Promise((resolve, reject) => {
            const timeout = setTimeout(() => { calls.delete(ownId); reject(new Error(`${method} timed out`)); }, 12_000);
            calls.set(ownId, { timeout, resolve, reject });
            socket.send(JSON.stringify({ id: ownId, method, params }));
        });
    }
    async function evaluate(expression) {
        const result = await cdp("Runtime.evaluate", { expression, returnByValue: true });
        return result.result.value;
    }
    await cdp("Runtime.enable");
    await cdp("Log.enable");
    await cdp("Page.navigate", { url });
    let snapshot;
    await poll(async () => {
        snapshot = await evaluate(`({ text: document.querySelector('#console')?.textContent,
            isolated: crossOriginIsolated, browser: navigator.userAgent,
            scripts: performance.getEntriesByType('resource').map(e => new URL(e.name).pathname) })`);
        return snapshot?.isolated && snapshot.text === "hello";
    }, "The WinAPI worker did not produce its expected console output").catch((error) => {
        console.error(JSON.stringify({ snapshot, errors }, null, 2));
        throw error;
    });
    const wasmSha256 = createHash("sha256").update(localWasm).digest("hex");
    console.log(JSON.stringify({ ...snapshot, wasmSha256, errors }, null, 2));
} finally {
    socket?.close();
    if (browser && browser.exitCode === null && browser.signalCode === null) {
        browser.kill();
        await once(browser, "exit");
    }
    if (server.exitCode === null && server.signalCode === null) {
        server.kill();
        await once(server, "exit");
    }
    await rm(dir, { force: true, recursive: true });
}
