import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const [artifactDir, host, chrome = "google-chrome"] = process.argv.slice(2);
if (!artifactDir || !host) throw new Error("Usage: node browser/run.mjs FIXTURES WASMI_HOST [CHROME]");

const source = fileURLToPath(new URL(".", import.meta.url));
const files = new Map([
    ["/", [join(source, "index.html"), "text/html"]],
    ...["test", "worker", "cancel"].map((name) => [
        "/" + name + ".mjs", [join(source, name + ".mjs"), "text/javascript"],
    ]),
    ...[
        "c", "rust", "wrong-version", "capability", "start", "memory", "grow",
        "bad-pointer", "bad-length", "trap", "spin", "missing-entry", "component",
        "adapted/component.core",
    ].map((name) => [
        "/" + name + ".wasm", [join(artifactDir, name + ".wasm"), "application/wasm"],
    ]),
    ["/hiewbie_wasm_plugin_probe.wasm", [resolve(host), "application/wasm"]],
    ["/adapted/component.js", [join(artifactDir, "adapted", "component.js"), "text/javascript"]],
]);

const report = Promise.withResolvers();
const server = createServer(async (request, response) => {
    try {
        if (request.url === "/result" && request.method === "POST") {
            let body = "";
            for await (const chunk of request) {
                body += chunk;
                if (body.length > 16384) throw new Error("oversized browser report");
            }
            report.resolve(JSON.parse(body));
            response.writeHead(204).end();
            return;
        }
        const file = request.method === "GET" && files.get(request.url);
        if (!file) {
            response.writeHead(404).end();
            return;
        }
        response.writeHead(200, {
            "Content-Type": file[1],
            "Content-Security-Policy": "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src 'self'",
        }).end(await readFile(file[0]));
    } catch (error) {
        report.reject(error);
        response.end();
    }
});

const profile = await mkdtemp(join(tmpdir(), "hiewbie-wasm-plugin-browser-"));
let browser;
const timeout = setTimeout(() => report.reject(new Error("browser probe exceeded 45 seconds")), 45_000);
try {
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    browser = spawn(chrome, [
        "--headless", "--no-first-run", "--no-default-browser-check", "--disable-crash-reporter",
        "--disable-background-networking", "--user-data-dir=" + profile,
        "http://127.0.0.1:" + server.address().port,
    ], { stdio: ["ignore", "ignore", "ignore"] });
    browser.on("error", report.reject);
    browser.on("exit", (code) => report.reject(new Error("unexpected Chromium exit " + code)));
    const result = await report.promise;
    assert(result.ok, result.error);
    console.log(JSON.stringify(result));
} finally {
    clearTimeout(timeout);
    if (browser?.pid && browser.exitCode === null && browser.signalCode === null) {
        const exited = once(browser, "exit");
        browser.kill();
        await exited;
    }
    server.close();
    server.closeAllConnections();
    await rm(profile, { recursive: true, force: true, maxRetries: 6, retryDelay: 100 });
}
