// Check the actual compiled module and the hosting contract without replacing
// the repository's full Chromium editor workflow.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile, readdir, stat } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import worker from "../online-worker.mjs";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const site = resolve(process.argv[2] || join(root, "dist/online"));
const metadata = JSON.parse(await readFile(join(site, "build-info.json"), "utf8"));
assert.equal(metadata.channel, "development");
assert.equal(metadata.production_branch, "main");
assert.match(metadata.commit, /^[a-f0-9]{40}$/);
assert.equal(metadata.source_url, `https://github.com/stokaro/hiewbie/commit/${metadata.commit}`);
assert.ok(metadata.branch);

const paths = [];
async function visit(directory) {
    for (const entry of await readdir(directory, { withFileTypes: true })) {
        const path = join(directory, entry.name);
        if (entry.isDirectory()) await visit(path);
        else {
            assert.ok(entry.isFile(), `Not a regular asset: ${path}`);
            assert.ok((await stat(path)).size <= 25 * 1024 * 1024, `Cloudflare asset limit exceeded: ${path}`);
            paths.push(path);
        }
    }
}
await visit(site);
assert.ok(paths.length <= 20_000);
for (const name of ["index.html", "terminal.css", "terminal.mjs", "shell.mjs", "actions.mjs", "context-menu.mjs", "worker.mjs", "hem-worker.mjs", "edit-spool.mjs", "hiewbie_hem_browser.wasm", "LICENSE", "THIRD_PARTY_NOTICES.md", "notices/dependencies.txt"]) {
    assert.ok((await stat(join(site, name))).isFile(), `Missing packaged asset: ${name}`);
}
const html = await readFile(join(site, "index.html"), "utf8");
for (const match of html.matchAll(/\b(?:src|href)=["']([^"']+)["']/g)) {
    const url = new URL(match[1], "https://online.hiewbie.com/");
    if (url.origin !== "https://online.hiewbie.com" || match[1].startsWith("#")) continue;
    const path = url.pathname.endsWith("/") ? `${url.pathname}index.html` : url.pathname;
    assert.ok((await stat(join(site, decodeURIComponent(path)))).isFile(), `Missing HTML asset: ${match[1]}`);
}
const css = await readFile(join(site, "terminal.css"), "utf8");
for (const match of css.matchAll(/url\(\s*["']?([^\s"')]+)["']?\s*\)/g)) {
    const url = new URL(match[1], "https://online.hiewbie.com/terminal.css");
    if (url.protocol === "data:") continue;
    assert.equal(url.origin, "https://online.hiewbie.com", "Styles must use local assets");
    assert.ok((await stat(join(site, decodeURIComponent(url.pathname)))).isFile(), `Missing CSS asset: ${match[1]}`);
}

const wasm = await readFile(join(site, "hiewbie_web.wasm"));
assert.equal(createHash("sha256").update(wasm).digest("hex"), metadata.wasm_sha256);
const module = await WebAssembly.compile(wasm);
const instance = await WebAssembly.instantiate(module, {
    hiewbie: {
        read_local_file: () => -1, read_edit_snapshot: () => -1, release_edit_snapshot: () => {},
        monotonic_ms: () => 0,
    },
});
assert.equal(instance.exports.hx_command_catalog(), 1, "The compiled editor must expose its command catalog");
const catalogBytes = new Uint8Array(instance.exports.memory.buffer, instance.exports.hx_output() >>> 0, instance.exports.hx_output_length());
const catalog = JSON.parse(new TextDecoder().decode(catalogBytes));
assert.ok(catalog && typeof catalog === "object" && Object.keys(catalog).length > 0);
const hemWasm = await readFile(join(site, "hiewbie_hem_browser.wasm"));
assert.equal(metadata.legacy_hem, true, "F11 must see the opt-in flag in the hosted build");
assert.equal(createHash("sha256").update(hemWasm).digest("hex"), metadata.hem_wasm_sha256);
assert.deepEqual([...hemWasm.subarray(0, 8)], [0, 97, 115, 109, 1, 0, 0, 0]);

const etag = '"packaged-module"';
let assetCalls = 0;
const env = { ASSETS: { async fetch(request) {
    assetCalls++;
    const url = new URL(request.url);
    const path = url.pathname === "/" ? "/index.html" : url.pathname;
    const body = await readFile(join(site, path)).catch(() => null);
    if (!body) return new Response("Asset not found\n", { status: 404 });
    const headers = { "Content-Type": "application/octet-stream", ETag: etag };
    if (request.headers.get("If-None-Match") === etag) return new Response(null, { status: 304, headers });
    const response = new Response(request.method === "HEAD" ? null : body, { headers });
    response.arrayBuffer = () => { throw new Error("The edge Worker must stream the asset"); };
    return response;
} } };
const serve = (path, options, host = "https://online.hiewbie.com") => worker.fetch(new Request(host + path, options), env);
function security(response) {
    assert.match(response.headers.get("Content-Security-Policy"), /script-src 'self' 'wasm-unsafe-eval'/);
    assert.match(response.headers.get("Content-Security-Policy"), /worker-src 'self'/);
    assert.equal(response.headers.get("X-Content-Type-Options"), "nosniff");
    assert.equal(response.headers.get("X-Frame-Options"), "DENY");
    assert.equal(response.headers.get("Cross-Origin-Opener-Policy"), "same-origin");
    assert.equal(response.headers.get("Cross-Origin-Embedder-Policy"), "require-corp");
    assert.equal(response.headers.get("Cross-Origin-Resource-Policy"), "same-origin");
    assert.equal(response.headers.get("Strict-Transport-Security"), "max-age=31536000");
}
const binary = await serve("/hiewbie_web.wasm");
assert.equal(binary.status, 200);
assert.equal(binary.headers.get("Content-Type"), "application/wasm");
assert.equal(binary.headers.get("Cache-Control"), "public, max-age=0, must-revalidate");
assert.equal(binary.headers.get("ETag"), etag);
assert.equal(binary.headers.get("X-Robots-Tag"), null);
security(binary);
assert.deepEqual(Buffer.from(await binary.arrayBuffer()), wasm);

for (const modulePath of ["/worker.mjs", "/hem-worker.mjs", "/edit-spool.mjs", "/shell.mjs", "/actions.mjs", "/context-menu.mjs"]) {
    const browserModule = await serve(modulePath);
    assert.equal(browserModule.status, 200);
    assert.equal(browserModule.headers.get("Content-Type"), "text/javascript; charset=utf-8");
    security(browserModule);
    await browserModule.body.cancel();
}
// Only the editor's worker can send the requests that a user allows.
for (const [path, connect] of [["/", "'self'"], ["/terminal.mjs", "'self'"],
    ["/worker.mjs", "'self' https: http://localhost:* http://127.0.0.1:*"]]) {
    const response = await serve(path);
    const policy = response.headers.get("Content-Security-Policy").split("; ");
    assert.deepEqual(policy.filter((rule) => rule.startsWith("connect-src ")), [`connect-src ${connect}`]);
    await response.body.cancel();
}
const head = await serve("/hiewbie_web.wasm", { method: "HEAD" });
assert.equal(head.status, 200);
assert.equal((await head.arrayBuffer()).byteLength, 0);
const cached = await serve("/hiewbie_web.wasm", { headers: { "If-None-Match": etag } });
assert.equal(cached.status, 304);
assert.equal((await cached.arrayBuffer()).byteLength, 0);
assert.equal(cached.headers.get("ETag"), etag);

const missing = await serve("/missing-module.wasm");
assert.equal(missing.status, 404);
assert.equal(missing.headers.get("Cache-Control"), "no-store");
assert.notEqual(missing.headers.get("Content-Type"), "application/wasm");
assert.equal(await missing.text(), "Asset not found\n");
const beforePost = assetCalls;
const post = await serve("/", { method: "POST", body: "local file must not be uploaded" });
assert.equal(post.status, 405);
assert.equal(post.headers.get("Allow"), "GET, HEAD");
assert.equal(assetCalls, beforePost);

const redirect = await serve("/worker.mjs?check=1", {}, "http://online.hiewbie.com");
assert.equal(redirect.status, 308);
assert.equal(redirect.headers.get("Location"), "https://online.hiewbie.com/worker.mjs?check=1");
const preview = await serve("/", {}, "https://branch-hiewbie-online.example.workers.dev");
assert.equal(preview.status, 200);
assert.equal(preview.headers.get("X-Robots-Tag"), "noindex");
security(preview);
await preview.body.cancel();

const config = JSON.parse(await readFile(join(root, "wrangler.jsonc"), "utf8"));
assert.equal(config.name, "hiewbie-online");
assert.equal(config.assets.not_found_handling, "none");
assert.equal(config.assets.run_worker_first, true);
assert.deepEqual(config.routes, [
    { pattern: "online.hiewbie.com", custom_domain: true },
    { pattern: "docs.hiewbie.com", custom_domain: true },
]);

// The documentation is a second site of the same Worker. These assets answer
// as Cloudflare does: a page has one address, which ends with a slash.
const documentationAssets = { ASSETS: { async fetch(request) {
    const url = new URL(request.url);
    const file = async (path) => readFile(join(site, decodeURIComponent(path))).catch(() => null);
    const type = (path) => path.endsWith(".html") ? "text/html" : "application/octet-stream";
    const page = url.pathname.endsWith("/") ? `${url.pathname}index.html`
        : url.pathname.endsWith("/404") ? `${url.pathname}.html` : url.pathname;
    const body = await file(page);
    if (body) return new Response(body, { headers: { "Content-Type": type(page) } });
    if (await file(`${url.pathname}/index.html`)) {
        return new Response(null, { status: 307, headers: { Location: `${url.pathname}/${url.search}` } });
    }
    return new Response(null, { status: 404 });
} } };
const read = (address, options) => worker.fetch(new Request(address, options), documentationAssets);
const start = await read("https://docs.hiewbie.com/edge/");
assert.equal(start.status, 200);
assert.match(start.headers.get("Content-Security-Policy"), /script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'/);
assert.match(start.headers.get("Content-Security-Policy"), /frame-ancestors 'none'/);
assert.equal(start.headers.get("Cache-Control"), "public, max-age=0, must-revalidate");
assert.equal(start.headers.get("Strict-Transport-Security"), "max-age=31536000");
const startPage = await start.text();
assert.match(startPage, /<title>Contents \| hiewbie docs</);
// Every numbered release is directly readable, even when the home and menu hide its link.
const { latest, versions } = JSON.parse(await readFile(join(site, "docs/versions.json"), "utf8"));
if (latest) assert.ok(versions.some(({ slug }) => slug === latest));
const home = await read("https://docs.hiewbie.com/");
assert.equal(home.status, 200);
const homePage = await home.text();
assert.match(homePage, /<title>hiewbie documentation/);
assert.match(homePage, /<link rel="canonical" href="https:\/\/docs\.hiewbie\.com\/"/);
assert.ok(homePage.includes('<li><a href="/edge/"><b>edge</b>'));
if (latest) assert.ok(homePage.includes(`<li><a href="/latest/"><b>${latest}</b>`));
for (const [, link] of homePage.matchAll(/\b(?:src|href)="(\/[^"#]*)"/g)) {
    assert.equal((await read(new URL(link, "https://docs.hiewbie.com"))).status, 200, link);
}
assert.equal((await read("https://docs.hiewbie.com/edge/home/")).status, 404);
const documentVersions = [...versions.map(({ slug }) => slug), ...(latest ? ["latest"] : [])];
for (const slug of documentVersions) {
    const response = await read(`https://docs.hiewbie.com/${slug}/`);
    assert.equal(response.status, 200, slug);
    const html = await response.text();
    if ([latest, "latest"].includes(slug)) {
        assert.match(html, /rel="canonical" href="https:\/\/docs\.hiewbie\.com\/latest\/"/);
    }
    for (const [, link] of html.matchAll(/\b(?:src|href)="(\/[^"#]*)"/g)) {
        if (link.startsWith("//")) continue;
        assert.ok(link.startsWith(`/${slug}/`) || link === "/" || link === "/sitemap.xml" || /^\/(version-picker\.|legacy-docs\.css)/.test(link), link);
        assert.equal((await read(new URL(link, "https://docs.hiewbie.com"))).status, 200, link);
    }
}
assert.equal((await read("https://docs.hiewbie.com/robots.txt")).status, 200);
assert.equal((await read("https://docs.hiewbie.com/sitemap.xml")).status, 200);
for (const [path, target] of [
    ["/go/", "/edge/go/"],
    ["/guides/search?from=help", "/edge/guides/search?from=help"],
    ["//example.com/", "/edge//example.com/"],
]) {
    const moved = await read(`https://docs.hiewbie.com${path}`);
    assert.equal(moved.status, 302, path);
    assert.equal(moved.headers.get("Location"), `https://docs.hiewbie.com${target}`);
}
const slash = await read("https://docs.hiewbie.com/edge/guides/search?from=help");
assert.equal(slash.status, 308);
assert.equal(slash.headers.get("Location"), "https://docs.hiewbie.com/edge/guides/search/?from=help");
for (const [address, target] of [
    ["http://docs.hiewbie.com/go/", "https://docs.hiewbie.com/go/"],
    ["https://online.hiewbie.com/docs", "https://docs.hiewbie.com/"],
    ["https://online.hiewbie.com/docs/guides/search/", "https://docs.hiewbie.com/guides/search/"],
    ["https://online.hiewbie.com/docs//example.com/", "https://docs.hiewbie.com//example.com/"],
]) {
    const moved = await read(address);
    assert.equal(moved.status, 308, address);
    assert.equal(moved.headers.get("Location"), target);
}
for (const path of ["/edge/no-such-page/", "/v99.0.0/"]) {
    const unknown = await read(`https://docs.hiewbie.com${path}`);
    assert.equal(unknown.status, 404, path);
    assert.equal(unknown.headers.get("Cache-Control"), "no-store");
    assert.match(await unknown.text(), /hiewbie docs/);
}
assert.equal((await read("https://docs.hiewbie.com/", { method: "POST", body: "text" })).status, 405);
const editorOnDocumentation = await read("https://docs.hiewbie.com/edge/worker.mjs");
assert.equal(editorOnDocumentation.status, 404);
console.log(`Online checks passed: ${paths.length} packaged assets, real WASM catalog, exact streamed bytes, MIME/CSP/cache headers, HTTPS, HEAD/304, 404, read-only methods, preview noindex, and the documentation on its own host.`);
