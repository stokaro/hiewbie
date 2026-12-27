// Replay qualified original HEM modules in the packaged browser editor.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";

import online from "../online-worker.mjs";
import { artifactIdentity, browserRssBytes, instrumentHemWorker, metricsChannel, timings } from "./hem_browser_metrics.mjs";

const metricsPath = process.env.HIEWBIE_HEM_BROWSER_METRICS;
const questionsModule = process.env.HIEWBIE_HEM_QUESTIONS;

const [archive, chrome = "google-chrome", peEntry, peInput, xorBlock, xorInput, sandboxOption] =
    process.argv.slice(2);
if (![archive, peEntry, peInput, xorBlock, xorInput].every(Boolean)) {
    throw new Error("Usage: node scripts/hem_browser_smoke.mjs ARCHIVE CHROME PE_ENTRY PE_INPUT XOR_BLOCK XOR_INPUT [--no-sandbox]");
}
if (sandboxOption !== undefined && sandboxOption !== "--no-sandbox") {
    throw new Error(`Unsupported browser launch option: ${sandboxOption}`);
}

async function poll(label, predicate, timeout = 30_000) {
    const deadline = Date.now() + timeout;
    let failure;
    while (Date.now() < deadline) {
        try {
            const result = await predicate();
            if (result) return result;
            failure = undefined;
        } catch (error) {
            failure = error;
        }
        await delay(35);
    }
    throw new Error(`Timed out waiting for ${label}${failure ? `: ${failure.message}` : ""}`);
}

const directory = await mkdtemp(join(tmpdir(), "hiewbie-hem-browser-"));
const site = join(directory, "site");
const profile = join(directory, "profile");
const downloads = join(directory, "downloads");
const requests = [];
let failNextRuntimeLoad = false;
let stallNextRuntimeLoad = false;
let stalledResponse;
const assets = new Map([
    ["/", ["index.html", "text/html"]],
    ["/without-isolation", ["index.html", "text/html"]],
    ["/terminal.css", ["terminal.css", "text/css"]],
    ["/terminal.mjs", ["terminal.mjs", "text/javascript"]],
    ["/shell.mjs", ["shell.mjs", "text/javascript"]],
    ["/actions.mjs", ["actions.mjs", "text/javascript"]],
    ["/context-menu.mjs", ["context-menu.mjs", "text/javascript"]],
    ["/worker.mjs", ["worker.mjs", "text/javascript"]],
    ["/hem-worker.mjs", ["hem-worker.mjs", "text/javascript"]],
    ["/edit-spool.mjs", ["edit-spool.mjs", "text/javascript"]],
    ["/hiewbie_web.wasm", ["hiewbie_web.wasm", "application/wasm"]],
    ["/hiewbie_hem_browser.wasm", ["hiewbie_hem_browser.wasm", "application/wasm"]],
    ["/build-info.json", ["build-info.json", "application/json"]],
    ["/assets/favicon.svg", ["assets/favicon.svg", "image/svg+xml"]],
    ["/assets/instrument-sans-var-latin.woff2", ["assets/instrument-sans-var-latin.woff2", "font/woff2"]],
    ["/assets/ibm-plex-mono-400-latin.woff2", ["assets/ibm-plex-mono-400-latin.woff2", "font/woff2"]],
    ["/assets/ibm-plex-mono-400-symbols.woff2", ["assets/ibm-plex-mono-400-symbols.woff2", "font/woff2"]],
]);
const server = createServer(async (request, response) => {
    requests.push([request.method, request.url]);
    const asset = assets.get(request.url);
    if (!asset || request.method !== "GET") {
        response.writeHead(404).end();
        return;
    }
    if (failNextRuntimeLoad && request.url === "/hiewbie_hem_browser.wasm") {
        failNextRuntimeLoad = false;
        response.writeHead(503, { "Cache-Control": "no-store" }).end();
        return;
    }
    if (stallNextRuntimeLoad && request.url === "/hiewbie_hem_browser.wasm") {
        stallNextRuntimeLoad = false;
        stalledResponse = response;
        return;
    }
    try {
        const [path, mime] = asset;
        const { headers } = await online.fetch(new Request(`https://online.hiewbie.com${request.url}`),
            { ASSETS: { fetch: async () => new Response() } });
        let body = await readFile(join(site, path));
        if (metricsPath && path === "hem-worker.mjs") {
            body = instrumentHemWorker(body.toString("utf8"));
        }
        response.writeHead(200, {
            "Content-Type": mime,
            "Content-Security-Policy": headers.get("Content-Security-Policy"),
            "Cross-Origin-Opener-Policy": request.url === "/without-isolation"
                ? "unsafe-none" : headers.get("Cross-Origin-Opener-Policy"),
            "Cross-Origin-Embedder-Policy": headers.get("Cross-Origin-Embedder-Policy"),
            "Cross-Origin-Resource-Policy": headers.get("Cross-Origin-Resource-Policy"),
        }).end(body);
    } catch (error) {
        response.writeHead(500).end(String(error));
    }
});

let browser;
let socket;
let closeBrowser;
let stderr = "";
try {
    await mkdir(site);
    await mkdir(downloads);
    execFileSync("unzip", ["-q", resolve(archive), "-d", site], { timeout: 15_000 });
    const hemModule = await WebAssembly.compile(await readFile(join(site, "hiewbie_hem_browser.wasm")));
    assert.deepEqual(WebAssembly.Module.imports(hemModule)
        .map(({ module, name, kind }) => `${module}.${name}:${kind}`).sort(), [
        "hiewbie.hem_exchange:function",
        "hiewbie.hem_notify:function",
    ], "The raw HEM worker can satisfy every Wasm import without generated JavaScript glue");

    const peOriginal = await readFile(resolve(peInput));
    const xorOriginal = await readFile(resolve(xorInput));
    const peFixture = join(directory, "portable-pe.exe");
    const xorFixture = join(directory, "portable-xor.bin");
    const overLimitFixture = join(directory, "over-limit.bin");
    await writeFile(peFixture, peOriginal);
    await writeFile(xorFixture, xorOriginal);
    await writeFile(overLimitFixture, Buffer.alloc(4 * 1024 * 1024 + 1, 0x41));

    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    const base = `http://127.0.0.1:${server.address().port}`;
    browser = spawn(chrome, [
        "--headless", ...(sandboxOption ? [sandboxOption] : []),
        "--no-first-run", "--no-default-browser-check", "--disable-background-networking",
        "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--window-size=1280,900", "about:blank",
    ], { stdio: ["ignore", "ignore", "pipe"] });
    browser.on("error", (error) => { stderr = error.message; });
    browser.stderr.setEncoding("utf8").on("data", (message) => {
        stderr = (stderr + message).slice(-4000);
    });
    const debugPort = await poll("Chromium's debugging endpoint", async () => {
        if (browser.exitCode !== null) throw new Error(`Chromium exited with ${browser.exitCode}`);
        try {
            return Number((await readFile(join(profile, "DevToolsActivePort"), "utf8")).split("\n")[0]);
        } catch {
            return 0;
        }
    });
    const tabs = await (await fetch(`http://127.0.0.1:${debugPort}/json/list`)).json();
    const tab = tabs.find((entry) => entry.type === "page");
    assert(tab, "Chromium opened a page target");
    const endpoint = new URL(tab.webSocketDebuggerUrl);
    assert.equal(endpoint.origin, `ws://127.0.0.1:${debugPort}`);
    socket = new WebSocket(endpoint);
    await once(socket, "open", { signal: AbortSignal.timeout(15_000) });
    let nextId = 1;
    let pending;
    const browserActions = [];
    const browserErrors = [];
    socket.addEventListener("message", ({ data }) => {
        const message = JSON.parse(data);
        if (message.method === "Network.requestWillBeSent") browserActions.push(message.params.request);
        if (message.method === "Runtime.exceptionThrown") {
            browserErrors.push(message.params.exceptionDetails.exception?.description ?? message.params.exceptionDetails.text);
        }
        if (!pending || message.id !== pending.id) return;
        const command = pending;
        pending = undefined;
        clearTimeout(command.timer);
        if (message.error) command.reject(new Error(`${command.method}: ${message.error.message}`));
        else command.fulfill(message.result);
    });
    function cdp(method, params = {}) {
        assert.equal(pending, undefined, "The smoke test sends one DevTools command at a time");
        const id = nextId++;
        return new Promise((fulfill, reject) => {
            const timer = setTimeout(() => {
                pending = undefined;
                reject(new Error(`Chromium did not respond to ${method}`));
            }, 20_000);
            pending = { id, method, timer, fulfill, reject };
            try {
                socket.send(JSON.stringify({ id, method, params }));
            } catch (error) {
                clearTimeout(timer);
                pending = undefined;
                reject(error);
            }
        });
    }
    closeBrowser = () => cdp("Browser.close");
    async function evaluate(expression) {
        const result = await cdp("Runtime.evaluate", {
            expression, awaitPromise: true, returnByValue: true, userGesture: true,
        });
        if (result.exceptionDetails) {
            throw new Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
        }
        return result.result.value;
    }
    const text = (selector) => evaluate(`document.querySelector(${JSON.stringify(selector)}).textContent`);
    const click = (selector) => evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
    const clickFormButton = (label) => evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === ${JSON.stringify(label)}).click()`);
    const clickLabel = (label) => click(`#keys [aria-label="${label}"]`);
    const key = (value) => evaluate(`(() => {
        const options = { key: ${JSON.stringify(value)}, bubbles: true, cancelable: true };
        document.activeElement.dispatchEvent(new KeyboardEvent("keydown", options));
        document.activeElement.dispatchEvent(new KeyboardEvent("keyup", options));
    })()`);
    const cdpKey = async (value, code, modifiers) => {
        const windowsVirtualKeyCode = code.charCodeAt(3);
        const event = { key: value, code, modifiers, windowsVirtualKeyCode };
        await cdp("Input.dispatchKeyEvent", { ...event, type: "rawKeyDown" });
        await cdp("Input.dispatchKeyEvent", { ...event, type: "keyUp" });
        if (modifiers & 2) {
            await cdp("Input.dispatchKeyEvent", {
                type: "keyUp", key: "Control", code: "ControlLeft",
                modifiers: 0, windowsVirtualKeyCode: 17,
            });
        }
    };
    async function setFileInput(selector, paths) {
        const { root } = await cdp("DOM.getDocument");
        const { nodeId } = await cdp("DOM.querySelector", { nodeId: root.nodeId, selector });
        assert(nodeId, `File input ${selector} exists`);
        await cdp("DOM.setFileInputFiles", { nodeId, files: paths });
    }
    async function selectFile(path) {
        await setFileInput("#file", []);
        await setFileInput("#file", [path]);
        const name = basename(path);
        const activeName = 'document.querySelector("#filename").textContent.replace(/ \\[\\d+\\]$/, "")';
        const transition = await poll(`the ${name} open decision`, () => evaluate(`
            !document.querySelector("#popup").hidden &&
            [...document.querySelectorAll("#dialog-form button")]
                .some((button) => button.textContent === "Keep edits")
                ? "keep" : ${activeName} === ${JSON.stringify(name)}
                    ? "ready" : null
        `));
        if (transition === "keep") await clickFormButton("Keep edits");
        await poll(`the ready ${name} editor session`, () => evaluate(`
            ${activeName} === ${JSON.stringify(name)} &&
            document.querySelector("#position").textContent.length > 0 &&
            !document.querySelector("#status").textContent.includes("Opening the local file")
        `)).catch(async (error) => {
            const state = await evaluate(`({
                filename: document.querySelector("#filename").textContent,
                position: document.querySelector("#position").textContent,
                status: document.querySelector("#status").textContent,
                dialog: document.querySelector("#popup").hidden
                    ? null : document.querySelector("#dialog-title").textContent,
            })`);
            throw new Error(`${error.message}: ${JSON.stringify(state)}`);
        });
    }
    async function mode(name) {
        await poll("F4 Mode key", () => evaluate(`Boolean(document.querySelector('#keys [aria-label="F4 Mode"]'))`));
        await clickLabel("F4 Mode");
        await poll("mode selector", () => evaluate(`
            !document.querySelector("#popup").hidden &&
            [...document.querySelectorAll("#dialog-form button")]
                .some((button) => button.textContent === ${JSON.stringify(name)})
        `));
        await clickFormButton(name);
        await poll(`${name} mode`, async () => (await text("#position")).includes(` ${name} `));
    }
    async function goTo(offset) {
        await clickLabel("F5 Goto");
        await poll("Goto prompt", async () => (await text("#dialog-title")) === "Goto");
        await evaluate(`(() => {
            const input = document.querySelector("#dialog-form input");
            input.value = ${JSON.stringify(offset)};
            input.form.requestSubmit();
        })()`);
        const shown = offset.toUpperCase().padStart(16, "0");
        await poll(`offset ${offset}`, () => evaluate(`
            document.querySelector("#popup").hidden &&
            document.querySelector("#position").textContent.includes(${JSON.stringify(shown)})
        `));
    }
    async function openExtensions() {
        await poll("the available HEM key", () => evaluate(`
            document.querySelector("#popup").hidden &&
            document.querySelector('#keys [aria-label="F11 Hem"]:not(:disabled)')
        `));
        await key("F11");
        await poll("the Extensions panel", () => evaluate(`
            !document.querySelector("#popup").hidden &&
            document.querySelector("#dialog-title").textContent === "Extensions"
        `));
    }
    async function loadHem(path) {
        await openExtensions();
        assert.equal(await evaluate(`document.querySelector('#dialog-form input[accept=".hem"]').disabled`), false);
        await setFileInput('#dialog-form input[accept=".hem"]', [resolve(path)]);
    }
    async function savePatchedCopy(name, length) {
        await click("#shell-download");
        await poll("the patched-copy link", () => evaluate(`(() => {
            const link = document.querySelector("#download");
            return !link.hidden && link.download === ${JSON.stringify(`${name}.patched`)};
        })()`));
        await click("#download");
        const path = join(downloads, `${name}.patched`);
        const bytes = await poll(`downloaded ${name}.patched`, async () => {
            const value = await readFile(path).catch(() => null);
            return value?.length >= length ? value : null;
        });
        await rm(path);
        return bytes;
    }
    async function waitForProposal(moduleName) {
        await poll(`${moduleName} review`, () => evaluate(`
            !document.querySelector("#popup").hidden &&
            [...document.querySelectorAll("#dialog-form button")]
                .some((button) => button.textContent === "Apply")
        `)).catch(async (error) => {
            const state = await evaluate(`({
                popup: document.querySelector("#popup").hidden ? null : {
                    title: document.querySelector("#dialog-title").textContent,
                    body: document.querySelector("#dialog-form").textContent,
                },
                status: document.querySelector("#status").textContent,
                position: document.querySelector("#position").textContent,
                editState: document.querySelector("#edit-state").textContent,
                browserErrors: ${JSON.stringify(browserErrors)},
                statusHistory: globalThis.__hemStatusHistory,
            })`);
            throw new Error(`${error.message}: ${JSON.stringify(state)}`);
        });
    }

    async function applyProposal(moduleName) {
        await waitForProposal(moduleName);
        const qualification = {
            PeEntryPointHere: "Qualified browser replay for PeEntryPointHere 1.05",
            XorBlock: "Qualified browser replay for XorBlock 1.00",
            "best-effort PeEntryPointHere": "This module is running as best effort",
        }[moduleName];
        if (qualification) assert((await text("#dialog-form")).includes(qualification));
        await clickFormButton("Apply");
        await poll(`the applied ${moduleName} transaction`, () => evaluate(`
            document.querySelector("#popup").hidden &&
            document.querySelector("#edit-state").textContent === "PENDING EDITS"
        `));
    }

    async function promptPeEntry(modulePath, offset) {
        await goTo(offset);
        const startedAt = performance.now();
        await loadHem(modulePath);
        await poll("PeEntryPointHere confirmation", () => evaluate(`
            !document.querySelector("#popup").hidden &&
            [...document.querySelectorAll("#dialog-form button")]
                .some((button) => button.textContent === "Y")
        `)).catch(async (error) => {
            const state = await evaluate(`({
                popup: document.querySelector("#popup").hidden ? null : {
                    title: document.querySelector("#dialog-title").textContent,
                    body: document.querySelector("#dialog-form").textContent,
                },
                status: document.querySelector("#status").textContent,
                position: document.querySelector("#position").textContent,
                requests: ${JSON.stringify(requests)},
                browserErrors: ${JSON.stringify(browserErrors)},
                statusHistory: globalThis.__hemStatusHistory,
            })`);
            throw new Error(`${error.message}: ${JSON.stringify(state)}`);
        });
        return performance.now() - startedAt;
    }

    async function runPeEntry(modulePath, offset, label = "PeEntryPointHere") {
        await promptPeEntry(modulePath, offset);
        await clickFormButton("Y");
        await applyProposal(label);
    }

    async function checkCleanHistory(name, expected) {
        assert.deepEqual(await savePatchedCopy(name, expected.length), expected);
        await cdpKey("z", "KeyZ", 2);
        await poll(`Undo the ${name} transaction`, async () => (await text("#edit-state")) !== "PENDING EDITS");
        assert.equal(await text("#edit-state"), "EDITING", "Undo must clear the only staged edit before F9");
        assert.equal(await evaluate('document.querySelector("#shell-download").disabled'), true);
        assert(!(await text("#position")).includes("*"));
        await cdpKey("y", "KeyY", 2);
        await poll(`Redo the ${name} transaction`, async () => (await text("#edit-state")) === "PENDING EDITS");
        assert.deepEqual(await savePatchedCopy(name, expected.length), expected);
    }

    // Keep the same document and editor worker throughout each failure and recovery.
    async function replayWasmPlugin(name, isolated) {
        const fixture = join(directory, name);
        const original = Buffer.from("00cccccccc00cccccc00", "hex");
        await writeFile(fixture, original);
        await selectFile(fixture);
        await mode("Hex");
        await key("*");
        await goTo("9");
        await key("*");
        await poll("the Wasm plugin block", async () => (await text("#status")).includes("Block marked"));
        const originalRow = await text("#viewport .row");
        if (isolated) {
            await evaluate("globalThis.__hemStatusHistory.length = 0");
            failNextRuntimeLoad = true;
            await loadHem(xorBlock);
            await poll("the failed runtime load", () => evaluate(`
                globalThis.__hemStatusHistory.some((status) => status.includes("Portable HEM run stopped")) &&
                globalThis.__hemStatusHistory.some((status) => status.includes("HEM runtime (503)"))
            `));
            assert.equal(failNextRuntimeLoad, false);
            assert.match(await text("#status"), /Could not load the portable HEM runtime \(503\)/);
        }
        await openExtensions();
        if (!isolated) {
            assert.match(await text("#dialog-form"), /cross-origin isolation/);
            assert.equal(await evaluate(`[...document.querySelectorAll("#dialog-form button")]
                .find((button) => button.textContent === "Load original HEM (.hem)").disabled`), true);
            assert.equal(await evaluate(`document.querySelector('#dialog-form input[accept=".hem"]').disabled`), true);
        }
        const plugin = fileURLToPath(new URL("../examples/plugins/int3-to-nop/int3-to-nop.hxe", import.meta.url));
        await setFileInput('#dialog-form input[accept=".hxe"]', [plugin]);
        await poll("Wasm registration", async () => (await text("#status")).includes("Extension registered"));
        await openExtensions();
        await clickFormButton("Int3 padding to NOP");
        await poll("Wasm edit review", async () => (await text("#dialog-form")).includes("proposes changes"));
        assert.match(await text("#dialog-form"), /00000001: CC CC CC CC → 90 90 90 90/);
        await applyProposal("Int3 padding to NOP");
        const patched = Buffer.from(original);
        patched.fill(0x90, 1, 5);
        assert.deepEqual(await savePatchedCopy(name, original.length), patched);
        await cdpKey("z", "KeyZ", 2);
        // The editor disables Download copy on a clean transaction. All ten
        // bytes of this generated input fit on a single row.
        await poll("the restored Wasm input", async () => (await text("#viewport .row")) === originalRow);
        assert.equal(await text("#edit-state"), "EDITING");
        assert.equal(await evaluate('document.querySelector("#shell-download").disabled'), true);
        await cdpKey("y", "KeyY", 2);
        await poll("the redone Wasm edit", async () => (await text("#edit-state")) === "PENDING EDITS");
        assert.deepEqual(await savePatchedCopy(name, original.length), patched);
        await key("Escape");
        await poll("discarded Wasm edit", async () => !(await text("#position")).includes("EDITMODE"));
        assert.deepEqual(await readFile(fixture), original);
    }

    await cdp("Page.enable");
    await cdp("Network.enable");
    await cdp("Browser.setDownloadBehavior", { behavior: "allow", downloadPath: downloads });
    await cdp("Page.navigate", { url: `${base}/without-isolation` });
    await poll("the non-isolated editor", () => evaluate(`
        globalThis.crossOriginIsolated === false &&
        document.querySelector("#status")?.textContent.includes("Choose a local binary")
    `));
    await replayWasmPlugin("no-isolation.bin", false);
    assert(!requests.some(([, path]) => ["/hem-worker.mjs", "/hiewbie_hem_browser.wasm"].includes(path)));
    await cdp("Page.navigate", { url: base });
    await poll("the isolated legacy editor", () => evaluate(`
        globalThis.crossOriginIsolated === true &&
        document.querySelector("#status")?.textContent.includes("Choose a local binary")
    `));
    await evaluate(`(() => {
        globalThis.__hemStatusHistory = [];
        const status = document.querySelector("#status");
        new MutationObserver(() => globalThis.__hemStatusHistory.push(status.textContent))
            .observe(status, { childList: true, characterData: true, subtree: true });
    })()`);

    // A grant failure after the browser creates a run must close that run.
    // The next module selection should start a fresh guest and reach review.
    await selectFile(overLimitFixture);
    await loadHem(peEntry);
    await poll("the over-limit HEM run to stop", () => evaluate(`
        globalThis.__hemStatusHistory.some((status) => status.includes("Portable HEM run stopped")) &&
        document.querySelector("#status").textContent.includes("cannot be copied")
    `)).catch(async (error) => {
        const state = await evaluate(`({
            status: document.querySelector("#status").textContent,
            popup: document.querySelector("#popup").hidden ? null : document.querySelector("#dialog-form").textContent,
            statusHistory: globalThis.__hemStatusHistory,
            browserErrors: ${JSON.stringify(browserErrors)},
        })`);
        throw new Error(`${error.message}: ${JSON.stringify(state)}`);
    });

    await replayWasmPlugin("worker-failed.bin", true);
    console.log("PASS: Chromium reviewed exact Wasm edits without cross-origin isolation and after an original HEM worker failed on the same document.");

    await selectFile(peFixture);
    await mode("Decode");
    await key("F1");
    await poll("HEM backend and size limits in Help", async () =>
        (await text("#dialog-form")).includes("the restricted x86 worker accepts HEM modules up to 16 MiB and document snapshots up to 4 MiB"));
    await key("Escape");
    await poll("closed editor Help", () => evaluate('document.querySelector("#popup").hidden'));
    if (metricsPath) {
        await evaluate(`(() => {
            globalThis.hemMetrics = [];
            globalThis.hemMetricChannel = new BroadcastChannel(${JSON.stringify(metricsChannel)});
            globalThis.hemMetricChannel.onmessage = (event) => hemMetrics.push(event.data);
        })()`);
        const promptMs = [];
        const cancelMs = [];
        const rssBytes = [];
        const repetitions = 21;
        for (let index = 0; index < repetitions; index++) {
            promptMs.push(await promptPeEntry(peEntry, "500"));
            rssBytes.push(browserRssBytes(browser.pid));
            const startedAt = performance.now();
            await clickFormButton("Esc");
            await poll("the canceled HEM prompt", async () =>
                (await text("#status")).includes("the document is unchanged"));
            await clickFormButton("Close");
            await poll("the canceled worker's metrics", () =>
                evaluate(`hemMetrics.filter((sample) => sample.phase === "unload").length === ${index + 1}`));
            cancelMs.push(performance.now() - startedAt);
        }
        const samples = await evaluate("hemMetrics");
        const ready = samples.filter(({ phase }) => phase === "ready");
        const finished = samples.filter(({ phase }) => phase === "unload");
        assert.equal(ready.length, repetitions);
        assert.equal(finished.length, repetitions);
        assert(finished.every(({ exchangeCalls, copiedBytes }) => exchangeCalls > 0 && copiedBytes > 0));
        assert.deepEqual(await readFile(peFixture), peOriginal);
        const report = {
            schema: 1,
            package: artifactIdentity(await readFile(archive)),
            wasm: artifactIdentity(await readFile(join(site, "hiewbie_hem_browser.wasm"))),
            build: JSON.parse(await readFile(join(site, "build-info.json"), "utf8")),
            browser: execFileSync(chrome, ["--version"], { encoding: "utf8" }).trim(),
            scenario: "PeEntryPointHere at file offset 0x500, Esc at the prompt, then Close",
            method: {
                instrumentation: "The test server instruments the packaged worker script. Wasm bytes are unmodified.",
                latency: "Cold starts the first successful worker. Warm measures F11 through visible prompt on the same page, with a new worker for each run. Cancel measures Esc through unloading.",
                memory: "Wasm linear bytes at readiness and unload. Linux RSS sums the browser process tree at the prompt.",
                copied_bytes: "Payload bytes copied in the HEM worker: the input module, name and document grant, request copies, replies and outgoing frames.",
            },
            timing: {
                cold_worker_ready_ms: Number(ready[0].milliseconds.toFixed(3)),
                warm_worker_ready: timings(ready.slice(1).map(({ milliseconds }) => milliseconds)),
                warm_visible_prompt: timings(promptMs.slice(1)),
                cancellation: timings(cancelMs),
            },
            peak_linear_memory_bytes: Math.max(...samples.map(({ linearBytes }) => linearBytes)),
            peak_process_tree_rss_bytes: Math.max(...rssBytes),
            exchange_calls: finished.map(({ exchangeCalls }) => exchangeCalls),
            notification_calls: finished.map(({ notificationCalls }) => notificationCalls),
            copied_bytes: finished.map(({ copiedBytes }) => copiedBytes),
        };
        await writeFile(metricsPath, JSON.stringify(report, null, 2) + "\n");
        await evaluate("hemMetricChannel.close()");
        console.log("PASS: Chromium recorded timing, memory and gateway metrics for the packaged HEM runtime.");
    }

    if (!metricsPath) {
        stallNextRuntimeLoad = true;
        await loadHem(peEntry);
        await poll("the suspended HEM asset response", () => stalledResponse);
        await poll("the active HEM deadline", async () =>
            (await text("#status")).includes("The portable HEM worker timed out."), 150_000);
        stalledResponse.destroy();
        stalledResponse = undefined;
        assert.equal(await evaluate('document.querySelector("#shell-download").disabled'), true);
    }

    await promptPeEntry(peEntry, "500");
    await clickFormButton("N");
    await poll("the declined HEM prompt", async () => (await text("#status")).includes("the document is unchanged"));
    await clickFormButton("Close");
    await poll("the unloaded declined module", () => evaluate('document.querySelector("#popup").hidden'));
    assert.equal(await evaluate('document.querySelector("#shell-download").disabled'), true);

    await promptPeEntry(peEntry, "500");
    await clickFormButton("Y");
    await waitForProposal("discarded PeEntryPointHere");
    await clickFormButton("Discard");
    await poll("the discarded HEM review", async () => (await text("#status")).includes("Changes discarded"));
    assert.equal(await evaluate('document.querySelector("#shell-download").disabled'), true);

    await promptPeEntry(peEntry, "500");
    await selectFile(xorFixture);
    await poll("the retired HEM dialog", () => evaluate('document.querySelector("#popup").hidden'));
    assert.equal(await evaluate('document.querySelector("#shell-download").disabled'), true);

    if (questionsModule) {
        const fixture = artifactIdentity(await readFile(questionsModule));
        console.log(`Generated HEM question fixture SHA-256 ${fixture.sha256}`);
        await mode("Hex");
        await loadHem(questionsModule);
        await poll("the line from the nested gateway call", async () =>
            (await text("#dialog-form")).includes("Two HEM questions"));
        await clickFormButton("Two HEM questions");
        await poll("the first HEM question", async () => (await text("#dialog-title")) === "Question one");
        await clickFormButton("Enter");
        await poll("the second HEM question", async () => (await text("#dialog-title")) === "Question two");
        await clickFormButton("Esc");
        await poll("the completed two-question run", async () => (await text("#status")).includes("the document is unchanged"));
        await clickFormButton("Close");
        assert.equal(await evaluate('document.querySelector("#shell-download").disabled'), true);
        assert.deepEqual(await readFile(xorFixture), xorOriginal);
        console.log("PASS: Chromium answered two HEM questions in one invocation after a nested gateway call supplied the menu line.");
    }

    await selectFile(peFixture);
    await mode("Decode");
    await runPeEntry(peEntry, "500");

    const expectedPe = Buffer.from(peOriginal);
    const peHeader = expectedPe.readUInt32LE(0x3c);
    const optional = peHeader + 24;
    const sections = optional + expectedPe.readUInt16LE(peHeader + 20);
    let entryRva;
    for (let index = 0; index < expectedPe.readUInt16LE(peHeader + 6); index++) {
        const section = sections + index * 40;
        const rawSize = expectedPe.readUInt32LE(section + 16);
        const raw = expectedPe.readUInt32LE(section + 20);
        if (raw <= 0x500 && 0x500 < raw + rawSize) {
            entryRva = expectedPe.readUInt32LE(section + 12) + 0x500 - raw;
            break;
        }
    }
    assert.notEqual(entryRva, undefined, "the PeEntryPointHere cursor is outside every section");
    expectedPe.writeUInt32LE(entryRva, optional + 16);
    await checkCleanHistory("portable-pe.exe", expectedPe);
    await key("F9");
    await poll("the saved browser session", async () => (await text("#edit-state")) === "MODIFIED");
    assert.deepEqual(await savePatchedCopy("portable-pe.exe", expectedPe.length), expectedPe);

    // Undo must retain a real session save even after a second HEM invocation.
    await runPeEntry(peEntry, "510");
    const secondPe = Buffer.from(expectedPe);
    secondPe.writeUInt32LE(entryRva + 0x10, optional + 16);
    assert.deepEqual(await savePatchedCopy("portable-pe.exe", secondPe.length), secondPe);
    await cdpKey("z", "KeyZ", 2);
    await poll("Undo to the saved PE", async () => (await text("#edit-state")) === "MODIFIED");
    assert.deepEqual(await savePatchedCopy("portable-pe.exe", expectedPe.length), expectedPe);

    await selectFile(xorFixture);
    await mode("Hex");
    await goTo("10");
    await key("*");
    await goTo("1F");
    await key("*");
    await poll("the marked XorBlock range", async () => (await text("#status")).includes("Block marked"));
    const xorRow = () => evaluate(`[...document.querySelectorAll("#viewport .row")]
        .find((row) => row.textContent.includes("00000010:"))?.textContent`);
    const markedRow = await xorRow();
    assert.match(markedRow, /10 11 12 13-14 15 16 17-18 19 1A 1B-1C 1D 1E 1F/);
    await loadHem(xorBlock);
    await poll("XorBlock input", () => evaluate('Boolean(document.querySelector("#dialog-form input[type=text]"))'));
    await clickFormButton("F2 Hex");
    await evaluate(`(() => {
        const input = document.querySelector("#dialog-form input[type=text]");
        input.value = "FF";
        input.dispatchEvent(new Event("input", { bubbles: true }));
    })()`);
    await clickFormButton("Enter");
    await applyProposal("XorBlock");
    const expectedXor = Buffer.from(xorOriginal);
    for (let offset = 0x10; offset < 0x20; offset++) expectedXor[offset] ^= 0xff;
    await checkCleanHistory("portable-xor.bin", expectedXor);
    assert.match(await xorRow(), /EF EE ED EC-EB EA E9 E8-E7 E6 E5 E4-E3 E2 E1 E0/);
    await key("Escape");
    await poll("the discarded XOR edit", async () => (await text("#edit-state")) === "VIEWING");
    assert.equal(await evaluate('document.querySelector("#shell-download").disabled'), true);
    assert.equal(await xorRow(), markedRow);

    // A changed DOS-stub byte changes the module identity without changing
    // the PE image's behavior. Qualification evidence must not be an
    // execution allowlist for a validated module.
    const bestEffortBytes = Buffer.from(await readFile(resolve(peEntry)));
    assert.equal(bestEffortBytes.toString("ascii", 0, 2), "MZ");
    assert(bestEffortBytes.readUInt32LE(0x3c) > 0x40);
    bestEffortBytes[0x40] ^= 1;
    const bestEffortModule = join(directory, "best-effort.hem");
    const bestEffortFixture = join(directory, "best-effort-pe.exe");
    await writeFile(bestEffortModule, bestEffortBytes);
    await writeFile(bestEffortFixture, peOriginal);
    await selectFile(bestEffortFixture);
    await mode("Decode");
    await runPeEntry(bestEffortModule, "500", "best-effort PeEntryPointHere");
    assert.deepEqual(await savePatchedCopy("best-effort-pe.exe", peOriginal.length), expectedPe);

    assert.deepEqual(await readFile(peFixture), peOriginal);
    assert.deepEqual(await readFile(xorFixture), xorOriginal);
    assert.deepEqual(await readFile(bestEffortFixture), peOriginal);
    assert(requests.some(([, url]) => url === "/hem-worker.mjs"));
    assert(requests.some(([, url]) => url === "/hiewbie_hem_browser.wasm"));
    assert(browserActions.every(({ method, url }) =>
        method === "GET" && (url.startsWith(`${base}/`) || url.startsWith(`blob:${base}/`))));
    assert(requests.every(([method, url]) => method === "GET" && (assets.has(url) || url === "/favicon.ico")));
    if (!metricsPath) {
        console.log("PASS: Chromium retired a timed-out HEM worker and preserved the document after a declined prompt, a discarded proposal, and a file switch with a pending question.");
    }
    console.log("PASS: Chromium ran hash-qualified PeEntryPointHere and XorBlock plus one best-effort module in the dedicated portable worker, recovered from an oversized grant, applied exact reference bytes through review, and preserved Undo/Redo transactions and all source files.");
} catch (error) {
    process.stderr.write(stderr);
    throw error;
} finally {
    stalledResponse?.destroy();
    if (browser && browser.exitCode === null && browser.signalCode === null && closeBrowser) {
        await Promise.race([closeBrowser().catch(() => undefined), delay(1000)]);
    }
    socket?.close();
    if (browser && browser.exitCode === null && browser.signalCode === null) {
        browser.kill();
        await Promise.race([once(browser, "exit"), delay(3000)]);
        if (browser.exitCode === null && browser.signalCode === null) {
            browser.kill("SIGKILL");
            await Promise.race([once(browser, "exit"), delay(3000)]);
        }
    }
    browser?.stderr?.destroy();
    server.close();
    await rm(directory, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
