// Exercise the packaged browser editor in a disposable Chromium session.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { createHash } from "node:crypto";
import { mkdtemp, mkdir, readdir, readFile, rm, stat, truncate, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";

import online from "../online-worker.mjs";

// Independent fixture encoder. The application always uses the Rust HXE parser.
const wasmHeader = Buffer.from([0, 97, 115, 109, 1, 0, 0, 0]);
const manifestSection = Buffer.from("hiewbie.manifest");
function uleb(value) {
    const bytes = [];
    do {
        const low = value & 0x7f;
        value >>>= 7;
        bytes.push(low | (value ? 0x80 : 0));
    } while (value);
    return Buffer.from(bytes);
}
function packHxe(metadata, module = wasmHeader) {
    const payload = Buffer.concat([uleb(manifestSection.length), manifestSection, Buffer.from(metadata)]);
    return Buffer.concat([module, Buffer.from([0]), uleb(payload.length), payload]);
}
function hxeModule(artifact) {
    assert.deepEqual(artifact.subarray(0, 8), wasmHeader);
    let offset = 8;
    const sections = [wasmHeader];
    let found = 0;
    const readLength = () => {
        let value = 0;
        for (let shift = 0; shift < 35; shift += 7) {
            assert(offset < artifact.length);
            const byte = artifact[offset++];
            if (shift === 28) assert.equal(byte & 0xf0, 0);
            value += (byte & 0x7f) * 2 ** shift;
            if (!(byte & 0x80)) return value;
        }
        throw new Error("Invalid fixture section length");
    };
    while (offset < artifact.length) {
        const start = offset;
        const id = artifact[offset++];
        const length = readLength();
        const end = offset + length;
        assert(end <= artifact.length);
        let own = false;
        if (id === 0) {
            const nameLength = readLength();
            assert(offset + nameLength <= end);
            own = artifact.subarray(offset, offset + nameLength).equals(manifestSection);
        }
        if (own) found++;
        else sections.push(artifact.subarray(start, end));
        offset = end;
    }
    assert.equal(found, 1);
    return Buffer.concat(sections);
}

const [archive, chrome = "google-chrome", screenshot, sandboxOption] = process.argv.slice(2);
if (!archive) {
    throw new Error("Usage: node scripts/web_smoke.mjs ARCHIVE [CHROME [SCREENSHOT [--no-sandbox]]]");
}
if (sandboxOption !== undefined && sandboxOption !== "--no-sandbox") {
    throw new Error(`Unsupported browser launch option: ${sandboxOption}`);
}

async function poll(label, predicate, timeout = 15_000) {
    const deadline = Date.now() + timeout;
    let failure;
    while (Date.now() < deadline) {
        try {
            const result = await predicate();
            if (result) return result;
            failure = undefined;
        } catch (error) {
            // The awaited element may not be rendered yet. Keep polling and
            // report the last error if the deadline passes.
            failure = error;
        }
        await delay(35);
    }
    throw new Error(`Timed out waiting for ${label}${failure ? `: ${failure.message}` : ""}`);
}

const directory = await mkdtemp(join(tmpdir(), "hiewbie-web-"));
const downloads = join(directory, "downloads");

function downloadBytes(name, length) {
    return poll(`downloaded ${name}`, async () => {
        const bytes = await readFile(join(downloads, name)).catch(() => null);
        return bytes?.length >= length ? bytes : null;
    });
}

function peStringTableSample() {
    const bytes = Buffer.alloc(0x800);
    const word = (offset, value) => bytes.writeUInt16LE(value, offset);
    const dword = (offset, value) => bytes.writeUInt32LE(value, offset);
    bytes.write("MZ", 0);
    dword(0x3c, 0x80);
    bytes.write("PE\0\0", 0x80);
    word(0x84, 0x14c);
    word(0x86, 1);
    const optional = 0x98;
    const table = optional + 96;
    const section = table + 17 * 8;
    word(0x94, 96 + 17 * 8);
    word(optional, 0x10b);
    dword(optional + 16, 0x1000);
    dword(optional + 28, 0x400000);
    dword(optional + 32, 0x1000);
    dword(optional + 36, 0x200);
    dword(optional + 56, 0x3000);
    dword(optional + 60, 0x200);
    dword(table - 4, 17);
    dword(table + 2 * 8, 0x1100);
    dword(table + 2 * 8 + 4, 0x300);
    bytes.write(".text", section);
    dword(section + 8, 0x600);
    dword(section + 12, 0x1000);
    dword(section + 16, 0x600);
    dword(section + 20, 0x200);
    dword(section + 36, 0x40000040);
    bytes[0x200] = 0xc3;

    const entry = (offset, id, target) => {
        dword(offset, id);
        dword(offset + 4, target);
    };
    for (const [directoryOffset, count] of [[0x300, 1], [0x318, 2], [0x338, 2], [0x358, 1]]) {
        word(directoryOffset + 14, count);
    }
    entry(0x310, 6, 0x80000018);
    entry(0x328, 1, 0x80000038);
    entry(0x330, 2, 0x80000058);
    entry(0x348, 1033, 0x70);
    entry(0x350, 1041, 0x80);
    entry(0x368, 1033, 0x90);

    for (const [descriptor, base, strings] of [
        [0x370, 0x500, ["Alpha", "Café"]],
        [0x380, 0x540, ["Beta", "日本語"]],
        [0x390, 0x580, ["Gamma", "rocket 🚀"]],
    ]) {
        let offset = base;
        for (const value of [...strings, ...Array(14).fill("")]) {
            const encoded = Buffer.from(value, "utf16le");
            word(offset, encoded.length / 2);
            offset += 2;
            encoded.copy(bytes, offset);
            offset += encoded.length;
        }
        dword(descriptor, 0xe00 + base);
        dword(descriptor + 4, offset - base);
        dword(descriptor + 8, 1200);
    }
    return bytes;
}

// A PE32+ of 800h bytes that strict parsing accepts, with `.text` at RVA 1000h
// stored at 200h, and its import, resource and TLS directories at RVA 9000h,
// which no section maps. HIEW 8.63 shows three alerts on opening it.
function damagedPeSample() {
    const bytes = Buffer.alloc(0x800);
    const word = (offset, value) => bytes.writeUInt16LE(value, offset);
    const dword = (offset, value) => bytes.writeUInt32LE(value, offset);
    bytes.write("MZ", 0);
    dword(0x3c, 0x80);
    bytes.write("PE\0\0", 0x80);
    word(0x84, 0x8664);
    word(0x86, 1);
    word(0x94, 0xf0);
    word(0x96, 0x22);
    const optional = 0x98;
    word(optional, 0x20b);
    bytes.writeBigUInt64LE(0x140000000n, optional + 24);
    for (const [field, value] of [[16, 0x1000], [32, 0x1000], [36, 0x200], [40, 6], [48, 6],
        [56, 0x2000], [60, 0x200], [108, 16]]) dword(optional + field, value);
    word(optional + 68, 3);
    for (const index of [1, 2, 9]) {
        dword(optional + 112 + 8 * index, 0x9000);
        dword(optional + 116 + 8 * index, 0x28);
    }
    const section = optional + 0xf0;
    bytes.write(".text", section);
    for (const [field, value] of [[8, 0x600], [12, 0x1000], [16, 0x500], [20, 0x200], [36, 0x60000020]]) {
        dword(section + field, value);
    }
    bytes[0x200] = 0xc3;
    return bytes;
}

function putInteger(bytes, offset, length, value, bigEndian = false) {
    let remaining = BigInt(value);
    for (let index = 0; index < length; index++) {
        const target = bigEndian ? offset + length - index - 1 : offset + index;
        bytes[target] = Number(remaining & 0xffn);
        remaining >>= 8n;
    }
}

function storedZlib(data) {
    const length = data.length;
    const output = Buffer.alloc(2 + 5 + length + 4);
    output.set([0x78, 0x01, 0x01], 0);
    output.writeUInt16LE(length, 3);
    output.writeUInt16LE((~length) & 0xffff, 5);
    data.copy(output, 7);
    let low = 1;
    let high = 0;
    for (const byte of data) {
        low = (low + byte) % 65_521;
        high = (high + low) % 65_521;
    }
    output.writeUInt32BE((high << 16 | low) >>> 0, 7 + length);
    return output;
}

function compressedElfSample() {
    const DATA = 0x180;
    const NAMES = 0x240;
    const SECTIONS = 0x600;
    const decoded = Buffer.from("ELF DATA\x11\x22\x33\x44 Section-offset bytes from a decoded view", "binary");
    const names = Buffer.from("\0.debug_info_\0.shstrtab\0", "binary");
    const bytes = Buffer.alloc(0x880);
    bytes.set([0x7f, 0x45, 0x4c, 0x46, 2, 1, 1], 0);
    putInteger(bytes, 16, 2, 1);
    putInteger(bytes, 18, 2, 62);
    putInteger(bytes, 20, 4, 1);
    putInteger(bytes, 40, 8, SECTIONS);
    putInteger(bytes, 52, 2, 64);
    putInteger(bytes, 58, 2, 64);
    putInteger(bytes, 60, 2, 3);
    putInteger(bytes, 62, 2, 2);

    const payload = storedZlib(decoded);
    putInteger(bytes, DATA, 4, 1);
    putInteger(bytes, DATA + 8, 8, decoded.length);
    putInteger(bytes, DATA + 16, 8, 1);
    payload.copy(bytes, DATA + 24);
    names.copy(bytes, NAMES);
    const section = (index) => SECTIONS + index * 64;
    putInteger(bytes, section(1), 4, names.indexOf(".debug_info_"));
    putInteger(bytes, section(1) + 4, 4, 1);
    putInteger(bytes, section(1) + 8, 8, 0x802);
    putInteger(bytes, section(1) + 24, 8, DATA);
    putInteger(bytes, section(1) + 32, 8, 24 + payload.length);
    putInteger(bytes, section(1) + 48, 8, 1);
    putInteger(bytes, section(2), 4, names.indexOf(".shstrtab"));
    putInteger(bytes, section(2) + 4, 4, 3);
    putInteger(bytes, section(2) + 24, 8, NAMES);
    putInteger(bytes, section(2) + 32, 8, names.length);
    putInteger(bytes, section(2) + 48, 8, 1);
    return { bytes, decoded, payloadOffset: DATA + 24 };
}

function iteratedNeSample() {
    const HEADER = 0x80;
    const SEGMENTS = 0xc0;
    const CODE = 0x200;
    const DATA = 0x300;
    const ITERATED = 0x320;
    const bytes = Buffer.alloc(0x400);
    const word = (offset, value) => bytes.writeUInt16LE(value, offset);
    bytes.write("MZ", 0);
    for (const [offset, value] of [[2, HEADER], [4, 1], [8, 4], [0x3c, HEADER]]) word(offset, value);
    bytes.write("NE", HEADER);
    bytes[HEADER + 2] = 5;
    bytes[HEADER + 0x36] = 2;
    for (const [offset, value] of [
        [0x14, 6], [0x16, 4], [0x18, 0x28], [0x1a, 3], [0x1c, 4],
        [0x22, SEGMENTS - HEADER], [0x32, 4],
    ]) word(HEADER + offset, value);
    for (const [index, fields] of [
        [0, [0x20, 0x20, 0, 0x20]], [1, [0x30, 0x10, 1, 0x20]],
        [2, [0, 0, 1, 0x40]], [3, [0x32, 11, 9, 8]],
    ]) fields.forEach((value, field) => word(SEGMENTS + index * 8 + field * 2, value));
    bytes[CODE + 4] = 0xeb;
    bytes[CODE + 5] = 4;
    bytes[CODE + 10] = 0xc3;
    bytes[DATA] = 0x42;
    const packed = Buffer.from([4, 0, 2, 0, 0x90, 0xc3, 2, 0, 1, 0, 0xf4]);
    packed.copy(bytes, ITERATED);
    return {
        bytes,
        decoded: Buffer.from([0x90, 0xc3, 0x90, 0xc3, 0x90, 0xc3, 0x90, 0xc3, 0xf4, 0xf4]),
        payloadOffset: ITERATED,
    };
}

const LINEAR_HEADER = 0x140;
const LINEAR_OBJECTS = LINEAR_HEADER + 0xc4;
const LINEAR_PAGES = LINEAR_OBJECTS + 2 * 24;
const LINEAR_RESOURCE = 0x260;
const LINEAR_RESIDENT = 0x270;
const LINEAR_ENTRY_TABLE = 0x280;
const LINEAR_MODULES = 0x300;
const LINEAR_FIXUP_PAGES = LINEAR_OBJECTS + 0xc0;
const LINEAR_FIXUP_RECORDS = LINEAR_FIXUP_PAGES + 5 * 4;
const LINEAR_FIXUP_MODULES = 0x340;
const LINEAR_DATA = 0x400;
const LINEAR_SECOND_PAGE = LINEAR_DATA + 0x1000;

function growBuffer(bytes, length) {
    if (bytes.length >= length) return bytes;
    const grown = Buffer.alloc(length);
    bytes.copy(grown);
    return grown;
}

function linearBase(lx) {
    const bytes = Buffer.alloc(LINEAR_SECOND_PAGE + 0x60);
    const word = (offset, value) => bytes.writeUInt16LE(value, offset);
    const dword = (offset, value) => bytes.writeUInt32LE(value >>> 0, offset);
    bytes.write("MZ", 0);
    word(2, LINEAR_HEADER);
    word(4, 1);
    word(8, 4);
    word(24, 0x1c);
    dword(0x3c, LINEAR_HEADER);
    bytes.write(lx ? "LX" : "LE", LINEAR_HEADER);
    word(LINEAR_HEADER + 8, 2);
    word(LINEAR_HEADER + 10, lx ? 1 : 4);
    for (const [field, value] of [
        [0x14, 2], [0x18, 1], [0x1c, 0x10], [0x28, 0x1000],
        [0x2c, lx ? 4 : 0x60], [0x38, 0xc0], [0x40, LINEAR_OBJECTS - LINEAR_HEADER],
        [0x44, 2], [0x48, LINEAR_PAGES - LINEAR_HEADER], [0x80, LINEAR_DATA],
    ]) dword(LINEAR_HEADER + field, value);
    for (const [object, fields] of [
        [LINEAR_OBJECTS, [0x3000, 0x10000, 0x2005, 1, 3]],
        [LINEAR_OBJECTS + 24, [0x1100, 0x30000, 0x2003, 4, 1]],
    ]) fields.forEach((value, index) => dword(object + 4 * index, value));
    if (lx) {
        for (const [index, [offset, size, kind]] of [
            [0x100, 0x60, 0], [0, 0, 3], [0, 0x1000, 0], [0, 0, 2],
        ].entries()) {
            dword(LINEAR_PAGES + 8 * index, offset);
            word(LINEAR_PAGES + 8 * index + 4, size);
            word(LINEAR_PAGES + 8 * index + 6, kind);
        }
    } else {
        for (const [index, row] of [[0, 0, 2, 0], [0, 0, 0, 3], [0, 0, 1, 0], [0, 0, 0, 2]].entries()) {
            bytes.set(row, LINEAR_PAGES + 4 * index);
        }
    }
    bytes.fill(0x90, LINEAR_DATA);
    bytes[LINEAR_SECOND_PAGE + 0x10] = 0xc3;
    return bytes;
}

function linearTables(lx) {
    let bytes = linearBase(lx);
    const procedures = LINEAR_MODULES + 5;
    const last = procedures + 5;
    const fixups = LINEAR_OBJECTS + 0xc0;
    const nonresident = bytes.length;
    bytes = growBuffer(bytes, bytes.length + 9);
    bytes.write("\x05Extra\x01\0\0", nonresident, "binary");
    const word = (offset, value) => bytes.writeUInt16LE(value, offset);
    const dword = (offset, value) => bytes.writeUInt32LE(value >>> 0, offset);
    for (const [field, value] of [
        [0x30, last - fixups], [0x50, LINEAR_RESOURCE - LINEAR_HEADER], [0x54, 1],
        [0x58, LINEAR_RESIDENT - LINEAR_HEADER], [0x5c, LINEAR_ENTRY_TABLE - LINEAR_HEADER],
        [0x68, fixups - LINEAR_HEADER], [0x6c, LINEAR_MODULES - LINEAR_HEADER],
        [0x70, LINEAR_MODULES - LINEAR_HEADER], [0x74, 1],
        [0x78, procedures - LINEAR_HEADER], [0x88, nonresident], [0x8c, 9],
    ]) dword(LINEAR_HEADER + field, value);
    word(LINEAR_RESOURCE, 9);
    word(LINEAR_RESOURCE + 2, 1);
    dword(LINEAR_RESOURCE + 4, 0x10);
    word(LINEAR_RESOURCE + 8, 1);
    dword(LINEAR_RESOURCE + 10, 0x50);
    bytes.set(Buffer.from("\x03Mod\0\0\x03Run\x01\0\0", "binary"), LINEAR_RESIDENT);
    bytes.set(Buffer.from([
        1, 3, 1, 0, 1, 0x10, 0, 0, 0, 1, 0,
        1, 4, 0, 0, 1, 1, 0, 0x22, 0, 0, 0, 0,
    ]), LINEAR_ENTRY_TABLE);
    bytes.set(Buffer.from("\x04DOS1\0\x03Fun", "binary"), LINEAR_MODULES);
    return bytes;
}

function linearFixups(lx) {
    const bytes = linearTables(lx);
    const records = Buffer.from([
        0x07, 0x00, 4, 0, 1, 0x10, 0,
        0x27, 0x81, 2, 1, 0x42, 8, 0, 12, 0,
        0x07, 0x46, 0x18, 0, 1, 0, 1, 0, 4, 0,
        0x07, 0x07, 0x1c, 0, 1, 2, 0,
        0x07, 0x08, 0x20, 0, 1, 0x10, 0,
        0x02, 0x00, 0x2c, 0, 1,
        0x08, 0x10, 0x34, 0, 1, 0x14, 0, 0, 0,
    ]);
    const dword = (offset, value) => bytes.writeUInt32LE(value >>> 0, offset);
    const page3 = records.length - 9;
    [0, page3, page3, records.length, records.length]
        .forEach((value, index) => dword(LINEAR_FIXUP_PAGES + index * 4, value));
    bytes.copyWithin(LINEAR_FIXUP_MODULES, LINEAR_MODULES, LINEAR_MODULES + 10);
    for (const [field, value] of [
        [0x30, LINEAR_FIXUP_MODULES + 10 - LINEAR_FIXUP_PAGES],
        [0x6c, LINEAR_FIXUP_RECORDS - LINEAR_HEADER],
        [0x70, LINEAR_FIXUP_MODULES - LINEAR_HEADER],
        [0x78, LINEAR_FIXUP_MODULES + 5 - LINEAR_HEADER],
    ]) dword(LINEAR_HEADER + field, value);
    records.copy(bytes, LINEAR_FIXUP_RECORDS);
    dword(LINEAR_SECOND_PAGE + 0x20, (0x28 << 20) | 0x30);
    dword(LINEAR_SECOND_PAGE + 0x28, (0xfff << 20) | 0x34);
    return bytes;
}

function iteratedLeSample() {
    let bytes = linearFixups(false);
    const map = bytes.length;
    bytes.writeUInt32LE(map, LINEAR_HEADER + 0x4c);
    bytes.set([0, 0, 3, 1], LINEAR_PAGES);
    bytes = Buffer.concat([bytes, Buffer.from("map\x09\0\x04\0\xC3\x90\x90\x90\0\0tail", "binary")]);
    return { bytes, payloadOffset: map + 3 };
}

function mixedLxRangeSample() {
    const bytes = linearFixups(true);
    const packed = Buffer.from([
        0xf1, 0x78, 0xfe, 0xa8, 0x80, 0x9e, 0x04, 0xc3, 0xc4, 0x13,
        0x92, 0xf8, 0x7b, 0xa2, 0x7c, 0xbf, 0x00, 0x5e, 0x6b, 0x64,
    ]);
    bytes.writeUInt32LE(LINEAR_SECOND_PAGE - 0x20, LINEAR_HEADER + 0x4c);
    bytes.writeUInt32LE(2, LINEAR_PAGES);
    bytes.writeUInt16LE(packed.length, LINEAR_PAGES + 4);
    bytes.writeUInt16LE(8, LINEAR_PAGES + 6);
    packed.copy(bytes, LINEAR_SECOND_PAGE);
    bytes.writeUInt32LE(0, LINEAR_HEADER + 0x4c);
    bytes.writeUInt32LE(0x100, LINEAR_PAGES);
    bytes.writeUInt32LE(0x100c, LINEAR_RESOURCE + 4);
    bytes.writeUInt32LE(0xffc, LINEAR_RESOURCE + 10);
    bytes.write("storedLX", LINEAR_DATA, "ascii");
    return { bytes, storedOffset: LINEAR_DATA };
}

const site = join(directory, "site");
const profile = join(directory, "profile");
const requests = [];
// Recent responses, so a stalled file session shows what the server sent.
const served = [];
// The first page must be usable while the optional package metadata is still in flight.
let releaseBuildInfo;
const buildInfoGate = new Promise((resolve) => { releaseBuildInfo = resolve; });
const assets = new Map([
    ["/", ["index.html", "text/html"]],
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
    const started = Date.now();
    response.on("close", () => {
        served.push([started, request.url, response.writableFinished ? "sent" : "closed early", Date.now() - started]);
        if (served.length > 40) served.shift();
    });
    const asset = assets.get(request.url);
    if (!asset || request.method !== "GET") {
        response.writeHead(404).end();
        return;
    }
    try {
        const [path, mime] = asset;
        if (request.url === "/build-info.json") await buildInfoGate;
        // The browser applies the same policy as on the public site.
        const { headers } = await online.fetch(new Request(`https://online.hiewbie.com${request.url}`),
            { ASSETS: { fetch: async () => new Response() } });
        response.writeHead(200, {
            "Content-Type": mime, "Content-Security-Policy": headers.get("Content-Security-Policy"),
            "Cross-Origin-Opener-Policy": headers.get("Cross-Origin-Opener-Policy"),
            "Cross-Origin-Embedder-Policy": headers.get("Cross-Origin-Embedder-Policy"),
            "Cross-Origin-Resource-Policy": headers.get("Cross-Origin-Resource-Policy"),
        }).end(await readFile(join(site, path)));
    } catch {
        response.end();
    }
});

// A server that an extension asks. It records every request.
const lookups = [];
let answerLookup;
const lookup = createServer((request, response) => {
    lookups.push([request.method, request.url, request.headers]);
    response.setHeader("Access-Control-Allow-Origin", "*");
    answerLookup(response);
});

let browser;
let socket;
let closeBrowser;
let stderr = "";
try {
    await mkdir(site);
    await mkdir(downloads);
    execFileSync("unzip", ["-q", resolve(archive), "-d", site], { timeout: 15_000 });
    const legacyHem = JSON.parse(await readFile(join(site, "build-info.json"), "utf8")).legacy_hem === true;
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    const base = `http://127.0.0.1:${server.address().port}`;
    browser = spawn(chrome, [
        "--headless", ...(sandboxOption ? [sandboxOption] : []),
        "--no-first-run", "--no-default-browser-check", "--disable-background-networking",
        // Keep full disassembly fixtures visible within the workbench chrome;
        // the compact viewport regression below supplies its own dimensions.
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
    const editorWorkers = new Set();
    socket.addEventListener("message", ({ data }) => {
        const message = JSON.parse(data);
        if (message.method === "Target.attachedToTarget" && message.params.targetInfo.type === "worker") {
            editorWorkers.add(message.params.sessionId);
        } else if (message.method === "Target.detachedFromTarget") {
            editorWorkers.delete(message.params.sessionId);
        }
        if (message.method === "Network.requestWillBeSent") {
            browserActions.push(message.params.request);
        }
        const command = pending;
        if (!command || message.id !== command.id) return;
        pending = undefined;
        clearTimeout(command.timer);
        if (message.error) command.reject(new Error(`${command.method}: ${message.error.message}`));
        else command.fulfill(message.result);
    });

    function cdp(method, params = {}, sessionId) {
        assert.equal(pending, undefined, "The smoke test sends one DevTools command at a time");
        const id = nextId++;
        return new Promise((fulfill, reject) => {
            const timer = setTimeout(() => {
                pending = undefined;
                reject(new Error(`Chromium did not respond to ${method} in the ${sessionId ? "worker" : "page"}`));
            }, 20_000);
            pending = { id, method, timer, fulfill, reject };
            try {
                socket.send(JSON.stringify({ id, method, params, sessionId }));
            } catch (error) {
                clearTimeout(timer);
                pending = undefined;
                reject(error);
            }
        });
    }
    closeBrowser = () => cdp("Browser.close");
    async function evaluate(expression, sessionId) {
        const result = await cdp("Runtime.evaluate", {
            expression, awaitPromise: true, returnByValue: true, userGesture: true,
        }, sessionId);
        if (result.exceptionDetails) {
            throw new Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
        }
        return result.result.value;
    }
    const text = (selector) => evaluate(`document.querySelector(${JSON.stringify(selector)}).textContent`);
    // The rows of Decode with one space in place of each gap between columns.
    const decodeRows = async () => (await text("#viewport")).replace(/ +/g, " ");
    const architecture = 'document.querySelector(\'select[aria-label="Decode architecture"]\')';
    const waitStatus = (pattern) => poll(pattern, async () => (await text("#status")).includes(pattern));
    const waitPosition = (hex) => poll(`offset ${hex}`, async () => (await text("#position")).includes(hex));
    // A closed panel keeps its title and rows in the page until another one
    // opens. Only a visible panel shows that the worker answered a return.
    const panelShows = (title, content = "") => evaluate(`(() =>
        !document.querySelector("#popup").hidden &&
        document.querySelector("#dialog-title").textContent === ${JSON.stringify(title)} &&
        document.querySelector("#dialog-form").textContent.includes(${JSON.stringify(content)}))()`);
    const waitPanel = (label, title, content) => poll(label, () => panelShows(title, content));
    const renderedViewport = (frameName) => evaluate(`(() => {
        const reply = globalThis[${JSON.stringify(frameName)}];
        if (!reply) return null;
        const viewport = document.querySelector("#viewport");
        const style = getComputedStyle(viewport);
        const meter = document.createElement("canvas").getContext("2d");
        meter.font = style.fontSize + " " + style.fontFamily;
        return { id: reply.frameId, width: viewport.clientWidth, height: viewport.clientHeight,
            columns: reply.frame.columns, rows: reply.frame.lines.length, domRows: viewport.children.length,
            expectedColumns: Math.min(240, Math.max(28, Math.floor(viewport.clientWidth / meter.measureText("0").width))),
            expectedRows: Math.min(80, Math.max(1, Math.floor(viewport.clientHeight / parseFloat(style.lineHeight)))) };
    })()`);
    // Chrome answers the override before the page has its new size. A viewport
    // that still fits the old size would pass for the resized one.
    const pageSize = () => evaluate("[innerWidth, innerHeight]");
    const waitPageSize = (size) => poll(`the ${size.join("×")} page`, async () =>
        String(await pageSize()) === String(size));
    let ordinaryPageSize;
    const resizePage = async (width, height) => {
        ordinaryPageSize ??= await pageSize();
        await cdp("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
        await waitPageSize([width, height]);
    };
    const restorePage = async () => {
        await cdp("Emulation.clearDeviceMetricsOverride");
        await waitPageSize(ordinaryPageSize);
    };
    const waitRenderedViewport = async (frameName, previous, label) => {
        // Layout, ResizeObserver, the worker reply and DOM rendering are
        // separate steps. Waiting only for innerWidth can capture the old row.
        await evaluate('document.fonts.ready.then(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))))');
        return poll(label, async () => {
            const state = await renderedViewport(frameName);
            if (!state) return false;
            const resized = previous && (state.width !== previous.width || state.height !== previous.height);
            return state.columns === state.expectedColumns && state.rows === state.expectedRows
                && state.domRows === state.expectedRows && (!resized || state.id > previous.id) ? state : false;
        }).catch(async (error) => {
            throw new Error(`${error.message}: ${JSON.stringify(await renderedViewport(frameName))}`);
        });
    };
    const keyEvents = (key, ctrlKey = false, altKey = false, shiftKey = false) => `(() => {
        const state = ${JSON.stringify({ ctrlKey, altKey, shiftKey, bubbles: true, cancelable: true })};
        const accepted = document.activeElement.dispatchEvent(new KeyboardEvent("keydown", {
            ...state, key: ${JSON.stringify(key)},
        }));
        document.activeElement.dispatchEvent(new KeyboardEvent("keyup", { ...state, key: ${JSON.stringify(key)} }));
        for (const [property, name] of [["ctrlKey", "Control"], ["altKey", "Alt"], ["shiftKey", "Shift"]]) {
            if (!state[property]) continue;
            state[property] = false;
            document.activeElement.dispatchEvent(new KeyboardEvent("keyup", { ...state, key: name }));
        }
        return accepted;
    })()`;
    const key = (...args) => evaluate(keyEvents(...args));
    // Keep the existing semantic scenarios intact; modifier regressions below
    // enter through Chromium's input pipeline and include keyup and real codes.
    // Explicit Option characters model the browser adapter's input, not a
    // macOS keyboard layout or delivery of OS-reserved shortcuts.
    const modifierKeys = [
        [1, "Alt", "AltLeft", 18], [2, "Control", "ControlLeft", 17],
        [4, "Meta", "MetaLeft", 91], [8, "Shift", "ShiftLeft", 16],
    ];
    let keyboardModifiers = 0;
    async function cdpModifier(name, down) {
        const [bit, key, code, windowsVirtualKeyCode] = modifierKeys.find((entry) => entry[1] === name);
        keyboardModifiers = down ? keyboardModifiers | bit : keyboardModifiers & ~bit;
        await cdp("Input.dispatchKeyEvent", {
            type: down ? "rawKeyDown" : "keyUp", key, code, windowsVirtualKeyCode,
            modifiers: keyboardModifiers, location: 1,
        });
    }
    async function cdpKey(key, code, modifiers = keyboardModifiers, text) {
        assert.equal(modifiers & keyboardModifiers, keyboardModifiers, "Release held modifiers explicitly");
        const added = modifierKeys.filter(([bit]) => (modifiers & bit) && !(keyboardModifiers & bit));
        const windowsVirtualKeyCode = /^Key[A-Z]$/.test(code) ? code.charCodeAt(3)
            : /^Digit[0-9]$/.test(code) ? code.charCodeAt(5)
                : /^F(?:[1-9]|1[0-2])$/.test(code) ? 111 + Number(code.slice(1))
                    : ({ Backspace: 8, Tab: 9, Enter: 13, Space: 32, Escape: 27, Delete: 46, Equal: 187,
                        PageUp: 33, PageDown: 34, Home: 36, End: 35, ContextMenu: 93,
                        ArrowUp: 38, ArrowDown: 40, ArrowLeft: 37, ArrowRight: 39 })[code];
        assert(windowsVirtualKeyCode, `Known virtual key for ${code}`);
        await evaluate("globalThis.keyboardEventsForTest = []");
        try {
            for (const [, name] of added) await cdpModifier(name, true);
            const event = { key, code, modifiers, windowsVirtualKeyCode };
            await cdp("Input.dispatchKeyEvent", {
                ...event, type: text === undefined ? "rawKeyDown" : "keyDown",
                ...(text === undefined ? {} : { text }),
            });
            await cdp("Input.dispatchKeyEvent", { ...event, type: "keyUp" });
        } finally {
            for (const [, name] of added.reverse()) await cdpModifier(name, false);
        }
        const events = await evaluate(`new Promise((resolve) => setTimeout(() => {
            const events = globalThis.keyboardEventsForTest;
            delete globalThis.keyboardEventsForTest;
            resolve(events.filter((event) => event.code === ${JSON.stringify(code)}));
        }, 0))`);
        assert.deepEqual(events.map((event) => event.type), ["keydown", "keyup"], JSON.stringify(events));
        assert(events.every((event) => event.isTrusted && event.key === key), JSON.stringify(events));
        assert.equal(events[0].modifiers, modifiers, JSON.stringify(events));
        return events[0];
    }
    async function requestScreenDownload(name, trigger) {
        const previous = await evaluate('document.querySelector("#download").getAttribute("href")');
        await trigger();
        await poll(`the new ${name} download`, async () => {
            const result = await evaluate(`(() => {
                const link = document.querySelector("#download");
                const href = link.getAttribute("href");
                if (!link.hidden && link.download === ${JSON.stringify(name)} &&
                    href && href !== ${JSON.stringify(previous)}) return "ready";
                return document.querySelector("#status").textContent;
            })()`);
            assert(!["The screen changed. Press Alt+P again.", "Could not capture the displayed screen."].includes(result),
                "One request must capture the visible frame");
            return result === "ready";
        });
    }
    const click = (selector) => evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
    const clickFormButton = (label) => evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === ${JSON.stringify(label)}).click()`);
    const clickLabel = (label) => click(`#keys [aria-label="${label}"]`);
    const dismissPanels = async () => {
        const deadline = Date.now() + 15_000;
        const titles = [];
        while (Date.now() < deadline) {
            if (await evaluate('document.querySelector("#popup").hidden')) {
                await delay(100);
                if (await evaluate('document.querySelector("#popup").hidden')) return;
                continue;
            }
            titles.push(await text("#dialog-title"));
            await key("Escape");
            await delay(100);
        }
        throw new Error(`Timed out closing modal layers: ${JSON.stringify(titles)}`);
    };
    const submit = (value) => evaluate(`
        document.querySelector("#dialog-form input").value = ${JSON.stringify(value)};
        document.querySelector("#dialog-form").requestSubmit();
    `);
    // The window with the encodings of an instruction.
    const previewInstruction = async (source) => {
        if (source !== undefined) {
            await evaluate(`document.querySelector("#dialog-form input").value = ${JSON.stringify(source)}`);
        }
        await clickFormButton("Preview");
    };
    const selectDialogText = (index, start, end) => evaluate(`(() => {
        const field = document.querySelectorAll('#dialog-form input[type="text"]')[${index}];
        field.focus();
        field.setSelectionRange(${start}, ${end});
    })()`);
    const pasteActiveDialogText = (value) => evaluate(`(() => {
        const field = document.activeElement;
        if (!field.matches('#dialog-form input[type="text"], #dialog-form textarea')) throw new Error("No active dialog field");
        const clipboard = new DataTransfer();
        clipboard.setData("text/plain", ${JSON.stringify(value)});
        const event = new ClipboardEvent("paste", { clipboardData: clipboard, bubbles: true, cancelable: true });
        field.dispatchEvent(event);
        const alert = field.form.querySelector('[role="alert"]');
        return [field.value, field.selectionStart, field.selectionEnd, document.activeElement === field,
            event.defaultPrevented, alert.hidden ? "" : alert.textContent];
    })()`);
    const mode = async (name) => {
        await dismissPanels();
        await clickLabel("F4 Mode");
        await poll("mode selector", () => evaluate('!document.querySelector("#popup").hidden'));
        await evaluate(`[...document.querySelectorAll("#dialog-form button")]
            .find((button) => button.textContent === ${JSON.stringify(name)}).click()`);
        await poll(name, async () => (await text("#position")).includes(` ${name} `));
        await poll("closed mode selector", () => evaluate('document.querySelector("#popup").hidden'));
    };
    const openGoto = async () => {
        await clickLabel("F5 Goto");
        await poll("Goto prompt", async () => (await text("#dialog-title")) === "Goto");
    };
    const goto = async (offset) => {
        await openGoto();
        await submit(offset);
        await waitPosition(offset.toUpperCase().padStart(16, "0"));
        await poll("closed Goto prompt", () => evaluate('document.querySelector("#popup").hidden'));
    };
    const configureText = async ({ encoding, lineFeed = "auto", wrap = true, tabs = true }) => {
        await clickLabel("F8 Table");
        await poll("the Text presentation panel", async () =>
            (await text("#dialog-title")) === "Text presentation");
        await evaluate(`(() => {
            const selects = document.querySelectorAll("#dialog-form select");
            selects[0].value = ${JSON.stringify(encoding)};
            selects[1].value = ${JSON.stringify(lineFeed)};
            const checks = document.querySelectorAll('#dialog-form input[type="checkbox"]');
            checks[0].checked = ${wrap};
            checks[1].checked = ${tabs};
            document.querySelector("#dialog-form").requestSubmit();
        })()`);
        await poll("the applied Text presentation", () => evaluate('document.querySelector("#popup").hidden'));
    };
    const selectCommand = async (id) => {
        await key("F1");
        await evaluate(`[...document.querySelectorAll("#dialog-form button")]
            .find((button) => button.textContent === "Advanced commands").click()`);
        await poll("the command catalog", async () => (await text("#dialog-title")) === "Advanced commands");
        await evaluate(`(() => {
            const selector = document.querySelector("#dialog-form select");
            selector.value = ${JSON.stringify(id)};
            selector.dispatchEvent(new Event("change"));
        })()`);
    };
    const runNamed = async (id, argumentsText) => {
        await selectCommand(id);
        await evaluate(`
            if (${JSON.stringify(argumentsText ?? null)} !== null) {
                document.querySelector("#dialog-form input").value = ${JSON.stringify(argumentsText ?? "")};
            }
            document.querySelector("#dialog-form").requestSubmit();
        `);
        return poll(`${id} command response`, () => evaluate(`(() => {
            if (document.querySelector("#popup").hidden ||
                document.querySelector("#dialog-title").textContent !== "Advanced commands") return "completed";
            const alert = document.querySelector('#dialog-form [role="alert"]');
            return alert?.textContent ? "failed" : false;
        })()`)).catch(async (error) => {
            throw new Error(`${error.message}: ${JSON.stringify(await evaluate(`({
                title: document.querySelector("#dialog-title").textContent,
                hidden: document.querySelector("#popup").hidden,
                position: document.querySelector("#position").textContent,
                alert: document.querySelector('#dialog-form [role="alert"]')?.textContent,
            })`))}`);
        });
    };
    async function setFileInput(selector, paths) {
        const { root } = await cdp("DOM.getDocument");
        const { nodeId } = await cdp("DOM.querySelector", { nodeId: root.nodeId, selector });
        await cdp("DOM.setFileInputFiles", { nodeId, files: paths });
        // Chrome 120 notes the time of a chosen file a moment later. Its size
        // makes the browser look now, so that a test can change the file.
        await evaluate(`[...document.querySelector(${JSON.stringify(selector)}).files].map(({ size }) => size)`);
    }
    // The alerts that HIEW 8.63 shows on opening a fixture (HDR-08 and the
    // entries after it). Every other file must open without one.
    const fixtureOpenAlerts = new Map([
        ["pe-header.bin", ["Unknow header magic: 0000"]],
    ]);
    const openAlert = () => evaluate(`(() => {
        const message = document.querySelector("#popup:not([hidden]) [data-open-alert]");
        return message && { number: message.dataset.openAlert, message: message.textContent,
            progress: document.querySelector("[data-open-alert-progress]").hidden ? null
                : document.querySelector("[data-open-alert-progress]").textContent,
            title: document.querySelector("#dialog-title").textContent };
    })()`);
    // Close each open alert with a key and return their texts in order.
    async function closeOpenAlerts(label) {
        const shown = [];
        for (let alert = await openAlert(); alert; alert = await openAlert()) {
            assert(shown.length < 16, `the open alerts of ${label} do not end`);
            shown.push(alert.message);
            await key("Escape");
            await poll(`the open alert after ${alert.message} of ${label}`, async () =>
                (await openAlert())?.number !== alert.number);
        }
        return shown;
    }
    async function selectFile(selector, path, { keepAlerts = false } = {}) {
        if (selector === "#file") {
            const current = await evaluate(`({
                name: document.querySelector("#filename").textContent,
                position: document.querySelector("#position").textContent,
            })`);
            if (current.name !== "hiewbie" && current.position) {
                assert(!current.position.includes("EDITMODE *"),
                    `fixture transition would discard dirty session ${current.name}`);
                assert(await evaluate('document.querySelector("#popup").hidden'),
                    `Close the active panel before switching fixtures from ${current.name}`);
                await cdpKey("F9", "F9");
                await poll("the File sessions panel", async () =>
                    (await text("#dialog-title")) === "File sessions");
                await evaluate(`[...document.querySelectorAll("#dialog-form button")]
                    .find((button) => button.textContent === "Close current session").click()`);
                await poll(`the closed ${current.name} session`, () => evaluate(`
                    document.querySelector("#popup").hidden &&
                    document.querySelector("#filename").textContent !== ${JSON.stringify(current.name)}
                `));
            }
        }
        await setFileInput(selector, [path]);
        if (selector === "#file") {
            const name = basename(path);
            try {
                await poll(`the ready ${name} editor session`, () => evaluate(`
                    document.querySelector("#filename").textContent === ${JSON.stringify(name)} &&
                    document.querySelector("#position").textContent.length > 0 &&
                    !document.querySelector("#status").textContent.includes("Opening the local file")
                `));
            } catch (error) {
                // Without this state a stalled worker, a lost file choice and
                // a failed open all look alike in the CI log.
                const state = await evaluate(`JSON.stringify({
                    filename: document.querySelector("#filename").textContent,
                    position: document.querySelector("#position").textContent,
                    status: document.querySelector("#status").textContent,
                    dialog: document.querySelector("#popup").hidden ? null
                        : document.querySelector("#dialog-title").textContent,
                })`).catch((failure) => failure.message);
                const recent = served.filter(([started]) => started > Date.now() - 30_000)
                    .map(([started, url, result, duration]) => `${url} ${result} ${started - Date.now()} ms (${duration} ms)`);
                throw new Error(`${error.message}; page state ${state}; served in the last 30 s: ${recent.join(", ") || "nothing"}`);
            }
            if (!keepAlerts) {
                assert.deepEqual(await closeOpenAlerts(name), fixtureOpenAlerts.get(name) ?? [],
                    `the open alerts of ${name}`);
            }
        }
    }

    async function playMacro(path) {
        await key("F1");
        await poll("the Help panel", async () => (await text("#dialog-title")) === "Help");
        const macroState = await evaluate(`(() => ({
            disabled: [...document.querySelectorAll("#dialog-form button")]
                .find((button) => button.textContent === "Play macro").disabled,
            position: document.querySelector("#position").textContent,
            status: document.querySelector("#status").textContent,
        }))()`);
        assert.equal(macroState.disabled, false, JSON.stringify(macroState));
        await evaluate(`[...document.querySelectorAll("#dialog-form button")]
            .find((button) => button.textContent === "Play macro").click()`);
        await poll("the macro picker", async () => (await text("#dialog-title")) === "Play macro");
        assert.equal(await evaluate('document.querySelector("#dialog-documentation").href'),
            "https://docs.hiewbie.com/go/#macros");
        await selectFile("#dialog-form input[type=file]", path);
        await evaluate('document.querySelector("#dialog-form").requestSubmit()');
    }
    await cdp("Page.enable");
    await cdp("Network.enable");
    await cdp("Browser.setDownloadBehavior", { behavior: "allow", downloadPath: downloads });
    async function waitForStartup(label, predicate) {
        try {
            await poll(label, predicate);
        } catch (error) {
            const state = await evaluate(`({
                page: location.pathname, readyState: document.readyState,
                status: document.querySelector("#status")?.textContent,
                error: document.querySelector("#welcome-error-text")?.textContent,
                received: performance.getEntriesByType("resource").map((entry) =>
                    [new URL(entry.name).pathname, entry.decodedBodySize]),
            })`).catch((failure) => failure.message);
            const responses = served.map(([, url, result, ms]) => [url, result, ms]);
            throw new Error(`${error.message}. Startup ${JSON.stringify({state, requests, responses})}`);
        }
    }

    const navigation = await cdp("Page.navigate", { url: base });
    assert(!navigation.errorText, navigation.errorText);
    try {
        await waitForStartup("the editor's initial status", () => evaluate(
            'document.querySelector("#status")?.textContent.includes("Choose a local binary")',
        ));
        await click("#shell-sample");
        await poll("the sample before package metadata", () => evaluate(
            'document.querySelector("#position").textContent.includes(" Hex ")',
        ));
        assert.match(await text("#viewport .row"), /7F 45 4C 46/);
        await click("#extension-menu");
        assert.equal(await evaluate(`document.querySelector('#dialog-form input[accept=".hxe"]').disabled`), false);
        assert.equal(await evaluate(`document.querySelector('#dialog-form input[accept=".hem"]').disabled`), true);
        assert.equal(requests.filter(([, path]) => path === "/build-info.json").length, 1);
    } finally {
        releaseBuildInfo();
    }
    await poll("the open Extensions panel to reflect this package", async () =>
        (await text("#dialog-form")).includes(legacyHem
            ? "an isolated portable x86 worker"
            : "This package does not include the opt-in original HEM worker"));
    assert.equal(await evaluate(`document.querySelector('#dialog-form input[accept=".hem"]').disabled`), !legacyHem);
    assert.equal(await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "Load original HEM (.hem)").disabled`), !legacyHem);
    await key("Escape");
    console.log("PASS: Chromium opened the ELF sample before package metadata and updated HEM availability in place.");
    const palette = () => evaluate(`[document.body.dataset.palette, document.querySelector("#shell-palette").value]`);
    const selectPalette = (value) => evaluate(`(() => {
        const select = document.querySelector("#shell-palette");
        select.value = ${JSON.stringify(value)};
        select.dispatchEvent(new Event("change", { bubbles: true }));
    })()`);
    assert.deepEqual(await palette(), ["modern", "modern"]);
    await selectPalette("forest");
    assert.deepEqual(await palette(), ["forest", "forest"]);
    const wasmRequestCount = () => requests.filter(([, url]) => url === "/hiewbie_web.wasm").length;
    const firstDocumentWasmRequests = wasmRequestCount();
    assert.equal(firstDocumentWasmRequests, 1);
    await evaluate("globalThis.beforePaletteReload = true");
    await cdp("Page.reload");
    await waitForStartup("the saved Forest palette after reload", async () =>
        !(await evaluate("globalThis.beforePaletteReload")) && (await palette()).every((value) => value === "forest") &&
        (await text("#status")).includes("Choose a local binary"));
    await selectPalette("modern");
    const installKeyboardObserver = () => evaluate(`(() => {
        const observe = (event) => {
            if (!globalThis.keyboardEventsForTest) return;
            const entry = {
                type: event.type, key: event.key, code: event.code, isTrusted: event.isTrusted,
                modifiers: Number(event.altKey) | Number(event.ctrlKey) * 2
                    | Number(event.metaKey) * 4 | Number(event.shiftKey) * 8,
            };
            globalThis.keyboardEventsForTest.push(entry);
            // A capture-listener microtask can precede later event listeners.
            // Observe cancellation in the next task, after the whole dispatch.
            setTimeout(() => { entry.defaultPrevented = event.defaultPrevented; }, 0);
        };
        document.addEventListener("keydown", observe, true);
        document.addEventListener("keyup", observe, true);
    })()`);
    await installKeyboardObserver();

    const waitActions = () => poll("the searchable browser commands", () => evaluate(`
        !document.querySelector("#popup").hidden &&
        document.querySelector("#dialog-title").textContent === "Commands" &&
        document.activeElement === document.querySelector("#action-search")
    `));
    const openActions = async (modifiers = 4) => {
        assert.equal((await cdpKey("k", "KeyK", modifiers)).defaultPrevented, true);
        await waitActions();
    };
    const searchActions = async (query) => {
        await evaluate(`(() => {
            const field = document.querySelector("#action-search");
            field.focus();
            field.select();
        })()`);
        await cdpKey("Backspace", "Backspace");
        if (query) await cdp("Input.insertText", { text: query });
        assert.equal(await evaluate('document.querySelector("#action-search").value'), query);
    };
    const actionButton = (id) => `#action-results button[data-action-id="${id}"]`;
    const runAction = async (id) => {
        await openActions();
        assert.equal(await evaluate(`document.querySelector(${JSON.stringify(actionButton(id))}).disabled`), false);
        await click(actionButton(id));
    };
    const menuAction = (id) => `#application-dropdown-menu [role="menuitem"][data-context-action="${id}"]`;
    const menuVisible = (id) => evaluate(`(() => {
        const menu = document.getElementById(${JSON.stringify(id)});
        return Boolean(menu && !menu.hidden && menu.getClientRects().length);
    })()`);
    const openApplicationMenu = async (group) => {
        const selector = `#application-menu [data-menu-group="${group}"]`;
        await poll(`the ${group} application menu`, () => evaluate(`(() => {
            const trigger = document.querySelector(${JSON.stringify(selector)});
            const menu = document.getElementById("application-dropdown-menu");
            const open = Boolean(trigger && menu && !menu.hidden && menu.getClientRects().length
                && trigger.getAttribute("aria-expanded") === "true"
                && menu.dataset.menuTitle === ${JSON.stringify(`${group} menu`)});
            if (!open && trigger && !trigger.closest("[inert]")) trigger.click();
            return open;
        })()`), 30_000).catch(async (error) => {
            throw new Error(`${error.message}: ${JSON.stringify(await evaluate(`(() => {
                const trigger = document.querySelector(${JSON.stringify(selector)});
                const menu = document.getElementById("application-dropdown-menu");
                return {
                    trigger: Boolean(trigger),
                    inert: Boolean(trigger?.closest("[inert]")),
                    expanded: trigger?.getAttribute("aria-expanded"),
                    hidden: menu?.hidden,
                    title: menu?.dataset.menuTitle,
                    popup: document.querySelector("#dialog-title")?.textContent,
                    status: document.querySelector("#status")?.textContent,
                    position: document.querySelector("#position")?.textContent,
                };
            })()`))}`);
        });
    };
    const runMenuAction = async (group, id) => {
        await openApplicationMenu(group);
        assert.equal(await evaluate(`document.querySelector(${JSON.stringify(menuAction(id))}).getAttribute("aria-disabled")`), "false");
        await click(menuAction(id));
    };
    const waitEditExit = () => poll("the closed edit transaction", () => evaluate(`
        !keyboardFrameForTest.frame.editing && !keyboardFrameForTest.frame.dirty &&
        document.querySelector("#popup").hidden
    `));
    // The worker discards after the click returns. Without the wait, the next
    // step can still see the edits.
    const discardEdits = async () => {
        await runMenuAction("Edit", "edit.discard");
        await waitEditExit();
        await poll("the position without edits", async () =>
            !(await text("#position")).includes("EDITMODE"));
    };
    const assertInactiveSearch = async (query, id, enabled, group = "All") => {
        const before = [await text("#position"), await text("#viewport .row")];
        await openActions();
        if (group !== "All") await click(`[data-action-group="${group}"]`);
        await searchActions(query);
        assert.equal(await evaluate(`document.querySelector(${JSON.stringify(actionButton(id))}).disabled`), !enabled);
        await cdpKey("Enter", "Enter", 0, "\r");
        assert.equal(await evaluate('document.querySelector("#popup").hidden'), false);
        assert.equal(await text("#dialog-title"), "Commands");
        assert.deepEqual([await text("#position"), await text("#viewport .row")], before);
        await cdpKey("Escape", "Escape");
    };
    const assertBrowserReserved = async () => {
        // Never send browser close/reload shortcuts as trusted input to the
        // live test page. This is an explicit routing/cancellation guard test.
        const result = await evaluate(`(() => {
            const terminal = document.querySelector("#terminal");
            terminal.focus();
            const before = document.querySelector("#position").textContent;
            const sent = [];
            const post = Worker.prototype.postMessage;
            Worker.prototype.postMessage = function(message, ...options) {
                sent.push(message.kind);
                return Reflect.apply(post, this, [message, ...options]);
            };
            const accepted = [];
            try {
                for (const key of ["w", "n", "t", "h", "r", "u"]) {
                    accepted.push(terminal.dispatchEvent(new KeyboardEvent("keydown", {
                        key, code: "Key" + key.toUpperCase(),
                        ctrlKey: true, bubbles: true, cancelable: true,
                    })));
                    terminal.dispatchEvent(new KeyboardEvent("keyup", { key, bubbles: true }));
                }
            } finally { Worker.prototype.postMessage = post; }
            return { accepted, sent, before, after: document.querySelector("#position").textContent,
                closed: document.querySelector("#popup").hidden };
        })()`);
        assert(result.accepted.every(Boolean), JSON.stringify(result));
        assert.deepEqual(result.sent, [], JSON.stringify(result));
        assert.equal(result.before, result.after);
        assert.equal(result.closed, true);
    };

    await poll("the default hidden function bar and visible Commands entry", () => evaluate(`
        document.body.dataset.workspaceMode === "browser" &&
        !document.querySelector("#shell-commands").disabled
    `));
    assert.equal(await evaluate('getComputedStyle(document.querySelector("#keys")).display'), "none");
    assert.deepEqual(await evaluate('[...document.querySelectorAll("#application-menu [data-menu-group]")].map((item) => item.textContent.trim())'),
        ["File", "Edit", "View", "Navigate", "Analyze", "Tools"]);
    assert.equal(await text("#shell-workspace-mode span"), "Function keys");
    await openApplicationMenu("File");
    assert.equal(await evaluate(`document.querySelector(${JSON.stringify(menuAction("file.browse"))}).getAttribute("aria-disabled")`), "false");
    assert.equal(await evaluate(`document.querySelector(${JSON.stringify(menuAction("file.save-copy"))}).getAttribute("aria-disabled")`), "true");
    await cdpKey("Escape", "Escape");
    assert.equal(await menuVisible("application-dropdown-menu"), false);
    await click("#shell-commands");
    await waitActions();
    await searchActions("undo");
    assert.equal(await evaluate(`document.querySelector(${JSON.stringify(actionButton("edit.undo"))}).disabled`), true);
    assert((await text(`${actionButton("edit.undo")} .action-unavailable`)).trim().length > 0);
    // Words of the shared command catalog that the browser's own labels do not have.
    for (const [query, id] of [["step back", "edit.undo"], ["wipe", "block.fill"], ["annotations labels", "annotations.open"]]) {
        await searchActions(query);
        assert.equal(await evaluate('document.querySelector("#action-results [data-action-id]").dataset.actionId'), id, query);
    }
    await searchActions("no-such-hiewbie-action-7462");
    assert.match(await text("#action-results"), /No matching actions/);
    assert.equal(await evaluate('document.querySelectorAll("#action-results [data-action-id]").length'), 0);
    await searchActions("");
    const firstAvailableAction = await evaluate(
        'document.querySelector("#action-results button[data-action-id]:not(:disabled)").dataset.actionId');
    await cdpKey("ArrowDown", "ArrowDown");
    assert.equal(await evaluate("document.activeElement.dataset.actionId"), firstAvailableAction);
    await cdpKey("ArrowUp", "ArrowUp");
    assert.equal(await evaluate("document.activeElement.id"), "action-search");
    await cdpKey("Escape", "Escape");
    assert.equal(await evaluate('document.querySelector("#popup").hidden'), true);

    const cpuFixture = join(directory, "x87.bin");
    // x87 rows, then PACIASP as the fourth A64 word.
    const cpuBytes = Buffer.from("DFC3DDC9D930EB00C3DAC1DF3F2303D5", "hex");
    await writeFile(cpuFixture, cpuBytes);
    await selectFile("#file", cpuFixture);
    const bookmarkPanel = async () => {
        await runMenuAction("Navigate", "bookmark.open");
        await poll("the bookmark slots", async () =>
            (await text("#dialog-title")) === "Bookmarks");
        return evaluate(`Array.from(document.querySelector('select[aria-label="Bookmarks in the current view"]')
            .options, option => option.textContent)`);
    };
    const bookmarkAction = async (label, slot) => {
        if (slot !== undefined) {
            await evaluate(`document.querySelector('select[aria-label="Bookmarks in the current view"]').value = "${slot}"`);
        }
        await clickFormButton(label);
        await poll("closed bookmark selector", () => evaluate('document.querySelector("#popup").hidden'));
    };
    await mode("Hex");
    await goto("2");
    await bookmarkPanel();
    await bookmarkAction("Store in next slot");
    await goto("7");
    const savedSlots = await bookmarkPanel();
    assert.equal(savedSlots[0], "1 current");
    assert.equal(savedSlots[1], "2 empty");
    await bookmarkAction("Delete selected", 2);
    await waitPosition("0000000000000007");
    assert.deepEqual(await bookmarkPanel(), savedSlots, "deleting an empty slot must keep the current bookmark");
    await bookmarkAction("Store in next slot");
    await mode("Decode");
    await goto("4");
    assert.equal((await bookmarkPanel())[0], "1 empty");
    await bookmarkAction("Store in next slot");
    await mode("Hex");
    assert.deepEqual((await bookmarkPanel()).slice(0, 2), ["1 stored", "2 current"]);
    await bookmarkAction("Delete selected", 2);
    assert.deepEqual((await bookmarkPanel()).slice(0, 2), ["1 stored", "2 empty"]);
    await bookmarkAction("Go", 1);
    await waitPosition("0000000000000002");
    await mode("Decode");
    assert.equal((await bookmarkPanel())[0], "1 current");
    await bookmarkAction("Go", 1);
    await waitPosition("0000000000000004");
    await bookmarkPanel();
    await bookmarkAction("Clear all views");
    await goto("0");
    assert.deepEqual(await readFile(cpuFixture), cpuBytes);
    console.log("PASS: Chromium preserved the active bookmark when deleting an empty slot.");

    await runNamed("analysis.set-architecture", '{"mode":"x86-16"}');
    await mode("Decode");
    await click("#shell-analysis");
    await poll("x86 CPU profile picker", async () =>
        (await text(".analysis-summary")).includes("x86-16"));
    await evaluate(`(() => {
        const profile = document.querySelector('select[aria-label="CPU profile"]');
        profile.value = "intel-x87";
        profile.dispatchEvent(new Event("change"));
    })()`);
    await poll("selected CPU profile", async () =>
        (await text(".analysis-summary")).includes("x86-16 intel-x87"));
    await dismissPanels();
    await poll("qualified x87 aliases", async () => {
        const viewport = await text("#viewport");
        return viewport.includes("ffreep st(3) ; Intel free + pop")
            && viewport.includes("fxch st(1) ; Intel reserved alias");
    });
    await runNamed("analysis.set-cpu-profile", '{"profile":"intel-90672"}');
    await poll("model-specific x87 store", async () => {
        const viewport = await text("#viewport");
        return viewport.includes("db 0xdf, 0xc3 ; reserved x87")
            && viewport.includes(" ; real/v86 FDP risk") && !viewport.includes("ffreep");
    });
    await runNamed("analysis.set-cpu-profile", '{"profile":"amd-800f12"}');
    await poll("AMD 1049 note", async () => {
        const viewport = await text("#viewport");
        return viewport.includes("db 0xdf, 0xc3 ; AMD reserved x87")
            && viewport.includes(" ; FCOMI/FCMOV risk") && !viewport.includes("FDP risk");
    });
    await runNamed("analysis.set-cpu-profile", '{"profile":"amd-f17-m31-s0"}');
    await poll("unaffected AMD signature", async () => {
        const viewport = await text("#viewport");
        return viewport.includes("AMD reserved x87") && !viewport.includes("FCMOV risk");
    });
    await click("#shell-analysis");
    await poll("signature outside the picker", async () => await evaluate(`(() => {
        const profile = document.querySelector('select[aria-label="CPU profile"]');
        return profile?.value === "amd-830f10"
            && profile.selectedOptions[0].textContent === "AMD 830F10";
    })()`));
    await dismissPanels();
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await runNamed("analysis.set-cpu-profile", '{"profile":"cortex-a53-r0p4"}');
    await poll("Cortex-A53 PAuth hint note", async () =>
        (await text("#viewport")).includes("paciasp ; NOP without PAuth"));
    await resizePage(360, 640);
    await poll("narrow Arm row", async () => {
        const viewport = await text("#viewport");
        return viewport.includes("3F2303D5") && viewport.includes("paciasp");
    });
    await restorePage();
    await runNamed("analysis.set-cpu-profile", '{"profile":"cortex-a53-r0p1"}');
    await click("#shell-analysis");
    await poll("core revision outside the picker", async () => await evaluate(`(() => {
        const profile = document.querySelector('select[aria-label="CPU profile"]');
        return profile?.value === "cortex-a53-r0p1"
            && profile.selectedOptions[0].textContent === "Cortex-A53 r0p1";
    })()`));
    await evaluate(`(() => {
        const profile = document.querySelector('select[aria-label="CPU profile"]');
        profile.value = "cortex-a710-r2p1";
        profile.dispatchEvent(new Event("change"));
    })()`);
    await poll("selected Arm core", async () =>
        (await text(".analysis-summary")).includes("cortex-a710-r2p1"));
    await dismissPanels();
    await poll("Cortex-A710 implements PAuth", async () => {
        const viewport = await text("#viewport");
        return viewport.includes("paciasp") && !viewport.includes("NOP without PAuth");
    });
    await runNamed("analysis.set-architecture", '{"mode":"x86-16"}');
    await runNamed("analysis.set-cpu-profile", '{"profile":null}');
    await poll("default x87 profile", async () => {
        const viewport = await text("#viewport");
        return viewport.includes("ffreep") && !viewport.includes("FDP risk");
    });
    assert.deepEqual(await readFile(cpuFixture), cpuBytes);
    console.log("PASS: Chromium selected Intel, AMD and Arm core CPU profiles and rendered x87 aliases, reserved bytes, the conditional FDP and FCMOV notes and the Cortex-A53 PAuth hint note, including a narrow page.");

    const keyboardFixture = join(directory, "keyboard.bin");
    const keyboardOriginal = Buffer.from("ABCDEF");
    await writeFile(keyboardFixture, keyboardOriginal);
    await evaluate(`(() => {
        const post = Worker.prototype.postMessage;
        Worker.prototype.postMessage = function(message, ...options) {
            if (message?.kind === "open" && message.file?.name === "keyboard.bin") {
                this.addEventListener("message", ({ data }) => {
                    if (data.kind === "frame") globalThis.keyboardFrameForTest = data;
                });
                Worker.prototype.postMessage = post;
            }
            return Reflect.apply(post, this, [message, ...options]);
        };
    })()`);
    await selectFile("#file", keyboardFixture);
    await waitRenderedViewport("keyboardFrameForTest", null, "the initial rendered keyboard fixture");
    assert((await text("#position")).includes(" Text "));
    assert((await text("#position")).includes("0000000000000000"));
    await mode("Hex");
    const beforeInspector = await renderedViewport("keyboardFrameForTest");
    await resizePage(2240, 900);
    await waitRenderedViewport("keyboardFrameForTest", beforeInspector, "the wide Hex editor");
    const inspectorRow = await text("#viewport .row");
    assert(await evaluate('document.querySelector("#inspector").hidden'));
    await runMenuAction("View", "view.toggle-inspector");
    await poll("the Inspector beside the original Hex row", () => evaluate(`
        !document.querySelector("#inspector").hidden &&
        document.querySelector("#inspector").textContent.includes("At cursor") &&
        document.querySelector("#inspector").getBoundingClientRect().left >=
            document.querySelector("#viewport .row span:last-child").getBoundingClientRect().right
    `));
    assert.equal(await text("#viewport .row"), inspectorRow);
    for (const width of [900, 2240]) {
        const previous = await renderedViewport("keyboardFrameForTest");
        await resizePage(width, 900);
        await waitRenderedViewport("keyboardFrameForTest", previous, "the resized Inspector");
        assert.equal(await evaluate('document.querySelector("#inspector").hidden'), width === 900);
        assert((await text("#position")).includes("0000000000000000"));
    }
    await runMenuAction("View", "view.toggle-inspector");
    await poll("the hidden Inspector", () => evaluate('document.querySelector("#inspector").hidden'));
    assert.equal(await text("#viewport .row"), inspectorRow);
    for (const width of [1024, 1440]) {
        const previous = await renderedViewport("keyboardFrameForTest");
        await resizePage(width, 900);
        await waitRenderedViewport("keyboardFrameForTest", previous, `the rendered ${width}-pixel desktop`);
        for (const visible of [true, false]) {
            const beforeBar = await renderedViewport("keyboardFrameForTest");
            await click("#shell-workspace-mode");
            await poll(`the ${visible ? "shown" : "hidden"} function bar at desktop width ${width}`, () => evaluate(`
                document.querySelector("#shell-workspace-mode").getAttribute("aria-pressed") === ${JSON.stringify(String(visible))} &&
                (getComputedStyle(document.querySelector("#keys")).display !== "none") === ${visible}
            `));
            await waitRenderedViewport("keyboardFrameForTest", beforeBar, "the rendered function-bar layout");
            const layout = await evaluate(`(() => {
                const bar = document.querySelector("#keys");
                return {
                    labels: [...bar.querySelectorAll("button")].map((item) => item.getAttribute("aria-label").split(" ")[0]),
                    contained: [...bar.querySelectorAll("button")].every((item) => {
                        const rect = item.getBoundingClientRect();
                        return rect.width > 0 && rect.left >= 0 && rect.right <= innerWidth && rect.bottom <= innerHeight;
                    }),
                    fits: bar.scrollWidth <= bar.clientWidth + 1,
                    pageFits: document.documentElement.scrollWidth <= innerWidth && document.body.scrollWidth <= innerWidth,
                    menus: document.querySelector("#application-menu").getClientRects().length > 0,
                    toolbar: document.querySelector(".editor-toolbar").getClientRects().length > 0,
                    extensions: !bar.querySelectorAll("button")[10]?.disabled,
                };
            })()`);
            assert.deepEqual(layout.labels, Array.from({ length: 12 }, (_, index) => `F${index + 1}`));
            assert(layout.pageFits && layout.menus && layout.toolbar, JSON.stringify(layout));
            if (visible) assert(layout.contained && layout.fits && layout.extensions, JSON.stringify(layout));
            if (width === 1024) {
                await evaluate('document.querySelector("#terminal").focus()');
                assert.equal((await cdpKey("F5", "F5")).defaultPrevented, true);
                await poll("F5 opens Goto independently of the function bar", async () => (await text("#dialog-title")) === "Goto");
                await cdpKey("Escape", "Escape");
                assert.equal((await cdpKey("k", "KeyK", 2)).defaultPrevented, true);
                await poll("Ctrl+K opens Calculator independently of the function bar", async () => (await text("#dialog-title")) === "Calculator");
                await cdpKey("Escape", "Escape");
                await runMenuAction("Navigate", "navigate.open-goto");
                await poll("Navigate menu uses the same Goto", async () => (await text("#dialog-title")) === "Goto");
                await cdpKey("Escape", "Escape");
            }
        }
    }
    const beforeDesktopRestore = await renderedViewport("keyboardFrameForTest");
    await restorePage();
    await waitRenderedViewport("keyboardFrameForTest", beforeDesktopRestore, "the exact restored desktop WASM frame");
    console.log("PASS: Chromium kept all six application menus and the toolbar visible, fit F1–F12 at desktop widths 1024/1440, and routed F5/Ctrl+K identically with the bar hidden or shown.");
    const keyboardOriginalRow = await text("#viewport .row");
    const checkCatalog = async (blocked, enabled) => {
        await selectCommand(blocked[0]);
        for (const id of [...blocked, ...enabled]) {
            const result = await evaluate(`(() => {
                const form = document.querySelector("#dialog-form");
                const choice = form.querySelector("select");
                choice.value = ${JSON.stringify(id)};
                choice.dispatchEvent(new Event("change"));
                const alert = form.querySelector('[role="alert"]');
                const run = form.querySelector('button[type="submit"]');
                if (run.disabled) form.requestSubmit();
                return [choice.value, run.disabled, !alert.hidden && Boolean(alert.textContent),
                    !document.querySelector("#popup").hidden];
            })()`);
            const disabled = blocked.includes(id);
            assert.deepEqual(result, [id, disabled, disabled, true], id);
        }
        await key("Escape");
        assert.equal(await text("#dialog-title"), "Help");
        await key("Escape");
        await poll("the dismissed catalog", () => evaluate('document.querySelector("#popup").hidden'));
    };
    const viewCommands = ["macro.open", "search.open", "search.repeat", "search.reverse-direction",
        "search.different-byte", "analysis.open-header", "analysis.choose-profile",
        "analysis.cycle-x86-width", "navigate.offset-table", "view.open-display-base",
        "block.import", "navigate.copy-address"];
    await checkCatalog(["file.save-copy", "block.export", "macro.record",
        "text.choose-table", "block.print", "file.save-state"], [...viewCommands, "file.information"]);

    await assertBrowserReserved();
    await assertInactiveSearch("Undo", "edit.undo", false);
    await evaluate('document.querySelector("#shell-palette").focus()');
    await openActions();
    await searchActions("Begin editing");
    assert.equal(await evaluate(`document.querySelector(${JSON.stringify(actionButton("edit.begin"))}).disabled`), false);
    await cdpKey("Enter", "Enter", 0, "\r");
    await poll("browser action begins editing", async () => (await text("#position")).includes("EDITMODE"));
    await checkCatalog([...viewCommands, "block.export", "file.save", "file.save-copy"], ["edit.open-integer", "file.information"]);
    assert.equal(await text("#viewport .row"), keyboardOriginalRow);
    await evaluate('document.querySelector("#terminal").focus()');
    await cdpKey("5", "Digit5", 0, "5");
    await cdpKey("a", "KeyA", 0, "a");
    await waitPosition("0000000000000001");
    const keyboardEditedRow = await text("#viewport .row");
    await checkCatalog(["macro.open"], ["file.save", "file.save-copy"]);
    assert.equal(await text("#viewport .row"), keyboardEditedRow);
    await evaluate('document.querySelector("#terminal").focus()');
    console.log("PASS: Chromium kept unavailable commands in the catalog with a reason and enabled downloads only for changed bytes.");
    assert.match(keyboardEditedRow, /5A[ -]42[ -]43[ -]44[ -]45[ -]46/);
    await cdpKey("z", "KeyZ", 4);
    await poll("Command undo restores the low nibble", async () => /51[ -]42[ -]43[ -]44[ -]45[ -]46/.test(await text("#viewport .row")));
    await cdpKey("z", "KeyZ", 4);
    await poll("Command undo clears the edit", async () => !(await text("#position")).includes("*"));
    assert.equal(await text("#viewport .row"), keyboardOriginalRow);
    await cdpKey("Z", "KeyZ", 12);
    await poll("Command Shift redo restores the high nibble", async () => /51[ -]42[ -]43[ -]44[ -]45[ -]46/.test(await text("#viewport .row")));
    await cdpKey("Z", "KeyZ", 12);
    await poll("Command Shift redo restores the byte", async () => (await text("#viewport .row")) === keyboardEditedRow);
    for (const [query, expected] of [["Undo", /51[ -]42[ -]43[ -]44[ -]45[ -]46/], ["Redo", /5A[ -]42[ -]43[ -]44[ -]45[ -]46/]]) {
        await openActions();
        await searchActions(query);
        await cdpKey("Enter", "Enter", 0, "\r");
        await poll(`the searched ${query} action`, async () =>
            await evaluate('document.querySelector("#popup").hidden') && expected.test(await text("#viewport .row")));
    }
    await assertBrowserReserved();
    await assertInactiveSearch("return", "navigate.return", false);
    await assertInactiveSearch("return", "edit.discard", true, "Edit");
    assert.equal((await cdpKey("Escape", "Escape")).defaultPrevented, true);
    await waitEditExit();
    assert.equal(await text("#viewport .row"), keyboardOriginalRow);
    await goto("0");
    await cdpKey("F3", "F3");
    await poll("the edit transaction for interface preferences", () => evaluate('keyboardFrameForTest.frame.editing'));
    await cdpKey("5", "Digit5", 0, "5");
    await cdpKey("a", "KeyA", 0, "a");
    await waitPosition("0000000000000001");
    const beforeInterfaceSwitch = await evaluate(`({
        position: document.querySelector("#position").textContent,
        row: document.querySelector("#viewport .row").textContent,
        filename: document.querySelector("#filename").textContent,
    })`);
    assert.match(beforeInterfaceSwitch.position, /EDITMODE \*/);
    for (const preference of ["terminal", "browser"]) {
        const beforeBar = await renderedViewport("keyboardFrameForTest");
        await click("#shell-workspace-mode");
        await poll(`the ${preference === "terminal" ? "shown" : "hidden"} function bar preference`, () => evaluate(
            `document.body.dataset.workspaceMode === ${JSON.stringify(preference)}`));
        await waitRenderedViewport("keyboardFrameForTest", beforeBar, "the acknowledged dirty function-bar layout");
        assert.equal(await evaluate('document.querySelector("#application-menu").getClientRects().length > 0'), true);
        assert.equal(await evaluate('document.querySelector(".editor-toolbar").getClientRects().length > 0'), true);
        assert.deepEqual(await evaluate(`({
            position: document.querySelector("#position").textContent,
            row: document.querySelector("#viewport .row").textContent,
            filename: document.querySelector("#filename").textContent,
        })`), beforeInterfaceSwitch);
        assert.deepEqual(await readFile(keyboardFixture), keyboardOriginal);
    }
    console.log("PASS: Chromium discovered browser actions, explained disabled Undo, searched and keyboard-activated exact Undo/Redo, and preserved edits across interface preferences.");

    await runMenuAction("Tools", "browser.native-capabilities");
    await poll("the browser capability diagnostic", async () =>
        (await text("#dialog-title")) === "Browser and native capabilities");
    const capabilityDiagnostic = await text("#dialog-form");
    assert.match(capabilityDiagnostic, /Local regular files: Available/);
    assert.match(capabilityDiagnostic, /Portable extensions: Limited/);
    assert.match(capabilityDiagnostic, /Raw disks and devices: Unavailable/);
    assert(capabilityDiagnostic.includes(legacyHem
        ? "Original HEM DLLs: Limited."
        : "Original HEM DLLs: Unavailable. This package does not include the opt-in original HEM worker."));
    assert.equal(await evaluate(`document.querySelectorAll("#dialog-form .dialog-actions button").length`), 3);
    await cdpKey("Escape", "Escape");
    await poll("the browser capability diagnostic to close", () => evaluate(
        'document.querySelector("#popup").hidden'));
    assert.equal(await text("#position"), beforeInterfaceSwitch.position);
    assert.equal(await text("#viewport .row"), keyboardEditedRow);
    console.log("PASS: Chromium reported raw-device and Windows HEM limits while keeping local-file and portable-extension routes available.");

    for (const [activation, code, character] of [["Enter", "Enter", "\r"], [" ", "Space", " "]]) {
        await openActions();
        await searchActions("Go to offset");
        await evaluate(`document.querySelector(${JSON.stringify(actionButton("navigate.open-goto"))}).focus()`);
        await cdpKey(activation, code, 0, character);
        await poll("native action-button activation opens Goto", async () => (await text("#dialog-title")) === "Goto");
        assert.equal(await text("#position"), beforeInterfaceSwitch.position);
        assert.equal(await text("#viewport .row"), keyboardEditedRow);
        await evaluate('document.querySelector("#dialog-form [type=submit]").focus()');
        for (const [arrow, label] of [
            ["ArrowRight", "Esc"], ["ArrowDown", "Enter"],
            ["ArrowLeft", "Esc"], ["ArrowUp", "Enter"],
        ]) {
            assert.equal((await cdpKey(arrow, arrow)).defaultPrevented, true);
            assert.equal(await evaluate('document.activeElement.textContent'), label);
        }
        if (activation === "Enter") {
            await evaluate(`(() => {
                const field = document.querySelector('#dialog-form input[type="text"]');
                field.value = "";
                field.focus();
            })()`);
            assert.equal((await cdpKey("!", "Digit1", 8, "!")).defaultPrevented, false);
            assert.equal((await cdpKey("x", "KeyQ", 0, "x")).defaultPrevented, false);
            assert.equal(await evaluate('document.querySelector("#dialog-form input").value'), "!x");
            // These verify that the app leaves native text undo/redo alone;
            // Linux Chromium does not qualify macOS's native Command editing.
            assert.equal((await cdpKey("z", "KeyZ", 4)).defaultPrevented, false);
            assert.equal((await cdpKey("Z", "KeyZ", 12)).defaultPrevented, false);
            assert.equal(await evaluate('document.activeElement === document.querySelector("#dialog-form input")'), true);
            assert.equal(await text("#position"), beforeInterfaceSwitch.position);
            assert.equal(await text("#viewport .row"), keyboardEditedRow);
        }
        await cdpKey("Escape", "Escape");
        await poll("the closed browser Goto action", () => evaluate('document.querySelector("#popup").hidden'));
    }
    await cdpKey("s", "KeyS", 4);
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("keyboard.bin.patched", 6), Buffer.from("ZBCDEF"));
    assert.deepEqual(await readFile(keyboardFixture), keyboardOriginal);
    await runAction("edit.discard");
    await poll("the browser discard action restores source bytes", async () =>
        !(await text("#position")).includes("EDITMODE") && (await text("#viewport .row")) === keyboardOriginalRow);
    console.log("PASS: Chromium activated browser action buttons with Enter/Space, left text-field Command shortcuts uncanceled, and downloaded exact Command-saved bytes.");

    const editExitSnapshot = () => evaluate(`(() => {
        const frame = keyboardFrameForTest.frame;
        return { cursor: frame.cursor, mode: frame.mode, generation: frame.generation,
            editing: frame.editing, dirty: frame.dirty, lowNibble: frame.low_nibble,
            ascii: frame.ascii_input, insert: frame.insert_mode, blockMarked: frame.block_marked,
            blockOffset: frame.block_offset, blockLength: frame.block_length,
            position: document.querySelector("#position").textContent,
            rows: [...document.querySelectorAll("#viewport .row")].map((row) => row.textContent) };
    })()`);
    const setExitFunctionBar = async (visible) => {
        if (await evaluate('(getComputedStyle(document.querySelector("#keys")).display !== "none")') === visible) return;
        const previous = await renderedViewport("keyboardFrameForTest");
        await click("#shell-workspace-mode");
        await waitRenderedViewport("keyboardFrameForTest", previous, "the rendered edit-exit function bar");
        assert.equal(await evaluate('getComputedStyle(document.querySelector("#keys")).display !== "none"'), visible);
    };
    const editExitBarVisible = await evaluate('getComputedStyle(document.querySelector("#keys")).display !== "none"');
    for (const visible of [false, true]) {
        await setExitFunctionBar(visible);
        await goto("0");
        await evaluate('document.querySelector("#terminal").focus()');
        assert.equal((await cdpKey("F3", "F3")).defaultPrevented, true);
        await poll("F3 begins a clean Hex transaction", () => evaluate(
            'keyboardFrameForTest.frame.mode === "Hex" && keyboardFrameForTest.frame.editing && !keyboardFrameForTest.frame.dirty'));
        assert.equal((await cdpKey("Escape", "Escape")).defaultPrevented, true);
        await waitEditExit();
        assert.equal(await text("#viewport .row"), keyboardOriginalRow);

        await cdpKey("F3", "F3");
        await poll("the transaction before guarded edit exit", () => evaluate('keyboardFrameForTest.frame.editing'));
        await cdpKey("5", "Digit5", 0, "5");
        await cdpKey("a", "KeyA", 0, "a");
        await waitPosition("0000000000000001");
        assert.equal(await text("#viewport .row"), keyboardEditedRow);
        const changed = await editExitSnapshot();
        assert(changed.editing && changed.dirty);

        await openApplicationMenu("Edit");
        await cdpKey("Escape", "Escape");
        assert.equal(await menuVisible("application-dropdown-menu"), false);
        assert.equal(await evaluate('document.querySelector("#popup").hidden'), true);
        assert.deepEqual(await editExitSnapshot(), changed);
        await cdpKey("F1", "F1");
        await poll("Help before edit exit", async () => (await text("#dialog-title")) === "Help");
        await cdpKey("Escape", "Escape");
        assert.equal(await evaluate('document.querySelector("#popup").hidden'), true);
        assert.deepEqual(await editExitSnapshot(), changed);

        assert.equal((await cdpKey("Escape", "Escape")).defaultPrevented, true);
        await waitEditExit();
        assert.equal(await text("#viewport .row"), keyboardOriginalRow);
        assert.deepEqual(await readFile(keyboardFixture), keyboardOriginal);
    }

    await goto("0");
    await cdpKey("F3", "F3");
    await poll("the edit transaction before undoing to the source", () => evaluate('keyboardFrameForTest.frame.editing'));
    await cdpKey("5", "Digit5", 0, "5");
    await poll("the single edited high nibble", () => evaluate('keyboardFrameForTest.frame.dirty'));
    await cdpKey("z", "KeyZ", 2);
    await poll("undo restores the source before edit exit", () => evaluate(
        'keyboardFrameForTest.frame.editing && !keyboardFrameForTest.frame.dirty'));
    assert.equal(await text("#viewport .row"), keyboardOriginalRow);
    await cdpKey("Escape", "Escape");
    await waitEditExit();
    await cdpKey("F3", "F3");
    await poll("a new transaction after the clean exit", () => evaluate('keyboardFrameForTest.frame.editing'));
    const beforeClosedRedo = await evaluate('keyboardFrameForTest.frameId');
    await cdpKey("y", "KeyY", 2);
    await poll("Redo acknowledges the new transaction", () => evaluate(`keyboardFrameForTest.frameId > ${beforeClosedRedo}`));
    assert.equal(await evaluate('keyboardFrameForTest.frame.dirty'), false);
    assert.equal(await text("#viewport .row"), keyboardOriginalRow);
    await cdpKey("Escape", "Escape");
    await waitEditExit();

    // Same-task synthetic dispatch deliberately keeps the main-thread frame
    // stale until both events have run. The ordinary paths above use trusted
    // Chromium keys; this case verifies ordering at the asynchronous adapter.
    const beginEscapeRace = await evaluate(`(() => {
        document.querySelector("#terminal").focus();
        const frameId = keyboardFrameForTest.frameId;
        const before = keyboardFrameForTest.frame.editing;
        const prevented = [];
        for (const key of ["F3", "Escape"]) {
            const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
            document.activeElement.dispatchEvent(event);
            prevented.push(event.defaultPrevented);
            document.activeElement.dispatchEvent(new KeyboardEvent("keyup", { key, bubbles: true, cancelable: true }));
        }
        return { frameId, before, during: keyboardFrameForTest.frame.editing, prevented };
    })()`);
    assert.equal(beginEscapeRace.before, false);
    assert.equal(beginEscapeRace.during, false);
    assert.deepEqual(beginEscapeRace.prevented, [true, true]);
    await poll("fast F3 then Escape exits after the worker acknowledges begin", () => evaluate(`
        keyboardFrameForTest.frameId > ${beginEscapeRace.frameId} &&
        !keyboardFrameForTest.frame.editing && document.querySelector("#popup").hidden
    `));

    await cdpKey("F3", "F3");
    await poll("the clean transaction before a queued digit", () => evaluate(
        'keyboardFrameForTest.frame.editing && !keyboardFrameForTest.frame.dirty'));
    const digitEscapeRace = await evaluate(`(() => {
        document.querySelector("#terminal").focus();
        const before = keyboardFrameForTest.frame.dirty;
        const prevented = [];
        for (const key of ["5", "Escape"]) {
            const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
            document.activeElement.dispatchEvent(event);
            prevented.push(event.defaultPrevented);
            document.activeElement.dispatchEvent(new KeyboardEvent("keyup", { key, bubbles: true, cancelable: true }));
        }
        return { before, during: keyboardFrameForTest.frame.dirty, prevented };
    })()`);
    assert.equal(digitEscapeRace.before, false);
    assert.equal(digitEscapeRace.during, false);
    assert.deepEqual(digitEscapeRace.prevented, [true, true]);
    await waitEditExit();
    assert.equal(await text("#viewport .row"), keyboardOriginalRow);
    assert.deepEqual(await readFile(keyboardFixture), keyboardOriginal);
    await setExitFunctionBar(editExitBarVisible);
    console.log("PASS: Chromium matched native one-key Escape discard for clean and dirty Hex edits, preserved pending bytes while nested menus/Help were open, cleared closed-transaction redo, and ordered fast begin/digit-to-Escape transitions with either function-bar setting.");

    await goto("0");
    const fastHexInput = await evaluate(`(() => {
        const editor = document.querySelector("#terminal");
        editor.focus();
        // All four events run before this page can receive a new worker frame.
        const prevented = ["F3", "5", "a", "F9"].map((key) => {
            const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
            editor.dispatchEvent(event);
            editor.dispatchEvent(new KeyboardEvent("keyup", { key, bubbles: true }));
            return event.defaultPrevented;
        });
        return { prevented, editing: keyboardFrameForTest.frame.editing };
    })()`);
    assert.deepEqual(fastHexInput, { prevented: [true, true, true, true], editing: false });
    await waitStatus("Modified in this browser session");
    assert(!(await text("#position")).includes("EDITMODE"));
    assert.equal(await text("#viewport .row"), keyboardEditedRow);
    assert(await evaluate('document.querySelector("#download").hidden'));
    await rm(join(downloads, "keyboard.bin.patched"));
    await runMenuAction("File", "file.save-copy");
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("keyboard.bin.patched", 6), Buffer.from("ZBCDEF"));
    assert.deepEqual(await readFile(keyboardFixture), keyboardOriginal);
    // Start from ZBCDEF in the worker and ABCDEF on disk. A failed
    // second F9 must retain both sources and the independent Y edit.
    await goto("2");
    await key("F3");
    await poll("the second edit", () => evaluate("keyboardFrameForTest.frame.editing"));
    await key("5");
    await key("9");
    await waitPosition("0000000000000003");
    const expectedRetry = Buffer.from("ZBYDEF");
    const dirtyRetry = await editExitSnapshot();
    assert(dirtyRetry.editing && dirtyRetry.dirty);
    assert.match(dirtyRetry.rows[0], /5A[ -]42[ -]59[ -]44[ -]45[ -]46/);
    const attachWorkers = (autoAttach) => cdp("Target.setAutoAttach", {
        autoAttach, waitForDebuggerOnStart: false, flatten: true,
    });
    await attachWorkers(true);
    try {
        const sessionId = await poll("the editor worker", () => editorWorkers.size === 1 && [...editorWorkers][0]);
        assert.equal(await evaluate("self.location.href", sessionId), base + "/worker.mjs");
        for (const [failure, expected] of [
            ["cancel", "Browser-session save canceled"],
            ["quota", "Injected F9 quota limit"],
            ["short-blob", "materialized length differs"],
            ["short-file", "materialized length differs"],
        ]) {
            // Faults live in this disposable worker for one constructor call.
            // Neither the packaged worker nor the site's policy is rewritten.
            if (failure === "cancel") {
                await evaluate(`for (const key of ["F9", "Escape"]) {
                    document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
                }`);
            } else {
                await evaluate(`(() => {
                    const failure = ${JSON.stringify(failure)};
                    const name = failure === "short-blob" ? "Blob" : "File";
                    const original = globalThis[name];
                    globalThis[name] = class extends original {
                        constructor(parts, ...args) {
                            globalThis[name] = original;
                            if (failure === "quota") throw new DOMException("Injected F9 quota limit", "QuotaExceededError");
                            super([], ...args);
                        }
                    };
                })()`, sessionId);
                await key("F9");
            }
            const result = await poll(failure + " before F9 adoption", async () => {
                const status = await text("#status");
                return status.includes(expected) || status.includes("Modified in this browser session") ? status : null;
            });
            assert(result.includes(expected), failure + " returned " + result);
            assert.deepEqual(await editExitSnapshot(), dirtyRetry, failure);
            assert(await evaluate('keyboardFrameForTest.frame.session_modified && document.querySelector("#download").hidden'));
            assert.deepEqual(await readFile(keyboardFixture), keyboardOriginal);
        }
    } finally {
        await attachWorkers(false);
    }
    await cdpKey("z", "KeyZ", 4);
    await cdpKey("z", "KeyZ", 4);
    await poll("undo to the prior browser source", async () => (await text("#viewport .row")) === keyboardEditedRow);
    await cdpKey("Z", "KeyZ", 12);
    await cdpKey("Z", "KeyZ", 12);
    await poll("the same pending edit after redo", async () => (await text("#viewport .row")) === dirtyRetry.rows[0]);
    for (const commit of [false, true]) {
        await rm(join(downloads, "keyboard.bin.patched"));
        if (commit) {
            await key("F9");
            await waitStatus("Modified in this browser session");
            assert(!(await text("#position")).includes("EDITMODE"));
            assert(await evaluate('document.querySelector("#download").hidden'));
        }
        await runMenuAction("File", "file.save-copy");
        await waitStatus("Patched copy ready");
        await click("#download");
        assert.deepEqual(await downloadBytes("keyboard.bin.patched", expectedRetry.length), expectedRetry);
        assert.deepEqual(await readFile(keyboardFixture), keyboardOriginal);
    }
    console.log("PASS: Chromium preserved both sources and the dirty transaction across canceled, over-quota and incomplete F9 attempts, then downloaded identical pending and committed bytes.");
    await runMenuAction("File", "file.reload");
    await poll("reload protects the fast Hex save", async () => (await text("#dialog-title")).includes("reload file"));
    await clickFormButton("Discard edits");
    await poll("the original Text session after reload", async () => (await text("#position")).includes(" Text "));
    await mode("Hex");
    assert.equal(await text("#viewport .row"), keyboardOriginalRow);
    console.log("PASS: Chromium queued F3, both Hex digits, and F9 before the edit frame, saved exact bytes in session, and retained the original file.");

    // The existing scenarios use the visible function bar; its preference
    // changes only visibility, never bindings or the transaction's semantics.
    await click("#shell-workspace-mode");
    await poll("function keys shown for legacy scenarios", () => evaluate(
        'document.body.dataset.workspaceMode === "terminal" && getComputedStyle(document.querySelector("#keys")).display !== "none"'));
    await evaluate('document.querySelector("#terminal").focus()');
    const terminalPosition = await text("#position");
    for (const [value, code, modifiers] of [["F4", "F4", 8], ["F3", "F3", 10], ["π", "KeyP", 3]]) {
        assert.equal((await cdpKey(value, code, modifiers)).defaultPrevented, false);
        assert.equal(await evaluate('document.querySelector("#popup").hidden'), true);
        assert.equal(await text("#position"), terminalPosition);
    }
    // CDP has no AltGraph modifier bit. These two explicit adapter-guard
    // signals do not claim native IME or AltGr generation by the host OS.
    for (const properties of [
        { key: "π", code: "KeyP", altKey: true, modifierAltGraph: true },
        { key: "F4", code: "F4", isComposing: true },
    ]) {
        const result = await evaluate(`(() => {
            const event = new KeyboardEvent("keydown", { ...${JSON.stringify(properties)}, bubbles: true, cancelable: true });
            const altGraph = event.getModifierState("AltGraph");
            const accepted = document.querySelector("#terminal").dispatchEvent(event);
            document.querySelector("#terminal").dispatchEvent(new KeyboardEvent("keyup", {
                key: event.key, code: event.code, bubbles: true,
            }));
            return { accepted, altGraph, composing: event.isComposing };
        })()`);
        assert.equal(result.accepted, true);
        assert.equal(properties.modifierAltGraph ? result.altGraph : result.composing, true);
        assert.equal(await evaluate('document.querySelector("#popup").hidden'), true);
        assert.equal(await text("#position"), terminalPosition);
    }
    console.log("PASS: Chromium rejected unsupported modified function keys and Ctrl+Alt fallthrough; explicit adapter guards retained IME and AltGraph input.");

    await runNamed("file.close");
    await poll("the clean workspace after keyboard regressions", async () =>
        (await text("#filename")) === "hiewbie" && !(await text("#position")));

    await poll("the ready welcome screen", () => evaluate(`
        !document.querySelector("#welcome").hidden &&
        !document.querySelector("#shell-sample").disabled &&
        !document.querySelector("#shell-open-welcome").disabled
    `));
    // Before a file is open, the documentation has a link at every width, and
    // no control of the top bar is cut off.
    for (const width of [320, 361, 375, 390, 601, 640, 700, 721, 821, 834, 901, 1101, 1280]) {
        await resizePage(width, 844);
        assert.deepEqual(await evaluate(`(() => {
            const link = document.querySelector("#documentation-link");
            const box = link.getBoundingClientRect();
            return [link.href, link.target, link.rel, box.width > 20 && box.right <= innerWidth,
                document.documentElement.scrollWidth <= innerWidth];
        })()`), ["https://docs.hiewbie.com/", "_blank", "noopener", true, true], `the documentation link at ${width}`);
        assert.deepEqual(await evaluate(`[...document.querySelectorAll(".app-header a, .app-header button, .app-header select")]
            .filter((control) => control.getClientRects().length)
            .filter((control) => {
                const box = control.getBoundingClientRect();
                return box.left < 0 || box.right > innerWidth;
            }).map((control) => control.id || control.className)`), [], `the top bar at ${width}`);
    }
    await restorePage();
    // Capture the real input at the worker boundary. This keeps the expected
    // edited bytes independent of the sample generator and does not ask the
    // editor to export an unchanged transaction, which its core rejects.
    await evaluate(`(() => {
        const post = Worker.prototype.postMessage;
        Worker.prototype.postMessage = function(message, ...options) {
            if (message?.kind === "open" && message.file?.name === "hello-x86_64.elf") {
                globalThis.sampleSourceForTest = message.file;
                globalThis.sampleStartupModeForTest = message.mode;
                this.addEventListener("message", ({ data }) => {
                    if (data.kind === "frame") globalThis.sampleFrameForTest = data;
                });
                Worker.prototype.postMessage = post;
            }
            return Reflect.apply(post, this, [message, ...options]);
        };
    })()`);
    await click("#shell-sample");
    await poll("the local ELF sample in Hex", () => evaluate(`
        document.querySelector("#filename").textContent === "hello-x86_64.elf" &&
        document.querySelector("#position").textContent.includes(" Hex ") &&
        document.querySelector("#welcome").hidden
    `));
    assert.equal(await evaluate("sampleStartupModeForTest"), "hex");
    const sampleOriginal = Buffer.from(await evaluate(`sampleSourceForTest.arrayBuffer()
        .then((bytes) => { delete globalThis.sampleSourceForTest; return [...new Uint8Array(bytes)]; })`));
    assert.equal(sampleOriginal.length, 512);
    assert.deepEqual(sampleOriginal.subarray(0, 4), Buffer.from([0x7f, 0x45, 0x4c, 0x46]));
    assert.equal(sampleOriginal.readBigUInt64LE(24), 0x400100n);
    const sampleRow = await text("#viewport .row");
    assert.match(sampleRow, /7F 45 4C 46/);
    const samplePosition = await text("#position");
    for (const [name, background] of [["classic", "rgb(0, 0, 170)"],
        ["forest", "rgb(24, 37, 34)"], ["modern", "rgb(16, 25, 26)"]]) {
        await selectPalette(name);
        assert.deepEqual(await palette(), [name, name]);
        assert.equal(await evaluate('getComputedStyle(document.querySelector("#editor-stage")).backgroundColor'), background);
        assert.equal(await text("#viewport .row"), sampleRow);
        assert.equal(await text("#position"), samplePosition);
        if (name === "forest") {
            assert.deepEqual(await evaluate(`[
                getComputedStyle(document.querySelector("#title")).backgroundColor,
                getComputedStyle(document.querySelector("#status")).color,
                getComputedStyle(document.querySelector("#viewport .selected")).backgroundColor,
            ]`), ["rgb(41, 71, 63)", "rgb(204, 226, 206)", "rgb(43, 60, 43)"]);
        }
    }
    await click("#shell-analysis");
    await poll("the sample ELF inspection", async () =>
        (await text("#dialog-title")) === "Executable inspection" &&
        (await text("#dialog-form")).includes("ELF64"));
    const modalGeometry = async () => {
        const state = await evaluate(`(() => {
            const rect = (element) => {
                const box = element.getBoundingClientRect();
                return { top: box.top, right: box.right, bottom: box.bottom, left: box.left,
                    width: box.width, height: box.height };
            };
            const content = document.querySelector("#dialog-form > .dialog-content");
            const actions = document.querySelector("#dialog-form > .dialog-actions");
            return { width: innerWidth, height: innerHeight, popup: rect(document.querySelector("#popup")),
                title: rect(document.querySelector("#dialog-title")), content: rect(content),
                actions: rect(actions), scrollTop: content.scrollTop,
                scrollHeight: content.scrollHeight, clientHeight: content.clientHeight,
                buttons: [...actions.querySelectorAll("button")].filter((button) => !button.hidden)
                    .map((button) => ({ label: button.textContent, ...rect(button) })) };
        })()`);
        assert(state.popup.left >= 0 && state.popup.top >= 0
            && state.popup.right <= state.width + 1 && state.popup.bottom <= state.height + 1, JSON.stringify(state));
        assert(state.content.height > 0 && state.content.bottom <= state.actions.top + 1, JSON.stringify(state));
        assert(state.title.top >= state.popup.top && state.title.bottom <= state.content.top + 1, JSON.stringify(state));
        assert(state.buttons.length > 0, JSON.stringify(state));
        for (const button of state.buttons) {
            assert(button.width > 0 && button.height > 0
                && button.left >= state.popup.left && button.right <= state.popup.right + 1
                && button.top >= state.actions.top && button.bottom <= state.popup.bottom + 1, JSON.stringify({ button, state }));
        }
        return state;
    };
    const modalClickAt = async (point) => {
        await cdp("Input.dispatchMouseEvent", { type: "mousePressed", ...point, button: "left", buttons: 1, clickCount: 1 });
        await cdp("Input.dispatchMouseEvent", { type: "mouseReleased", ...point, button: "left", buttons: 0, clickCount: 1 });
    };
    const modalBackdropClick = async () => {
        const point = await evaluate(`(() => {
            const box = document.querySelector("#sidebar-sample").getBoundingClientRect();
            const point = { x: box.left + box.width / 2, y: box.top + box.height / 2 };
            return { ...point, target: document.elementFromPoint(point.x, point.y)?.id };
        })()`);
        assert.equal(point.target, "dialog-backdrop", JSON.stringify(point));
        await modalClickAt({ x: point.x, y: point.y });
    };
    const sampleModalPosition = await text("#position");
    // Reduced desktop CSS viewports exercise the space available at high
    // browser zoom without claiming native browser/OS zoom-key delivery.
    for (const [width, height] of [[1280, 420], [1024, 300]]) {
        const previous = await renderedViewport("sampleFrameForTest");
        await resizePage(width, height);
        await waitRenderedViewport("sampleFrameForTest", previous, "the resized desktop beneath an open modal");
        // Start each gesture at the top after resize. Allow the renderer to
        // commit the new hit-test geometry before sending compositor input.
        await evaluate(`new Promise((resolve) => {
            document.querySelector("#dialog-form > .dialog-content").scrollTop = 0;
            requestAnimationFrame(() => requestAnimationFrame(() => resolve(true)));
        })`);
        const beforeScroll = await modalGeometry();
        assert(beforeScroll.scrollHeight > beforeScroll.clientHeight, JSON.stringify(beforeScroll));
        assert.equal(beforeScroll.scrollTop, 0, JSON.stringify(beforeScroll));
        // Target integer coordinates inside the pane's padding. A complete
        // mouse gesture provides its own scroll begin and end after resize.
        const wheelPoint = {
            x: Math.floor(beforeScroll.content.left) + 2,
            y: Math.floor(beforeScroll.content.top) + 2,
        };
        assert(await evaluate(`document.elementFromPoint(${wheelPoint.x}, ${wheelPoint.y})
            === document.querySelector("#dialog-form > .dialog-content")`));
        await cdp("Input.synthesizeScrollGesture", { ...wheelPoint,
            yDistance: -150, speed: 800, gestureSourceType: "mouse", preventFling: true });
        await poll(`internal modal scrolling at ${width}×${height}`, () => evaluate(
            `document.querySelector("#dialog-form > .dialog-content").scrollTop > ${beforeScroll.scrollTop}`));
        const afterScroll = await modalGeometry();
        assert(Math.abs(afterScroll.actions.top - beforeScroll.actions.top) <= 1, JSON.stringify({ beforeScroll, afterScroll }));
        assert(Math.abs(afterScroll.title.top - beforeScroll.title.top) <= 1, JSON.stringify({ beforeScroll, afterScroll }));
        const remembered = await evaluate(`(() => {
            const records = document.querySelector('select[aria-label="Executable records"]');
            records.focus({ preventScroll: true });
            return { record: records.value, scrollTop: document.querySelector(".dialog-content").scrollTop };
        })()`);
        await cdpKey("F1", "F1");
        await poll("Help over the bounded inspection", async () => (await text("#dialog-title")) === "Help");
        await modalGeometry();
        await cdpKey("Escape", "Escape");
        await poll("inspection restored with its internal scroll", async () => (await text("#dialog-title")) === "Executable inspection");
        assert.deepEqual(await evaluate(`(() => {
            const records = document.querySelector('select[aria-label="Executable records"]');
            return { record: records.value, scrollTop: document.querySelector(".dialog-content").scrollTop,
                focused: document.activeElement === records };
        })()`), { ...remembered, focused: true });
        assert.equal(await text("#position"), sampleModalPosition);
    }
    const beforeModalRestore = await renderedViewport("sampleFrameForTest");
    await restorePage();
    await waitRenderedViewport("sampleFrameForTest", beforeModalRestore, "the restored desktop after modal geometry checks");
    await evaluate(`(() => {
        globalThis.modalUnderlyingClicksForTest = 0;
        document.querySelector("#sidebar-sample").addEventListener("click", () => { modalUnderlyingClicksForTest++; });
    })()`);
    await modalBackdropClick();
    await poll("read-only inspection dismissed by its backdrop", () => evaluate('document.querySelector("#popup").hidden'));
    assert.equal(await evaluate("modalUnderlyingClicksForTest"), 0);
    assert.equal(await text("#position"), sampleModalPosition);
    assert.equal(await text("#filename"), "hello-x86_64.elf");
    console.log("PASS: Chromium bounded long modals at reduced desktop CSS heights, kept their actions visible during internal scroll, restored nested Help focus/scroll, and dismissed read-only inspection without activating the covered workspace.");
    await click('[data-shell-mode="decode"]');
    await poll("the sample Code toolbar", async () =>
        (await text("#position")).includes(" Decode x86-64 "));
    await click('[data-shell-mode="hex"]');
    await poll("the sample Hex toolbar", async () => (await text("#position")).includes(" Hex "));
    await click("#shell-edit");
    await poll("the sample edit transaction", async () => (await text("#position")).includes("EDITMODE"));
    await key("7");
    await key("e");
    await waitPosition("0000000000000001");
    const sampleDirtyModalState = [await text("#position"), await text("#viewport .row")];
    await runMenuAction("Navigate", "navigate.open-goto");
    await poll("Goto over the sample's pending byte edit", async () => (await text("#dialog-title")) === "Goto");
    await cdp("Input.insertText", { text: "00000100" });
    await evaluate(`(() => {
        const field = document.querySelector("#dialog-form input");
        field.focus();
        field.setSelectionRange(2, 6, "backward");
    })()`);
    const modalDraftState = () => evaluate(`(() => {
        const field = document.querySelector("#dialog-form input");
        return [field.value, field.selectionStart, field.selectionEnd, field.selectionDirection,
            document.activeElement === field];
    })()`);
    const sampleGotoDraft = await modalDraftState();
    assert.deepEqual(sampleGotoDraft, ["00000100", 2, 6, "backward", true]);
    await cdpKey("F1", "F1");
    await poll("Help over the changed Goto draft", async () => (await text("#dialog-title")) === "Help");
    const helpContext = () => evaluate('[...document.querySelectorAll("#dialog-form .context-help > *")].map(node => node.textContent)');
    const promptKeys = () => evaluate('Array.from(document.querySelectorAll("#keys button"), ' +
        'button => [button.ariaLabel.trim(), button.disabled]).filter(([label]) => label.includes(" "))');
    const checkPrompt = async (name) => {
        assert.deepEqual(await helpContext(), [
            "Current context: " + name, "F1 Help — available", "Esc returns to " + name + ".",
        ]);
        assert.deepEqual(await promptKeys(), []);
    };
    await checkPrompt("Goto");
    // Enter on the link of a topic must not reach the editor or its dialogs.
    const followDocumentation = async (address) => {
        await evaluate(`(() => {
            const link = document.querySelector("#dialog-form .documentation-topic");
            globalThis.followedForTest = null;
            addEventListener("click", (event) => {
                globalThis.followedForTest = [event.target.href, event.target.target, event.target.rel, event.defaultPrevented];
                event.preventDefault();
            }, { once: true });
            link.focus();
        })()`);
        await cdpKey("Enter", "Enter", undefined, "\r");
        assert.deepEqual(await evaluate("globalThis.followedForTest"), [address, "_blank", "noopener", false]);
        assert.equal(await text("#dialog-title"), "Help");
    };
    await followDocumentation("https://docs.hiewbie.com/go/");
    // A window with a topic links it beside the title, without F1, and Help
    // over the window links the same page.
    const checkTopic = async (topic) => {
        assert.deepEqual(await evaluate(`(() => {
            const link = document.querySelector("#dialog-documentation");
            const box = link.getBoundingClientRect();
            const title = document.querySelector("#dialog-title").getBoundingClientRect();
            const top = document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2);
            return [link.href, link.target, link.rel, link.contains(top), title.width > 0];
        })()`), [`https://docs.hiewbie.com/go/#${topic}`, "_blank", "noopener", true, true]);
    };
    const checkHelpTopic = async (topic) => {
        const title = await text("#dialog-title");
        await checkTopic(topic);
        await cdpKey("F1", "F1");
        await poll(`Help over ${title}`, async () => (await text("#dialog-title")) === "Help");
        assert.equal(await evaluate('document.querySelector("#dialog-documentation").hidden'), true);
        assert.equal(await evaluate('document.querySelector("#dialog-form .documentation-topic").href'),
            `https://docs.hiewbie.com/go/#${topic}`);
        await cdpKey("Escape", "Escape");
        await poll(`${title} after Help`, async () => (await text("#dialog-title")) === title);
        await checkTopic(topic);
    };
    assert.equal(await evaluate('document.querySelector("#dialog-documentation").hidden'), true);
    await modalBackdropClick();
    await poll("the changed Goto draft after Help's backdrop", async () => (await text("#dialog-title")) === "Goto");
    assert.deepEqual(await promptKeys(), [["F1 Help", false]]);
    assert.deepEqual(await modalDraftState(), sampleGotoDraft);
    const confirmationVisible = () => evaluate(`Boolean(document.querySelector(
        '#popup .dialog-dismiss-confirmation[role="alertdialog"]')?.getClientRects().length)`);
    for (const choice of ["Escape", "Keep editing"]) {
        await modalBackdropClick();
        await poll("confirmation before discarding a changed dialog draft", confirmationVisible);
        assert.deepEqual(await promptKeys(), []);
        assert.match(await text(".dialog-dismiss-confirmation"), /Discard dialog changes\?/);
        assert.equal(await evaluate('document.activeElement.textContent'), "Keep editing");
        for (const [arrow, label] of [
            ["ArrowRight", "Discard draft"], ["ArrowDown", "Keep editing"],
            ["ArrowLeft", "Discard draft"], ["ArrowUp", "Keep editing"],
        ]) {
            assert.equal((await cdpKey(arrow, arrow)).defaultPrevented, true);
            assert.equal(await evaluate('document.activeElement.textContent'), label);
        }
        if (choice === "Escape") await cdpKey("Escape", "Escape");
        else await evaluate('[...document.querySelectorAll(".dialog-dismiss-confirmation button")].find((button) => button.textContent === "Keep editing").click()');
        await poll("the retained dialog draft", async () => !(await confirmationVisible()));
        assert.deepEqual(await modalDraftState(), sampleGotoDraft);
        assert.deepEqual([await text("#position"), await text("#viewport .row")], sampleDirtyModalState);
    }
    await modalBackdropClick();
    await poll("the explicit dialog draft discard confirmation", confirmationVisible);
    await evaluate('[...document.querySelectorAll(".dialog-dismiss-confirmation button")].find((button) => button.textContent === "Discard draft").click()');
    await poll("the discarded form draft", () => evaluate('document.querySelector("#popup").hidden'));
    assert.deepEqual([await text("#position"), await text("#viewport .row")], sampleDirtyModalState);
    assert.equal(await evaluate("modalUnderlyingClicksForTest"), 0);
    await click("#shell-download");
    await poll("the edited sample download", () => evaluate(`
        !document.querySelector("#download").hidden &&
        document.querySelector("#download").download === "hello-x86_64.elf.patched"
    `));
    await click("#download");
    const sampleExpected = Buffer.from(sampleOriginal);
    sampleExpected[0] = 0x7e;
    assert.deepEqual(await downloadBytes("hello-x86_64.elf.patched", 512), sampleExpected);
    console.log("PASS: Chromium preserved an entered dialog draft and backward selection through Help, Escape and Keep editing, discarded only the form draft on confirmation, and downloaded the exact unchanged binary transaction.");
    await discardEdits();
    await poll("the unmodified sample after discard", async () =>
        !(await text("#position")).includes("EDITMODE") &&
        (await text("#viewport .row")).includes("7F 45 4C 46"));
    await runNamed("file.close");
    await poll("welcome restored after closing the sample", () => evaluate(`
        document.querySelector("#filename").textContent === "hiewbie" &&
        !document.querySelector("#position").textContent &&
        !document.querySelector("#welcome").hidden &&
        document.querySelector("#status").textContent.includes("Choose a local binary")
    `));
    console.log("PASS: Chromium opened the local ELF sample through the welcome screen, preserved bytes across palettes, inspected and decoded it, downloaded an exact one-byte edit, and restored the empty workspace.");

    await setFileInput("#file", []);
    assert.equal(await text("#filename"), "hiewbie");
    assert(!(await text("#position")));
    const excessSessions = [];
    for (let index = 0; index < 17; index++) {
        const path = join(directory, `session-limit-${index}.bin`);
        await writeFile(path, Buffer.from([index]));
        excessSessions.push(path);
    }
    await setFileInput("#file", excessSessions);
    await waitStatus("The browser retains at most 16 files. Close one first.");
    assert.equal(await text("#filename"), "hiewbie");
    assert(!(await text("#position")));

    const duplicateOneDirectory = join(directory, "one");
    const duplicateTwoDirectory = join(directory, "two");
    await mkdir(duplicateOneDirectory);
    await mkdir(duplicateTwoDirectory);
    const duplicateOne = join(duplicateOneDirectory, "same.bin");
    const duplicateTwo = join(duplicateTwoDirectory, "same.bin");
    const unicodeSession = join(directory, "данные.bin");
    const duplicateOneBytes = Buffer.from([0x91, 0x11, 0x12, 0x13]);
    const duplicateTwoBytes = Buffer.from([0x22, 0x23, 0x24, 0x25]);
    await writeFile(duplicateOne, duplicateOneBytes);
    await writeFile(duplicateTwo, duplicateTwoBytes);
    await writeFile(unicodeSession, Buffer.from([0x33, 0x34, 0x35, 0x36]));
    await evaluate(`(() => {
        const post = Worker.prototype.postMessage;
        globalThis.menuWorkersForTest = [];
        Worker.prototype.postMessage = function(message, ...options) {
            if (message?.kind === "open" && ["same.bin", "данные.bin"].includes(message.file?.name)
                && !menuWorkersForTest.some((record) => record.worker === this)) {
                const record = { worker: this, name: message.file.name, startupMode: message.mode, frame: null };
                menuWorkersForTest.push(record);
                // Distinguish the two same-name inputs independently of the
                // order in which their real workers finish startup.
                message.file.slice(0, 1).arrayBuffer().then((bytes) => { record.tag = new Uint8Array(bytes)[0]; });
                this.addEventListener("message", ({ data }) => {
                    if (data.kind === "frame") record.frame = data;
                    if (data.kind === "frame" && data.requestId === 900001) record.menuResizeAck = data;
                });
                if (menuWorkersForTest.length === 3) Worker.prototype.postMessage = post;
            }
            return Reflect.apply(post, this, [message, ...options]);
        };
    })()`);
    await setFileInput("#file", [duplicateOne, duplicateTwo, unicodeSession]);
    const firstDuplicate = await poll("the first duplicate-name session", async () => {
        const name = await text("#filename");
        const active = await text("#position");
        return name.startsWith("same.bin [") && active ? name : false;
    });
    assert((await text("#position")).includes(" Text "));
    assert((await text("#position")).includes("0000000000000000"));
    await runMenuAction("File", "file.history");
    await poll("the three-file session list", async () => (await text("#dialog-title")) === "File sessions");
    const sessionLabels = await poll("all three file sessions", () => evaluate(`(() => {
        const labels = [...document.querySelectorAll("#dialog-form button")]
            .map((button) => button.textContent);
        return labels.filter((label) => label.includes("same.bin [")).length === 2 &&
            labels.some((label) => label.includes("данные.bin")) ? labels : false;
    })()`));
    assert.equal(sessionLabels.filter((label) => label.includes("same.bin [")).length, 2);
    assert(sessionLabels.some((label) => label.includes("данные.bin")));
    await key("Escape");

    // Keep the immediate File-menu scenario above. Once all sessions have
    // published a frame, reproduce a later inactive-worker update exactly.
    await poll("all three observed file workers", () => evaluate('menuWorkersForTest.length === 3 && menuWorkersForTest.every((record) => record.frame && record.tag !== undefined)'));
    assert.deepEqual(await evaluate("menuWorkersForTest.map((record) => record.startupMode)"), ["text", "text", "text"]);
    const activeMenuState = () => evaluate(`(() => {
        const reply = menuWorkersForTest.find((record) => record.tag === 0x91).frame;
        return { frameId: reply.frameId, cursor: reply.frame.cursor, mode: reply.frame.mode,
            generation: reply.frame.generation, dirty: reply.frame.dirty,
            filename: document.querySelector("#filename").textContent,
            position: document.querySelector("#position").textContent,
            row: document.querySelector("#viewport .row").innerHTML };
    })()`);
    const beforeInactiveFrame = await activeMenuState();
    await openApplicationMenu("File");
    await evaluate(`(() => {
        const inactive = menuWorkersForTest.find((record) => record.name === "данные.bin");
        inactive.worker.postMessage({ kind: "command", requestId: 900001,
            command: { action: "resize", columns: inactive.frame.frame.columns, rows: inactive.frame.frame.lines.length } });
    })()`);
    await poll("the real inactive-worker resize acknowledgement", () => evaluate('menuWorkersForTest.find((record) => record.name === "данные.bin").menuResizeAck?.requestId === 900001'));
    assert.equal(await menuVisible("application-dropdown-menu"), true);
    assert.equal(await evaluate('document.querySelector("#application-menu [data-menu-group=File]").getAttribute("aria-expanded")'), "true");
    assert.deepEqual(await activeMenuState(), beforeInactiveFrame);
    assert.equal(await evaluate(`document.querySelector(${JSON.stringify(menuAction("file.history"))}).getAttribute("aria-disabled")`), "false");
    await click(menuAction("file.history"));
    await poll("Switch file still works after the inactive frame", async () => (await text("#dialog-title")) === "File sessions");
    assert.equal(await text("#filename"), firstDuplicate);
    assert.deepEqual(await readFile(duplicateOne), duplicateOneBytes);
    await key("Escape");

    await mode("Hex");
    await key("F3");
    await poll("the first session edit mode", async () =>
        (await text("#position")).includes("EDITMODE"));
    await key("A");
    await poll("the dirty first session", async () => (await text("#position")).includes("EDITMODE *"));
    await key("F12", true);
    await poll("dirty switch protection", async () => (await text("#dialog-title")).includes("switch file"));
    const protectedPosition = await text("#position");
    await clickFormButton("Cancel");
    assert.equal(await text("#filename"), firstDuplicate);
    assert.equal(await text("#position"), protectedPosition);
    assert(await evaluate('document.querySelector("#viewport .row .changed")?.textContent === "A"'));
    await key("F12", true);
    await poll("reopened dirty switch protection", async () => (await text("#dialog-title")).includes("switch file"));
    await clickFormButton("Keep edits");
    const secondDuplicate = await poll("the second duplicate-name session", async () => {
        const name = await text("#filename");
        const active = await text("#position");
        return name !== firstDuplicate && name.startsWith("same.bin [")
            && active.includes("0000000000000000") ? name : false;
    });
    assert(!(await text("#position")).includes("EDITMODE"));
    await mode("Hex");
    await goto("1");
    await key("F11", true);
    await poll("the retained dirty first session", async () =>
        (await text("#filename")) === firstDuplicate
            && (await text("#position")).includes("Hex")
            && (await text("#position")).includes("0000000000000000"))
        .catch(async (error) => {
            throw new Error(`${error.message}: ${JSON.stringify(await evaluate(`({
                filename: document.querySelector("#filename").textContent,
                position: document.querySelector("#position").textContent,
                title: document.querySelector("#dialog-title").textContent,
                hidden: document.querySelector("#popup").hidden,
                status: document.querySelector("#status").textContent,
            })`))}`);
        });
    assert((await text("#position")).includes("EDITMODE *"));
    assert(await evaluate('document.querySelector("#viewport .row .changed")?.textContent === "A"'));

    await key("F12", true);
    await poll("dirty discard switch protection", async () => (await text("#dialog-title")).includes("switch file"));
    await clickFormButton("Discard edits");
    await poll("the second session after discard", async () =>
        (await text("#filename")) === secondDuplicate
            && (await text("#position")).includes("Hex")
            && (await text("#position")).includes("0000000000000001"));
    await key("F11", true);
    await poll("the discarded first session", async () =>
        (await text("#filename")) === firstDuplicate &&
        (await text("#position")).includes(" Text ") &&
        (await text("#position")).includes("0000000000000000") &&
        !(await text("#position")).includes("EDITMODE"));
    assert(!await evaluate('document.querySelector("#viewport .row .changed")'));

    await mode("Hex");
    await key("F3");
    await poll("the reopened first session edit mode", async () =>
        (await text("#position")).includes("EDITMODE"));
    await key("B");
    await poll("the second dirty first-session edit", async () => (await text("#position")).includes("EDITMODE *"));
    await key("F12", true);
    await poll("download-before-switch protection", async () => (await text("#dialog-title")).includes("switch file"));
    await clickFormButton("Download copy first");
    await poll("the pending protected download", () => evaluate(`
        !document.querySelector("#download").hidden &&
        document.querySelector("#filename").textContent === ${JSON.stringify(firstDuplicate)}
    `));
    await click("#download");
    const protectedCopy = await downloadBytes("same.bin.patched", duplicateOneBytes.length);
    assert.deepEqual(protectedCopy, Buffer.from([0xb1, 0x11, 0x12, 0x13]));
    await poll("the switch after the actual download click", async () =>
        (await text("#filename")) === secondDuplicate);
    await key("F11", true);
    await poll("the dirty downloaded session", async () =>
        (await text("#filename")) === firstDuplicate && (await text("#position")).includes("EDITMODE *"));

    await runMenuAction("File", "file.history");
    await clickFormButton("Reload current File");
    await poll("dirty reload protection", async () => (await text("#dialog-title")).includes("reload file"));
    await clickFormButton("Cancel");
    assert.equal(await text("#filename"), firstDuplicate);
    assert((await text("#position")).includes("EDITMODE *"));
    await runMenuAction("File", "file.history");
    await clickFormButton("Reload current File");
    await poll("reopened dirty reload protection", async () => (await text("#dialog-title")).includes("reload file"));
    await clickFormButton("Discard edits");
    await poll("the reloaded original bytes", async () =>
        (await text("#filename")) === firstDuplicate && !(await text("#position")).includes("EDITMODE") &&
        (await text("#position")).includes(" Text ") &&
        (await text("#position")).includes("0000000000000000") &&
        !await evaluate('document.querySelector("#viewport .row .changed")'));
    await runMenuAction("File", "file.history");
    await clickFormButton("Close current session");
    await poll("the first duplicate session closed", async () => (await text("#filename")) === "same.bin");

    await key("F3");
    await poll("the second session edit mode", async () =>
        (await text("#position")).includes("EDITMODE"));
    await key("C");
    await poll("the dirty second session", async () =>
        (await text("#position")).includes("EDITMODE *"));
    await runMenuAction("File", "file.history");
    await clickFormButton("Close current session");
    await poll("dirty close protection", async () => (await text("#dialog-title")).includes("close file"));
    await clickFormButton("Cancel");
    assert.equal(await text("#filename"), "same.bin");
    assert((await text("#position")).includes("EDITMODE *"));
    await runMenuAction("File", "file.history");
    await clickFormButton("Close current session");
    await poll("reopened dirty close protection", async () => (await text("#dialog-title")).includes("close file"));
    await clickFormButton("Keep current session");
    assert.equal(await text("#filename"), "same.bin");
    assert((await text("#position")).includes("EDITMODE *"));
    await runMenuAction("File", "file.history");
    await clickFormButton("Close current session");
    await clickFormButton("Discard edits");
    await poll("the Unicode session after close", async () => (await text("#filename")) === "данные.bin");
    await runMenuAction("File", "file.history");
    await clickFormButton("Close current session");
    await poll("all temporary sessions closed", async () =>
        (await text("#filename")) === "hiewbie" && !(await text("#position")));
    console.log("PASS: Chromium isolated duplicate and Unicode file sessions, preserved per-file state, and protected switch, reload, close, and download-first transitions.");

    // H06, H07 and H19. Use the same character pairs and absolute offsets
    // as the native Search tests, including their direction and case changes.
    {
        const flags = () => evaluate('(() => {' +
            'const inputs = [...document.querySelectorAll("#dialog-form label")];' +
            'return ["Ignore ", "UTF-16 offsets", "Text encoding"].map(prefix => {' +
            'const field = inputs.find(label => label.textContent.startsWith(prefix))?.querySelector("input, select");' +
            'return field ? [field.type === "checkbox" ? field.checked : field.value, field.disabled] : null; }); })()');
        const hit = async (position) => {
            const offset = position.toString(16).toUpperCase().padStart(16, "0");
            await waitStatus("Match at " + offset);
            await waitPosition(offset);
        };
        for (const [encoding, source, needle, first] of [
            ["cp866", Buffer.of(0x86, 46, 46, 0xA6, 46), "ж", "Ж"],
            ["cp437", Buffer.of(0x90, 46, 46, 0x82, 46), "é", "É"],
            ["utf8", Buffer.from("A--a"), "a", "A"],
        ]) {
            const file = join(directory, "h06-" + encoding + ".bin");
            await writeFile(file, source);
            await selectFile("#file", file);
            await mode("Text");
            await configureText({ encoding });
            await clickLabel("F7 Search");
            assert.deepEqual(await flags(), [[true, false], null, null]);
            await submit(needle);
            await hit(0);
            assert.equal(await text("#viewport .search"), first);
            await key("F7", false, false, true);
            await hit(3);
            await key("Home", true);
            await waitPosition("0000000000000000");
            await clickLabel("F7 Search");
            await key("F3");
            assert.deepEqual(await flags(), [[false, false], null, null]);
            await submit(needle);
            await hit(3);
            assert.equal(await text("#viewport .search"), needle);
            await clickLabel("F7 Search");
            await key("F3");
            await key("Escape");
            await key("Home", true);
            await waitPosition("0000000000000000");
            await key("F7", false, false, true);
            await hit(3);
            assert.deepEqual(await readFile(file), source);
        }
        // New character searches in Hex and Decode start with UTF-8. A saved
        // Text query remains available for repeat under its own encoding.
        {
            const bytes = Buffer.of(0x86, 46, 0xD0, 0x96);
            const file = join(directory, "h06-mode-encoding.bin");
            await writeFile(file, bytes);
            await selectFile("#file", file);
            await mode("Text");
            await configureText({ encoding: "cp866" });
            await clickLabel("F7 Search");
            await submit("Ж");
            await hit(0);
            await mode("Hex");
            await clickLabel("F7 Search");
            assert.equal(await evaluate('document.querySelector("#dialog-form input").value'), "");
            assert.deepEqual(await flags(), [[true, true], null, ["utf8", true]]);
            await evaluate('[...document.querySelectorAll("#dialog-form label")].find(label => label.textContent.startsWith("Hex bytes")).querySelector("input").click()');
            assert.deepEqual(await flags(), [[true, false], null, ["utf8", false]]);
            await submit("Ж");
            await hit(2);
            await mode("Text");
            await key("Home", true);
            await waitPosition("0000000000000000");
            await key("F7", false, false, true);
            await hit(2);
            await key("Home", true);
            await waitPosition("0000000000000000");
            await clickLabel("F7 Search");
            assert.equal(await evaluate('document.querySelector("#dialog-form input").value'), "");
            await submit("Ж");
            await hit(0);
            assert.deepEqual(await readFile(file), bytes);
        }
        // Text typed in Hex and Decode can be UTF-16 at an even or odd offset.
        for (const [encoding, label] of [["utf16-le", "Utf16"], ["utf16-be", "Utf16B"]]) {
            const word = Buffer.from("Hello", "utf16le");
            if (encoding === "utf16-be") word.swap16();
            const source = Buffer.alloc(128);
            word.copy(source, 0x10);
            word.copy(source, 0x41);
            const file = join(directory, "hex-" + encoding + ".bin");
            await writeFile(file, source);
            await selectFile("#file", file);
            for (const view of ["Hex", "Decode"]) {
                await mode(view);
                await key("Home", true);
                await waitPosition("0000000000000000");
                await clickLabel("F7 Search");
                if ((await flags())[1] || (await flags())[2][1]) {
                    await evaluate('[...document.querySelectorAll("#dialog-form label")].find(label => label.textContent.startsWith("Hex bytes")).querySelector("input").click()');
                }
                while ((await flags())[2][0] !== encoding) {
                    const next = (await promptKeys()).at(-2)[0];
                    await key("F6");
                    if ((await flags())[2][0] === encoding) assert.equal(next, "F6 " + label);
                }
                await submit("hello");
                await hit(0x10);
                await key("F7", false, false, true);
                await hit(0x41);
                await clickLabel("F7 Search");
                assert.deepEqual(await flags(), [[true, false], null, [encoding, false]]);
                await key("Escape");
            }
            assert.deepEqual(await readFile(file), source);
        }
        for (const encoding of ["utf16-le", "utf16-be"]) {
            const source = Buffer.from(JSON.parse(await readFile(
                new URL("../tests/fixtures/h19-search.json", import.meta.url), "utf8")));
            if (encoding === "utf16-be") {
                for (const at of [0x5A, 0x5F, 0x64, 0x69]) source.subarray(at, at + 2).swap16();
            }
            const file = join(directory, "h19-" + encoding + ".bin");
            await writeFile(file, source);
            await selectFile("#file", file);
            await mode("Text");
            await configureText({ encoding });
            for (const [odd, upper, lower] of [[false, 0x5A, 0x64], [true, 0x5F, 0x69]]) {
                await goto(odd ? "58" : "59");
                await clickLabel("F7 Search");
                if (odd) await key("F6");
                const offsets = odd ? "odd" : "even";
                assert.deepEqual(await flags(), [[true, false], [offsets, false], null]);
                const alignment = odd ? "F6 Both" : "F6 Odd";
                const keys = await promptKeys();
                assert.deepEqual(keys.slice(-3), [["F5 GoLast", !odd], [alignment, false], ["F11 Count", false]]);
                await cdpKey("F1", "F1");
                const help = await helpContext();
                assert.equal(help[0], "Current context: Search");
                assert.equal(help[3], "F3 Case — Ignore ASCII case");
                assert.equal(help[5], "F5 GoLast — " + (odd ? "available" : "Find a match in the current document first."));
                assert.equal(help[6], alignment + " — available");
                await cdpKey("Escape", "Escape");
                assert.deepEqual(await flags(), [[true, false], [offsets, false], null]);
                assert.deepEqual(await promptKeys(), keys);
                await submit("a");
                await hit(upper);
                await key("F7", false, false, true);
                await hit(lower);
            }
            await key("Home", true);
            await waitPosition("0000000000000000");
            await clickLabel("F7 Search");
            await key("F3");
            assert.deepEqual(await flags(), [[false, false], ["odd", false], null]);
            await submit("a");
            await hit(0x69);
            await clickLabel("F7 Search");
            await key("F6");
            await key("F3");
            assert.deepEqual(await flags(), [[true, false], ["both", false], null]);
            await key("F6");
            assert.deepEqual(await flags(), [[true, false], ["even", false], null]);
            await key("Escape");
            await key("Home", true);
            await waitPosition("0000000000000000");
            await key("F7", false, false, true);
            await hit(0x69);
            await clickLabel("F7 Search");
            assert.deepEqual(await flags(), [[false, false], ["odd", false], null]);
            await evaluate('[...document.querySelectorAll("#dialog-form label")].find(label => label.textContent.startsWith("Hex bytes")).querySelector("input").click()');
            await key("F3");
            await key("F6");
            assert.deepEqual(await flags(), [[false, true], ["odd", true], null]);
            await key("Escape");
            await goto("58");
            await clickLabel("F7 Search");
            await key("F3");
            await key("F6");
            assert.deepEqual(await flags(), [[true, false], ["both", false], null]);
            // F11 counts the draft and moves nothing. The form keeps its text.
            await evaluate('document.querySelector("#dialog-form input").value = "a"');
            await key("F11");
            await waitStatus("Total matches: 4");
            await waitPosition("0000000000000058");
            await clickLabel("F7 Search");
            assert.equal(await evaluate('document.querySelector("#dialog-form input").value'), "a");
            assert.deepEqual(await flags(), [[true, false], ["both", false], null]);
            await submit("a");
            await hit(0x5A);
            await runMenuAction("Navigate", "search.count");
            await waitStatus("Total matches: 4");
            for (const offset of [0x5F, 0x64, 0x69]) {
                await key("F7", false, false, true);
                await hit(offset);
            }
            assert(!/EDITMODE|\*/.test(await text("#position")));
            assert.deepEqual(await readFile(file), source);
        }
    }
    console.log("PASS: H06 and H19 kept CP437 and CP866 case pairs, UTF-16 alignment and exact repeat after Escape.");

    // Bytes through the clipboard: a block goes out as digits, and Hex edit
    // takes them back in one Undo step without running a key (CLIP-01).
    {
        const file = join(directory, "clipboard-bytes.bin");
        const source = Buffer.of(0x41, 0x80, 0xE0, 0x0A, 0x42, 0x43, 0x44, 0x45);
        await writeFile(file, source);
        await selectFile("#file", file);
        await mode("Hex");
        await evaluate(`Object.defineProperty(navigator, "clipboard", { configurable: true, value: {
            stored: "", writeText(text) { this.stored = text; return Promise.resolve(); },
        } })`);
        const stored = () => evaluate("navigator.clipboard.stored");
        const paste = (value) => evaluate(`(() => {
            const data = new DataTransfer();
            data.setData("text/plain", ${JSON.stringify(value)});
            const event = new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true });
            document.activeElement.dispatchEvent(event);
            return event.defaultPrevented;
        })()`);
        await key("*");
        await goto("3");
        await key("*");
        await key("Insert", true);
        await waitStatus("Copied 4 bytes as hex digits");
        assert.equal(await stored(), "41 80 E0 0A");
        await key("Delete", false, false, true);
        await waitStatus("Copied 4 bytes as characters");
        assert.equal(await stored(), "AÇα\n");
        assert.equal(await paste("DEAD"), false, "a view takes no paste");

        await goto("2");
        await clickLabel("F3 Edit");
        await poll("Hex edit before a paste", async () => (await text("#position")).includes("EDITMODE"));
        assert.equal(await paste("DE AD B"), true);
        await waitStatus("B has an odd number of digits");
        await waitPosition("0000000000000002");
        assert((await text("#viewport")).includes("41 80 E0 0A"));
        assert.equal(await paste("DE AD, 0xB"), true);
        await waitStatus("Pasted 3 bytes");
        await waitPosition("0000000000000005");
        assert((await text("#viewport")).includes("41 80 DE AD"));
        await paste("7\r\u001b[20~");
        await waitStatus("control characters");
        assert((await text("#position")).includes("EDITMODE"));
        await runMenuAction("Edit", "edit.undo");
        await poll("the undone paste", async () => (await text("#viewport")).includes("41 80 E0 0A"));
        await key("Escape");
        assert.deepEqual(await readFile(file), source);
        await evaluate("delete navigator.clipboard");
    }
    console.log("PASS: Hex copied a block as digits and characters and pasted bytes as one edit.");

    // A scan works for a while before it pauses for keys. With a pause after
    // each group of eight steps, 64 MiB took 128 frames and two seconds of waiting.
    {
        const file = join(directory, "scan-pauses.bin");
        await writeFile(file, "");
        await truncate(file, 64 * 1024 * 1024);
        await evaluate(`(() => {
            const post = Worker.prototype.postMessage;
            globalThis.scanFramesForTest = 0;
            Worker.prototype.postMessage = function(message, ...options) {
                if (message?.kind === "open" && message.file?.name === "scan-pauses.bin") {
                    Worker.prototype.postMessage = post;
                    this.addEventListener("message", ({ data }) => {
                        if (data.kind === "frame" && data.frame.searching) scanFramesForTest++;
                    });
                }
                return Reflect.apply(post, this, [message, ...options]);
            };
        })()`);
        await selectFile("#file", file);
        await mode("Hex");
        await clickLabel("F7 Search");
        await submit("FF");
        await waitStatus("Target not found");
        const frames = await evaluate("scanFramesForTest");
        assert(frames > 0 && frames < 100, `a scan of 64 MiB paused ${frames} times`);
        await key("Escape");
    }
    console.log("PASS: A search of 64 MiB paused less often than after every 512 KiB.");

    const legacyParts = [];
    let firstCp866Hit;
    let secondCp866Hit;
    let legacyLength = 0;
    for (let index = 0; index < 60; index++) {
        const prefix = index === 30 || index === 45 ? Buffer.from([0x86, 0x09]) : Buffer.alloc(0);
        const line = Buffer.concat([prefix, Buffer.from(`${index === 30 || index === 45 ? "TARGET" : "line"}-${String(index).padStart(2, "0")}\r\n`)]);
        if (index === 30) firstCp866Hit = legacyLength;
        if (index === 45) secondCp866Hit = legacyLength;
        legacyParts.push(line);
        legacyLength += line.length;
    }
    const longLineOffset = legacyLength;
    legacyParts.push(Buffer.from(`LONG-${"0123456789".repeat(24)}\r\n`));
    const legacyFixture = join(directory, "legacy-text.bin");
    await writeFile(legacyFixture, Buffer.concat(legacyParts));
    await selectFile("#file", legacyFixture);
    await mode("Text");
    await configureText({ encoding: "cp437" });
    await goto(firstCp866Hit.toString(16));
    assert((await text("#viewport")).includes("å"));
    await configureText({ encoding: "cp866" });
    assert((await text("#viewport")).includes("Ж"));
    // Applying a profile starts the page at the selected row. An F7 hit
    // already there keeps the page. A hit from the first page centers it.
    const cp866Top = await text("#viewport .row");
    assert(cp866Top.includes("TARGET-30"));
    await clickLabel("F7 Search");
    await submit("Ж");
    await waitStatus(`Match at ${firstCp866Hit.toString(16).toUpperCase().padStart(16, "0")}`);
    assert.equal(await text("#viewport .search"), "Ж");
    assert.equal(await text("#viewport .row"), cp866Top);
    await goto("0");
    assert(!(await text("#viewport")).includes("TARGET-30"));
    await clickLabel("F7 Search");
    await submit("Ж");
    await waitStatus(`Match at ${firstCp866Hit.toString(16).toUpperCase().padStart(16, "0")}`);
    assert.equal(await text("#viewport .search"), "Ж");
    assert((await text("#viewport")).includes("line-29"));
    await key("F7", false, false, true);
    await waitStatus(`Match at ${secondCp866Hit.toString(16).toUpperCase().padStart(16, "0")}`);
    await key("F7", false, true);
    await waitStatus("Search direction: Backward");
    await runMenuAction("Navigate", "search.repeat");
    await waitStatus(`Match at ${firstCp866Hit.toString(16).toUpperCase().padStart(16, "0")}`);
    await clickLabel("F2 Unwrap");
    await goto(longLineOffset.toString(16));
    const unscrolledText = await text("#viewport");
    await key("ArrowRight", false, false, true);
    await poll("the unwrapped Text horizontal viewport", async () =>
        (await text("#viewport")) !== unscrolledText);

    const utf8Fixture = join(directory, "utf8-text.bin");
    await writeFile(utf8Fixture, Buffer.concat([
        Buffer.from("α\n🙂\n", "utf8"), Buffer.from([0xff]), Buffer.from("Z\n"),
    ]));
    await selectFile("#file", utf8Fixture);
    await mode("Text");
    await configureText({ encoding: "utf8" });
    assert.match(await text("#viewport"), /α.*🙂.*Z/s);
    await clickLabel("F7 Search");
    await submit("🙂");
    await waitStatus("Match at 0000000000000003");
    assert.equal(await text("#viewport .search"), "🙂");

    const widthFixture = join(directory, "ширина-界.bin");
    const widthInput = Buffer.from("e\u0301界🙂\tZ\r\n" + "a\n".repeat(1500));
    await writeFile(widthFixture, widthInput);
    await evaluate(`(() => {
        const post = Worker.prototype.postMessage;
        Worker.prototype.postMessage = function(message, ...options) {
            if (message?.kind === "open" && message.file?.name === "ширина-界.bin") {
                this.addEventListener("message", ({ data }) => {
                    if (data.kind === "frame") globalThis.widthFrameForTest = data;
                });
                Worker.prototype.postMessage = post;
            }
            return Reflect.apply(post, this, [message, ...options]);
        };
    })()`);
    await selectFile("#file", widthFixture);
    await mode("Text");
    await configureText({ encoding: "utf8" });
    await goto("2");
    const widthRow = () => evaluate(`(() => {
        const cells = [...document.querySelector("#viewport .row").children].slice(1);
        const unit = cells[0].getBoundingClientRect().width;
        return cells.map((cell) => [cell.textContent, Math.round(cell.getBoundingClientRect().width / unit)]);
    })()`);
    let widthFrame = await waitRenderedViewport("widthFrameForTest", null, "the Unicode row");
    for (const [width, height] of [[680, 400], [1120, 720]]) {
        await resizePage(width, height);
        widthFrame = await waitRenderedViewport("widthFrameForTest", widthFrame, "the resized Unicode row");
        assert.deepEqual(await widthRow(), [["e\u0301", 1], ["界", 2], ["🙂", 2], [" ", 1], [" ", 1], [" ", 1], ["Z", 1]]);
        assert.equal(await text("#viewport .selected"), "e\u0301");
        await waitPosition("0000000000000002");
    }
    const widePoint = await evaluate(`(() => {
        const rect = document.querySelector("#viewport .row").children[2].getBoundingClientRect();
        return { x: rect.left + rect.width * 0.75, y: rect.top + rect.height / 2 };
    })()`);
    for (const type of ["mousePressed", "mouseReleased"]) {
        await cdp("Input.dispatchMouseEvent", { type, ...widePoint, button: "left",
            buttons: type === "mousePressed" ? 1 : 0, clickCount: 1 });
    }
    await waitPosition("0000000000000003");
    assert.equal(await text("#viewport .selected"), "界");
    await restorePage();
    await waitRenderedViewport("widthFrameForTest", widthFrame, "the restored Unicode row");
    await goto("96e");
    await key("ArrowUp");
    await waitPosition("000000000000096C");
    await selectFile("#file", utf8Fixture);
    await selectFile("#file", widthFixture);
    await configureText({ encoding: "utf8" });
    await goto("0");
    assert.equal(await text("#viewport .selected"), "e\u0301");
    await mode("Hex");
    assert.equal(await runNamed("block.select-file-range", '{"offset":4,"length":7}'), "completed");
    await mode("Text");
    await goto("0");
    assert.deepEqual(await evaluate('[...document.querySelectorAll("#viewport .marked")].map((cell) => cell.textContent)'),
        ["界", "🙂", " ", " ", " "]);
    assert.deepEqual(await readFile(widthFixture), widthInput);
    console.log("PASS: Chromium preserved grapheme widths, source offsets and the Unicode filename through resize, mouse input, Up, reopen and block highlighting.");

    const utf16LeFixture = join(directory, "utf16le-text.bin");
    const utf16Le = [0xff, 0xfe];
    for (let index = 0; index < "A\r\n🙂B".length; index++) {
        const word = "A\r\n🙂B".charCodeAt(index);
        utf16Le.push(word & 0xff, word >>> 8);
    }
    await writeFile(utf16LeFixture, Buffer.from(utf16Le));
    await selectFile("#file", utf16LeFixture);
    await mode("Text");
    await configureText({ encoding: "auto" });
    assert.match(await text("#viewport"), /A.*🙂B/s);
    await clickLabel("F7 Search");
    await submit("🙂");
    await waitStatus("Match at 0000000000000008");

    const utf16BeFixture = join(directory, "utf16be-text.bin");
    const utf16Be = [0xfe, 0xff];
    for (let index = 0; index < "C\nΩ".length; index++) {
        const word = "C\nΩ".charCodeAt(index);
        utf16Be.push(word >>> 8, word & 0xff);
    }
    await writeFile(utf16BeFixture, Buffer.from(utf16Be));
    await selectFile("#file", utf16BeFixture);
    await mode("Text");
    await configureText({ encoding: "utf16-be" });
    await checkCatalog(["view.open-display-base", "navigate.offset-absolute", "block.import"],
        ["text.choose-table", "search.open"]);
    assert.match(await text("#viewport"), /C.*Ω/s);
    await clickLabel("F7 Search");
    await submit("Ω");
    await waitStatus("Match at 0000000000000006");
    console.log("PASS: Chromium rendered CP437, CP866, UTF-8, UTF-16LE, and UTF-16BE Text profiles with line feeds, exact search spans, centering, repeat/reverse, and horizontal scrolling.");

    const characterFixture = join(directory, "text-character.bin");
    const characterOriginal = Buffer.from("AéB", "utf8");
    const characterExpected = Buffer.from("A🙂B!", "utf8");
    await writeFile(characterFixture, characterOriginal);
    await selectFile("#file", characterFixture);
    assert((await text("#position")).includes(" Text "));
    assert((await text("#position")).includes("0000000000000000"));
    await configureText({ encoding: "utf8" });
    await goto("2");
    await runMenuAction("Edit", "edit.begin");
    await poll("the clean Text edit transaction", async () =>
        (await text("#position")).includes("EDITMODE"));
    await key("Z");
    await waitStatus("Move to a valid source character boundary");
    assert(!(await text("#position")).includes("EDITMODE *"));
    assert((await text("#viewport")).includes("AéB"));
    await key("ArrowLeft");
    await waitPosition("0000000000000001");
    await runMenuAction("Edit", "edit.write-character");
    await poll("the character entry dialog", async () => (await text("#dialog-title")) === "Write character");
    await submit("xy");
    await poll("single character validation", async () => (await text("#dialog-form [role=alert]")).includes("Enter one character"));
    await evaluate(`(() => {
        const field = document.activeElement;
        field.value = "A";
        field.select();
    })()`);
    assert.deepEqual(await pasteActiveDialogText("界"), ["界", 1, 1, true, true, ""]);
    await evaluate('document.activeElement.select()');
    for (const [invalid, error] of [
        ["A\n", "Paste contains control characters"],
        ["🙂A", "Paste exceeds the field limit"],
        ["AB", "Paste is outside the active field syntax"],
        ["\uD800", "Paste is outside the active field syntax"],
    ]) {
        assert.deepEqual(await pasteActiveDialogText(invalid), ["界", 0, 1, true, true, error]);
    }
    assert.deepEqual(await pasteActiveDialogText("🙂"), ["🙂", 2, 2, true, true, ""]);
    assert(!(await text("#position")).includes("EDITMODE *"));
    assert((await text("#viewport")).includes("AéB"));
    await key("F1");
    await poll("Help nested over the pasted character", async () => (await text("#dialog-title")) === "Help");
    await key("Escape");
    await poll("the restored character prompt", async () => (await text("#dialog-title")) === "Write character");
    assert.deepEqual(await evaluate(`(() => {
        const field = document.activeElement;
        return [field.value, field.selectionStart, field.selectionEnd];
    })()`), ["🙂", 2, 2]);
    await evaluate('document.querySelector("#dialog-form").requestSubmit()');
    await poll("the UTF-8 replacement from paste", async () =>
        (await text("#position")).includes("EDITMODE *") && (await text("#viewport")).includes("A🙂B"));
    await key("z", true);
    await poll("one undo restores the old scalar", async () =>
        !(await text("#position")).includes("EDITMODE *") && (await text("#viewport")).includes("AéB"));
    await key("y", true);
    await poll("redo restores the new scalar", async () =>
        (await text("#position")).includes("EDITMODE *") && (await text("#viewport")).includes("A🙂B"));
    await key("F2");
    await poll("the keyboard character entry dialog", async () =>
        (await text("#dialog-title")) === "Write character" && !await evaluate('document.querySelector("#popup").hidden'));
    await key("Escape");
    await poll("cancel preserves the staged character", async () =>
        await evaluate('document.querySelector("#popup").hidden') && (await text("#position")).includes("EDITMODE *"));
    await discardEdits();
    await poll("discard restores the original Text", async () =>
        !(await text("#position")).includes("EDITMODE") && (await text("#viewport")).includes("AéB"));
    await goto("1");
    await key("e", true);
    await poll("Ctrl+E opens the next Text transaction", async () => (await text("#position")).includes("EDITMODE"));
    await key("🙂");
    await poll("direct character entry", async () => (await text("#viewport")).includes("A🙂B"));
    await key("z", true);
    await poll("undo restores the source before the paste-and-save check", async () =>
        !(await text("#position")).includes("EDITMODE *") && (await text("#viewport")).includes("AéB"));
    await key("Home", true);
    await waitPosition("0000000000000000");
    await key("ArrowRight");
    await waitPosition("0000000000000001");
    await key("F2");
    await poll("the character field before the paste-and-save check", async () =>
        (await text("#dialog-title")) === "Write character");
    assert.deepEqual(await pasteActiveDialogText("🙂"), ["🙂", 2, 2, true, true, ""]);
    await evaluate('document.querySelector("#dialog-form").requestSubmit()');
    await poll("pasted character ready to save", async () => (await text("#viewport")).includes("A🙂B"));
    await runMenuAction("Edit", "edit.toggle-insert");
    await key("End", true);
    await waitPosition("0000000000000006");
    await key("!");
    await poll("insertion at the end of Text", async () => (await text("#viewport")).includes("A🙂B!"));
    await key("F9");
    await waitStatus("Modified in this browser session");
    assert(!(await text("#position")).includes("EDITMODE"));
    assert(await evaluate('document.querySelector("#download").hidden'));
    await runMenuAction("File", "file.save-copy");
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("text-character.bin.patched", characterExpected.length), characterExpected);
    assert.deepEqual(await readFile(characterFixture), characterOriginal);
    await runMenuAction("File", "file.reload");
    await poll("reload protects saved browser-session changes", async () =>
        (await text("#dialog-title")).includes("reload file"));
    await clickFormButton("Discard edits");
    await poll("reload opens a clean document", async () => {
        const position = await text("#position");
        return position.includes("hiewbie") && position.includes(" Text ") &&
            position.includes("0000000000000000") && !position.includes("EDITMODE") && !position.includes("*");
    });
    assert((await text("#viewport")).includes("AéB"));
    console.log("PASS: Chromium validated Unicode character paste and Help, edited at source character boundaries, and checked undo, discard, exact UTF-8 download bytes, and reload.");

    const nativeTextFixture = join(directory, "native-utf32.bin");
    const nativeTextBytes = Buffer.concat(Array.from("\uFEFFA🙂БC\r\n", (character) => {
        const unit = Buffer.alloc(4);
        unit.writeUInt32LE(character.codePointAt(0));
        return unit;
    }));
    await writeFile(nativeTextFixture, nativeTextBytes);
    await selectFile("#file", nativeTextFixture);
    await mode("Text");
    await configureText({ encoding: "auto" });
    await poll("UTF-32 BOM detection and native glyphs", async () =>
        (await text("#viewport")).includes("A🙂БC"));
    await clickLabel("F8 Table");
    await poll("the searchable native encoding catalog", async () =>
        (await text("#dialog-title")) === "Text presentation");
    assert((await evaluate('document.querySelector("#dialog-form select").options.length')) >= 80);
    await evaluate(`(() => {
        const field = document.querySelector('input[aria-label="Filter encodings"]');
        field.value = "1251";
        field.dispatchEvent(new Event("input", {bubbles:true}));
    })()`);
    assert.deepEqual(await evaluate('[...document.querySelector("#dialog-form select").options].map(option => option.value)'), ["windows-1251"]);
    await key("Escape");
    assert((await text("#viewport")).includes("A🙂БC"));
    await configureText({ encoding: "utf-32le" });
    await clickLabel("F7 Search");
    await submit("БC");
    await waitStatus("Match at 000000000000000C");
    await runMenuAction("Analyze", "tools.strings");
    await poll("native UTF-32 Strings collection", async () =>
        (await text("#dialog-title")) === "Strings" &&
        (await text("#dialog-form")).includes("Collection complete"));
    const nativeStringRows = await evaluate(`[...document.querySelector('select[aria-label="Collected strings"]').options].map(option=>option.textContent)`);
    assert(nativeStringRows.some(row => /0000000000000004\+10.*A🙂БC/.test(row)));
    await key("Escape");
    assert(!(await text("#position")).includes("EDITMODE"));
    assert.deepEqual(await readFile(nativeTextFixture), nativeTextBytes);
    console.log("PASS: Chromium used the shared 80+ native catalog, canceled alias filtering without mutation, and kept UTF-32 search/Strings byte offsets.");

    const legacyLine = Buffer.from("50f8ed6c699a209e6c759d6f75e86bfd206bf9f220fa70ec6c20efe162656c736be920f364792e0a", "hex");
    const legacyText = Buffer.concat(Array(10).fill(legacyLine));
    const legacyFile = join(directory, "windows-1250.txt");
    await writeFile(legacyFile, legacyText);
    await selectFile("#file", legacyFile);
    await mode("Text");
    await configureText({ encoding: "auto" });
    await poll("Windows-1250 Auto glyphs", async () => (await text("#viewport")).includes("Příliš žluťoučký kůň"));

    const embeddedFile = join(directory, "embedded-text.bin");
    const embedded = Buffer.concat([Buffer.from("MZ\0\0"), legacyText]);
    await writeFile(embeddedFile, embedded);
    const originalTime = (await stat(embeddedFile)).mtimeMs;
    await selectFile("#file", embeddedFile);
    await mode("Text");
    await configureText({ encoding: "windows-1251" });
    await mode("Hex");
    assert.equal(await runNamed("block.select-file-range", JSON.stringify({ offset: 4, length: legacyText.length })), "completed");
    await mode("Text");
    const originalPosition = await text("#position");
    await clickLabel("F8 Table");
    await poll("Text detection controls", async () => (await text("#dialog-title")) === "Text presentation");
    await clickFormButton("Detect file");
    await poll("binary file detection abstains", async () => (await text("#dialog-form")).includes("Binary signature"));
    await clickFormButton("Detect selection");
    await poll("embedded Windows-1250 detection", async () => {
        const report = await text('#dialog-form [role="status"]');
        return report.includes("windows-1250") && report.includes("Selection 0x0000000000000004") && report.includes("complete");
    });
    assert.equal(await evaluate('document.querySelector("#dialog-form select").value'), "windows-1251");
    await key("Escape");
    assert.equal(await text("#position"), originalPosition);
    assert.deepEqual(await readFile(embeddedFile), embedded);
    assert.equal((await stat(embeddedFile)).mtimeMs, originalTime);
    console.log("PASS: Chromium detected Windows-1250 in Auto and in a marked text range inside a binary while preserving the explicit profile and file.");

    const isoPatchFixture = join(directory, "iso-2022-jp-patch.bin");
    const isoPatchOriginal = Buffer.from("pre\x1b$B$\x22$\x24\x1b(BZ", "ascii");
    const isoPatchExpected = Buffer.from("preA\x1b$B$\x24\x1b(BZ", "ascii");
    await writeFile(isoPatchFixture, isoPatchOriginal);
    await selectFile("#file", isoPatchFixture);
    await mode("Text");
    await configureText({ encoding: "whatwg-iso-2022-jp" });
    const submitIsoPatch = (offset, length, input) => evaluate(`(() => {
        const form = document.querySelector("#dialog-form");
        const [offset, length] = form.querySelectorAll("input");
        offset.value = ${JSON.stringify(offset)};
        length.value = ${JSON.stringify(length)};
        form.querySelector("textarea").value = ${JSON.stringify(input)};
        form.requestSubmit();
    })()`);
    for (const apply of [false, true]) {
        if (apply) await key("e", true);
        else await runMenuAction("Edit", "edit.text-patch");
        await poll("the ISO-2022-JP patch form", async () =>
            (await text("#dialog-title")) === "Edit ISO-2022-JP text");
        await submitIsoPatch("6", "2", "A");
        await poll("checked ISO-2022-JP bytes before apply", () => evaluate(`
            (() => {
                const review = document.querySelector("#dialog-form pre");
                return !review?.hidden
                    && review.textContent.includes("0x0000000000000003 + 0x5")
                    && review.textContent.includes("41 1B 24 42")
                    && review.textContent.includes("+1  1B 24 42");
            })()
        `));
        assert(!(await text("#position")).includes("EDITMODE"));
        assert((await text("#viewport")).includes("preあいZ"));
        if (apply) await clickFormButton("Apply");
        else await key("Escape");
        await poll("the closed Text patch review", () => evaluate('document.querySelector("#popup").hidden'));
    }
    await poll("the staged checked Text patch", async () => (await text("#viewport")).includes("preAいZ"));
    await key("z", true);
    await poll("undo of the complete checked patch", async () => (await text("#viewport")).includes("preあいZ"));
    await key("y", true);
    await poll("redo of the complete checked patch", async () => (await text("#viewport")).includes("preAいZ"));
    await key("F9");
    await waitStatus("Modified in this browser session");
    await runMenuAction("File", "file.save-copy");
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("iso-2022-jp-patch.bin.patched", isoPatchExpected.length), isoPatchExpected);
    assert.deepEqual(await readFile(isoPatchFixture), isoPatchOriginal);
    await runMenuAction("File", "file.reload");
    await poll("confirmation for reloading the ISO-2022-JP file", async () =>
        (await text("#dialog-title")).includes("reload file"));
    await clickFormButton("Discard edits");
    await poll("the reloaded ISO-2022-JP session", async () => {
        const position = await text("#position");
        return position.includes(" Text ") && !position.includes("EDITMODE") && !position.includes("*");
    });
    await configureText({ encoding: "whatwg-iso-2022-jp" });
    await poll("the original ISO-2022-JP text after reload", async () => (await text("#viewport")).includes("preあいZ"));
    console.log("PASS: Chromium reviewed and canceled an ISO-2022-JP patch, then applied, undid, redid, and checked the exact downloaded bytes.");

    const roman = Buffer.from("\x1b(JY\\~\x1b(BZ", "ascii");
    const withKatakana = Buffer.concat([roman.subarray(0, 4), Buffer.from("\x1b(I1\x1b(J", "ascii"), roman.subarray(4)]);
    const deletedKatakana = Buffer.concat([withKatakana.subarray(0, 4), withKatakana.subarray(8)]);
    for (const { name, original, length, input, review, expected, glyphs } of [
        { name: "insert", original: roman, length: "0", input: "ｱ", review: "1B 28 49 31 1B 28 4A", expected: withKatakana, glyphs: "Yｱ¥‾Z" },
        { name: "delete", original: withKatakana, length: "4", input: "", review: "Length change -4 bytes", expected: deletedKatakana, glyphs: "Y¥‾Z" },
    ]) {
        const filename = `iso-2022-jp-${name}.bin`;
        const fixture = join(directory, filename);
        await writeFile(fixture, original);
        const originalTime = (await stat(fixture)).mtimeMs;
        await selectFile("#file", fixture);
        await mode("Text");
        await configureText({ encoding: "whatwg-iso-2022-jp" });
        await key("e", true);
        await poll(`the checked ISO-2022-JP ${name} form`, async () => (await text("#dialog-title")) === "Edit ISO-2022-JP text");
        if (name === "insert") {
            await submitIsoPatch("1", "1", "A");
            await poll("the rejection of a split designation", async () =>
                (await text('#dialog-form [role="alert"]')).includes("splits an ISO-2022-JP source unit"));
            assert(!(await text("#position")).includes("EDITMODE"));
        }
        await submitIsoPatch("4", length, input);
        await poll(`ISO-2022-JP ${name} review`, async () => (await text("#dialog-form pre")).includes(review));
        await clickFormButton("Apply");
        await poll(`staged ISO-2022-JP ${name}`, async () => (await text("#viewport")).includes(glyphs));
        await key("F9");
        await waitStatus("Modified in this browser session");
        await runMenuAction("File", "file.save-copy");
        await waitStatus("Patched copy ready");
        await click("#download");
        assert.deepEqual(await downloadBytes(`${filename}.patched`, expected.length), expected);
        assert.deepEqual(await readFile(fixture), original);
        assert.equal((await stat(fixture)).mtimeMs, originalTime);
        await runMenuAction("File", "file.reload");
        await poll(`confirmation for reloading the ISO-2022-JP ${name} fixture`, async () =>
            (await text("#dialog-title")).includes("reload file"));
        await clickFormButton("Discard edits");
        await poll(`the reloaded ISO-2022-JP ${name} fixture`, async () => {
            const position = await text("#position");
            return position.includes(" Text ") && !position.includes("EDITMODE") && !position.includes("*");
        });
    }
    console.log("PASS: Chromium rejected a split ISO-2022-JP designation and saved exact insertion and deletion copies with the Roman suffix intact.");

    const isoTextFixture = join(directory, "iso-2022-jp-seek.bin");
    const isoTextBytes = Buffer.alloc(4 * 1024 * 1024 + 3);
    isoTextBytes.set([0x1b, 0x24, 0x42]);
    isoTextBytes.fill(Buffer.of(0x24, 0x22), 3);
    isoTextBytes[0x300002] = 0x24;
    await writeFile(isoTextFixture, isoTextBytes);
    await selectFile("#file", isoTextFixture);
    await mode("Text");
    await configureText({ encoding: "whatwg-iso-2022-jp", lineFeed: "lf" });
    await goto("300001");
    await waitStatus("Esc shows raw bytes");
    await poll("incremental ISO-2022-JP progress", async () =>
        /[0-9A-F]+ \/ [0-9A-F]+/.test(await text("#status")));
    await key("Escape");
    await waitStatus("Text indexing canceled");
    await poll("Hex fallback at the requested offset", async () =>
        (await text("#position")).includes(" Hex ") &&
        (await text("#position")).includes("0000000000300001") &&
        (await text("#viewport")).includes("24"));
    await mode("Text");
    await poll("resumed ISO-2022-JP at the original byte offset", async () =>
        (await text("#position")).includes("0000000000300001") &&
        (await text("#viewport")).includes("い") &&
        !(await text("#status")).includes("Indexing"), 30_000);
    assert.deepEqual(await readFile(isoTextFixture), isoTextBytes);
    console.log("PASS: Chromium indexed a cold Text Goto in slices, exposed raw bytes on Escape, and resumed with unchanged source bytes.");

    const isoSearchFixture = join(directory, "iso-2022-jp-search.bin");
    const isoSearchBytes = Buffer.from("prefix Z\x1b(JQ\nZQ\nZ\x1b(BQ", "ascii");
    await writeFile(isoSearchFixture, isoSearchBytes);
    await selectFile("#file", isoSearchFixture);
    await mode("Text");
    await configureText({ encoding: "whatwg-iso-2022-jp" });
    await clickLabel("F7 Search");
    await submit("ZQ");
    await waitStatus("Match at 0000000000000007");
    await poll("the complete ISO-2022-JP Text highlight", () => evaluate(
        `[...document.querySelectorAll("#viewport .search")].map(cell => cell.textContent).join("") === "ZQ"`));
    await key("F7", false, false, true);
    await waitStatus("Match at 000000000000000D");
    await key("F7", false, false, true);
    await waitStatus("Match at 0000000000000010");
    await mode("Hex");
    assert.equal(await runNamed("block.select-file-range", '{"offset":13,"length":2}'), "completed");
    await mode("Text");
    await goto("10");
    await clickLabel("F7 Search");
    await evaluate(`(() => {
        const options = [...document.querySelectorAll("#dialog-form label")];
        for (const option of options) {
            if (["Backward", "Marked block only"].includes(option.textContent.trim())) {
                option.querySelector("input").checked = true;
            }
        }
    })()`);
    await submit("ZQ");
    await waitStatus("Match at 000000000000000D");
    assert.deepEqual(await readFile(isoSearchFixture), isoSearchBytes);
    console.log("PASS: Chromium found equivalent ISO-2022-JP text across designations, repeated by source span, and respected a backward marked range.");

    const cjkSearchFixture = join(directory, "shift-jis-search.bin");
    const cjkSearchBytes = Buffer.alloc(0x300003);
    cjkSearchBytes.fill(Buffer.of(0x82, 0xa0));
    cjkSearchBytes.set([0x82, 0xa6, 0xa6], 0x300000);
    await writeFile(cjkSearchFixture, cjkSearchBytes);
    await selectFile("#file", cjkSearchFixture);
    await mode("Text");
    await configureText({ encoding: "whatwg-shift-jis" });
    await clickLabel("F7 Search");
    await key("F3");
    assert(await evaluate(`[...document.querySelectorAll("#dialog-form label")]
        .some(label => label.textContent === "Ignore ASCII case"
            && label.querySelector("input:disabled:not(:checked)"))`));
    await cdpKey("F1", "F1");
    assert.equal((await helpContext())[3], "F3 Case — This encoding requires exact case.");
    await cdpKey("Escape", "Escape");
    await submit("ｦ");
    await waitStatus("Indexing search context");
    await key("Escape");
    await waitStatus("Search canceled");
    await waitPosition("0000000000000000");
    await clickLabel("F7 Search");
    await submit("ｦ");
    await waitPosition("0000000000300002");
    assert.deepEqual(await readFile(cjkSearchFixture), cjkSearchBytes);
    console.log("PASS: Chromium canceled CJK search context indexing and resumed at the valid character after rejecting a trail-byte match.");

    const selectedIsoFixture = join(directory, "iso-selected-strings.bin");
    const selectedIsoBytes = Buffer.alloc(0x300009);
    selectedIsoBytes.set([0x1b, 0x24, 0x42]);
    selectedIsoBytes.fill(Buffer.of(0x24, 0x22), 3);
    await writeFile(selectedIsoFixture, selectedIsoBytes);
    await selectFile("#file", selectedIsoFixture);
    await mode("Hex");
    const selectedIsoRange = JSON.stringify({ offset: 0x300001, length: 8 });
    assert.equal(await runNamed("block.select-file-range", selectedIsoRange), "completed");
    const runIsoStrings = async () => {
        await runMenuAction("Analyze", "tools.strings");
        await poll("the initial Strings collection to finish", async () => {
            const form = await text("#dialog-form");
            return (await text("#dialog-title")) === "Strings" &&
                (form.includes("Collection complete") || form.includes("No matching strings"));
        });
        await evaluate(`(() => {
            document.querySelector('select[aria-label="String encoding"]').value = "whatwg-iso-2022-jp";
            document.querySelector('select[aria-label="String collection scope"]').value = "selection";
            document.querySelector("#dialog-form").requestSubmit();
        })()`);
    };
    await runIsoStrings();
    await poll("Strings context progress", async () => (await text("#dialog-form")).includes("Indexing text context"));
    await key("Escape");
    await poll("the canceled Strings dialog", () => evaluate('document.querySelector("#popup").hidden'));
    await runIsoStrings();
    const collectedStrings = 'select[aria-label="Collected strings"]';
    await poll("the complete selected strings", async () =>
        (await text("#dialog-form")).includes("Collection complete") &&
        (await text(collectedStrings)).includes("ああああ"));
    assert.match(await text(collectedStrings), /0000000000300001\+8.*ああああ/);
    await key("Escape");
    assert.deepEqual(await readFile(selectedIsoFixture), selectedIsoBytes);
    console.log("PASS: Chromium canceled ISO-2022-JP Strings context indexing and recovered the selected glyphs with the exact source span.");

    const big5Fixture = join(directory, "big5-screen.bin");
    const big5Bytes = Buffer.of(0x41, 0x88, 0xa3, 0x42, 0x0d, 0x0a, 0x43);
    await writeFile(big5Fixture, big5Bytes);
    await selectFile("#file", big5Fixture);
    await mode("Text");
    await configureText({ encoding: "whatwg-big5" });
    await poll("Big5 decoding two scalars into one displayed cell", async () =>
        (await text("#viewport")).includes("Aê\u0304B"));
    await goto("3");
    await key("e", true);
    await poll("the Big5 Text edit transaction", async () => (await text("#position")).includes("EDITMODE"));
    await key("Z");
    await poll("the staged change after the combined Big5 cell", async () =>
        (await text("#viewport")).includes("Aê\u0304Z"));
    assert.deepEqual(await evaluate(`[...document.querySelector("#viewport .row").children]
        .slice(1, 4).map((cell) => cell.textContent)`), ["A", "ê\u0304", "Z"]);
    const big5EditPosition = await text("#position");
    const big5Screen = "big5-screen.bin.screen.txt";
    await requestScreenDownload(big5Screen, () => runMenuAction("File", "view.export-screen"));
    await click("#download");
    const big5Snapshot = await downloadBytes(big5Screen, 7);
    const firstLineEnd = big5Snapshot.indexOf("\r\n");
    assert(firstLineEnd >= 3);
    assert.deepEqual(big5Snapshot.subarray(0, 3), Buffer.of(0x41, 0x88, 0x5a));
    assert(big5Snapshot.subarray(3, firstLineEnd).every((byte) => byte === 0x20));
    assert.equal(big5Snapshot[firstLineEnd + 2], 0x43);
    assert.equal(await text("#position"), big5EditPosition);
    await runMenuAction("File", "file.save-copy");
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("big5-screen.bin.patched", big5Bytes.length),
        Buffer.of(0x41, 0x88, 0xa3, 0x5a, 0x0d, 0x0a, 0x43));
    assert.deepEqual(await readFile(big5Fixture), big5Bytes);
    await discardEdits();
    await waitEditExit();
    console.log("PASS: Chromium exports one byte per Big5 display cell and downloads the staged source edit separately.");

    const lowNibbleInput = Buffer.from([0x91, 0x40, 0x41]);
    const lowNibbleFixture = join(directory, "low-nibble.bin");
    await writeFile(lowNibbleFixture, lowNibbleInput);
    await selectFile("#file", lowNibbleFixture);
    await mode("Hex");
    await key("F3");
    await poll("the low-nibble edit mode", async () =>
        (await text("#position")).includes("EDITMODE"));
    await key("ArrowRight");
    await poll("the low-nibble caret", async () =>
        (await text("#viewport .caret")) === "1");
    await key("2");
    await poll("the independent low-nibble overwrite", async () =>
        (await text("#position")).includes("EDITMODE *") && (await text("#position")).includes("0000000000000001"));
    await key("ArrowLeft");
    await poll("the edited byte selected for Calculator", async () =>
        (await text("#position")).includes("0000000000000000"))
        .catch(async (error) => {
            throw new Error(`${error.message}: ${JSON.stringify(await evaluate(`({
                position: document.querySelector("#position").textContent,
                status: document.querySelector("#status").textContent,
                row: document.querySelector("#viewport .row")?.textContent,
                caret: document.querySelector("#viewport .caret")?.textContent,
                changed: document.querySelector("#viewport .changed")?.textContent,
            })`))}`);
        });
    await key("=", false, true);
    await poll("Calculator from its HIEW keyboard route", async () =>
        (await text("#dialog-title")) === "Calculator");
    await evaluate(`(() => {
        const field = document.querySelector('#dialog-form input[type="text"]');
        field.value = "12+34";
        field.setSelectionRange(0, 2);
    })()`);
    await key("F1");
    await poll("Help nested over Calculator", async () => (await text("#dialog-title")) === "Help");
    await checkPrompt("Calculator");
    await evaluate('document.querySelector("#terminal").style.width = "760px"');
    await delay(50);
    await key("Escape");
    await poll("the restored Calculator", async () => (await text("#dialog-title")) === "Calculator");
    assert.deepEqual(await evaluate(`(() => {
        const field = document.querySelector('#dialog-form input[type="text"]');
        return [field.value, field.selectionStart, field.selectionEnd, document.activeElement === field];
    })()`), ["12+34", 0, 2, true]);
    const calculatorPaste = (value) => evaluate(`(() => {
        const field = document.querySelector('#dialog-form input[type="text"]');
        const data = new DataTransfer();
        data.setData("text/plain", ${JSON.stringify(value)});
        field.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
        return field.value;
    })()`);
    assert.equal(await calculatorPaste("7t"), "7t+34");
    await evaluate(`(() => {
        const field = document.querySelector('#dialog-form input[type="text"]');
        field.setSelectionRange(0, 2);
    })()`);
    assert.equal(await calculatorPaste("1\n2"), "7t+34");
    assert((await text('#dialog-form [role="alert"]')).includes("control"));
    await evaluate(`(() => {
        const field = document.querySelector('#dialog-form input[type="text"]');
        field.value = "@B";
        document.querySelector("#dialog-form").requestSubmit();
    })()`);
    await poll("Calculator reading the pending low-nibble byte", async () =>
        (await text(".calculator-result")).startsWith("0000000000000092"));
    await evaluate(`(() => {
        const field = document.querySelector('#dialog-form input[type="text"]');
        field.value = "7FFFFFFFFFFFFFFF+1";
        document.querySelector('#dialog-form input[type="checkbox"]').checked = true;
        document.querySelector("#dialog-form").requestSubmit();
    })()`);
    await poll("the explicit checked Calculator error", async () =>
        (await text("#dialog-title")) === "Calculator [checked i64]" &&
        (await text('#dialog-form [role="alert"]')).includes("overflow"));
    await checkHelpTopic("calculator");
    await evaluate(`(() => {
        const field = document.querySelector('#dialog-form input[type="text"]');
        field.value = "-7t/3t";
        document.querySelector('#dialog-form input[type="checkbox"]').checked = false;
        document.querySelector("#dialog-form").requestSubmit();
    })()`);
    await poll("Calculator correction without retyping the panel", async () =>
        (await text("#dialog-title")) === "Calculator" &&
        (await text(".calculator-result")).startsWith("FFFFFFFFFFFFFFFE"));
    await key("Escape");
    await poll("Calculator dismissal preserves the edit", async () =>
        await evaluate('document.querySelector("#popup").hidden') &&
        (await text("#position")).includes("EDITMODE *"));
    await evaluate('document.querySelector("#terminal").style.width = ""');
    await key("k", true);
    await poll("Calculator portable keyboard alternative", async () =>
        (await text("#dialog-title")) === "Calculator");
    await key("Escape");
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("low-nibble.bin.patched", lowNibbleInput.length),
        Buffer.from([0x92, 0x40, 0x41]));
    assert.deepEqual(await readFile(lowNibbleFixture), lowNibbleInput);
    await discardEdits();
    await poll("the independent low-nibble edit was discarded", async () =>
        !(await text("#position")).includes("EDITMODE"));
    const calculate = async (expression, expected) => {
        await key("k", true);
        await poll("Calculator for the last result", async () => (await text("#dialog-title")) === "Calculator");
        await evaluate(`(() => {
            document.querySelector('#dialog-form input[type="text"]').value = ${JSON.stringify(expression)};
            document.querySelector("#dialog-form").requestSubmit();
        })()`);
        await poll(`the result of ${expression}`, async () => (await text("#dialog-form")).includes(expected));
        await key("Escape");
    };
    const dialogEntry = () => evaluate('document.querySelector("#dialog-form input").value');
    const typeEntry = async (entry) => {
        await selectDialogText(0, 0, (await dialogEntry()).length);
        for (const character of entry) await cdp("Input.insertText", { text: character });
        return dialogEntry();
    };
    await calculate("1+1", "0000000000000002");
    await calculate("$*$-3", "0000000000000001");
    await calculate("1/0", "zero");
    await key("F5");
    await poll("Goto for the last result", async () => (await text("#dialog-title")) === "Goto");
    for (const [entry, expected] of [
        ["$", "0000000000000001h"], ["12$", "0000000000000001h"], ["+5$", "+0000000000000001h"],
        ["-$", "-0000000000000001h"], [".$", ".0000000000000001h"],
    ]) assert.equal(await typeEntry(entry), expected, entry);
    await selectDialogText(0, 0, 19);
    assert.equal((await pasteActiveDialogText("$"))[0], "0000000000000001h");
    await clickFormButton("Enter");
    await waitPosition("0000000000000001");
    console.log("PASS: Chromium entered the last Calculator result with $ in Goto and kept it after an error.");
    console.log("PASS: Chromium committed and downloaded an independent low-nibble overwrite, and Calculator preserved nested state, pending bytes, checked errors, and data-only paste.");

    const viewportInput = Buffer.alloc(1024, 0x91);
    const viewportFixture = join(directory, "viewport.bin");
    await writeFile(viewportFixture, viewportInput);
    await selectFile("#file", viewportFixture);
    await poll("the viewport fixture", async () => (await text("#filename")) === "viewport.bin");
    await mode("Hex");
    await key("F3");
    await poll("the Hex viewport edit", async () => (await text("#position")).includes("EDITMODE"));
    const viewportRowCount = await evaluate(`(() => {
        const viewport = document.querySelector("#viewport");
        const rows = [...viewport.children];
        const address = rows[0].children[1];
        const observer = new MutationObserver(() => { viewportProbe.remounted = true; });
        window.viewportProbe = { rows, address, observer, remounted: false };
        observer.observe(viewport, { childList: true });
        return rows.length;
    })()`);
    assert(viewportRowCount > 2);
    const assertStableViewport = async () => {
        assert(await evaluate(`(() => {
            const viewport = document.querySelector("#viewport");
            const { rows, address, remounted } = window.viewportProbe;
            return !remounted && viewport.children.length === rows.length &&
                rows.every((row, i) => row === viewport.children[i]) &&
                address === rows[0].children[1] && address.textContent.trim() === "00000000:" &&
                document.activeElement === document.querySelector("#terminal");
        })()`), "Hex updates keep the viewport rows, address cell, and editor focus");
    };
    const changedHex = (value) => evaluate(`
        document.querySelector("#viewport .row .changed")?.textContent === ${JSON.stringify(value)}
    `);
    await key("A");
    await poll("the high-nibble preview", () => changedHex("A"));
    await waitPosition("0000000000000000");
    await assertStableViewport();
    await key("Backspace");
    await poll("Backspace restored the pending high nibble", async () =>
        !(await text("#position")).includes("*") && !await changedHex("A"));
    await waitPosition("0000000000000000");
    await assertStableViewport();
    await key("Backspace");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("*"));
    await key("A");
    await poll("the repeated high-nibble preview", () => changedHex("A"));
    await key("5");
    await waitPosition("0000000000000001");
    assert(await changedHex("A5"));
    await assertStableViewport();
    await key("z", true);
    await poll("undo restored the independently edited low nibble", () => changedHex("A1"));
    assert((await text("#position")).includes("EDITMODE *"));
    await assertStableViewport();
    await key("z", true);
    await poll("second undo removed the changed byte", async () => !(await text("#position")).includes("*"));
    assert(!await changedHex("A5"));
    await assertStableViewport();
    await key("y", true);
    await poll("redo restored the high nibble", () => changedHex("A1"));
    await key("y", true);
    await poll("second redo restored the low nibble", () => changedHex("A5"));
    await assertStableViewport();
    await evaluate("window.viewportProbe.observer.disconnect(); delete window.viewportProbe");
    await resizePage(680, 320);
    await poll("the smaller viewport", () =>
        evaluate(`document.querySelector("#viewport").children.length < ${viewportRowCount}`));
    assert(await changedHex("A5"));
    await waitPosition("0000000000000001");
    await restorePage();
    await poll("the restored viewport", () =>
        evaluate(`document.querySelector("#viewport").children.length === ${viewportRowCount}`));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    const viewportExpected = Buffer.from(viewportInput);
    viewportExpected[0] = 0xa5;
    assert.deepEqual(await downloadBytes("viewport.bin.patched", viewportExpected.length), viewportExpected);
    assert.deepEqual(await readFile(viewportFixture), viewportInput);
    await discardEdits();
    await poll("the viewport edit was discarded", async () => !(await text("#position")).includes("EDITMODE"));
    await selectFile("#file", join(downloads, "viewport.bin.patched"));
    await mode("Hex");
    await poll("the downloaded patch reopened as a clean baseline", async () =>
        (await text("#filename")) === "viewport.bin.patched" &&
        !(await text("#position")).includes("EDITMODE") &&
        (await text("#viewport")).includes("A5 91 91 91"));

    const pointerFixture = join(directory, "pointer.bin");
    const pointerOriginal = Buffer.from([0x41, 0x42, 0x43, 0x44]);
    await writeFile(pointerFixture, pointerOriginal);
    await selectFile("#file", pointerFixture);
    await poll("the pointer fixture", async () => (await text("#filename")) === "pointer.bin");
    await mode("Hex");
    const cellPoint = (index, fraction = 0.5, row = 1, rowBottom = false) => evaluate(`(() => {
        const cell = document.querySelector("#viewport .row:nth-child(${row}) span:nth-child(${index})");
        const rect = cell.getBoundingClientRect();
        const y = ${rowBottom} ? cell.parentElement.getBoundingClientRect().bottom - 0.8 : rect.y + rect.height / 2;
        return { x: rect.x + rect.width * ${fraction}, y };
    })()`);
    const mouse = (type, where, button = "left", buttons = 0, clickCount = 1, modifiers = 0) => cdp("Input.dispatchMouseEvent", {
        type, ...where, button, buttons, clickCount, modifiers,
    });
    const press = async (where, button = "left") => {
        await mouse("mousePressed", where, button, { left: 1, right: 2, middle: 4 }[button]);
        await mouse("mouseReleased", where, button);
    };
    const byteThree = await cellPoint(9);
    const byteOne = await cellPoint(5);
    await press(await cellPoint(7, 0.5, 1, true));
    await waitPosition("0000000000000002");
    await mouse("mousePressed", byteOne, "left", 1);
    await key("ArrowRight");
    await waitPosition("0000000000000003");
    await mouse("mouseReleased", byteOne);
    await waitPosition("0000000000000001");
    // Interleave a cursor-only worker frame ahead of the click, before the
    // corresponding repaint can be processed by the page.
    await evaluate(`(() => {
        const post = Worker.prototype.postMessage;
        Worker.prototype.postMessage = function(message, ...rest) {
            if (message.kind === "gesture" && message.command.action === "point") {
                Worker.prototype.postMessage = post;
                post.call(this, { kind: "command", command: { action: "move", direction: 1 } });
            }
            return post.call(this, message, ...rest);
        };
    })()`);
    await press(await cellPoint(3));
    await waitPosition("0000000000000000");
    // A real mode change invalidates a gesture queued from the former layout.
    await evaluate(`(() => {
        const post = Worker.prototype.postMessage;
        Worker.prototype.postMessage = function(message, ...rest) {
            if (message.kind === "gesture" && message.command.action === "point") {
                Worker.prototype.postMessage = post;
                post.call(this, { kind: "command", command: { action: "mode", mode: "text" } });
            }
            return post.call(this, message, ...rest);
        };
    })()`);
    await press(byteThree);
    await poll("Text replacing the pointed Hex layout", async () => (await text("#position")).includes(" Text "));
    await mode("Hex");
    await waitPosition("0000000000000000");
    await press(await cellPoint(4, 0.2));
    await waitPosition("0000000000000000");
    const separator = await cellPoint(4, 0.8);
    await press(separator);
    await waitPosition("0000000000000001");
    await mouse("mousePressed", byteThree, "left", 1);
    await mouse("mouseMoved", byteOne, "left", 1);
    await mouse("mouseReleased", byteOne);
    await waitStatus("Block marked");
    await waitPosition("0000000000000001");
    assert.equal(await evaluate("getSelection().toString()"), "");
    await press(byteOne, "middle");
    await waitPosition("0000000000000000");
    await mouse("mousePressed", byteOne, "left", 1);
    await mouse("mouseMoved", byteThree, "left", 1);
    await mouse("mouseReleased", byteThree);
    await waitStatus("Block marked");
    await waitPosition("0000000000000001");
    // Double-click and drag from a separator with an existing block on screen.
    // The browser must not paint its text selection over the byte selection.
    await press(separator);
    await mouse("mousePressed", separator, "left", 1, 2);
    await mouse("mouseMoved", byteThree, "left", 1);
    await mouse("mouseReleased", byteThree, "left", 0, 2);
    await poll("the block selected from the separator", () => evaluate(`
        String([...document.querySelectorAll("#viewport .marked")].map((cell) => cell.textContent)) === "43,44,C,D"`));
    assert.equal(await evaluate("getSelection().toString()"), "");
    await press(await cellPoint(7));
    await waitPosition("0000000000000002");
    await press(await cellPoint(8, 0.2));
    await waitPosition("0000000000000002");
    await cdp("Input.dispatchMouseEvent", { type: "mouseWheel", ...byteOne, deltaY: 120, deltaX: 0 });
    await waitPosition("0000000000000003");
    await key("F1");
    await poll("pointer isolation Help panel", async () => (await text("#dialog-title")).includes("Help"));
    await press(byteOne);
    await waitPosition("0000000000000003");
    await key("Escape");
    await goto("1");
    await key("F3");
    await poll("pointer Hex edit", async () => (await text("#position")).includes("EDITMODE"));
    await press(await cellPoint(6, 0.2));
    await waitPosition("0000000000000001");
    await key("a");
    await waitPosition("0000000000000002");
    await press(await cellPoint(6, 0.8));
    await key("b");
    await press(await cellPoint(10));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("pointer.bin.patched", 4), Buffer.from([0x41, 0x4A, 0xB3, 0x44]));
    assert.deepEqual(await readFile(pointerFixture), pointerOriginal);
    await discardEdits();
    await poll("pointer edit discarded", async () => !(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium hit the full Hex cell and both separator halves, preserved clicks across cursor-only frames, isolated Help, and edited only the targeted high and low digits.");

    // The canvas owns right-click even where no byte action is available.
    // Use this short fixture so both row padding and rows beyond EOF are real.
    const canvasState = [await text("#position"), await text("#viewport")];
    const canvasPoints = await evaluate(`(() => {
        const viewport = document.querySelector("#viewport");
        const row = viewport.firstElementChild;
        const rect = viewport.getBoundingClientRect();
        const stage = document.querySelector("#editor-stage").getBoundingClientRect();
        const center = (node) => {
            const box = node.getBoundingClientRect();
            return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
        };
        const blank = [...row.children].find((cell) => /^[- ]+$/.test(cell.textContent));
        return [
            { name: "Hex address", ...center(row.children[1]), menu: true, offset: 0 },
            { name: "separator left half", x: center(blank).x - 2, y: center(blank).y, menu: true, offset: 0 },
            { name: "separator right half", x: center(blank).x + 2, y: center(blank).y, menu: true, offset: 1 },
            { name: "empty row tail", x: rect.right - 4, y: center(row).y, menu: false },
            { name: "empty rows beyond EOF", x: rect.x + rect.width / 2, y: rect.bottom - 4, menu: false },
            { name: "editor padding", x: stage.x + 3, y: stage.y + 3, menu: false },
        ];
    })()`);
    const ownedContext = async (point) => {
        await evaluate(`(() => {
            globalThis.canvasContextForTest = null;
            document.addEventListener("contextmenu", (event) => {
                setTimeout(() => { globalThis.canvasContextForTest = {
                    trusted: event.isTrusted, prevented: event.defaultPrevented,
                }; }, 0);
            }, { once: true, capture: true });
        })()`);
        await press(point, "right");
        assert.deepEqual(await poll("a trusted canvas context event", () => evaluate("canvasContextForTest")),
            { trusted: true, prevented: true });
        assert.deepEqual([await text("#position"), await text("#viewport")], canvasState);
    };
    for (const point of canvasPoints) {
        await ownedContext({ x: point.x, y: point.y });
        assert.equal(await menuVisible("editor-context-menu"), point.menu, point.name);
        if (point.menu) {
            assert.equal(await text("#editor-context-menu .workspace-menu-heading strong"), "Byte at 0x" + point.offset);
            const itemPoint = await evaluate(`(() => {
                const rect = document.querySelector('#editor-context-menu [role="menuitem"]').getBoundingClientRect();
                return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
            })()`);
            await ownedContext(itemPoint);
            assert.equal(await menuVisible("editor-context-menu"), true);
            await cdpKey("Escape", "Escape");
        }
    }
    assert.deepEqual(await readFile(pointerFixture), pointerOriginal);
    console.log("PASS: Chromium suppressed native context menus on actual Hex addresses, byte gaps, empty rows and editor padding; repeated menu clicks preserved the cursor and exact source bytes.");

    // Desktop context menus are additive to the shared actions. Observe real
    // worker frames so opening/dismissing cannot silently move a block or byte.
    const contextFixture = join(directory, "context-menu.bin");
    const contextOriginal = Buffer.from(Array.from({ length: 4096 }, (_, index) => 0x41 + index % 26));
    await writeFile(contextFixture, contextOriginal);
    await evaluate(`(() => {
        const post = Worker.prototype.postMessage;
        Worker.prototype.postMessage = function(message, ...options) {
            if (message?.kind === "open" && message.file?.name === "context-menu.bin") {
                globalThis.contextWorkerForTest = this;
                globalThis.contextRepliesForTest = [];
                this.addEventListener("message", ({ data }) => {
                    if (data.kind === "frame") globalThis.contextFrameForTest = data;
                    if (data.requestId !== undefined) globalThis.contextRepliesForTest.push(data);
                });
                Worker.prototype.postMessage = post;
            }
            return Reflect.apply(post, this, [message, ...options]);
        };
    })()`);
    await selectFile("#file", contextFixture);
    await mode("Hex");
    await waitRenderedViewport("contextFrameForTest", null, "the rendered context fixture");

    // Both Hex columns must mark the same inclusive range across a row
    // boundary, even when the browser would select text from a separator.
    const firstRowByte = await cellPoint(10, 0.8);
    const secondRowByte = await cellPoint(12, 0.2, 2);
    const rowWidth = await evaluate(`contextFrameForTest.frame.lines[0]
        .filter((cell) => cell.hit?.column === "high").length`);
    const blockIsRendered = () => evaluate(`(() => {
        const { block_marked, block_offset, block_length, lines } = contextFrameForTest.frame;
        const rows = document.querySelectorAll("#viewport .row");
        const expected = Array.from({ length: ${rowWidth + 1} }, (_, index) => index + 4);
        const offsets = (column) => lines.flatMap((line, y) => line.flatMap((cell, x) => {
            const span = rows[y]?.children[x];
            // The caret uses its own style at the first byte of this block.
            return cell.hit?.column === column && span?.matches(".marked, .selected")
                ? [Number(cell.hit.offset)] : [];
        }));
        return block_marked && BigInt("0x" + block_offset) === 4n
            && BigInt("0x" + block_length) === BigInt(${rowWidth + 1})
            && String(offsets("high")) === String(expected)
            && String(offsets("ascii")) === String(expected);
    })()`);
    const liveBlock = () => evaluate(`(() => {
        const { block_marked, lines } = contextFrameForTest.frame;
        const viewport = document.querySelector("#viewport");
        const hex = [], ascii = [];
        for (const [y, line] of lines.entries()) {
            for (const [x, cell] of line.entries()) {
                if (!viewport.children[y]?.children[x]?.hasAttribute("data-block-preview")) continue;
                (cell.hit.column === "ascii" ? ascii : hex).push(cell.hit.offset);
            }
        }
        return { hex, ascii, block_marked };
    })()`);
    const expectedDrag = Array.from({ length: rowWidth + 1 }, (_, index) => index + 4);
    for (const [start, end, anchor] of [[firstRowByte, secondRowByte, 4], [secondRowByte, firstRowByte, rowWidth + 4]]) {
        await mouse("mousePressed", start, "left", 1);
        await mouse("mouseMoved", end, "left", 1);
        assert.deepEqual(await liveBlock(), { hex: expectedDrag, ascii: expectedDrag, block_marked: false });
        await mouse("mouseMoved", start, "left", 1);
        assert.deepEqual(await liveBlock(), { hex: [anchor], ascii: [anchor], block_marked: false });
        await mouse("mouseMoved", end, "left", 1);
        await mouse("mouseReleased", end);
        await poll("the matching marked bytes in both Hex columns", blockIsRendered);
        assert.equal((await liveBlock()).hex.length, 0);
        assert.equal(await evaluate("getSelection().toString()"), "");
        await runNamed("block.clear");
        await poll("the cleared Hex block", () => evaluate("!contextFrameForTest.frame.block_marked"));
    }
    const edges = await evaluate(`(() => {
        const viewport = document.querySelector("#viewport");
        const { top, bottom } = viewport.getBoundingClientRect();
        return { top: top - 4, bottom: Math.min(innerHeight - 2, bottom + 4), rows: viewport.children.length };
    })()`);
    assert(edges.rows >= 4, "the desktop viewport contains scrollbar arrows and a track");
    const above = { ...firstRowByte, y: edges.top };
    const below = { ...firstRowByte, y: edges.bottom };
    const renderedStart = () => evaluate("contextFrameForTest.frame.lines[0].find((cell) => cell.hit)?.hit.offset");
    const initialTop = await renderedStart();
    await mouse("mousePressed", firstRowByte, "left", 1);
    await mouse("mouseMoved", below, "left", 1);
    await poll("multiple Hex rows auto-scrolled below the viewport", async () =>
        (await renderedStart()) >= initialTop + 2 * rowWidth);
    const belowPreview = await liveBlock();
    assert.deepEqual(belowPreview.hex, belowPreview.ascii);
    assert(!belowPreview.block_marked && belowPreview.hex[0] > initialTop);
    await mouse("mouseReleased", below);
    await poll("the block beyond the initial Hex viewport commits", () => evaluate(`
        contextFrameForTest.frame.block_offset === "0000000000000004"
        && parseInt(contextFrameForTest.frame.block_length, 16) > (${edges.rows} - 1) * ${rowWidth}`));
    const blockBeforeCancel = await evaluate("contextFrameForTest.frame.block_length");
    const scrolledTop = await renderedStart();
    assert(scrolledTop > initialTop, "committing a block must keep the scrolled viewport");
    await mouse("mousePressed", secondRowByte, "left", 1);
    await mouse("mouseMoved", above, "left", 1);
    await poll("Hex drag auto-scrolled upward", async () => (await renderedStart()) < scrolledTop);
    await key("Escape");
    await mouse("mouseReleased", above);
    assert.equal((await liveBlock()).hex.length, 0);
    assert.equal(await evaluate("contextFrameForTest.frame.block_length"), blockBeforeCancel);

    const trackEnd = await cellPoint(1, 0.5, edges.rows - 1);
    const trackStart = await cellPoint(1, 0.5, 2);
    await press(trackEnd);
    await waitPosition("0000000000000FFF");
    assert.equal(await text(`#viewport .row:nth-child(${edges.rows - 1}) .edge`), "▓");
    await mouse("mousePressed", trackEnd, "left", 1);
    await mouse("mouseMoved", trackStart, "left", 1);
    await mouse("mouseReleased", trackStart);
    await waitPosition("0000000000000000");
    await press(await cellPoint(1, 0.5, edges.rows));
    await waitPosition(rowWidth.toString(16).toUpperCase().padStart(16, "0"));
    await press(await cellPoint(1));
    await waitPosition("0000000000000000");

    const textStart = await cellPoint(3, 0.1);
    const textEnd = await cellPoint(7, 0.9);
    await mouse("mousePressed", textStart, "left", 1, 1, 8);
    await mouse("mouseMoved", textEnd, "left", 1, 1, 8);
    await mouse("mouseReleased", textEnd, "left", 0, 1, 8);
    assert.match(await evaluate("getSelection().toString()"), /41 42 43/);
    await evaluate(`document.addEventListener("copy", (event) => {
        globalThis.hexCopyForTest = { trusted: event.isTrusted, text: getSelection().toString() };
        event.preventDefault();
    }, { once: true })`);
    // Headless Chromium leaves application-level clipboard shortcuts to its
    // host. Verify both chords are passed through, then invoke native copy.
    for (const modifier of ["metaKey", "ctrlKey"]) {
        assert(await evaluate(`document.querySelector("#terminal").dispatchEvent(new KeyboardEvent("keydown", {
            key: "c", code: "KeyC", ${modifier}: true, bubbles: true, cancelable: true,
        }))`));
    }
    assert(await evaluate("document.execCommand('copy')"));
    const copied = await evaluate("globalThis.hexCopyForTest");
    assert(copied.trusted && /41 42 43/.test(copied.text));
    assert.equal(await evaluate("contextFrameForTest.frame.block_length"), blockBeforeCancel);
    await press(textStart);
    assert.equal(await evaluate("getSelection().toString()"), "");
    await runNamed("block.clear");
    await poll("the cleared scrolled Hex block", () => evaluate("!contextFrameForTest.frame.block_marked"));
    console.log("PASS: Chromium previewed Hex blocks during both drag directions, shrank to one byte, auto-scrolled past the viewport, canceled cleanly, used the left scrollbar, and selected screen text only with Shift.");

    const contextItem = (id) => `#editor-context-menu [role="menuitem"][data-context-action="${id}"]`;
    const contextSnapshot = () => evaluate(`(() => {
        const frame = globalThis.contextFrameForTest.frame;
        return { cursor: frame.cursor, mode: frame.mode, editing: frame.editing, dirty: frame.dirty,
            generation: frame.generation, block: [frame.block_marked, frame.block_offset, frame.block_length],
            position: document.querySelector("#position").textContent,
            row: document.querySelector("#viewport .row").innerHTML };
    })()`);
    const openContext = async (point) => {
        await press(point, "right");
        await poll("the desktop editor context menu", () => menuVisible("editor-context-menu"));
    };
    const invokeContext = async (id) => {
        assert.equal(await evaluate(`document.querySelector(${JSON.stringify(contextItem(id))}).getAttribute("aria-disabled")`), "false");
        await click(contextItem(id));
    };
    const contextGoto = async (offset) => {
        const previous = await evaluate('contextFrameForTest.frameId');
        await goto(offset);
        await poll("the acknowledged context fixture navigation", () => evaluate(`contextFrameForTest.frameId > ${previous}`));
    };
    let beforeContextResize = await renderedViewport("contextFrameForTest");
    await click("#shell-workspace-mode");
    await poll("the hidden function bar for context scenarios", () => evaluate('document.body.dataset.workspaceMode === "browser"'));
    await waitRenderedViewport("contextFrameForTest", beforeContextResize, "the rendered hidden function bar");
    await runNamed("block.select-file-range", '{"offset":1,"length":2}');
    await contextGoto("0");
    const selectedContext = await contextSnapshot();
    assert.equal(selectedContext.block[0], true);
    await openContext(await cellPoint(7));
    assert.deepEqual(await contextSnapshot(), selectedContext);
    assert.equal(await evaluate(`document.querySelector(${JSON.stringify(contextItem("block.copy"))}).getAttribute("aria-disabled")`), "false");
    assert.equal(await evaluate(`document.querySelector(${JSON.stringify(contextItem("edit.undo"))}).getAttribute("aria-disabled")`), "true");
    await evaluate(`document.querySelector(${JSON.stringify(contextItem("edit.undo"))}).focus()`);
    assert.equal(await evaluate('document.activeElement.dataset.contextAction'), "edit.undo");
    await cdpKey("Enter", "Enter", 0, "\r");
    assert.equal(await menuVisible("editor-context-menu"), true);
    assert.deepEqual(await contextSnapshot(), selectedContext);
    await invokeContext("block.copy");
    await poll("context Copy block uses the existing selection", async () => (await text("#dialog-title")) === "Copy block");
    await checkHelpTopic("blocks");
    assert.deepEqual(await contextSnapshot(), selectedContext);
    await cdpKey("Escape", "Escape");
    await runNamed("block.clear");
    await contextGoto("0");
    const unselectedContext = await contextSnapshot();
    await openContext(await cellPoint(9));
    assert.deepEqual(await contextSnapshot(), unselectedContext);
    await invokeContext("navigate.context-target");
    await waitPosition("0000000000000003");
    assert.deepEqual(await readFile(contextFixture), contextOriginal);
    await openContext(await cellPoint(10, 0.8));
    await invokeContext("context.mark-byte");
    await poll("one physical byte marked from the Hex context menu", () => evaluate(`
        contextFrameForTest.frame.block_offset === "0000000000000004"
        && contextFrameForTest.frame.block_length === "1"`));
    const editDigit = await cellPoint(10, 0.2);
    await press(editDigit);
    await mouse("mousePressed", editDigit, "left", 1, 2);
    await mouse("mouseReleased", editDigit, "left", 0, 2);
    await poll("a double-click enters Hex editing at the pointed low digit", () => evaluate(`
        contextFrameForTest.frame.editing && contextFrameForTest.frame.low_nibble
        && contextFrameForTest.frame.cursor === "0000000000000003"`));
    await key("a");
    await poll("double-click editing only changed the pointed low digit", async () =>
        /41 42 43 4A/.test(await text("#viewport .row")));
    await cdpKey("F9", "F9");
    await waitStatus("Modified in this browser session");
    assert.equal((await contextSnapshot()).editing, false);
    await runMenuAction("File", "file.save-copy");
    await waitStatus("Patched copy ready");
    await click("#download");
    const pointerSaved = Buffer.from(contextOriginal);
    pointerSaved[3] = 0x4a;
    assert.deepEqual(await downloadBytes("context-menu.bin.patched", pointerSaved.length), pointerSaved);
    assert.deepEqual(await readFile(contextFixture), contextOriginal);
    await rm(join(downloads, "context-menu.bin.patched"));
    await runMenuAction("File", "file.reload");
    await poll("reload protects the saved pointer edit", async () => (await text("#dialog-title")).includes("reload file"));
    await clickFormButton("Discard edits");
    await poll("the original Text session after pointer edit reload", async () => (await text("#position")).includes(" Text "));
    await mode("Hex");
    console.log("PASS: Chromium kept context clicks inert, marked one byte from the menu, and saved the exact low-nibble double-click edit without changing the original file.");

    const beginContextEditAndType = (stale = false) => evaluate(`(() => {
        const action = document.querySelector(${JSON.stringify(contextItem("edit.begin"))});
        const post = Worker.prototype.postMessage;
        if (${stale}) {
            Worker.prototype.postMessage = function(message) {
                if (message.startsHexEdit) {
                    // This command publishes a new frame before the captured
                    // pointer request reaches the same worker.
                    post.call(this, { kind: "command", command: { action: "begin" } });
                }
                return post.call(this, message);
            };
        }
        try {
            action.click();
            const editor = document.querySelector("#terminal");
            const keys = ${stale} ? ["a", "F9"] : ["a"];
            const prevented = keys.map((value) => {
                const key = new KeyboardEvent("keydown", { key: value, bubbles: true, cancelable: true });
                editor.dispatchEvent(key);
                editor.dispatchEvent(new KeyboardEvent("keyup", { key: value, bubbles: true }));
                return key.defaultPrevented;
            });
            return { prevented, editing: contextFrameForTest.frame.editing };
        } finally {
            Worker.prototype.postMessage = post;
        }
    })()`);
    const beforeStaleEdit = await contextSnapshot();
    await openContext(await cellPoint(5, 0.25));
    assert.deepEqual(await beginContextEditAndType(true), { prevented: [true, true], editing: false });
    await waitStatus("The Hex edit did not start. No changes were saved.");
    const rejectedEdit = await contextSnapshot();
    assert.equal(rejectedEdit.editing, true);
    assert.equal(rejectedEdit.dirty, false);
    assert.equal(rejectedEdit.generation, beforeStaleEdit.generation);
    assert.equal(rejectedEdit.cursor, beforeStaleEdit.cursor);
    assert.deepEqual(await readFile(contextFixture), contextOriginal);
    await discardEdits();
    await poll("the independent edit discarded", () => evaluate("!contextFrameForTest.frame.editing"));

    // Marking is a viewing command. The completed block then remains part of
    // the real edit transaction and must survive its menus and wide layouts.
    assert.equal(await runNamed("block.select-file-range", '{"offset":1,"length":3}'), "completed");
    await poll("the completed block before context editing", () => evaluate('contextFrameForTest.frame.block_marked && !contextFrameForTest.frame.editing'));
    await openContext(await cellPoint(5, 0.25));
    assert.deepEqual(await beginContextEditAndType(), { prevented: [true], editing: false });
    await poll("context Begin editing targets the chosen byte", async () =>
        (await text("#position")).includes("EDITMODE") && (await text("#position")).includes("0000000000000001"));
    await poll("the immediate high nibble changed the context byte", async () =>
        /41[ -]A2[ -]43/.test(await text("#viewport .row")));
    await cdpKey("5", "Digit5", 0, "5");
    await waitPosition("0000000000000002");
    await poll("the context byte edit", async () => /41[ -]A5[ -]43/.test(await text("#viewport .row")));
    console.log("PASS: Chromium retained the first digit after Begin editing here and refused queued input and save after a stale target.");
    const beforeMenuTyping = await contextSnapshot();
    await evaluate('document.querySelector("#application-menu [data-menu-group=File]").focus()');
    await cdpKey("e", "KeyE", 0, "e");
    assert.equal(await evaluate('document.activeElement.dataset.menuGroup'), "Edit");
    assert.equal(await menuVisible("application-dropdown-menu"), false);
    assert.deepEqual(await contextSnapshot(), beforeMenuTyping);
    await cdpKey("Enter", "Enter", 0, "\r");
    await poll("the keyboard-opened Edit menu", () => menuVisible("application-dropdown-menu"));
    assert.equal(await evaluate(`document.querySelector(${JSON.stringify(menuAction("block.select-all"))}).getAttribute("aria-disabled")`), "true");
    await cdpKey("U", "KeyU", 8, "U");
    assert.equal(await menuVisible("application-dropdown-menu"), true);
    assert.equal(await evaluate('document.activeElement.dataset.contextAction'), "edit.undo");
    assert.deepEqual(await contextSnapshot(), beforeMenuTyping);
    await cdpKey("Enter", "Enter", 0, "\r");
    await poll("main-menu Undo updates the pending byte", async () => /41[ -]A2[ -]43/.test(await text("#viewport .row")));
    assert.equal(await evaluate('document.activeElement.id'), "terminal");
    await runMenuAction("Edit", "edit.redo");
    await poll("main-menu Redo restores the pending byte", async () => /41[ -]A5[ -]43/.test(await text("#viewport .row")));
    for (const visible of [false, true]) {
        if (visible) {
            beforeContextResize = await renderedViewport("contextFrameForTest");
            await click("#shell-workspace-mode");
            await waitRenderedViewport("contextFrameForTest", beforeContextResize, "the rendered visible function bar");
        }
        await evaluate('document.querySelector("#terminal").focus()');
        const pending = await contextSnapshot();
        assert.match(pending.position, /EDITMODE \*/);
        assert.equal((await cdpKey("ContextMenu", "ContextMenu")).defaultPrevented, true);
        await poll("the keyboard context menu at the current cursor", () => menuVisible("editor-context-menu"));
        await cdpKey("Escape", "Escape");
        assert.equal(await evaluate('document.activeElement.id'), "terminal");
        assert.deepEqual(await contextSnapshot(), pending);
        assert.equal((await cdpKey("F10", "F10", 8)).defaultPrevented, true);
        await poll("Shift+F10 context menu independently of the function bar", () => menuVisible("editor-context-menu"));
        const itemIds = await evaluate('[...document.querySelectorAll("#editor-context-menu [role=menuitem]")].map((item) => item.dataset.contextAction)');
        await cdpKey("Home", "Home");
        assert.equal(await evaluate('document.activeElement.dataset.contextAction'), itemIds[0]);
        await cdpKey("ArrowUp", "ArrowUp");
        assert.equal(await evaluate('document.activeElement.dataset.contextAction'), itemIds.at(-1));
        await cdpKey("ArrowDown", "ArrowDown");
        assert.equal(await evaluate('document.activeElement.dataset.contextAction'), itemIds[0]);
        await cdpKey("End", "End");
        assert.equal(await evaluate('document.activeElement.dataset.contextAction'), itemIds.at(-1));
        await cdpKey("u", "KeyU", 0, "u");
        assert.equal(await evaluate('document.activeElement.dataset.contextAction'), "edit.undo");
        await cdpKey(" ", "Space", 0, " ");
        await poll("Space activates context Undo", async () => /41[ -]A2[ -]43/.test(await text("#viewport .row")));
        await openContext(await cellPoint(3));
        await evaluate(`document.querySelector(${JSON.stringify(contextItem("edit.redo"))}).focus()`);
        await cdpKey("Enter", "Enter", 0, "\r");
        await poll("Enter activates context Redo", async () => /41[ -]A5[ -]43/.test(await text("#viewport .row")));
        const beforeTab = await contextSnapshot();
        await cdpKey("ContextMenu", "ContextMenu");
        await poll("the context menu before Tab", () => menuVisible("editor-context-menu"));
        assert.equal((await cdpKey("Tab", "Tab")).defaultPrevented, false);
        assert.equal(await menuVisible("editor-context-menu"), false);
        assert.equal(await evaluate('Boolean(document.activeElement.closest("#editor-context-menu"))'), false);
        assert.deepEqual(await contextSnapshot(), beforeTab);
        await openContext(await cellPoint(3));
        const outside = await evaluate(`(() => {
            const rect = document.querySelector(".engine-status").getBoundingClientRect();
            return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
        })()`);
        await press(outside);
        assert.equal(await menuVisible("editor-context-menu"), false);
        assert.deepEqual(await contextSnapshot(), beforeTab);
    }
    await poll("the marked dirty ultrawide fixture", () => evaluate('contextFrameForTest.frame.block_marked && contextFrameForTest.frame.dirty'));
    const wideState = () => evaluate(`(() => {
        const frame = contextFrameForTest.frame;
        return { cursor: frame.cursor, mode: frame.mode, editing: frame.editing, dirty: frame.dirty,
            generation: frame.generation, block: [frame.block_marked, frame.block_offset, frame.block_length] };
    })()`);
    const beforeWide = await wideState();
    const ordinaryHexBytes = await evaluate('new Set(contextFrameForTest.frame.lines[0].filter((cell) => cell.hit).map((cell) => cell.hit.offset)).size');
    assert(ordinaryHexBytes < 32, "ordinary desktop Hex starts with fewer than 32 bytes per row");
    for (const width of [2560, 3440]) {
        const previous = await renderedViewport("contextFrameForTest");
        await resizePage(width, 1440);
        // Once the centered workspace reaches its width bound, a wider window
        // may not resize the editor or produce another worker frame at all.
        await waitRenderedViewport("contextFrameForTest", previous, `the acknowledged ${width}-pixel desktop layout`);
        const wide = await evaluate(`(() => {
            const frame = contextFrameForTest.frame;
            const viewport = document.querySelector("#viewport");
            const workspace = document.querySelector(".workspace-layout").getBoundingClientRect();
            const keys = [...document.querySelectorAll("#keys button")];
            return {
                columns: frame.columns, rows: frame.lines.length,
                bytes: new Set(frame.lines[0].filter((cell) => cell.hit).map((cell) => cell.hit.offset)).size,
                workspaceWidth: workspace.width, left: workspace.left, rightGap: innerWidth - workspace.right,
                pageFits: document.documentElement.scrollWidth <= innerWidth && document.body.scrollWidth <= innerWidth,
                bytesFit: viewport.scrollWidth <= viewport.clientWidth + 1,
                keyCount: keys.length, keysFit: keys.every((item) => {
                    const rect = item.getBoundingClientRect();
                    return rect.width > 0 && rect.left >= 0 && rect.right <= innerWidth && rect.bottom <= innerHeight;
                }),
                menuCount: document.querySelectorAll("#application-menu [data-menu-group]").length,
            };
        })()`);
        assert.equal(wide.bytes, 32, JSON.stringify(wide));
        assert.equal(wide.columns, 240, JSON.stringify(wide));
        assert(wide.rows > 0 && wide.rows <= 80, JSON.stringify(wide));
        assert(wide.workspaceWidth <= 2400 && Math.abs(wide.left - wide.rightGap) <= 1, JSON.stringify(wide));
        assert(wide.pageFits && wide.bytesFit && wide.keysFit, JSON.stringify(wide));
        assert.equal(wide.keyCount, 12);
        assert.equal(wide.menuCount, 6);
        assert.deepEqual(await wideState(), beforeWide);
        assert.deepEqual(await readFile(contextFixture), contextOriginal);
    }
    beforeContextResize = await renderedViewport("contextFrameForTest");
    await restorePage();
    await waitRenderedViewport("contextFrameForTest", beforeContextResize, "the ordinary desktop frame restored after ultrawide layouts");
    assert.equal(await evaluate('new Set(contextFrameForTest.frame.lines[0].filter((cell) => cell.hit).map((cell) => cell.hit.offset)).size'), ordinaryHexBytes);
    assert.deepEqual(await wideState(), beforeWide);
    await runNamed("block.clear");
    console.log("PASS: Chromium used bounded 32-byte Hex rows and 240 columns at desktop widths 2560/3440, centered the workspace without overflow, retained all 12 function keys, and preserved the cursor, marked block and pending edit through resizing.");

    await openContext(await cellPoint(3));
    await invokeContext("file.save-copy");
    await waitStatus("Patched copy ready");
    await click("#download");
    const contextExpected = Buffer.from(contextOriginal);
    contextExpected[1] = 0xa5;
    assert.deepEqual(await downloadBytes("context-menu.bin.patched", contextExpected.length), contextExpected);
    assert.deepEqual(await readFile(contextFixture), contextOriginal);
    await discardEdits();
    await poll("the explicit context test discard", async () => !(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium kept shifted menu type-ahead out of dirty bytes, supported ContextMenu/Shift+F10/navigation/Enter/Space/Tab with either function-bar setting, and downloaded the exact one-byte edit without changing its source.");

    beforeContextResize = await renderedViewport("contextFrameForTest");
    await resizePage(1024, 640);
    await waitRenderedViewport("contextFrameForTest", beforeContextResize, "the resized desktop context fixture");
    const edgePoint = await evaluate(`(() => {
        const points = [];
        const viewport = document.querySelector("#viewport").getBoundingClientRect();
        for (const [y, cells] of contextFrameForTest.frame.lines.entries()) {
            for (const [x, cell] of cells.entries()) {
                if (!cell.hit) continue;
                const rect = document.querySelector("#viewport").children[y]?.children[x]?.getBoundingClientRect();
                if (rect && rect.width && rect.top >= viewport.top && rect.bottom <= viewport.bottom
                    && rect.right <= viewport.right && rect.right <= innerWidth) {
                    points.push({ x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 });
                }
            }
        }
        return points.sort((a, b) => b.y - a.y || b.x - a.x)[0];
    })()`);
    assert(edgePoint, "a real byte is visible at the lower desktop edge");
    await openContext(edgePoint);
    const bounds = await evaluate(`(() => {
        const rect = document.querySelector("#editor-context-menu").getBoundingClientRect();
        return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom,
            width: rect.width, height: rect.height, viewWidth: innerWidth, viewHeight: innerHeight };
    })()`);
    assert(bounds.left >= 0 && bounds.top >= 0 && bounds.right <= bounds.viewWidth && bounds.bottom <= bounds.viewHeight, JSON.stringify(bounds));
    assert(edgePoint.y + bounds.height > bounds.viewHeight, "the lower-edge menu actually needs vertical repositioning");
    await cdpKey("Escape", "Escape");
    beforeContextResize = await renderedViewport("contextFrameForTest");
    await restorePage();
    await waitRenderedViewport("contextFrameForTest", beforeContextResize, "the restored desktop context layout");
    await runMenuAction("Navigate", "navigate.open-goto");
    await poll("the native Goto input", async () => (await text("#dialog-title")) === "Goto");
    const fieldPoint = await evaluate(`(() => {
        const field = document.querySelector('#dialog-form input[type="text"]');
        field.value = "0x123";
        field.focus();
        field.addEventListener("contextmenu", (event) => {
            setTimeout(() => { globalThis.nativeContextForTest = { trusted: event.isTrusted, prevented: event.defaultPrevented }; }, 0);
        }, { once: true });
        const rect = field.getBoundingClientRect();
        return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
    })()`);
    await press(fieldPoint, "right");
    const nativeContext = await poll("the trusted native input context event", () => evaluate('globalThis.nativeContextForTest'));
    assert.deepEqual(nativeContext, { trusted: true, prevented: false });
    assert.equal(await menuVisible("editor-context-menu"), false);
    assert.equal(await evaluate('document.querySelector("#dialog-form input").value'), "0x123");
    // A native browser menu may own Escape outside page dispatch. Send the
    // dismissal through CDP without claiming the page receives this key.
    await cdp("Input.dispatchKeyEvent", { type: "rawKeyDown", key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
    await cdp("Input.dispatchKeyEvent", { type: "keyUp", key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
    await dismissPanels();
    console.log("PASS: Chromium clamped a real desktop lower-edge context menu to the viewport and left the trusted native text-field context menu uncanceled.");

    await contextGoto("0");
    await openContext(await cellPoint(7));
    await evaluate(`(() => {
        const post = Worker.prototype.postMessage;
        globalThis.contextSentForTest = [];
        globalThis.restoreContextPostForTest = () => { Worker.prototype.postMessage = post; };
        Worker.prototype.postMessage = function(message, ...options) {
            if (this === contextWorkerForTest) {
                contextSentForTest.push(message);
                if (message.kind === "pointer" && message.requestId !== undefined && !globalThis.heldContextPointerForTest) {
                    globalThis.heldContextPointerForTest = message;
                    globalThis.releaseContextPointerForTest = () => Reflect.apply(post, this, [message, ...options]);
                    return;
                }
            }
            return Reflect.apply(post, this, [message, ...options]);
        };
    })()`);
    try {
        await invokeContext("edit.begin");
        const held = await poll("the pending context edit request", () => evaluate('globalThis.heldContextPointerForTest'));
        assert.equal(held.command.action, "pointer_edit");
        await click('[data-shell-mode="decode"]');
        await poll("a newer ordinary Code frame before the held target", async () => (await text("#position")).includes(" Decode "));
        const newer = await contextSnapshot();
        await evaluate('globalThis.releaseContextPointerForTest()');
        const rejected = await poll("the exact stale pointer request rejection", () => evaluate(`
            contextRepliesForTest.find((reply) => reply.requestId === ${held.requestId})
        `));
        assert.equal(rejected.kind, "error");
        assert.match(rejected.text, /view changed/i);
        assert.deepEqual(await contextSnapshot(), newer);
        assert.equal(await evaluate('contextSentForTest.some((message) => message.command?.action === "begin" || message.command?.id === "edit.begin")'), false);
        assert.deepEqual(await readFile(contextFixture), contextOriginal);
    } finally { await evaluate('globalThis.restoreContextPostForTest()'); }
    console.log("PASS: Chromium rejected a delayed context edit request after a real view change and preserved the newer view.");

    const structuralInput = Buffer.from("ABCDEF");
    const structuralExpected = Buffer.from("ABCDXABEF");
    const structuralFixture = join(directory, "structural.bin");
    await writeFile(structuralFixture, structuralInput);
    await selectFile("#file", structuralFixture);
    await mode("Hex");
    assert.equal(await runNamed("block.select-file-range", '{"offset":0,"length":2}'), "completed",
        await text('#dialog-form [role="alert"]'));
    assert.equal(await runNamed("navigate.goto", '{"offset":4}'), "completed");
    await selectCommand("block.copy");
    assert.equal(await text('#dialog-form [role="alert"]'), "");
    await evaluate('document.querySelector("#dialog-form").requestSubmit()');
    await poll("the block-transfer chooser", async () => (await text("#dialog-title")) === "Block transfer");
    await clickFormButton("Copy block…");
    await poll("the block-copy review", async () => (await text("#dialog-title")) === "Copy block");
    await evaluate('document.querySelector("#dialog-form select").value = "insert"');
    await clickFormButton("Check transfer");
    await poll("the checked block transfer", () => evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "Apply" && !button.disabled)`));
    await clickFormButton("Apply");
    await poll("the applied block transfer", () => evaluate('document.querySelector("#popup").hidden'));
    await key("z", true);
    await key("y", true);
    await selectCommand("edit.open-insert");
    await evaluate('document.querySelector("#dialog-form").requestSubmit()');
    await poll("the structural editor", async () => (await text("#dialog-title")) === "Structural editing");
    await selectDialogText(0, 0, 1);
    for (const [invalid, error] of [
        ["2\n", "Paste contains control characters"],
        ["F".repeat(17), "Paste exceeds the field limit"],
        ["界", "Paste is outside the active field syntax"],
    ]) {
        assert.deepEqual(await pasteActiveDialogText(invalid), ["1", 0, 1, true, true, error]);
    }
    assert.deepEqual(await pasteActiveDialogText("2"), ["2", 1, 1, true, true, ""]);
    await selectDialogText(1, 0, 2);
    assert.deepEqual(await pasteActiveDialogText("é"),
        ["00", 0, 2, true, true, "Paste is outside the active field syntax"]);
    assert.deepEqual(await pasteActiveDialogText("58"), ["58", 2, 2, true, true, ""]);
    assert.equal(await text("#dialog-title"), "Structural editing");
    await clickFormButton("Insert fill");
    await poll("the inserted fill", async () =>
        (await text("#position")).includes("EDITMODE *") &&
        await evaluate('document.querySelector("#popup").hidden'));
    await selectCommand("edit.open-insert");
    await evaluate('document.querySelector("#dialog-form").requestSubmit()');
    await evaluate(`(() => {
        document.querySelector('#dialog-form input[type="text"]').value = "1";
    })()`);
    await clickFormButton("Delete bytes");
    await poll("the staged structural deletion", () => evaluate('document.querySelector("#popup").hidden'));
    await runMenuAction("Edit", "patch.review");
    await poll("the browser pending-patch review", async () =>
        (await text("#dialog-title")) === "Pending patches" &&
        (await text("#dialog-form")).includes("source 6"));
    await clickFormButton("Export .hbp");
    await waitStatus("Portable patch ready");
    await clickFormButton("Close");
    await click("#download");
    const portablePatch = await downloadBytes("structural.bin.hbp", 1);
    assert(portablePatch.toString("utf8").includes('"format":"hiewbie-patch"'));
    const verifiedStructural = join(directory, "structural.verified.bin");
    execFileSync("python3", [resolve("scripts/patch_verify.py"), structuralFixture,
        join(downloads, "structural.bin.hbp"), verifiedStructural], { timeout: 15_000 });
    assert.deepEqual(await readFile(verifiedStructural), structuralExpected);
    // Take back one of the changes. Undo brings it again for the copy below.
    await runMenuAction("Edit", "patch.review");
    const ranges = async () => Number((await text("#dialog-form")).match(/(\d+) range\(s\)/)?.[1]);
    await poll("the reopened pending-patch review", async () => (await ranges()) > 0);
    const pendingRanges = await ranges();
    await clickFormButton("Take back");
    await poll("one change less", async () => (await ranges()) === pendingRanges - 1);
    await clickFormButton("Close");
    // One browser task guarantees that the Undo frame cannot arrive before Save.
    const saveAfter = (shortcut) => evaluate(`[${keyEvents(shortcut, true)}, ${keyEvents("s", true)}]`);
    await saveAfter("z");
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("structural.bin.patched", structuralExpected.length),
        structuralExpected);
    assert.deepEqual(await readFile(structuralFixture), structuralInput);
    // Redo takes the change back. Never offer the previous dirty copy.
    await saveAfter("y");
    await waitStatus("Stage or save a change before downloading a copy.");
    assert(await evaluate('document.querySelector("#download").hidden'));
    await discardEdits();
    await poll("the structural edit was discarded", async () =>
        !(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium inserted and deleted bytes, copied a checked block as one undoable edit, exported an independently verified portable patch, and downloaded exact structural bytes without changing the source.");

    // H07 and H09. The Hex columns follow the selected byte. Text
    // and repeat use the complete source range.
    const searchCells = () => evaluate(
        '[...document.querySelectorAll("#viewport .search")].map(cell => cell.textContent).join("")');
    const checkHexHits = async (fixture, source, pattern, forward, backward = []) => {
        const bytes = Buffer.from(source);
        const file = join(directory, fixture);
        await writeFile(file, bytes);
        await selectFile("#file", file);
        await mode("Hex");
        await clickLabel("F7 Search");
        await submit(pattern);
        const offsets = [...forward, ...backward];
        for (const [index, hit] of offsets.entries()) {
            if (index === forward.length) {
                await key("F7", false, true);
                await waitStatus("Search direction: Backward");
            }
            if (index) await key("F7", false, false, true);
            const address = hit.toString(16).toUpperCase().padStart(16, "0");
            await waitStatus("Match at " + address);
            await waitPosition(address);
            assert.equal(await searchCells(), "41A", fixture + " selects one byte in both columns");
        }
        await mode("Text");
        const start = offsets.at(-1);
        assert.equal(await searchCells(), source.slice(start, start + pattern.split(" ").length));
        await mode("Hex");
        assert.equal(await searchCells(), "41A");
        assert(!/EDITMODE|\*/.test(await text("#position")));
        assert.deepEqual(await readFile(file), bytes);
    };
    await checkHexHits("h09-hex.bin", "!AQA--AAAB--AZA", "41 ?? 41", [1, 6, 12]);
    await checkHexHits("h07-repeat.bin", "AAAABAAACCCAAA", "41 41", [0, 2, 5, 11], [6, 5]);
    console.log("PASS: H07 and H09 selected one Hex byte, retained the full Text hit and repeated in both directions.");

    const searchForm = () => evaluate(`(() => {
        const inputs = [...document.querySelectorAll("#dialog-form label")];
        const checked = (name) => inputs.find(label => label.textContent.trim() === name)
            .querySelector("input").checked;
        return [document.querySelector("#dialog-form input").value, checked("Backward"), checked("Marked block only")];
    })()`);
    const searchOption = (name) => evaluate(`[...document.querySelectorAll("#dialog-form label")]
        .find(label => label.textContent.trim() === ${JSON.stringify(name)}).querySelector("input").click()`);
    const changeSearchInput = (value) => evaluate(`document.querySelector("#dialog-form input").value = ${JSON.stringify(value)}`);
    // The pair search above reversed with Alt+F7 and last matched at 5.
    assert.match(await text("#position"), /^↑FRO /);
    await clickLabel("F7 Search");
    assert.deepEqual(await searchForm(), ["41 41", true, false]);
    await changeSearchInput("FF");
    await key("F2");
    assert.match(await text("#position"), /^↓FRO /);
    await key("F4");
    assert.match(await text("#position"), /^↓BRO /);
    assert.deepEqual(await searchForm(), ["FF", false, true]);
    const searchKeys = await promptKeys();
    assert.deepEqual(searchKeys, [["F1 Help", false], ["F2 Direct", false], ["F3 Case", true],
        ["F4 Area", false], ["F5 GoLast", false], ["F6 Utf16", true], ["F11 Count", false]]);
    await cdpKey("F1", "F1");
    assert.equal(await text("#dialog-title"), "Help");
    assert.deepEqual(await helpContext(), [
        "Current context: Search", "F1 Help — available", "F2 Direct — Forward",
        "F3 Case — Choose a character query.", "F4 Area — Block", "F5 GoLast — available",
        "F6 Utf16 — Choose a character query.", "F11 Count — available", "Esc returns to Search.",
    ]);
    await followDocumentation("https://docs.hiewbie.com/go/#search");
    assert.deepEqual(await promptKeys(), []);
    await cdpModifier("Shift", true);
    assert.deepEqual(await promptKeys(), []);
    await cdpModifier("Shift", false);
    await cdpKey("Escape", "Escape");
    assert.deepEqual(await promptKeys(), searchKeys);
    assert.deepEqual(await searchForm(), ["FF", false, true]);
    await key("Escape");
    await waitPosition("0000000000000005");
    assert.deepEqual((await promptKeys()).slice(2, 5), [["F3 Edit", false], ["F4 Mode", false], ["F5 Goto", false]]);
    console.log("PASS: Browser F1 and function keys followed Goto, Calculator and Search and restored the editor.");
    assert.match(await text("#position"), /^↓BRO /);
    await clickLabel("F7 Search");
    assert.deepEqual(await searchForm(), ["41 41", false, true]);
    await submit("FF");
    await poll("unmarked block refused", async () =>
        (await text('#dialog-form [role="alert"]')).includes("Mark a block"));
    await key("F4");
    await key("Escape");
    await key("F7", false, false, true);
    await waitStatus("Match at 000000000000000B");
    await waitPosition("000000000000000B");
    assert.match(await text("#position"), /^↓FRO /);

    // H07. F5 in the prompt follows the accepted hit, never the draft.
    {
        const lastDisabled = () => evaluate('[...document.querySelectorAll("#dialog-form button")]' +
            '.find(button => button.textContent === "F5 GoLast")?.disabled');
        const goLast = async (position) => {
            assert.equal(await key("F5"), false, "Search handles F5 before the browser");
            await waitStatus("Last match at " + position);
            await waitPosition(position);
            assert(await evaluate('document.querySelector("#popup").hidden'));
        };
        for (const view of ["Hex", "Text"]) {
            const bytes = Buffer.from("!AAA!AAA!");
            const file = join(directory, "h07-last-" + view + ".bin");
            await writeFile(file, bytes);
            await selectFile("#file", file);
            await mode(view);
            await clickLabel("F7 Search");
            assert.equal(await lastDisabled(), true);
            assert.equal(await key("F5"), false);
            assert.equal(await text("#dialog-title"), "Search");
            await checkTopic("search");
            const needle = view === "Hex" ? "41 41" : "AA";
            await submit(needle);
            await waitStatus("Match at 0000000000000001");
            await goto("8");
            await clickLabel("F7 Search");
            assert.equal(await lastDisabled(), false);
            await changeSearchInput("FF");
            await key("F2");
            await key("F4");
            await goLast("0000000000000001");
            assert.equal(await searchCells(), view === "Hex" ? "41A" : "AA");
            assert.match(await text("#position"), /^↓FRO /);
            await key("Backspace");
            await waitPosition("0000000000000008");
            await clickLabel("F7 Search");
            assert.deepEqual(await searchForm(), [needle, false, false]);
            await clickFormButton("F5 GoLast");
            await waitPosition("0000000000000001");
            await key("F7", false, false, true);
            await waitStatus("Match at 0000000000000005");
            await waitPosition("0000000000000005");
            assert.deepEqual(await readFile(file), bytes);
        }
        const file = join(directory, "h07-last-other.bin");
        const bytes = Buffer.from("AAAABAAACCCAAA");
        await writeFile(file, bytes);
        await selectFile("#file", file);
        await mode("Hex");
        await clickLabel("F7 Search");
        await submit("41 41 41 42");
        await waitStatus("Match at 0000000000000001");
        await runMenuAction("Navigate", "search.different-byte");
        await waitStatus("Different byte at 0000000000000004");
        assert.equal(await searchCells(), "");
        await clickLabel("F7 Search");
        await goLast("0000000000000001");
        assert.equal(await searchCells(), "41A");
        await clickLabel("F3 Edit");
        await poll("edit before invalidating GoLast", async () => (await text("#position")).includes("EDITMODE"));
        await key("F");
        await key("F");
        await waitPosition("0000000000000002");
        await key("Escape");
        await poll("exit edit before GoLast", async () => !(await text("#position")).includes("EDITMODE"));
        await clickLabel("F7 Search");
        assert.equal(await lastDisabled(), true);
        await key("Escape");
        assert.deepEqual(await readFile(file), bytes);
        console.log("PASS: H07 GoLast followed the accepted hit across Other, draft changes and return navigation.");
    }

    // FK-54. File → Block and Block → File must resume the same accepted query.
    for (const [view, marked] of [["Hex", false], ["Text", true]]) {
        const bytes = Buffer.from("Line 00 abcdefgh\r\nLine 05 ijklmnop\r\n");
        const file = join(directory, "h08-cancel-" + view + ".bin");
        await writeFile(file, bytes);
        await selectFile("#file", file);
        await mode("Hex");
        await goto("2");
        await key("*");
        await goto("5");
        await key("*");
        await mode(view);
        await goto("0");
        const pattern = view === "Hex" ? "6E 65 20 30" : "ne 0";
        await clickLabel("F7 Search");
        assert.deepEqual(await searchForm(), ["", false, false]);
        if (marked) await searchOption("Marked block only");
        await submit(pattern);
        await waitStatus("Match at 0000000000000002");
        await waitPosition("0000000000000002");
        const viewport = await text("#viewport");
        await clickLabel("F7 Search");
        await changeSearchInput("FF");
        await searchOption("Marked block only");
        assert.match(await text("#position"), marked ? /^↓FRO / : /^↓BRO /);
        await clickFormButton("Esc");
        await clickLabel("F7 Search");
        assert.deepEqual(await searchForm(), [pattern, false, !marked]);
        assert.equal(await text("#viewport"), viewport);
        await key("Escape");
        await key("F7", false, false, true);
        if (!marked) {
            await waitStatus("Target not found");
            await waitPosition("0000000000000002");
            await clickLabel("F7 Search");
            await key("F4");
            await key("Escape");
            await key("F7", false, false, true);
        }
        await waitStatus("Match at 0000000000000014");
        await waitPosition("0000000000000014");
        await clickLabel("F7 Search");
        await searchOption("Backward");
        assert.match(await text("#position"), /^↑FRO /);
        await key("Escape");
        await key("F7", false, false, true);
        await waitStatus("Match at 0000000000000002");
        await waitPosition("0000000000000002");
        assert(!/EDITMODE|\*/.test(await text("#position")));
        assert.match(await text("#position"), /^↑FRO /);
        assert.deepEqual(await readFile(file), bytes);
    }
    // An explicit backdrop discard drops every field, including F2 and F4.
    await clickLabel("F7 Search");
    await key("F2");
    await key("F4");
    await changeSearchInput("discard me");
    await click("#dialog-backdrop");
    await poll("discard Search draft", confirmationVisible);
    await evaluate('[...document.querySelectorAll(".dialog-dismiss-confirmation button")].find(b => b.textContent === "Discard draft").click()');
    assert.match(await text("#position"), /^↑FRO /);
    await clickLabel("F7 Search");
    assert.deepEqual(await searchForm(), ["ne 0", true, false]);
    await key("Escape");

    // A new file has no history. Esc still keeps its controls for the next F7.
    const emptySearchFile = join(directory, "h07-no-query.bin");
    await writeFile(emptySearchFile, "abc");
    await setFileInput("#file", [emptySearchFile]);
    await poll("fresh Search session", async () => (await text("#filename")) === "h07-no-query.bin"
        && (await text("#position")).startsWith("↓FRO "));
    const repeatWithoutQuery = async () => {
        await key("F7", false, false, true);
        await poll("Shift+F7 opens Search", () => evaluate('!document.querySelector("#popup").hidden && document.querySelector("#dialog-title").textContent === "Search"'));
    };
    await repeatWithoutQuery();
    assert.deepEqual(await searchForm(), ["", false, false]);
    await key("F2");
    await key("F4");
    await key("Escape");
    await repeatWithoutQuery();
    assert.deepEqual(await searchForm(), ["", true, true]);
    await key("Escape");
    assert.match(await text("#position"), /^↑BRO /);
    await key("F11", true);
    await poll("original Search session", async () => (await text("#filename")) === "h08-cancel-Text.bin");
    await clickLabel("F7 Search");
    assert.deepEqual(await searchForm(), ["ne 0", true, false]);
    await key("Escape");
    await key("F12", true);
    await poll("retained Search session", async () => (await text("#filename")) === "h07-no-query.bin");
    assert.match(await text("#position"), /^↑BRO /);
    await key("F10", false, true);
    await poll("closed extra session", async () => (await text("#filename")) === "h08-cancel-Text.bin");
    assert.equal(await readFile(emptySearchFile, "utf8"), "abc");
    console.log("PASS: H07 and H08 retained the accepted pattern and applied direction and area after Escape.");

    // H07. F5 leaves continuation alone. Ctrl+Home and Ctrl+End restart
    // repeat in the saved direction, wherever the physical cursor lands.
    for (const [view, source] of [
        ["Hex", "A--A--A--A---ABABA"], ["Text", "A0\r\nxA1\r\nxyA\r\nA3\r\nAA4\r\nend\r\n"],
    ]) {
        const file = join(directory, "h07-origin-" + view + ".bin");
        await writeFile(file, source);
        await selectFile("#file", file);
        await mode(view);
        const offset = (value) => value.toString(16).toUpperCase().padStart(16, "0");
        const matchAt = async (target) => {
            await waitStatus("Match at " + offset(target));
            await waitPosition(offset(target));
        };
        const fresh = async (target, reverse = false) => {
            await clickLabel("F7 Search");
            if (reverse) await key("F2");
            await submit(view === "Hex" ? "41" : "A");
            await matchAt(target);
        };
        const repeat = async (target) => {
            await key("F7", false, false, true);
            await matchAt(target);
        };
        const boundary = async (control) => {
            await key(control, true);
            await waitPosition(offset(control === "Home" ? 0 : source.length - 1));
        };
        await fresh(0);
        await repeat(view === "Hex" ? 3 : 5);
        if (view === "Hex") {
            await repeat(6);
            await repeat(9);
            await goto("2");
            await repeat(13);
        }
        for (const control of ["Home", "End"]) {
            await boundary(control);
            await repeat(0);
            await repeat(view === "Hex" ? 3 : 5);
        }
        if (view === "Text") {
            await boundary("End");
            await fresh(0);
        }
        const last = view === "Hex" ? 0x11 : 0x13;
        await boundary("End");
        await fresh(last, true);
        await goto("0");
        await repeat(view === "Hex" ? 0x0F : 0x12);
        for (const control of ["Home", "End"]) {
            await boundary(control);
            await repeat(last);
            await repeat(view === "Hex" ? 0x0F : 0x12);
        }
        assert.match(await text("#position"), /^↑FRO /);
        assert(!/EDITMODE|\*/.test(await text("#position")));
        assert.equal(await readFile(file, "utf8"), source);
    }
    // H07-04. The replacement mark contains only the third hit. Starting
    // from its far end also distinguishes a fresh hit from a stale frame.
    {
        const file = join(directory, "h07-replace-mark.bin");
        const source = "AQA---A!A---AZA---A";
        await writeFile(file, source);
        await selectFile("#file", file);
        await mode("Hex");
        const mark = async (start, end) => {
            for (const bound of [start, end]) {
                await goto(bound);
                await key("*");
            }
        };
        await mark("0", "8");
        await goto("0");
        await clickLabel("F7 Search");
        await searchOption("Marked block only");
        await submit("41 ?? 41");
        await waitStatus("Match at 0000000000000000");
        await key("*");
        await mark("C", "F");
        await waitPosition("000000000000000F");
        await key("F7", false, false, true);
        await waitStatus("Match at 000000000000000C");
        await waitPosition("000000000000000C");
        await key("F7", false, false, true);
        await waitStatus("Target not found");
        await waitPosition("000000000000000C");
        assert.equal(await readFile(file, "utf8"), source);
    }
    {
        const file = join(directory, "h07-last-page.bin");
        const source = Array.from({ length: 200 }, (_, index) => "A" + String(index).padStart(3, "0") + "\r\n").join("");
        await writeFile(file, source);
        await selectFile("#file", file);
        await mode("Text");
        await key("End", true);
        await waitPosition("00000000000004AF");
        const visible = await evaluate('[...document.querySelectorAll("#viewport .row")].map(row => row.textContent.trim())');
        assert(visible.length > 1 && visible.length < 200);
        const first = 200 - visible.length;
        assert.equal(visible[0], "↑A" + String(first).padStart(3, "0"));
        assert.equal(visible.at(-1), "↓A199");
        await clickLabel("F7 Search");
        await submit("A");
        const hit = (first * 6).toString(16).toUpperCase().padStart(16, "0");
        await waitStatus("Match at " + hit);
        await waitPosition(hit);
        assert.equal(await readFile(file, "utf8"), source);
    }
    console.log("PASS: H07 restarted repeat at both boundaries and kept fresh Text origins separate from F5.");

    // Paired H07 Text scroll input. Chrome and the reference can have
    // different page heights. Read the actual body height before centering.
    {
        const file = join(directory, "h07-text-scroll.bin");
        const lines = Array.from({ length: 70 }, (_, i) =>
            "line " + String(i).padStart(2, "0") + " " + ([6, 35, 65].includes(i) ? "xyzNEEDLEtail" : "plain text") + "\r\n");
        const source = lines.join("");
        await writeFile(file, source);
        await selectFile("#file", file);
        await mode("Text");
        const rows = await evaluate('document.querySelectorAll("#viewport .row").length');
        assert(rows >= 14 && rows <= 34, "the middle hit must be off the first page");
        const half = Math.floor(rows / 2);
        const first = (line) => lines.slice(0, line).join("").length;
        const check = async (position, top) => {
            await waitPosition(position.toString(16).toUpperCase().padStart(16, "0"));
            assert.equal((await text("#viewport .row")).trim(), "↑" + lines[top].trim());
        };
        await clickLabel("F7 Search");
        await submit("NEEDLE");
        await check(0x83, 0);
        await key("ArrowDown");
        await check(first(1), 1);
        await key("F7", false, false, true);
        await check(0x2CA, 35 - half);
        await key("ArrowUp");
        await check(first(34 - half), 34 - half);
        await key("F7", false, false, true);
        await check(0x525, 65 - half);
        await key("End", true);
        await check(source.length - 1, lines.length - rows);
        await clickLabel("F7 Search");
        await key("F2");
        await submit("NEEDLE");
        await check(0x525, 65 - half);
        await key("PageUp");
        await check(first(65 - half - rows), 65 - half - rows);
        await key("F7", false, false, true);
        await check(0x2CA, 35 - half);
        assert.equal(await readFile(file, "utf8"), source);
        assert.match(await text("#position"), /^↑FRO /);
        assert(!/EDITMODE|\*/.test(await text("#position")));
    }
    console.log("PASS: H07 scrolled from the first displayed Text row without changing repeat.");

    // UX-OPS-04 uses the same scripts, byte strings and offsets as native and headless replay.
    const shared = join(directory, "shared-p0");
    execFileSync("python3", [resolve("scripts/p0_replay.py"), "--output", shared], { timeout: 15_000 });
    const cases = JSON.parse(await readFile(join(shared, "cases.json"), "utf8"));
    for (const test of cases) {
        const input = join(shared, test.name + ".bin");
        const before = await readFile(input);
        const expected = await readFile(join(shared, test.name + ".out"));
        const offset = (value) => value.toString(16).toUpperCase().padStart(16, "0");
        await selectFile("#file", input);
        await mode("Hex");
        if (test.pattern) {
            await clickLabel("F7 Search");
            await submit(Buffer.from(test.pattern).toString("hex").toUpperCase());
            for (const [index, hit] of test.hits.entries()) {
                if (index && test.goto_before_repeat !== undefined) {
                    await goto(test.goto_before_repeat.toString(16));
                }
                if (index) await key("F7", false, false, true);
                await waitStatus("Match at " + offset(hit));
                await waitPosition(offset(hit));
            }
        } else {
            await playMacro(join(shared, test.name + ".json"));
            await waitStatus(`Replayed ${test.commands} commands`);
            await waitPosition(offset(test.cursor));
        }
        const position = await text("#position");
        assert(position.includes(" Hex "), test.name + " mode");
        if (test.check_read_only) {
            await key("F1");
            await poll("Help over the P0 edit", async () => (await text("#dialog-title")) === "Help");
            await key("Escape");
            await poll("restored P0 edit", () => evaluate('document.querySelector("#popup").hidden'));
            assert.equal(await text("#position"), position);
        }
        assert.equal(position.includes("EDITMODE"), Boolean(test.save), test.name + " transaction");
        assert.equal(position.includes("*"), Boolean(test.save), test.name + " dirty state");
        assert.deepEqual(await readFile(input), before, test.name + " before save");
        let reopen = input;
        if (test.save) {
            // F9 adopts the bytes in the session. Only an explicit download can
            // produce another file, and the original File stays read-only.
            await clickLabel("F9 Update");
            await waitStatus("Modified in this browser session");
            assert(!(await text("#position")).includes("EDITMODE"));
            await key("s", true);
            await waitStatus("Patched copy ready");
            await click("#download");
            const saved = test.name + ".bin.patched";
            assert.deepEqual(await downloadBytes(saved, expected.length), expected, test.name);
            await runAction("file.reload");
            await poll("the saved P0 session reload guard", async () =>
                (await text("#dialog-title")) === "Pending edits · reload file");
            await clickFormButton("Discard edits");
            await poll("the clean P0 source", async () => !(await text("#position")).includes("*"));
            reopen = join(downloads, saved);
        }
        if (test.reopen) {
            await selectFile("#file", reopen);
            await mode("Hex");
            assert(!/EDITMODE|\*/.test(await text("#position")), test.name + " reopened state");
            assert((await text("#viewport")).includes(expected.subarray(0, 4).toString("hex")
                .toUpperCase().match(/../g).join(" ")), test.name + " reopened bytes");
        }
        assert.deepEqual(await readFile(input), before, test.name + " original File");
    }
    console.log("PASS: UX-OPS-04 matched shared P0 command, search, cursor, edit, discard and download outcomes.");

    const macroInput = Buffer.from("ABCD");
    const macroFixture = join(directory, "macro.bin");
    const macroFile = join(directory, "portable.json");
    await writeFile(macroFixture, macroInput);
    await selectFile("#file", macroFixture);
    await poll("the macro target", async () => (await text("#filename")) === "macro.bin");
    await mode("Hex");
    const legacyMacro = join(directory, "legacy.mac");
    await writeFile(legacyMacro, Buffer.from("HiewMacro\0"));
    await playMacro(legacyMacro);
    await waitStatus("This is a legacy HIEW macro");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE"));

    const portable = {
        schema_version: 1,
        name: "Fixture patch",
        commands: [
            { id: "navigate.goto", arguments: { offset: "1" } },
            { id: "edit.begin" },
            { id: "edit.delete-bytes", arguments: { length: "1" } },
        ],
    };
    await writeFile(macroFile, JSON.stringify(portable));
    await playMacro(macroFile);
    await waitStatus("Replayed 3 commands");
    await waitPosition("0000000000000001");
    assert((await text("#position")).includes("EDITMODE *"));
    await discardEdits();
    await poll("the structural macro was discarded", async () =>
        !(await text("#position")).includes("EDITMODE"));

    const length = Buffer.alloc(8);
    length.writeBigUInt64LE(BigInt(macroInput.length));
    const zero = Buffer.alloc(8);
    const fingerprint = [...createHash("sha256").update(length)
        .update(zero).update(macroInput).update(zero).update(macroInput).digest()];
    portable.initial = {
        length: "4", offset: "0", fingerprint,
        mode: { id: "view.set-mode", arguments: { mode: "hex" } },
    };
    portable.commands[2] = { id: "edit.write-byte", arguments: { byte: "254" } };
    await writeFile(macroFile, JSON.stringify(portable));
    await playMacro(macroFile);
    await waitStatus("Replayed 3 commands");
    await waitPosition("0000000000000002");
    assert((await text("#position")).includes("EDITMODE *"));
    assert.deepEqual(await readFile(macroFixture), macroInput);
    await clickLabel("F9 Update");
    await waitStatus("Modified in this browser session");
    assert(!(await text("#position")).includes("EDITMODE"));
    assert((await text("#position")).includes("*"));
    assert.equal(await evaluate('document.querySelector("#download").hidden'), true);
    assert.match(await text("#detail-changes"), /Modified.*download before closing/);
    assert.equal(await evaluate('document.querySelector("#shell-download").disabled'), false);
    assert.deepEqual(await readFile(macroFixture), macroInput);
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    const macroOutput = await downloadBytes("macro.bin.patched", macroInput.length);
    assert.deepEqual(macroOutput, Buffer.from([0x41, 0xfe, 0x43, 0x44]));
    assert.deepEqual(await readFile(macroFixture), macroInput);
    await runAction("file.reload");
    await poll("the saved-session reload guard", async () =>
        (await text("#dialog-title")) === "Pending edits · reload file");
    await clickFormButton("Discard edits");
    await poll("the original macro source reload", async () =>
        !(await text("#position")).includes("*") &&
        (await text("#position")).includes(" Text ") &&
        (await text("#position")).includes("0000000000000000"));
    await mode("Hex");
    assert((await text("#viewport")).includes("41 42 43 44"));

    const annotationInput = Buffer.alloc(70 * 1024, 0x41);
    const annotationFixture = join(directory, "annotations.bin");
    await writeFile(annotationFixture, annotationInput);
    await selectFile("#file", annotationFixture);
    const enterAnnotation = async (label, value) => {
        await poll("the annotation editor", () => evaluate(
            "document.querySelector('#dialog-form input[aria-label=" + JSON.stringify(label) + "]') !== null",
        ));
        await checkTopic("names");
        await evaluate("document.querySelector('#dialog-form input[aria-label=" + JSON.stringify(label)
            + "]').value = " + JSON.stringify(value));
        await clickFormButton("Apply");
    };
    const openNames = async () => {
        await clickLabel("F12 Names");
        await poll("the visible Names panel", () => evaluate(`
            !document.querySelector("#popup").hidden &&
            document.querySelector("#dialog-title").textContent === "Names and annotations" &&
            Boolean(document.querySelector('#dialog-form select[aria-label="Annotations"]'))
        `));
    };
    const namesRows = () => evaluate(
        "Array.from(document.querySelectorAll('#dialog-form select[aria-label=Annotations] option'), option => option.textContent)",
    );
    await runNamed("view.set-mode", '{"mode":"hex"}');
    await goto("1");
    await openNames();
    await clickFormButton("Add name");
    await enterAnnotation("Name", "Entry α");
    await poll("the new name in the list", async () => (await namesRows()).some((row) => row.includes("Entry α")));
    await clickFormButton("Add comment");
    await enterAnnotation("Comment", "Fixture comment");
    await poll("the new comment in the list", async () => (await namesRows()).some((row) => row.includes("Fixture comment")));
    await clickFormButton("Mark color");
    await poll("the color form", async () => (await text("#dialog-title")) === "Mark color");
    await clickFormButton("Apply");
    await poll("the color entry", async () => (await namesRows()).some((row) => row.includes("color")));
    await evaluate("document.querySelector('#dialog-form input[type=checkbox]').click()");
    await clickFormButton("Export sidecar");
    await waitStatus("Annotations ready to download");
    await click("#download");
    const sidecarName = "annotations.bin.hiewbie-meta.json";
    const sidecarBytes = await poll("downloaded annotation sidecar", async () => {
        try {
            const bytes = await readFile(join(downloads, sidecarName));
            try {
                JSON.parse(bytes);
                return bytes;
            } catch (error) {
                if (error instanceof SyntaxError) return false;
                throw error;
            }
        } catch (error) {
            if (error.code !== "ENOENT") throw error;
            return false;
        }
    });
    const sidecar = JSON.parse(sidecarBytes);
    assert.equal(sidecar.version, 3);
    assert.deepEqual(sidecar.source.sha256, [...createHash("sha256").update(annotationInput).digest()]);
    assert.equal(sidecar.source.len, annotationInput.length);
    assert.equal(sidecar.metadata.annotations.length, 3);
    assert(sidecar.metadata.bookmarks);
    assert.deepEqual(await readFile(annotationFixture), annotationInput);

    // Reopen the original File as a new document and import the sidecar.
    await selectFile("#file", annotationFixture);
    await runNamed("view.set-mode", '{"mode":"hex"}');
    await openNames();
    assert.deepEqual(await namesRows(), []);
    await setFileInput("#dialog-form input[type=file]", [join(downloads, sidecarName)]);
    await waitStatus("Annotations imported");
    await openNames();
    assert((await namesRows()).some((row) => row.includes("FO 1 · name · Entry α")));
    await clickFormButton("Go to");
    await waitPosition("0000000000000001");
    await goto("0");
    assert(await evaluate("Boolean(document.querySelector('#viewport .annotation_yellow'))"));
    assert.deepEqual(await readFile(annotationFixture), annotationInput);

    // Equal length with different bytes must fail revision verification.
    const wrongAnnotationFixture = join(directory, "annotations-wrong.bin");
    await writeFile(wrongAnnotationFixture, Buffer.alloc(annotationInput.length, 0x42));
    await selectFile("#file", wrongAnnotationFixture);
    await runNamed("view.set-mode", '{"mode":"hex"}');
    await openNames();
    await setFileInput("#dialog-form input[type=file]", [join(downloads, sidecarName)]);
    await waitStatus("Annotations belong to a different file revision");
    await openNames();
    assert.deepEqual(await namesRows(), []);
    await clickFormButton("Close");
    console.log("PASS: Chromium transferred names, comments, color marks and opt-in bookmarks through an exact-content sidecar, rejected a different revision, and preserved file bytes.");

    // H22-14. Keep the .text zero-fill tail and clear the bad directories.
    const tailBytes = damagedPeSample();
    tailBytes.fill(0, 0x98 + 112, 0x98 + 112 + 16 * 8);
    const tailImage = join(directory, "virtual-only.exe");
    const tailSidecar = join(directory, "virtual-only.hiewbie-meta.json");
    await writeFile(tailImage, tailBytes);
    await writeFile(tailSidecar, JSON.stringify({
        ...sidecar, version: 5,
        source: { len: tailBytes.length, sha256: [...createHash("sha256").update(tailBytes).digest()] },
        metadata: { annotations: [{
            id: 1, anchor: { domain: "virtual", address: 0x140001500, offset: null, length: 1, slice: null },
            value: { kind: "name", value: "buffer" },
        }] },
    }));
    await selectFile("#file", tailImage);
    await runNamed("view.set-mode", '{"mode":"hex"}');
    await openNames();
    await setFileInput("#dialog-form input[type=file]", [tailSidecar]);
    await waitStatus("Annotations imported");
    await openNames();
    assert.deepEqual(await namesRows(), ["VA 140001500 · name · buffer · Virtual only (no file offset)"]);
    assert.equal(await evaluate(`Array.from(document.querySelectorAll("#dialog-form button"))
        .find(button => button.textContent === "Go to")?.disabled`), true);
    await evaluate(`document.querySelector("#dialog-form select[aria-label=Annotations]")
        .dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true }))`);
    await clickFormButton("Close");
    await waitPosition("0000000000000000");
    assert.deepEqual(await readFile(tailImage), tailBytes);
    console.log("PASS: Chromium labeled a zero-fill name and disabled file navigation on it.");
    const markFixture = join(directory, "colors.bin");
    const markInput = Buffer.alloc(64, 0x50); // A single-byte instruction in each x86 mode.
    await writeFile(markFixture, markInput);
    const markTime = (await stat(markFixture)).mtimeMs;
    await selectFile("#file", markFixture);
    await mode("Hex");
    // The four named colors and a console attribute from the full palette.
    const colors = ["yellow", "cyan", "green", "magenta", "4F"];
    const colorClass = (name) => name === "plain" ? "plain"
        : name === "4F" ? "annotation_attribute.fg-f.bg-4" : "annotation_" + name;
    for (const [index, color] of colors.entries()) {
        await goto(String(index + 1));
        await openNames();
        await clickFormButton("Mark color");
        await poll("the color selector", () => evaluate(
            "Boolean(document.querySelector('#dialog-form select[aria-label=Color]'))"));
        await evaluate("document.querySelector('#dialog-form select[aria-label=Color]').value = " + JSON.stringify(color));
        await clickFormButton("Apply");
        await poll("the saved range", async () => (await namesRows()).length === index + 1);
        await clickFormButton("Close");
    }
    await goto("0");
    for (const view of ["Hex", "Decode", "Text"]) {
        await mode(view);
        const palette = await evaluate(`(() => {
            const style = (element) => {
                if (!element || !element.textContent.trim()) return null;
                const {color, backgroundColor} = getComputedStyle(element);
                return [color, backgroundColor];
            };
            const colorClass = ${colorClass.toString()};
            return ["plain", ...${JSON.stringify(colors)}].map(name =>
                style([...document.querySelectorAll("#viewport ." + colorClass(name))]
                    .find(element => element.textContent.trim())));
        })()`);
        assert(palette.every(pair => pair && pair[0] !== pair[1]), view + " " + JSON.stringify(palette));
        assert.equal(new Set(palette.map(pair => pair.join("/"))).size, 6, view);
        assert.deepEqual(palette.at(-1), ["rgb(255, 255, 255)", "rgb(170, 0, 0)"], view);
    }
    assert.deepEqual(await readFile(markFixture), markInput);
    assert.equal((await stat(markFixture)).mtimeMs, markTime);
    console.log("PASS: The four named colors and a palette attribute stay distinct from ordinary bytes in Hex, Decode and Text.");
    const cryptInput = Buffer.from([0x00, 0x55, 0xAA, 0x15]);
    const cryptFixture = join(directory, "crypt.bin");
    await writeFile(cryptFixture, cryptInput);
    await selectFile("#file", cryptFixture);
    await runNamed("view.set-mode", '{"mode":"hex"}');
    await goto("0");
    await key("*");
    await goto("3");
    await key("*");
    await runNamed("crypt.block", "{}");
    await poll("CryBlk", async () => (await text("#dialog-title")) === "CryBlk");
    const traceButton = ".crypt-stepping [aria-keyshortcuts=F11]";
    const tracePosition = ".crypt-position";
    const traceGutter = ".crypt-gutter > span";
    const stepPosition = (expected) => poll("Crypt " + expected, async () =>
        (await text(tracePosition)) === expected);
    await stepPosition("No instructions");
    assert(await evaluate(`document.querySelector("${traceButton}").disabled`));
    const traceSource = "; start\nADD BL,1\n\nXOR AL,55 ; toggle\nLOOP 2";
    await pasteActiveDialogText(traceSource);
    await stepPosition("Start 1 of 3");
    assert.equal(await evaluate(`document.querySelector("${traceGutter}").textContent`),
        "\n  1→\n\n  2 \n  3 ");
    // The source field owns text input. Trace becomes available in the list controls.
    assert.equal(await key("+", false, false, true), true);
    assert.equal(await key("-"), true);
    await key("F11");
    await evaluate(`document.querySelector("${traceButton}").focus()`);
    await key("+", false, false, true);
    await stepPosition("Start 2 of 3");
    await key("-");
    await stepPosition("Start 1 of 3");
    await key("F11");
    await stepPosition("Start 2 of 3");
    const registerAt = (index) => evaluate(`document.querySelectorAll(".crypt-registers span")[${index}].textContent`);
    assert.equal(await registerAt(1), "rbx=00000000`00000001");
    await click(traceButton);
    await stepPosition("Start 3 of 3");
    assert.equal(await registerAt(0), "rax=00000000`00000055");
    await key("F11");
    await stepPosition("Start 2 of 3");
    assert.equal(await evaluate(`document.querySelector("${traceGutter}").textContent`),
        "\n  1 \n\n  2→\n  3 ");
    assert(!(await text("#position")).includes("EDITMODE"));
    assert.deepEqual(await readFile(cryptFixture), cryptInput);
    await clickFormButton("Clear program");
    await stepPosition("No instructions");
    assert.equal(await registerAt(0), "rax=00000000`00000000");
    assert.equal(await registerAt(1), "rbx=00000000`00000000");
    await evaluate('document.querySelector("#dialog-form textarea").focus()');
    console.log("PASS: Crypt Trace stepped the registers and LOOP, moved the start past comments and blank lines, and kept the file unchanged.");
    const crySource = "\tXOR AL,55\nROL AL,1\nADD AL,10\nLOOP 1";
    const clipboardProgram = crySource.replaceAll("\n", "\r\n");
    assert.deepEqual(await pasteActiveDialogText(clipboardProgram),
        [crySource, crySource.length, crySource.length, true, true, ""]);
    await evaluate('document.querySelector("#dialog-form textarea").setSelectionRange(0, 4)');
    for (const [invalid, error] of [
        ["MOV AL,0\u001b[21~", "Paste contains control characters"],
        ["NEG AL\rLOOP 1", "Paste contains control characters"],
        ["é".repeat(8193), "Paste exceeds the field limit"],
    ]) {
        assert.deepEqual(await pasteActiveDialogText(invalid), [crySource, 0, 4, true, true, error]);
    }
    await selectDialogText(0, 0, 1);
    assert.deepEqual(await pasteActiveDialogText("1\n0"), ["0", 0, 1, true, true, "Paste contains control characters"]);
    assert.deepEqual(await pasteActiveDialogText("0"), ["0", 1, 1, true, true, ""]);
    await selectDialogText(1, 0, 1);
    assert.deepEqual(await pasteActiveDialogText("界"), ["4", 0, 1, true, true, "Paste is outside the active field syntax"]);
    assert.deepEqual(await pasteActiveDialogText("4"), ["4", 1, 1, true, true, ""]);
    assert.equal(await evaluate('document.querySelector("#dialog-form pre").hidden'), true);
    assert(!(await text("#position")).includes("EDITMODE"));
    await clickFormButton("Prepare program download");
    await poll("Crypt program download", () => evaluate("Boolean(document.querySelector('#dialog-form a[download]:not([hidden])'))"));
    await click("#dialog-form a[download]");
    const cryProgram = "[HiewCrypt 7.40]\r\n.Byte\r\n.Forward\r\n" + crySource.replaceAll("\n", "\r\n") + "\r\n";
    assert.equal((await downloadBytes("hiewbie.cry", cryProgram.length)).toString(), cryProgram);
    await clickFormButton("Preview");
    await poll("Crypt golden preview", async () => (await text("#dialog-form pre")) === "BA 10 0F 90");
    await clickFormButton("Prepare preview download");
    await poll("Crypt preview download", () => evaluate(
        "document.querySelector('#dialog-form a[download]').download === 'crypt.bin.crypt.bin'",
    ));
    await click("#dialog-form a[download]");
    const expectedCrypt = Buffer.from([0xBA, 0x10, 0x0F, 0x90]);
    assert.deepEqual(await downloadBytes("crypt.bin.crypt.bin", 4), expectedCrypt);
    await clickFormButton("Cancel");
    await poll("the returned Crypt draft", () => evaluate("!document.querySelector('#dialog-form textarea').parentElement.hidden"));
    assert.deepEqual(await readFile(cryptFixture), cryptInput);
    assert(!(await text("#position")).includes("EDITMODE"));
    await clickFormButton("Preview");
    await poll("the repeated Crypt preview", async () => (await text("#dialog-form pre")) === "BA 10 0F 90");
    await clickFormButton("Apply");
    await poll("Crypt pending bytes", async () => (await text("#position")).includes("EDITMODE *"));
    await key("z", true);
    await poll("undo of the whole Crypt apply", async () => !(await text("#position")).includes("EDITMODE *"));
    await key("y", true);
    await poll("redo of the whole Crypt apply", async () => (await text("#position")).includes("EDITMODE *"));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("crypt.bin.patched", 4), expectedCrypt);
    await runNamed("crypt.settings", "{}");
    await poll("CrySet", async () => (await text("#dialog-title")) === "CrySet");
    await evaluate("document.querySelector('#dialog-form textarea').value = 'NEG AL'");
    await setFileInput("#dialog-form input[type=file]", [join(downloads, "hiewbie.cry")]);
    await poll("loaded Crypt settings", async () => (await evaluate("document.querySelector('#dialog-form textarea').value")) === crySource);
    await clickFormButton("Save settings");
    await poll("saved Crypt settings", () => evaluate("document.querySelector('#popup').hidden"));
    await runNamed("navigate.goto", '{"offset":"0"}');
    await waitPosition("0000000000000000");
    await clickLabel("F7 Crypt");
    await poll("the configured value-mode Crypt preview", async () => (await text("#dialog-form pre")) === "EF");
    await clickFormButton("Cancel");
    await clickFormButton("Cancel");
    await runNamed("edit.discard", "{}");
    await poll("the closed Crypt edit", async () => !(await text("#position")).includes("EDITMODE"));
    assert.deepEqual(await readFile(cryptFixture), cryptInput);
    console.log("PASS: Chromium safely pasted a multiline Crypt program and its range, loaded and stored it, previewed and exported exact bytes, applied one undoable edit, and reused the settings.");

    const importInput = Buffer.alloc(16 * 1024 * 1024 + 3, 0x73);
    importInput[0] = 0x11;
    importInput[1] = 0x22;
    importInput[importInput.length - 1] = 0x33;
    const importSource = join(directory, "block-import-source.bin");
    const importTarget = join(directory, "block-import-target.bin");
    const originalTarget = Buffer.from("ABCD");
    await writeFile(importSource, importInput);
    await writeFile(importTarget, originalTarget);
    await selectFile("#file", importTarget);
    await runNamed("view.set-mode", '{"mode":"hex"}');
    await goto("1");
    const openBlockImport = async () => {
        await runNamed("block.import", "{}");
        await poll("the block import form", async () => (await text("#dialog-title")) === "Import block");
        await setFileInput("#dialog-form input[type=file]", [importSource]);
        await selectDialogText(0, 0, 1);
        assert.deepEqual(await pasteActiveDialogText("2\r\u001b[21~"),
            ["0", 0, 1, true, true, "Paste contains control characters"]);
        assert.deepEqual(await pasteActiveDialogText("2"), ["2", 1, 1, true, true, ""]);
        await selectDialogText(1, 0, 0);
        assert.deepEqual(await pasteActiveDialogText("1".repeat(25)),
            ["", 0, 0, true, true, "Paste exceeds the field limit"]);
        assert.deepEqual(await pasteActiveDialogText("1000000"), ["1000000", 7, 7, true, true, ""]);
        assert.equal(await evaluate(`[...document.querySelectorAll("#dialog-form button")]
            .find((button) => button.textContent === "Import block").disabled`), true);
        await evaluate('document.querySelector("#dialog-form select").value = "insert"');
        await clickFormButton("Review import");
        await poll("the exact reviewed insertion", async () =>
            (await text('#dialog-form [role="alert"]')) === "Insert 16777216 bytes at 1.");
    };
    const storageOrigin = new URL(base).origin;
    await cdp("Storage.overrideQuotaForOrigin", { origin: storageOrigin, quotaSize: 1024 });
    try {
        await openBlockImport();
        await clickFormButton("Import block");
        await waitStatus("Not enough browser storage");
        assert(!(await text("#position")).includes("EDITMODE"));
    } finally {
        await cdp("Storage.overrideQuotaForOrigin", { origin: storageOrigin });
    }
    await openBlockImport();
    await clickFormButton("Import block");
    await waitStatus("Block import staged");
    const stagedCount = () => evaluate(`(async () => {
        const root = await navigator.storage.getDirectory();
        const staging = await root.getDirectoryHandle("hiewbie-imports");
        let count = 0;
        for await (const name of staging.keys()) if (name.endsWith(".snapshot")) count++;
        return count;
    })()`);
    assert.equal(await stagedCount(), 1);
    await key("z", true);
    await poll("undo of the complete import", async () => !(await text("#position")).includes("EDITMODE *"));
    await key("y", true);
    await poll("redo of the complete import", async () => (await text("#position")).includes("EDITMODE *"));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    const expectedImport = Buffer.concat([originalTarget.subarray(0, 1),
        importInput.subarray(2, 2 + 16 * 1024 * 1024), originalTarget.subarray(1)]);
    assert.deepEqual(await downloadBytes("block-import-target.bin.patched", expectedImport.length), expectedImport);
    assert.deepEqual(await readFile(importTarget), originalTarget);
    assert.deepEqual(await readFile(importSource), importInput);
    await runNamed("edit.discard", "{}");
    await poll("released import staging file", async () => (await stagedCount()) === 0);

    const fillFixture = join(directory, "block-fill-large.bin");
    await writeFile(fillFixture, importInput);
    await selectFile("#file", fillFixture);
    await runNamed("view.set-mode", '{"mode":"hex"}');
    await runNamed("block.select-all", "{}");
    await runNamed("block.export", "{}");
    await waitStatus("Raw block ready to download");
    await click("#download");
    assert.deepEqual(await downloadBytes("block-fill-large.bin.block.bin", importInput.length), importInput);
    await runMenuAction("Edit", "block.fill");
    const fillField = '#dialog-form input[type="text"]';
    await poll("the block fill field", () => evaluate(`Boolean(document.querySelector(${JSON.stringify(fillField)}))`));
    await evaluate(`document.querySelector(${JSON.stringify(fillField)}).setSelectionRange(0, 2)`);
    const pasteFillPattern = (value) => evaluate(`(() => {
        const field = document.querySelector(${JSON.stringify(fillField)});
        const clipboard = new DataTransfer();
        clipboard.setData("text/plain", ${JSON.stringify(value)});
        field.dispatchEvent(new ClipboardEvent("paste", { clipboardData: clipboard, bubbles: true, cancelable: true }));
        return [field.value, field.selectionStart, field.selectionEnd, document.activeElement === field];
    })()`);
    for (const [value, message] of [
        ["66\r\x1b[20~", "Paste contains control characters"],
        ["a".repeat(161), "Paste exceeds the field limit"],
        ["7g", "Paste is outside the active field syntax"],
    ]) {
        assert.deepEqual(await pasteFillPattern(value), ["00", 0, 2, true]);
        assert.equal(await text('#dialog-form [role="alert"]'), message);
    }
    assert.deepEqual(await pasteFillPattern("66 7"), ["66 7", 4, 4, true]);
    await clickFormButton("Fill block");
    await poll("the refused half byte", async () =>
        (await text('#dialog-form [role="alert"]')).includes("7 has an odd number of digits"));
    await evaluate(`document.querySelector(${JSON.stringify(fillField)}).select()`);
    assert.deepEqual(await pasteFillPattern("0x66,\r\n0x7f"), ["0x66, 0x7f", 10, 10, true]);
    assert.equal(await text("#dialog-title"), "Fill block");
    assert(!(await text("#position")).includes("EDITMODE"));
    await clickFormButton("Fill block");
    await waitStatus("Block fill staged");
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    const fillExpected = Buffer.alloc(importInput.length, Buffer.from([102, 127]));
    assert.deepEqual(await downloadBytes("block-fill-large.bin.patched", fillExpected.length), fillExpected);
    assert.deepEqual(await readFile(fillFixture), importInput);
    await runNamed("edit.discard", "{}");
    await poll("the closed block edit", async () => !(await text("#position")).includes("EDITMODE"));

    // The button takes a seed of its own. The command with a seed has known bytes.
    await runNamed("block.select-all", "{}");
    await runMenuAction("Edit", "block.fill");
    await clickFormButton("Random bytes");
    await waitStatus("Random bytes staged");
    await runNamed("edit.discard", "{}");
    await poll("the closed first random fill", async () => !(await text("#position")).includes("EDITMODE"));
    await runNamed("block.select-all", "{}");
    await runNamed("block.fill-random", '{"seed":"1234567"}');
    await waitStatus("Random bytes staged");
    await rm(join(downloads, "block-fill-large.bin.patched"));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    const randomFill = await downloadBytes("block-fill-large.bin.patched", importInput.length);
    assert.equal(randomFill.length, importInput.length);
    assert.equal(randomFill.readBigUInt64LE(0), 6457827717110365317n);
    assert.equal(randomFill.readBigUInt64LE(8), 3203168211198807973n);
    await runNamed("edit.discard", "{}");
    await poll("the closed random fill", async () => !(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium kept rejected fill paste and valid pasted bytes in the draft until submission, verified exact large raw and fill downloads, and released origin-private import staging after discard.");

    const original = Buffer.from([0xeb, 0x03, 0x90, 0x90, 0x90, 0xc3, 0x41, 0x42, 0, 0x80]);
    const fixture = join(directory, "tiny.bin");
    await writeFile(fixture, original);
    await selectFile("#file", fixture);
    await poll("the selected local file", async () => (await text("#filename")) === "tiny.bin");
    await selectCommand("edit.insert-fill");
    const insertRestriction = await evaluate(`(() => ({
        title: document.querySelector("#dialog-title").textContent,
        selected: document.querySelector("#dialog-form select")?.value,
        alert: document.querySelector('#dialog-form [role="alert"]')?.textContent,
        buttons: [...document.querySelectorAll("#dialog-form button")]
            .map((button) => ({ text: button.textContent, disabled: button.disabled })),
    }))()`);
    assert.equal(insertRestriction.alert, "", JSON.stringify(insertRestriction));
    assert(!await evaluate('document.querySelector("#dialog-form [type=submit]").disabled'));
    assert(!await evaluate('document.querySelector("#dialog-form input").closest("label").hidden'));
    await dismissPanels();
    await waitPosition("0000000000000000");

    await openGoto();
    await submit("FFFF");
    await poll("the rejected Goto stays open", async () =>
        (await text("#dialog-title")) === "Goto" &&
        (await text('#dialog-form [role="alert"]')).length > 0);
    assert.equal(await evaluate('document.querySelector("#dialog-form input").value'), "FFFF");
    await key("F1");
    await poll("Help nested over rejected Goto", async () => (await text("#dialog-title")) === "Help");
    await key("Escape");
    assert.equal(await text("#dialog-title"), "Goto");
    assert.equal(await evaluate('document.querySelector("#dialog-form input").value'), "FFFF");
    await submit("0");
    await waitPosition("0000000000000000");
    await poll("closed corrected Goto prompt", () => evaluate('document.querySelector("#popup").hidden'));

    await runNamed("navigate.goto", '{"offset":9007199254740993}');
    assert((await text('#dialog-form [role="alert"]')).includes("safe range"));
    assert(!await evaluate('document.querySelector("#popup").hidden'));
    await dismissPanels();
    await waitPosition("0000000000000000");

    await mode("Decode");
    await poll("the shared x86 decode", async () => /jmp/i.test(await text("#viewport")));
    await key("1");
    await waitPosition("0000000000000005");
    await key("0");
    await waitPosition("0000000000000000");
    await key("F3");
    await poll("Code edit transaction", async () => (await text("#position")).includes("EDITMODE"));
    await clickLabel("F2 Asm");
    await previewInstruction("nop");
    await poll("default instruction preview preserves the original tail", async () =>
        (await text(".assembly-comparison")) === "Before\nEB 03\nAfter\n90 03");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickFormButton("Apply");
    await poll("portable assembler changed the file", async () => (await text("#position")).includes("EDITMODE *"));
    await discardEdits();
    await poll("discarded assembly", async () => !(await text("#position")).includes("EDITMODE"));
    await goto("0000000000000000");
    await mode("Text");
    assert((await text("#viewport")).includes("AB"));
    const screenDimensions = await evaluate(`
        (() => {
            const viewport = document.querySelector("#viewport");
            const style = getComputedStyle(viewport);
            const meter = document.createElement("canvas").getContext("2d");
            meter.font = style.fontSize + " " + style.fontFamily;
            return {
                columns: Math.min(240, Math.max(28, Math.floor(viewport.clientWidth / meter.measureText("0").width))),
                rows: viewport.querySelectorAll(".row").length,
            };
        })()
    `);
    await requestScreenDownload("tiny.bin.screen.txt", async () => {
        const event = await cdpKey("π", "KeyP", 1);
        assert.equal(event.defaultPrevented, true, "The Option character reaches the screen-export binding");
    });
    await click("#download");
    const stride = screenDimensions.columns + 1;
    const body = Buffer.alloc(stride * screenDimensions.rows, 0x20);
    Buffer.from([0xeb, 0x20, 0x90, 0x90, 0x90, 0xc3, 0x41, 0x42, 0x20, 0x80]).copy(body);
    for (let y = 0; y < screenDimensions.rows; y++) {
        body.write("\r\n", (y + 1) * stride - 2, "ascii");
    }
    const snapshot = await downloadBytes("tiny.bin.screen.txt", body.length);
    assert.deepEqual(snapshot, body);
    assert.deepEqual(await readFile(fixture), original);
    assert(!(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium routed an injected Option character through the browser adapter and exported exact screen bytes.");
    await mode("Hex");

    await clickLabel("F7 Search");
    await evaluate(`(() => {
        const field = document.querySelector('#dialog-form input[type="text"]');
        const checks = document.querySelectorAll('#dialog-form input[type="checkbox"]');
        field.value = "41 42";
        field.setSelectionRange(3, 5);
        checks[3].checked = true;
        checks[4].checked = true;
    })()`);
    await key("F1");
    await poll("Help nested over Search", async () => (await text("#dialog-title")) === "Help");
    await clickFormButton("Advanced commands");
    await poll("Advanced commands nested over Help and Search", async () =>
        (await text("#dialog-title")) === "Advanced commands");
    await key("Escape");
    assert.equal(await text("#dialog-title"), "Help");
    await key("Escape");
    await poll("the exact restored Search prompt", async () =>
        (await text("#dialog-title")) === "Search");
    assert.deepEqual(await evaluate(`(() => {
        const field = document.querySelector('#dialog-form input[type="text"]');
        const checks = document.querySelectorAll('#dialog-form input[type="checkbox"]');
        return [field.value, field.selectionStart, field.selectionEnd,
            checks[3].checked, checks[4].checked, document.activeElement === field];
    })()`), ["41 42", 3, 5, true, true, true]);
    await evaluate(`(() => {
        const field = document.querySelector('#dialog-form input[type="text"]');
        const checks = document.querySelectorAll('#dialog-form input[type="checkbox"]');
        field.value = "";
        field.setSelectionRange(0, 0);
        checks[3].checked = false;
        checks[4].checked = false;
    })()`);
    const paste = (text) => evaluate(`
        (() => {
            const input = document.querySelector("#dialog-form input[type=text]");
            const data = new DataTransfer();
            data.setData("text/plain", ${JSON.stringify(text)});
            input.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
            return input.value;
        })()
    `);
    assert.equal(await paste("41\n42\u001b[21~"), "");
    assert((await text('#dialog-form [role="alert"]')).includes("control"));
    assert.equal(await paste("GG"), "");
    assert((await text('#dialog-form [role="alert"]')).includes("syntax"));
    assert.equal(await paste("0".repeat(4097)), "");
    assert((await text('#dialog-form [role="alert"]')).includes("limit"));
    assert.equal(await paste("41 ?? 0?"), "41 ?? 0?");
    assert.equal(await evaluate('document.querySelector("#popup").hidden'), false);
    await evaluate('document.querySelector("#dialog-form").requestSubmit()');
    await waitStatus("Match at 0000000000000006");
    await goto("0000000000000007");
    await key("F3");
    await poll("edit transaction", async () => (await text("#position")).includes("EDITMODE"));
    await key("5");
    await poll("the pending high-nibble edit", async () =>
        (await text("#viewport .caret")) === "2");
    await key("A");
    await waitPosition("0000000000000008");
    await key("z", true);
    await poll("undo restored the original low nibble", async () => (await text("#position")).includes("EDITMODE *"));
    await key("z", true);
    await poll("second undo cleared dirtiness", async () => !(await text("#position")).includes("*"));
    await key("y", true);
    await poll("redo restored the high nibble", async () => (await text("#position")).includes("EDITMODE *"));
    await key("y", true);
    await poll("second redo restored the pending byte", async () => (await text("#position")).includes("*"));
    await evaluate(`
        const next = document.querySelector("#file");
        const otherFile = new DataTransfer();
        otherFile.items.add(new File([Uint8Array.of(0x42)], "other.bin"));
        next.files = otherFile.files;
        next.dispatchEvent(new Event("change"));
    `);
    await poll("dirty-file protection", async () => (await text("#dialog-title")) === "Pending edits · open another file");
    await key("Escape");
    assert.equal(await text("#filename"), "tiny.bin");
    assert((await text("#position")).includes("EDITMODE *"));
    if (screenshot) {
        const image = await cdp("Page.captureScreenshot", { format: "png" });
        await writeFile(screenshot, Buffer.from(image.data, "base64"));
    }

    const localRequestsBeforeExport = requests.length;
    const screenName = "tiny.bin.screen.txt";
    await rm(join(downloads, screenName));
    await key("F1");
    const saveFromHelp = `[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "Save screen").click()`;
    await requestScreenDownload(screenName, () => evaluate(saveFromHelp));
    await click("#download");
    const dirtyScreen = await downloadBytes(screenName, 1);
    assert.match(dirtyScreen.toString("latin1").split("\r\n")[0], /41 5A[ -]00 80/);
    const lineLength = dirtyScreen.indexOf("\r\n") + 2;
    assert(lineLength > 28 && dirtyScreen.length % lineLength === 0);
    await rm(join(downloads, screenName));

    await key("F1");
    await poll("Help before the racing screen capture", async () => (await text("#dialog-title")) === "Help");
    await requestScreenDownload(screenName, () => evaluate(`(() => {
        const post = Worker.prototype.postMessage;
        Worker.prototype.postMessage = function(message, ...options) {
            if (message.kind === "screen") {
                globalThis.screenRaceWorker = this;
                post.call(this, { kind: "command", command: { action: "resize", columns: 28, rows: 2 } });
            }
            return post.call(this, message, ...options);
        };
        try { ${saveFromHelp}; }
        finally { Worker.prototype.postMessage = post; }
    })()`));
    await poll("the newer two-row worker frame", () => evaluate('document.querySelectorAll("#viewport .row").length === 2'));
    await click("#download");
    assert.deepEqual(await downloadBytes(screenName, dirtyScreen.length), dirtyScreen);
    await evaluate(`(() => {
        globalThis.screenRaceWorker.postMessage({ kind: "command", command: {
            action: "resize", columns: ${lineLength - 1}, rows: ${dirtyScreen.length / lineLength},
        } });
        delete globalThis.screenRaceWorker;
    })()`);
    assert((await text("#position")).includes("EDITMODE *"));
    assert.equal(await evaluate('document.querySelector("#download").download'), screenName);
    await evaluate(`
        for (const key of ["F9", "Escape"]) {
            document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
        }
    `);
    await waitStatus("Browser-session save canceled");
    assert.equal(await evaluate('document.querySelector("#download").hidden'), true);
    assert((await text("#position")).includes("EDITMODE *"));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    const patched = await downloadBytes("tiny.bin.patched", original.length);
    const expected = Buffer.from(original);
    expected[7] = 0x5a;
    assert.deepEqual(patched, expected);
    assert.deepEqual(await readFile(fixture), original);
    assert.equal(requests.length, localRequestsBeforeExport);
    console.log("PASS: Chromium downloaded the exact displayed dirty frame after a worker resize and exported the edited file independently.");
    assert((await text("#position")).includes("EDITMODE"));
    await discardEdits();
    await poll("discarded edit", async () => !(await text("#position")).includes("EDITMODE"));
    assert.equal(await evaluate('document.querySelector("#download").hidden'), true);

    await goto("0000000000000006");
    await key("*");
    await waitStatus("last byte");
    await key("ArrowRight");
    await waitPosition("0000000000000007");
    await key("*");
    await waitStatus("Block marked");
    const catalogRows = () => evaluate(`Array.from(
        document.querySelectorAll("#dialog-form button[data-extension]"),
        row => [row.textContent, row.title, row.disabled],
    )`);
    const cancelCatalog = async () => {
        assert.equal(await text("#dialog-title"), "Extensions");
        await checkTopic("plugins");
        await key("Escape");
        await poll("closed extension catalog", () => evaluate('document.querySelector("#popup").hidden'));
        await waitPosition("0000000000000007");
        assert.equal(await evaluate('document.querySelector("#download").hidden'), true);
    };
    await click("#extension-menu");
    const listed = await catalogRows();
    assert.deepEqual(listed.slice(0, 2), [
        ["First block byte", "Go to the first byte of the marked block", false],
        ["Invert block bits", "Stage a bitwise complement of the marked block", false],
    ]);
    await cancelCatalog();
    assert.equal(await runNamed("extensions.open"), "completed");
    assert.deepEqual(await catalogRows(), listed);
    await cancelCatalog();
    await key("F11");
    assert.deepEqual(await catalogRows(), listed);
    assert((await text("#dialog-form")).includes(legacyHem
        ? "Original HEM runs in an isolated portable x86 worker"
        : "This package does not include the opt-in original HEM worker"));
    assert.equal(await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "Load original HEM (.hem)").disabled`), !legacyHem);
    assert.equal(await evaluate(`document.querySelector('#dialog-form input[accept=".hem"]').disabled`), !legacyHem);
    assert.equal(await evaluate(`document.querySelector('#dialog-form input[accept=".hxe"]').disabled`), false);
    const manifest = join(directory, "extension.hxe");
    const manifestText = "hiewbie-extension 4\nkind=operation\nid=smoke\nname=Local complement\noperation=invert-block\n";
    const loadArtifact = async (content) => {
        await writeFile(manifest, content);
        await selectFile('#dialog-form input[type="file"]', manifest);
    };
    await loadArtifact("hiewbie-extension 1\nid=smoke\nname=Old text\noperation=invert-block\n");
    await waitStatus(".hxe must be a version 1 Core Wasm binary");
    await click("#extension-menu");
    await loadArtifact(wasmHeader);
    await waitStatus(".hxe has no hiewbie.manifest section");
    await click("#extension-menu");
    await loadArtifact(packHxe("\ufeff" + manifestText));
    await waitStatus("Extension manifest: missing hiewbie-extension 4 header");
    assert(!(await text("#position")).includes("EDITMODE"));
    await click("#extension-menu");
    // Unknown suffixes often have an empty MIME. A generic MIME also works;
    // renaming the artifact does not change its embedded ID or identity.
    await evaluate(`(() => {
        const picker = document.querySelector('#dialog-form input[type="file"]');
        if (picker.multiple || picker.accept !== ".hxe") throw new Error("Expected a single HXE chooser");
        const transfer = new DataTransfer();
        transfer.items.add(new File([Uint8Array.from(${JSON.stringify([...packHxe(manifestText)])})],
            "renamed-extension.HXE", {type: "application/octet-stream"}));
        picker.files = transfer.files;
        picker.dispatchEvent(new Event("change", {bubbles: true}));
    })()`);
    await waitStatus("Extension registered");
    await key("F11");
    await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "Local complement").click()`);
    await waitStatus("Block staged");
    await key("z", true);
    await poll("extension undo", async () => !(await text("#position")).includes("*"));
    await key("y", true);
    await poll("extension redo", async () => (await text("#position")).includes("*"));
    await evaluate(`
        (() => {
            const create = URL.createObjectURL;
            URL.createObjectURL = (blob) => {
                globalThis.extensionDownload = blob;
                return create.call(URL, blob);
            };
        })()
    `);
    await key("s", true);
    await waitStatus("Patched copy ready");
    const extensionBytes = await evaluate(`extensionDownload.arrayBuffer()
        .then((buffer) => [...new Uint8Array(buffer)])`);
    const transformed = Buffer.from(original);
    transformed[6] ^= 0xff;
    transformed[7] ^= 0xff;
    assert.deepEqual(Buffer.from(extensionBytes), transformed);
    assert.deepEqual(await readFile(fixture), original);
    await discardEdits();
    await poll("discarded extension", async () => !(await text("#position")).includes("EDITMODE"));

    // A key map changes typed text until it is turned off.
    const typingFixture = join(directory, "typing.txt");
    await writeFile(typingFixture, "Текст\n......\n");
    await selectFile("#file", typingFixture);
    const russianKeys = fileURLToPath(new URL("../examples/key-maps/russian-keys.hxe", import.meta.url));
    await click("#extension-menu");
    await selectFile('#dialog-form input[type="file"]', russianKeys);
    await waitStatus("Extension registered");
    const toggleKeyMap = async (message) => {
        await click("#extension-menu");
        await evaluate(`[...document.querySelectorAll("#dialog-form button")]
            .find((button) => button.textContent === "Russian keyboard").click()`);
        await waitStatus(message);
    };
    await toggleKeyMap("Russian keyboard: on");
    await mode("Text");
    await configureText({ encoding: "utf8" });
    await goto("b");
    await key("e", true);
    await poll("the Text edit", async () => (await text("#position")).includes("EDITMODE"));
    for (const typed of "ghbdtn") await key(typed);
    await poll("the typed Russian word", async () => (await text("#viewport")).includes("привет"));
    await discardEdits();
    await toggleKeyMap("Russian keyboard: off");
    await goto("b");
    await key("e", true);
    // Text mode sends printable keys only after the edit frame arrives.
    await poll("the second Text edit", async () => (await text("#position")).includes("EDITMODE"));
    for (const typed of "gh") await key(typed);
    await poll("the typed Latin letters", async () => (await text("#viewport")).includes("gh...."));
    await discardEdits();
    assert.equal(await readFile(typingFixture, "utf8"), "Текст\n......\n");
    console.log("PASS: Chromium typed Russian text with a key map until it was turned off.");

    // A contributed command runs a hash-pinned Wasm analysis on the worker in
    // fuel slices, so Escape still reaches it.
    const pluginExample = fileURLToPath(new URL("../examples/plugins/int3-runs/", import.meta.url));
    const pluginDirectory = join(directory, "plugins");
    await mkdir(pluginDirectory);
    for (const name of ["int3-runs.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(pluginExample, name)));
    }
    // This module's analysis loops forever: loop br 0 end.
    const spinModule = Buffer.from("0061736d01000000010a026000017f60017f017f03050400010100050401010102074b05066d656d6f72790200"
        + "0b686965776269655f61626900000d686965776269655f696e70757400010f686965776269655f616e616c797a6500020e6869657762"
        + "69655f6f757470757400030a1c04040041010b0600418080020b090003400c000b41000b040041000b", "hex");
    await writeFile(join(pluginDirectory, "spin.hxe"), packHxe(
        "hiewbie-extension 4\nkind=plugin\nid=spin\nname=Spinning analysis\nversion=1.0.0\ninput=window\n", spinModule));
    const paddingFixture = join(directory, "int3-padding.bin");
    const padding = Buffer.alloc(0x40, 0x90);
    padding.fill(0xcc, 0x10, 0x14);
    padding.fill(0xcc, 0x20, 0x23);
    padding.fill(0xcc, 0x38, 0x40);
    await writeFile(paddingFixture, padding);
    await selectFile("#file", paddingFixture);
    // The checked-in modules that ran here, with the SHA-256 of the bytes.
    const modulesRun = new Map();
    const loadPlugin = async (...names) => {
        for (const name of names.filter((file) => file.endsWith(".hxe"))) {
            const hash = createHash("sha256").update(await readFile(join(pluginDirectory, name))).digest("hex");
            modulesRun.set(basename(name, ".hxe"), hash);
        }
        // A command opened from Help returns to Help when its own panel closes.
        // Loading a module must start at the editor, or the Extensions button is
        // deliberately inert while that restored panel owns the input focus.
        await dismissPanels();
        await click("#extension-menu");
        await poll("the Extensions module picker", async () =>
            (await text("#dialog-title")) === "Extensions");
        await setFileInput('#dialog-form input[type="file"]', names.map((name) => join(pluginDirectory, name)));
        await poll("the closed Extensions module picker", () => evaluate('document.querySelector("#popup").hidden'));
    };
    const waitPlugin = (name) => poll(`the registered ${name}`, async () => {
        if (!(await evaluate('document.querySelector("#popup").hidden'))) {
            const state = await evaluate(`JSON.stringify({
                title: document.querySelector("#dialog-title").textContent,
                entries: [...document.querySelectorAll("#dialog-form button")]
                    .map((button) => button.textContent),
                status: document.querySelector("#status").textContent,
            })`);
            throw new Error(state);
        }
        await click("#extension-menu");
        const state = await evaluate(`(() => ({
            opened: document.querySelector("#dialog-title").textContent === "Extensions",
            entries: [...document.querySelectorAll("#dialog-form button")]
                .map((button) => button.textContent),
            status: document.querySelector("#status").textContent,
        }))()`);
        if (state.opened) await key("Escape");
        if (state.entries.includes(name)) return true;
        throw new Error(JSON.stringify(state));
    });
    const runEntry = (name) => evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === ${JSON.stringify(name)}).click()`);
    await loadPlugin("int3-runs.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.int3-runs.find"), "completed");
    await poll("the Wasm analysis findings", async () =>
        (await text("#dialog-title")) === "Extensions · Int3 padding runs");
    await checkHelpTopic("plugins");
    assert((await text("#dialog-form")).includes("2 int3 runs of 4 or more bytes"));
    assert.deepEqual(await evaluate(`[...document.querySelectorAll("#dialog-form .extension-finding")]
        .map((button) => button.textContent)`), ["00000010     4  int3 padding", "00000038     8  int3 padding"]);
    const findingButtons = () => evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .map((button) => button.textContent).filter((label) => /^F[34] /.test(label))`);
    // Both buttons and their keyboard equivalents share the same actions.
    // F3 underlines the findings in the view; the file stays clean.
    await clickFormButton("F3 Mark in views");
    await waitStatus("Marked 2 findings until the document changes");
    await poll("the clear-marks button", async () => (await text("#dialog-form")).includes("F3 Clear marks"));
    // F4 keeps them as comments, and F4 again takes them back.
    await clickFormButton("F4 Keep in Names");
    await waitStatus("Added 2 comments");
    await key("F4");
    await waitStatus("Removed 2 comments");
    await clickFormButton("F4 Keep in Names");
    await waitStatus("Added 2 comments");
    await evaluate('document.querySelectorAll("#dialog-form .extension-finding")[1].click()');
    await waitPosition("0000000000000038");
    await poll("the closed findings", () => evaluate('document.querySelector("#popup").hidden'));
    await runNamed("view.set-mode", '{"mode":"hex"}');
    await poll("the extension marks", () => evaluate("document.querySelectorAll('#viewport .extension_mark').length >= 2"));
    // The cursor is on a marked byte, so the status line shows its label.
    await waitStatus("[int3-runs] int3 padding");
    assert(!(await text("#position")).includes("*"));
    await key("F12");
    await poll("the kept findings in Names", async () =>
        (await text("#dialog-title")) === "Names and annotations");
    assert.deepEqual(await evaluate(`[...document.querySelectorAll('#dialog-form [aria-label="Annotations"] option')]
        .map((row) => row.textContent)`),
    ["FO 10 · comment · [int3-runs] int3 padding", "FO 38 · comment · [int3-runs] int3 padding"]);
    await key("Escape");
    await poll("the closed Names", () => evaluate('document.querySelector("#popup").hidden'));
    await goto("3F");
    assert.equal(await runNamed("extension.int3-runs.find"), "completed");
    await poll("the empty rerun cleanup actions", async () => {
        const dialog = await text("#dialog-form");
        return dialog.includes("F3 Clear marks") && dialog.includes("F4 Remove from Names");
    });
    // Modified keys must never fall through to the plain cleanup actions.
    assert.equal(await key("F3", false, false, true), true);
    assert.equal(await key("F4", true), true);
    assert.deepEqual(await findingButtons(), ["F3 Clear marks", "F4 Remove from Names"]);
    await key("F3");
    await waitStatus("Marks cleared");
    assert.deepEqual(await findingButtons(), ["F4 Remove from Names"]);
    assert.equal(await key("F3"), true);
    await clickFormButton("F4 Remove from Names");
    await waitStatus("Removed 2 comments");
    assert.deepEqual(await findingButtons(), []);
    assert.equal(await key("F4"), true);
    await key("Escape");
    await poll("the closed empty rerun", () => evaluate('document.querySelector("#popup").hidden'));
    await loadPlugin("spin.hxe");
    await waitStatus("Extension registered");
    await key("F11");
    await runEntry("Spinning analysis");
    await waitStatus("Running Spinning analysis · Esc cancels");
    await key("Escape");
    await waitStatus("Extension canceled; the document is unchanged");
    assert(!(await text("#position")).includes("*"));
    assert.deepEqual(await readFile(paddingFixture), padding);
    console.log("PASS: Chromium verified and ran a Wasm analysis on the worker, marked, kept and jumped to a finding, and canceled an endless module.");

    // A module's own view lists parsed fields; a row with an address goes there.
    const viewExample = fileURLToPath(new URL("../examples/plugins/mz-header/", import.meta.url));
    for (const name of ["mz-header.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(viewExample, name)));
    }
    const peFixture = join(directory, "pe-header.bin");
    const peHeader = Buffer.alloc(0xb0);
    peHeader.write("MZ", 0, "latin1");
    peHeader.writeUInt32LE(0x80, 0x3c);
    peHeader.write("PE\0\0", 0x80, "latin1");
    peHeader.writeUInt16LE(0x8664, 0x84);
    await writeFile(peFixture, peHeader);
    await selectFile("#file", peFixture);
    await loadPlugin("mz-header.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.mz-header.inspect"), "completed");
    await poll("the extension view", async () =>
        (await text("#dialog-title")) === "Extensions · MZ and PE headers");
    const viewRows = await evaluate(`[...document.querySelectorAll("#dialog-form .extension-view > *")]
        .map((row) => row.textContent)`);
    assert.equal(viewRows[0], `${" ".repeat(8)} - DOS header`);
    const headingColor = await evaluate(`(() => {
        const heading = document.querySelector("#dialog-form .extension-view .row-heading");
        return heading?.textContent === "- DOS header"
            && getComputedStyle(heading).color !== getComputedStyle(heading.parentElement).color;
    })()`);
    assert(headingColor, "The section title has no color of its own");
    // Space and Enter on a section title reach the module, which folds it.
    const firstRow = () => evaluate('document.querySelector("#dialog-form .extension-view > button")?.textContent.trim()');
    await evaluate('document.querySelector("#dialog-form .extension-view > button").focus()');
    // Real key presses, so a button that also clicked on Space would unfold it.
    await cdpKey(" ", "Space", 0, " ");
    await poll("the folded section", async () => (await firstRow()) === "+ DOS header");
    assert((await evaluate('document.querySelectorAll("#dialog-form .extension-view > button").length')) < viewRows.length);
    assert.equal(await evaluate("document.activeElement.textContent.trim()"), "+ DOS header");
    await cdpKey("Enter", "Enter", 0, "\r");
    await poll("the unfolded section", async () => (await firstRow()) === "- DOS header");
    // The module's keys and the editor's finding actions share one set of
    // button bindings. F5 folds the view and a disabled key explains why.
    const actionButtons = () => evaluate(`[...document.querySelectorAll("#dialog-form [data-extension-key]")]
        .map((button) => [button.textContent, button.title, button.disabled])`);
    assert.deepEqual(await actionButtons(), [
        ["F5 Fold", "Fold both sections", false],
        ["F6 Unfold", "Both sections are unfolded", true],
        ["F3 Mark in views", "Underline the findings in the views until the document changes", false],
        ["F4 Keep in Names", "Add the findings to Names", false],
    ]);
    assert.deepEqual((await promptKeys()).filter(([name]) => /^F[3-6] /.test(name)), [
        ["F3 Mark in views", false], ["F4 Keep in Names", false], ["F5 Fold", false], ["F6 Unfold", true],
    ]);
    await cdpKey("F6", "F6", 0);
    await waitStatus("Both sections are unfolded");
    await cdpKey("F5", "F5", 0);
    await poll("the folded sections", async () => (await firstRow()) === "+ DOS header");
    assert.equal(await evaluate("document.activeElement.textContent.trim()"), "+ DOS header");
    await runEntry("F6 Unfold");
    await poll("the unfolded sections", async () => (await firstRow()) === "- DOS header");
    assert.equal(await evaluate("document.activeElement.textContent.trim()"), "- DOS header");
    const machineRow = `00000084 ${"Machine".padEnd(22)}8664  AMD64`;
    assert(viewRows.includes(machineRow), viewRows.join("\n"));
    await evaluate(`[...document.querySelectorAll("#dialog-form .extension-view > button")]
        .find((button) => button.textContent === ${JSON.stringify(machineRow)}).click()`);
    await waitPosition("0000000000000084");
    await poll("the closed view", () => evaluate('document.querySelector("#popup").hidden'));
    assert.deepEqual(await readFile(peFixture), peHeader);
    console.log("PASS: Chromium showed a Wasm module's own view, folded a section with a key, and went to the address of a field.");

    // A row without an address opens a command, here a dialog of the page.
    const menuExample = fileURLToPath(new URL("../examples/plugins/command-menu/", import.meta.url));
    for (const name of ["command-menu.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(menuExample, name)));
    }
    await loadPlugin("command-menu.hxe");
    await waitStatus("Extension registered");
    await cdpKey("G", "KeyG", 9);
    await poll("the command menu from its suggested shortcut", async () =>
        (await text("#dialog-title")) === "Extensions · Command menu");
    await key("Escape");
    await poll("the editor after the command shortcut", () => evaluate('document.querySelector("#popup").hidden'));
    const openCommand = async (label) => {
        assert.equal(await runNamed("extension.command-menu.open"), "completed");
        await poll("the command menu", async () =>
            (await text("#dialog-title")) === "Extensions · Command menu");
        await evaluate(`[...document.querySelectorAll("#dialog-form .extension-view > button")]
            .find((button) => button.textContent.includes(${JSON.stringify(label)})).click()`);
    };
    for (const [label, title] of [["Calculator", "Calculator"], ["Go to an address", "Goto"],
        ["Information about this file", "File information"]]) {
        await openCommand(label);
        await poll(`the dialog of ${label}`, async () => (await text("#dialog-title")).includes(title));
        await key("Escape");
        await poll("the closed dialog", () => evaluate('document.querySelector("#popup").hidden'));
    }
    // The page does not have this one, and the menu says so.
    await openCommand("recording");
    await waitStatus("The browser plays macros that the native editor recorded.");
    assert.equal(await text("#dialog-title"), "Extensions · Command menu");
    await key("Escape");
    await key("Escape");
    console.log("PASS: Chromium ran a contributed plugin command through the shared command index and opened editor dialogs from its rows.");

    // A row with a link shows it first. The test keeps the URL instead of
    // opening a page of another server.
    const timeExample = fileURLToPath(new URL("../examples/plugins/pe-time/", import.meta.url));
    for (const name of ["pe-time.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(timeExample, name)));
    }
    await loadPlugin("pe-time.hxe");
    await waitStatus("Extension registered");
    await evaluate("window.openedLinks = []; window.open = (...link) => { window.openedLinks.push(link); return null; }");
    const pressRow = (label) => evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent.includes(${JSON.stringify(label)})).click()`);
    assert.equal(await runNamed("extension.pe-time.inspect"), "completed");
    await poll("the link time", async () => (await text("#dialog-title")) === "Extensions · PE link time"
        && evaluate('Boolean(document.querySelector("#dialog-form .extension-view"))'));
    const formatLink = "https://learn.microsoft.com/windows/win32/debug/pe-format";
    for (const answer of ["Esc Back", "Open"]) {
        await pressRow("What the field means");
        await poll("the whole link", async () =>
            (await text("#dialog-form .extension-request-url")) === formatLink);
        assert.deepEqual(await evaluate("window.openedLinks"), []);
        await pressRow(answer);
        await poll("the results again", () =>
            evaluate('Boolean(document.querySelector("#dialog-form .extension-view"))'));
    }
    assert.deepEqual(await evaluate("window.openedLinks"), [[formatLink, "_blank", "noopener,noreferrer"]]);
    // Only the native editor can change the time of a file.
    await pressRow("Give the file this modification time");
    await waitStatus("A browser cannot change the time of a file");
    await evaluate("delete window.open; delete window.openedLinks;");
    await key("Escape");
    console.log("PASS: Chromium showed the link of a Wasm module and opened it only after the answer.");

    // The module keeps the folded sections as private data. A File opened
    // later runs in another worker and gets them from localStorage.
    const extensionData = () => evaluate('localStorage.getItem("hiewbie.extension-data.mz-header")');
    const openHeaderView = async () => {
        assert.equal(await runNamed("extension.mz-header.inspect"), "completed");
        await poll("the extension view", async () =>
            (await text("#dialog-title")) === "Extensions · MZ and PE headers");
    };
    assert.equal(await extensionData(), "0100");
    await goto("0");
    await openHeaderView();
    await evaluate('document.querySelector("#dialog-form .extension-view > button").focus()');
    await cdpKey(" ", "Space", 0, " ");
    await poll("the stored private data", async () => (await extensionData()) === "0101");
    await runEntry("Esc");
    await poll("the closed extension view", () => evaluate('document.querySelector("#popup").hidden'));
    await selectFile("#file", peFixture);
    await loadPlugin("mz-header.hxe");
    await waitStatus("Extension registered");
    await openHeaderView();
    assert.equal(await firstRow(), "+ DOS header");
    await runEntry("Esc");
    await key("F11");
    await runEntry("Forget MZ and PE headers data");
    await waitStatus("Removed the private data of MZ and PE headers");
    assert.equal(await extensionData(), null);
    await openHeaderView();
    assert.equal(await firstRow(), "- DOS header");
    await runEntry("Esc");
    console.log("PASS: Chromium kept a Wasm module's private data for the next File until Forget removed it.");

    // Both records describe sm_90. Only their file offsets distinguish them.
    const fatbinHost = join(directory, "cuda-host.elf");
    const fatbin = await readFile(new URL("../tests/fixtures/gpu/cuda-host.elf", import.meta.url));
    await writeFile(fatbinHost, fatbin);
    await writeFile(join(pluginDirectory, "fatbin.hxe"), await readFile(new URL("../plugins/fatbin/fatbin.hxe", import.meta.url)));
    await selectFile("#file", fatbinHost);
    await mode("Hex");
    await loadPlugin("fatbin.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.fatbin.browse"), "completed");
    await poll("two CUDA objects for the same target", async () =>
        (await text("#dialog-form")).includes("ID CB0"));
    await evaluate('[...document.querySelectorAll("#dialog-form .extension-view > button")].find(b => b.textContent.includes("ID CB0 ")).click()');
    await waitPosition("0000000000000CF0");
    await key("Backspace");
    await waitPosition("0000000000000000");
    await writeFile(join(pluginDirectory, "cubin.hxe"), await readFile(new URL("../plugins/cubin/cubin.hxe", import.meta.url)));
    await loadPlugin("cubin.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.fatbin.browse"), "completed");
    const secondImage = '[...document.querySelectorAll("#dialog-form .extension-view > button")].find(b => b.textContent.includes("ID CB0 "))';
    await poll("the second compressed member", () => evaluate(`Boolean(${secondImage})`));
    await evaluate(`${secondImage}.focus()`);
    await key("o");
    await poll("prepared CUBIN", async () => (await text("#dialog-form")).includes("ID CB0  Enter opens CUBIN"));
    await cdpKey("Enter", "Enter", 0, "\r");
    await poll("read-only logical offsets", async () => (await text("#filename")).includes("CF0+45A  Logical RO"));
    assert.equal(await runNamed("extension.cubin.browse"), "completed");
    await poll("kernels inside the member", async () => (await text("#dialog-form")).includes("Kernel  fill"));
    await evaluate('[...document.querySelectorAll("#dialog-form .extension-view > button")].find(b => b.textContent.includes("Kernel  fill")).click()');
    await waitPosition("0000000000000980");
    await key("Backspace");
    await waitPosition("0000000000000000");
    await key("Backspace");
    await poll("restored member selection", () => evaluate(`Boolean(${secondImage}) && document.activeElement === ${secondImage}`));
    assert((await text("#filename")).includes("cuda-host.elf"));
    await runEntry("Esc");
    assert.deepEqual(await readFile(fatbinHost), fatbin);
    console.log("PASS: Chromium inspected a kernel inside the second CUDA object and returned to the same row.");

    // Code, symbol and metadata destinations are separate in a CUDA object.
    const cubinFile = join(directory, "sample.cubin");
    const cubin = await readFile(new URL("../tests/fixtures/gpu/sample.cubin", import.meta.url));
    await writeFile(cubinFile, cubin);
    await selectFile("#file", cubinFile);
    await mode("Hex");
    await loadPlugin("cubin.hxe");
    await waitStatus("Extension registered");
    for (const [label, offset] of [["Kernel  fill", "0D00"], ["Symbol 20", "05B8"], [".nv.info.fill  96", "08E0"]]) {
        assert.equal(await runNamed("extension.cubin.browse"), "completed");
        await poll("CUBIN kernel list", async () => (await text("#dialog-form")).includes(label));
        await evaluate(`[...document.querySelectorAll("#dialog-form .extension-view > button")].find(b => b.textContent.includes(${JSON.stringify(label)})).click()`);
        await waitPosition(offset.padStart(16, "0"));
        await key("Backspace");
        await waitPosition("0000000000000000");
    }
    assert.deepEqual(await readFile(cubinFile), cubin);
    console.log("PASS: Chromium followed CUBIN code, symbol and metadata records and returned.");

    // Choosing an image or kernel cannot silently select a SASS variant.
    // The kernel list must close before the editor shows the instructions.
    const sm90Path = join(directory, "sass.fatbin");
    const sm90Source = await readFile(new URL("../tests/fixtures/gpu/sass.fatbin", import.meta.url));
    await writeFile(sm90Path, sm90Source);
    await writeFile(join(pluginDirectory, "sass.hxe"),
        await readFile(new URL("../plugins/sass/sass.hxe", import.meta.url)));
    await selectFile("#file", sm90Path);
    await mode("Hex");
    for (const name of ["fatbin.hxe", "cubin.hxe", "sass.hxe"]) {
        await loadPlugin(name);
        await waitStatus("Extension registered");
    }
    assert.equal(await runNamed("extension.fatbin.browse"), "completed");
    const hopper = '[...document.querySelectorAll("#dialog-form .extension-view > button")].find(b => b.textContent.includes("ID 4B0 "))';
    await poll("the compressed sm_90 image", () => evaluate(`Boolean(${hopper})`));
    await evaluate(`${hopper}.focus()`);
    await key("o");
    await poll("the prepared sm_90 image", async () => (await text("#dialog-form")).includes("ID 4B0  Enter opens CUBIN"));
    await cdpKey("Enter", "Enter", 0, "\r");
    await poll("the logical sm_90 image", async () => (await text("#filename")).includes("4F0+4DD  Logical RO"));
    const chooseKernel = async (label, at) => {
        assert.equal(await runNamed("extension.cubin.browse"), "completed");
        await poll(label, async () => (await text("#dialog-form")).includes(label));
        await evaluate(`[...document.querySelectorAll("#dialog-form .extension-view > button")].find(b => b.textContent.includes(${JSON.stringify(label)})).click()`);
        await waitPosition(at.padStart(16, "0"));
        await poll("the main editor", () => evaluate('document.querySelector("#popup").hidden'));
    };
    await chooseKernel("Kernel  paths", "A00");
    await clickLabel("F8 Header");
    await poll("the optional sm_90 profile", () => evaluate(
        `[...${architecture}?.options ?? []].some(option => option.value === "sass.sm90")`));
    assert.equal(await evaluate(`${architecture}.value`), "");
    await evaluate(`${architecture}.value = "sass.sm90";
        ${architecture}.dispatchEvent(new Event("change", { bubbles: true }))`);
    await poll("the chosen sm_90 profile", () => evaluate(`${architecture}?.value === "sass.sm90"`));
    await key("Escape");
    await mode("Decode");
    await poll("the start of paths in Decode", async () =>
        (await decodeRows()).includes("LDC") && await evaluate('document.querySelector("#popup").hidden'));
    await openGoto();
    await submit("B70");
    await waitPosition("0000000000000B70");
    await poll("an sm_90 branch in the main editor", async () =>
        (await decodeRows()).includes("@P1 BRA") && await evaluate('document.querySelector("#popup").hidden'));
    await resizePage(2240, 900);
    await runMenuAction("View", "view.toggle-inspector");
    await poll("the first load at the SASS destination", async () =>
        (await text("#inspector")).includes("LDG.E.STRONG.SYS R6,desc[UR4][R4.64]"));
    const slotBytes = await evaluate(
        '[...document.querySelectorAll("#inspector .inspector-bytes")].map(span => span.textContent)');
    assert.equal(slotBytes.length, 6);
    assert.deepEqual(slotBytes.slice(0, 2), ["81 79 06 04 04 00 00 00", "00 59 1F 0C 00 A8 2E 00"]);
    assert(await evaluate('document.querySelector("#popup").hidden'));
    await waitPosition("0000000000000B70");
    await runMenuAction("View", "view.toggle-inspector");
    await restorePage();
    for (const [press, offset] of [["ArrowDown", "B80"], ["ArrowUp", "B70"], ["1", "AF0"], ["Backspace", "B70"]]) {
        await key(press);
        await waitPosition(offset.padStart(16, "0"));
    }
    await chooseKernel("Kernel  tile", "880");
    await poll("the second kernel in Decode", async () => (await decodeRows()).includes("HMMA.16816.F32"));
    for (const at of ["B70", "A00", "0"]) {
        await key("Backspace");
        await waitPosition(at.padStart(16, "0"));
    }
    await key("Backspace");
    await poll("the same sm_90 image in the parent directory", () => evaluate(`Boolean(${hopper}) && document.activeElement === ${hopper}`));
    await runEntry("Esc");
    assert.deepEqual(await readFile(sm90Path), sm90Source);
    console.log("PASS: Chromium followed SASS branches in Decode and returned to the compressed image row.");

    // Index original byte offsets across CRLF and a multibyte comment. The
    // second branch must not take the first function's identically named label.
    const ptxFile = join(directory, "module.ptx");
    const ptx = Buffer.from((await readFile(new URL("../tests/fixtures/gpu/source.ptx", import.meta.url), "utf8"))
        .replace(/\r?\n/g, "\r\n"));
    await writeFile(ptxFile, ptx);
    await writeFile(join(pluginDirectory, "ptx.hxe"), await readFile(new URL("../plugins/ptx/ptx.hxe", import.meta.url)));
    await selectFile("#file", ptxFile);
    await mode("Hex");
    await loadPlugin("ptx.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.ptx.browse"), "completed");
    await poll("PTX function-local labels", async () =>
        (await text("#dialog-form")).includes("bra.uni -> done"));
    await evaluate('[...document.querySelectorAll("#dialog-form .extension-view > button")].find(b => b.textContent.includes("bra.uni -> done")).click()');
    await waitPosition(ptx.lastIndexOf("done:").toString(16).toUpperCase().padStart(16, "0"));
    await key("Backspace");
    await waitPosition("0000000000000000");
    assert.deepEqual(await readFile(ptxFile), ptx);
    console.log("PASS: Chromium followed a local PTX branch and returned to the original byte.");

    const plainFatbin = join(directory, "plain.fatbin");
    const plainBytes = await readFile(new URL("../tests/fixtures/gpu/nv-none.fatbin", import.meta.url));
    await writeFile(plainFatbin, plainBytes);
    await selectFile("#file", plainFatbin);
    await mode("Hex");
    await loadPlugin("fatbin.hxe");
    await waitStatus("Extension registered");
    await loadPlugin("ptx.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.fatbin.browse"), "completed");
    const sourceRow = '[...document.querySelectorAll("#dialog-form .extension-view > button")].find(b => b.textContent.includes("ID 10 "))';
    await poll("uncompressed PTX", () => evaluate(`Boolean(${sourceRow})`));
    await evaluate(`${sourceRow}.focus()`);
    await key("o");
    await poll("PTX slice prepared", async () => (await text("#dialog-form")).includes("Enter opens PTX"));
    await cdpKey("Enter", "Enter", 0, "\r");
    await poll("read-only PTX slice", async () => (await text("#filename")).includes("60+2B6  Slice RO"));
    assert.equal(await runNamed("extension.ptx.browse"), "completed");
    const sourceEntry = '[...document.querySelectorAll("#dialog-form .extension-view > button")].find(b => b.textContent.includes("  fill"))';
    await poll("PTX entry inside a direct slice", () => evaluate(`Boolean(${sourceEntry})`));
    await evaluate(`${sourceEntry}.click()`);
    await waitPosition("00000000000000D8");
    await key("Backspace");
    await waitPosition("0000000000000000");
    await key("Backspace");
    await poll("original PTX entry", () => evaluate(`document.activeElement === ${sourceRow} && Boolean(${sourceRow})`));
    await runEntry("Esc");
    assert.deepEqual(await readFile(plainFatbin), plainBytes);
    console.log("PASS: Chromium opened an uncompressed PTX slice in Text and returned to the same entry.");

    // A module with input=document reads the directory at the end of the File.
    // The bytes before it exceed the 64 KiB window of the other modules.
    const archiveExample = fileURLToPath(new URL("../examples/plugins/zip-entries/", import.meta.url));
    for (const name of ["zip-entries.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(archiveExample, name)));
    }
    const archiveFixture = join(directory, "entries.zip");
    const entryName = Buffer.from("note.txt", "latin1");
    const entryHeader = (signature, length) => {
        const header = Buffer.alloc(length);
        header.write(signature, 0, "latin1");
        return header;
    };
    const localHeader = entryHeader("PK\x03\x04", 30);
    localHeader.writeUInt16LE(entryName.length, 26);
    const directoryEntry = entryHeader("PK\x01\x02", 46);
    directoryEntry.writeUInt16LE(entryName.length, 28);
    const endRecord = entryHeader("PK\x05\x06", 22);
    endRecord.writeUInt16LE(1, 8);
    endRecord.writeUInt16LE(1, 10);
    endRecord.writeUInt32LE(directoryEntry.length + entryName.length, 12);
    endRecord.writeUInt32LE(localHeader.length + entryName.length, 16);
    const archivePrefix = Buffer.alloc(0x50000, 0x90);
    const archiveBytes = Buffer.concat([archivePrefix, localHeader, entryName, directoryEntry, entryName, endRecord]);
    await writeFile(archiveFixture, archiveBytes);
    await selectFile("#file", archiveFixture);
    await loadPlugin("zip-entries.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.zip-entries.browse"), "completed");
    await poll("the archive entries", async () => (await text("#dialog-title")) === "Extensions · ZIP entries");
    assert((await text("#dialog-form")).includes("1-1 of 1 entries"));
    const entryRow = `00050000 ${"0".padStart(12)}  stored     note.txt`;
    assert.equal(await evaluate('document.querySelector("#dialog-form .extension-view > button").textContent'), entryRow);
    await evaluate('document.querySelector("#dialog-form .extension-view > button").click()');
    await waitPosition("0000000000050000");
    await poll("the closed archive view", () => evaluate('document.querySelector("#popup").hidden'));
    assert.deepEqual(await readFile(archiveFixture), archiveBytes);
    console.log("PASS: Chromium let a Wasm module read the end of a File and went to the entry it found.");

    // F8 opens the extension whose manifest names the format of the File.
    const plainArchive = join(directory, "plain.zip");
    await writeFile(plainArchive, archiveBytes.subarray(archivePrefix.length));
    // The previous File owned the registration. The new File starts with
    // raw access and acquires the format handler only after loading it.
    const rawZipHeader = async () => {
        await key("F8");
        await poll("raw ZIP access without a format extension", async () =>
            (await text("#dialog-title")) === "Executable inspection"
            && (await text("#dialog-form")).includes("Raw bytes"));
        await key("Escape");
        await poll("the closed raw ZIP header", () => evaluate('document.querySelector("#popup").hidden'));
    };
    await selectFile("#file", plainArchive);
    await mode("Hex");
    await rawZipHeader();
    await loadPlugin("zip-entries.hxe");
    await waitStatus("Extension registered");
    await key("F8");
    await poll("the archive instead of a header", async () =>
        (await text("#dialog-title")) === "Extensions · ZIP entries"
        && (await text("#dialog-form")).includes("note.txt"));
    await key("F8");
    await poll("the editor's own page", async () =>
        (await text("#dialog-title")) === "Executable inspection"
        && (await text("#dialog-form")).includes("Raw bytes"));
    await key("Escape");
    await poll("the closed inspection", () => evaluate('document.querySelector("#popup").hidden'));
    await selectFile("#file", archiveFixture);
    await selectFile("#file", plainArchive);
    await mode("Hex");
    await rawZipHeader();
    await key("ArrowRight");
    await waitPosition("0000000000000001");
    assert.deepEqual(await readFile(plainArchive), archiveBytes.subarray(archivePrefix.length));
    console.log("PASS: Chromium opened a registered ZIP reader with F8 and preserved raw access in fresh Files.");

    // A module can give each finding a color.
    const imageExample = fileURLToPath(new URL("../examples/plugins/png-chunks/", import.meta.url));
    for (const name of ["png-chunks.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(imageExample, name)));
    }
    const imageFixture = join(directory, "pixel.png");
    const image = Buffer.from("89504e470d0a1a0a0000000d49484452000000010000000108000000003a7e9b55"
        + "0000000a49444154789c6368000000820081000000000000000049454e44ae426082", "hex");
    await writeFile(imageFixture, image);
    await selectFile("#file", imageFixture);
    await mode("Hex");
    await loadPlugin("png-chunks.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.png-chunks.inspect"), "completed");
    await poll("the chunks of the image", async () =>
        (await text("#dialog-form")).includes("3 chunks; 1 wrong CRC"));
    assert.deepEqual(await evaluate(`[...document.querySelectorAll("#dialog-form .extension-finding")]
        .slice(3, 6).map((row) => [row.textContent, row.firstChild.className])`), [
        ["00000021     4  length", "extension_yellow"],
        ["00000025     4  IDAT", "extension_cyan"],
        ["00000033     4  wrong CRC", "extension_magenta"],
    ]);
    await key("F3");
    await waitStatus("Marked 9 findings until the document changes");
    await key("Escape");
    await poll("the closed chunks", () => evaluate('document.querySelector("#popup").hidden'));
    await poll("the colors in the view", () => evaluate(`["yellow", "cyan", "green", "magenta"].every((color) =>
        document.querySelector("#viewport .extension_" + color))`));
    assert.deepEqual(await readFile(imageFixture), image);
    console.log("PASS: Chromium showed the fields of a format in the colors of a Wasm module.");

    // An extension that follows the cursor marks copies of the bytes there. The
    // worker runs it again after each move, without a request from the page.
    const followExample = fileURLToPath(new URL("../examples/plugins/same-bytes/", import.meta.url));
    for (const name of ["same-bytes.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(followExample, name)));
    }
    const repeatedFixture = join(directory, "repeated.bin");
    const repeated = Buffer.alloc(0x80);
    for (const [offset, value] of [[0x00, "ABCD"], [0x18, "WXYZ"], [0x24, "ABCD"], [0x40, "WXYZ"]]) {
        repeated.write(value, offset, "latin1");
    }
    await writeFile(repeatedFixture, repeated);
    await selectFile("#file", repeatedFixture);
    await mode("Hex");
    await loadPlugin("same-bytes.hxe");
    await waitStatus("Extension registered");
    // Marked bytes in the hexadecimal column, as text.
    const markedText = () => evaluate(`[...document.querySelectorAll("#viewport .extension_mark")]
        .map((span) => span.textContent).join(" ")`);
    assert.equal(await markedText(), "");
    await key("F11");
    await runEntry("Follow with Same bytes nearby");
    await poll("marks of the copy at 24", async () => /41\s*42\s*43\s*44/.test(await markedText()));
    assert(!/57\s*58/.test(await markedText()));
    await goto("18");
    await poll("marks of the copy at 40", async () => {
        const marked = await markedText();
        return /57\s*58\s*59\s*5A/.test(marked) && !/41\s*42/.test(marked);
    });
    await key("F11");
    await runEntry("Stop following with Same bytes nearby");
    await waitStatus("Same bytes nearby no longer follows the cursor");
    assert.equal(await markedText(), "");

    // The version 3 command opens the same analysis as a resident list beside
    // the editor. It owns focus only while the user is in the list, follows
    // cursor changes without a modal dialog, and remains independently
    // closable.
    await runNamed("extension.same-bytes.open");
    const residentState = () => evaluate(`(() => ({
        hidden: document.querySelector("#extension-resident").hidden,
        toggleHidden: document.querySelector("#extension-resident-toggle").hidden,
        title: document.querySelector("#extension-resident-title").textContent,
        summary: document.querySelector("#extension-resident-summary").textContent,
        rows: [...document.querySelectorAll("#extension-resident-view > button")]
            .map((row) => row.textContent),
        focused: document.querySelector("#editor-stage").dataset.residentFocused,
        rowFocused: document.activeElement.matches("#extension-resident-view > button"),
    }))()`);
    const resident = await poll("the resident same-bytes list", async () => {
        const state = await residentState();
        return !state.hidden && !state.toggleHidden && state.title === "Same bytes nearby"
            && state.focused === "true" && state.rowFocused && state.rows.length === 1 && state;
    });
    assert.match(resident.summary, /1 cop(?:y|ies)/);
    assert(resident.rows[0].includes("00000040"), JSON.stringify(resident));
    await key("Enter");
    await poll("the resident row destination", async () =>
        (await text("#position")).includes("00000040")
        && (await residentState()).focused === "false");
    await poll("the resident list after its cursor update", async () => {
        const state = await residentState();
        return !state.hidden && state.rows.length === 1 && state.rows[0].includes("00000018");
    });
    await click("#extension-resident-toggle");
    await poll("focus returned to the resident list", async () => {
        const state = await residentState();
        return state.focused === "true" && state.rowFocused;
    });
    await click("#extension-resident-close");
    await poll("the closed resident list", async () => {
        const state = await residentState();
        return state.hidden && state.toggleHidden;
    });
    assert.deepEqual(await readFile(repeatedFixture), repeated);
    console.log("PASS: Chromium kept legacy cursor-following marks and a focusable resident list in sync with the editor.");

    // What a module derives waits in the results until the user asks for it.
    const outputExample = fileURLToPath(new URL("../examples/plugins/copy-as-c/", import.meta.url));
    for (const name of ["copy-as-c.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(outputExample, name)));
    }
    await selectFile("#file", repeatedFixture);
    await loadPlugin("copy-as-c.hxe");
    await waitStatus("Extension registered");
    await mode("Hex");
    for (const offset of ["18", "1b"]) {
        await goto(offset);
        await key("*");
    }
    // The version 3 command appears in the ordinary command catalog only once
    // the page knows about the loaded module. Its availability follows the
    // completed block, and it reuses the established extension result flow.
    await waitStatus("Block marked");
    await runNamed("extension.copy-as-c.copy-as-c");
    await poll("the output results", async () =>
        (await text("#dialog-title")) === "Extensions · Block as a C array");
    assert.deepEqual(await findingButtons(), []);
    assert.equal(await key("F3"), true);
    assert.equal(await key("F4"), true);
    const outputControl = () => evaluate(`(() => {
        const control = document.querySelector("#dialog-form .extension-output");
        return { tag: control.tagName, text: control.textContent, name: control.download };
    })()`);
    assert.equal((await outputControl()).text, "F2 Save 108 bytes of text");
    // A stand-in keeps the clipboard of the person who runs this out of it.
    await evaluate(`Object.defineProperty(navigator, "clipboard", { configurable: true, value: {
        stored: "", writeText(text) { this.stored = text; return Promise.resolve(); },
        readText() { return Promise.resolve(this.stored); },
    } })`);
    await clickFormButton("Copy");
    await waitStatus("Copied 108 bytes of text");
    assert.equal(await evaluate("navigator.clipboard.stored"),
        "/* Generated by hiewbie copy-as-c. */\nstatic const unsigned char data[4] = {\n"
        + "    0x57, 0x58, 0x59, 0x5a,\n};\n");
    await key("F2");
    await poll("the output download", async () => (await outputControl()).tag === "A");
    assert.deepEqual(await outputControl(),
        { tag: "A", text: "Download repeated.bin.txt", name: "repeated.bin.txt" });
    assert.equal(await evaluate("extensionDownload.text()"),
        "/* Generated by hiewbie copy-as-c. */\nstatic const unsigned char data[4] = {\n"
        + "    0x57, 0x58, 0x59, 0x5a,\n};\n");
    await key("Escape");
    await poll("the closed output results", () => evaluate('document.querySelector("#popup").hidden'));
    assert.deepEqual(await readFile(repeatedFixture), repeated);
    console.log("PASS: Chromium offered what a Wasm module derived from a block as a download and as a copy.");

    // A module that declares arguments runs only after the user entered them.
    const valuesExample = fileURLToPath(new URL("../examples/plugins/dwords-in-range/", import.meta.url));
    for (const name of ["dwords-in-range.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(valuesExample, name)));
    }
    const addressFixture = join(directory, "addresses.bin");
    const addresses = Buffer.alloc(0x20);
    addresses.writeUInt32LE(0x401000, 8);
    addresses.writeUInt32LE(0x402000, 16);
    await writeFile(addressFixture, addresses);
    await selectFile("#file", addressFixture);
    await loadPlugin("dwords-in-range.hxe");
    await waitStatus("Extension registered");
    const openValues = async () => {
        assert.equal(await runNamed("extension.dwords-in-range.find"), "completed");
        await poll("the form of the module", async () =>
            (await evaluate('document.querySelectorAll("#dialog-form label input").length')) === 2);
    };
    const formValues = () => evaluate(`[...document.querySelectorAll("#dialog-form label input")]
        .map((field) => field.value)`);
    const runValues = (low, high) => evaluate(`(() => {
        const [low, high] = document.querySelectorAll("#dialog-form label input");
        low.value = ${JSON.stringify(low)};
        high.value = ${JSON.stringify(high)};
        document.querySelector("#dialog-form button[type=submit]").click();
    })()`);
    await openValues();
    assert.deepEqual(await formValues(), ["400000", "40FFFF"]);
    await runValues("401000", "4Z1FFF");
    await poll("the refused value", async () =>
        (await text('#dialog-form [role="alert"]')).includes("Highest value: enter hex, or decimal with t"));
    assert.deepEqual(await formValues(), ["401000", "4Z1FFF"]);
    await runValues("401000", "401FFF");
    await poll("the results for the entered values", async () =>
        (await text("#dialog-title")) === "Extensions · Dwords in a range"
        && (await text("#dialog-form")).includes("1 dwords in the range"));
    assert((await text("#dialog-form")).includes("dword 00401000"));
    await key("Escape");
    await poll("the closed results", () => evaluate('document.querySelector("#popup").hidden'));
    await openValues();
    assert.deepEqual(await formValues(), ["401000", "401FFF"]);
    // Cancel returns directly to the editor because this came from the
    // ordinary command index, not the F11 catalog.
    await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((control) => control.textContent === "Cancel").click()`);
    await poll("the closed contributed command form",
        () => evaluate('document.querySelector("#popup").hidden'));
    assert.deepEqual(await readFile(addressFixture), addresses);
    console.log("PASS: Chromium asked for the values of a Wasm module and kept them for the next run.");

    // A choice is a list in the form.
    const choiceExample = fileURLToPath(new URL("../examples/plugins/block-sum/", import.meta.url));
    for (const name of ["block-sum.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(choiceExample, name)));
    }
    const sumFixture = join(directory, "checksum.txt");
    await writeFile(sumFixture, "123456789");
    await selectFile("#file", sumFixture);
    await loadPlugin("block-sum.hxe");
    await waitStatus("Extension registered");
    await openApplicationMenu("Tools");
    assert.equal(await evaluate(`document.querySelector(${JSON.stringify(menuAction("extension.block-sum.checksum"))})
        .getAttribute("aria-disabled")`), "true");
    await key("Escape");
    await runNamed("view.set-mode", '{"mode":"hex"}');
    for (const offset of ["0", "8"]) {
        await goto(offset);
        await key("*");
    }
    await waitStatus("Block marked");
    const waitChoice = async (chosen) => {
        await poll("the list of the form", () => evaluate(
            `document.querySelector("#dialog-form label select")?.value === ${JSON.stringify(chosen)}`));
    };
    await runMenuAction("Tools", "extension.block-sum.checksum");
    await waitChoice("CRC-32");
    assert.deepEqual(await evaluate(`[...document.querySelectorAll("#dialog-form label option")]
        .map((item) => item.textContent)`), ["CRC-32", "CRC-16", "Adler-32", "Sum of bytes", "XOR of bytes"]);
    await evaluate(`(() => {
        document.querySelector("#dialog-form label select").value = "Sum of bytes";
        document.querySelector("#dialog-form button[type=submit]").click();
    })()`);
    await poll("the result for the choice", async () =>
        (await text("#dialog-form")).includes("Sum of bytes: 000001DD"));
    const checksumResults = await text("#dialog-form");
    assert.deepEqual(await findingButtons(), []);
    assert.equal(await key("F3"), true);
    assert.equal(await key("F4"), true);
    await clickFormButton("F1 Help");
    await poll("checksum result Help", async () =>
        (await text("#dialog-title")) === "Help · Checksum of the block 1.0.0");
    await key("Escape");
    await poll("the unchanged summary after Help", async () =>
        (await text("#dialog-form")) === checksumResults);
    await key("Escape");
    await poll("the closed checksum", () => evaluate('document.querySelector("#popup").hidden'));
    await openContext(await cellPoint(8));
    await invokeContext("extension.block-sum.checksum");
    await waitChoice("Sum of bytes");
    // F1 shows the help of the module, and F1 again the one of the editor.
    const formTitle = await text("#dialog-title");
    await key("F1");
    await poll("the help of the module", async () =>
        (await text("#dialog-title")) === "Help · Checksum of the block 1.0.0"
        && (await text("#dialog-form")).includes("Adler-32  as in zlib"));
    await key("F1");
    await poll("the help of the editor", async () => (await text("#dialog-title")) === "Help");
    await key("Escape");
    await key("Escape");
    await poll("the form behind the help", async () => (await text("#dialog-title")) === formTitle);
    await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((control) => control.textContent === "Cancel").click()`);
    await key("Escape");
    await poll("the closed choice", () => evaluate('document.querySelector("#popup").hidden'));
    assert.equal(await readFile(sumFixture, "utf8"), "123456789");
    console.log("PASS: Chromium kept a checksum summary and Help available without Mark or Keep actions.");

    // One module calls the service of another one in the same session.
    for (const name of ["base64-text", "base64-decoder"]) {
        for (const file of [`${name}.hxe`]) {
            const source = fileURLToPath(new URL(`../examples/plugins/${name}/${file}`, import.meta.url));
            await writeFile(join(pluginDirectory, file), await readFile(source));
        }
    }
    const encodedFixture = join(directory, "encoded.bin");
    await writeFile(encodedFixture, "\0aHR0cDovL2V4YW1wbGUuY29tLw==\0");
    await selectFile("#file", encodedFixture);
    await loadPlugin("base64-text.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.base64-text.inspect"), "failed");
    assert((await text('#dialog-form [role="alert"]')).includes("base64 1"));
    await key("Escape");
    await loadPlugin("base64-decoder.hxe");
    await waitPlugin("Base64 decoder");
    assert.equal(await runNamed("extension.base64-text.inspect"), "completed");
    await poll("the decoded text", async () =>
        (await text("#dialog-form")).includes("1 base64 texts"));
    assert.deepEqual(await evaluate(`[...document.querySelectorAll("#dialog-form .extension-finding")]
        .map((button) => button.textContent)`), ["00000001    1C  http://example.com/"]);
    await key("Escape");
    await poll("the closed decoded text", () => evaluate('document.querySelector("#popup").hidden'));
    console.log("PASS: Chromium ran a Wasm module with the service of another module.");

    // A module sends a request only after the user allows its server.
    lookup.listen(0, "127.0.0.1");
    await once(lookup, "listening");
    const lookupServer = `http://127.0.0.1:${lookup.address().port}`;
    const knownExample = fileURLToPath(new URL("../examples/plugins/known-file/", import.meta.url));
    const knownManifest = await readFile(join(knownExample, "known-file.manifest"), "utf8");
    const knownArtifact = await readFile(join(knownExample, "known-file.hxe"));
    await writeFile(join(pluginDirectory, "known-file.hxe"), knownArtifact);
    await writeFile(join(pluginDirectory, "known-file-local.hxe"), packHxe(
        knownManifest.replaceAll("http://127.0.0.1:5000", lookupServer), hxeModule(knownArtifact)));
    const knownFixture = join(directory, "known.bin");
    const known = Buffer.from("known file");
    const knownPath = `/lookup/sha256/${createHash("sha256").update(known).digest("hex").toUpperCase()}`;
    await writeFile(knownFixture, known);
    await selectFile("#file", knownFixture);
    await loadPlugin("known-file.hxe");
    await waitStatus("Extension registered");
    // Run the exact published artifact as well as the local-server fixture.
    // Declining the request exercises the guest without relying on port 5000.
    assert.equal(await runNamed("extension.known-file.lookup"), "completed");
    await poll("the published lookup arguments", () => evaluate('Boolean(document.querySelector("#dialog-form select"))'));
    await runEntry("Run");
    await poll("the published lookup permission", () => evaluate('Boolean(document.querySelector("#dialog-form .extension-request"))'));
    await key("Escape");
    await poll("the published lookup denial", async () => (await text("#dialog-form")).includes("The server was not asked"));
    await key("Escape");
    await selectFile("#file", knownFixture);
    await loadPlugin("known-file-local.hxe");
    await waitStatus("Extension registered");
    const knownTitle = "Extensions · Look up the file by its hash";
    const askKnown = async () => {
        assert.equal(await runNamed("extension.known-file.lookup"), "completed");
        await poll("the server field", () => evaluate('Boolean(document.querySelector("#dialog-form select"))'));
        await evaluate(`document.querySelector("#dialog-form select").value = ${JSON.stringify(lookupServer)}`);
        await runEntry("Run");
    };
    const knownQuestion = () => poll("the question about a request", () =>
        evaluate('Boolean(document.querySelector("#dialog-form .extension-request"))'));
    const knownResult = (expected) => poll(expected, async () => (await text("#dialog-title")) === knownTitle
        && (await text("#dialog-form")).includes(expected));
    const closeKnown = async () => {
        await key("Escape");
        await poll("the closed lookup", () => evaluate('document.querySelector("#popup").hidden'));
    };
    answerLookup = (response) => {
        // Two parts, and the second one comes late.
        response.write('{"FileName": "known.txt", ');
        setTimeout(() => response.end('"FileSize": "10", "source": "test"}'), 300);
    };
    await askKnown();
    await knownQuestion();
    assert.equal(await text("#dialog-form .extension-request-url"), lookupServer + knownPath);
    assert((await text("#dialog-form")).includes("with headers accept"));
    await key("Escape");
    await knownResult("The server was not asked");
    assert((await text("#dialog-form")).includes(`requests to ${lookupServer} are refused`));
    assert.deepEqual(lookups, []);
    await closeKnown();
    await askKnown();
    await knownQuestion();
    await runEntry("Send");
    await knownResult("The server knows this file");
    assert((await text("#dialog-form")).includes("Name       known.txt"));
    assert.equal(lookups.length, 1);
    const [lookupMethod, lookupPath, lookupHeaders] = lookups.pop();
    assert.deepEqual([lookupMethod, lookupPath], ["GET", knownPath]);
    assert.equal(lookupHeaders.cookie, undefined);
    assert.equal(lookupHeaders.referer, undefined);
    await closeKnown();
    // A browser does not say where a redirect leads, so nobody can allow it.
    answerLookup = (response) => response.writeHead(307, { Location: `${base}/build-info.json` }).end();
    await askKnown();
    await knownQuestion();
    await runEntry("Allow");
    await knownResult("The server did not answer");
    assert((await text("#dialog-form")).includes("a browser does not say where"));
    assert.equal(lookups.length, 1);
    await closeKnown();
    // The server of this session needs no other question. Its status goes to the
    // module, and an answer that the browser holds back is a failure.
    answerLookup = (response) => response.writeHead(503).end("busy");
    await askKnown();
    await knownResult("The server answered with status 503");
    await closeKnown();
    answerLookup = (response) => {
        response.removeHeader("Access-Control-Allow-Origin");
        response.end('{"FileName": "secret.txt"}');
    };
    await askKnown();
    await knownResult("The server did not answer");
    assert(!(await text("#dialog-form")).includes("secret.txt"));
    assert.equal(lookups.length, 3);
    await closeKnown();
    // Escape ends a request that nobody answers.
    const silent = new Promise((resolve) => {
        answerLookup = (response) => response.on("close", resolve);
    });
    await askKnown();
    await poll("the silent request", () => lookups.length === 4);
    assert(await evaluate('document.querySelector("#popup").hidden'));
    await key("Escape");
    await waitStatus("Extension canceled; the document is unchanged");
    await silent;
    await key("F11");
    await runEntry("Forget Look up the file by its hash decision");
    await waitStatus("Look up the file by its hash asks again before sending requests");
    await askKnown();
    await knownQuestion();
    await runEntry("Never");
    await knownResult("The server was not asked");
    assert((await evaluate('localStorage.getItem("hiewbie.extension-decisions")')).includes(lookupServer));
    await closeKnown();
    await key("F11");
    await runEntry("Forget Look up the file by its hash decision");
    await waitStatus("Look up the file by its hash asks again before sending requests");
    assert.equal(lookups.length, 4);
    assert.deepEqual(await readFile(knownFixture), known);
    console.log("PASS: Chromium asked before a Wasm module sent a request, kept to the decisions, and stopped a silent request.");
    console.log("PASS: Chromium gave a Wasm module the status of an answer, and no answer of a server that does not allow this site.");

    // A browser has no programs, so the module gets a refusal without a question.
    for (const name of ["file-type.hxe"]) {
        const source = fileURLToPath(new URL(`../examples/plugins/file-type/${name}`, import.meta.url));
        await writeFile(join(pluginDirectory, name), await readFile(source));
    }
    await loadPlugin("file-type.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.file-type.identify"), "completed");
    await poll("the program field", () => evaluate('Boolean(document.querySelector("#dialog-form select"))'));
    await runEntry("Run");
    await poll("the refused program", async () =>
        (await text("#dialog-form")).includes("a browser cannot run file"));
    await key("Escape");
    await poll("the closed refusal", () => evaluate('document.querySelector("#popup").hidden'));
    console.log("PASS: Chromium refused to run a program for a Wasm module, and the module went on.");

    // A long run says how far it is, and Escape still ends it.
    const entropyExample = fileURLToPath(new URL("../examples/plugins/entropy-map/", import.meta.url));
    for (const name of ["entropy-map.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(entropyExample, name)));
    }
    const hugeFixture = join(directory, "huge.bin");
    await writeFile(hugeFixture, "");
    await truncate(hugeFixture, 2 ** 32);
    await selectFile("#file", hugeFixture);
    await loadPlugin("entropy-map.hxe");
    await waitStatus("Extension registered");
    await key("F11");
    await runEntry("Entropy map");
    await waitStatus(" of 4096 MiB · Esc cancels");
    await key("Escape");
    await waitStatus("Extension canceled; the document is unchanged");
    console.log("PASS: Chromium showed the progress of a long Wasm run over 4 GiB and canceled it.");

    // The parts that are done appear while the run goes on, and stay after it.
    await truncate(hugeFixture, 2 ** 26);
    await selectFile("#file", hugeFixture);
    await loadPlugin("entropy-map.hxe");
    await waitStatus("Extension registered");
    await key("F11");
    await runEntry("Entropy map");
    const mapRows = () => evaluate('document.querySelectorAll("#dialog-form .extension-view > *").length');
    await poll("the first parts of a running analysis", async () => await mapRows() >= 2);
    assert.ok(await evaluate('[...document.querySelectorAll("#dialog-form .extension-view > button")].every((row) => row.disabled)'));
    assert.match(await text("#dialog-form"), /Esc Stop/);
    await key("Escape");
    await poll("the results of a stopped analysis", async () =>
        (await text("#dialog-form")).includes("Not complete"));
    const stoppedRows = await mapRows();
    assert.ok(stoppedRows >= 2 && stoppedRows < 128, `${stoppedRows} rows`);
    await evaluate('document.querySelectorAll("#dialog-form .extension-view > button")[1].click()');
    await waitPosition("0000000000080000");
    console.log("PASS: Chromium showed the parts of a running Wasm analysis and kept them after it was stopped.");

    await selectFile("#file", addressFixture);
    await loadPlugin("entropy-map.hxe");
    await waitStatus("Extension registered");
    await key("F11");
    await runEntry("Entropy map");
    await poll("the entropy map", async () =>
        (await text("#dialog-form")).includes("parts have more than 7.50 bits per byte"));
    await key("Escape");
    await poll("the closed entropy map", () => evaluate('document.querySelector("#popup").hidden'));

    // A value can be a file. The page reads it, and the module gets its content.
    const listExample = fileURLToPath(new URL("../examples/plugins/pattern-list/", import.meta.url));
    for (const name of ["pattern-list.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(listExample, name)));
    }
    const patternFixture = join(directory, "patterns.txt");
    const largeFixture = join(directory, "large.txt");
    await writeFile(patternFixture, "low address: 00 10 40 ??\n");
    await writeFile(largeFixture, Buffer.alloc(1024 * 1024 + 1));
    await loadPlugin("pattern-list.hxe");
    await waitStatus("Extension registered");
    const submitForm = () => evaluate('document.querySelector("#dialog-form button[type=submit]").click()');
    const openPatterns = async () => {
        assert.equal(await runNamed("extension.pattern-list.find"), "completed");
        await poll("the file field", () => evaluate(
            'document.querySelector("#dialog-form label input")?.type === "file"'));
    };
    await openPatterns();
    await submitForm();
    await poll("the missing file", async () =>
        (await text('#dialog-form [role="alert"]')).includes("Pattern file: choose a file"));
    await setFileInput("#dialog-form label input", [largeFixture]);
    await submitForm();
    await poll("the large file", async () =>
        (await text('#dialog-form [role="alert"]')) === "large.txt has more than 1 MiB.");
    await setFileInput("#dialog-form label input", [patternFixture]);
    await submitForm();
    const foundPattern = async () => (await text("#dialog-form")).includes("1 matches of 1 patterns")
        && (await text("#dialog-form")).includes("low address");
    await poll("the match of the chosen file", foundPattern);
    await key("Escape");
    await poll("the closed matches", () => evaluate('document.querySelector("#popup").hidden'));
    // The choice stays for the next run.
    await openPatterns();
    assert((await text("#dialog-form")).includes("Last: patterns.txt"));
    await submitForm();
    await poll("the match without a new choice", foundPattern);
    await key("Escape");
    await poll("the closed second matches", () => evaluate('document.querySelector("#popup").hidden'));
    console.log("PASS: Chromium gave a Wasm module the content of a file the user chose.");

    // The user chooses the profile that describes a microcode ROM. Another profile reads the same bytes in its way.
    const microcode = fileURLToPath(new URL("../plugins/microcode/", import.meta.url));
    const romFixture = join(directory, "rom.bin");
    await writeFile(join(pluginDirectory, "microcode.hxe"), await readFile(join(microcode, "microcode.hxe")));
    await writeFile(romFixture, Buffer.from("7890168F880E", "hex"));
    await selectFile("#file", romFixture);
    await loadPlugin("microcode.hxe");
    await waitStatus("Extension registered");
    for (const [profile, rows] of [
        ["intel-8086", ["SIGMA -> tmpB | CY 8", "M -> tmpC | UNC 15"]],
        ["demo-transfer", ["#UNK ; word 0x78", "#UNK ; word 0x90"]],
    ]) {
        assert.equal(await runNamed("extension.microcode.inspect"), "completed");
        await poll("the profile field", () => evaluate(
            'document.querySelector("#dialog-form label input")?.type === "file"'));
        await setFileInput("#dialog-form label input", [join(microcode, "profiles", `${profile}.ucode.json`)]);
        await submitForm();
        await poll(`the listing with ${profile}`, async () => {
            const listing = await text("#dialog-form");
            return rows.every((row) => listing.includes(row));
        });
        await key("Escape");
        await poll("the closed listing", () => evaluate('document.querySelector("#popup").hidden'));
    }
    console.log("PASS: Chromium listed microcode with two profiles the user chose.");

    // The operations behind a jump lead to their word, and the arrow keys reach the end of a row wider than the view.
    const wideProfile = join(directory, "wide.ucode.json");
    await writeFile(wideProfile, JSON.stringify({
        schema: 1, id: "wide", revision: "1", record: { bytes: 1, bits: 8 }, fields: { to: [1, 0] },
        rules: [{ mask: "0x0", value: "0x0", ops: [
            { name: "GOTO", args: [{ field: "to" }], target: { kind: "jump", low: "to" } },
            { name: "MEMORY_READ" }, { name: "SELECT_ALU" }, { name: "LATCH_RESULT" }, { name: "LAST_OPERATION" }] }],
        addresses: { bits: 8, map: [{ record: 0, count: 6, address: "0x0" }] },
    }));
    assert.equal(await runNamed("extension.microcode.inspect"), "completed");
    await poll("the field of the wide profile", () => evaluate(
        'document.querySelector("#dialog-form label input")?.type === "file"'));
    await setFileInput("#dialog-form label input", [wideProfile]);
    await submitForm();
    const jumpRow = `[...document.querySelectorAll("#dialog-form .extension-view > button")]
        .filter((row) => row.textContent.includes("LAST_OPERATION"))[1]`;
    await poll("the listing with the wide profile", () => evaluate(`Boolean(${jumpRow})`));
    await resizePage(420, 620);
    await evaluate("new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))");
    await evaluate(`${jumpRow}.focus()`);
    const lastOperation = () => evaluate(`(() => {
        const view = document.querySelector("#dialog-form .extension-view");
        const last = [...${jumpRow}.querySelectorAll("[data-column]")].at(-1);
        const hidden = last.getBoundingClientRect().right - view.getBoundingClientRect().left - view.clientWidth;
        return { selected: last.classList.contains("row-selected"), shown: hidden <= 1, hidden,
            scrolled: view.scrollLeft, focused: document.activeElement === ${jumpRow} };
    })()`);
    let state = await lastOperation();
    assert(!state.selected && !state.shown, JSON.stringify(state));
    let steps = 0;
    for (; steps < 20 && !state.shown; steps++) {
        await cdpKey("ArrowRight", "ArrowRight");
        state = await lastOperation();
    }
    assert(state.selected && state.shown && steps > 2, `after ${steps} steps: ${JSON.stringify(state)}`);
    await cdpKey("Enter", "Enter", 0, "\r");
    await waitPosition("0000000000000001");
    await restorePage();
    assert.equal(await runNamed("navigate.goto", '{"offset":0}'), "completed");
    await waitPosition("0000000000000000");
    console.log("PASS: Chromium reached the last operation behind a jump and went to its word.");

    // The same plugin decodes in Decode. Its architecture asks for the profile, and a wrong file changes nothing.
    await mode("Hex");
    await clickLabel("F8 Header");
    await poll("the microcode architecture", () => evaluate(
        `[...${architecture}?.options ?? []].some((option) => option.value === "microcode.microcode")`));
    await evaluate(`${architecture}.value = "microcode.microcode";
        ${architecture}.dispatchEvent(new Event("change", { bubbles: true }))`);
    const chooseDecoderFile = async (label, path) => {
        await poll("the file of the decoder", async () => (await text("#dialog-title")) === label);
        await setFileInput("#dialog-form label input", [path]);
        await submitForm();
    };
    await chooseDecoderFile("Microcode profile", romFixture);
    await poll("the reason of the plugin", async () => (await text('#dialog-form [role="alert"]')).includes("Invalid JSON"));
    await chooseDecoderFile("Microcode profile", join(microcode, "profiles", "intel-8086.ucode.json"));
    await poll("the name of the profile", async () => (await text("#dialog-title")) === "Executable inspection"
        && await evaluate(`${architecture}.selectedOptions[0].textContent === "Microcode: Intel 8086 (microcode.microcode)"`));
    await key("Escape");
    await poll("the microcode in Decode", async () => {
        const rows = await text("#viewport");
        return rows.includes("SIGMA -> tmpB | CY 8") && rows.includes("M -> tmpC | UNC 15");
    });
    console.log("PASS: Chromium decoded microcode in Decode with the profile the user chose.");

    // Another module takes the instruction set from a text file. Record 0 is at the cursor.
    await writeFile(join(pluginDirectory, "opcode-table.hxe"), await readFile(fileURLToPath(
        new URL("../examples/plugins/opcode-table/opcode-table.hxe", import.meta.url))));
    const tableFixture = join(directory, "demo.toy");
    const tableProgram = Buffer.from("TOY1\x10\x00\x11\x0a\x20\x01\x21\x01\x31\x02\xff\xff\x50\x00", "latin1");
    const table = join(directory, "toy16.txt");
    await writeFile(tableFixture, tableProgram);
    const tableText = ["name Toy 16", "record 2 big", "F000 1000 ldi r{8:4}, {x0:8}",
        "FF00 2000 add r{4:4}, r{0:4}", "FFF0 2100 dec r{0:4}", "F000 3000 jnz r{8:4}, {@0:8}",
        "FFFF FFFF halt", ""].join("\n");
    await writeFile(table, tableText);
    await selectFile("#file", tableFixture);
    await loadPlugin("opcode-table.hxe");
    await waitStatus("Extension registered");
    await mode("Hex");
    await openGoto();
    await submit("4");
    await waitPosition("0000000000000004");
    await clickLabel("F8 Header");
    await poll("the architecture of the table", () => evaluate(
        `[...${architecture}?.options ?? []].some((option) => option.value === "opcode-table.table")`));
    await evaluate(`${architecture}.value = "opcode-table.table";
        ${architecture}.dispatchEvent(new Event("change", { bubbles: true }))`);
    await chooseDecoderFile("Opcode table", table);
    await poll("the name in the table", () => evaluate(
        `${architecture}?.selectedOptions[0].textContent === "Opcode table: Toy 16 (opcode-table.table)"`));
    await key("Escape");
    await poll("the instructions of the table", async () => {
        const rows = await decodeRows();
        return ["ldi r0, 0x0", "add r0, r1", "halt", "#UNK"].every((row) => rows.includes(row));
    });
    await key("1");
    await waitPosition("0000000000000008");
    assert.deepEqual(await readFile(tableFixture), tableProgram);
    console.log("PASS: Chromium decoded a toy machine with the table of its instructions.");

    // The browser does not read a file that changed after it was chosen. The
    // form says so, and the decoder, its table and record 0 stay (#1366).
    const tableRows = await decodeRows();
    await clickLabel("F8 Header");
    await poll("the button for the table", () => evaluate(
        `[...document.querySelectorAll("#dialog-form button")].some((item) => item.textContent === "Opcode table...")`));
    await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((item) => item.textContent === "Opcode table...").click()`);
    await poll("the form for the table", async () => (await text("#dialog-title")) === "Opcode table");
    await setFileInput("#dialog-form label input", [table]);
    await writeFile(table, `${tableText}FFFF 7000 ret\n`);
    await submitForm();
    await poll("the reason of the browser", async () => (await text('#dialog-form [role="alert"]'))
        .startsWith("toy16.txt cannot be read."));
    assert.equal(await text("#dialog-title"), "Opcode table");
    await submitForm();
    await poll("a new choice", async () => (await text('#dialog-form [role="alert"]')) === "Choose a file.");
    await key("Escape");
    await poll("the inspector", async () => (await text("#dialog-title")) === "Executable inspection");
    assert.equal(await evaluate(`${architecture}.selectedOptions[0].textContent`),
        "Opcode table: Toy 16 (opcode-table.table)");
    await key("Escape");
    assert.equal(await decodeRows(), tableRows);
    console.log("PASS: Chromium kept the decoder's table when the chosen file could not be read.");

    // A larger file is read in parts. This one has the highest size there is.
    const diffExample = fileURLToPath(new URL("../examples/plugins/file-diff/", import.meta.url));
    for (const name of ["file-diff.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(diffExample, name)));
    }
    const startFixture = join(directory, "opened.bin");
    const comparedFixture = join(directory, "other.bin");
    const tooLargeFixture = join(directory, "huge-other.bin");
    const startBytes = Buffer.alloc(20 * 1024 * 1024);
    startBytes[0x100_0010] = 0x55;
    await writeFile(startFixture, startBytes);
    await writeFile(comparedFixture, "");
    await truncate(comparedFixture, 64 * 1024 * 1024);
    await writeFile(tooLargeFixture, "");
    await truncate(tooLargeFixture, 64 * 1024 * 1024 + 1);
    await selectFile("#file", startFixture);
    await loadPlugin("file-diff.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.file-diff.compare"), "completed");
    await poll("the field for the other file", () => evaluate(
        'document.querySelector("#dialog-form label input")?.type === "file"'));
    await setFileInput("#dialog-form label input", [tooLargeFixture]);
    await submitForm();
    await poll("the file above the limit", async () =>
        (await text('#dialog-form [role="alert"]')) === "huge-other.bin has more than 64 MiB.");
    await setFileInput("#dialog-form label input", [comparedFixture]);
    await submitForm();
    await poll("the compared files", async () =>
        (await text("#dialog-form")).includes("1 difference; the other file has 46137344 more bytes"), 90_000);
    assert((await text("#dialog-form")).includes("01000010      1  55"));
    await key("Escape");
    await poll("the closed differences", () => evaluate('document.querySelector("#popup").hidden'));
    console.log("PASS: Chromium compared the document with a file of 64 MiB.");

    // Text on the clipboard can stand in for a file, and a refusal starts nothing.
    await evaluate(`navigator.clipboard.stored = "\\0\\0!\\0"`);
    assert.equal(await runNamed("extension.file-diff.compare"), "completed");
    await poll("the field for the other file", () => evaluate(
        'document.querySelector("#dialog-form label input")?.type === "file"'));
    await evaluate(`navigator.clipboard.readText = () => Promise.reject(new DOMException("", "NotAllowedError"))`);
    await clickFormButton("Use clipboard text");
    await poll("the refused clipboard", async () =>
        (await text('#dialog-form [role="alert"]')) === "The browser did not allow to read the clipboard.");
    await evaluate(`navigator.clipboard.readText = function() { return Promise.resolve(this.stored); }`);
    await clickFormButton("Use clipboard text");
    await poll("the text in the field", () => evaluate(
        'document.querySelector("#dialog-form label input").files[0]?.name === "clipboard.txt"'));
    await submitForm();
    await poll("the comparison with the clipboard", async () =>
        (await text("#dialog-form")).includes("1 difference; this file has 20971516 more bytes"));
    await evaluate("delete navigator.clipboard");
    await key("Escape");
    await poll("the closed differences", () => evaluate('document.querySelector("#popup").hidden'));
    console.log("PASS: Chromium compared the document with text from the clipboard.");

    // A map fits the dialog, and each of its characters goes to its own bytes.
    const mapExample = fileURLToPath(new URL("../examples/plugins/byte-map/", import.meta.url));
    for (const name of ["byte-map.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(mapExample, name)));
    }
    const mapFixture = join(directory, "mapped.bin");
    await writeFile(mapFixture, Buffer.concat([Buffer.alloc(0x8000), Buffer.alloc(0x8000, 0xff)]));
    await selectFile("#file", mapFixture);
    await loadPlugin("byte-map.hxe");
    await waitStatus("Extension registered");
    await key("F11");
    await runEntry("Map of the file");
    // The rows of the map, and whether the dialog shows them to their ends.
    const mapView = () => evaluate(`(() => {
        const list = document.querySelector("#dialog-form .extension-view");
        if (!list || document.querySelector("#dialog-title").textContent !== "Extensions · Map of the file") return null;
        const texts = [...list.children].map((row) => row.textContent.slice(9));
        if (!texts.length) return null;
        return {
            columns: texts[0].length, rows: texts.length,
            whole: list.scrollWidth <= list.clientWidth && list.scrollHeight <= list.clientHeight,
            summary: document.querySelector("#dialog-form p").textContent,
        };
    })()`);
    const fitted = (view) => view?.whole && view.rows * view.columns >= 0x1_0000 / Number.parseInt(view.summary, 10)
        - view.columns;
    let shown = await poll("the map that fits the dialog", async () => {
        const view = await mapView();
        return fitted(view) && view.columns > 80 && view;
    });
    await resizePage(800, 620);
    const narrow = await poll("the map that fits a smaller window", async () => {
        const view = await mapView();
        return fitted(view) && view.columns < shown.columns && view;
    });
    assert(narrow.rows < shown.rows, `the map has ${narrow.rows} rows after ${shown.rows}`);
    await restorePage();
    shown = await poll("the map at its first size", async () => {
        const view = await mapView();
        return fitted(view) && view.columns === shown.columns && view.rows === shown.rows && view;
    });
    const part = Number.parseInt(shown.summary, 10);
    const shownAddress = () => evaluate('document.activeElement.textContent.slice(0, 8)');
    const address = (column, row) => ((row * shown.columns + column) * part).toString(16).toUpperCase().padStart(8, "0");
    // The arrow keys select a character, and the module zooms in there.
    await evaluate('document.querySelector("#dialog-form .extension-view > button").focus()');
    for (const name of ["ArrowDown", "ArrowRight", "ArrowRight"]) await key(name);
    assert.equal(await shownAddress(), address(2, 1));
    await key("+");
    await poll("the enlarged map", async () => Number.parseInt((await mapView())?.summary, 10) < part);
    await key("0");
    await poll("the whole map", async () => Number.parseInt((await mapView())?.summary, 10) === part);
    assert.equal(await shownAddress(), address(2, 1));
    // A click selects a character, and a double click goes to its bytes.
    const cell = await evaluate(`(() => {
        const box = document.querySelector("#dialog-form .extension-view").children[3].querySelector('[data-column="5"]')
            .getBoundingClientRect();
        return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
    })()`);
    const clickCell = async (clickCount) => {
        for (const [type, buttons] of [["mousePressed", 1], ["mouseReleased", 0]]) {
            await cdp("Input.dispatchMouseEvent", { type, ...cell, button: "left", buttons, clickCount });
        }
    };
    await clickCell(1);
    await poll("the clicked character", async () => (await shownAddress()) === address(5, 3));
    assert(await evaluate('document.querySelector("#dialog-form .extension-view .row-selected").dataset.column === "5"'));
    await clickCell(1);
    await clickCell(2);
    await poll("the bytes of the character", async () =>
        (await text("#position")).includes(address(5, 3)) && await evaluate('document.querySelector("#popup").hidden'));
    await selectFile("#file", addressFixture);
    console.log("PASS: Chromium fitted the map of a Wasm module into the dialog and opened its parts.");

    // A module that declares reads=names gets the names of the open document.
    const namesExample = fileURLToPath(new URL("../examples/plugins/names-to-header/", import.meta.url));
    for (const name of ["names-to-header.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(namesExample, name)));
    }
    await runNamed("view.set-mode", '{"mode":"hex"}');
    await goto("8");
    await openNames();
    await clickFormButton("Add name");
    await enterAnnotation("Name", "lookup table");
    await poll("the name for the module", async () =>
        (await namesRows()).some((row) => row.includes("lookup table")));
    await key("Escape");
    await poll("the closed Names", () => evaluate('document.querySelector("#popup").hidden'));
    await loadPlugin("names-to-header.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.names-to-header.export"), "completed");
    await poll("the header from the names", async () =>
        (await text("#dialog-title")) === "Extensions · Names as a C header"
        && (await text("#dialog-form")).includes("1 name as a C header"));
    await key("F2");
    await poll("the header download", async () => (await outputControl()).tag === "A");
    assert.equal(await evaluate("extensionDownload.text()"),
        "/* Names from hiewbie, for a file of 32 bytes. */\n#define lookup_table 0x8 /* file offset */\n");
    await key("Escape");
    await poll("the closed header results", () => evaluate('document.querySelector("#popup").hidden'));
    assert.deepEqual(await readFile(addressFixture), addresses);
    console.log("PASS: Chromium gave a Wasm module the names of the document.");

    // A module that declares reads=image gets the sections and the file name.
    const sectionExample = fileURLToPath(new URL("../examples/plugins/section-entropy/", import.meta.url));
    for (const name of ["section-entropy.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(sectionExample, name)));
    }
    const mappedFixture = join(directory, "mapped.elf");
    // An x86-64 ELF file that maps its 128 bytes at 0x400000.
    const mapped = Buffer.alloc(0x80);
    mapped.write("7f454c46020101", 0, "hex");
    mapped.write("02003e0001000000", 0x10, "hex");
    mapped.writeUInt32LE(0x40, 0x20);
    mapped.write("400038000100", 0x34, "hex");
    mapped.write("0100000005000000", 0x40, "hex");
    mapped.writeUInt32LE(0x400000, 0x50);
    mapped.writeUInt32LE(0x80, 0x60);
    mapped.writeUInt32LE(0x80, 0x68);
    await writeFile(mappedFixture, mapped);
    await selectFile("#file", mappedFixture);
    await loadPlugin("section-entropy.hxe");
    await waitStatus("Extension registered");
    await goto("40");
    assert.equal(await runNamed("extension.section-entropy.analyze"), "completed");
    await poll("the sections of the File", async () => (await text("#dialog-form"))
        .includes("0 of 1 mapped parts have more than 7.50 bits per byte in mapped.elf"));
    const sectionRow = "#dialog-form .extension-view > button";
    assert((await text(sectionRow)).includes("LOAD[0]              0000000000400000 00000080"));
    await evaluate(`document.querySelector(${JSON.stringify(sectionRow)}).click()`);
    await waitPosition("0000000000000000");
    await poll("the closed sections", () => evaluate('document.querySelector("#popup").hidden'));
    assert.deepEqual(await readFile(mappedFixture), mapped);
    console.log("PASS: Chromium gave a Wasm module the sections and the name of the File.");

    // A module can suggest names, and F4 keeps them in Names.
    const nmExample = fileURLToPath(new URL("../examples/plugins/nm-names/", import.meta.url));
    for (const name of ["nm-names.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(nmExample, name)));
    }
    const symbolFixture = join(directory, "symbols.txt");
    await writeFile(symbolFixture, "0000000000400010 T run_once\n                 U exit\n");
    await loadPlugin("nm-names.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.nm-names.import"), "completed");
    await poll("the field for the list", () => evaluate(
        'document.querySelector("#dialog-form label input")?.type === "file"'));
    await setFileInput("#dialog-form label input", [symbolFixture]);
    await submitForm();
    await poll("the suggested name", async () => (await text("#dialog-form"))
        .includes("00000010     1  run_once · name"));
    await key("F4");
    await waitStatus("Added 1 name");
    await key("Escape");
    await poll("the closed names", () => evaluate('document.querySelector("#popup").hidden'));
    await runNamed("view.set-mode", '{"mode":"hex"}');
    await openNames();
    await poll("the kept name", async () =>
        (await namesRows()).some((row) => row.includes("[nm-names] run_once")));
    await key("Escape");
    await poll("the closed Names list", () => evaluate('document.querySelector("#popup").hidden'));
    assert.deepEqual(await readFile(mappedFixture), mapped);
    console.log("PASS: Chromium kept the names that a Wasm module suggested.");

    // A row's command runs after the panel closes. This module always reports
    // one row that lists references to 10h, so the list replaces the panel.
    const report = Buffer.from("C 16 2 analysis.reference-list Callers\n", "latin1");
    assert(report.length < 64);
    const codeSection = spinModule.indexOf(Buffer.from("0a1c04", "hex"));
    const callersModule = Buffer.concat([
        spinModule.subarray(0, codeSection),
        Buffer.from("0a1704040041010b0600418080020b040041", "hex"),
        Buffer.from([report.length]),
        Buffer.from("0b040041000b", "hex"),
        Buffer.from([0x0b, report.length + 6, 1, 0, 0x41, 0, 0x0b, report.length]),
        report,
    ]);
    await writeFile(join(pluginDirectory, "callers.hxe"), packHxe(
        "hiewbie-extension 4\nkind=plugin\nid=callers\nname=Callers\nversion=1.0.0\ninput=window\n", callersModule));
    const jumpFixture = join(directory, "jump.bin");
    const jump = Buffer.alloc(0x40, 0x90);
    jump.set([0xeb, 0x0a], 4);
    await writeFile(jumpFixture, jump);
    await selectFile("#file", jumpFixture);
    await loadPlugin("callers.hxe");
    await waitStatus("Extension registered");
    await runNamed("view.set-mode", '{"mode":"hex"}');
    const openCallers = async () => {
        await key("F11");
        await runEntry("Callers");
        await poll("the command row", async () => (await text("#dialog-title")) === "Extensions · Callers");
    };
    await openCallers();
    assert.deepEqual(await evaluate(`[...document.querySelectorAll("#dialog-form .extension-view > *")]
        .map((row) => row.textContent)`), ["00000010 Callers · lists references to the address"]);
    await key("Escape");
    await poll("the canceled view", () => evaluate('document.querySelector("#popup").hidden'));
    await waitPosition("0000000000000000");
    await openCallers();
    await evaluate('document.querySelector("#dialog-form .extension-view > button").click()');
    await poll("the reference to the row", async () =>
        (await evaluate(`[...document.querySelectorAll('#dialog-form [aria-label="Reference results"] option')]
            .map((option) => option.textContent)`)).some((row) => row.startsWith("0000000000000004")));
    await waitPosition("0000000000000010");
    await key("Escape");
    await poll("the closed reference list", () => evaluate('document.querySelector("#popup").hidden'));
    assert.deepEqual(await readFile(jumpFixture), jump);
    console.log("PASS: Chromium ran a Wasm view row's command once, after its panel closed.");
    await selectFile("#file", paddingFixture);

    // An edit extension proposes bytes; the browser asks before staging them.
    const editExample = fileURLToPath(new URL("../examples/plugins/int3-to-nop/", import.meta.url));
    for (const name of ["int3-to-nop.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(editExample, name)));
    }
    await loadPlugin("int3-to-nop.hxe");
    await waitStatus("Extension registered");
    await mode("Hex");
    await goto("8");
    await key("*");
    await goto("3F");
    await key("*");
    await waitStatus("Block marked");
    const reviewEdit = async () => {
        assert.equal(await runNamed("extension.int3-to-nop.replace"), "completed");
        await poll("the edit proposal", async () => (await text("#dialog-form")).includes("proposes changes"));
        const review = await text("#dialog-form");
        for (const line of ["12 bytes in 2 ranges, 00000010-0000003F",
            "00000010: CC CC CC CC → 90 90 90 90", "2 int3 runs become NOP"]) {
            assert(review.includes(line), `${line} missing in ${review}`);
        }
    };
    await reviewEdit();
    await key("Escape");
    await waitStatus("Changes discarded; the document is unchanged");
    assert.deepEqual(await evaluate(`[...document.querySelectorAll("#dialog-form .extension-finding")]
        .map((button) => button.textContent)`), ["00000010     4  int3 padding", "00000038     8  int3 padding"]);
    assert(!(await text("#position")).includes("EDITMODE"));
    await key("Escape");
    await poll("the closed findings", () => evaluate('document.querySelector("#popup").hidden'));
    await reviewEdit();
    await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "Apply").click()`);
    await poll("the staged proposal", async () => (await text("#status")).startsWith("Staged 12 changed bytes"));
    await poll("the closed review", () => evaluate('document.querySelector("#popup").hidden'));
    assert((await text("#position")).includes("EDITMODE"));
    assert.deepEqual(await readFile(paddingFixture), padding);
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    const nopCopy = Buffer.from(padding);
    nopCopy.fill(0x90, 0x10, 0x14);
    nopCopy.fill(0x90, 0x38, 0x40);
    assert.deepEqual(await downloadBytes("int3-padding.bin.patched", padding.length), nopCopy);
    assert.deepEqual(await readFile(paddingFixture), padding);
    assert(!requests.some(([, path]) => ["/hem-worker.mjs", "/hiewbie_hem_browser.wasm"].includes(path)));
    console.log("PASS: Chromium ran the Wasm edit plugin without requesting the HEM runtime.");
    await discardEdits();
    await poll("discarded proposal", async () => !(await text("#position")).includes("EDITMODE"));
    // With capability=resize a proposal can change the length of the document.
    const resizeExample = fileURLToPath(new URL("../examples/plugins/hex-to-bytes/", import.meta.url));
    for (const name of ["hex-to-bytes.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(resizeExample, name)));
    }
    const hexFixture = join(directory, "hex.txt");
    await writeFile(hexFixture, "4D 5A 90 00 tail");
    await selectFile("#file", hexFixture);
    await loadPlugin("hex-to-bytes.hxe");
    await waitStatus("Extension registered");
    await mode("Hex");
    for (const offset of ["0", "A"]) {
        await goto(offset);
        await key("*");
    }
    await waitStatus("Block marked");
    assert.equal(await runNamed("extension.hex-to-bytes.decode"), "completed");
    await poll("the resize proposal", async () => (await text("#dialog-form")).includes("proposes changes"));
    const resizeReview = await text("#dialog-form");
    for (const line of ["-11 +4 bytes in 1 range, 00000000-0000000A",
        "The file gets 7 bytes shorter; what follows moves"]) {
        assert(resizeReview.includes(line), `${line} missing in ${resizeReview}`);
    }
    await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "Apply").click()`);
    await poll("the staged resize", async () => (await text("#status")).startsWith("Staged -11 +4 bytes"));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("hex.txt.patched", 9), Buffer.from("MZ\x90\x00 tail", "latin1"));
    await discardEdits();
    await poll("the discarded resize", async () => !(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium let a Wasm module shorten the document after consent.");
    // One module shows a field, marks it, leads to its bytes and corrects them.
    const checksumExample = fileURLToPath(new URL("../examples/plugins/pe-checksum/", import.meta.url));
    for (const name of ["pe-checksum.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(checksumExample, name)));
    }
    const checksumFixture = join(directory, "checksum.exe");
    const wrongChecksum = Buffer.alloc(0x9c);
    wrongChecksum.write("MZ", 0, "latin1");
    wrongChecksum.writeUInt32LE(0x40, 0x3c);
    wrongChecksum.write("PE\0\0", 0x40, "latin1");
    wrongChecksum.writeUInt16LE(0x8664, 0x44);
    wrongChecksum.writeUInt16LE(240, 0x54);
    wrongChecksum.writeUInt16LE(0x20b, 0x58);
    wrongChecksum.writeUInt32LE(1, 0x98);
    const rightChecksum = Buffer.from(wrongChecksum);
    const words = new Uint16Array(wrongChecksum.buffer.slice(wrongChecksum.byteOffset, wrongChecksum.byteOffset + 0x98));
    const wordSum = words.reduce((sum, word) => sum + word, 0);
    rightChecksum.writeUInt32LE((wordSum & 0xffff) + (wordSum >>> 16) + wrongChecksum.length, 0x98);
    await writeFile(checksumFixture, wrongChecksum);
    await selectFile("#file", checksumFixture);
    await mode("Hex");
    await loadPlugin("pe-checksum.hxe");
    await waitStatus("Extension registered");
    const runChecksum = async (action) => {
        assert.equal(await runNamed("extension.pe-checksum.inspect"), "completed");
        await poll("the action of the module", () =>
            evaluate('Boolean(document.querySelector("#dialog-form label select"))'));
        await evaluate(`document.querySelector("#dialog-form label select").value = ${JSON.stringify(action)}`);
        await submitForm();
        await poll("the checked field", async () => (await text("#dialog-form")).includes("The checksum is wrong"));
    };
    await runChecksum("Show");
    assert(!(await text("#dialog-form")).includes("proposes changes"));
    await key("F4");
    await waitStatus("Added 2 comments");
    await key("F3");
    await waitStatus("Marked 2 findings until the document changes");
    await evaluate(`[...document.querySelectorAll("#dialog-form .extension-view > button")]
        .find((button) => button.textContent.includes("CheckSum  00000001")).click()`);
    await waitPosition("0000000000000098");
    await poll("the marked field", () => evaluate('Boolean(document.querySelector("#viewport .extension_magenta"))'));
    assert(!(await text("#position")).includes("EDITMODE"));
    await runChecksum("Correct");
    assert((await text("#dialog-form")).includes("00000098: 01 00 00 00 → "));
    await runEntry("Apply");
    await poll("the staged correction", async () => (await text("#position")).includes("EDITMODE"));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("checksum.exe.patched", rightChecksum.length), rightChecksum);
    await key("z", true);
    await poll("the undone correction", async () => /01[ -]00[ -]00[ -]00/.test(await text("#viewport")));
    await discardEdits();
    await poll("the discarded correction", async () => !(await text("#position")).includes("EDITMODE"));
    await openNames();
    await poll("the kept comment", async () =>
        (await namesRows()).some((row) => row.includes("[pe-checksum] PE checksum, wrong")));
    await key("Escape");
    await poll("the closed Names list", () => evaluate('document.querySelector("#popup").hidden'));
    assert.deepEqual(await readFile(checksumFixture), wrongChecksum);
    console.log("PASS: Chromium let one Wasm module show, mark, visit and correct a field, and undid the change.");
    // A function key of a view asks for a value before the module gets it.
    const libraryExample = fileURLToPath(new URL("../examples/plugins/library-symbols/", import.meta.url));
    for (const name of ["library-symbols.hxe"]) {
        await writeFile(join(pluginDirectory, name), await readFile(join(libraryExample, name)));
    }
    const libraryFixture = join(directory, "symbols.a");
    const member = (name, data) => Buffer.concat(
        [Buffer.from(`${name.padEnd(48)}${String(data.length).padEnd(10)}\`\n`, "latin1"), data]);
    // Two symbols of the member `b.o`, whose header is at 0x62.
    await writeFile(libraryFixture, Buffer.concat([Buffer.from("!<arch>\n"),
        member("/", Buffer.from("\0\0\0\x02\0\0\0\x62\0\0\0\x62first_one\0second\0\0", "latin1")),
        member("b.o/", Buffer.from("code"))]));
    await selectFile("#file", libraryFixture);
    await mode("Hex");
    await loadPlugin("library-symbols.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("extension.library-symbols.inspect"), "completed");
    await poll("the form of the module", () => evaluate('Boolean(document.querySelector("#dialog-form label input"))'));
    await submitForm();
    const libraryView = async () => evaluate(`document.querySelector("#dialog-form .extension-view")?.textContent ?? ""`);
    await poll("all symbols", async () => (await text("#dialog-form")).includes("2 symbols"));
    await key("F5");
    await poll("the question of the key", async () =>
        (await text("#dialog-form")).includes("Show the names that contain a text"));
    await key("Escape");
    await poll("the view after Escape", async () => (await libraryView()).includes("first_one"));
    await key("F5");
    await poll("the field", () => evaluate('document.activeElement?.matches("#dialog-form label input")'));
    await evaluate('document.activeElement.value = "SEC"');
    await submitForm();
    await poll("the filtered symbols", async () => (await text("#dialog-form")).includes("1 of 2 symbols"));
    assert(!(await libraryView()).includes("first_one"));
    assert(await evaluate('document.activeElement.matches(".extension-view > button")'), "the rows lost the focus");
    await key("F5");
    await poll("the last value", () => evaluate('document.activeElement?.value === "SEC"'));
    await key("Escape");
    await evaluate(`document.querySelector("#dialog-form .extension-view > button").click()`);
    await waitPosition("0000000000000062");
    console.log("PASS: Chromium asked for a value over the view of a Wasm module.");
    await selectFile("#file", paddingFixture);
    await loadPlugin("int3-to-nop.hxe");
    await waitStatus("Extension registered");
    await mode("Hex");
    for (const offset of ["8", "3F"]) {
        await goto(offset);
        await key("*");
    }
    await waitStatus("Block marked");
    // Deny discards this proposal and the module's later ones.
    await reviewEdit();
    await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "Deny").click()`);
    await waitStatus("Changes discarded; edits denied this session");
    await key("Escape");
    await poll("the closed findings", () => evaluate('document.querySelector("#popup").hidden'));
    await key("F11");
    await runEntry("Int3 padding to NOP");
    await waitStatus("Proposed changes discarded: edits denied this session");
    assert(!(await text("#dialog-form")).includes("proposes changes"));
    assert(!(await text("#position")).includes("EDITMODE"));
    await key("Escape");
    assert.deepEqual(await readFile(paddingFixture), padding);
    // Forget removes the decision. Always applies and stores the decision,
    // and a document opened later restores it from localStorage.
    const clickDialogButton = (label) => evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === ${JSON.stringify(label)}).click()`);
    await key("F11");
    await clickDialogButton("Forget Int3 padding to NOP decision");
    await waitStatus("Int3 padding to NOP asks again before applying edits");
    await reviewEdit();
    await clickDialogButton("Always");
    await poll("the saved decision", async () => (await text("#status")).includes("edits always allowed"));
    const storedDecisions = JSON.parse(await evaluate('localStorage.getItem("hiewbie.extension-decisions")'));
    assert.deepEqual(storedDecisions.map(({ id, decision }) => ({ id, decision })),
        [{ id: "int3-to-nop", decision: "allow" }]);
    await discardEdits();
    await poll("discarded saved proposal", async () => !(await text("#position")).includes("EDITMODE"));
    await selectFile("#file", paddingFixture);
    await loadPlugin("int3-to-nop.hxe");
    await waitStatus("Extension registered");
    await mode("Hex");
    await goto("8");
    await key("*");
    await goto("3F");
    await key("*");
    await waitStatus("Block marked");
    await key("F11");
    await runEntry("Int3 padding to NOP");
    await poll("the restored decision", async () => (await text("#status"))
        .startsWith("Staged 12 changed bytes; Int3 padding to NOP edits always allowed"));
    assert(await evaluate('document.querySelector("#popup").hidden'));
    await discardEdits();
    await evaluate('localStorage.removeItem("hiewbie.extension-decisions")');
    assert.deepEqual(await readFile(paddingFixture), padding);
    console.log("PASS: Chromium reviewed, discarded, applied, exported, denied and saved decisions on Wasm edit proposals.");

    // The decoder of a module adds its architecture to Decode while it is loaded.
    const chip8Example = fileURLToPath(new URL("../examples/plugins/chip8-decoder/", import.meta.url));
    await writeFile(join(pluginDirectory, "chip8-decoder.hxe"),
        await readFile(join(chip8Example, "chip8-decoder.hxe")));
    const chip8Fixture = join(directory, "demo.ch8");
    const chip8Program = Buffer.from([0x00, 0xe0, 0xa2, 0x0c, 0x60, 0x0c, 0x61, 0x08, 0xd0, 0x15,
        0x12, 0x0a, 0xf0, 0x90, 0x90, 0x90, 0xf0]);
    await writeFile(chip8Fixture, chip8Program);
    await selectFile("#file", chip8Fixture);
    assert.equal(await runNamed("analysis.set-architecture", '{"mode":"chip8-decoder.chip8"}'), "failed");
    assert((await text('#dialog-form [role="alert"]')).includes("No loaded extension decodes chip8-decoder.chip8"));
    await key("Escape");
    await loadPlugin("chip8-decoder.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("analysis.set-raw-base", '{"address":"0x200"}'), "completed");
    assert.equal(await runNamed("analysis.set-architecture", '{"mode":"chip8-decoder.chip8"}'), "completed");
    await mode("Hex");
    await clickLabel("F8 Header");
    await poll("the extension architecture in the inspection", async () =>
        (await text("#dialog-title")) === "Executable inspection" && await evaluate(`
            document.querySelector('select[aria-label="Decode architecture"]').value === "chip8-decoder.chip8"
            && [...document.querySelectorAll('select[aria-label="CPU profile"] option')]
                .some((option) => option.value === "chip8-decoder.chip8.schip")`));
    await key("Escape");
    await mode("Decode");
    await poll("the CHIP-8 rows", async () => {
        const rows = await decodeRows();
        return rows.includes("LD I, #20C") && rows.includes("JP #20A");
    });
    await resizePage(2240, 900);
    await runMenuAction("View", "view.toggle-inspector");
    await poll("the CHIP-8 description in the Inspector", async () =>
        (await text("#inspector")).includes("Clears the display."));
    await runMenuAction("View", "view.instruction-descriptions");
    await poll("descriptions hidden with the Inspector still visible", () => evaluate(`
        !document.querySelector("#inspector").hidden &&
        !document.querySelector("#inspector").textContent.includes("Clears the display.") &&
        localStorage.getItem("hiewbie.instruction-descriptions") === "off"
    `));
    await runMenuAction("View", "view.instruction-descriptions");
    await poll("the restored CHIP-8 description", async () =>
        (await text("#inspector")).includes("Clears the display."));
    await runMenuAction("View", "view.toggle-inspector");
    await restorePage();
    assert.deepEqual(await readFile(chip8Fixture), chip8Program);
    console.log("PASS: Chromium listed and decoded CHIP-8 with the decoder of a Wasm module.");

    // The program of `z80_program` in scripts/pty_smoke.py. No header names its
    // processor, so the user gives the decoder and the address.
    await writeFile(join(pluginDirectory, "z80.hxe"), await readFile(fileURLToPath(
        new URL("../plugins/z80/z80.hxe", import.meta.url))));
    const z80Fixture = join(directory, "demo.com");
    const z80Program = Buffer.from("C305010000CD34123A030110FEDD7EFBDDCB05", "hex");
    await writeFile(z80Fixture, z80Program);
    await selectFile("#file", z80Fixture);
    assert.equal(await runNamed("analysis.set-architecture", '{"mode":"z80.z80"}'), "failed");
    assert((await text('#dialog-form [role="alert"]')).includes("No loaded extension decodes z80.z80"));
    await key("Escape");
    await loadPlugin("z80.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("analysis.set-raw-base", '{"address":"0x100"}'), "completed");
    assert.equal(await runNamed("analysis.set-architecture", '{"mode":"z80.z80"}'), "completed");
    await mode("Decode");
    // The call has no key, because the file has no byte at 1234h.
    await poll("the Z80 rows", async () => {
        const rows = await decodeRows();
        return /00000100: C30501 +JP 0105h +--↓1/.test(rows) && /00000105: CD3412 +1?CALL 1234h/.test(rows)
            && rows.includes("LD A,(IX-05h)") && rows.includes("#TRUNC");
    });
    assert.equal(await runNamed("navigate.follow-branch", '{"index":1}'), "completed");
    await waitPosition("0000000000000005");
    assert.equal(await runNamed("navigate.return-branch"), "completed");
    await waitPosition("0000000000000000");
    assert.equal(await runNamed("analysis.set-architecture", '{"mode":"z80.8080"}'), "completed");
    await poll("the 8080 rows", async () => {
        const rows = await decodeRows();
        return rows.includes("JMP 0105h") && rows.includes("LDA 0103h") && !rows.includes("LD A,");
    });
    assert.deepEqual(await readFile(z80Fixture), z80Program);
    console.log("PASS: Chromium decoded a raw program as Z80 and 8080 code and followed its jump.");

    // The image of `mcs51_program` in scripts/pty_smoke.py.
    await writeFile(join(pluginDirectory, "mcs51.hxe"), await readFile(fileURLToPath(
        new URL("../plugins/mcs51/mcs51.hxe", import.meta.url))));
    const mcs51Fixture = join(directory, "firmware.bin");
    const mcs51Program = Buffer.from("02200812003080FED290D2C8229012", "hex");
    await writeFile(mcs51Fixture, mcs51Program);
    await selectFile("#file", mcs51Fixture);
    assert.equal(await runNamed("analysis.set-architecture", '{"mode":"mcs51.8051"}'), "failed");
    assert((await text('#dialog-form [role="alert"]')).includes("No loaded extension decodes mcs51.8051"));
    await key("Escape");
    await loadPlugin("mcs51.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("analysis.set-raw-base", '{"address":"0x2000"}'), "completed");
    assert.equal(await runNamed("analysis.set-architecture", '{"mode":"mcs51.8051"}'), "completed");
    await mode("Decode");
    // The call has no key, because the file has no byte at 0030h.
    await poll("the 8051 rows", async () => {
        const rows = await decodeRows();
        return /00002000: 022008 +LJMP 2008h +--↓1/.test(rows) && /00002003: 120030 +LCALL 0030h/.test(rows)
            && rows.includes("SETB P1.0") && rows.includes("SETB 0C8h.0") && rows.includes("#TRUNC");
    });
    assert.equal(await runNamed("navigate.follow-branch", '{"index":1}'), "completed");
    await waitPosition("0000000000000008");
    assert.equal(await runNamed("navigate.return-branch"), "completed");
    await waitPosition("0000000000000000");
    assert.equal(await runNamed("analysis.set-cpu-profile", '{"profile":"mcs51.8051.8052"}'), "completed");
    await poll("the 8052 rows", async () => (await decodeRows()).includes("SETB CPRL2"));
    assert.deepEqual(await readFile(mcs51Fixture), mcs51Program);
    console.log("PASS: Chromium decoded a raw image as 8051 and 8052 code and followed its jump.");

    // The program of `acceptance` in tests/fixtures/avr_images.rs: the module
    // decodes it and assembles the instruction that the user types.
    await writeFile(join(pluginDirectory, "avr.hxe"), await readFile(fileURLToPath(
        new URL("../plugins/avr/avr.hxe", import.meta.url))));
    const avrFixture = join(directory, "example.bin");
    const avrProgram = Buffer.from("01C000000AE20895", "hex");
    await writeFile(avrFixture, avrProgram);
    await selectFile("#file", avrFixture);
    await loadPlugin("avr.hxe");
    await waitStatus("Extension registered");
    assert.equal(await runNamed("analysis.set-architecture", '{"mode":"avr.avr"}'), "completed");
    await mode("Decode");
    await poll("the AVR rows", async () => {
        const rows = await decodeRows();
        return /rjmp \S*4 ; word 0x2/.test(rows) && rows.includes("ldi r16,0x2a");
    });
    await key("1");
    await waitPosition("0000000000000004");
    await key("0");
    await waitPosition("0000000000000000");
    await goto("4");
    await key("F3");
    await poll("the AVR edit transaction", async () => (await text("#position")).includes("EDITMODE"));
    const avrField = () => evaluate('document.querySelector("#dialog-form input")?.value');
    await clickLabel("F2 Asm");
    await poll("the AVR instruction in the field", async () => (await avrField()) === "ldi r16,0x2a");
    await submit("ldi r16,2b");
    await poll("the field of the next AVR instruction", async () => (await avrField()) === "ret");
    await key("Escape");
    await poll("the closed assembler", () => evaluate('document.querySelector("#popup").hidden'));
    await poll("the assembled AVR instruction", async () => {
        const rows = await decodeRows();
        return rows.includes("0BE2") && rows.includes("ldi r16,0x2b");
    });
    // A longer instruction asks before it takes the bytes of the next one.
    await key("ArrowUp");
    await waitPosition("0000000000000004");
    await clickLabel("F2 Asm");
    await poll("the changed AVR instruction", async () => (await avrField()) === "ldi r16,0x2b");
    await submit("jmp 0");
    await poll("the question about the next AVR instruction", async () =>
        (await text("#dialog-form")).includes("Overwrite the next 2 bytes?"));
    await key("n");
    await poll("the kept AVR instruction", async () => (await avrField()) === "jmp 0");
    await key("Escape");
    await poll("the closed question", () => evaluate('document.querySelector("#popup").hidden'));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("example.bin.patched", avrProgram.length),
        Buffer.from("01C000000BE20895", "hex"));
    await discardEdits();
    await poll("the discarded AVR edit", async () => !(await text("#position")).includes("EDITMODE"));
    assert.deepEqual(await readFile(avrFixture), avrProgram);
    console.log("PASS: Chromium decoded AVR code, followed its jump and assembled an instruction with the module.");

    // The machine value and flags of an ELF file select the decoder of a
    // module and its CPU profile.
    await writeFile(join(pluginDirectory, "toy-machine.hxe"), await readFile(fileURLToPath(
        new URL("../tests/fixtures/plugins/toy-machine/toy-machine.hxe", import.meta.url))));
    const toyFixture = join(directory, "toy.elf");
    const toyProgram = Buffer.from([0x01, 0x01, 0x12, 0x34, 0x03, 0x05, 0x01, 0x02, 0x00, 0x05,
        0x02, 0xfa, 0x00, 0x00, 0x20, 0x03]);
    const toyFile = Buffer.alloc(0x100 + toyProgram.length);
    Buffer.from([0x7f, 0x45, 0x4c, 0x46, 1, 2, 1]).copy(toyFile);
    [2, 60000].forEach((value, index) => toyFile.writeUInt16BE(value, 16 + 2 * index));
    [1, 0x400100, 52, 0, 2].forEach((value, index) => toyFile.writeUInt32BE(value, 20 + 4 * index));
    [52, 32, 1, 40, 0, 0].forEach((value, index) => toyFile.writeUInt16BE(value, 40 + 2 * index));
    [1, 0, 0x400000, 0x400000, toyFile.length, toyFile.length, 5, 0x1000]
        .forEach((value, index) => toyFile.writeUInt32BE(value, 52 + 4 * index));
    toyProgram.copy(toyFile, 0x100);
    await writeFile(toyFixture, toyFile);
    await selectFile("#file", toyFixture);
    await loadPlugin("toy-machine.hxe");
    await waitStatus("Extension registered");
    await mode("Hex");
    await openGoto();
    await submit("100");
    await waitPosition("0000000000000100");
    await mode("Decode");
    await poll("the rows of the selected decoder", async () => {
        const rows = await text("#viewport");
        return ["LDI R1, #1234", "JSR 00400110", "LDI R2, #0005 ; delay slot", "MUL R3"]
            .every((row) => rows.includes(row));
    });
    await mode("Hex");
    await clickLabel("F8 Header");
    await poll("the decoder in the inspection", async () =>
        (await text("#dialog-form")).includes("decoder toy-machine.toy, Toy extended"));
    await key("Escape");
    assert.deepEqual(await readFile(toyFixture), toyFile);
    console.log("PASS: Chromium decoded an ELF file with the decoder that a Wasm module has for its machine.");

    // The address map of a module resolves dotted Goto and switches banks.
    const bankedExample = fileURLToPath(new URL("../examples/plugins/banked-map/", import.meta.url));
    await writeFile(join(pluginDirectory, "banked-map.hxe"),
        await readFile(join(bankedExample, "banked-map.hxe")));
    const bankedFixture = join(directory, "demo.bnk");
    const bankedCartridge = Buffer.alloc(0x3010, 0xea);
    bankedCartridge.fill(0, 0, 0x10);
    bankedCartridge.write("BNK1\x02", 0, "latin1");
    Buffer.from([0xa9, 0x01, 0x20, 0x00, 0x80, 0x4c, 0x05, 0xf0, 0x40]).copy(bankedCartridge, 0x10);
    Buffer.from([0x08, 0xf0, 0x00, 0xf0, 0x08, 0xf0]).copy(bankedCartridge, 0x100a);
    Buffer.from([0xa2, 0x00, 0x60]).copy(bankedCartridge, 0x1010);
    Buffer.from([0xa0, 0x01, 0xea, 0x60]).copy(bankedCartridge, 0x2010);
    await writeFile(bankedFixture, bankedCartridge);
    await selectFile("#file", bankedFixture);
    await loadPlugin("banked-map.hxe");
    await waitStatus("Extension registered");
    await mode("Hex");
    await openGoto();
    await submit(".8000");
    await waitPosition("0000000000001010");
    assert.equal(await runNamed("analysis.select-bank", '{"slot":0,"bank":1}'), "completed");
    await waitPosition("0000000000002010");
    assert.equal(await runNamed("analysis.select-bank", '{"slot":0,"bank":2}'), "failed");
    assert((await text('#dialog-form [role="alert"]')).includes("has banks 0 to 1"));
    await key("Escape");
    assert.equal(await text("#dialog-title"), "Help");
    await key("Escape");
    assert(await evaluate('document.querySelector("#popup").hidden'));
    assert.deepEqual(await readFile(bankedFixture), bankedCartridge);
    console.log("PASS: Chromium went to a dotted address and switched a bank through the address map of a Wasm module.");

    // The format view of a module opens on F8 with the windows of HIEW, goes to
    // a child page and back, and proposes field edits that wait for review.
    const screenText = (selector = "") => evaluate(`[...document.querySelectorAll(
        "#popup:not([hidden]) .extension-screen ${selector}")].map((row) => row.textContent).join("\\n")`);
    const screenShows = (label, wanted, selector) => poll(label, async () =>
        (await screenText(selector)).includes(wanted)).catch(async (error) => {
        throw new Error(`${error.message}: ${wanted} is not in\n${await screenText()}\n${await text("#status")}`);
    });
    const selectedRow = (label, wanted) => screenShows(label, wanted, ".screen-window:not([inert]) .screen-line.screen-selected");
    const closedScreen = () => poll("the closed format view", () => evaluate('document.querySelector("#popup").hidden'));
    const answerScreen = async (value) => {
        await evaluate(`document.querySelector(".screen-overlay input").value = ${JSON.stringify(value)}`);
        await clickFormButton("OK");
    };
    // The keyboard goes to the row of the module, so select it with real keys.
    const moveTo = async (row) => {
        await cdpKey("Home", "Home");
        for (let step = 0; step < 32; step++) {
            await evaluate("new Promise((resolve) => setTimeout(resolve, 20))");
            if ((await screenText(".screen-line.screen-selected")).includes(row)) return;
            await cdpKey("ArrowDown", "ArrowDown");
        }
        throw new Error(`No row ${row} in\n${await screenText()}`);
    };
    const fieldsExample = fileURLToPath(new URL("../examples/plugins/header-fields/", import.meta.url));
    await writeFile(join(pluginDirectory, "header-fields.hxe"),
        await readFile(join(fieldsExample, "header-fields.hxe")));
    const fieldsFixture = join(directory, "demo.hdf");
    const fieldsHeader = Buffer.alloc(30);
    fieldsHeader.write("HDF1\x01\x05\x80\x00DEMO", 0, "latin1");
    fieldsHeader[24] = 3;
    fieldsHeader[28] = 32;
    const fieldsSum = Buffer.alloc(2);
    fieldsSum.writeUInt16LE(fieldsHeader.reduce((sum, byte) => (sum + byte) & 0xffff, 0));
    const fieldsFile = Buffer.concat([fieldsHeader, fieldsSum, Buffer.from(Array.from({ length: 32 }, (_, at) => at))]);
    await writeFile(fieldsFixture, fieldsFile);
    await selectFile("#file", fieldsFixture);
    await loadPlugin("header-fields.hxe");
    await waitStatus("Extension registered");
    await mode("Hex");
    await clickLabel("F8 Header");
    await screenShows("the format view", "00000006: Load address    8000");
    assert.equal(await text("#dialog-title"), "Extensions · HDF1 header");
    // The windows have the forms and roles of HIEW, and the bar the keys of the module.
    assert.deepEqual(await evaluate(`(() => {
        const [shown, ...others] = document.querySelectorAll(".screen-window");
        const lines = shown.querySelector(".screen-lines");
        return { others: others.length, fields: shown.classList.contains("screen-fields"),
            focused: document.activeElement === lines, role: lines.getAttribute("role"),
            selected: document.getElementById(lines.getAttribute("aria-activedescendant"))?.textContent.slice(0, 9),
            keys: ["F3 Edit", "F8 Header"].map((label) => Boolean(document.querySelector(\`#keys [aria-label="\${label}"]\`))),
            status: document.querySelector(".screen-status").textContent };
    })()`), { others: 0, fields: true, focused: true, role: "listbox", selected: "00000000:", keys: [true, true],
        status: "HDF1 header, version 1" });
    await moveTo("Flag bits");
    await cdpKey("Enter", "Enter");
    await screenShows("the child page", "Payload checksum");
    await cdpKey("Escape", "Escape");
    await selectedRow("the header page again, on the row that opened the child page", "Flag bits");
    // A click selects a row, and F1 shows the Help of the module over the screen.
    await evaluate(`[...document.querySelectorAll(".screen-line")]
        .find((row) => row.textContent.includes("Version")).click()`);
    await selectedRow("the row under the pointer", "Version");
    await cdpKey("F1", "F1");
    await poll("the Help of the module", async () => (await text("#dialog-title")) === "Help · HDF1 header 2.0.0"
        && (await text("#dialog-form")).includes("F3 Edit"));
    await cdpKey("Escape", "Escape");
    await selectedRow("the screen under Help", "Version");
    // A refused value and a canceled prompt change nothing.
    await cdpKey("F3", "F3");
    await screenShows("the value prompt", "Value", ".screen-overlay");
    await answerScreen("0");
    await screenShows("the refusal", "Version 0 is not valid", ".screen-alert");
    await cdpKey("Escape", "Escape");
    await poll("the screen without a message", () => evaluate('!document.querySelector(".screen-overlay")'));
    await cdpKey("F3", "F3");
    await screenShows("the value prompt again", "Value", ".screen-overlay");
    await answerScreen("2");
    await screenShows("the reviewed bytes", "00000004: 01 -> 02   0000001E: D1 -> D2", ".screen-overlay");
    assert((await screenText(".screen-overlay")).includes("Version changes, and the checksum follows it"));
    assert.deepEqual(await readFile(fieldsFixture), fieldsFile);
    await clickFormButton("Apply");
    await screenShows("the staged field", "Version         2");
    await screenShows("the staged checksum", "02D2 correct");
    assert((await text(".screen-status")).includes("F9 saves"), await text(".screen-status"));
    await cdpKey("Escape", "Escape");
    await closedScreen();
    await discardEdits();
    assert.deepEqual(await readFile(fieldsFixture), fieldsFile);
    // F8 on the screen asks for the page of the editor itself.
    await clickLabel("F8 Header");
    await screenShows("the format view of the original bytes", "Version         1");
    await cdpKey("F8", "F8");
    await poll("the executable inspection", async () => (await text("#dialog-title")) === "Executable inspection");
    await cdpKey("Escape", "Escape");
    await closedScreen();
    console.log("PASS: Chromium drew the F8 screens of a Wasm module and staged a reviewed field edit.");

    // The cartridge support is a module like any other: without it the file has
    // no header and no CPU addresses, and with it F8, Code and the tiles work.
    const cartridgeModule = fileURLToPath(new URL("../plugins/nes-cartridge/nes-cartridge.hxe", import.meta.url));
    await writeFile(join(pluginDirectory, "nes-cartridge.hxe"), await readFile(cartridgeModule));
    // The cartridge of tests/fixtures/nes_images.rs, whose layout the profile names.
    // The page draws the map of the profile in colors when it names a palette.
    const assetProfile = JSON.parse(await readFile(new URL("../tests/fixtures/nes-assets.json", import.meta.url), "utf8"));
    assetProfile.preview_rgb = Array.from({ length: 64 }, (_, at) => [at * 4, 255 - at * 4, at]);
    assetProfile.backgrounds = [{ nametable: "nametable", palette: "palette", chr_bank: 0, pattern_table: 0 }];
    const cartridgeProfile = join(directory, "homebrew.json");
    await writeFile(cartridgeProfile, JSON.stringify(assetProfile));
    const cartridge = Buffer.alloc(0x10 + 0x8000 + 0x2000);
    cartridge.write("NES\x1a\x02\x01\x01\x08\x00\x00\x07", 0, "latin1");
    cartridge.fill(0xea, 0x10, 0x8010);
    const place = (offset, bytes) => Buffer.from(bytes).copy(cartridge, 0x4010 + offset);
    place(0x100, [0x78, 0xd8, 0x4c, 0x00, 0xc1, 0xa7, 0x12]);
    place(0x200, [0x40]);
    place(0x300, [0x40]);
    place(0x400, Buffer.from("HB263NES"));
    place(0x500, Buffer.from("HELLO\0"));
    place(0x600, [3, 0x41, 2, 0x42, 1, 0x43]);
    place(0x800, Buffer.alloc(960, 1));
    place(0x800 + 960, Buffer.alloc(64, 0xe4));
    place(0xc00, Array.from({ length: 32 }, (_, at) => [0x0f, 0x01, 0x11, 0x21][at % 4]));
    place(0xc20, [0x00, 0xc5, 0x00, 0xc8, 0x00, 0xcc]);
    place(0x3ffa, [0x00, 0xc2, 0x00, 0xc1, 0x00, 0xc3]);
    cartridge.fill(0xf0, 0x8010, 0x8018);
    cartridge.fill(0x0f, 0x8018, 0x8020);
    const cartridgeFixture = join(directory, "homebrew.nes");
    await writeFile(cartridgeFixture, cartridge);
    await selectFile("#file", cartridgeFixture);
    await mode("Hex");
    // Close F8 before the worker can return even the first inspection frame.
    const earlyTitle = await evaluate(`(() => {
        document.querySelector('#keys [aria-label="F8 Header"]').click();
        const title = document.querySelector("#dialog-title").textContent;
        ${keyEvents("Escape")};
        ${keyEvents("End", true)};
        return title;
    })()`);
    assert.equal(earlyTitle, "Executable inspection");
    await waitPosition((cartridge.length - 1).toString(16).toUpperCase().padStart(16, "0"));
    assert(await evaluate('document.querySelector("#popup").hidden'), "early F8 close stayed closed");
    await clickLabel("F8 Header");
    await poll("the inspection of a file of no known format", async () =>
        (await text("#dialog-title")) === "Executable inspection" &&
        (await text(".analysis-summary")).includes("Raw bytes"));
    assert(!/cartridge|iNES|2A03/i.test(await text("#dialog-form")), await text("#dialog-form"));
    await cdpKey("Escape", "Escape");
    await poll("the closed inspection", () => evaluate('document.querySelector("#popup").hidden'));
    await openGoto();
    await submit(".8000");
    // Without the plugin the file has no addresses, so this is an offset.
    await waitPosition("0000000000008000");

    await loadPlugin("nes-cartridge.hxe");
    await waitStatus("Extension registered");
    await clickLabel("F8 Header");
    await screenShows("the cartridge header", "Reset ");
    // F5 goes to RESET in the current mode, and Enter there shows the code.
    await cdpKey("F5", "F5");
    await closedScreen();
    await waitPosition("0000000000004110");
    await cdpKey("Enter", "Enter");
    await poll("the code at RESET", async () => {
        const rows = await decodeRows();
        return /0000C100: 78 +1SEI/.test(rows) && /0000C102: 4C00C1 +JMP \$C100 +--↑1/.test(rows)
            && /0000C105: A7 +#UD ; undocumented/.test(rows);
    });
    await runNamed("analysis.set-cpu-profile", '{"profile":"nes-cartridge.2a03.undocumented"}');
    await poll("the undocumented opcode", async () => {
        const rows = await decodeRows();
        return /0000C105: A712 +LAX \$12 ; LDA\+TAX/.test(rows) && /0000C102: 4C00C1 +JMP \$C100 +--↑1/.test(rows);
    });
    await runNamed("analysis.set-cpu-profile", '{"profile":null}');
    await openGoto();
    await submit(".8045");
    await waitPosition("0000000000000055");
    await poll("the CPU address in Code", async () => (await text("#viewport")).includes("00008045: EA"));

    // F7 opens the pattern table, and a digit reviews one pixel of a tile.
    await clickLabel("F8 Header");
    await screenShows("the header again", "Reset ");
    await cdpKey("F7", "F7");
    await screenShows("the pattern table", "Tile", ".screen-window:not([inert])");
    await cdpKey("3", "Digit3");
    await screenShows("the reviewed pixel", "00008018: 0F -> 8F", ".screen-overlay");
    await clickFormButton("Apply");
    await closedScreen();
    await waitPosition("0000000000008018");
    assert((await text("#position")).includes("*"), await text("#position"));
    assert.deepEqual(await readFile(cartridgeFixture), cartridge);
    await discardEdits();

    // F9 lists the assets of a profile, and F9 there stores one in a new file.
    await clickLabel("F8 Header");
    await screenShows("the header", "Reset ");
    await cdpKey("F9", "F9");
    await screenShows("the assets", "profile", ".screen-window:not([inert])");
    await cdpKey("F10", "F10");
    await poll("the profile prompt", () => evaluate('Boolean(document.querySelector(\'.screen-overlay input[type="file"]\'))'));
    await setFileInput('.screen-overlay input[type="file"]', [cartridgeProfile]);
    await clickFormButton("Load");
    await screenShows("the assets of the profile", "message");
    // The color preview of a map has the colors of two pixels in each cell.
    await moveTo("nametable");
    await cdpKey("Enter", "Enter");
    await screenShows("the map", "nametable", ".screen-window:not([inert])");
    await cdpKey(" ", "Space");
    const twoPixels = `[...document.querySelectorAll(".screen-line > span")]
        .some((cell) => cell.style.background.startsWith("linear-gradient(rgb"))`;
    await poll("the color preview of the map", () => evaluate(twoPixels));
    await cdpKey("Escape", "Escape");
    await screenShows("the assets again", "message");
    await moveTo("message");
    await cdpKey("F9", "F9");
    await poll("the store prompt", () => evaluate('Boolean(document.querySelector(".screen-overlay input"))'));
    const storedName = await evaluate('document.querySelector(".screen-overlay input").value');
    assert.equal(storedName, "NES_00004510.bin");
    await clickFormButton("Save 6 bytes");
    await poll("the stored asset", () => evaluate('Boolean(document.querySelector("a.extension-output"))'));
    await evaluate('document.querySelector("a.extension-output").click()');
    const expectedAsset = "HELLO\0";
    const storedAsset = await downloadBytes(storedName, expectedAsset.length);
    assert.equal(storedAsset.toString("latin1"), expectedAsset);
    await poll("the list after the download", () => evaluate('!document.querySelector(".screen-overlay")'));
    for (let step = 0; step < 8 && !await evaluate('document.querySelector("#popup").hidden'); step++) {
        await cdpKey("Escape", "Escape");
        await delay(100);
    }
    await closedScreen();
    // The index lists the same records as rows. The form of the module does not
    // insist on a profile.
    await key("F11");
    await runEntry("NES cartridge");
    await poll("the form of the index", () => evaluate('document.querySelectorAll("#dialog-form input").length === 2'));
    await clickFormButton("Run");
    await poll("the cartridge index", async () => (await text("#dialog-title")) === "Extensions · NES cartridge"
        && (await evaluate('document.querySelector("#dialog-form .extension-view")?.textContent ?? ""')).includes("PRG"));
    await dismissPanels();
    assert.deepEqual(await readFile(cartridgeFixture), cartridge);
    console.log("PASS: Chromium opened a cartridge with the NES module alone: F8, the vectors, Code, a reviewed pixel, a profile and a stored asset.");

    // The pixels view of a module draws its grid beside the editor, and a
    // digit proposes the bytes of one pixel, which wait for review.
    const tilesExample = fileURLToPath(new URL("../examples/plugins/tile-pixels/", import.meta.url));
    await writeFile(join(pluginDirectory, "tile-pixels.hxe"),
        await readFile(join(tilesExample, "tile-pixels.hxe")));
    const tilesFixture = join(directory, "demo.pxt");
    const tilesFile = Buffer.from(
        "50585431030400003c42a581a599423c0066ffff7e3c1800183c7eff1818180033333333333333330f0f0f0f0f0f0f0f"
        + "3c42b1a18183463c003c7e7e7e7c3800ff1010ffff0101ffefefef00fefefe0055aa55aa55aa55aa55aa55aa55aa55aa",
        "hex");
    await writeFile(tilesFixture, tilesFile);
    await selectFile("#file", tilesFixture);
    await loadPlugin("tile-pixels.hxe");
    await waitStatus("Extension registered");
    await mode("Hex");
    assert.equal(await runNamed("extension.tile-pixels.tiles"), "completed");
    const pixelState = () => evaluate(`(() => {
        const canvas = document.querySelector("#extension-resident-view > canvas");
        if (document.querySelector("#extension-resident").hidden || !canvas) return null;
        const scale = Number(canvas.dataset.scale);
        // The color in the middle of cell 2,0.
        const [r, g, b] = canvas.getContext("2d").getImageData(Math.floor(2.5 * scale), Math.floor(scale / 2), 1, 1).data;
        return {
            title: document.querySelector("#extension-resident-title").textContent,
            cell: document.querySelector("#extension-resident-view > .resident-pixel-cell").textContent,
            size: [canvas.width / scale, canvas.height / scale],
            focused: document.activeElement === canvas,
            color: [r, g, b].map((value) => value.toString(16).padStart(2, "0")).join(""),
        };
    })()`);
    const tiles = await poll("the pixels view", async () => {
        const state = await pixelState();
        return state?.title === "PXT1 tiles" && state.focused && state.cell.startsWith("Cell 0,0") && state;
    });
    assert.deepEqual(tiles.size, [32, 18]);
    assert.equal(tiles.color, "9bbc0f");
    for (const name of ["ArrowRight", "ArrowRight"]) await key(name);
    await poll("the selected pixel", async () => (await pixelState())?.cell === "Cell 2,0 = 3  FO 00000008");
    await key("0");
    await poll("the pixel proposal", async () => (await text("#dialog-form")).includes("PXT1 tiles proposes changes"));
    assert((await text("#dialog-form")).includes("1-bit tile 0, pixel 2,0: 1 to 0"));
    const proposed = await pixelState();
    assert.equal(proposed.cell, "Cell 2,0 = 0  FO 00000008");
    assert.equal(proposed.color, "0f380f");
    assert.deepEqual(await readFile(tilesFixture), tilesFile);
    await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "Apply").click()`);
    await poll("the staged pixel", async () => (await text("#status")).includes("F9 saves")
        && (await pixelState())?.cell === "Cell 2,0 = 0  FO 00000008");
    await click("#extension-resident-close");
    await poll("the closed pixels view", () => evaluate('document.querySelector("#extension-resident").hidden'));
    await discardEdits();
    assert.deepEqual(await readFile(tilesFixture), tilesFile);
    console.log("PASS: Chromium drew the pixels view of a Wasm module and staged a reviewed pixel edit.");

    // The browser ran every checked-in module, byte for byte the same file that
    // `build/extension-check.sh` runs in the native editor.
    const examples = fileURLToPath(new URL("../examples/plugins/", import.meta.url));
    const directories = (await readdir(examples, { withFileTypes: true })).filter((entry) => entry.isDirectory());
    for (const { name } of directories) {
        const hash = createHash("sha256").update(await readFile(join(examples, name, `${name}.hxe`))).digest("hex");
        assert.equal(modulesRun.get(name), hash, `the browser did not run ${name}`);
        console.log(`Extension ${name} ${hash}`);
    }
    console.log(`HIEWBIE_EXTENSIONS=${directories.length}`);

    const assemblyFixture = join(directory, "asm-review.bin");
    const assemblyOriginal = Buffer.from([0xeb, 0x03, 0xcc, 0xc3, 0x90, 0xc3]);
    await writeFile(assemblyFixture, assemblyOriginal);
    await selectFile("#file", assemblyFixture);
    await poll("the instruction patch fixture", async () => (await text("#filename")) === "asm-review.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-32"}');
    await mode("Decode");
    assert.equal(await evaluate('[...document.querySelectorAll("#keys button")][2].getAttribute("aria-label")'), "F3 Edit");
    const modeState = await evaluate(`({
        hidden: document.querySelector("#popup").hidden,
        title: document.querySelector("#dialog-title").textContent,
        status: document.querySelector("#status").textContent,
        position: document.querySelector("#position").textContent,
    })`);
    assert(modeState.hidden, JSON.stringify(modeState));
    await key("F3");
    await poll("the patch edit transaction", async () => (await text("#position")).includes("EDITMODE"))
        .catch(async (error) => {
            throw new Error(`${error.message}: ${JSON.stringify(await evaluate(`({
                active: document.activeElement.id || document.activeElement.tagName,
                popup: !document.querySelector("#popup").hidden,
                status: document.querySelector("#status").textContent,
                position: document.querySelector("#position").textContent,
                keys: [...document.querySelectorAll("#keys button")].map((button) => button.ariaLabel),
            })`))}`);
        });
    const assemblyDialogBaseline = [await text("#position"), await text("#viewport .row")];
    await clickLabel("F2 Asm");
    await poll("the untouched asynchronous instruction seed", () => evaluate(
        'document.querySelector("#dialog-form input")?.value === "jmps         000000005"'));
    await modalBackdropClick();
    await poll("the untouched seeded Assembler closes directly", () => evaluate('document.querySelector("#popup").hidden'));
    assert(!await confirmationVisible());
    assert.deepEqual([await text("#position"), await text("#viewport .row")], assemblyDialogBaseline);

    await clickLabel("F2 Asm");
    await poll("the instruction seed before a deliberate source edit", () => evaluate(
        'document.querySelector("#dialog-form input")?.value === "jmps         000000005"'));
    for (const [invalid, error] of [
        ["nop\r\x1b[21~", "Paste contains control characters"],
        ["n".repeat(257), "Paste exceeds the field limit"],
        ["ñop", "Paste is outside the active field syntax"],
    ]) {
        assert.deepEqual(await pasteActiveDialogText(invalid), ["jmps         000000005", 0, 22, true, true, error]);
    }
    assert.deepEqual(await pasteActiveDialogText("nop"), ["nop", 3, 3, true, true, ""]);
    assert.deepEqual([await text("#position"), await text("#viewport .row")], assemblyDialogBaseline);
    await modalBackdropClick();
    await poll("confirmation for a pasted assembly draft", confirmationVisible);
    await evaluate('[...document.querySelectorAll(".dialog-dismiss-confirmation button")].find((button) => button.textContent === "Keep editing").click()');
    await poll("the retained assembly source", async () => !(await confirmationVisible()));
    assert.equal(await evaluate('document.querySelector("#dialog-form input").value'), "nop");
    await previewInstruction("nop");
    await poll("the untouched hydrated instruction review", async () =>
        (await text(".assembly-comparison")) === "Before\nEB 03\nAfter\n90 03" &&
        await evaluate('document.querySelector("#dialog-form select")?.options.length > 2'));
    await modalBackdropClick();
    await poll("the untouched hydrated instruction review closes directly", () => evaluate('document.querySelector("#popup").hidden'));
    assert(!await confirmationVisible());
    assert.deepEqual([await text("#position"), await text("#viewport .row")], assemblyDialogBaseline);

    const assemblySpanField = '#dialog-form input:not([type="checkbox"])';
    const setAssemblySpan = (length) => evaluate(`(() => {
        const span = document.querySelector(${JSON.stringify(assemblySpanField)});
        span.value = ${JSON.stringify(String(length))};
        span.dispatchEvent(new Event("input"));
        span.dispatchEvent(new Event("change"));
    })()`);
    const preparePaddedPatch = async ({ testPaste = false } = {}) => {
        await clickLabel("F2 Asm");
        await previewInstruction("nop");
        await poll("the alternate encoding list", () => evaluate('document.querySelector("#dialog-form select")?.options.length > 2'));
        await evaluate(`(() => {
            const select = document.querySelector("#dialog-form select");
            select.value = [...select.options].find((item) => item.text === "0F 1F 00").value;
            select.dispatchEvent(new Event("change"));
        })()`);
        const applyDisabled = () => evaluate(`[...document.querySelectorAll("#dialog-form button")]
            .find((button) => button.textContent === "Apply").disabled`);
        await poll("the longer encoding with the overwritten byte", async () =>
            (await text(".assembly-comparison")) === "Before\nEB 03 CC\nAfter\n0F 1F 00" && !(await applyDisabled()));
        await setAssemblySpan(2);
        await poll("rejection of a span that is too small", async () =>
            (await text('#dialog-form [role="alert"]')).includes("Encoding needs 3 bytes"));
        assert(await applyDisabled());
        if (testPaste) {
            await evaluate(`document.querySelector(${JSON.stringify(assemblySpanField)}).value = ""`);
            assert.equal(await evaluate(`(() => {
                const span = document.querySelector(${JSON.stringify(assemblySpanField)});
                span.focus();
                const data = new DataTransfer();
                data.setData("text/plain", "4\\n");
                const event = new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true });
                span.dispatchEvent(event);
                return event.defaultPrevented;
            })()`), true, "Assembly span must handle clipboard data explicitly");
            for (const [invalid, error] of [
                ["4\n", "Paste contains control characters"],
                ["123456", "Paste exceeds the field limit"],
                ["é", "Paste is outside the active field syntax"],
                ["1e1", "Paste is outside the active field syntax"],
                ["0", "Paste is outside the active field syntax"],
                ["65537", "Paste is outside the active field syntax"],
            ]) {
                assert.deepEqual(await pasteActiveDialogText(invalid), ["", 0, 0, true, true, error]);
            }
            assert.deepEqual(await pasteActiveDialogText("4"), ["4", 1, 1, true, true, ""]);
            assert(await evaluate(`document.querySelector(".assembly-comparison").hidden &&
                [...document.querySelectorAll("#dialog-form button")].find((button) => button.textContent === "Apply").disabled`));
            assert.deepEqual([await text("#position"), await text("#viewport .row")], assemblyDialogBaseline);
            await clickFormButton("Review");
        } else {
            await setAssemblySpan(4);
        }
        const widenedPreview = "Before\nEB 03 CC C3\nAfter\n0F 1F 00 C3";
        await poll("the explicitly widened preview", async () => (await text(".assembly-comparison")) === widenedPreview);
        if (testPaste) {
            await selectDialogText(0, 0, 1);
            assert.deepEqual(await pasteActiveDialogText("65537"),
                ["4", 0, 1, true, true, "Paste is outside the active field syntax"]);
            assert.equal(await text(".assembly-comparison"), widenedPreview);
        }
        await click('#dialog-form input[type="checkbox"]');
        await poll("the widened and padded preview", async () =>
            (await text(".assembly-comparison")) === "Before\nEB 03 CC C3\nAfter\n0F 1F 00 90");
        assert(!(await text("#position")).includes("EDITMODE *"));
    };
    await preparePaddedPatch({ testPaste: true });
    const assemblyReviewDraft = () => evaluate(`({
        encoding: document.querySelector("#dialog-form select").value,
        span: document.querySelector(${JSON.stringify(assemblySpanField)}).value,
        pad: document.querySelector('#dialog-form input[type="checkbox"]').checked,
    })`);
    const changedAssemblyReview = await assemblyReviewDraft();
    await modalBackdropClick();
    await poll("confirmation for explicit encoding, span, and padding changes", confirmationVisible);
    await evaluate('[...document.querySelectorAll(".dialog-dismiss-confirmation button")].find((button) => button.textContent === "Keep editing").click()');
    await poll("the retained instruction review", async () => !(await confirmationVisible()));
    assert.deepEqual(await assemblyReviewDraft(), changedAssemblyReview);
    assert.deepEqual([await text("#position"), await text("#viewport .row")], assemblyDialogBaseline);
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(await evaluate('document.querySelector("#popup").hidden'));
    assert(!(await text("#position")).includes("EDITMODE *"));
    console.log("PASS: Chromium validated instruction and assembly span paste and preserved the review drafts without staging bytes.");
    await preparePaddedPatch();
    await clickFormButton("Apply");
    await waitPosition("0000000000000004");
    await key("z", true);
    await poll("one undo clears the reviewed patch", async () => !(await text("#position")).includes("EDITMODE *"));
    await key("y", true);
    await poll("redo restores the reviewed patch", async () => (await text("#position")).includes("EDITMODE *"));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("asm-review.bin.patched", assemblyOriginal.length),
        Buffer.from([0x0f, 0x1f, 0x00, 0x90, 0x90, 0xc3]));
    assert.deepEqual(await readFile(assemblyFixture), assemblyOriginal);
    await discardEdits();
    await poll("discarded reviewed patch", async () => !(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium reviewed alternate encodings, protected widening and padding, exact undo/redo, and the patched download.");

    // Digits and Enter in the field edit the code as in the terminal.
    const enterFixture = join(directory, "asm-enter.bin");
    await writeFile(enterFixture, assemblyOriginal);
    await selectFile("#file", enterFixture);
    await poll("the direct edit fixture", async () => (await text("#filename")) === "asm-enter.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-32"}');
    await mode("Decode");
    await key("F3");
    await poll("the digit edit transaction", async () => (await text("#position")).includes("EDITMODE"));
    const codeRows = () => evaluate('[...document.querySelectorAll("#viewport .row")].map((row) => row.textContent)');
    await key("9");
    await poll("the changed high digit", async () => (await codeRows())[0].includes(" 00000000: 9B "));
    assert.equal(await text("#viewport .caret"), "B");
    await key("0");
    await waitPosition("0000000000000001");
    await poll("the changed byte above the cursor", async () => (await codeRows())[0].includes(" 00000000: 90 "));
    await key("ArrowUp");
    await waitPosition("0000000000000000");
    await key("Enter");
    const fieldValue = () => evaluate('document.querySelector("#dialog-form input")?.value');
    await poll("the instruction of the changed byte", async () => (await fieldValue()) === "nop");
    await submit("int3");
    await waitPosition("0000000000000001");
    await poll("the field of the next instruction", async () => (await fieldValue())?.startsWith("add "));
    await submit("nope");
    await poll("the refused instruction", async () =>
        (await text('#dialog-form [role="alert"]')).includes("nope"));
    assert.equal(await fieldValue(), "nope");
    for (const answer of ["n", "Escape"]) {
        await submit("mov eax,1");
        await poll("the question about the next bytes", async () =>
            (await text("#dialog-form")).includes("Overwrite the next 3 bytes?"));
        await key(answer);
        await poll("the kept instruction", async () => (await fieldValue()) === "mov eax,1");
        assert((await codeRows())[0].includes(" 00000000: CC "));
        await waitPosition("0000000000000001");
    }
    await submit("mov eax,1");
    await poll("the repeated question", async () =>
        (await text("#dialog-form")).includes("Overwrite the next 3 bytes?"));
    await key("y");
    await poll("the end of the file closes the field", () => evaluate('document.querySelector("#popup").hidden'));
    await poll("the longer instruction", async () => (await codeRows())[1].includes(" 00000001: B801000000 "));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("asm-enter.bin.patched", assemblyOriginal.length),
        Buffer.from([0xcc, 0xb8, 0x01, 0x00, 0x00, 0x00]));
    await discardEdits();
    await poll("discarded digits", async () => !(await text("#position")).includes("EDITMODE"));
    assert.deepEqual(await readFile(enterFixture), assemblyOriginal);
    console.log("PASS: Chromium changed code by digits, wrote instructions with Enter, and asked before a longer one.");

    const literalFixture = join(directory, "asm-x86-literal.bin");
    const literalOriginal = Buffer.from("B800000000CC", "hex");
    await writeFile(literalFixture, literalOriginal);
    await selectFile("#file", literalFixture);
    await poll("the quoted immediate fixture", async () => (await text("#filename")) === "asm-x86-literal.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-32"}');
    await mode("Decode");
    await key("F3");
    await poll("the quoted immediate transaction", async () => (await text("#position")).includes("EDITMODE"));
    await clickLabel("F2 Asm");
    for (const [source, reason] of [
        ['mov eax,"ABCDEFGHI"', "Quoted immediate exceeds eight bytes"],
        ["mov eax,2*3", "Invalid numeric operand or symbol"],
        ["mov [eax],1", "Specify the memory operand size"],
        ["mov eax,@TEST", "Unresolved or ambiguous symbol: TEST"],
    ]) {
        await previewInstruction(source);
        await poll("the diagnostic for " + source, async () =>
            (await text('#dialog-form [role="alert"]')).includes(reason));
        assert(!(await text("#position")).includes("EDITMODE *"));
        await clickFormButton("Edit instruction");
        await poll("the rejected x86 source", () => evaluate('document.querySelector("#dialog-form input")?.value === ' + JSON.stringify(source)));
    }
    await previewInstruction('mov eax,"sign"');
    await poll("the reversed ASCII bytes in the little-endian operand", async () =>
        (await text(".assembly-comparison")) === "Before\nB8 00 00 00 00\nAfter\nB8 6E 67 69 73");
    await clickFormButton("Apply");
    await waitPosition("0000000000000005");
    await key("z", true);
    await poll("undo of the quoted immediate", async () => !(await text("#position")).includes("EDITMODE *"));
    await key("y", true);
    await poll("redo of the quoted immediate", async () => (await text("#position")).includes("EDITMODE *"));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("asm-x86-literal.bin.patched", literalOriginal.length), Buffer.from("B86E676973CC", "hex"));
    assert.deepEqual(await readFile(literalFixture), literalOriginal);
    await discardEdits();
    await poll("discarded literal patch", async () => !(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium checked x86 expression errors, quoted immediate bytes, undo, redo and the patched copy.");

    for (const [modeName, before, source, after] of [
        ["x86-16", "8B 86 00 00", "vaddps xmm1,xmm2,xmm3", "C5 E8 58 CB"],
        ["x86-16", "66 8B 86 00 00", "vaddps xmm1,xmm2,[eax]", "67 C5 E8 58 08"],
        ["x86-32", "B0 00", "jnae 10", "72 0E"],
        ["x86-32", "B0 00", "loopnz 10", "E0 0E"],
        ["x86-32", "B0 00", "sal eax,1", "D1 F0"],
        ["x86-32", "83 C0 00", "setpo al", "0F 9B C0"],
        ["x86-64", "83 C0 00", "cmovng eax,ebx", "0F 4E C3"],
    ]) {
        const name = "asm-" + source.split(" ")[0] + "-" + before.length + ".bin";
        const path = join(directory, name);
        const original = Buffer.from(before.replaceAll(" ", "") + "CC", "hex");
        await writeFile(path, original);
        await selectFile("#file", path);
        await poll("the " + name + " fixture", async () => (await text("#filename")) === name);
        await runNamed("analysis.set-architecture", JSON.stringify({mode: modeName}));
        await mode("Decode");
        await key("F3");
        await poll("start " + source, async () => (await text("#position")).includes("EDITMODE"));
        await clickLabel("F2 Asm");
        await previewInstruction(source);
        await poll("the preview for " + source, async () =>
            (await text(".assembly-comparison")) === "Before\n" + before + "\nAfter\n" + after);
        await clickFormButton("Apply");
        await waitPosition((original.length - 1).toString(16).padStart(16, "0"));
        await key("z", true);
        await poll("undo " + source, async () => !(await text("#position")).includes("EDITMODE *"));
        await discardEdits();
        await poll("leave " + source, async () => !(await text("#position")).includes("EDITMODE"));
        assert.deepEqual(await readFile(path), original);
    }
    console.log("PASS: Chromium assembled x86 aliases and VEX at address zero in the selected mode.");

    const relativeFixture = join(directory, "asm-rip.bin");
    const relativeOriginal = Buffer.from("8B05FCFFFFFFC4E1E8580DF8FFFFFF8B8300000000CC", "hex");
    await writeFile(relativeFixture, relativeOriginal);
    await selectFile("#file", relativeFixture);
    await poll("the relative assembly fixture", async () => (await text("#filename")) === "asm-rip.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await runNamed("analysis.set-raw-base", '{"address":"0x140001000"}');
    await mode("Decode");
    await key("F3");
    await poll("the relative assembly edit", async () => (await text("#position")).includes("EDITMODE"));
    await key("Tab");
    await poll("the current relative input", () => evaluate('document.querySelector("#dialog-form input")?.value === "mov          eax,[000000002]"'));
    await previewInstruction();
    await poll("the unchanged relative encoding", async () =>
        (await text(".assembly-comparison")) === "Before\n8B 05 FC FF FF FF\nAfter\n8B 05 FC FF FF FF");
    await clickFormButton("Apply");
    await waitPosition("0000000000000006");
    assert(!(await text("#position")).includes("EDITMODE *"));

    await key("Tab");
    await poll("the relative VEX source", () => evaluate(
        'document.querySelector("#dialog-form input")?.value === "vaddps xmm1,xmm2,[000000007]"'));
    await previewInstruction("vaddps xmm1,xmm2,[rip-8] ; 'ü'");
    const originalVex = "C4 E1 E8 58 0D F8 FF FF FF";
    await poll("both VEX prefix lengths in the encoding chooser", () => evaluate(`
        (() => {
            const choices = [...(document.querySelector("#dialog-form select")?.options ?? [])];
            return choices.some((item) => item.text === "C5 E8 58 0D F8 FF FF FF") &&
                choices.some((item) => item.text === "${originalVex}");
        })()`));
    await evaluate(`(() => {
        const select = document.querySelector("#dialog-form select");
        select.value = [...select.options].find((item) => item.text === "${originalVex}").value;
        select.dispatchEvent(new Event("change"));
    })()`);
    await poll("the original VEX encoding", async () =>
        (await text(".assembly-comparison")) === `Before\n${originalVex}\nAfter\n${originalVex}`);
    await clickFormButton("Apply");
    await waitPosition("000000000000000F");
    assert(!(await text("#position")).includes("EDITMODE *"));
    console.log("PASS: Chromium opened the assembler with Tab and preserved a RIP-relative VEX encoding after accepting a Unicode comment.");

    await key("Tab");
    await previewInstruction("mov eax,[rbx-4]");
    const fullDisplacement = "8B 83 FC FF FF FF";
    await poll("both memory displacement widths", () => evaluate(`
        (() => {
            const choices = [...(document.querySelector("#dialog-form select")?.options ?? [])];
            return choices.length === 2 && choices[0].text === "8B 43 FC" &&
                choices[1].text === "${fullDisplacement}";
        })()`));
    await evaluate(`(() => {
        const select = document.querySelector("#dialog-form select");
        select.selectedIndex = 1;
        select.dispatchEvent(new Event("change"));
    })()`);
    await poll("the same-width memory patch", async () =>
        (await text(".assembly-comparison")) === `Before\n8B 83 00 00 00 00\nAfter\n${fullDisplacement}`);
    await clickFormButton("Apply");
    await waitPosition("0000000000000015");
    await key("z", true);
    await poll("one undo clears the memory patch", async () => !(await text("#position")).includes("EDITMODE *"));
    await key("y", true);
    await poll("redo restores the memory patch", async () => (await text("#position")).includes("EDITMODE *"));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    const updatedMemory = Buffer.from(relativeOriginal);
    Buffer.from("8B83FCFFFFFF", "hex").copy(updatedMemory, 0x0F);
    assert.deepEqual(await downloadBytes("asm-rip.bin.patched", updatedMemory.length), updatedMemory);
    await discardEdits();
    await poll("memory edit closed", async () => !(await text("#position")).includes("EDITMODE"));
    assert.deepEqual(await readFile(relativeFixture), relativeOriginal);
    console.log("PASS: Chromium selected a full-width memory displacement, undid and redid the patch, and downloaded the exact bytes.");

    const vexSeedFixture = join(directory, "asm-vex-seed.bin");
    const vexSeedOriginal = Buffer.from("C4E2652F548820C5E8C2CB1DC5E8C2CB3DC4E1F850CAC4E2ED99CBCC", "hex");
    await writeFile(vexSeedFixture, vexSeedOriginal);
    await selectFile("#file", vexSeedFixture);
    await poll("the VEX assembly fixture", async () => (await text("#filename")) === "asm-vex-seed.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await key("F3");
    await poll("the VEX assembly edit", async () => (await text("#position")).includes("EDITMODE"));
    for (const [source, original, next] of [
        ["vmaskmovpd [rax+rcx*4+0x20],ymm3,ymm2", "C4 E2 65 2F 54 88 20", "0000000000000007"],
        ["vcmpge_oqps xmm1,xmm2,xmm3", "C5 E8 C2 CB 1D", "000000000000000C"],
        ["vcmpps xmm1,xmm2,xmm3,0x3d", "C5 E8 C2 CB 3D", "0000000000000011"],
        ["vmovmskps rcx,xmm2", "C4 E1 F8 50 CA", "0000000000000016"],
        ["vfmadd132sd xmm1,xmm2,xmm3", "C4 E2 ED 99 CB", "000000000000001B"],
    ]) {
        await key("Tab");
        await poll(`architectural source for ${source}`, () => evaluate(
            `document.querySelector("#dialog-form input")?.value === ${JSON.stringify(source)}`));
        await previewInstruction();
        await poll(`the stored VEX encoding ${original}`, () => evaluate(`
            [...(document.querySelector("#dialog-form select")?.options ?? [])]
                .some((option) => option.text === "${original}")`));
        // The stored bytes come first.
        assert.equal(await evaluate('document.querySelector("#dialog-form select").selectedOptions[0].text'),
            original);
        // A pending review hides the comparison but retains its previous text.
        await poll(`the unchanged VEX preview ${original}`, () => evaluate(`(() => {
            const comparison = document.querySelector(".assembly-comparison");
            return comparison && !comparison.hidden && comparison.textContent ===
                ${JSON.stringify(`Before\n${original}\nAfter\n${original}`)};
        })()`));
        await clickFormButton("Apply");
        await waitPosition(next);
        assert(!(await text("#position")).includes("EDITMODE *"));
    }
    await discardEdits();
    await poll("VEX edit closed", async () => !(await text("#position")).includes("EDITMODE"));
    assert.deepEqual(await readFile(vexSeedFixture), vexSeedOriginal);
    console.log("PASS: Chromium prefilled VEX operands and predicates from the stored bytes and kept the edits clean.");

    const recordedFixture = join(directory, "asm-replay.bin");
    const assemblyMacro = join(directory, "assembly.json");
    const staleAssemblyFixture = join(directory, "asm-replay-stale.bin");
    const assemblySteps = [
        { id: "view.set-mode", arguments: { mode: "code" } },
        { id: "analysis.set-architecture", arguments: { mode: "x86-32" } },
        { id: "edit.begin" },
        { id: "edit.replay-assembly", arguments: { patch: {
            offset: "0", address: "0", span: "4", mode: "x86-32",
            encoding: [0x0f, 0x1f, 0x00], padding: "nop",
            original_sha256: [...createHash("sha256").update(assemblyOriginal.subarray(0, 4)).digest()],
        } } },
    ];
    await writeFile(assemblyMacro, JSON.stringify({ schema_version: 1, commands: assemblySteps }));
    const staleAssembly = Buffer.from(assemblyOriginal);
    staleAssembly[3] = 0xcc;
    await writeFile(staleAssemblyFixture, staleAssembly);
    await selectFile("#file", staleAssemblyFixture);
    await poll("the changed assembly fixture", async () => (await text("#filename")) === "asm-replay-stale.bin");
    await playMacro(assemblyMacro);
    await waitStatus("Recorded assembly span bytes have changed");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await discardEdits();
    await poll("discarded failed assembly playback", async () => !(await text("#position")).includes("EDITMODE"));

    await writeFile(recordedFixture, assemblyOriginal);
    await selectFile("#file", recordedFixture);
    await poll("the unchanged assembly fixture", async () => (await text("#filename")) === "asm-replay.bin");
    await playMacro(assemblyMacro);
    await waitPosition("0000000000000004");
    await key("z", true);
    await poll("one undo clears the recorded patch", async () => !(await text("#position")).includes("EDITMODE *"));
    await key("y", true);
    await poll("redo restores the recorded patch", async () => (await text("#position")).includes("EDITMODE *"));
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    assert.deepEqual(await downloadBytes("asm-replay.bin.patched", assemblyOriginal.length),
        Buffer.from([0x0f, 0x1f, 0x00, 0x90, 0x90, 0xc3]));
    assert.deepEqual(await readFile(recordedFixture), assemblyOriginal);
    await discardEdits();
    await poll("discarded the recorded patch", async () => !(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium rejected changed bytes and replayed the recorded encoding as one undoable overwrite.");

    const aarch64PatchFixture = join(directory, "arm64-asm-review.bin");
    const aarch64Original = Buffer.from("83FCC111C0035FD6E0031FAA1F2003D50879693C", "hex");
    await writeFile(aarch64PatchFixture, aarch64Original);
    await selectFile("#file", aarch64PatchFixture);
    await poll("the AArch64 instruction patch fixture", async () => (await text("#filename")) === "arm64-asm-review.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await key("F3");
    await poll("the AArch64 edit transaction", async () => (await text("#position")).includes("EDITMODE"));
    await clickLabel("F2 Asm");
    await poll("the decimal CSSC immediate in the assembly seed", () =>
        evaluate('document.querySelector("#dialog-form input")?.value === "smax w3, w4, #127t"'));
    await previewInstruction();
    await poll("the original CSSC instruction bytes in the preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\n83 FC C1 11");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("cset x4, vs");
    await poll("the AArch64 conditional select alias", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\nE4 77 9F 9A");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("fmadd h19, h0, h31, h11");
    await poll("the half-precision fused multiply-add preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\n13 2C DF 1F");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("fcvtzu x11, h19, #65t");
    await poll("rejection of the out-of-range fixed-point scale", async () =>
        (await text('#dialog-form [role="alert"]')).includes("scale must be 1 through"));
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickFormButton("Edit instruction");
    await poll("the rejected conversion source in the assembler", () =>
        evaluate('document.querySelector("#dialog-form input")?.value === "fcvtzu x11, h19, #65t"'));
    await previewInstruction("fcvtzu x11, h19, #64t");
    await poll("the fixed-point conversion preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\n6B 02 D9 9E");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("tlbip vae1is, x30, xzr");
    await poll("the paired system-instruction preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\n3E 83 48 D5");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("ldclrpal x30, x19, [sp]");
    await poll("the quadword atomic clear preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\nFE 13 F3 19");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("tbl v0.16b, {v30.16b-v1.16b}, v1.16b");
    await poll("the SIMD table preview with registers wrapping past V31", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\nC0 63 01 4E");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("saddlp v0.1d, v17.2s");
    await poll("the widening SIMD pairwise-add preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\n20 2A A0 0E");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("sshr d0, d17, #64t");
    await poll("the full-width scalar SIMD right-shift preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\n20 06 40 5F");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("ld4r {v31.1d-v2.1d}, [x24], #32t");
    await poll("the SIMD structure replicate-load preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\n1F EF FF 0D");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("fmov v31.4h, #0.125");
    await poll("the FP16 SIMD immediate preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\n1F FC 02 0F");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("fcvtn v0.16b, v17.8h, v31.8h");
    await poll("the FP8 SIMD conversion preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\n20 F6 5F 4E");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("movi v0.2s, #0x80, msl #16");
    await poll("the SIMD constant preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\n00 D4 04 0F");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("fmlalltt v3.4s, v29.16b, v1.b[15]");
    await poll("the indexed FP8 widening multiply-accumulate preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\nA3 8B 79 6F");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("smmla v31.4s, v0.16b, v16.16b");
    await poll("the Advanced SIMD matrix multiply preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11\nAfter\n1F A4 90 4E");
    await key("Escape");
    await waitPosition("0000000000000000");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickLabel("F2 Asm");
    await previewInstruction("stlxr w1, x1, [sp]");
    await poll("rejection of the overlapping exclusive store status", async () =>
        (await text('#dialog-form [role="alert"]')).includes("status overlaps a source or base register"));
    assert(!(await text("#position")).includes("EDITMODE *"));
    await key("Escape");
    await waitPosition("0000000000000000");
    await clickLabel("F2 Asm");
    await previewInstruction("b 8");
    await poll("AArch64 branch preview", async () => (await text(".assembly-comparison")).includes("02 00 00 14"));
    await setAssemblySpan(7);
    await click('#dialog-form input[type="checkbox"]');
    await poll("rejection of unaligned AArch64 padding", async () =>
        (await text('#dialog-form [role="alert"]')).includes("four-byte-aligned"));
    await setAssemblySpan(8);
    await poll("the aligned AArch64 padding preview", async () =>
        (await text(".assembly-comparison")) === "Before\n83 FC C1 11 C0 03 5F D6\nAfter\n02 00 00 14 1F 20 03 D5");
    assert(!(await text("#position")).includes("EDITMODE *"));
    await clickFormButton("Apply");
    await waitPosition("0000000000000008");
    await clickLabel("F2 Asm");
    await previewInstruction("stlxp wzr, x0, x1, [sp]");
    await poll("the exclusive-pair store preview", async () =>
        (await text(".assembly-comparison")) === "Before\nE0 03 1F AA\nAfter\nE0 87 3F C8")
        .catch(async (error) => {
            throw new Error(`${error.message}: ${JSON.stringify(await evaluate(`({
                comparison: document.querySelector(".assembly-comparison")?.textContent,
                error: document.querySelector('#dialog-form [role="alert"]')?.textContent,
                source: document.querySelector("#dialog-form input")?.value,
                position: document.querySelector("#position").textContent,
            })`))}`);
        });
    await clickFormButton("Apply");
    await waitPosition("000000000000000C");
    await clickLabel("F2 Asm");
    await previewInstruction("ldpsw x3, x5, [sp], #-4");
    await poll("the sign-extending pair load preview", async () =>
        (await text(".assembly-comparison")) === "Before\n1F 20 03 D5\nAfter\nE3 97 FF 68");
    await clickFormButton("Apply");
    await waitPosition("0000000000000010");
    await clickLabel("F2 Asm");
    await poll("the explicit zero shift in the SIMD byte load seed", () =>
        evaluate('document.querySelector("#dialog-form input")?.value === "ldr b8, [x8, x9, lsl #0]"'));
    await previewInstruction();
    await poll("the original SIMD byte load word in the preview", async () =>
        (await text(".assembly-comparison")) === "Before\n08 79 69 3C\nAfter\n08 79 69 3C");
    await key("Escape");
    await waitPosition("0000000000000010");
    await clickLabel("F2 Asm");
    await previewInstruction("str h31, [sp], #-2");
    await poll("the post-indexed SIMD halfword store in the preview", async () =>
        (await text(".assembly-comparison")) === "Before\n08 79 69 3C\nAfter\nFF E7 1F 7C");
    await clickFormButton("Apply");
    await waitPosition("0000000000000013");
    await poll("closed assembly preview", () => evaluate('document.querySelector("#popup").hidden'));
    await key("s", true);
    await waitStatus("Patched copy ready").catch(async (error) => {
        throw new Error(`${error.message}: ${JSON.stringify(await evaluate(`({
            filename: document.querySelector("#filename").textContent,
            position: document.querySelector("#position").textContent,
            status: document.querySelector("#status").textContent,
            downloadHidden: document.querySelector("#download").hidden,
        })`))}`);
    });
    await click("#download");
    assert.deepEqual(await downloadBytes("arm64-asm-review.bin.patched", aarch64Original.length),
        Buffer.from("020000141F2003D5E0873FC8E397FF68FFE71F7C", "hex"));
    assert.deepEqual(await readFile(aarch64PatchFixture), aarch64Original);
    await discardEdits();
    await poll("discarded the AArch64 patch", async () => !(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium round-tripped CSSC and SIMD byte seeds, previewed and canceled FP, system, atomic, and SIMD patches, rejected invalid operands and padding, and downloaded the exact AArch64 patch.");

    const semanticFixture = join(directory, "semantic-search.bin");
    const semanticBytes = Buffer.alloc(0x60, 0x90);
    Buffer.from("e96a000000c3", "hex").copy(semanticBytes, 0x11);
    Buffer.from("e956000000c3", "hex").copy(semanticBytes, 0x25);
    Buffer.from("e942000000c3", "hex").copy(semanticBytes, 0x39);
    Buffer.from("C5E8C2CB0D", "hex").copy(semanticBytes, 0x40);
    Buffer.from("C5E8C2CB3D", "hex").copy(semanticBytes, 0x48);
    Buffer.from("C5E8C2CB1D", "hex").copy(semanticBytes, 0x54);
    await writeFile(semanticFixture, semanticBytes);
    await truncate(semanticFixture, 128 * 1024 * 1024);
    await selectFile("#file", semanticFixture);
    await poll("the semantic search fixture", async () => (await text("#filename")) === "semantic-search.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-32"}');
    await mode("Hex");
    // HIEW 8.63 opens Search when there is no query to repeat.
    await runMenuAction("Navigate", "search.repeat");
    await poll("Search from a repeat without a query", async () => (await text("#dialog-title")) === "Search");
    await key("Escape");
    await poll("closed Search", () => evaluate('document.querySelector("#popup").hidden'));
    // HIEW 8.63 names the scan step that Alt+F9 selects next in Decode.
    await mode("Decode");
    const holdAlt = (type) => evaluate(`document.dispatchEvent(new KeyboardEvent(${JSON.stringify(type)},
        { key: "Alt", code: "AltLeft", altKey: ${type === "keydown"}, bubbles: true }))`);
    const altF9 = (label) => `#keys [aria-label="Alt+F9 ${label}"]`;
    await holdAlt("keydown");
    await poll("Alt+F9 1byte", () => evaluate(`Boolean(document.querySelector(${JSON.stringify(altF9("1byte"))}))`));
    await click(altF9("1byte"));
    await poll("Alt+F9 Comand", () => evaluate(`Boolean(document.querySelector(${JSON.stringify(altF9("Comand"))}))`));
    await click(altF9("Comand"));
    await poll("Alt+F9 1byte again", () => evaluate(`Boolean(document.querySelector(${JSON.stringify(altF9("1byte"))}))`));
    await holdAlt("keyup");
    await mode("Hex");
    const openInstructionSearch = async () => {
        await clickLabel("F7 Search");
        await evaluate(`(() => {
            const control = [...document.querySelectorAll("#dialog-form label")]
                .find((label) => label.textContent === "Instructions (/ separated)")
                .querySelector("input");
            if (!control.checked) control.click();
        })()`);
    };
    const searchInstructions = async (input) => {
        await openInstructionSearch();
        await submit(input);
    };
    await openInstructionSearch();
    assert.deepEqual(await pasteActiveDialogText("nop / ret"), ["nop / ret", 9, 9, true, true, ""]);
    await selectDialogText(0, 0, 3);
    assert.deepEqual(await pasteActiveDialogText("ñ"),
        ["nop / ret", 0, 3, true, true, "Paste is outside the active field syntax"]);
    assert.deepEqual(await pasteActiveDialogText("jmp 80\r"),
        ["nop / ret", 0, 3, true, true, "Paste contains control characters"]);
    assert.deepEqual(await pasteActiveDialogText("jmp 80"), ["jmp 80 / ret", 6, 6, true, true, ""]);
    assert.equal(await text("#dialog-title"), "Search");
    await evaluate('document.querySelector("#dialog-form").requestSubmit()');
    await waitStatus("Match at 0000000000000011");
    await waitPosition("0000000000000011");
    await key("F7", false, false, true);
    await waitStatus("Match at 0000000000000025");
    await waitPosition("0000000000000025");
    await searchInstructions("int3");
    // "Searching instructions" soon becomes "Searching" and an offset.
    await waitStatus("Searching ");
    await key("Escape");
    await waitStatus("Search canceled");
    assert((await text("#position")).includes("0000000000000025"));
    await clickLabel("F7 Search");
    assert.deepEqual(await searchForm(), ["jmp 80 / ret", false, false]);
    await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "Repeat previous search").click()`);
    await waitStatus("Match at 0000000000000039");
    await waitPosition("0000000000000039");
    assert(!(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium repeated the relative instruction sequence by shortcut and dialog after canceling a scan.");

    await searchInstructions("vcmpge_oqps xmm1,xmm2,xmm3");
    await waitStatus("Match at 0000000000000048");
    await waitPosition("0000000000000048");
    await key("F7", false, false, true);
    await waitStatus("Match at 0000000000000054");
    await waitPosition("0000000000000054");
    await goto("39");
    await searchInstructions("vcmpps xmm1,xmm2,xmm3,1d");
    await waitStatus("Match at 0000000000000054");
    await waitPosition("0000000000000054");
    console.log("PASS: Chromium matched an AVX alias across ignored predicate bits, skipped the signaling form, and kept numeric searches exact.");

    const maskSource = Buffer.from(JSON.parse(await readFile(
        new URL("../tests/fixtures/h19-instruction-masks.json", import.meta.url), "utf8")));
    const maskFile = join(directory, "h19-masks.bin");
    await writeFile(maskFile, maskSource);
    await selectFile("#file", maskFile);
    await poll("the return mask fixture", async () => (await text("#filename")) === "h19-masks.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-16"}');
    await mode("Decode");
    await searchInstructions("*ret*");
    for (const hit of ["01", "03", "07", "09", "0D", "0F"]) {
        if (hit !== "01") await key("F7", false, false, true);
        const position = hit.padStart(16, "0");
        await waitStatus("Match at " + position);
        await waitPosition(position);
    }
    await key("F7", false, false, true);
    await waitStatus("Match at 000000000000000F");
    await waitPosition("000000000000000F");
    await goto("0");
    await searchInstructions("nop/ret*");
    await waitStatus("Match at 0000000000000000");
    await key("F7", false, false, true);
    await waitStatus("Match at 0000000000000002");
    assert(!(await text("#position")).includes("EDITMODE"));
    assert.deepEqual(await readFile(maskFile), maskSource);
    console.log("PASS: Chromium matched H19 instruction masks and repeated variable-width sequences.");

    const alternateSource = Buffer.from(JSON.parse(await readFile(
        new URL("../tests/fixtures/h19-search.json", import.meta.url), "utf8")));
    const alternateFile = join(directory, "h19-search.bin");
    await writeFile(alternateFile, alternateSource);
    await selectFile("#file", alternateFile);
    await poll("the two MOV encodings", async () => (await text("#filename")) === "h19-search.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-32"}');
    await mode("Decode");
    await searchInstructions("mov al,cl");
    await waitStatus("Match at 0000000000000008");
    await mode("Hex");
    await key("F7", false, false, true);
    await waitStatus("Match at 0000000000000014");
    await goto("C");
    await key("*");
    await goto("2D");
    await key("*");
    await goto("0");
    await openInstructionSearch();
    await evaluate(`[...document.querySelectorAll("#dialog-form label")]
        .find((label) => label.textContent === "Marked block only").querySelector("input").click()`);
    await submit("mov al,cl");
    await waitStatus("Match at 0000000000000014");
    await waitPosition("0000000000000014");
    await key("F7", false, false, true);
    await waitStatus("Match at 0000000000000028");
    // Select the alternate encoding by bytes in the browser.
    await goto("0");
    await clickLabel("F7 Search");
    await evaluate(`(() => {
        for (const label of document.querySelectorAll("#dialog-form label")) {
            const field = label.querySelector("input");
            if (label.textContent === "Instructions (/ separated)" && field.checked) field.click();
            if (label.textContent.startsWith("Hex bytes") && !field.checked) field.click();
        }
    })()`);
    assert(await evaluate(`[...document.querySelectorAll("#dialog-form label")]
        .find((label) => label.textContent === "Marked block only").querySelector("input").checked`));
    await submit("8A C1");
    await waitStatus("Match at 000000000000000C");
    await goto("1");
    await key("F7", false, false, true);
    await waitStatus("Match at 000000000000001C");
    await clickLabel("F7 Search");
    await key("Escape");
    await waitPosition("000000000000001C");
    await mode("Decode");
    await key("F7", false, false, true);
    await waitStatus("Match at 000000000000002C");
    await key("F7", false, true);
    await waitStatus("Search direction: Backward");
    await key("F7", false, false, true);
    await waitStatus("Match at 000000000000001C");
    await mode("Hex");
    await key("F7", false, false, true);
    await waitStatus("Match at 000000000000000C");
    assert.deepEqual(await readFile(alternateFile), alternateSource);
    console.log("PASS: Chromium retained raw MOV encoding, scope and repeat across mode changes, Goto and cancellation.");

    const otherBytes = Buffer.from("AAAABAAACCCAAA");
    const otherFixture = join(directory, "different-byte.bin");
    await writeFile(otherFixture, otherBytes);
    await selectFile("#file", otherFixture);
    await mode("Hex");
    await goto("5");
    await key("*");
    await goto("7");
    await key("*");
    await goto("5");
    await clickLabel("F7 Search");
    await evaluate(`[...document.querySelectorAll("#dialog-form label")]
        .find((label) => label.textContent === "Marked block only").querySelector("input").click()`);
    await submit("41");
    await waitStatus("Match at 0000000000000005");
    await runMenuAction("Navigate", "search.different-byte");
    await waitStatus("Different byte at 0000000000000008");
    await waitPosition("0000000000000008");
    await key("Backspace");
    await waitPosition("0000000000000005");
    await key("F7", false, false, true);
    await waitStatus("Match at 0000000000000006");
    await key("F7", false, true);
    await waitStatus("Search direction: Backward");
    await cdpKey("F7", "F7", 2);
    await waitStatus("Different byte at 0000000000000004");
    await goto("0");
    await runNamed("search.different-byte", "{}");
    await waitStatus("No different byte found");
    await waitPosition("0000000000000000");
    await clickLabel("F3 Edit");
    await poll("Hex edit before Ctrl+F7", async () => (await text("#position")).includes("EDITMODE"));
    await cdpKey("F7", "F7", 2);
    await poll("CrySet retains Ctrl+F7 in edit mode", () => evaluate(
        'document.querySelector("#dialog-title").textContent === "CrySet"',
    ));
    await key("Escape");
    await poll("closed CrySet", () => evaluate('document.querySelector("#popup").hidden'));
    await key("Escape");
    await poll("Hex view after leaving the edit", async () => !(await text("#position")).includes("EDITMODE"));
    assert.deepEqual(await readFile(otherFixture), otherBytes);

    const otherLarge = join(directory, "different-byte-cancel.bin");
    await writeFile(otherLarge, Buffer.alloc(0));
    const otherLargeSize = 32 * 1024 * 1024;
    await truncate(otherLarge, otherLargeSize);
    await selectFile("#file", otherLarge);
    await mode("Hex");
    await runMenuAction("Navigate", "search.different-byte");
    await waitStatus("Esc cancels");
    await key("Escape");
    await waitStatus("Search canceled");
    await waitPosition("0000000000000000");
    await goto((otherLargeSize - 1).toString(16));
    await runMenuAction("Navigate", "search.different-byte");
    await waitStatus("No different byte found · EOF 0000000002000000");
    await waitPosition("0000000001FFFFFF");
    assert.deepEqual(await readFile(otherLarge), Buffer.alloc(otherLargeSize));
    console.log("PASS: Chromium found different bytes in both directions, retained the block-scoped query, preserved CrySet, and handled cancellation and EOF.");

    const sveFixture = join(directory, "sve-memory.bin");
    const sveBytes = Buffer.from(
        "FF431EA5FF437EE5FEF7E7A5FF3F88A4C0A360C5E0A37FE5"
            + "094060C4FF3F9FE5EF03A085DF037F64DF1FBF64DFEFFF44DF4FFF64DFCB9F44"
            + "22400325AF7B0E25DF17FF259D33FD25",
        "hex",
    );
    await writeFile(sveFixture, sveBytes);
    await selectFile("#file", sveFixture);
    await poll("the SVE fixture", async () => (await text("#filename")) === "sve-memory.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE memory, indexed arithmetic, and predicates in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "ld1sh { z31.d }, p0/z, [sp, x30, lsl #1]",
            "st1w { z31.d }, p0, [sp, x30, lsl #2]",
            "ld4d { z30.d, z31.d, z0.d, z1.d }, p5/z, [sp, #28, mul vl]",
            "ld1rqh { z31.h }, p7/z, [sp, #-128]",
            "ldff1sw { z0.d }, p0/z, [x30, z0.d, lsl #2]",
            "st1w { z0.s }, p0, [z31.s, #124]",
            "prfw pstl1strm, p0, [x0, z0.d, sxtw #2]",
            "stnt1d { z31.d }, p7, [z31.d]",
            "ldr p15, [sp, #-256, mul vl]",
            "fmla z31.h, z30.h, z7.h[7]",
            "fcmla z31.h, z30.h, z7.h[3], #270",
            "sqdmullt z31.d, z30.s, z15.s[3]",
            "bfmlalt z31.s, z30.h, z7.h[7]",
            "sdot z31.s, z30.h, z7.h[3]",
            "and p2.b, p0/z, p1.b, p3.b",
            "not p15.b, p14/z, p13.b",
            "whilele p15.d, x30, xzr",
            "whilerw p13.d, x28, x29",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(sveFixture), sveBytes);
    console.log("PASS: Chromium decoded SVE and SVE2 memory, indexed arithmetic, and predicates.");

    const svePermuteFixture = join(directory, "sve-permute.bin");
    const svePermuteBytes = Buffer.from(
        "20602205CF412D051FE03F05FF1F7F05E09FED051F1CBE051F9C61051FBC2E05",
        "hex",
    );
    await writeFile(svePermuteFixture, svePermuteBytes);
    await selectFile("#file", svePermuteFixture);
    await poll("the SVE permutation fixture", async () => (await text("#filename")) === "sve-permute.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE permutations in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "zip1 z0.b, z1.b, z2.b",
            "zip1 p15.b, p14.b, p13.b",
            "mov z31.b, p8/m, z0.b",
            "ext z31.b, { z31.b, z0.b }, #255",
            "splice z0.d, p7, { z31.d, z0.d }",
            "trn2 z31.q, z0.q, z30.q",
            "compact z31.h, p7, z0.h",
            "revd z31.q, p7/z, z0.q",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(svePermuteFixture), svePermuteBytes);
    console.log("PASS: Chromium decoded SVE vector and predicate permutations.");

    const sveCompareFixture = join(directory, "sve-compare-reduce.bin");
    const sveCompareBytes = Buffer.from("1F3CD0250FDC9F651F3CC5041F3C98651F3CC004", "hex");
    await writeFile(sveCompareFixture, sveCompareBytes);
    await selectFile("#file", sveCompareFixture);
    await poll("the SVE compare and reduction fixture", async () =>
        (await text("#filename")) === "sve-compare-reduce.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE comparisons and reductions in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "cmple p15.d, p7/z, z0.d, #-0x10",
            "fcmuo p15.s, p7/z, z0.s, z31.s",
            "addqv v31.2d, p7, z0.d",
            "fadda s31, p7, s31, z0.s",
            "reserved AArch64 SVE reduction encoding",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(sveCompareFixture), sveCompareBytes);
    console.log("PASS: Chromium decoded SVE comparisons and reductions, including reserved size diagnostics.");

    const sveControlFixture = join(directory, "sve-control.bin");
    const sveControlBytes = Buffer.from("1F2010045F0000041F543F04F253BF041F201204", "hex");
    await writeFile(sveControlFixture, sveControlBytes);
    await selectFile("#file", sveControlFixture);
    await poll("the SVE control fixture", async () =>
        (await text("#filename")) === "sve-control.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE move prefix and length arithmetic in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "movprfx z31.b, p0/z, z0.b",
            "add z31.b, p0/m, z31.b, z2.b",
            "addvl sp, sp, #-32",
            "rdvl x18, #31",
            "reserved predicated MOVPRFX selector",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(sveControlFixture), sveControlBytes);
    console.log("PASS: Chromium decoded SVE move prefixes and vector lengths with reserved selector diagnostics.");

    const sveDataFixture = join(directory, "sve-data-movement.bin");
    const sveDataBytes = Buffer.from("1F422F041F20F005FF3BE4051F305F0517C857051FBCF10500202005", "hex");
    await writeFile(sveDataFixture, sveDataBytes);
    await selectFile("#file", sveDataFixture);
    await poll("the SVE data movement fixture", async () =>
        (await text("#filename")) === "sve-data-movement.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE index and scalar movement in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "index z31.b, #-16, #15",
            "mov z31.q, z0.q[3]",
            "insr z31.d, xzr",
            "mov z31.h, p15/z, #-32768",
            "fmov z23.h, p7/m, #0.12500000",
            "clastb xzr, p7, xzr, z0.d",
            "reserved SVE DUP element width",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(sveDataFixture), sveDataBytes);
    console.log("PASS: Chromium decoded SVE index generation and scalar movement with exact operands.");

    const sveCountFixture = join(directory, "sve-count.bin");
    const sveCountBytes = Buffer.from("E0E32004DFE16F0400F020041FC47004FF89282520882925FF816C25FF812C25", "hex");
    await writeFile(sveCountFixture, sveCountBytes);
    await selectFile("#file", sveCountFixture);
    await poll("the SVE count fixture", async () =>
        (await text("#filename")) === "sve-count.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE count arithmetic in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "cntb x0",
            "cnth xzr, #14, mul #16",
            "sqincb x0, w0, pow2",
            "dech z31.h, pow2",
            "sqincp xzr, p15.b, wzr",
            "uqincp w0, p1.b",
            "incp z31.h, p15.h",
            "reserved SVE predicate-count selector",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(sveCountFixture), sveCountBytes);
    console.log("PASS: Chromium decoded SVE element counts and predicate-count adjustments.");

    const sveLogicalFixture = join(directory, "sve-logical-address.bin");
    const sveLogicalBytes = Buffer.from("C0068005E2040005F1C0C005FF44C005E0337F04E3A77E04E2A33E04E4A3BE0400000405", "hex");
    await writeFile(sveLogicalFixture, sveLogicalBytes);
    await selectFile("#file", sveLogicalFixture);
    await poll("the SVE logical and address fixture", async () =>
        (await text("#filename")) === "sve-logical-address.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE logical masks and vector addresses in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "and z0.b, z0.b, #0x7f",
            "orr z2.h, z2.h, #0xff",
            "mov z17.s, #0xff00",
            "dupm z31.h, #0xff00",
            "mov z0.d, z31.d",
            "adr z3.d, [z31.d, z30.d, uxtw #1]",
            "adr z2.d, [z31.d, z30.d, sxtw]",
            "adr z4.s, [z31.s, z30.s]",
            "reserved SVE logical immediate opcode",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(sveLogicalFixture), sveLogicalBytes);
    console.log("PASS: Chromium decoded SVE logical masks, register aliases, and vector addresses.");

    const sveShiftFixture = join(directory, "sve-shift.bin");
    const sveShiftBytes = Buffer.from("20906004208C2204008601041F9C8404078D0F041F9C9504E0831B0400800004", "hex");
    await writeFile(sveShiftFixture, sveShiftBytes);
    await selectFile("#file", sveShiftFixture);
    await poll("the SVE shift fixture", async () =>
        (await text("#filename")) === "sve-shift.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE shifts in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "asr z0.s, z1.s, #32",
            "lsl z0.b, z1.b, z2.d",
            "lsr z0.h, p1/m, z0.h, #16",
            "asrd z31.d, p7/m, z31.d, #64",
            "sqshlu z7.b, p3/m, z7.b, #0",
            "lsrr z31.s, p7/m, z31.s, z0.s",
            "lsl z0.b, p0/m, z0.b, z31.d",
            "reserved SVE immediate shift element size",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(sveShiftFixture), sveShiftBytes);
    console.log("PASS: Chromium decoded SVE shifts with immediate and vector counts.");

    const svePredicateFixture = join(directory, "sve-predicate-flow.bin");
    const svePredicateBytes = Buffer.from("327D102522FD4325227DFF25F767E025FE75E0251F752025EFF1582510405025", "hex");
    await writeFile(svePredicateFixture, svePredicateBytes);
    await selectFile("#file", svePredicateFixture);
    await poll("the SVE predicate fixture", async () =>
        (await text("#filename")) === "sve-predicate-flow.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE first-fault, partition, and counter predicates in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "brka p2.b, p15/m, p9.b",
            "brkpas p2.b, p15/z, p9.b, p3.b",
            "psel p2, p15, p9.b[w15, 15]",
            "whilelt pn15.d, xzr, x0, vlx4",
            "pext { p14.d, p15.d }, pn15[1]",
            "pext { p15.b, p0.b }, pn8[1]",
            "rdffrs p15.b, p15/z",
            "reserved merging mode for SVE flag-setting partition break",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(svePredicateFixture), svePredicateBytes);
    console.log("PASS: Chromium decoded SVE predicate partitions, first-fault, and extended predicates.");

    const sveFloatFixture = join(directory, "sve-float.bin");
    const sveFloatBytes = Buffer.from("DF91026520945A65DFF15F6420825765DF314E6540941865", "hex");
    await writeFile(sveFloatFixture, sveFloatBytes);
    await selectFile("#file", sveFloatFixture);
    await poll("the SVE floating-point fixture", async () =>
        (await text("#filename")) === "sve-float.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE floating-point arithmetic and conversions in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "bfmul z31.h, p4/m, z31.h, z14.h",
            "fmul z0.h, p5/m, z0.h, #2.0",
            "fcvtzu z31.d, p4/z, z14.h",
            "ftmad z0.h, z0.h, z17.h, #0x7",
            "frecpe z31.h, z14.h",
            "reserved AArch64 SVE floating-point encoding",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(sveFloatFixture), sveFloatBytes);
    console.log("PASS: Chromium decoded SVE floating-point arithmetic and conversions.");

    const sveBitwiseFixture = join(directory, "sve2-bitwise.bin");
    const sveBitwiseBytes = Buffer.from("E7396204E735FF0447B40F4547680F4547482845", "hex");
    await writeFile(sveBitwiseFixture, sveBitwiseBytes);
    await selectFile("#file", sveBitwiseFixture);
    await poll("the SVE2 bitwise fixture", async () => (await text("#filename")) === "sve2-bitwise.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE2 bitwise instructions in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "bcax z7.d, z7.d, z2.d, z15.d",
            "xar z7.d, z7.d, z15.d, #1",
            "bdep z7.b, z2.b, z15.b",
            "pmullb z7.q, z2.d, z15.d",
            "uqxtnb z7.b, z2.h",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(sveBitwiseFixture), sveBitwiseBytes);
    console.log("PASS: Chromium decoded SVE2 bitwise and saturating narrow instructions.");

    const sveIntegerFixture = join(directory, "sve2-widening.bin");
    const sveIntegerBytes = Buffer.from(
        "47004F454744CF4547084F44477CEF45DFD7DD451FAC5F45E003A0451F3460451FF08045",
        "hex",
    );
    await writeFile(sveIntegerFixture, sveIntegerBytes);
    await selectFile("#file", sveIntegerFixture);
    await poll("the SVE2 integer fixture", async () =>
        (await text("#filename")) === "sve2-widening.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE2 width-changing integer instructions in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "saddlb z7.h, z2.b, z15.b",
            "saddwt z7.d, z2.d, z15.s",
            "sqdmlalbt z7.h, z2.b, z15.b",
            "rsubhnt z7.s, z2.d, z15.d",
            "sbclt z31.d, z30.d, z29.d",
            "ushllt z31.d, z0.s, #31",
            "uqshrnt z31.s, z0.d, #32",
            "sri z31.d, z0.d, #64",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(sveIntegerFixture), sveIntegerBytes);
    console.log("PASS: Chromium decoded SVE2 integer width changes and immediate shifts.");

    const systemFixture = join(directory, "aarch64-system.bin");
    const systemBytes = Buffer.from("5ED01BD53F441BD500423BD5DF4F03D5FFDBBEF8E0DBBEF8", "hex");
    await writeFile(systemFixture, systemBytes);
    await selectFile("#file", systemFixture);
    await poll("the AArch64 system fixture", async () => (await text("#filename")) === "aarch64-system.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 system and prefetch instructions in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "msr tpidr_el0, x30",
            "msr fpsr, xzr",
            "mrs x0, nzcv",
            "msr daifset, #15",
            "rprfm #47, x30, [sp]",
            "prfm pldl1keep, [sp, w30, sxtw #3]",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(systemFixture), systemBytes);
    console.log("PASS: Chromium decoded full-width AArch64 system operands and range prefetch.");

    const sysAliasFixture = join(directory, "aarch64-sys-aliases.bin");
    const sysAliasBytes = Buffer.from(
        "23740BD531750BD5097808D51F8308D53F9308D51E770BD5E5720BD5078308D5020000141F2003D51F2003D5",
        "hex",
    );
    await writeFile(sysAliasFixture, sysAliasBytes);
    await selectFile("#file", sysAliasFixture);
    await poll("the AArch64 SYS alias fixture", async () =>
        (await text("#filename")) === "aarch64-sys-aliases.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("preferred AArch64 SYS aliases and numeric fields", async () => {
        const viewport = await text("#viewport");
        return [
            "dc zva, x3", "ic ivau, x17", "at s1e1r, x9", "tlbi vmalle1is",
            "tlbi vae1isnxs, xzr", "gcspushm x30", "trcit x5", "sys #0x0, c8, c3, #0x0, x7",
        ].every((instruction) => viewport.includes(instruction));
    });
    await runNamed("navigate.goto", '{"offset":40}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000020");
    assert.deepEqual(await readFile(sysAliasFixture), sysAliasBytes);
    console.log("PASS: Chromium decoded AArch64 SYS aliases and kept their fields out of F6 results.");

    const mopsFixture = join(directory, "aarch64-mops.bin");
    const mopsBytes = Buffer.from(
        "4004011940F441194004811D2004DF1920B4C21D0004011920C4C219020000141F2003D51F2003D5",
        "hex",
    );
    await writeFile(mopsFixture, mopsBytes);
    await selectFile("#file", mopsFixture);
    await poll("the AArch64 MOPS fixture", async () => (await text("#filename")) === "aarch64-mops.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 MOPS operands and reserved selector", async () => {
        const viewport = await text("#viewport");
        return [
            "cpyfp [x0]!, [x1]!, x2!", "cpyfmtn [x0]!, [x1]!, x2!", "cpye [x0]!, [x1]!, x2!",
            "setp [x0]!, x1!, xzr", "setgetn [x0]!, x1!, x2", "constrained-unpredictable register overlap",
            "unallocated AArch64 MOPS set option",
        ].every((instruction) => viewport.includes(instruction));
    });
    await runNamed("navigate.goto", '{"offset":36}');
    await runNamed("analysis.find-references");
    await waitPosition("000000000000001C");
    assert.deepEqual(await readFile(mopsFixture), mopsBytes);
    console.log("PASS: Chromium decoded AArch64 MOPS forms and retained F6 alignment across a reserved selector.");

    const controlFixture = join(directory, "aarch64-control-fields.bin");
    const controlBytes = Buffer.from("1F2803D51E1003D53F3A03D551000054E003BFD61F2003D5", "hex");
    await writeFile(controlFixture, controlBytes);
    await selectFile("#file", controlFixture);
    await poll("the AArch64 control fixture", async () =>
        (await text("#filename")) === "aarch64-control-fields.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 hints and conditional branch operands in WASM", async () => {
        const viewport = await text("#viewport");
        return ["hint #0x40", "wfet x30", "dsb ishnxs", "bc.ne 0x14", "drps"]
            .every((instruction) => viewport.includes(instruction));
    });
    await runNamed("navigate.goto", '{"offset":12}');
    await runNamed("navigate.follow-branch", '{"index":1}');
    await waitPosition("0000000000000014");
    await runNamed("analysis.find-references");
    await waitPosition("000000000000000C");
    assert.deepEqual(await readFile(controlFixture), controlBytes);
    console.log("PASS: Chromium decoded AArch64 system controls and navigated BC.cond and its F6 reference.");

    const smeFixture = join(directory, "sme-matrix.bin");
    const smeBytes = Buffer.from(
        "E3DF9E80F7DFFEA0FFE3C3C0EFFFDEE1EF6320E1AA0008C01F5CBF04"
        + "E0831FE1F3839FC0D3039BC0FF334FC0010048C0",
        "hex",
    );
    await writeFile(smeFixture, smeBytes);
    await selectFile("#file", smeFixture);
    await poll("the SME fixture", async () => (await text("#filename")) === "sme-matrix.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SME matrix and ZT0 instructions in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "fmopa za3.s, p7/m, p6/m, z31.s, z30.s",
            "sumops za7.d, p7/m, p6/m, z31.h, z30.h",
            "movaz z31.q, za15v.q[w15, 0]",
            "ld1q {za15v.q[w15, 0]}, p7/z, [sp, x30, lsl #4]",
            "str za[w15, 15], [sp, #15, mul vl]",
            "zero {za1.h}",
            "rdsvl xzr, #-32",
            "ldr zt0, [sp]",
            "luti2 {z19.b, z23.b, z27.b, z31.b}, zt0, z31[3]",
            "luti4 {z19.b, z23.b, z27.b, z31.b}, zt0, {z30, z31}",
            "movt zt0[3, mul vl], z31",
            "zero {zt0}",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(smeFixture), smeBytes);
    console.log("PASS: Chromium decoded AArch64 matrix, streaming-length, and ZT0 lookup instructions.");

    const matrixFixture = join(directory, "aarch64-matrix-multiply.bin");
    const matrixBytes = Buffer.from(
        "20E4A26483E4E564E69808454999CB45AC998E450FE6716472A6944ED5A6976E38AF9A4E9BEF5D6E"
        + "00E4C064020000141F2003D51F2003D5",
        "hex",
    );
    await writeFile(matrixFixture, matrixBytes);
    await selectFile("#file", matrixFixture);
    await poll("the AArch64 matrix multiply fixture", async () =>
        (await text("#filename")) === "aarch64-matrix-multiply.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("the ten matrix forms and the unallocated neighbor in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "fmmla z0.s, z1.s, z2.s", "fmmla z3.d, z4.d, z5.d",
            "smmla z6.s, z7.b, z8.b", "ummla z9.s, z10.b, z11.b",
            "usmmla z12.s, z13.b, z14.b", "bfmmla z15.s, z16.h, z17.h",
            "smmla v18.4s, v19.16b, v20.16b", "ummla v21.4s, v22.16b, v23.16b",
            "usmmla v24.4s, v25.16b, v26.16b", "bfmmla v27.4s, v28.8h, v29.8h",
        ].every((instruction) => viewport.includes(instruction))
            && /00E4C064 +#UNK/.test(viewport);
    });
    await runNamed("navigate.goto", '{"offset":52}');
    await runNamed("analysis.find-references");
    await waitPosition("000000000000002C");
    assert.deepEqual(await readFile(matrixFixture), matrixBytes);
    console.log("PASS: Chromium decoded ten AArch64 matrix forms and kept F6 aligned past the reserved word.");

    const vectorMultiplyFixture = join(directory, "aarch64-sve-vector-multiply.bin");
    const vectorMultiplyBytes = Buffer.from(
        "2B6724042B77E4042B7784442B03C4442BCB04442B7B84442B8364642B1FC444"
        + "2B2744442B3BC4442B83E4642BA7E46400800064020000141F2003D51F2003D5",
        "hex",
    );
    await writeFile(vectorMultiplyFixture, vectorMultiplyBytes);
    await selectFile("#file", vectorMultiplyFixture);
    await poll("the AArch64 vector multiply fixture", async () =>
        (await text("#filename")) === "aarch64-sve-vector-multiply.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE vector arithmetic and the unallocated neighbor in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "pmul z11.b, z25.b, z4.b",
            "sqrdmulh z11.d, z25.d, z4.d",
            "sqrdmlsh z11.s, z25.s, z4.s",
            "sdot z11.d, z25.h, z4.h",
            "sdot z11.s, z25.h, z4.h",
            "usdot z11.s, z25.b, z4.b",
            "bfdot z11.s, z25.h, z4.h",
            "cdot z11.d, z25.h, z4.h, #270",
            "cmla z11.h, z25.h, z4.h, #90",
            "sqrdcmlah z11.d, z25.d, z4.d, #180",
            "bfmlalb z11.s, z25.h, z4.h",
            "bfmlslt z11.s, z25.h, z4.h",
        ].every((instruction) => viewport.includes(instruction))
            && /00800064 +#UNK/.test(viewport);
    });
    await runNamed("navigate.goto", '{"offset":60}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000034");
    assert.deepEqual(await readFile(vectorMultiplyFixture), vectorMultiplyBytes);
    console.log("PASS: Chromium decoded SVE vector multiply and dot products and found the following branch.");

    const sveArithmeticFixture = join(directory, "aarch64-sve-arithmetic.bin");
    const sveArithmeticBytes = Buffer.from(
        "FFFFE0251FE063251FF064251FD0A825FFDFA9251FD030258BD840458BDC8145"
        + "2B8324642B8724642B8BA4642B9B24641FE02025020000141F2003D51F2003D5",
        "hex",
    );
    await writeFile(sveArithmeticFixture, sveArithmeticBytes);
    await selectFile("#file", sveArithmeticFixture);
    await poll("the AArch64 SVE arithmetic fixture", async () =>
        (await text("#filename")) === "aarch64-sve-arithmetic.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("SVE integer and floating-point arithmetic and the reserved shift in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "add z31.d, z31.d, #65280",
            "subr z31.h, z31.h, #0, lsl #8",
            "sqadd z31.h, z31.h, #32768",
            "smax z31.s, z31.s, #-128",
            "umax z31.s, z31.s, #255",
            "mul z31.b, z31.b, #-128",
            "cadd z11.h, z11.h, z4.h, #90",
            "sqcadd z11.s, z11.s, z4.s, #270",
            "fdot z11.s, z25.h, z4.h",
            "fdot z11.h, z25.b, z4.b",
            "fmlalb z11.h, z25.b, z4.b",
            "fmlallbt z11.s, z25.b, z4.b",
            "reserved shift for SVE byte arithmetic",
        ].every((instruction) => viewport.includes(instruction));
    });
    await runNamed("navigate.goto", '{"offset":60}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000034");
    assert.deepEqual(await readFile(sveArithmeticFixture), sveArithmeticBytes);
    console.log("PASS: Chromium decoded SVE immediate, complex, and FP8 arithmetic and kept F6 aligned.");

    const lookupFixture = join(directory, "aarch64-vector-lookup.bin");
    const lookupBytes = Buffer.from(
        "FF735F4EFFB7FF45FFBFFF45FFBBFF4540A024451FDFE745409C24451F9F67454094844E0000404E",
        "hex",
    );
    await writeFile(lookupFixture, lookupBytes);
    await selectFile("#file", lookupFixture);
    await poll("the AArch64 vector lookup fixture", async () =>
        (await text("#filename")) === "aarch64-vector-lookup.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 vector lookup, match, and histogram instructions in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "luti4 v31.8h, {v31.8h, v0.8h}, v31[3]",
            "luti4 z31.h, {z31.h, z0.h}, z31[3]",
            "luti4 z31.h, {z31.h}, z31[3]",
            "luti2 z31.h, {z31.h}, z31[7]",
            "histseg z0.b, z2.b, z4.b",
            "histcnt z31.d, p7/z, z24.d, z7.d",
            "match p0.b, p7/z, z2.b, z4.b",
            "nmatch p15.h, p7/z, z24.h, z7.h",
            "sdot v0.4s, v2.16b, v4.16b",
            "reserved Advanced SIMD LUTI4 segment selector",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(lookupFixture), lookupBytes);
    console.log("PASS: Chromium decoded Advanced SIMD and SVE vector tables and adjacent SVE2 instructions.");

    const orderedFixture = join(directory, "aarch64-ordered-memory.bin");
    const orderedBytes = Buffer.from("FE33F319FE0B5FD9FE0B1FD9FFFBCF1DFF87414D5F102119", "hex");
    await writeFile(orderedFixture, orderedBytes);
    await selectFile("#file", orderedFixture);
    await poll("the ordered-memory fixture", async () => (await text("#filename")) === "aarch64-ordered-memory.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 LSE128 and RCpc3 in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "ldsetpal x30, x19, [sp]",
            "ldiapp x30, xzr, [sp], #16",
            "stilp x30, xzr, [sp, #-16]!",
            "ldapur q31, [sp, #255]",
            "ldap1 { v31.d }[1], [sp]",
            "unallocated AArch64 LSE128 data register",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(orderedFixture), orderedBytes);
    console.log("PASS: Chromium decoded AArch64 LSE128 and RCpc3 and displayed the reserved-register diagnostic.");

    const baselineFieldsFixture = join(directory, "aarch64-baseline-fields.bin");
    const baselineFieldsBytes = Buffer.from(
        "A37F0012FF5335EB4305C072A37F431E1FFC599E617C0108E17F1F08610441A9210CC13C", "hex",
    );
    await writeFile(baselineFieldsFixture, baselineFieldsBytes);
    await selectFile("#file", baselineFieldsFixture);
    await poll("the AArch64 baseline fixture", async () =>
        (await text("#filename")) === "aarch64-baseline-fields.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 operand-field validation in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "reserved all-ones AArch64 logical immediate element",
            "cmp sp, w21, uxtw #4",
            "reserved AArch64 move-wide operation or shift",
            "reserved AArch64 scalar fixed-point conversion operand",
            "fcvtzu xzr, d0, #0x1",
            "stxrb w1, w1, [x3] ; constrained-unpredictable register overlap",
            "ldp x1, x1, [x3, #0x10] ; constrained-unpredictable register overlap",
            "stxrb wzr, w1, [sp]",
            "ldr q1, [x1, #0x10]!",
        ].every((instruction) => viewport.includes(instruction))
            && viewport.match(/constrained-unpredictable register overlap/g)?.length === 2;
    });
    assert.deepEqual(await readFile(baselineFieldsFixture), baselineFieldsBytes);
    console.log("PASS: Chromium showed AArch64 operand extensions, reserved fields, and register overlap comments.");

    const scalarRegisterFixture = join(directory, "aarch64-register-fields.bin");
    const scalarRegisterBytes = Buffer.from("A383150AA303550A2000C211BE1BC0DAFF3F1F9ABEEF7C9B", "hex");
    await writeFile(scalarRegisterFixture, scalarRegisterBytes);
    await selectFile("#file", scalarRegisterFixture);
    await poll("the AArch64 scalar register fixture", async () =>
        (await text("#filename")) === "aarch64-register-fields.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 scalar register fields in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "reserved shift in AArch64 32-bit logical register operation",
            "and w3, w29, w21, lsr #0",
            "smax w0, w1, #-128",
            "ctz x30, x29",
            "addpt sp, sp, xzr, lsl #7",
            "msubpt x30, x29, x28, x27",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(scalarRegisterFixture), scalarRegisterBytes);
    console.log("PASS: Chromium decoded CSSC and CPA scalar operands and rejected a reserved W shift.");

    const scalarFpFixture = join(directory, "aarch64-fp-fields.bin");
    const scalarFpBytes = Buffer.from("E123201EA823FF1E8343631EFF43E31EBF43681EFF43E81E1F006A1E1F00FD9E", "hex");
    await writeFile(scalarFpFixture, scalarFpBytes);
    await selectFile("#file", scalarFpFixture);
    await poll("the AArch64 scalar floating-point fixture", async () =>
        (await text("#filename")) === "aarch64-fp-fields.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 scalar floating-point operands in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "scalar floating-point compare opcode",
            "fcmp h29, #0.0",
            "bfcvt h3, s28",
            "reserved AArch64 scalar BFCVT precision",
            "frint32z d31, d29",
            "reserved AArch64 scalar FRINT32/64 precision",
            "fcvtns s31, d0",
            "ucvtf h31, d0",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(scalarFpFixture), scalarFpBytes);
    console.log("PASS: Chromium decoded AArch64 floating-point comparisons and conversions with reserved-field diagnostics.");

    const advsimdFixture = join(directory, "aarch64-advsimd-arrangements.bin");
    const advsimdBytes = Buffer.from("A39F752EA36BA14EA3FB616EA3DFB50EA31FD56E", "hex");
    await writeFile(advsimdFixture, advsimdBytes);
    await selectFile("#file", advsimdFixture);
    await poll("the AArch64 Advanced SIMD arrangement fixture", async () =>
        (await text("#filename")) === "aarch64-advsimd-arrangements.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 Advanced SIMD arrangements in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "reserved AArch64 Advanced SIMD arrangement",
            "bfcvtn2 v3.8h, v29.4s",
            "frint64x v3.2d, v29.2d",
            "famax v3.2s, v29.2s, v21.2s",
            "famin v3.8h, v29.8h, v21.8h",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(advsimdFixture), advsimdBytes);
    console.log("PASS: Chromium decoded Advanced SIMD arrangements and rejected a reserved PMUL size.");

    const advsimdImmediateFixture = join(directory, "aarch64-advsimd-immediates.bin");
    const advsimdImmediateBytes = Buffer.from("03FC000F03FC006FA3A73F4FA3A7404F", "hex");
    await writeFile(advsimdImmediateFixture, advsimdImmediateBytes);
    await selectFile("#file", advsimdImmediateFixture);
    await poll("the AArch64 Advanced SIMD immediates fixture", async () =>
        (await text("#filename")) === "aarch64-advsimd-immediates.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 Advanced SIMD immediates in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "fmov v3.4h, #2.0",
            "reserved AArch64 Advanced SIMD modified immediate",
            "sshll2 v3.2d, v29.4s, #0x1f",
            "reserved AArch64 Advanced SIMD widening shift size",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(advsimdImmediateFixture), advsimdImmediateBytes);
    console.log("PASS: Chromium decoded legal Advanced SIMD immediates and diagnosed reserved selector and size fields.");

    const advsimdMultiplyFixture = join(directory, "aarch64-advsimd-multiply.bin");
    const advsimdMultiplyBytes = Buffer.from("A3F3090FA383892FFF834F2FA383C92FA393290E", "hex");
    await writeFile(advsimdMultiplyFixture, advsimdMultiplyBytes);
    await selectFile("#file", advsimdMultiplyFixture);
    await poll("the AArch64 Advanced SIMD multiply fixture", async () =>
        (await text("#filename")) === "aarch64-advsimd-multiply.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 Advanced SIMD indexed operands in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "sudot v3.2s, v29.8b, v9.4b[0]",
            "fmlal2 v3.2s, v29.2h, v9.h[0]",
            "fmlallbt v31.4s, v31.16b, v7.b[1]",
            "reserved AArch64 Advanced SIMD arrangement",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(advsimdMultiplyFixture), advsimdMultiplyBytes);
    console.log("PASS: Chromium decoded AArch64 indexed dot and multiply forms and rejected reserved arrangements.");

    const lsuiFixture = join(directory, "aarch64-lsui-pairs.bin");
    const lsuiBytes = Buffer.from("E07FA0E9A0FFDFECE07F20ECA07F40E8E30F40E9", "hex");
    await writeFile(lsuiFixture, lsuiBytes);
    await selectFile("#file", lsuiFixture);
    await poll("the AArch64 LSUI pair fixture", async () =>
        (await text("#filename")) === "aarch64-lsui-pairs.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 unprivileged pair operands in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "sttp x0, xzr, [sp, #-0x200]!",
            "ldtp q0, q31, [x29], #0x3f0",
            "sttnp q0, q31, [sp, #-0x400]",
            "ldtnp x0, xzr, [x29]",
            "ldtp x3, x3, [sp] ; constrained-unpredictable register overlap",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(lsuiFixture), lsuiBytes);
    console.log("PASS: Chromium decoded LSUI pairs and exposed a constrained register overlap.");

    const lsuiAtomicFixture = join(directory, "aarch64-lsui-atomics.bin");
    const lsuiAtomicBytes = Buffer.from("FE7F9C49FE039C49FF377E59FF875EC900000089", "hex");
    await writeFile(lsuiAtomicFixture, lsuiAtomicBytes);
    await selectFile("#file", lsuiAtomicFixture);
    await poll("the AArch64 LSUI atomic fixture", async () =>
        (await text("#filename")) === "aarch64-lsui-atomics.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 unprivileged atomics in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "caspt x28, x29, x30, xzr, [sp]",
            "unallocated AArch64 LSUI compare-and-swap fields",
            "sttsetl x30, [sp]",
            "ldatxr xzr, [sp]",
            "sttxr w0, w0, [x0] ; constrained-unpredictable register overlap",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(lsuiAtomicFixture), lsuiAtomicBytes);
    console.log("PASS: Chromium decoded LSUI atomics and diagnosed unallocated and overlapping operands.");

    const mteFixture = join(directory, "aarch64-mte.bin");
    const mteBytes = Buffer.from("FF3FBF91F42382D1FF7FA069BEFE9F68FEF36FD9", "hex");
    await writeFile(mteFixture, mteBytes);
    await selectFile("#file", mteFixture);
    await poll("the memory-tagging fixture", async () =>
        (await text("#filename")) === "aarch64-mte.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 MTE operands in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "addg sp, sp, #1008, #15",
            "subg x20, sp, #32, #8",
            "stgp xzr, xzr, [sp, #-0x400]!",
            "stgp x30, xzr, [x21], #0x3f0",
            "ldg x30, [sp, #0xff0]",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(mteFixture), mteBytes);
    console.log("PASS: Chromium decoded AArch64 tag and pointer arithmetic and pair writeback.");

    const cryptoFixture = join(directory, "aarch64-crypto.bin");
    const cryptoBytes = Buffer.from("DF837DCE2080C1CEDFE322451CEE3745FEFF3F45DFF73D45", "hex");
    await writeFile(cryptoFixture, cryptoBytes);
    await selectFile("#file", cryptoFixture);
    await poll("the AArch64 crypto fixture", async () =>
        (await text("#filename")) === "aarch64-crypto.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 crypto family and fixed-bit rejection in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "sha512h q31, q30, v29.2d",
            "aese z31.b, z31.b, z30.b",
            "aesdimc { z28.b - z31.b }, { z28.b - z31.b }, z16.q[2]",
            "pmlal { z30.q, z31.q }, z31.d, z31.d",
            "rax1 z31.d, z30.d, z29.d",
        ].every((instruction) => viewport.includes(instruction))
            && /2080C1CE +#UNK/.test(viewport);
    });
    assert.deepEqual(await readFile(cryptoFixture), cryptoBytes);
    console.log("PASS: Chromium decoded Advanced SIMD and SVE crypto and rejected a fixed-bit neighbor.");

    const authFixture = join(directory, "arm64e-auth.bin");
    const authBytes = Buffer.from("7F2303D51F093FD6FF0F5FD61F0080F33F002055FE97C1DA", "hex");
    await writeFile(authFixture, authBytes);
    await selectFile("#file", authFixture);
    await poll("the arm64e fixture", async () => (await text("#filename")) === "arm64e-auth.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("arm64e authentication in WASM", async () => {
        const viewport = await text("#viewport");
        return [
            "pacibsp",
            "blraaz x8",
            "retab",
            "autiasppc 0xc",
            "retabsppc 0xc",
            "autibsppcr xzr",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(authFixture), authBytes);
    console.log("PASS: Chromium decoded arm64e calls, returns, and PAuth_LR modifiers.");

    const shortBranchFixture = join(directory, "aarch64-short-branch.bin");
    const shortBranchBytes = Buffer.from("01000014C0", "hex"); // b #4, first byte of ret
    await writeFile(shortBranchFixture, shortBranchBytes);
    await selectFile("#file", shortBranchFixture);
    await poll("the short AArch64 branch fixture", async () =>
        (await text("#filename")) === "aarch64-short-branch.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await key("1");
    await waitStatus("AArch64 code destination");
    await waitPosition("0000000000000000");
    await goto("4");
    assert.deepEqual(await readFile(shortBranchFixture), shortBranchBytes);
    console.log("PASS: Chromium refused an incomplete AArch64 branch target and allowed Goto to its raw bytes.");

    const compareBranchFixture = join(directory, "aarch64-compare-branch.bin");
    // CBGT W3, #63, #12; reserved condition; CBHNE W3, WZR, #4; RET.
    const compareBranchBytes = Buffer.from("63801F754000807423C0FF74C0035FD6", "hex");
    await writeFile(compareBranchFixture, compareBranchBytes);
    await selectFile("#file", compareBranchFixture);
    await poll("the AArch64 compare-and-branch fixture", async () =>
        (await text("#filename")) === "aarch64-compare-branch.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await poll("AArch64 compare-and-branch operands", async () => {
        const viewport = await text("#viewport");
        return viewport.includes("cbgt w3, #0x3f, 0xc") &&
            viewport.includes("cbhne w3, wzr, 0xc") &&
            viewport.includes("reserved AArch64 compare-and-branch condition");
    });
    await key("1");
    await waitPosition("000000000000000C");
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000000");
    await key("F6", true);
    await waitPosition("0000000000000008");
    assert.deepEqual(await readFile(compareBranchFixture), compareBranchBytes);
    console.log("PASS: Chromium followed AArch64 compare-and-branch and skipped a reserved F6 candidate.");

    const neonArm = join(directory, "arm-neon.bin");
    const neonArmBytes = Buffer.from("020801F2540C12F2440C02F3", "hex");
    await writeFile(neonArm, neonArmBytes);
    await selectFile("#file", neonArm);
    await poll("A32 NEON fixture", async () => (await text("#filename")) === "arm-neon.bin");
    await runNamed("analysis.set-architecture", '{"mode":"arm"}');
    await mode("Decode");
    await poll("A32 Advanced SIMD", async () => {
        const viewport = await decodeRows();
        return ["vadd.i8 d0,d1,d2", "vfma.f16 q0,q1,q2", "sha256h.32 q0,q1,q2"]
            .every((row) => viewport.includes(row));
    });
    await runNamed("analysis.set-arm-revision", '{"revision":"armv6t2"}');
    await poll("A32 NEON revision limit", async () =>
        (await text("#viewport")).includes("requires ARMv7"));
    assert.deepEqual(await readFile(neonArm), neonArmBytes);

    const neonThumb = join(directory, "thumb-neon-it.bin");
    const neonThumbBytes = Buffer.from("0CBF01EF020802EF54010920", "hex");
    await writeFile(neonThumb, neonThumbBytes);
    await selectFile("#file", neonThumb);
    await poll("T32 NEON fixture", async () => (await text("#filename")) === "thumb-neon-it.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await mode("Decode");
    await poll("T32 Advanced SIMD in an IT block", async () => {
        const viewport = await decodeRows();
        return ["vaddeq.i8 d0,d1,d2", "vandne q0,q1,q2", "movs r0,#9"]
            .every((row) => viewport.includes(row));
    });
    assert.deepEqual(await readFile(neonThumb), neonThumbBytes);
    console.log("PASS: Chromium decoded A32 and T32 Advanced SIMD, including Thumb IT and ARMv6T2 rejection.");

    const structureArm = join(directory, "arm-neon-structures.bin");
    const structureArmBytes = Buffer.from("42E86DF48DA526F4ED0A04F4", "hex");
    await writeFile(structureArm, structureArmBytes);
    await selectFile("#file", structureArm);
    await poll("A32 structure fixture", async () =>
        (await text("#filename")) === "arm-neon-structures.bin");
    await runNamed("analysis.set-architecture", '{"mode":"arm"}');
    await mode("Decode");
    await poll("A32 Advanced SIMD structure transfers", async () => {
        const viewport = await decodeRows();
        return [
            "vld2.16 {d30,d31},[sp],r2",
            "vld3.32 {d10,d12,d14},[r6]!",
            "vst1.64 {d0,d1},[r4:128]!",
        ].every((row) => viewport.includes(row));
    });
    assert.deepEqual(await readFile(structureArm), structureArmBytes);

    const structureThumb = join(directory, "thumb-neon-structures-be32.bin");
    const structureThumbBytes = Buffer.from("BF0CF9E78FDDF98585D62009", "hex");
    await writeFile(structureThumb, structureThumbBytes);
    await selectFile("#file", structureThumb);
    await poll("T32 BE32 structure fixture", async () =>
        (await text("#filename")) === "thumb-neon-structures-be32.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await runNamed("analysis.set-endian", '{"order":"big"}');
    await mode("Decode");
    await poll("T32 BE32 Advanced SIMD structure transfers in IT", async () => {
        const viewport = await decodeRows();
        return [
            "vld4eq.32 {d24[],d25[],d26[],d27[]},[r7:128]!",
            "vst2ne.16 {d8[3],d9[3]},[r5:32],r6",
            "movs r0,#9",
        ].every((row) => viewport.includes(row));
    });
    assert.deepEqual(await readFile(structureThumb), structureThumbBytes);
    console.log("PASS: Chromium decoded A32 and BE32 T32 Advanced SIMD structure, lane, and replicate transfers.");

    const miscArm = join(directory, "arm-neon-misc.bin");
    const miscArmBytes = Buffer.from("6E06F6F32FE3F2F32E03F0F3", "hex");
    await writeFile(miscArm, miscArmBytes);
    await selectFile("#file", miscArm);
    await poll("A32 two-register NEON fixture", async () =>
        (await text("#filename")) === "arm-neon-misc.bin");
    await runNamed("analysis.set-architecture", '{"mode":"arm"}');
    await mode("Decode");
    await poll("A32 two-register Advanced SIMD", async () => {
        const viewport = await decodeRows();
        return ["vcvt.bf16.f32 d16,q15", "vshll.i8 q15,d31,#8", "aese.8 q8,q15"]
            .every((row) => viewport.includes(row));
    });
    assert.deepEqual(await readFile(miscArm), miscArmBytes);

    const miscThumb = join(directory, "thumb-neon-misc-be32.bin");
    const miscThumbBytes = Buffer.from("BF0CFFF00062FFB602222009BF08FF020C442109", "hex");
    await writeFile(miscThumb, miscThumbBytes);
    await selectFile("#file", miscThumb);
    await poll("T32 two-register NEON fixture", async () =>
        (await text("#filename")) === "thumb-neon-misc-be32.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await runNamed("analysis.set-endian", '{"order":"big"}');
    await mode("Decode");
    await poll("T32 two-register SIMD and forbidden SHA in IT", async () => {
        const viewport = await decodeRows();
        return [
            "vrev64eq.8 q8,q9",
            "vmovnne.i32 d0,q9",
            "not permitted in a Thumb IT block",
            "movs r1,#9",
        ].every((row) => viewport.includes(row));
    });
    assert.deepEqual(await readFile(miscThumb), miscThumbBytes);
    console.log("PASS: Chromium decoded NEON narrowing, widening and BF16, and rejected SHA inside Thumb IT.");

    const immediateArm = join(directory, "arm-neon-immediates.bin");
    const immediateArmBytes = Buffer.from("7A0EC2F3500FC7F2", "hex");
    await writeFile(immediateArm, immediateArmBytes);
    await selectFile("#file", immediateArm);
    await poll("A32 NEON immediate fixture", async () =>
        (await text("#filename")) === "arm-neon-immediates.bin");
    await runNamed("analysis.set-architecture", '{"mode":"arm"}');
    await mode("Decode");
    await poll("A32 Advanced SIMD modified immediates", async () => {
        const viewport = await decodeRows();
        return ["vmov.i64 q8,#0FF00FF00FF00FF00", "vmov.f32 q8,#1.0"]
            .every((row) => viewport.includes(row));
    });
    assert.deepEqual(await readFile(immediateArm), immediateArmBytes);

    const immediateThumb = join(directory, "thumb-neon-immediates-be32.bin");
    const immediateThumbBytes = Buffer.from("BF0CEFC000F2FFF00D722009", "hex");
    await writeFile(immediateThumb, immediateThumbBytes);
    await selectFile("#file", immediateThumb);
    await poll("T32 NEON immediate fixture", async () =>
        (await text("#filename")) === "thumb-neon-immediates-be32.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await runNamed("analysis.set-endian", '{"order":"big"}');
    await mode("Decode");
    await poll("T32 Advanced SIMD immediate shifts and fixed-point conversion in IT", async () => {
        const viewport = await decodeRows();
        return ["vshreq.s64 q8,q9,#040", "vcvtne.u16.f16 q8,q9,#010", "movs r0,#9"]
            .every((row) => viewport.includes(row));
    });
    assert.deepEqual(await readFile(immediateThumb), immediateThumbBytes);
    console.log("PASS: Chromium decoded NEON modified immediates, shifts and fixed-point conversions.");

    const mixedArm = join(directory, "arm-neon-mixed.bin");
    const mixedArmBytes = Buffer.from("AE01D8F3AE0EE8F2AFFBFCF3", "hex");
    await writeFile(mixedArm, mixedArmBytes);
    await selectFile("#file", mixedArm);
    await poll("A32 mixed-width NEON fixture", async () =>
        (await text("#filename")) === "arm-neon-mixed.bin");
    await runNamed("analysis.set-architecture", '{"mode":"arm"}');
    await mode("Decode");
    await poll("A32 mixed-width arithmetic and register tables", async () => {
        const viewport = await decodeRows();
        return [
            "vaddw.u16 q8,q12,d30",
            "vmull.p64 q8,d24,d30",
            "vtbl.8 d31,{d28,d29,d30,d31},d31",
        ].every((row) => viewport.includes(row));
    });
    assert.deepEqual(await readFile(mixedArm), mixedArmBytes);

    const mixedThumb = join(directory, "thumb-neon-permute-be32.bin");
    const mixedThumbBytes = Buffer.from("BF0CFFD801AEEFE802EEBF0CEFF808EEFFFE0C6EBF08EFE80EAE2009", "hex");
    await writeFile(mixedThumb, mixedThumbBytes);
    await selectFile("#file", mixedThumb);
    await poll("T32 lane and permutation fixture", async () =>
        (await text("#filename")) === "thumb-neon-permute-be32.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await runNamed("analysis.set-endian", '{"order":"big"}');
    await mode("Decode");
    await poll("T32 lane decode, permitted IT and forbidden polynomial multiply", async () => {
        const viewport = await decodeRows();
        return [
            "vaddweq.u16 q8,q12,d30",
            "vmlalne.s32 q8,d24,d14[1]",
            "vexteq.64 q8,q12,q15,#1",
            "vdupne.16 q8,d30[3]",
            "not permitted in a Thumb IT block",
            "movs r0,#9",
        ].every((row) => viewport.includes(row));
    });
    assert.deepEqual(await readFile(mixedThumb), mixedThumbBytes);
    console.log("PASS: Chromium decoded mixed-width NEON, vector lanes and register tables, and checked Thumb IT.");

    const armRegisterTransfer = join(directory, "arm-register-transfer.bin");
    const armRegisterBytes = Buffer.from("F0CB6F1E3F2B43EC10FAF1EE", "hex");
    await writeFile(armRegisterTransfer, armRegisterBytes);
    await selectFile("#file", armRegisterTransfer);
    await poll("A32 core-register transfer fixture", async () =>
        (await text("#filename")) === "arm-register-transfer.bin");
    await runNamed("analysis.set-architecture", '{"mode":"arm"}');
    await mode("Decode");
    await poll("A32 conditional lane, pair, and flag transfers", async () => {
        const viewport = await decodeRows();
        return [
            "vmovne.8 d31[7],r12",
            "vmov d31,r2,r3",
            "vmrs apsr_nzcv,fpscr",
        ].every((row) => viewport.includes(row));
    });
    assert.deepEqual(await readFile(armRegisterTransfer), armRegisterBytes);

    const thumbRegisterTransfer = join(directory, "thumb-register-transfer-be32.bin");
    const thumbRegisterBytes = Buffer.from("BF0CEE6FCBF0EE8FCBB0BF08EE0009102009", "hex");
    await writeFile(thumbRegisterTransfer, thumbRegisterBytes);
    await selectFile("#file", thumbRegisterTransfer);
    await poll("T32 core-register transfer fixture", async () =>
        (await text("#filename")) === "thumb-register-transfer-be32.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await runNamed("analysis.set-endian", '{"order":"big"}');
    await mode("Decode");
    await poll("T32 register moves with permitted and forbidden IT conditions", async () => {
        const viewport = await decodeRows();
        return [
            "vmoveq.8 d31[7],r12",
            "vdupne.16 d31,r12",
            "not permitted in a Thumb IT block",
            "movs r0,#9",
        ].every((row) => viewport.includes(row));
    });
    assert.deepEqual(await readFile(thumbRegisterTransfer), thumbRegisterBytes);
    console.log("PASS: Chromium decoded ARM register transfers and preserved Thumb IT boundaries.");

    const armFixture = join(directory, "arm-literal.bin");
    const armBytes = Buffer.alloc(0x28);
    // LLVM MC ldr pc,[pc,#8], with a Thumb address in the literal slot.
    armBytes.writeUInt32LE(0xe59ff008, 0);
    armBytes.writeUInt32LE(0x21, 0x10);
    armBytes.writeUInt16LE(0xbf00, 0x20);
    await writeFile(armFixture, armBytes);
    await selectFile("#file", armFixture);
    await poll("the ARM fixture", async () => (await text("#filename")) === "arm-literal.bin");
    await runNamed("analysis.set-architecture", '{"mode":"arm"}');
    await mode("Decode");
    await runNamed("navigate.open-branch-slot", '{"index":1}');
    await waitPosition("0000000000000010");
    await poll("the literal pointer slot in Hex", async () => (await text("#position")).includes(" Hex "));
    await key("Backspace");
    await waitPosition("0000000000000000");
    // Key 1 opens the slot and key 2 follows the destination, as in HIEW.
    await key("2");
    await waitPosition("0000000000000020");
    await poll("the Thumb destination", async () => (await text("#viewport")).includes("nop"));
    await key("Backspace");
    await waitPosition("0000000000000000");
    await poll("the restored ARM source", async () => (await text("#viewport")).includes("ldr"));
    await runNamed("navigate.goto", '{"offset":32}');
    await key("F6");
    await waitPosition("0000000000000000");
    await poll("the ARM source of the Thumb target", async () => (await text("#viewport")).includes("ldr"));
    assert.deepEqual(await readFile(armFixture), armBytes);
    console.log("PASS: Chromium found the ARM instruction referring to a Thumb target and kept its separate literal slot.");

    for (const [order, encoded] of [
        ["little", "00E0C04600F0"],
        ["big", "E00046C0F000"],
    ]) {
        const name = `thumb-partial-target-${order}.bin`;
        const partialThumb = join(directory, name);
        const partialThumbBytes = Buffer.from(encoded, "hex");
        await writeFile(partialThumb, partialThumbBytes);
        await selectFile("#file", partialThumb);
        await poll("the Thumb partial-target fixture", async () => (await text("#filename")) === name);
        await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
        await runNamed("analysis.set-endian", JSON.stringify({ order }));
        await mode("Decode");
        await runNamed("navigate.follow-branch", '{"index":1}');
        await waitStatus("Thumb code destination");
        await waitPosition("0000000000000000");
        await dismissPanels();
        await runNamed("navigate.goto", '{"offset":4}');
        await waitPosition("0000000000000004");
        await key("F6");
        await waitStatus("Target not found");
        await waitPosition("0000000000000004");
        assert.deepEqual(await readFile(partialThumb), partialThumbBytes);
    }
    console.log("PASS: Chromium rejected partial 32-bit Thumb targets in branch follow and F6 in both byte orders.");

    for (const [modeName, order, load, crossingSlot, target] of [
        ["arm", "little", "04009FE5", "06F09FE5", "C"],
        ["arm", "big", "E59F0004", "E59FF006", "C"],
        ["thumb", "little", "DFF80430", "DFF80AF0", "8"],
        ["thumb", "big", "F8DF3004", "F8DFF00A", "8"],
    ]) {
        for (const [encoded, crosses] of [[load, false], [crossingSlot, true]]) {
            const name = `raw-${modeName}-${order}-${crosses ? "slot" : "data"}.bin`;
            const fixture = join(directory, name);
            const bytes = Buffer.alloc(24);
            Buffer.from(encoded, "hex").copy(bytes);
            await writeFile(fixture, bytes);
            await selectFile("#file", fixture);
            await poll(name, async () => (await text("#filename")) === name);
            await runNamed("analysis.set-architecture", JSON.stringify({ mode: modeName }));
            await runNamed("analysis.set-endian", JSON.stringify({ order }));
            await runNamed("analysis.set-raw-base", JSON.stringify({
                address: crosses ? "0xfffffff0" : "0x1000",
            }));
            await mode("Decode");
            if (crosses) {
                await runNamed("navigate.open-branch-slot", '{"index":1}');
                await waitStatus("32-bit address space");
                await waitPosition("0000000000000000");
                await dismissPanels();
                await mode("Hex");
                await goto("E");
                await key("F6");
                await waitStatus("Target not found").catch(async (error) => {
                    throw new Error(`${error.message}: ${JSON.stringify(await evaluate(`({
                        title: document.querySelector("#dialog-title").textContent,
                        hidden: document.querySelector("#popup").hidden,
                        status: document.querySelector("#status").textContent,
                        position: document.querySelector("#position").textContent,
                    })`))}`);
                });
                await waitPosition("000000000000000E");
            } else {
                await key("1");
                await waitPosition(target.padStart(16, "0"));
                await poll("the raw data target in Hex", async () =>
                    (await text("#position")).includes(" Hex "));
                await key("Backspace");
                await waitPosition("0000000000000000");
                await poll("the restored Decode source", async () =>
                    (await text("#viewport")).includes("ldr"));
            }
            assert.deepEqual(await readFile(fixture), bytes);
        }
    }
    console.log("PASS: Chromium followed raw ARM and Thumb data and refused slots crossing the 32-bit limit in both byte orders.");

    for (const [order, encoded] of [["little", "FFF7FCBF"], ["big", "F7FFBFFC"]]) {
        const name = `thumb-crossing-source-${order}.bin`;
        const fixture = join(directory, name);
        const bytes = Buffer.alloc(20);
        Buffer.from(encoded, "hex").copy(bytes, 14); // B.W #-8
        await writeFile(fixture, bytes);
        await selectFile("#file", fixture);
        await poll(name, async () => (await text("#filename")) === name);
        await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
        await runNamed("analysis.set-endian", JSON.stringify({ order }));
        await runNamed("analysis.set-raw-base", '{"address":"0xfffffff0"}');
        await mode("Decode");
        await goto("E");
        await poll("the crossing Thumb source row", async () =>
            (await text("#viewport")).includes("instruction crosses the 32-bit address space"));
        await runNamed("navigate.follow-branch", '{"index":1}');
        await waitStatus("no such destination");
        await waitPosition("000000000000000E");
        await dismissPanels();
        await goto("A");
        await key("F6");
        await waitStatus("Target not found");
        await waitPosition("000000000000000A");
        assert.deepEqual(await readFile(fixture), bytes);
    }
    console.log("PASS: Chromium kept a crossing Thumb source visible and withheld its branch in Decode and F6.");

    const thumbPcFixture = join(directory, "thumb-pc-writes.bin");
    // ITT EQ with POP {pc} in its first slot, then IT EQ with a final TBB.
    const thumbPcBytes = Buffer.from("04BF00BD013708BFDFE802F008BF62B60137", "hex");
    await writeFile(thumbPcFixture, thumbPcBytes);
    await selectFile("#file", thumbPcFixture);
    await poll("the Thumb PC fixture", async () => (await text("#filename")) === "thumb-pc-writes.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await mode("Decode");
    await poll("Thumb IT branch restrictions in WASM", async () => {
        const viewport = await decodeRows();
        return [
            "branch before the final instruction of a Thumb IT block",
            "IT? adds r7",
            "tbbeq [pc,r2]",
            "not permitted in a Thumb IT block",
        ].every((instruction) => viewport.includes(instruction));
    });
    await runNamed("navigate.goto", '{"offset":8}');
    await runNamed("navigate.follow-branch", '{"index":1}');
    await waitStatus("requires runtime register state");
    await waitPosition("0000000000000008");
    await dismissPanels();
    assert.deepEqual(await readFile(thumbPcFixture), thumbPcBytes);
    console.log("PASS: Chromium enforced Thumb IT branch restrictions and kept a table branch unresolved.");

    for (const [order, encoded, stored] of [
        ["little", "00E3BF401C", "E3BF"],
        ["big", "00BFE31C40", "BFE3"],
    ]) {
        const name = `thumb-invalid-it-${order}.bin`;
        const fixture = join(directory, name);
        const bytes = Buffer.from(encoded, "hex");
        await writeFile(fixture, bytes);
        await selectFile("#file", fixture);
        await poll(`the ${order}-endian IT fixture`, async () => (await text("#filename")) === name);
        await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
        await runNamed("analysis.set-arm-revision", '{"revision":"armv6t2"}');
        await runNamed("analysis.set-endian", JSON.stringify({ order }));
        await mode("Decode");
        await runNamed("navigate.goto", '{"offset":1}');
        await runNamed("analysis.resynchronize");
        await waitPosition("0000000000000001");
        await poll("invalid IT at an odd offset", async () => {
            const viewport = await decodeRows();
            return [stored, "invalid Thumb IT condition or mask", "IT? adds r0"]
                .every((part) => viewport.includes(part));
        });
        assert.deepEqual(await readFile(fixture), bytes);
    }
    console.log("PASS: Chromium rejected invalid Thumb IT masks after resynchronization in both byte orders.");

    const thumbMultipleFixture = join(directory, "thumb-multiple-system.bin");
    const thumbMultipleBytes = Buffer.from("00B450B659B66AB60CBF80BF0120BDE800C0BDE81080", "hex");
    await writeFile(thumbMultipleFixture, thumbMultipleBytes);
    await selectFile("#file", thumbMultipleFixture);
    await poll("the Thumb transfer and system fixture", async () =>
        (await text("#filename")) === "thumb-multiple-system.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await runNamed("analysis.set-arm-revision", '{"revision":"armv6t2"}');
    await mode("Decode");
    await poll("Thumb register lists, system fields, and historical hints", async () => {
        const viewport = await decodeRows();
        return [
            "empty Thumb multiple transfer register list",
            "setend le",
            "invalid Thumb SETEND fixed bits",
            "invalid Thumb CPS interrupt mask or fixed bits",
            "nopeq",
            "movne r0,#1",
            "invalid wide Thumb multiple transfer operands",
            "pop.w {r4,pc}",
        ].every((instruction) => viewport.includes(instruction));
    });
    assert.deepEqual(await readFile(thumbMultipleFixture), thumbMultipleBytes);
    console.log("PASS: Chromium validated Thumb register lists and system fields and advanced IT over a reserved hint.");

    for (const [order, encoded, rejected, hint] of [
        ["little", "0CBF34BE01200CBFAFF353850120AFF32A80AFF30081", "AFF30081", "AFF32A80"],
        ["big", "BF0CBE342001BF0CF3AF85532001F3AF802AF3AF8100", "F3AF8100", "F3AF802A"],
    ]) {
        const name = `thumb-cps-${order}.bin`;
        const fixture = join(directory, name);
        const bytes = Buffer.from(encoded, "hex");
        await writeFile(fixture, bytes);
        await selectFile("#file", fixture);
        await poll(`the ${order}-endian Thumb system fixture`, async () => (await text("#filename")) === name);
        await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
        await runNamed("analysis.set-endian", JSON.stringify({ order }));
        await runNamed("analysis.set-arm-revision", '{"revision":"armv6t2"}');
        await mode("Decode");
        await poll("Thumb CPS raw bytes, breakpoint, and wide historical hint", async () => {
            const viewport = await decodeRows();
            return [
                "bkpt 034",
                "movne r0,#1",
                "not permitted in a Thumb IT block",
                "IT? movs r0,#1",
                hint,
                "nop.w",
                rejected,
                "invalid CPS destination mode",
            ].every((part) => viewport.includes(part));
        });
        assert.deepEqual(await readFile(fixture), bytes);
    }
    console.log("PASS: Chromium checked Thumb CPS, BKPT, and wide hints in both storage orders.");

    for (const order of ["little", "big"]) {
        const name = `thumb-exclusive-${order}.bin`;
        const fixture = join(directory, name);
        const bytes = Buffer.from("0CBF53E8FF2F46E8035408BF53E8FF2E0120D3E8CF2F", "hex");
        if (order === "big") bytes.swap16();
        await writeFile(fixture, bytes);
        await selectFile("#file", fixture);
        await poll(`the ${order}-endian Thumb exclusive fixture`, async () => (await text("#filename")) === name);
        await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
        await runNamed("analysis.set-endian", JSON.stringify({ order }));
        await runNamed("analysis.set-arm-revision", '{"revision":"armv6t2"}');
        await mode("Decode");
        await poll("exclusive register validation and preserved Thumb instruction boundaries", async () => {
            const viewport = await decodeRows();
            return [
                "ldrexeq r2,[r3,#03FC]",
                "strexne r4,r5,[r6,#0C]",
                order === "little" ? "53E8FF2E" : "E8532EFF",
                "invalid exclusive or ordered transfer fixed bits",
                "IT? movs r0,#1",
                "requires ARMv8",
            ].every((part) => viewport.includes(part));
        });
        await runNamed("analysis.set-arm-revision", '{"revision":null}');
        await poll("exclusive acquire rendered with operands", async () =>
            (await decodeRows()).includes("ldaexb r2,[r3]"));
        assert.deepEqual(await readFile(fixture), bytes);
    }
    console.log("PASS: Chromium preserved Thumb exclusive instruction boundaries and distinguished acquire/release.");

    const thumbExceptionFixture = join(directory, "thumb-exception-return.bin");
    const thumbExceptionBytes = Buffer.from("DEF3008F30E800C030E801C0", "hex");
    await writeFile(thumbExceptionFixture, thumbExceptionBytes);
    await selectFile("#file", thumbExceptionFixture);
    await poll("the Thumb exception-return fixture", async () =>
        (await text("#filename")) === "thumb-exception-return.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await runNamed("analysis.set-arm-revision", '{"revision":"armv6t2"}');
    await mode("Decode");
    await poll("historical Thumb exception returns and reserved RFE fields", async () => {
        const viewport = await decodeRows();
        return ["subs.w pc,lr,#0", "rfedb.w r0!", "invalid Thumb RFE base register or fixed bits"]
            .every((instruction) => viewport.includes(instruction));
    });
    await runNamed("navigate.follow-branch", '{"index":1}');
    await waitStatus("requires runtime register state");
    await waitPosition("0000000000000000");
    await dismissPanels();
    await runNamed("analysis.set-arm-revision", '{"revision":null}');
    await poll("the unrestricted ERET alias", async () => (await text("#viewport")).includes("eret.w"));
    assert.deepEqual(await readFile(thumbExceptionFixture), thumbExceptionBytes);
    console.log("PASS: Chromium decoded the Thumb exception-return alias by profile and kept its target unresolved.");

    const avxLaneFixture = join(directory, "x86-avx-lane-boundary.bin");
    const avxLaneBytes = Buffer.from("C4E36906EB029090C3C4E3FD19D181", "hex");
    await writeFile(avxLaneFixture, avxLaneBytes);
    await selectFile("#file", avxLaneFixture);
    await poll("the AVX lane-control fixture", async () =>
        (await text("#filename")) === "x86-avx-lane-boundary.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await poll("HIEW AVX lane controls in WASM", async () => {
        const viewport = await text("#viewport");
        return ["C4E36906", "#UD(vex.L)", "C4E3FD19D181", "vextractf128"].every((row) =>
            viewport.includes(row));
    });
    await runNamed("navigate.goto", '{"offset":8}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000004");
    assert.deepEqual(await readFile(avxLaneFixture), avxLaneBytes);
    console.log("PASS: Chromium matched HIEW AVX lane-control boundaries and aligned references.");

    const avxMoveFixture = join(directory, "x86-avx-move-boundary.bin");
    const avxMoveBytes = Buffer.from("C5F9508DEB029090C3C4E17D6E9090", "hex");
    await writeFile(avxMoveFixture, avxMoveBytes);
    await selectFile("#file", avxMoveFixture);
    await poll("the AVX move fixture", async () =>
        (await text("#filename")) === "x86-avx-move-boundary.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await poll("HIEW AVX move boundaries in WASM", async () => {
        const viewport = await text("#viewport");
        return ["C5F9508D", "vmovmskpd", "C4E17D6E", "#UD(vex.L)"].every((part) =>
            viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":8}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000004");
    assert.deepEqual(await readFile(avxMoveFixture), avxMoveBytes);
    console.log("PASS: Chromium matched HIEW AVX move boundaries and aligned references.");

    const avxMemoryFixture = join(directory, "x86-avx-memory-boundary.bin");
    const avxMemoryBytes = Buffer.from("C4E2652CEB029090C3C4E2791800C4E2652F10", "hex");
    await writeFile(avxMemoryFixture, avxMemoryBytes);
    await selectFile("#file", avxMemoryFixture);
    await poll("the AVX memory fixture", async () =>
        (await text("#filename")) === "x86-avx-memory-boundary.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await poll("HIEW AVX memory boundaries in WASM", async () => {
        const viewport = await text("#viewport");
        return ["C4E2652C", "#UD(mod)", "vbroadcastss", "vmaskmovpd"].every((part) =>
            viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":8}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000004");
    assert.deepEqual(await readFile(avxMemoryFixture), avxMemoryBytes);
    console.log("PASS: Chromium found the branch after a rejected AVX masked load in aligned F6.");

    const avxArithmeticFixture = join(directory, "x86-avx-arithmetic.bin");
    const avxArithmeticBytes = Buffer.from("C4E26DDCEB029090C3C4E371DFCA1BC5E9FCCB", "hex");
    await writeFile(avxArithmeticFixture, avxArithmeticBytes);
    await selectFile("#file", avxArithmeticFixture);
    await poll("the AVX arithmetic fixture", async () =>
        (await text("#filename")) === "x86-avx-arithmetic.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await poll("HIEW AVX arithmetic boundaries in WASM", async () => {
        const viewport = await decodeRows();
        return ["C4E26DDC", "#UD(vex.L)", "C4E371DFCA1B", "vaeskeygenassist", "vpsubq"]
            .every((part) => viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":8}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000004");
    assert.deepEqual(await readFile(avxArithmeticFixture), avxArithmeticBytes);
    console.log("PASS: Chromium decoded HIEW AVX arithmetic boundaries and found the following reference.");

    const hintFixture = join(directory, "x86-prefetch-and-nop.bin");
    const hintBytes = Buffer.alloc(24, 0x90);
    hintBytes.write("0F187B13", 0, "hex");
    hintBytes.write("F00F187B0A", 8, "hex");
    hintBytes.write("0F0D43EB", 16, "hex");
    hintBytes[23] = 0xc3;
    await writeFile(hintFixture, hintBytes);
    await selectFile("#file", hintFixture);
    await poll("the x86 hint fixture", async () =>
        (await text("#filename")) === "x86-prefetch-and-nop.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await poll("HIEW prefetch and long NOP boundaries", async () => {
        const viewport = await text("#viewport");
        return ["0F187B13", "nop", "F00F18", "#UD(lock)", "0F0D43EB", "prefetch"]
            .every((part) => viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":23}');
    await runNamed("analysis.find-references");
    await waitPosition("000000000000000B");
    assert.deepEqual(await readFile(hintFixture), hintBytes);
    console.log("PASS: Chromium followed the branch after a rejected LOCK-prefixed x86 hint.");

    const laneOperandFixture = join(directory, "x86-lane-operands.bin");
    const laneOperandBytes = Buffer.from("C4E179C54CB3EB029090C3C4E37D149090", "hex");
    await writeFile(laneOperandFixture, laneOperandBytes);
    await selectFile("#file", laneOperandFixture);
    await poll("the x86 lane operand fixture", async () =>
        (await text("#filename")) === "x86-lane-operands.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await poll("HIEW lane operand boundaries in WASM", async () => {
        const viewport = await decodeRows();
        return ["C4E179C54CB3", "vpextrw ecx,xmm4,0B3", "C4E37D14", "#UD(vex.L)"]
            .every((part) => viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":10}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000006");
    assert.deepEqual(await readFile(laneOperandFixture), laneOperandBytes);
    console.log("PASS: Chromium decoded HIEW lane operand boundaries and followed aligned F6.");

    const groupNineFixture = join(directory, "x86-group-nine.bin");
    const groupNineBytes = Buffer.from("0FC7EB029090C3F3660FC7F8", "hex");
    await writeFile(groupNineFixture, groupNineBytes);
    await selectFile("#file", groupNineFixture);
    await poll("the x86 Group 9 fixture", async () =>
        (await text("#filename")) === "x86-group-nine.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await poll("HIEW Group 9 boundaries in WASM", async () => {
        const viewport = await decodeRows();
        return ["0FC7", "#UD", "F3660FC7F8", "rdseed ax"]
            .every((part) => viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":6}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000002");
    assert.deepEqual(await readFile(groupNineFixture), groupNineBytes);
    console.log("PASS: Chromium decoded HIEW Group 9 and found the following branch reference.");

    const shaFixture = join(directory, "x86-sha.bin");
    const shaBytes = Buffer.from("0F38C9EB029090C3F00F3ACCC102", "hex");
    await writeFile(shaFixture, shaBytes);
    await selectFile("#file", shaFixture);
    await poll("the x86 SHA fixture", async () => (await text("#filename")) === "x86-sha.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-16"}');
    await mode("Decode");
    await poll("HIEW SHA boundaries in WASM", async () => {
        const viewport = await text("#viewport");
        return ["0F38C9", "#UD", "F00F3ACC", "#UD(lock)"]
            .every((part) => viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":7}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000003");
    assert.deepEqual(await readFile(shaFixture), shaBytes);
    console.log("PASS: Chromium decoded HIEW SHA boundaries and found the following branch reference.");

    const x86ExtensionFixture = join(directory, "x86-extension-boundaries.bin");
    const x86ExtensionBytes = Buffer.from("F30FAE25EB040000EB0090" + "0F38F6EB02909090" + "48F390", "hex");
    await writeFile(x86ExtensionFixture, x86ExtensionBytes);
    await selectFile("#file", x86ExtensionFixture);
    await poll("the x86 extension fixture", async () =>
        (await text("#filename")) === "x86-extension-boundaries.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await poll("HIEW extension boundaries in WASM", async () => {
        const viewport = await text("#viewport");
        return ["F30FAE25EB040000", "#UD()", "0F38F6", "48F3", "repe"]
            .every((part) => viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":10}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000008");
    await runNamed("navigate.goto", '{"offset":18}');
    await runNamed("analysis.find-references");
    await waitPosition("000000000000000E");
    assert.deepEqual(await readFile(x86ExtensionFixture), x86ExtensionBytes);
    console.log("PASS: Chromium preserved both x86 extension boundaries for aligned branch references.");

    const packedShiftFixture = join(directory, "x86-packed-shifts.bin");
    const packedShiftBytes = Buffer.from("C5EDD1EB0490909090C3660F71D380", "hex");
    await writeFile(packedShiftFixture, packedShiftBytes);
    await selectFile("#file", packedShiftFixture);
    await poll("the x86 packed shift fixture", async () =>
        (await text("#filename")) === "x86-packed-shifts.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await poll("HIEW packed shift boundaries in WASM", async () => {
        const viewport = await decodeRows();
        return ["C5EDD1", "#UD(vex.L)", "660F71D380", "psrlw xmm3,080"]
            .every((part) => viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":9}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000003");
    assert.deepEqual(await readFile(packedShiftFixture), packedShiftBytes);
    console.log("PASS: Chromium decoded HIEW packed shift boundaries and followed aligned F6.");

    const groupTwoFixture = join(directory, "x86-scalar-shifts.bin");
    const groupTwoBytes = Buffer.alloc(0x16, 0x90);
    Buffer.from("C173EB11D1E0D1F0EB0B", "hex").copy(groupTwoBytes);
    groupTwoBytes[0x15] = 0xc3;
    await writeFile(groupTwoFixture, groupTwoBytes);
    await selectFile("#file", groupTwoFixture);
    await poll("the x86 scalar shift fixture", async () =>
        (await text("#filename")) === "x86-scalar-shifts.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-32"}');
    await mode("Decode");
    await poll("HIEW scalar shift names and byte spans", async () => {
        const viewport = await decodeRows();
        return ["C173EB11", "sal d,[ebx][-015],011", "shl eax,1", "sal eax,1"]
            .every((part) => viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":21}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000008");
    assert.deepEqual(await readFile(groupTwoFixture), groupTwoBytes);
    console.log("PASS: Chromium preserved scalar shift aliases and skipped their operands in aligned F6.");

    const avxControlFixture = join(directory, "x86-avx-control.bin");
    const avxControlBytes = Buffer.alloc(0x49, 0x90);
    Buffer.from("C5F8AEEB43909090EB3E", "hex").copy(avxControlBytes);
    Buffer.from("C5F077", "hex").copy(avxControlBytes, 0x10);
    avxControlBytes[0x48] = 0xc3;
    await writeFile(avxControlFixture, avxControlBytes);
    await selectFile("#file", avxControlFixture);
    await poll("the x86 AVX control fixture", async () =>
        (await text("#filename")) === "x86-avx-control.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await poll("AVX control instruction boundaries", async () => {
        const viewport = await text("#viewport");
        return ["C5F8AEEB", "C5F077", "#UD(vex.vvvv)"].every((part) => viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":72}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000008");
    await runNamed("analysis.toggle-reference-alignment");
    await runNamed("navigate.goto", '{"offset":72}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000003");
    assert.deepEqual(await readFile(avxControlFixture), avxControlBytes);
    console.log("PASS: Chromium kept a rejected AVX ModR/M inside its row for aligned F6.");

    const simdMapFixture = join(directory, "x86-sse-map.bin");
    const simdMapBytes = Buffer.from("660F382ACA660F382048200F3817EB03909090C3", "hex");
    await writeFile(simdMapFixture, simdMapBytes);
    await selectFile("#file", simdMapFixture);
    await poll("the x86 legacy SIMD fixture", async () =>
        (await text("#filename")) === "x86-sse-map.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await poll("legacy SIMD register forms and rejection boundaries in WASM", async () => {
        const viewport = await decodeRows();
        return ["660F382ACA", "movntdqa xmm1,xmm2", "pmovsxbw xmm1,[rax][020]", "0F3817", "#UD"]
            .every((part) => viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":19}');
    await runNamed("analysis.find-references");
    await waitPosition("000000000000000E");
    assert.deepEqual(await readFile(simdMapFixture), simdMapBytes);
    console.log("PASS: Chromium decoded legacy SIMD register forms and followed aligned F6.");

    const sse42Fixture = join(directory, "x86-sse42-strings.bin");
    const sse42Bytes = Buffer.from("C4E37560EB029090C3660F3A63D6FF", "hex");
    await writeFile(sse42Fixture, sse42Bytes);
    await selectFile("#file", sse42Fixture);
    await poll("the x86 SSE4.2 string fixture", async () =>
        (await text("#filename")) === "x86-sse42-strings.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await poll("HIEW SSE4.2 string boundaries in WASM", async () => {
        const viewport = await decodeRows();
        return ["C4E37560", "#UD(vex.vvvv)", "660F3A63D6FF", "pcmpistri xmm2,xmm6,-1"]
            .every((part) => viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":8}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000004");
    assert.deepEqual(await readFile(sse42Fixture), sse42Bytes);
    console.log("PASS: Chromium decoded SSE4.2 string boundaries and followed aligned F6.");

    const bitManipulationFixture = join(directory, "x86-bit-manipulation.bin");
    const bitManipulationBytes = Buffer.from("C4E273F7EB029090C3F20FBD90F30FB8C3", "hex");
    await writeFile(bitManipulationFixture, bitManipulationBytes);
    await selectFile("#file", bitManipulationFixture);
    await poll("the x86 bit-manipulation fixture", async () =>
        (await text("#filename")) === "x86-bit-manipulation.bin");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await mode("Decode");
    await poll("HIEW BMI rejection boundaries in WASM", async () => {
        const viewport = await decodeRows();
        return ["C4E273F7", "F20FBD", "#UD", "F30FB8C3", "popcnt eax,ebx"]
            .every((part) => viewport.includes(part));
    });
    await runNamed("navigate.goto", '{"offset":8}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000004");
    assert.deepEqual(await readFile(bitManipulationFixture), bitManipulationBytes);
    console.log("PASS: Chromium decoded BMI rejection and scalar count instructions and followed aligned F6.");

    // Start from an open inspection. The record and payload are physical
    // file spans even for a non-first member whose offsets are slice-local.
    const checkInspectionReturn = async (label, record, size, target) => {
        const hex = (value) => value.toString(16).toUpperCase().padStart(16, "0");
        const prefix = hex(record) + "+" + size.toString(16).toUpperCase() + "  ";
        const selector = 'select[aria-label="Executable records"]';
        const origin = await text("#position");
        const row = await evaluate(`(() => {
            const rows = document.querySelector(${JSON.stringify(selector)});
            rows.selectedIndex = [...rows.options].findIndex((option) =>
                option.textContent.startsWith(${JSON.stringify(prefix)}));
            rows.dispatchEvent(new Event("change"));
            return rows.selectedOptions[0]?.textContent;
        })()`);
        assert(row, `${label} is missing the record at ${prefix}`);
        for (const [action, offset] of [["Go to record", record], ["Go to target", target]]) {
            await clickFormButton(action);
            await waitPosition(hex(offset));
            // Closing the popup leaves its form in the DOM. A hidden row can
            // still match while the worker is processing the return.
            await poll(`${label} closed at ${action}`, () => evaluate('document.querySelector("#popup").hidden'));
            await key("Backspace");
            const restored = await poll(`${label} after ${action}`, () => evaluate(`(() => {
                if (document.querySelector("#popup").hidden ||
                    document.querySelector("#dialog-title").textContent !== "Executable inspection") return false;
                return {
                    position: document.querySelector("#position").textContent,
                    row: document.querySelector(${JSON.stringify(selector)})?.selectedOptions[0]?.textContent,
                };
            })()`));
            assert.deepEqual(restored, { position: origin, row }, `${label} after ${action}`);
        }
    };
    // TEST-006 uses the same three files and expected values as the packaged CLI.
    const hostImages = join(directory, "host-inspection");
    execFileSync("python3", [resolve("build/host_inspection.py"), hostImages], { timeout: 15_000 });
    const nativeReport = await readFile(join(hostImages, "host-inspection.txt"), "utf8");
    const reports = nativeReport.split(/(?=^Format: [^;\n]+$)/m);
    const images = ["pe32", "macho", "elf64"];
    assert.equal(reports.length, images.length);
    for (const [index, name] of images.entries()) {
        const path = join(hostImages, name + ".bin");
        const original = await readFile(path);
        const expected = reports[index];
        const [, format, machine] = expected.match(/^Format: (.+)\nMachine: ([^;]+)/);
        const [, entry] = expected.match(/^Entry: VA ([0-9A-F]{16})$/m);
        const [, offset, bytes] = expected.match(/^([0-9A-F]{16})  ((?:[0-9A-F]{2} ){7}[0-9A-F]{2})/m);
        const fields = [...expected.matchAll(/^  (.+?) = 0x([0-9A-F]+); FO ([0-9A-F]{16})\+(\d+)$/gm)];
        const records = [...expected.matchAll(/^  \[\d+\] (.+?) \| (.+?) \| (.+)\n    Record: FO (\w+\+\w+)$/gm)];
        assert.equal(fields.length, Number(expected.match(/^Fields \((\d+)\)/m)[1]));
        assert.equal(records.length, Number(expected.match(/^Structure records \((\d+)\)/m)[1]));
        await selectFile("#file", path);
        await mode("Hex");
        await clickLabel("F8 Header");
        await poll("the " + name + " header", async () =>
            (await text(".analysis-summary")).includes("entry " + entry));
        assert((await text(".analysis-summary")).startsWith(format + " · " + machine + " · "));
        const options = (label) => evaluate(`Array.from(document.querySelectorAll(
            'select[aria-label="Executable ${label}"] option'), option => option.textContent)`);
        // The CLI prints field lengths in decimal and byte strings without spaces.
        assert.deepEqual(await options("header fields"), fields.map(([, field, value, at, length]) => {
            const size = Number(length).toString(16).toUpperCase();
            const displayed = Number(length) > 8 ? value.match(/../g).join(" ") : value;
            return `${at}+${size}  ${field} = ${displayed}`;
        }));
        assert.deepEqual(await options("records"), records.map(([, kind, status, record, range]) =>
            `${range}  ${record} · ${kind} · ${status}`));
        await clickFormButton("Esc");
        await openGoto();
        await submit("." + entry);
        await waitPosition(offset);
        // Hex separates the four-byte groups with a dash.
        await poll("the " + name + " entry bytes", async () =>
            (await text("#viewport")).replaceAll("-", " ").includes(bytes));
        assert.deepEqual(await readFile(path), original);
    }
    console.log("PASS: TEST-006 matched the native fields, records, entry addresses and bytes for PE32, Mach-O and ELF64.");

    const authRebaseFixture = join(directory, "arm64e-auth-rebase.macho");
    const authRebaseBytes = Buffer.alloc(0x500);
    for (const [at, value] of [
        [0, 0xfeedfacf], [4, 0x0100000c], [8, 2], [12, 2], [16, 2], [20, 88],
        [0x20, 0x19], [0x24, 72], [0x58, 7], [0x5c, 5],
        [0x68, 0x80000034], [0x6c, 16], [0x70, 0x300], [0x74, 64],
        [0x100, 0xd65f03c0], [0x304, 32], [0x320, 1], [0x324, 8], [0x328, 24],
    ]) {
        authRebaseBytes.writeUInt32LE(value, at);
    }
    authRebaseBytes.write("__TEXT", 0x28);
    authRebaseBytes.writeBigUInt64LE(0x100000000n, 0x38);
    authRebaseBytes.writeBigUInt64LE(0x500n, 0x40);
    authRebaseBytes.writeBigUInt64LE(0x500n, 0x50);
    authRebaseBytes.writeBigUInt64LE(0x8001123400000100n, 0x200);
    authRebaseBytes.writeUInt16LE(0x1000, 0x32c);
    authRebaseBytes.writeUInt16LE(12, 0x32e);
    authRebaseBytes.writeUInt16LE(1, 0x33c);
    authRebaseBytes.writeUInt16LE(0x200, 0x33e);
    await writeFile(authRebaseFixture, authRebaseBytes);
    await selectFile("#file", authRebaseFixture);
    await poll("the arm64e rebase fixture", async () =>
        (await text("#filename")) === "arm64e-auth-rebase.macho");
    await mode("Hex");
    await clickLabel("F8 Header");
    await poll("the parsed thin Mach-O inspection", async () =>
        /Mach-O.*AArch64/i.test(await text(".analysis-summary")));
    const thinMachInspection = await evaluate(`(() => ({
        fields: [...document.querySelectorAll('select[aria-label="Executable header fields"] option')]
            .map((option) => option.textContent),
        records: [...document.querySelectorAll('select[aria-label="Executable records"] option')]
            .map((option) => option.textContent),
    }))()`);
    assert(thinMachInspection.fields.some((field) => /cpu|command|flags/i.test(field)));
    assert(thinMachInspection.records.some((record) => /segment|rebase/i.test(record)));
    await checkInspectionReturn("thin Mach-O fixups", 0x70, 8, 0x300);
    await key("Escape");
    await mode("Decode");
    await runNamed("navigate.goto", '{"offset":256}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000200");
    await poll("authenticated rebase slot opens in Hex", async () =>
        (await text("#viewport")).includes("00 01 00 00"));
    await runNamed("navigate.return");
    await waitPosition("0000000000000100");
    assert.deepEqual(await readFile(authRebaseFixture), authRebaseBytes);
    console.log("PASS: Chromium followed an arm64e authenticated rebase reference to its Hex slot.");

    const fatSelectionFixture = join(directory, "member-selection.macho");
    const fatSelectionBytes = Buffer.alloc(0xd00);
    for (const [at, value] of [
        [0, 0xcafebabe], [4, 2],
        [8, 0x01000007], [12, 3], [16, 0x200], [20, 0x500], [24, 9],
        [28, 0x0100000c], [32, 2], [36, 0x800], [40, 0x500], [44, 9],
    ]) {
        fatSelectionBytes.writeUInt32BE(value, at);
    }
    authRebaseBytes.copy(fatSelectionBytes, 0x200);
    fatSelectionBytes.writeUInt32LE(0x01000007, 0x204);
    fatSelectionBytes.writeUInt32LE(3, 0x208);
    fatSelectionBytes.writeUInt32LE(0x000000c3, 0x300);
    authRebaseBytes.copy(fatSelectionBytes, 0x800);
    await writeFile(fatSelectionFixture, fatSelectionBytes);
    await selectFile("#file", fatSelectionFixture);
    await poll("the universal Mach-O fixture", async () =>
        (await text("#filename")) === "member-selection.macho");
    await mode("Hex");
    await clickLabel("F8 Header");
    await poll("the parsed universal Mach-O inspection", async () =>
        (await evaluate('document.querySelector(\'select[aria-label="Universal binary member"]\').options.length')) === 2);
    await evaluate(`(() => {
        const slices = document.querySelector('select[aria-label="Universal binary member"]');
        slices.value = "1";
        slices.dispatchEvent(new Event("change"));
    })()`);
    await poll("the selected AArch64 universal member", async () =>
        /Mach-O.*AArch64/i.test(await text(".analysis-summary")) &&
        (await evaluate('document.querySelector(\'select[aria-label="Universal binary member"]\').value')) === "1");
    assert.match(
        await evaluate('document.querySelector(\'select[aria-label="Universal binary member"] option:checked\').textContent'),
        /0000000000000800\+500/,
    );
    await checkInspectionReturn("second Mach-O member fixups", 0x870, 8, 0xb00);
    await key("Escape");
    await runNamed("analysis.select-slice", '{"index":1}');
    await waitPosition("0000000000000800");
    const memberAddress = '{"address":"0x100000100"}';
    await runNamed("navigate.virtual", memberAddress);
    await waitPosition("0000000000000900");
    await runNamed("navigate.goto", '{"offset":7}');
    await waitPosition("0000000000000007");
    await runNamed("edit.begin");
    await runNamed("edit.write-byte", '{"byte":1}');
    await runNamed("navigate.virtual", memberAddress);
    await waitPosition("0000000000000300");
    await runNamed("edit.undo");
    await runNamed("navigate.virtual", memberAddress);
    await waitPosition("0000000000000900");
    await runNamed("edit.discard");
    assert.deepEqual(await readFile(fatSelectionFixture), fatSelectionBytes);
    console.log("PASS: Chromium followed the available Mach-O member and recovered the preferred member on Undo.");

    await evaluate(`(() => {
        const header = new Uint8Array(40);
        const view = new DataView(header.buffer);
        view.setUint32(0, 0xcafebabf, false);
        view.setUint32(4, 1, false);
        view.setUint32(8, 0x0100000c, false);
        view.setUint32(12, 2, false);
        view.setBigUint64(16, 0x100000000n, false);
        view.setBigUint64(24, 0x500n, false);
        view.setUint32(32, 12, false);
        const member = Uint8Array.from(atob(${JSON.stringify(authRebaseBytes.toString("base64"))}),
            (character) => character.charCodeAt(0));
        const block = new Blob([new Uint8Array(8 * 1024 * 1024)]);
        const farUniversal = new File([
            header,
            block.slice(0, 8 * 1024 * 1024 - header.length),
            ...Array(511).fill(block),
            member,
        ], "far-member.macho");
        const input = document.querySelector("#file");
        const transfer = new DataTransfer();
        transfer.items.add(farUniversal);
        input.files = transfer.files;
        input.dispatchEvent(new Event("change"));
    })()`);
    await poll("the universal Mach-O member above 4 GiB", async () =>
        (await text("#filename")) === "far-member.macho" && (await text("#position")).length > 0);
    await mode("Hex");
    await clickLabel("F8 Header");
    await poll("the parsed universal member above 4 GiB", async () =>
        /Mach-O.*AArch64/i.test(await text(".analysis-summary")));
    assert.match(
        await evaluate('document.querySelector(\'select[aria-label="Universal binary member"] option:checked\').textContent'),
        /0000000100000000\+500/,
    );
    await key("Escape");
    await runNamed("navigate.virtual", '{"address":"0x100000100"}');
    await waitPosition("0000000100000100");
    console.log("PASS: Chromium retained and navigated a universal Mach-O member whose file offset exceeds 4 GiB.");

    const neFarFixture = join(directory, "ne-far-fixup.exe");
    const neFarBytes = Buffer.alloc(0x400);
    neFarBytes.write("MZ", 0);
    neFarBytes.write("NE", 0x80);
    neFarBytes[0x82] = 5;
    neFarBytes[0xb6] = 2;
    for (const [at, value] of [
        [2, 0x80], [4, 1], [8, 4], [0x3c, 0x80],
        [0x94, 4], [0x96, 1], [0x9c, 2], [0xa2, 0x40], [0xb2, 4],
        [0xc0, 0x20], [0xc2, 0x20], [0xc4, 0x100], [0xc6, 0x20],
        [0xc8, 0x30], [0xca, 0x10], [0xce, 0x10],
    ]) {
        neFarBytes.writeUInt16LE(value, at);
    }
    Buffer.from("9AFFFF0000", "hex").copy(neFarBytes, 0x204);
    Buffer.from("01000300050002000400", "hex").copy(neFarBytes, 0x220);
    neFarBytes[0x304] = 0xcb;
    await writeFile(neFarFixture, neFarBytes);
    await selectFile("#file", neFarFixture);
    await poll("the NE far fixup fixture", async () =>
        (await text("#filename")) === "ne-far-fixup.exe");
    await mode("Decode");
    await runNamed("navigate.goto", '{"offset":516}');
    await runNamed("navigate.follow-branch", '{"index":1}');
    await waitPosition("0000000000000304");
    await runNamed("navigate.return");
    await waitPosition("0000000000000204");
    await runNamed("navigate.goto", '{"offset":772}');
    await runNamed("analysis.find-references");
    await waitPosition("0000000000000204");
    await key("F6", true);
    await waitPosition("0000000000000205");
    await poll("NE relocation opens the encoded operand in Hex", async () =>
        (await text("#position")).includes(" Hex "));
    await key("Backspace");
    await waitPosition("0000000000000204");
    assert.deepEqual(await readFile(neFarFixture), neFarBytes);
    console.log("PASS: Chromium followed an NE far branch and found its instruction and relocation separately.");

    const referenceFixture = join(directory, "references.bin");
    const referenceTarget = 0x300;
    const referenceBytes = Buffer.alloc(referenceTarget + 1, 0x90);
    for (let index = 0; index < 65; index++) {
        const offset = index * 5;
        referenceBytes[offset] = 0xe9;
        referenceBytes.writeInt32LE(referenceTarget - offset - 5, offset + 1);
    }
    await writeFile(referenceFixture, referenceBytes);
    await selectFile("#file", referenceFixture);
    await poll("the reference fixture", async () => (await text("#filename")) === "references.bin");
    await mode("Hex");
    await runNamed("analysis.set-architecture", '{"mode":"x86-32"}');
    await goto("300");
    await evaluate(`document.querySelector('#keys [aria-label="F6 DatRef"]').focus()`);
    await clickLabel("F6 DatRef");
    await waitPosition("0000000000000000");
    await poll("F6 reference hit in Decode", async () =>
        (await text("#position")).includes(" Decode "));
    assert.equal(await evaluate(`document.querySelector('#keys [aria-label="F6 Refer"]').disabled`), false);
    await key("F6", true);
    await waitPosition("0000000000000005");
    await mode("Hex");
    await goto("300");
    await runNamed("analysis.reference-list");
    const referenceRows = '#dialog-form select[aria-label="Reference results"]';
    const referenceSummary = "#dialog-form p:nth-of-type(2)";
    const referenceButton = (label) => evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === ${JSON.stringify(label)}).click()`);
    const waitReferencePage = (page) => poll(page, () => evaluate(
        `document.querySelector(${JSON.stringify(referenceSummary)})?.textContent === ${JSON.stringify(page)}`,
    ));
    await waitReferencePage("Page 1 · 64 hits · More results");
    assert.match(await text("#dialog-form"), /Decode forward from scope start/);
    await referenceButton("Next page");
    await waitReferencePage("Page 2 · 1 hit · End of results");
    assert.match(await text(referenceRows), /0000000000000140.*Branch.*E9BB010000/);
    await referenceButton("Go to source");
    await waitPosition("0000000000000140");
    await key("Backspace");
    await waitPosition("0000000000000300");
    await waitReferencePage("Page 2 · 1 hit · End of results");
    await referenceButton("Previous page");
    await waitReferencePage("Page 1 · 64 hits · More results");
    await referenceButton("Close");
    await poll("closed reference results", () => evaluate('document.querySelector("#popup").hidden'));
    assert.deepEqual(await readFile(referenceFixture), referenceBytes);
    console.log("PASS: Chromium paged typed references and restored the page and cursor on return.");

    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 64 hits · More results");
    await referenceButton("Go to source");
    await waitPosition("0000000000000000");
    await runNamed("analysis.set-architecture", '{"mode":"x86-16"}');
    await runNamed("analysis.set-architecture", '{"mode":"x86-32"}');
    await key("Backspace");
    await waitPosition("0000000000000300");
    await poll("stale reference results stay closed", () => evaluate('document.querySelector("#popup").hidden'));
    console.log("PASS: Chromium discarded the reference page after a decoder profile round trip.");

    const opaquePoolFixture = join(directory, "opaque-chained-pool.macho");
    const opaquePoolBytes = Buffer.from(authRebaseBytes);
    for (const [offset, value] of [
        [0x74, 84], [0x308, 64], [0x30c, 68], [0x310, 1], [0x314, 1], [0x318, 1],
    ]) {
        opaquePoolBytes.writeUInt32LE(value, offset);
    }
    opaquePoolBytes.writeUInt16LE(6, 0x32e);
    opaquePoolBytes.writeBigUInt64LE(0x8010000000000000n, 0x200);
    opaquePoolBytes.writeBigUInt64LE(0x100n, 0x208);
    Buffer.from("789c8b2f492c4a4f2d6100000e5f02e7", "hex").copy(opaquePoolBytes, 0x344);
    await writeFile(opaquePoolFixture, opaquePoolBytes);
    await selectFile("#file", opaquePoolFixture);
    await poll("the Mach-O opaque symbol pool", async () =>
        (await text("#filename")) === "opaque-chained-pool.macho");
    await mode("Hex");
    await goto("100");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text(referenceRows), /0000000000000208.*0001000000000000/);
    await referenceButton("Go to source");
    await waitPosition("0000000000000208");
    await key("Backspace");
    await waitPosition("0000000000000100");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    await referenceButton("Close");
    assert.deepEqual(await readFile(opaquePoolFixture), opaquePoolBytes);
    console.log("PASS: Chromium followed a checked Mach-O rebase next to a bind with an unreadable name.");

    const segmentedFixture = join(directory, "arm64e-segmented.macho");
    const segmentedBytes = Buffer.from(authRebaseBytes);
    segmentedBytes.writeUInt16LE(14, 0x32e);
    segmentedBytes.writeBigUInt64LE(0x0018000000000100n, 0x200);
    segmentedBytes.writeBigUInt64LE(0x8005123400000100n, 0x20c);
    await writeFile(segmentedFixture, segmentedBytes);
    await selectFile("#file", segmentedFixture);
    await poll("the arm64e segmented fixups", async () =>
        (await text("#filename")) === "arm64e-segmented.macho");
    await mode("Hex");
    await goto("100");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 2 hits · End of results");
    assert.match(await text(referenceRows), /0000000000000200.*0001000000001800/);
    assert.match(await text(referenceRows), /000000000000020C.*0001000034120580/);
    await referenceButton("Go to source");
    await waitPosition("0000000000000200");
    await key("Backspace");
    await waitPosition("0000000000000100");
    await waitReferencePage("Page 1 · 2 hits · End of results");
    await referenceButton("Close");
    assert.deepEqual(await readFile(segmentedFixture), segmentedBytes);
    console.log("PASS: Chromium resolved both arm64e segmented rebase slots with a four-byte stride.");

    const threadedFixture = join(directory, "arm64e-threaded.macho");
    const threadedBytes = Buffer.alloc(0x1100);
    authRebaseBytes.copy(threadedBytes);
    const threadedBind = Buffer.from("d00130405f780051907100d100", "hex");
    for (const [at, value] of [
        [8, 2], [16, 3], [20, 192], [0x68, 0x80000022], [0x6c, 48],
        [0x70, 0], [0x74, 0], [0x78, 0x380], [0x7c, threadedBind.length],
        [0x98, 0x19], [0x9c, 72], [0xd0, 3], [0xd4, 3],
    ]) {
        threadedBytes.writeUInt32LE(value, at);
    }
    threadedBytes.write("__DATA", 0xa0);
    threadedBytes.writeBigUInt64LE(0x100001000n, 0xb0);
    threadedBytes.writeBigUInt64LE(0x100n, 0xb8);
    threadedBytes.writeBigUInt64LE(0x1000n, 0xc0);
    threadedBytes.writeBigUInt64LE(0x100n, 0xc8);
    threadedBytes.writeBigUInt64LE(0x4008000000000000n, 0x1000);
    threadedBytes.writeBigUInt64LE(0x8001123400000100n, 0x1008);
    threadedBind.copy(threadedBytes, 0x380);
    await writeFile(threadedFixture, threadedBytes);
    await selectFile("#file", threadedFixture);
    await poll("the arm64e threaded bind fixture", async () =>
        (await text("#filename")) === "arm64e-threaded.macho");
    await mode("Hex");
    await goto("100");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text(referenceRows), /0000000000001008.*0001000034120180/);
    await referenceButton("Go to source");
    await waitPosition("0000000000001008");
    await key("Backspace");
    await waitPosition("0000000000000100");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    await referenceButton("Close");
    assert.deepEqual(await readFile(threadedFixture), threadedBytes);
    console.log("PASS: Chromium followed a legacy arm64e threaded rebase and restored its reference list.");

    const inlineDataFixture = join(directory, "inline-data.macho");
    const inlineData = Buffer.alloc(0x300);
    for (const [at, value] of [
        [0, 0xfeedfacf], [4, 0x0100000c], [12, 2], [16, 2], [20, 168],
        [0x20, 0x19], [0x24, 152], [0x58, 5], [0x5c, 5], [0x60, 1],
        [0x98, 0x140], [0x9c, 2], [0xa8, 0x80000400],
        [0xb8, 0x29], [0xbc, 16], [0xc0, 0x240], [0xc4, 8],
        [0x140, 0x14000002], [0x144, 0x14000001], [0x148, 0xd65f03c0],
        [0x240, 0x144], [0x244, 0x00010004],
    ]) {
        inlineData.writeUInt32LE(value, at);
    }
    inlineData.write("__TEXT", 0x28);
    inlineData.write("__text", 0x68);
    inlineData.write("__TEXT", 0x78);
    inlineData.writeBigUInt64LE(0x100000000n, 0x38);
    inlineData.writeBigUInt64LE(0x300n, 0x40);
    inlineData.writeBigUInt64LE(0x300n, 0x50);
    inlineData.writeBigUInt64LE(0x100000140n, 0x88);
    inlineData.writeBigUInt64LE(0x30n, 0x90);
    await writeFile(inlineDataFixture, inlineData);
    await selectFile("#file", inlineDataFixture);
    await poll("the Mach-O inline data fixture", async () =>
        (await text("#filename")) === "inline-data.macho");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await mode("Decode");
    await goto("140");
    await poll("the stored inline data row", async () =>
        (await text("#viewport")).includes("Mach-O LC_DATA_IN_CODE"));
    await goto("148");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text(referenceRows), /0000000000000140.*Branch.*02000014/);
    await referenceButton("Close");
    await goto("140");
    await searchInstructions("b 100000148");
    await waitStatus("Match at 0000000000000140");
    await key("F7", false, false, true);
    await waitStatus("Target not found");
    await waitPosition("0000000000000140");
    assert.deepEqual(await readFile(inlineDataFixture), inlineData);
    console.log("PASS: Chromium skipped Mach-O inline data in reference and instruction searches.");

    const thumbReference = join(directory, "thumb-reference.bin");
    const thumbReferenceBytes = Buffer.alloc(0x48);
    for (let offset = 0; offset < 0x40; offset += 2) {
        thumbReferenceBytes.writeUInt16LE(0xbf00, offset);
    }
    Buffer.from("08BF00E000BF00BF", "hex").copy(thumbReferenceBytes, 0x40);
    await writeFile(thumbReference, thumbReferenceBytes);
    await selectFile("#file", thumbReference);
    await poll("the Thumb reference fixture", async () => (await text("#filename")) === "thumb-reference.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await mode("Hex");
    await goto("46");
    await clickLabel("F6 DatRef");
    await waitPosition("0000000000000042");
    await poll("the Thumb condition after F6", async () => (await text("#viewport")).includes("beq"));
    await runNamed("analysis.set-architecture", '{"mode":"arm"}');
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await mode("Hex");
    await goto("46");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text(referenceRows), /0000000000000042.*Branch.*00E0/);
    await referenceButton("Go to source");
    await waitPosition("0000000000000042");
    await poll("the Thumb condition after following a reference row", async () => (await text("#viewport")).includes("beq"));
    await key("Backspace");
    await waitPosition("0000000000000046");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    await referenceButton("Close");
    console.log("PASS: Chromium retained Thumb IT conditions through F6 and reference-list navigation.");

    const thumbPlainImmediate = join(directory, "thumb-plain-immediate.bin");
    const thumbPlainImmediateBytes = Buffer.alloc(0x24);
    Buffer.from("0FF21C0D0FF2180F0FF21400", "hex").copy(thumbPlainImmediateBytes);
    await writeFile(thumbPlainImmediate, thumbPlainImmediateBytes);
    await selectFile("#file", thumbPlainImmediate);
    await poll("the Thumb plain immediate fixture", async () =>
        (await text("#filename")) === "thumb-plain-immediate.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await runNamed("analysis.set-arm-revision", '{"revision":null}');
    await mode("Decode");
    await poll("the Thumb PC destination diagnostic", async () =>
        (await text("#viewport")).includes("invalid Thumb plain immediate"));
    await goto("20");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 2 hits · End of results");
    assert.match(await text(referenceRows), /0000000000000000.*0FF21C0D/);
    assert.match(await text(referenceRows), /0000000000000008.*0FF21400/);
    await referenceButton("Close");
    await runNamed("analysis.set-arm-revision", '{"revision":"armv6t2"}');
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text(referenceRows), /0000000000000008.*0FF21400/);
    await referenceButton("Close");
    await runNamed("analysis.set-arm-revision", '{"revision":null}');
    assert.deepEqual(await readFile(thumbPlainImmediate), thumbPlainImmediateBytes);
    console.log("PASS: Chromium listed Thumb ADR sources with their selected revision and rejected a PC destination.");

    const thumbCoprocessor = join(directory, "thumb-coprocessor.bin");
    const thumbCoprocessorBytes = Buffer.from("9FED014F1FED004600BF00BF", "hex");
    await writeFile(thumbCoprocessor, thumbCoprocessorBytes);
    await selectFile("#file", thumbCoprocessor);
    await poll("the Thumb coprocessor fixture", async () =>
        (await text("#filename")) === "thumb-coprocessor.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await runNamed("analysis.set-arm-revision", '{"revision":"armv6t2"}');
    await mode("Decode");
    await poll("the reserved CP15 operation and negative-zero CP6 literal", async () => {
        const viewport = await decodeRows();
        return viewport.includes("undefined CP15 operation") &&
            viewport.includes("ldc p6,c4,[000000008]");
    });
    await goto("8");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text(referenceRows), /0000000000000004.*1FED0046/);
    await referenceButton("Go to source");
    await waitPosition("0000000000000004");
    await key("Backspace");
    await waitPosition("0000000000000008");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    await referenceButton("Close");
    await runNamed("analysis.set-arm-revision", '{"revision":null}');
    assert.deepEqual(await readFile(thumbCoprocessor), thumbCoprocessorBytes);
    console.log("PASS: Chromium kept the signed zero on the Thumb literal and excluded the reserved CP15 word from F6.");

    const thumbSystemSp = join(directory, "thumb-system-sp.bin");
    const thumbSystemSpBytes = Buffer.from("0CBF0DEE50DF5DEC021F01E000BF00BF00BF", "hex");
    await writeFile(thumbSystemSp, thumbSystemSpBytes);
    await selectFile("#file", thumbSystemSp);
    await poll("the Thumb system SP fixture", async () =>
        (await text("#filename")) === "thumb-system-sp.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await runNamed("analysis.set-arm-revision", '{"revision":"armv6t2"}');
    await mode("Decode");
    await poll("the historical Thumb system register restriction", async () => {
        const viewport = await text("#viewport");
        return viewport.includes("invalid coprocessor transfer register") &&
            viewport.includes("invalid coprocessor transfer register pair");
    });
    await runNamed("analysis.set-arm-revision", '{"revision":null}');
    await poll("the Armv8-A Thumb system SP operands", async () => {
        const viewport = await decodeRows();
        return viewport.includes("mcreq p15,0,sp,c13,c0,2") &&
            viewport.includes("mrrcne p15,0,r1,sp,c2");
    });
    await goto("10");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text(referenceRows), /000000000000000A.*01E0/);
    await referenceButton("Go to source");
    await waitPosition("000000000000000A");
    await key("Backspace");
    await waitPosition("0000000000000010");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    await referenceButton("Close");
    assert.deepEqual(await readFile(thumbSystemSp), thumbSystemSpBytes);
    console.log("PASS: Chromium enforced historical T32 system-register limits and accepted Armv8-A SP operands without losing F6 state.");

    const armBitFields = join(directory, "arm-bit-fields.bin");
    const armBitFieldBytes = Buffer.from("132EDF17DCFE0FE35320FFE7000000EA0000A0E10000A0E1", "hex");
    await writeFile(armBitFields, armBitFieldBytes);
    await selectFile("#file", armBitFields);
    await poll("the A32 bit-field fixture", async () =>
        (await text("#filename")) === "arm-bit-fields.bin");
    await runNamed("analysis.set-architecture", '{"mode":"arm"}');
    await runNamed("analysis.set-arm-revision", '{"revision":"armv6t2"}');
    await mode("Decode");
    await poll("the A32 bit fields and rejected wide move", async () => {
        const viewport = await decodeRows();
        return viewport.includes("bfine r2,r3,#01C,#4") &&
            viewport.includes("PC is invalid as the A32 wide move destination") &&
            viewport.includes("ubfx r2,r3,#0,#020");
    });
    await goto("14");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text(referenceRows), /000000000000000C.*000000EA/);
    await referenceButton("Go to source");
    await waitPosition("000000000000000C");
    await key("Backspace");
    await waitPosition("0000000000000014");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    await referenceButton("Close");
    await runNamed("analysis.set-arm-revision", '{"revision":null}');
    assert.deepEqual(await readFile(armBitFields), armBitFieldBytes);
    console.log("PASS: Chromium decoded ARMv6T2 bit fields and followed the exact branch after a rejected A32 wide move.");

    const thumbSingleTransfer = join(directory, "thumb-single-transfer.bin");
    const thumbSingleBytes = Buffer.from("9FF80CF09FF908F0BFF904F0CFF8042000BF", "hex");
    await writeFile(thumbSingleTransfer, thumbSingleBytes);
    await selectFile("#file", thumbSingleTransfer);
    await poll("the Thumb single-transfer fixture", async () =>
        (await text("#filename")) === "thumb-single-transfer.bin");
    await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
    await mode("Decode");
    await poll("the invalid Thumb store base", async () =>
        (await text("#viewport")).includes("PC is not a base register"));
    await goto("10");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 2 hits · End of results");
    assert.match(await text(referenceRows), /0000000000000000.*9FF80CF0/);
    assert.match(await text(referenceRows), /0000000000000004.*9FF908F0/);
    await referenceButton("Close");
    await runNamed("analysis.set-arm-revision", '{"revision":"armv6t2"}');
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text(referenceRows), /0000000000000000.*9FF80CF0/);
    await referenceButton("Close");
    await runNamed("analysis.set-arm-revision", '{"revision":null}');
    assert.deepEqual(await readFile(thumbSingleTransfer), thumbSingleBytes);
    console.log("PASS: Chromium found only the Thumb literal prefetches supported by the selected revision.");

    for (const order of ["little", "big"]) {
        const name = `thumb-dual-${order}.bin`;
        const fixture = join(directory, name);
        const bytes = Buffer.alloc(32);
        Buffer.from("DFE90323DFE9022244E90023", "hex").copy(bytes);
        if (order === "big") bytes.swap16();
        await writeFile(fixture, bytes);
        await selectFile("#file", fixture);
        await poll(`the ${order}-endian Thumb dual fixture`, async () => (await text("#filename")) === name);
        await runNamed("analysis.set-architecture", '{"mode":"thumb"}');
        await runNamed("analysis.set-endian", JSON.stringify({ order }));
        await runNamed("analysis.set-arm-revision", '{"revision":"armv6t2"}');
        await mode("Decode");
        await poll("valid, malformed and negative-zero Thumb dual transfers", async () => {
            const viewport = await decodeRows();
            return [
                "ldrd r2,r3,[000000010] --↓1",
                "invalid Thumb dual transfer register pair",
                "strd r2,r3,[r4,#-0]",
            ].every((part) => viewport.includes(part));
        });
        await goto("10");
        await runNamed("analysis.reference-list");
        await waitReferencePage("Page 1 · 1 hit · End of results");
        assert.match(await text(referenceRows),
            order === "little" ? /0000000000000000.*DFE90323/ : /0000000000000000.*E9DF2303/);
        await referenceButton("Go to source");
        await waitPosition("0000000000000000");
        await key("Backspace");
        await waitPosition("0000000000000010");
        await waitReferencePage("Page 1 · 1 hit · End of results");
        await referenceButton("Close");
        assert.deepEqual(await readFile(fixture), bytes);
    }
    console.log("PASS: Chromium preserved Thumb dual transfer spans and followed only the valid literal source.");

    const a32Multiple = join(directory, "a32-multiple.bin");
    const a32MultipleBytes = Buffer.from(
        "1000B3E91800B3E90C00A3E91880F3E9010000EA0000A0E10000A0E10000A0E1", "hex");
    await writeFile(a32Multiple, a32MultipleBytes);
    await selectFile("#file", a32Multiple);
    await poll("the A32 multiple transfer fixture", async () =>
        (await text("#filename")) === "a32-multiple.bin");
    await runNamed("analysis.set-architecture", '{"mode":"arm"}');
    await runNamed("analysis.set-endian", '{"order":"little"}');
    await runNamed("analysis.set-arm-revision", '{"revision":null}');
    await mode("Decode");
    await poll("A32 addressing modes and overlapping writeback diagnostics", async () => {
        const viewport = await decodeRows();
        return [
            "ldmib r3!,{r4}",
            "stmib r3!,{r2,r3}",
            "invalid A32 load-multiple writeback",
        ].every((part) => viewport.includes(part)) &&
            ["1800B3E9", "1880F3E9"].every((bytes) => viewport.includes(bytes));
    });
    await runNamed("analysis.set-arm-revision", '{"revision":"armv6"}');
    await poll("the ARMv6 load and exception return", async () => {
        const viewport = await decodeRows();
        return viewport.includes("ldmib r3!,{r3,r4}") &&
            viewport.includes("ldmib r3!,{r3,r4,pc}^");
    });
    await goto("1C");
    for (const revision of ["armv6", null]) {
        await runNamed("analysis.set-arm-revision", JSON.stringify({ revision }));
        await runNamed("analysis.reference-list");
        await waitReferencePage("Page 1 · 1 hit · End of results");
        assert.match(await text(referenceRows), /0000000000000010.*Branch.*010000EA/);
        await referenceButton("Close");
    }
    assert.deepEqual(await readFile(a32Multiple), a32MultipleBytes);
    console.log("PASS: Chromium rendered A32 increment-before transfers and checked writeback by revision.");

    const a32Preload = join(directory, "a32-preload.bin");
    const a32PreloadBytes = Buffer.alloc(24);
    Buffer.from("08F0DFF404009FE508F090F5", "hex").copy(a32PreloadBytes);
    await writeFile(a32Preload, a32PreloadBytes);
    await selectFile("#file", a32Preload);
    await poll("the A32 preload fixture", async () => (await text("#filename")) === "a32-preload.bin");
    await runNamed("analysis.set-architecture", '{"mode":"arm"}');
    await runNamed("analysis.set-arm-revision", '{"revision":null}');
    await mode("Decode");
    await poll("the named A32 preloads", async () => {
        const rendered = await text("#viewport");
        return rendered.includes("pli") && rendered.includes("pldw");
    });
    await goto("10");
    for (const revision of [null, "armv6", "armv6t2", null]) {
        await runNamed("analysis.set-arm-revision", JSON.stringify({ revision }));
        await runNamed("analysis.reference-list");
        await waitReferencePage(revision ? "Page 1 · 1 hit · End of results" : "Page 1 · 2 hits · End of results");
        const rows = await text(referenceRows);
        assert.match(rows, /0000000000000004.*04009FE5/);
        if (revision) assert.doesNotMatch(rows, /08F0DFF4/);
        else assert.match(rows, /0000000000000000.*08F0DFF4/);
        await referenceButton("Close");
    }
    assert.deepEqual(await readFile(a32Preload), a32PreloadBytes);
    console.log("PASS: Chromium listed A32 PLI references only under the unrestricted profile.");

    const a64Boundary = join(directory, "aarch64-source-boundary.bin");
    const a64BoundaryBytes = Buffer.alloc(24);
    Buffer.from("20000010", "hex").copy(a64BoundaryBytes, 4); // ADR X0, #4
    Buffer.from("C0FFFF50", "hex").copy(a64BoundaryBytes, 14); // ADR X0, #-6
    await writeFile(a64Boundary, a64BoundaryBytes);
    await selectFile("#file", a64Boundary);
    await poll("the AArch64 address boundary fixture", async () =>
        (await text("#filename")) === "aarch64-source-boundary.bin");
    await runNamed("analysis.set-architecture", '{"mode":"aarch64"}');
    await runNamed("analysis.set-raw-base", '{"address":"0xfffffffffffffff0"}');
    await mode("Decode");
    await goto("E");
    await poll("the crossing word and raw suffix", async () => {
        const viewport = await text("#viewport");
        return viewport.includes("instruction crosses the 64-bit address space") &&
            viewport.includes("raw base plus file offset overflows");
    });
    await goto("8");
    await runNamed("analysis.toggle-reference-alignment");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text(referenceRows), /0000000000000004.*20000010/);
    await referenceButton("Close");
    await runNamed("analysis.toggle-reference-alignment");
    assert.deepEqual(await readFile(a64Boundary), a64BoundaryBytes);
    console.log("PASS: Chromium preserved AArch64 bytes at the address limit and retained only the valid F6 source.");

    const comFixture = join(directory, "stub.com");
    const comBytes = Buffer.alloc(32, 0x90);
    comBytes.set(Buffer.from("EB02CCCCB83412C30090909001020304", "hex"));
    comBytes.set(Buffer.from("2EFF261801", "hex"), 0x12);
    comBytes.writeUInt16LE(0x11e, 0x18);
    comBytes[0x1e] = 0xc3;
    await writeFile(comFixture, comBytes);
    await selectFile("#file", comFixture);
    await poll("DOS COM fixture", async () => (await text("#filename")) === "stub.com");
    await runNamed("analysis.set-dos-com", '{"enabled":true}');
    await mode("Decode");
    await runNamed("navigate.entry");
    await waitPosition("0000000000000000");
    await poll("DOS COM entry branch", async () => (await decodeRows()).includes("jmps .000000104 --↓1"));
    await runNamed("navigate.follow-branch", '{"index":1}');
    await waitPosition("0000000000000004");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text(referenceRows), /0000000000000000.*EB02/);
    await referenceButton("Close");
    await goto("12");
    await runNamed("navigate.follow-branch", '{"index":1}');
    await waitPosition("000000000000001E");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text("#dialog-title"), /DOS COM 0000:011E/);
    assert.match(await text(referenceRows), /0000000000000012.*Branch.*2EFF261801/);
    await referenceButton("Close");
    await key("Backspace");
    await waitPosition("0000000000000012");
    await runNamed("navigate.open-branch-slot", '{"index":1}');
    await waitPosition("0000000000000018");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text("#dialog-form"), /CS-relative near and far slots/);
    assert.match(await text(referenceRows), /0000000000000012.*Absolute memory.*2EFF261801/);
    await referenceButton("Close");
    await key("Backspace");
    await waitPosition("0000000000000012");
    await runNamed("navigate.dos", '{"segment":0,"offset":256}');
    await waitPosition("0000000000000000");
    await runNamed("analysis.set-dos-com", '{"enabled":false}');
    await poll("return to raw x86-32", async () => (await decodeRows()).includes("jmps 000000004 --↓1"));
    assert.deepEqual(await readFile(comFixture), comBytes);
    console.log("PASS: Chromium followed DOS COM's direct branch, CS-relative pointer and slot, found their sources, and restored raw Decode.");

    await mode("Hex");
    await runNamed("block.select-file-range", '{"offset":4,"length":3}');
    await waitPosition("0000000000000004");
    await runNamed("block.goto-boundary", '{"boundary":"last"}');
    await waitPosition("0000000000000006");
    console.log("PASS: Chromium marked a checked file range and followed its last byte.");

    const mzFixture = join(directory, "segmented.exe");
    const mzBytes = Buffer.alloc(0x150);
    mzBytes.write("MZ");
    for (const [at, value] of [
        [2, 0x140], [4, 1], [6, 1], [8, 4], [20, 4], [22, 3], [24, 0x1c],
        [0x1c, 7], [0x1e, 3],
    ]) {
        mzBytes.writeUInt16LE(value, at);
    }
    mzBytes.set(Buffer.from("EA04000100", "hex"), 0x74);
    mzBytes.set(Buffer.from("EB02", "hex"), 0x54);
    await writeFile(mzFixture, mzBytes);
    await selectFile("#file", mzFixture);
    await poll("DOS MZ fixture", async () => (await text("#filename")) === "segmented.exe");
    await mode("Decode");
    await runNamed("navigate.dos", '{"segment":1,"offset":4}');
    await runNamed("analysis.reference-list", '{"scope":"region"}');
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text("#popup"), /References to DOS load\+14/);
    assert.match(await text("#popup"), /Region 70\.\.140/);
    assert.match(await text(referenceRows), /0000000000000074.*Branch.*EA04000100/);
    await referenceButton("Go to source");
    await waitPosition("0000000000000074");
    const relocatedDigits = () => evaluate(
        '[...document.querySelectorAll("#viewport .relocated")].map(cell => cell.textContent).join("")');
    assert.equal(await relocatedDigits(), "0100");
    await mode("Hex");
    assert.equal(await relocatedDigits(), "0100");
    await mode("Decode");
    await waitPosition("0000000000000074");
    await key("F8", false, false, true);
    await poll("DOS instruction relocations", async () =>
        (await text("#dialog-title")) === "Instruction relocations @ 00000074");
    assert.match(await text('[aria-label="Relocation records"]'),
        /DOS segment +bytes 00000077–00000078 +record 0000001C/);
    await key("Escape");
    await poll("closed instruction relocations", () => evaluate('document.querySelector("#popup").hidden'));
    await waitPosition("0000000000000074");
    await runNamed("analysis.instruction-relocations");
    await evaluate(`document.querySelector('[aria-label="Relocation records"]').focus()`);
    await key("Enter");
    await waitPosition("000000000000001C");
    await poll("raw relocation record in Hex", async () => (await text("#position")).includes(" Hex "));
    await key("Backspace");
    await waitPosition("0000000000000074");
    await poll("returned to the DOS instruction", async () => (await text("#position")).includes(" Decode "));

    await runNamed("navigate.follow-branch", '{"index":1}');
    await waitPosition("0000000000000054");
    await runNamed("navigate.dos", '{"segment":1,"offset":8}');
    await key("F6");
    await waitPosition("0000000000000054");
    assert.deepEqual(await readFile(mzFixture), mzBytes);
    console.log("PASS: Chromium found a relocated DOS MZ far jump and a near jump in its established code segment.");

    await runNamed("navigate.dos", '{"segment":3,"offset":4}');
    await waitPosition("0000000000000074");
    await key("F3");
    await poll("DOS Code edit", async () => (await text("#position")).includes("EDITMODE"));
    await clickLabel("F2 Asm");
    await poll("DOS far jump assembly input", () => evaluate(
        'document.querySelector("#dialog-form input")?.value.startsWith("jmp")'));
    await cdpKey("Delete", "Delete");
    assert.equal(await evaluate('document.querySelector("#dialog-form input").value'), "");
    await cdpKey("Escape", "Escape");
    await poll("closed cleared assembler", () => evaluate('document.querySelector("#popup").hidden'));
    await clickLabel("F2 Asm");
    await poll("DOS instruction for replacement", () => evaluate(
        'document.querySelector("#dialog-form input")?.value.startsWith("jmp")'));
    for (const letter of "nop") {
        await cdpKey(letter, "Key" + letter.toUpperCase(), 0, letter);
    }
    assert.equal(await evaluate('document.querySelector("#dialog-form input").value'), "nop");
    await previewInstruction();
    await poll("the loader word stays in place", async () =>
        (await text(".assembly-comparison")) === "Before\nEA 04 00 01 00\nAfter\n90 04 00 01 00");
    await clickFormButton("Apply");
    await waitPosition("0000000000000075");
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    const patchedMz = Buffer.from(mzBytes);
    patchedMz[0x74] = 0x90;
    assert.deepEqual(await downloadBytes("segmented.exe.patched", mzBytes.length), patchedMz);
    assert.deepEqual(await readFile(mzFixture), mzBytes);
    await discardEdits();
    await poll("discarded DOS patch", async () => !(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium replaced a relocated DOS jump and kept its trailing bytes and relocation record.");

    const netwareFixture = join(directory, "mapped-references.nlm");
    const netwareBytes = Buffer.alloc(0xe0);
    netwareBytes.write("NetWare Loadable Module\x1a", 0, "ascii");
    netwareBytes[28] = 9;
    netwareBytes.write("PROBE.NLM", 29, "ascii");
    for (const [at, value] of [
        [24, 4], [42, 0xa0], [46, 0x10], [50, 0xc0], [54, 4], [78, 0xd0], [82, 1],
        [0xc0, 8], [0xd0, 0x80000000],
    ]) {
        netwareBytes.writeUInt32LE(value, at);
    }
    netwareBytes.fill(0x90, 0xa0, 0xb0);
    netwareBytes.set(Buffer.from("E803000000", "hex"), 0xa0);
    netwareBytes[0xa8] = 0xc3;
    await writeFile(netwareFixture, netwareBytes);
    await selectFile("#file", netwareFixture);
    await poll("NetWare reference fixture", async () => (await text("#filename")) === "mapped-references.nlm");
    await mode("Decode");
    await runNamed("navigate.goto", '{"offset":168}');
    await key("F6");
    await waitPosition("00000000000000A0");
    await key("F6", true);
    await waitPosition("00000000000000C0");
    await poll("NetWare fixup opens in Hex", async () => (await text("#position")).includes(" Hex "));
    await runNamed("navigate.goto", '{"offset":168}');
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 2 hits · End of results");
    assert.match(await text("#popup"), /References to NetWare code\+8/);
    assert.match(await text(referenceRows), /00000000000000A0.*Branch.*E803000000/);
    assert.match(await text(referenceRows), /00000000000000C0.*Relocated pointer.*08000000/);
    await referenceButton("Close");
    assert.deepEqual(await readFile(netwareFixture), netwareBytes);
    console.log("PASS: Chromium found a NetWare near branch and a checked fixup in file-only data.");

    const netwareShared = join(directory, "shared-references.nlm");
    const netwareSharedBytes = Buffer.alloc(0x230);
    netwareBytes.copy(netwareSharedBytes, 0, 0, 0x95);
    netwareSharedBytes.write("MeSsAgEs", 0x95, "ascii");
    for (const [at, value] of [
        [42, 0x120], [50, 0x140], [78, 0], [82, 0],
        [0xbd, 0x1a0], [0xc1, 0x10], [0xc5, 0x1c0], [0xc9, 8],
        [0xcd, 0x1d0], [0xd1, 2],
        [0x1a8, 1], [0x1c0, 4], [0x1d0, 0x40000008], [0x1d4, 0x80000000],
    ]) {
        netwareSharedBytes.writeUInt32LE(value, at);
    }
    await writeFile(netwareShared, netwareSharedBytes);
    await selectFile("#file", netwareShared);
    await poll("NetWare SHARELIB reference fixture", async () =>
        (await text("#filename")) === "shared-references.nlm");
    await mode("Hex");
    await goto("1A4");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text("#popup"), /References to NetWare file\+1A4/);
    assert.match(await text(referenceRows), /00000000000001C0.*Relocated pointer.*04000000/);
    await referenceButton("Go to source");
    await waitPosition("00000000000001C0");
    await key("Backspace");
    await waitPosition("00000000000001A4");
    await waitReferencePage("Page 1 · 1 hit · End of results");
    await referenceButton("Close");
    await goto("1C1");
    await key("F6");
    await waitPosition("00000000000001A8");
    assert.deepEqual(await readFile(netwareShared), netwareSharedBytes);
    console.log("PASS: Chromium searched checked SHARELIB data and code file offsets and restored the query on return.");

    for (const [kind, segment, offset, target, instruction] of [
        ["far", 1, 4, "0000000000000054", "2E66FF1E2000"],
        ["near", 3, 0x30, "00000000000000A0", "2E66FF162000"],
    ]) {
        const filename = `segmented-${kind}-pointer.exe`;
        const fixture = join(directory, filename);
        const bytes = Buffer.from(mzBytes);
        bytes.set(Buffer.from(instruction, "hex"), 0x74);
        bytes.writeUInt32LE(offset, 0x90);
        if (kind === "far") {
            bytes.writeUInt16LE(0x24, 0x1c);
            bytes.writeUInt16LE(segment, 0x94);
        } else {
            bytes.writeUInt16LE(0, 6);
            bytes[0xa0] = 0xc3;
        }
        await writeFile(fixture, bytes);
        await selectFile("#file", fixture);
        await poll(`DOS MZ ${kind} pointer fixture`, async () => (await text("#filename")) === filename);
        await mode("Decode");
        await runNamed("navigate.dos", JSON.stringify({segment, offset}));
        await key("F6");
        await waitPosition("0000000000000074");
        await runNamed("navigate.follow-branch", '{"index":1}');
        await waitPosition(target);
        await key("Backspace");
        await waitPosition("0000000000000074");
        await runNamed("navigate.open-branch-slot", '{"index":1}');
        await waitPosition("0000000000000090");
        await runNamed("analysis.reference-list");
        await waitReferencePage("Page 1 · 1 hit · End of results");
        assert.match(await text("#dialog-form"), /CS-relative near and far slots/);
        assert.match(await text(referenceRows), new RegExp(`0000000000000074.*Absolute memory.*${instruction}`));
        await referenceButton("Go to source");
        await waitPosition("0000000000000074");
        await key("Backspace");
        await waitPosition("0000000000000090");
        await waitReferencePage("Page 1 · 1 hit · End of results");
        await referenceButton("Close");
        assert.deepEqual(await readFile(fixture), bytes);
        console.log(`PASS: Chromium found both the target and the slot of a DOS MZ ${kind} indirect call.`);
    }

    for (const [modeName, rawBase, callBytes] of [
        ["x86-32", 0x401000n, "FF1510104000"],
        ["x86-64", 0x100000000n, "FF1506000000"],
    ]) {
        const name = `raw-${modeName}-branch.bin`;
        const fixture = join(directory, name);
        const bytes = Buffer.alloc(0x28, 0x90);
        Buffer.from(callBytes, "hex").copy(bytes, 4);
        if (modeName === "x86-32") {
            bytes.writeUInt32LE(Number(rawBase + 0x20n), 0x10);
            bytes.writeUInt32LE(Number(rawBase + 0x20n), 0x18);
        } else {
            bytes.writeBigUInt64LE(rawBase + 0x20n, 0x10);
            bytes.writeBigUInt64LE(rawBase + 0x20n, 0x18);
        }
        bytes[0x20] = 0xc3;
        await writeFile(fixture, bytes);
        await selectFile("#file", fixture);
        await poll(`the raw ${modeName} branch fixture`, async () => (await text("#filename")) === name);
        await runNamed("analysis.set-architecture", JSON.stringify({ mode: modeName }));
        await runNamed("analysis.set-raw-base", JSON.stringify({ address: `0x${rawBase.toString(16)}` }));
        await mode("Decode");
        await runNamed("navigate.goto", '{"offset":4}');
        await waitPosition("0000000000000004");
        if (modeName === "x86-64") {
            // The row has a key for the code and one for the cell. A window
            // shows the row without cuts.
            for (const [value, ctrl] of [["F8", true], [" ", false]]) {
                await key(value, ctrl);
                await poll("the window of the Decode row", async () => (await text("#dialog-title")) === "Row");
                const parts = await text("#dialog-form .labeled-rows");
                assert.match(parts, /FF 15 06 00 00 00/);
                assert.match(parts, /call q,\[.*\] --↓1 --↓2\*/);
                await key("Escape");
                await poll("the closed Decode row", () => evaluate('document.querySelector("#popup").hidden'));
            }
            await key("2");
            await waitPosition("0000000000000010");
            await key("Backspace");
            await waitPosition("0000000000000004");

            await key("b", true);
            await poll("the Decode destinations dialog", async () =>
                (await text("#dialog-title")) === "Decode destinations");
            const branchDialog = await text("#dialog-form");
            assert.match(branchDialog, /Destination 0000000100000020 \(x86-64\)/);
            assert.match(branchDialog, /Pointer slot 0000000100000010 \(8 bytes\)/);
            await clickFormButton("Open pointer slot");
            await waitPosition("0000000000000010");
            assert.match(await text("#position"), / Hex /);
            await key("Backspace");
            await waitPosition("0000000000000004");
            assert.match(await text("#position"), / Decode /);

            await key("b", true);
            await poll("the restored Decode destinations dialog", async () =>
                (await text("#dialog-title")) === "Decode destinations");
            await clickFormButton("Go to destination");
            await waitPosition("0000000000000020");
            assert.match(await text("#position"), / Decode /);
            await key("Backspace");
            await waitPosition("0000000000000004");

            await cdpKey("!", "Digit1", 8);
            await waitPosition("0000000000000010");
            assert.match(await text("#position"), / Hex /);
            await key("Backspace");
            await waitPosition("0000000000000004");
        }
        await runNamed("navigate.open-branch-slot", '{"index":1}');
        await waitPosition("0000000000000010");
        await runNamed("analysis.reference-list");
        await waitReferencePage("Page 1 · 1 hit · End of results");
        assert.match(await text("#dialog-form"), /Branch, indirect slot/);
        assert.match(await text(referenceRows), new RegExp(`0000000000000004.*${callBytes}`));
        await referenceButton("Go to source");
        await waitPosition("0000000000000004");
        await key("Backspace");
        await waitPosition("0000000000000010");
        await waitReferencePage("Page 1 · 1 hit · End of results");
        await referenceButton("Close");
        await key("Backspace");
        await waitPosition("0000000000000004");
        await runNamed("navigate.follow-branch", '{"index":1}');
        await waitPosition("0000000000000020");
        await key("F6");
        await waitPosition("0000000000000004");
        await poll(`the raw ${modeName} call to the target`, async () => (await text("#viewport")).includes("call"));
        if (modeName === "x86-64") {
            const origin = await text("#position");
            await key("F6", false, false, true);
            await poll("the explicit reference query", async () =>
                (await text("#dialog-title")) === "Reference query");
            assert.match(await text("#dialog-form"), /ScopeFileCurrent file-backed regionCompleted selection/);
            assert.match(await text("#dialog-form"), /Cmd.*checked instruction starts/);
            assert.match(await text("#dialog-form"), /1b.*every byte/);
            await evaluate(`(() => {
                const scope = document.querySelector('select[aria-label="Reference scope"]');
                scope.value = "selection";
                scope.dispatchEvent(new Event("change"));
                document.querySelector("#dialog-form").requestSubmit();
            })()`);
            await poll("the actionable missing-selection error", async () =>
                (await text('#dialog-form [role="alert"]')).includes("Complete the marked block first"));
            assert.equal(await text("#position"), origin);
            await evaluate(`(() => {
                const scope = document.querySelector('select[aria-label="Reference scope"]');
                scope.value = "region";
                scope.dispatchEvent(new Event("change"));
                document.querySelector("#dialog-form").requestSubmit();
            })()`);
            await poll("the actionable unavailable-region error", async () =>
                (await text('#dialog-form [role="alert"]')).includes("no file-backed region"));
            assert.equal(await text("#position"), origin);
            await key("Escape");

            await runNamed("navigate.goto", '{"offset":0}');
            await key("*");
            await runNamed("navigate.goto", '{"offset":31}');
            await key("*");
            await waitStatus("Block marked");
            await runNamed("navigate.goto", '{"offset":32}');
            const selectedBlockOrigin = await text("#position");
            await cdpKey("F6", "F6", 8);
            await poll("Shift+F6 prioritizes the selected block", async () =>
                (await text("#dialog-title")) === "Move block");
            assert.equal(await text("#position"), selectedBlockOrigin);
            await key("Escape");
            await key("F1");
            await poll("Help exposes the selected-block reference query", async () =>
                (await text("#dialog-title")) === "Help");
            await clickFormButton("Reference query");
            await poll("the completed-selection reference query", async () =>
                (await text("#dialog-title")) === "Reference query");
            await evaluate(`(() => {
                const scope = document.querySelector('select[aria-label="Reference scope"]');
                const stride = document.querySelector('select[aria-label="Reference scan stride"]');
                scope.value = "selection";
                stride.value = "byte";
                document.querySelector('#dialog-form input[type="checkbox"]').checked = true;
                document.querySelector("#dialog-form").requestSubmit();
            })()`);
            await poll("the completed scoped reference results", async () =>
                (await text("#dialog-title")).startsWith("References") &&
                (await text(referenceSummary)).includes("End of results"));
            const scopedReferences = await text("#dialog-form");
            assert.match(scopedReferences, /Selection 0\.\.20.*1b/);
            assert.match(await text(referenceRows), /0000000000000004.*FF1506000000/);
            assert.match(await text(referenceRows), /0000000000000018.*Raw pointer candidate/);
            await referenceButton("Close");
            await poll("the closed scoped reference results", () =>
                evaluate('document.querySelector("#popup").hidden'));
        }
        assert.deepEqual(await readFile(fixture), bytes);
        console.log(`PASS: Chromium found the raw ${modeName} call through both its checked slot and its code target.`);
    }

    for (const [source, encoded, fits] of [[11, "E9F8FFFFFF", true], [14, "E9F5FFFFFF", false]]) {
        const name = `x86-flat-source-${source}.bin`;
        const fixture = join(directory, name);
        const bytes = Buffer.alloc(24, 0x90);
        Buffer.from(encoded, "hex").copy(bytes, source);
        await writeFile(fixture, bytes);
        await selectFile("#file", fixture);
        await poll(name, async () => (await text("#filename")) === name);
        await runNamed("analysis.set-architecture", '{"mode":"x86-32"}');
        await runNamed("analysis.set-raw-base", '{"address":"0xfffffff0"}');
        await mode("Decode");
        const origin = source.toString(16).toUpperCase();
        await goto(origin);
        if (fits) {
            await runNamed("navigate.follow-branch", '{"index":1}');
            await waitPosition("0000000000000008");
            await key("Backspace");
            await waitPosition(origin.padStart(16, "0"));
        } else {
            await poll("the crossing x86-32 source row", async () =>
                (await text("#viewport")).includes("instruction crosses the 32-bit address space"));
            await runNamed("navigate.follow-branch", '{"index":1}');
            await waitStatus("no such destination");
            await waitPosition(origin.padStart(16, "0"));
            await dismissPanels();
        }
        await goto("8");
        await key("F6");
        if (fits) {
            await waitPosition(origin.padStart(16, "0"));
        } else {
            await waitStatus("Target not found");
            await waitPosition("0000000000000008");
        }
        assert.deepEqual(await readFile(fixture), bytes);
    }
    console.log("PASS: Chromium followed complete flat x86-32 sources and declined sources crossing the address limit.");

    {
        const fixture = join(directory, "strings-pages.bin");
        const original = Buffer.alloc(0x10008);
        for (let i = 0; i < 519; i++) original.write(`HIT${String(i).padStart(4, "0")}`, i * 8, "ascii");
        original.write("HIT0519", 0x10000, "ascii");
        await writeFile(fixture, original);
        await selectFile("#file", fixture);
        await mode("Hex");
        await runNamed("block.select-file-range", '{"offset":4096,"length":61448}');
        await runMenuAction("Analyze", "tools.strings");
        const scope = 'select[aria-label="String collection scope"]';
        const encoding = 'select[aria-label="String encoding"]';
        const list = 'select[aria-label="Collected strings"]';
        const last = "0000000000010000+7";
        await poll("the scoped Unicode and ASCII list", async () =>
            (await text("#dialog-title")) === "Strings" && (await text("#dialog-form")).includes("Collection complete"));
        const listState = () => evaluate(`(() => {
            const rows = document.querySelector(${JSON.stringify(list)});
            return [document.querySelector(${JSON.stringify(scope)}).value,
                document.querySelector(${JSON.stringify(encoding)}).value, rows.options.length,
                rows.selectedIndex, rows.options[rows.selectedIndex]?.textContent,
                document.querySelectorAll('#dialog-form input[type="text"]')[1].value];
        })()`);
        assert.deepEqual((await listState()).slice(0, 4), ["selection", "A01", 8, 0]);
        await evaluate(`(() => {
            document.querySelector(${JSON.stringify(scope)}).value = "file";
            document.querySelector(${JSON.stringify(encoding)}).value = "A--";
            document.querySelectorAll('#dialog-form input[type="text"]')[1].value = "HIT*";
        })()`);
        await clickFormButton("Collect");
        await poll("512 filtered hits", async () => (await text("#dialog-form")).includes("Page cap reached"));
        assert.deepEqual((await listState()).slice(0, 4), ["file", "A--", 512, 0]);
        await clickFormButton("Next page");
        await poll("eight remaining hits", async () =>
            (await text("#dialog-form")).includes("page 2") && (await text(list)).includes(last));
        await evaluate(`document.querySelector(${JSON.stringify(list)}).selectedIndex = 7`);
        const before = await listState();
        assert.deepEqual(before.slice(0, 4), ["file", "A--", 8, 7]);
        assert.match(before[4], /0000000000010000\+7.*ASCII.*HIT0519/);
        assert.equal(before[5], "HIT*");
        await clickFormButton("Open byte span");
        await waitPosition("0000000000010000");
        await key("Backspace");
        await waitPanel("restored filtered second page", "Strings", "page 2");
        assert.deepEqual(await listState(), before);
        await clickFormButton("Previous page");
        await poll("first page after navigating back", async () =>
            (await text("#dialog-form")).includes("Page cap reached") && (await text(list)).includes("HIT0000"));
        await key("Escape");
        await poll("dismissed Strings", () => evaluate('document.querySelector("#popup").hidden'));
        assert.deepEqual(await readFile(fixture), original);
        console.log("PASS: Chromium restored the filter, encoding, page and selection after following hit 520 at byte 65536.");
    }

    const stringsFixture = join(directory, "strings-and-reference.bin");
    const stringsBytes = Buffer.alloc(0x60);
    Buffer.from("E91B000000", "hex").copy(stringsBytes, 0);
    stringsBytes.write("Alpha", 0x20, "ascii");
    stringsBytes.write("Beta", 0x30, "ascii");
    stringsBytes.write("Even", 0x40, "utf16le");
    stringsBytes.write("Odd", 0x51, "utf16le");
    await writeFile(stringsFixture, stringsBytes);
    await selectFile("#file", stringsFixture);
    await mode("Hex");
    await runNamed("analysis.set-architecture", '{"mode":"x86-64"}');
    await runMenuAction("Analyze", "tools.strings");
    await poll("the bounded Strings collection", async () =>
        (await text("#dialog-title")) === "Strings" &&
        (await text("#dialog-form")).includes("Collection complete"));
    const stringsControls = await evaluate(`(() => ({
        encodings: [...document.querySelector('select[aria-label="String encoding"]').options]
            .map((option) => option.textContent),
        scopes: [...document.querySelector('select[aria-label="String collection scope"]').options]
            .map((option) => option.textContent),
        policies: [...document.querySelector('select[aria-label="String character policy"]').options]
            .map((option) => option.textContent),
        rows: [...document.querySelector('select[aria-label="Collected strings"]').options]
            .map((option) => option.textContent),
    }))()`);
    assert.deepEqual(stringsControls.encodings.slice(0, 6),
        ["ASCII", "CP437", "CP866", "UTF-8", "UTF-16LE", "UTF-16BE"]);
    assert.deepEqual(stringsControls.encodings.slice(6, 11), ["A01", "A--", "-0-", "--1", "-01"]);
    assert(stringsControls.encodings.length >= 91);
    assert.deepEqual(stringsControls.scopes, ["File", "Completed selection", "Selected image"]);
    assert.deepEqual(stringsControls.policies, ["Printable", "Alphanumeric"]);
    assert(stringsControls.rows.some((row) => /0000000000000020\+5.*Alpha/.test(row)));
    assert(stringsControls.rows.some((row) => /0000000000000040\+8.*Unicode\/Even.*Even/.test(row)));
    assert(stringsControls.rows.some((row) => /0000000000000051\+6.*Unicode\/Odd.*Odd/.test(row)));
    await selectDialogText(0, 0, 1);
    assert.deepEqual(await pasteActiveDialogText("é"),
        ["4", 0, 1, true, true, "Paste is outside the active field syntax"]);
    assert.deepEqual(await pasteActiveDialogText("4"), ["4", 1, 1, true, true, ""]);
    await selectDialogText(1, 0, 0);
    assert.deepEqual(await pasteActiveDialogText("Al*\n"),
        ["", 0, 0, true, true, "Paste contains control characters"]);
    assert.deepEqual(await pasteActiveDialogText("a".repeat(129)),
        ["", 0, 0, true, true, "Paste exceeds the field limit"]);
    assert.deepEqual(await pasteActiveDialogText("Al*"), ["Al*", 3, 3, true, true, ""]);
    assert.match(await text('select[aria-label="Collected strings"]'), /Even/);
    await clickFormButton("Collect");
    await poll("Strings collected with the pasted filter", async () => {
        const rows = await text('select[aria-label="Collected strings"]');
        return rows.includes("Alpha") && !rows.includes("Even");
    });
    assert.deepEqual(await promptKeys(), [["F1 Help", false], ["F5 Goto", false]]);
    await evaluate(`(() => {
        const rows = document.querySelector('select[aria-label="Collected strings"]');
        rows.selectedIndex = [...rows.options].findIndex((option) => option.textContent.includes("Alpha"));
        rows.dispatchEvent(new Event("change"));
    })()`);
    await clickFormButton("Open byte span");
    await waitPosition("0000000000000020");
    await key("Backspace");
    await waitPanel("the restored Strings page", "Strings", "0000000000000020+5");
    assert.match(await text("#dialog-form"), /A01.*File.*Printable.*minimum 4.*page 1/);
    await key("F5");
    await poll("the Strings Goto prompt", async () => (await text("#dialog-title")) === "Strings Goto");
    assert.equal(await evaluate('document.querySelector("#dialog-form input").value'), "",
        "Strings F5 must not prefill a raw offset that Goto could interpret through Base or a mapping");
    await selectDialogText(0, 0, 16);
    assert.deepEqual(await pasteActiveDialogText("0x30"), ["30", 2, 2, true, true, ""]);
    await clickFormButton("Enter");
    await waitPosition("0000000000000030");
    await key("Backspace");
    await waitPanel("the Strings page after F5 Goto return", "Strings", "0000000000000020+5");
    // Hold the return, as a slow worker does, and press F5 before the answer.
    // On the old screen F5 opened Goto, and the Strings list then covered it.
    await clickFormButton("Open byte span");
    await waitPosition("0000000000000020");
    await evaluate(`(() => {
        const post = Worker.prototype.postMessage;
        Worker.prototype.postMessage = function(message, ...options) {
            const deliver = () => Reflect.apply(post, this, [message, ...options]);
            if (message.command?.id !== "navigate.return") return deliver();
            Worker.prototype.postMessage = post;
            globalThis.deliverReturnForTest = deliver;
        };
    })()`);
    await key("Backspace");
    assert.equal(await panelShows("Strings", "0000000000000020+5"), false, "A closed panel must not pass for the restored one");
    assert.equal(await key("F5"), false, "The browser must not reload the page for a waiting F5");
    assert.equal(await evaluate('document.querySelector("#popup").hidden'), true,
        "F5 must wait for the window that Backspace brings back");
    await evaluate("deliverReturnForTest(); delete globalThis.deliverReturnForTest");
    await waitPanel("the Strings Goto prompt after a slow return", "Strings Goto");
    await key("Escape");
    await waitPanel("the Strings page under the prompt", "Strings", "0000000000000020+5");
    await clickFormButton("Find references");
    await waitPosition("0000000000000000");
    await poll("the checked x86-64 string reference", async () =>
        (await text("#position")).includes(" Decode ") &&
        (await text("#viewport")).includes("jmp"));
    await key("Backspace");
    await waitPanel("the Strings page after reference return", "Strings", "0000000000000020+5");
    await key("Escape");
    await poll("the canceled Strings collection", () => evaluate('document.querySelector("#popup").hidden'));
    await key("$");
    await poll("the current address copy or manual fallback", () => evaluate(`
        document.querySelector("#status").textContent.includes("Address copied: 00000000") ||
        document.querySelector("#dialog-title").textContent === "Current address"`));
    if (await text("#dialog-title") === "Current address") {
        assert.equal(await evaluate('document.querySelector("#dialog-form input").value'), "00000000");
        await clickFormButton("Close");
    }
    assert.deepEqual(await readFile(stringsFixture), stringsBytes);
    console.log("PASS: Chromium pasted a numeric Strings F5 Goto address, returned to the filtered list, kept F5 for that list while the worker was slow, copied the current address, and preserved checked references and source bytes.");

    const peImportFixture = join(directory, "pe-import-pointer.exe");
    const peImportBytes = Buffer.alloc(0x400);
    peImportBytes.write("MZ", 0);
    peImportBytes.write("PE\0\0", 0x80);
    // PE32 with one section and a declared, file-backed import address table.
    const optional = 0x98;
    const iatDirectory = optional + 96 + 12 * 8;
    const section = optional + 224;
    for (const [offset, value] of [[0x84, 0x14c], [0x86, 1], [0x94, 224], [optional, 0x10b]]) {
        peImportBytes.writeUInt16LE(value, offset);
    }
    for (const [offset, value] of [
        [0x3c, 0x80], [optional + 16, 0x1000], [optional + 28, 0x400000],
        [optional + 32, 0x1000], [optional + 36, 0x200], [optional + 56, 0x2000],
        [optional + 60, 0x200], [optional + 64, 0x12345678], [optional + 92, 16],
        [optional + 96 + 4 * 8, 0x300], [optional + 96 + 4 * 8 + 4, 8],
        [iatDirectory, 0x1040],
        [iatDirectory + 4, 8], [section + 8, 0x200], [section + 12, 0x1000],
        [section + 16, 0x200], [section + 20, 0x200], [section + 36, 0x60000020],
        [0x202, 0x401040], [0x240, 0x401020],
    ]) {
        peImportBytes.writeUInt32LE(value, offset);
    }
    peImportBytes.write(".text", section);
    peImportBytes[0x200] = 0xff; // call dword ptr [0x401040]
    peImportBytes[0x201] = 0x15;
    peImportBytes[0x220] = 0xc3;
    await writeFile(peImportFixture, peImportBytes);
    await selectFile("#file", peImportFixture);
    await poll("the PE import fixture", async () => (await text("#filename")) === "pe-import-pointer.exe");
    await mode("Hex");
    await clickLabel("F8 Header");
    await poll("the PE executable inspection panel", async () =>
        (await text("#dialog-title")) === "Executable inspection");
    await poll("the parsed PE executable inspection", async () =>
        /PE32.*x86-32/i.test(await text(".analysis-summary")));
    const peInspection = await evaluate(`(() => ({
        summary: document.querySelector(".analysis-summary")?.textContent,
        fields: [...document.querySelectorAll('select[aria-label="Executable header fields"] option')]
            .map((option) => option.textContent),
        records: [...document.querySelectorAll('select[aria-label="Executable records"] option')]
            .map((option) => option.textContent),
    }))()`);
    assert.match(peInspection.summary, /PE32.*x86-32/i);
    assert(peInspection.fields.some((field) => /entry|image base/i.test(field)));
    assert(peInspection.records.some((record) => /section|import/i.test(record)));
    const expectedPeChecksum = (() => {
        let sum = 0;
        for (let at = 0; at < peImportBytes.length; at += 2) {
            const low = at >= optional + 64 && at < optional + 68 ? 0 : peImportBytes[at];
            const high = at + 1 >= optional + 64 && at + 1 < optional + 68
                ? 0 : (peImportBytes[at + 1] ?? 0);
            sum += low + 256 * high;
        }
        const folded = sum === 0 ? 0 : (sum - 1) % 65_535 + 1;
        return (folded + peImportBytes.length) >>> 0;
    })();
    assert.equal(await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "PE CheckSum").disabled`), false);
    await clickFormButton("PE CheckSum");
    await poll("the bounded PE CheckSum review", async () =>
        (await text("#dialog-title")) === "PE CheckSum" &&
        (await text(".checksum-comparison")).includes(expectedPeChecksum.toString(16).toUpperCase().padStart(8, "0")));
    assert.match(await text('#dialog-form [role="alert"]'), /Certificate present/);
    await key("F1");
    await poll("Help nested over the PE CheckSum review", async () =>
        (await text("#dialog-title")) === "Help");
    await key("Escape");
    await poll("the restored PE CheckSum review", async () =>
        (await text("#dialog-title")) === "PE CheckSum");
    await key("Escape");
    await poll("the canceled PE CheckSum review", () => evaluate('document.querySelector("#popup").hidden'));
    assert(!(await text("#position")).includes("EDITMODE"));

    await selectCommand("repair.pe-checksum");
    await evaluate('document.querySelector("#dialog-form").requestSubmit()');
    await poll("the catalog-opened PE CheckSum review", async () =>
        (await text("#dialog-title")) === "PE CheckSum" &&
        !await evaluate(`[...document.querySelectorAll("#dialog-form button")]
            .find((button) => button.textContent === "Stage CheckSum").disabled`));
    await clickFormButton("Stage CheckSum");
    await poll("the staged PE CheckSum field", async () =>
        await evaluate('document.querySelector("#popup").hidden') &&
        (await text("#position")).includes("EDITMODE *"));
    await key("z", true);
    await poll("the single-step PE CheckSum undo", async () =>
        (await text("#position")).includes("EDITMODE") && !(await text("#position")).includes("EDITMODE *"));
    await discardEdits();
    await poll("the clean PE CheckSum edit exit", async () => !(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium reviewed, nested Help over, canceled, staged, and undid a ticket-bound PE CheckSum update.");
    await clickLabel("F8 Header");
    await poll("the reopened PE executable inspection", async () =>
        (await text("#dialog-title")) === "Executable inspection" &&
        /PE32.*x86-32/i.test(await text(".analysis-summary")));
    await evaluate(`(() => {
        const profile = document.querySelector('select[aria-label="Decode architecture"]');
        profile.value = "x86-64";
        profile.dispatchEvent(new Event("change"));
    })()`);
    await poll("the explicit PE x86-64 profile", async () =>
        (await text(".analysis-summary")).includes("x86-64"));
    await evaluate(`(() => {
        const profile = document.querySelector('select[aria-label="Decode architecture"]');
        profile.value = "";
        profile.dispatchEvent(new Event("change"));
    })()`);
    await poll("the automatic PE profile", async () =>
        (await text(".analysis-summary")).includes("x86-32"));
    await checkInspectionReturn("PE32 IAT", iatDirectory, 8, 0x240);
    await key("Escape");
    await mode("Decode");
    await runNamed("navigate.goto", '{"offset":512}');
    await waitPosition("0000000000000200");
    await key("b", true);
    await poll("the PE import Decode destinations dialog", async () =>
        (await text("#dialog-title")) === "Decode destinations");
    assert.match(await text("#dialog-form"), /Destination unresolved/);
    assert.match(await text("#dialog-form"), /Pointer slot 0000000000401040 \(4 bytes\)/);
    assert.match(await text("#dialog-form"), /PE import slot destination requires runtime loader state/);
    assert.equal(await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((item) => item.textContent === "Go to destination").disabled`), true);
    await clickFormButton("Open pointer slot");
    await waitPosition("0000000000000240");
    await poll("the PE import slot in Hex", async () => (await text("#position")).includes(" Hex "));
    await key("Backspace");
    await waitPosition("0000000000000200");
    await runNamed("navigate.goto", '{"offset":544}');
    await key("F6");
    await waitStatus("Target not found");
    await waitPosition("0000000000000220");
    assert.deepEqual(await readFile(peImportFixture), peImportBytes);
    console.log("PASS: Chromium refused a PE import's stored code address and opened the slot in Hex.");

    // HIEW 8.63's alerts on opening a damaged PE come from the core's rules,
    // one at a time in HIEW's order (HDR-08 to HDR-23). Any key closes one
    // and does nothing else; the parser's message then stays on the status row.
    const alertFixture = join(directory, "open-alerts.exe");
    const alertBytes = damagedPeSample();
    await writeFile(alertFixture, alertBytes);
    await selectFile("#file", alertFixture, { keepAlerts: true });
    const alertPosition = await text("#position");
    assert.deepEqual(await openAlert(), {
        number: "1", message: "Import: Invalid data", progress: "Preparing import...", title: "open-alerts.exe",
    });
    assert.equal(await text("#status"), "");
    assert(await evaluate(`document.activeElement.textContent === "Close"`), "the alert owns the focus");
    // A printable key closes the first alert without reaching the editor.
    await key("x");
    await poll("the resource alert", async () => (await openAlert())?.number === "2");
    assert.deepEqual(await openAlert(), {
        number: "2", message: "Read error", progress: "Preparing resource...", title: "open-alerts.exe",
    });
    // A click outside the panel closes it through its Close button.
    await click("#dialog-backdrop");
    await poll("the TLS alert", async () => (await openAlert())?.number === "3");
    assert.deepEqual(await openAlert(), { number: "3", message: "Tls: Read error", progress: null, title: "open-alerts.exe" });
    await cdpKey("F8", "F8", 0);
    await poll("the closed open alerts", () => evaluate('document.querySelector("#popup").hidden'));
    await waitStatus("PE.Directory[1] Import: RVA 0x9000; size 0x28; RVA extent has no file-backed mapping");
    assert.equal(await text("#position"), alertPosition, "closing the alerts leaves the view as it was");
    assert.deepEqual(await readFile(alertFixture), alertBytes);
    console.log("PASS: Chromium showed HIEW's open alerts of a damaged PE one at a time and the parser's message after them.");

    const peStringFixture = join(directory, "pe-resource-strings.exe");
    const peStringBytes = peStringTableSample();
    await writeFile(peStringFixture, peStringBytes);
    await selectFile("#file", peStringFixture);
    await mode("Hex");
    assert(await evaluate(`(() => {
        document.querySelector('#keys [aria-label="F8 Header"]').click();
        return [...document.querySelectorAll("#dialog-form button")]
            .find((button) => button.textContent === "PE resource strings").disabled;
    })()`), "PE resources remain disabled until the first inspection frame is parsed");
    await poll("the PE resource string inspection", async () =>
        (await text("#dialog-title")) === "Executable inspection" &&
        !await evaluate(`[...document.querySelectorAll("#dialog-form button")]
            .find((button) => button.textContent === "PE resource strings").disabled`));
    await clickFormButton("PE resource strings");
    assert.equal(await text("#dialog-title"), "PE resource strings",
        "the already parsed PE resource page opens without waiting for a worker round trip");
    assert((await text("#dialog-form")).includes("48 slots"));
    await poll("the PE resource string table", async () =>
        (await text("#dialog-title")) === "PE resource strings" &&
        (await text("#dialog-form")).includes("48 slots"))
        .catch(async (error) => {
            throw new Error(`${error.message}: ${JSON.stringify(await evaluate(`({
                title: document.querySelector("#dialog-title").textContent,
                status: document.querySelector("#status").textContent,
                form: document.querySelector("#dialog-form").textContent,
                popupHidden: document.querySelector("#popup").hidden,
                resourceDisabled: [...document.querySelectorAll("#dialog-form button")]
                    .find((button) => button.textContent === "PE resource strings")?.disabled,
                keysInert: document.querySelector("#keys").inert,
                position: document.querySelector("#position").textContent,
            })`))}`);
        });
    const resourceRows = 'select[aria-label="PE resource strings"]';
    assert.match(await text(resourceRows), /0.*0409.*Alpha/);
    assert.match(await text(resourceRows), /0.*0411.*Beta/);
    assert.match(await text("#dialog-form"),
        /Record 0000000000000500\+C.*Value 0000000000000502\+A.*Alpha/s);
    await clickFormButton("Open UTF-16 value");
    await waitPosition("0000000000000502");
    await key("Backspace");
    await waitPanel("the restored PE resource string table", "PE resource strings", "48 slots");
    const emptyResourceRow = await evaluate(`(() => {
        const rows = document.querySelector(${JSON.stringify(resourceRows)});
        rows.selectedIndex = [...rows.options].findIndex((option) => {
            const label = option.textContent.trim().split(/\\s+/).join(" ");
            return label === "2 0409 <empty>";
        });
        rows.dispatchEvent(new Event("change"));
        return rows.selectedIndex;
    })()`);
    assert.equal(emptyResourceRow, 2);
    assert.match(await text("#dialog-form"), /Record 0000000000000516\+2/);
    assert.equal(await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "Open UTF-16 value").disabled`), true);
    await clickFormButton("Open length-word record");
    await waitPosition("0000000000000516");
    await key("Backspace");
    await waitPanel("the resource table after record return", "PE resource strings");
    await dismissPanels();
    assert.deepEqual(await readFile(peStringFixture), peStringBytes);
    console.log("PASS: Chromium kept PE resource length records and UTF-16 value targets distinct.");

    const selectLogicalRecord = (needle = null, buttonText = "Open logical bytes") => evaluate(`(() => {
        const records = document.querySelector('select[aria-label="Executable records"]');
        const logical = [...document.querySelectorAll("#dialog-form button")]
            .find((button) => button.textContent === ${JSON.stringify(buttonText)});
        const needle = ${JSON.stringify(needle)};
        for (let index = 0; index < records.options.length; index++) {
            if (needle && !records.options[index].textContent.includes(needle)) continue;
            records.selectedIndex = index;
            records.dispatchEvent(new Event("change"));
            if (!logical.disabled) return { value: records.value, text: records.options[index].textContent };
        }
        return null;
    })()`);
    const elfLogical = compressedElfSample();
    const elfLogicalFixture = join(directory, "compressed-elf64.elf");
    await writeFile(elfLogicalFixture, elfLogical.bytes);
    await selectFile("#file", elfLogicalFixture);
    await mode("Hex");
    await runMenuAction("File", "file.information");
    await poll("the file information", async () => (await text("#dialog-title")) === "File information");
    const fileInformation = await text("#dialog-form .labeled-rows");
    assert.match(fileInformation, /File\s*compressed-elf64\.elf/);
    assert.match(fileInformation, /Type\s*ELF 64-bit LSB/);
    assert.match(fileInformation, /Format\s*ELF64/);
    await key("Escape");
    await poll("the closed file information", () => evaluate('document.querySelector("#popup").hidden'));
    await clickLabel("F8 Header");
    await poll("the compressed ELF inspection", async () =>
        (await text("#dialog-title")) === "Executable inspection" &&
        /ELF64/i.test(await text(".analysis-summary")));
    const elfLogicalRecord = await selectLogicalRecord();
    assert(elfLogicalRecord, "compressed ELF record exposes a logical view");
    await clickFormButton("Open logical bytes");
    await poll("the decoded ELF logical page", async () =>
        (await text("#dialog-title")) === "Read-only logical view" &&
        (await text(".logical-rows")).includes("45 4C 46 20 44 41 54 41"));
    assert.equal(await evaluate('document.activeElement === document.querySelector(".logical-rows")'), true);
    assert.match(await text("#dialog-form"), /ZLIB logical bytes.*35h bytes.*53 decoded bytes/s);
    assert.equal(await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "Open stored payload").disabled`), false);
    await clickFormButton("Open stored payload");
    await waitPosition(elfLogical.payloadOffset.toString(16).toUpperCase().padStart(16, "0"));
    await key("Backspace");
    await waitPanel("the compressed ELF row after provenance return", "Executable inspection");
    assert.equal(await evaluate('document.querySelector(\'select[aria-label="Executable records"]\').value'),
        elfLogicalRecord.value);
    assert.equal(await evaluate('document.activeElement === document.querySelector("#dialog-form .analysis-summary")'), true);
    const inspectionPosition = await text("#position");
    await evaluate('document.querySelector(\'select[aria-label="Decode architecture"]\').focus()');
    assert.equal((await cdpKey("d", "KeyD", 0, "d")).defaultPrevented, false);
    assert.equal(await text("#dialog-title"), "Executable inspection");
    assert.equal(await evaluate('document.activeElement === document.querySelector(\'select[aria-label="Decode architecture"]\')'), true);
    assert.equal(await evaluate('document.querySelector(\'select[aria-label="Executable records"]\').value'), elfLogicalRecord.value);
    assert.equal(await text("#position"), inspectionPosition);
    await evaluate('document.querySelector("#dialog-form .analysis-summary").focus()');
    await key("d");
    await poll("the keyboard-opened ELF logical page", async () =>
        (await text("#dialog-title")) === "Read-only logical view" &&
        (await text(".logical-rows")).includes("45 4C 46 20 44 41 54 41"));
    assert.equal(await evaluate('document.activeElement === document.querySelector(".logical-rows")'), true);
    // Close both levels in the same task. The first reply still describes
    // the outer inspection. Wait for a later command to prove it stayed closed.
    const restoredTitle = await evaluate(`(() => {
        [...document.querySelectorAll("#dialog-form button")].find(button => button.textContent === "Esc").click();
        const title = document.querySelector("#dialog-title").textContent;
        ${keyEvents("Escape")};
        ${keyEvents("End", true)};
        return title;
    })()`);
    assert.equal(restoredTitle, "Executable inspection");
    await waitPosition((elfLogical.bytes.length - 1).toString(16).toUpperCase().padStart(16, "0"));
    assert(await evaluate('document.querySelector("#popup").hidden'), "ELF inspection stayed closed");
    await key("F8");
    await poll("a new ELF inspection", async () =>
        !(await evaluate('document.querySelector("#popup").hidden')) &&
        (await text("#dialog-title")) === "Executable inspection" &&
        /ELF64/i.test(await text(".analysis-summary")));
    await key("Escape");
    await poll("the closed ELF inspection", () => evaluate('document.querySelector("#popup").hidden'));
    assert.deepEqual(await readFile(elfLogicalFixture), elfLogical.bytes);

    const neLogical = iteratedNeSample();
    const neLogicalFixture = join(directory, "iterated-ne.exe");
    await writeFile(neLogicalFixture, neLogical.bytes);
    await selectFile("#file", neLogicalFixture);
    await mode("Hex");
    await clickLabel("F8 Header");
    await poll("the iterated NE inspection", async () =>
        (await text("#dialog-title")) === "Executable inspection" &&
        /NE/i.test(await text(".analysis-summary")));
    const neLogicalRecord = await selectLogicalRecord();
    assert(neLogicalRecord, "iterated NE segment exposes a logical view");
    assert.equal(await evaluate('document.activeElement === document.querySelector("#dialog-form .analysis-summary")'), true);
    await key("d");
    await poll("the expanded NE logical segment", async () =>
        (await text("#dialog-title")) === "Read-only logical view" &&
        (await text(".logical-rows")).includes("90 C3 90 C3 90 C3 90 C3 F4 F4"));
    assert.match(await text("#dialog-form"), /NE iteration records logical bytes/);
    await clickFormButton("Open stored payload");
    await waitPosition(neLogical.payloadOffset.toString(16).toUpperCase().padStart(16, "0"));
    await key("Backspace");
    await waitPanel("the iterated NE row after provenance return", "Executable inspection");
    assert.equal(await evaluate('document.querySelector(\'select[aria-label="Executable records"]\').value'),
        neLogicalRecord.value);
    await key("Escape");
    assert.deepEqual(await readFile(neLogicalFixture), neLogical.bytes);

    const leLogical = iteratedLeSample();
    const leLogicalFixture = join(directory, "iterated-le.exe");
    await writeFile(leLogicalFixture, leLogical.bytes);
    await selectFile("#file", leLogicalFixture);
    await mode("Hex");
    await clickLabel("F8 Header");
    await poll("the iterated LE inspection", async () =>
        (await text("#dialog-title")) === "Executable inspection" &&
        /LE/i.test(await text(".analysis-summary")));
    const leLogicalRecord = await selectLogicalRecord("LE.Start", "Open logical destination");
    assert(leLogicalRecord, "LE.Start exposes a logical destination");
    await clickFormButton("Open logical destination");
    await poll("the expanded LE logical range", async () =>
        (await text("#dialog-title")) === "Read-only logical view" &&
        (await text(".logical-rows")).includes("+00000020  C3 90 90 90 00 00 00 00"));
    assert.match(await text("#dialog-form"), /LE iteration records/);
    assert.equal(await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent === "Open stored payload").disabled`), false);
    await clickFormButton("Open stored payload");
    await waitPosition(leLogical.payloadOffset.toString(16).toUpperCase().padStart(16, "0"));
    await key("Backspace");
    await waitPanel("the LE.Start row after provenance return", "Executable inspection");
    assert.equal(await evaluate('document.querySelector(\'select[aria-label="Executable records"]\').value'),
        leLogicalRecord.value);
    await key("Escape");
    assert.deepEqual(await readFile(leLogicalFixture), leLogical.bytes);

    const lxLogical = mixedLxRangeSample();
    const lxLogicalFixture = join(directory, "mixed-lx.exe");
    await writeFile(lxLogicalFixture, lxLogical.bytes);
    await selectFile("#file", lxLogicalFixture);
    await mode("Hex");
    await clickLabel("F8 Header");
    await poll("the mixed LX inspection", async () =>
        (await text("#dialog-title")) === "Executable inspection" &&
        /LX/i.test(await text(".analysis-summary")));
    const lxLogicalRecord = await selectLogicalRecord(
        "LX.Resource[0] type 9 ID 1", "Open logical destination");
    assert(lxLogicalRecord, "LX resource exposes a logical destination");
    await clickFormButton("Open logical destination");
    await poll("the mixed LX logical range", async () =>
        (await text("#dialog-title")) === "Read-only logical view" &&
        (await text("#dialog-form")).includes("LE/LX logical range"));
    const lxPageCount = Number((await text("#dialog-form")).match(/Page 1 of (\d+)/)?.[1]);
    assert(lxPageCount > 1, "mixed LX range spans multiple browser pages");
    assert.equal(await evaluate('document.activeElement === document.querySelector(".logical-rows")'), true);
    const logicalBeforeNativeKey = [await text("#position"), await text(".logical-rows")];
    await evaluate('document.querySelector(\'select[aria-label="Logical range provenance"]\').focus()');
    assert.equal((await cdpKey("r", "KeyR", 0, "r")).defaultPrevented, false);
    assert.equal(await text("#dialog-title"), "Read-only logical view");
    assert.equal(await evaluate('document.activeElement === document.querySelector(\'select[aria-label="Logical range provenance"]\')'), true);
    assert.deepEqual([await text("#position"), await text(".logical-rows")], logicalBeforeNativeKey);
    await evaluate('document.querySelector(".logical-rows").focus()');
    const lxProvenance = [];
    for (let page = 0; page < lxPageCount; page++) {
        const options = await evaluate(`[...document.querySelector(
            'select[aria-label="Logical range provenance"]')?.options ?? []]
            .map((option) => ({ value: option.value, text: option.textContent }))`);
        for (const option of options) lxProvenance.push({ page, ...option });
        if (page + 1 < lxPageCount) {
            if (page === 0) {
                assert.equal((await cdpKey("PageDown", "PageDown")).defaultPrevented, true);
            } else await clickFormButton("Next page");
            await poll(`LX logical page ${page + 2}`, async () =>
                (await text("#dialog-form")).includes(`Page ${page + 2} of ${lxPageCount}`));
        }
    }
    const lxBackings = [...new Set(lxProvenance.map((part) =>
        part.text.match(/· (packed|stored|zero-fill)$/)?.[1]).filter(Boolean))].sort();
    assert.deepEqual(lxBackings, ["packed", "stored", "zero-fill"]);
    const zeroPart = lxProvenance.find((part) => part.text.endsWith("· zero-fill"));
    const storedPart = lxProvenance.find((part) => part.text.endsWith("· stored"));
    assert(zeroPart && storedPart, "mixed LX range exposes zero-fill and stored provenance");
    let lxCurrentPage = lxPageCount - 1;
    const selectLxPart = async (part) => {
        while (lxCurrentPage > part.page) {
            await clickFormButton("Previous page");
            lxCurrentPage--;
            await poll(`the selected LX logical page ${lxCurrentPage + 1}`, async () =>
                (await text("#dialog-form")).includes(`Page ${lxCurrentPage + 1} of ${lxPageCount}`));
        }
        while (lxCurrentPage < part.page) {
            await clickFormButton("Next page");
            lxCurrentPage++;
            await poll(`the selected LX logical page ${lxCurrentPage + 1}`, async () =>
                (await text("#dialog-form")).includes(`Page ${lxCurrentPage + 1} of ${lxPageCount}`));
        }
        return evaluate(`(() => {
            const parts = document.querySelector('select[aria-label="Logical range provenance"]');
            parts.value = ${JSON.stringify(part.value)};
            parts.dispatchEvent(new Event("change"));
            return [...document.querySelectorAll("#dialog-form button")]
                .find((button) => button.textContent === "Open selected stored bytes").disabled;
        })()`);
    };
    assert.equal(await selectLxPart(zeroPart), true);
    assert.equal(await selectLxPart(storedPart), false);
    await clickFormButton("Open selected stored bytes");
    await waitPosition(lxLogical.storedOffset.toString(16).toUpperCase().padStart(16, "0"));
    await key("Backspace");
    await waitPanel("the LX resource row after provenance return", "Executable inspection");
    assert.equal(await evaluate('document.querySelector(\'select[aria-label="Executable records"]\').value'),
        lxLogicalRecord.value);
    await key("Escape");
    assert.deepEqual(await readFile(lxLogicalFixture), lxLogical.bytes);
    console.log("PASS: Chromium decoded ELF, NE, LE, and LX logical bytes with exact raw provenance and zero-fill isolation.");

    const relocationDirectory = optional + 96 + 5 * 8;
    const armPeFixture = join(directory, "pe-arm-thumb-branch.exe");
    const armPeBytes = Buffer.from(peImportBytes);
    armPeBytes.fill(0, 0x200);
    armPeBytes.writeUInt16LE(0x1c4, 0x84);
    for (const [offset, value] of [
        [optional + 16, 0x1001], [iatDirectory, 0], [iatDirectory + 4, 0],
        [relocationDirectory, 0x1180], [relocationDirectory + 4, 12],
        [0x204, 0x401009], [0x380, 0x1000], [0x384, 12],
    ]) {
        armPeBytes.writeUInt32LE(value, offset);
    }
    Buffer.from("DFF800F0", "hex").copy(armPeBytes, 0x200); // ldr.w pc, [pc, #0]
    armPeBytes.writeUInt16LE(0x4770, 0x208); // bx lr
    armPeBytes.writeUInt16LE(0x3004, 0x388); // HIGHLOW at the word used by LDR.W.
    await writeFile(armPeFixture, armPeBytes);
    await selectFile("#file", armPeFixture);
    await poll("the ARM PE literal branch fixture", async () => (await text("#filename")) === "pe-arm-thumb-branch.exe");
    await mode("Decode");
    await runNamed("navigate.goto", '{"offset":512}');
    await runNamed("navigate.open-branch-slot", '{"index":1}');
    await waitPosition("0000000000000204");
    await key("Backspace");
    await waitPosition("0000000000000200");
    await runNamed("navigate.follow-branch", '{"index":2}');
    await waitPosition("0000000000000208");
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 2 hits · End of results");
    assert.match(await text(referenceRows), /0000000000000200.*Branch.*DFF800F0/);
    assert.match(await text(referenceRows), /0000000000000204.*09104000/);
    await evaluate(`(() => {
        const rows = document.querySelector(${JSON.stringify(referenceRows)});
        rows.selectedIndex = 1;
        rows.dispatchEvent(new Event("change"));
    })()`);
    await referenceButton("Go to source");
    await waitPosition("0000000000000204");
    await poll("the ARM PE relocation source in Hex", async () => (await text("#position")).includes(" Hex "));
    assert.deepEqual(await readFile(armPeFixture), armPeBytes);
    console.log("PASS: Chromium found an ARM PE instruction and its independent Thumb pointer relocation.");

    const mixedArmElfBytes = Buffer.alloc(0x2a0);
    // Linked ELF32 with one PT_LOAD and local $a, $t and $d annotations.
    Buffer.from("7f454c46010101", "hex").copy(mixedArmElfBytes);
    for (const [at, word] of [[16, 2], [18, 40], [40, 52], [42, 32], [44, 1], [46, 40], [48, 4]]) {
        mixedArmElfBytes.writeUInt16LE(word, at);
    }
    const armSymbols = Buffer.from("\0$a\0$t\0$d\0");
    for (const [at, word] of [
        [20, 1], [24, 0x1000], [28, 52], [32, 0x200], [36, 0x05000200],
        [52, 1], [56, 0x100], [60, 0x1000], [64, 0x1000], [68, 0x14],
        [72, 0x14], [76, 5], [80, 0x100],
    ]) {
        mixedArmElfBytes.writeUInt32LE(word, at);
    }
    for (const [index, fields] of [
        [1, [1, 6, 0x1000, 0x100, 0x14, 0, 0, 4, 0]],
        [2, [2, 0, 0, 0x130, 64, 3, 4, 4, 16]],
        [3, [3, 0, 0, 0x180, armSymbols.length, 0, 0, 1, 0]],
    ]) {
        fields.forEach((value, field) => mixedArmElfBytes.writeUInt32LE(
            value, 0x200 + index * 40 + (field + 1) * 4,
        ));
    }
    for (const [index, [symbol, address]] of [[1, 0x1000], [4, 0x1008], [7, 0x1010]].entries()) {
        const at = 0x140 + index * 16;
        mixedArmElfBytes.writeUInt32LE(symbol, at);
        mixedArmElfBytes.writeUInt32LE(address, at + 4);
        mixedArmElfBytes.writeUInt16LE(1, at + 14);
    }
    armSymbols.copy(mixedArmElfBytes, 0x180);
    mixedArmElfBytes.writeUInt32LE(0xe28f0004, 0x100); // A32 ADR to 0x100c.
    mixedArmElfBytes.writeUInt16LE(0xe000, 0x108); // Thumb B to 0x100c.
    mixedArmElfBytes.writeUInt16LE(0x4770, 0x10c); // Thumb BX LR.
    mixedArmElfBytes.writeUInt32LE(0xe24f000c, 0x110); // Same ADR target, but marked as data.
    const mixedArmFixture = join(directory, "arm-elf-reference-scopes.elf");
    await writeFile(mixedArmFixture, mixedArmElfBytes);
    await selectFile("#file", mixedArmFixture);
    await poll("the mixed ARM ELF fixture", async () =>
        (await text("#filename")) === "arm-elf-reference-scopes.elf");
    await mode("Hex");
    await clickLabel("F8 Header");
    await poll("the parsed ELF inspection", async () =>
        /ELF32.*ARM/i.test(await text(".analysis-summary")));
    const elfInspection = await evaluate(`(() => ({
        fields: [...document.querySelectorAll('select[aria-label="Executable header fields"] option')]
            .map((option) => option.textContent),
        records: [...document.querySelectorAll('select[aria-label="Executable records"] option')]
            .map((option) => option.textContent),
    }))()`);
    assert(elfInspection.fields.some((field) => /entry|program|section/i.test(field)));
    assert(elfInspection.records.some((record) => /section|symbol/i.test(record)));
    await checkInspectionReturn("ELF32 code section", 0x228, 40, 0x100);
    await key("Escape");
    await mode("Decode");
    await runNamed("navigate.goto", '{"offset":268}');
    await runNamed("analysis.reference-list", '{"scope":"region"}');
    await waitReferencePage("Page 1 · 2 hits · End of results");
    assert.match(await text("#dialog-form"), /Region 100\.\.114 · arm\/thumb .*Cmd.*skip marked data/);
    assert.match(await text(referenceRows), /0100.*PC-relative \(arm\).*04008FE2/);
    assert.match(await text(referenceRows), /0108.*Branch \(thumb\).*00E0/);
    await referenceButton("Close");
    await runNamed("block.select-file-range", '{"offset":272,"length":4}');
    await runNamed("navigate.goto", '{"offset":268}');
    await runNamed("analysis.toggle-reference-alignment");
    await runNamed("analysis.reference-list", '{"scope":"selection"}');
    await waitReferencePage("Page 1 · 0 hits · No references");
    assert.match(await text("#dialog-form"), /Selection 110\.\.114 · data only .*1b.*no instruction starts/);
    await referenceButton("Close");
    assert.deepEqual(await readFile(mixedArmFixture), mixedArmElfBytes);
    console.log("PASS: Chromium reported mixed ARM ELF reference profiles and excluded marked data.");

    // The same image with global functions, whose names Goto takes whole.
    const gotoNames = ["_OBJC_CLASS_$_Foo", `_ZNK10__cxxabiv1${"x".repeat(90)}`, "Zażółć"];
    const gotoNameTable = Buffer.from(`\0${gotoNames.join("\0")}\0`);
    const namedElfBytes = Buffer.concat([mixedArmElfBytes, gotoNameTable]);
    namedElfBytes.writeUInt32LE(1, 0x200 + 2 * 40 + 28); // The first global symbol.
    namedElfBytes.writeUInt32LE(mixedArmElfBytes.length, 0x200 + 3 * 40 + 16);
    namedElfBytes.writeUInt32LE(gotoNameTable.length, 0x200 + 3 * 40 + 20);
    for (const [index, name] of gotoNames.entries()) {
        const at = 0x140 + index * 16;
        namedElfBytes.writeUInt32LE(gotoNameTable.indexOf(`\0${name}\0`) + 1, at);
        namedElfBytes[at + 12] = 0x12;
    }
    const namedElfFixture = join(directory, "goto-names.elf");
    await writeFile(namedElfFixture, namedElfBytes);
    await selectFile("#file", namedElfFixture);
    await poll("the ELF fixture with long names", async () => (await text("#filename")) === "goto-names.elf");
    await mode("Hex");
    for (const [index, name] of gotoNames.entries()) {
        for (const entry of [name, `"${name}"`]) {
            for (const typed of [true, false]) {
                await goto("0");
                await openGoto();
                if (typed) {
                    assert.equal(await typeEntry(entry), entry);
                } else {
                    await selectDialogText(0, 0, (await dialogEntry()).length);
                    const [value, , , , , alert] = await pasteActiveDialogText(entry);
                    assert.deepEqual([value, alert], [entry, ""]);
                }
                await clickFormButton("Enter");
                await waitPosition((0x100 + 8 * index).toString(16).toUpperCase().padStart(16, "0"));
                await poll("closed Goto by name", () => evaluate('document.querySelector("#popup").hidden'));
            }
        }
    }
    await openGoto();
    await selectDialogText(0, 0, (await dialogEntry()).length);
    assert.equal((await pasteActiveDialogText("x".repeat(4099)))[5], "Paste exceeds the field limit");
    assert.equal((await pasteActiveDialogText("La\u001bst"))[5], "Paste contains control characters");
    await dismissPanels();
    console.log("PASS: Chromium went to names with $, over 64 bytes and outside ASCII, typed and pasted.");

    const mappedA64ElfBytes = Buffer.alloc(0x340);
    const a64Symbols = Buffer.from("\0$x\0$d.literal\0$x.resume\0");
    const a64Base = 0x10000;
    Buffer.from("7f454c46020201", "hex").copy(mappedA64ElfBytes);
    for (const [at, value, width] of [
        [16, 2, 2], [18, 183, 2], [20, 1, 4], [24, a64Base, 8],
        [32, 64, 8], [40, 0x200, 8], [52, 64, 2], [54, 56, 2],
        [56, 1, 2], [58, 64, 2], [60, 5, 2],
        [64, 1, 4], [68, 5, 4], [72, 0x100, 8], [80, a64Base, 8],
        [88, a64Base, 8], [96, 0x40, 8], [104, 0x40, 8], [112, 1, 8],
    ]) {
        if (width === 8) mappedA64ElfBytes.writeBigUInt64BE(BigInt(value), at);
        else mappedA64ElfBytes.writeUIntBE(value, at, width);
    }
    const a64FieldLayout = [[4, 4], [8, 8], [16, 8], [24, 8], [32, 8], [40, 4], [44, 4], [48, 8], [56, 8]];
    for (const [index, fields] of [
        [1, [1, 6, a64Base, 0x100, 0x1c, 0, 0, 4, 0]],
        [2, [2, 0, 0, 0x160, 96, 3, 4, 8, 24]],
        [3, [3, 0, 0, 0x1c0, a64Symbols.length, 0, 0, 1, 0]],
        [4, [4, 0, 0, 0x1e0, 24, 2, 0, 8, 24]],
    ]) {
        fields.forEach((value, field) => {
            const [offset, width] = a64FieldLayout[field];
            const at = 0x200 + index * 64 + offset;
            if (width === 8) mappedA64ElfBytes.writeBigUInt64BE(BigInt(value), at);
            else mappedA64ElfBytes.writeUInt32BE(value, at);
        });
    }
    for (const [index, [symbol, offset]] of [[1, 0], [4, 4], [15, 16]].entries()) {
        const at = 0x178 + index * 24;
        mappedA64ElfBytes.writeUInt32BE(symbol, at);
        mappedA64ElfBytes.writeUInt16BE(1, at + 6);
        mappedA64ElfBytes.writeBigUInt64BE(BigInt(a64Base + offset), at + 8);
    }
    a64Symbols.copy(mappedA64ElfBytes, 0x1c0);
    for (const [at, value] of [[0x1e0, a64Base + 8], [0x1e8, 1027], [0x1f0, a64Base + 20]]) {
        mappedA64ElfBytes.writeBigUInt64BE(BigInt(value), at);
    }
    // A64 instruction bytes are little-endian even in this big-endian ELF.
    Buffer.from("05000014040000140000000000000000FDFFFF17C0035FD660FFFF10", "hex")
        .copy(mappedA64ElfBytes, 0x100);
    const mappedA64Elf = join(directory, "aarch64-elf-mapping-symbols.elf");
    await writeFile(mappedA64Elf, mappedA64ElfBytes);
    await selectFile("#file", mappedA64Elf);
    await poll("the mixed AArch64 ELF fixture", async () =>
        (await text("#filename")) === "aarch64-elf-mapping-symbols.elf");
    await mode("Hex");
    await goto("0");
    await searchInstructions("b 10014");
    await waitStatus("Match at 0000000000000100");
    await key("F7", false, false, true);
    await waitStatus("Target not found").catch(async (error) => {
        throw new Error(`${error.message}: ${JSON.stringify(await evaluate(`({
            status: document.querySelector("#status").textContent,
            position: document.querySelector("#position").textContent,
            popup: document.querySelector("#dialog-title").textContent,
            hidden: document.querySelector("#popup").hidden,
        })`))}`);
    });
    await waitPosition("0000000000000100");
    await mode("Decode");
    await runNamed("navigate.goto", '{"offset":260}');
    await poll("the inline ARM64 data row in Decode", async () =>
        (await text("#viewport")).includes("ELF $d mapping"));
    await runNamed("navigate.goto", '{"offset":276}');
    await runNamed("analysis.reference-list", '{"scope":"region"}');
    await waitReferencePage("Page 1 · 2 hits · End of results");
    assert.match(await text("#dialog-form"), /Region 100\.\.140 · aarch64 .*skip marked data/);
    assert.match(await text(referenceRows), /0100.*Branch.*05000014/);
    assert.match(await text(referenceRows), /0108.*Relocated pointer/);
    assert.doesNotMatch(await text(referenceRows), /0104.*Branch/);
    await referenceButton("Close");
    await runNamed("block.select-file-range", '{"offset":260,"length":12}');
    await runNamed("navigate.goto", '{"offset":276}');
    await runNamed("analysis.toggle-reference-alignment");
    await runNamed("analysis.reference-list", '{"scope":"selection"}');
    await waitReferencePage("Page 1 · 1 hit · End of results");
    assert.match(await text("#dialog-form"), /Selection 104\.\.110 · data only .*no instruction starts/);
    assert.match(await text(referenceRows), /0108.*Relocated pointer/);
    await referenceButton("Close");
    await runNamed("analysis.toggle-reference-alignment");
    assert.deepEqual(await readFile(mappedA64Elf), mappedA64ElfBytes);
    console.log("PASS: Chromium skipped AArch64 ELF marked data from Hex instruction search and F6, while keeping its relocation.");

    const damagedArmElf = join(directory, "arm-elf-unavailable-mapping-symbols.elf");
    const damagedArmElfBytes = Buffer.from(mixedArmElfBytes);
    damagedArmElfBytes.writeUInt32LE(8, 0x250 + 36); // Invalid SHT_SYMTAB entry width.
    await writeFile(damagedArmElf, damagedArmElfBytes);
    await selectFile("#file", damagedArmElf);
    await poll("the ARM ELF with invalid mapping symbols", async () =>
        (await text("#filename")) === "arm-elf-unavailable-mapping-symbols.elf");
    await mode("Decode");
    await runNamed("navigate.goto", '{"offset":268}');
    await key("F6");
    await waitStatus("Reference scan incomplete: ARM ELF mapping symbols unavailable");
    await waitPosition("000000000000010C");
    await runNamed("analysis.reference-list", '{"scope":"region"}');
    await waitReferencePage("Page 1 · 0 hits · Incomplete ARM ELF mapping symbols");
    assert.match(await text("#dialog-form"), /Region 100\.\.114 · no checked code/);
    await referenceButton("Close");
    await runNamed("analysis.set-architecture", '{"mode":"arm"}');
    await runNamed("analysis.reference-list", '{"scope":"region"}');
    await waitReferencePage("Page 1 · 2 hits · End of results");
    assert.match(await text(referenceRows), /0110.*PC-relative.*0C004FE2/);
    await referenceButton("Close");
    assert.deepEqual(await readFile(damagedArmElf), damagedArmElfBytes);
    console.log("PASS: Chromium distinguished incomplete ARM ELF metadata from an explicit profile.");

    const conflictingPeFixture = join(directory, "pe-conflicting-base-writes.exe");
    const conflictingPeBytes = Buffer.from(peImportBytes);
    conflictingPeBytes.fill(0, 0x200);
    for (const [offset, value] of [
        [iatDirectory, 0], [iatDirectory + 4, 0],
        [relocationDirectory, 0x1180], [relocationDirectory + 4, 16],
        [0x202, 0x401030], [0x230, 0x401050], [0x240, 0x401050],
        [0x380, 0x1000], [0x384, 16],
    ]) {
        conflictingPeBytes.writeUInt32LE(value, offset);
    }
    conflictingPeBytes.set([0xff, 0x15], 0x200); // call dword ptr [0x401030]
    conflictingPeBytes[0x250] = 0xc3;
    for (const [offset, value] of [[0x388, 0x3002], [0x38a, 0x3030], [0x38c, 0x3040], [0x38e, 0x2032]]) {
        conflictingPeBytes.writeUInt16LE(value, offset);
    }
    await writeFile(conflictingPeFixture, conflictingPeBytes);
    await selectFile("#file", conflictingPeFixture);
    await poll("the PE base-write conflict fixture", async () => (await text("#filename")) === "pe-conflicting-base-writes.exe");
    await mode("Decode");
    await runNamed("navigate.goto", '{"offset":512}');
    for (const command of ["navigate.follow-branch", "navigate.open-branch-slot"]) {
        await runNamed(command, '{"index":1}');
        await waitPosition("0000000000000230");
        await key("Backspace");
        await waitPosition("0000000000000200");
    }
    await runNamed("navigate.goto", '{"offset":592}');
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 1 hit · Incomplete relocation metadata");
    assert.match(await text(referenceRows), /0000000000000240.*50104000/);
    await referenceButton("Close");
    assert.deepEqual(await readFile(conflictingPeFixture), conflictingPeBytes);
    console.log("PASS: Chromium skipped an overlapping PE relocation and kept the disjoint reference and raw slot.");

    const relocationOverlap = join(directory, "pe-overlapping-reference.exe");
    const relocationBytes = Buffer.from(peImportBytes);
    relocationBytes.fill(0x90, 0x200);
    relocationBytes.fill(0, 0x380, 0x38c);
    for (const [offset, value] of [
        [optional + 28, 0xeb0000], [iatDirectory, 0], [iatDirectory + 4, 0],
        [relocationDirectory, 0x1180], [relocationDirectory + 4, 12],
        [0x300, 0xeb1104], [0x380, 0x1000], [0x384, 12],
    ]) {
        relocationBytes.writeUInt32LE(value, offset);
    }
    relocationBytes.writeUInt16LE(0x3100, 0x388);
    await writeFile(relocationOverlap, relocationBytes);
    await selectFile("#file", relocationOverlap);
    await poll("the PE relocation overlap fixture", async () =>
        (await text("#filename")) === "pe-overlapping-reference.exe");
    await mode("Hex");
    await runNamed("navigate.goto", '{"offset":772}');
    await runNamed("analysis.reference-list");
    await waitReferencePage("Page 1 · 2 hits · End of results");
    assert.match(await text(referenceRows), /0000000000000300.*Relocated pointer.*0411EB00/);
    assert.match(await text(referenceRows), /0000000000000302.*Branch.*EB00/);
    await evaluate(`document.querySelector(${JSON.stringify(referenceRows)}).selectedIndex = 1`);
    await referenceButton("Go to source");
    await waitPosition("0000000000000302");
    await key("Backspace");
    await waitPosition("0000000000000304");
    await waitReferencePage("Page 1 · 2 hits · End of results");
    await referenceButton("Close");
    assert.deepEqual(await readFile(relocationOverlap), relocationBytes);
    console.log("PASS: Chromium preserved a branch beginning inside an earlier relocation result.");

    const overlapFixture = join(directory, "overlap.bin");
    const overlapBytes = Buffer.alloc(0x1704, 0x90);
    Buffer.from("E900E900", "hex").copy(overlapBytes, 0x1700);
    await writeFile(overlapFixture, overlapBytes);
    await selectFile("#file", overlapFixture);
    await poll("the overlapping reference fixture", async () => (await text("#filename")) === "overlap.bin");
    await mode("Hex");
    await runNamed("analysis.set-architecture", '{"mode":"x86-16"}');
    await runNamed("analysis.set-raw-base", '{"address":230}');
    await goto("3");
    await runNamed("analysis.reference-list", '{"raw_pointers":true}');
    await waitReferencePage("Page 1 · 2 hits · End of results");
    assert.match(await text(referenceRows), /0000000000001700.*Branch.*E900E9/);
    assert.match(await text(referenceRows), /0000000000001702.*Raw pointer candidate.*E900/);
    await evaluate(`document.querySelector(${JSON.stringify(referenceRows)}).selectedIndex = 1`);
    await referenceButton("Go to source");
    await waitPosition("0000000000001702");
    await key("Backspace");
    await waitPosition("0000000000000003");
    await waitReferencePage("Page 1 · 2 hits · End of results");
    await referenceButton("Close");
    assert.deepEqual(await readFile(overlapFixture), overlapBytes);
    console.log("PASS: Chromium preserved overlapping code and raw pointer references and restored the query on return.");

    const numericFixture = join(directory, "numeric-editor.bin");
    const numericBytes = Buffer.from("AA123456789ABCDEF0102030405060708099", "hex");
    await writeFile(numericFixture, numericBytes);
    await selectFile("#file", numericFixture);
    await poll("the numeric fixture", async () => (await text("#filename")) === "numeric-editor.bin");
    await mode("Hex");
    await goto("1");
    await waitPosition("0000000000000001");
    await key("F3");
    await poll("numeric edit transaction", async () => (await text("#position")).includes("EDITMODE"));
    await key("A");
    await clickLabel("F4 Byte");
    await poll("the current byte's bits", async () =>
        (await text("#dialog-form")).includes("0000000000000001–0000000000000001 · 8 bits · LE"));
    await click('#dialog-form [aria-label="Bit 6"]');
    await key("F1");
    await poll("integer Help", () => evaluate('document.querySelector("#dialog-form details").open'));
    await key("Escape");
    assert.equal(await evaluate(`document.querySelector('#dialog-form [aria-label="Bit 6"]').checked`), true);
    await key("Escape");
    assert.equal(await evaluate('document.activeElement.id'), "terminal");
    assert((await text("#position")).includes("*"));
    await key("B");
    await waitPosition("0000000000000002");
    await poll("canceled bit panel kept the incomplete nibble", async () =>
        (await text("#viewport")).includes("AA AB 34"));
    await key("z", true);
    await poll("undo the completed low nibble", async () =>
        (await text("#position")).includes("*") && (await text("#viewport")).includes("AA A2 34"));
    await key("z", true);
    await poll("undo the immediate high nibble", async () => !(await text("#position")).includes("*"));

    await runNamed("navigate.goto", '{"offset":1}');
    await waitPosition("0000000000000001");
    await key("F5");
    await poll("the unaligned word's bits", async () =>
        (await text("#dialog-form")).includes("0000000000000001–0000000000000002 · 16 bits · LE"));
    await click('#dialog-form [aria-label="Bit 15"]');
    await key("F9");
    await poll("staged the word high bit", async () => (await text("#viewport")).includes("AA 12 B4"));
    await key("F6");
    await poll("the dword bit editor", async () => (await text("#dialog-form")).includes("32 bits · LE"));
    await clickFormButton("Apply");
    await poll("finished the unchanged dword", () => evaluate('document.querySelector("#popup").hidden'));

    await key("F3", false, true);
    await poll("the dword value in little-endian order", () =>
        evaluate('document.querySelector("#dialog-form input[type=text]")?.value === "7856B412"'));
    const fillInteger = (value) => evaluate(`
        document.querySelector("#dialog-form input[type=text]").value = ${JSON.stringify(value)}
    `);
    await fillInteger("100000000");
    await clickFormButton("Apply");
    await poll("dword overflow", async () => (await text('#dialog-form [role="alert"]')).includes("fit"));
    assert.equal(await evaluate('document.querySelector("#dialog-form input[type=text]").value'), "100000000");
    await evaluate(`
        const order = document.querySelector("#dialog-form select");
        order.value = "BE";
        order.dispatchEvent(new Event("change"));
    `);
    await poll("the same logical bytes in big-endian order", () =>
        evaluate('document.querySelector("#dialog-form input[type=text]")?.value === "12B45678"'));
    await selectDialogText(0, 0, 8);
    for (const [invalid, error] of [
        ["80000001\r", "Paste contains control characters"],
        ["é", "Paste is outside the active field syntax"],
        ["1".repeat(65), "Paste exceeds the field limit"],
    ]) {
        assert.deepEqual(await pasteActiveDialogText(invalid), ["12B45678", 0, 8, true, true, error]);
    }
    assert.deepEqual(await pasteActiveDialogText("80000001"), ["80000001", 8, 8, true, true, ""]);
    assert.match(await text("#viewport"), /AA 12 B4/);
    await clickFormButton("Apply");
    await poll("staged an explicitly big-endian dword", async () =>
        (await text("#viewport")).includes("AA 80 00 00"));
    await key("z", true);
    await poll("one undo returns to the preceding word edit", async () =>
        (await text("#viewport")).includes("AA 12 B4"));
    await key("y", true);
    await poll("one redo restores the complete dword", async () =>
        (await text("#viewport")).includes("AA 80 00 00"));

    await runNamed("navigate.goto", '{"offset":9}');
    await waitPosition("0000000000000009");
    await runMenuAction("Edit", "edit.open-integer");
    await clickFormButton("Qword value");
    await poll("the qword field", async () =>
        (await text("#dialog-form")).includes("0000000000000009–0000000000000010 · 64 bits · LE"));
    await selectDialogText(0, 0, 16);
    assert.deepEqual(await pasteActiveDialogText("-1t"), ["-1t", 3, 3, true, true, ""]);
    await clickFormButton("Apply");
    await poll("completed the qword edit", () => evaluate('document.querySelector("#popup").hidden'));

    await runNamed("navigate.goto", '{"offset":17}');
    await waitPosition("0000000000000011");
    await key("F4", false, true);
    await poll("refused a qword crossing EOF", async () => (await text('#dialog-form [role="alert"]')).length > 0);
    assert(await evaluate(`document.querySelector('#dialog-form button[type="submit"]').disabled`));
    await key("Escape");
    await key("s", true);
    await waitStatus("Patched copy ready");
    await click("#download");
    const numericExpected = Buffer.from(numericBytes);
    numericExpected.writeUInt32BE(0x80000001, 1);
    numericExpected.fill(0xff, 9, 17);
    assert.deepEqual(await downloadBytes("numeric-editor.bin.patched", numericBytes.length), numericExpected);
    assert.deepEqual(await readFile(numericFixture), numericBytes);
    await discardEdits();
    await poll("discarded the numeric transaction", async () =>
        !(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium edited bits and signed values, preserved the pending nibble on cancel, and downloaded exact endian-sensitive bytes.");

    // Use repeated Blob backing slices so the fixture itself takes only 8 MiB
    // of real test allocation before the browser assembles its logical file.
    await evaluate(`
        const firstBytes = new Uint8Array(8 * 1024 * 1024);
        firstBytes.set([0, 0, 0, 0, 1, 0, 0, 0]);
        const firstBlock = new Blob([firstBytes]);
        const block = new Blob([new Uint8Array(8 * 1024 * 1024)]);
        const sparse = new File([firstBlock, ...Array(511).fill(block), Uint8Array.of(0xa5, 0xc3)], "large.bin");
        const input = document.querySelector("#file");
        const transfer = new DataTransfer();
        transfer.items.add(sparse);
        input.files = transfer.files;
        input.dispatchEvent(new Event("change"));
    `);
    await poll("the ready large local file", () => evaluate(`
        document.querySelector("#filename").textContent === "large.bin" &&
        document.querySelector("#position").textContent.length > 0 &&
        !document.querySelector("#status").textContent.includes("Opening the local file")
    `));
    assert((await text("#position")).includes(" Text "));
    assert((await text("#position")).includes("0000000000000000"));
    await mode("Hex");
    await runNamed("navigate.offset-table");
    await poll("the populated large-file Offset table", async () =>
        (await text("#dialog-title")) === "Offset table" &&
        /Qword\s+0000000100000000/.test(await text("#dialog-form pre")), 30_000);
    await evaluate(`(() => {
        const width = document.querySelector("#dialog-form select");
        width.value = "qword";
        [...document.querySelectorAll("#dialog-form button")]
            .find((button) => button.textContent === "Follow LE in Hex").click();
    })()`);
    await waitPosition("0000000100000000");
    await key("Backspace");
    await waitPosition("0000000000000000");
    await runNamed("view.open-display-base");
    await poll("the large-file Display base prompt", async () =>
        (await text("#dialog-title")) === "Display base");
    await submit("100");
    await poll("closed Display base prompt", () => evaluate('document.querySelector("#popup").hidden'));
    await waitPosition("0000000000000000");
    assert((await text("#viewport")).includes("0000000000000100:"));
    await openGoto();
    await submit("0000000100000100");
    await poll("closed display-relative Goto prompt", () => evaluate('document.querySelector("#popup").hidden'));
    await waitPosition("0000000100000000");
    await key("Backspace");
    await waitPosition("0000000000000000");
    await runNamed("view.set-display-base", '{"expression":"0"}');
    await runNamed("navigate.goto", '{"offset":"0x100000001"}');
    await waitPosition("0000000100000001");
    await runNamed("navigate.offset-table");
    await evaluate(`(() => {
        const width = document.querySelector("#dialog-form select");
        width.value = "qword";
        [...document.querySelectorAll("#dialog-form button")]
            .find((button) => button.textContent === "Follow LE in Hex").click();
    })()`);
    await waitStatus("exceeds document length");
    assert.equal(await text("#dialog-title"), "Offset table");
    assert((await text("#position")).includes("0000000100000001"));
    await key("Escape");
    await runNamed("navigate.goto", '{"offset":"0x100000000"}');
    await waitPosition("0000000100000000");
    await poll("byte above the 32-bit boundary", async () => (await text("#viewport")).includes("A5 C3"));
    await evaluate(`(() => {
        const input = document.querySelector("#file");
        const transfer = new DataTransfer();
        transfer.items.add(new File([Uint8Array.of(0x7f)], "tiny-session.bin"));
        input.files = transfer.files;
        input.dispatchEvent(new Event("change"));
    })()`);
    await poll("the temporary tiny session", async () =>
        (await text("#filename")) === "tiny-session.bin" && (await text("#position")).length > 0);
    await key("F11", true);
    await poll("the restored large-file session above 4 GiB", async () =>
        (await text("#filename")) === "large.bin" &&
        (await text("#position")).includes("0000000100000000"));

    await key("F1");
    await clickFormButton("Bookmarks");
    await poll("the large-file Bookmarks panel", async () =>
        (await text("#dialog-title")) === "Bookmarks");
    await clickFormButton("Store in next slot");
    await poll("Help restored after storing a bookmark", async () =>
        (await text("#dialog-title")) === "Help");
    await key("Escape");
    await goto("0");
    await key("F1");
    await clickFormButton("Bookmarks");
    await evaluate(`(() => {
        const slots = document.querySelector('select[aria-label="Bookmarks in the current view"]');
        slots.selectedIndex = [...slots.options].findIndex((option) => !option.textContent.includes("empty"));
    })()`);
    await clickFormButton("Go");
    await poll("the bookmark restored the large-file cursor", async () =>
        (await text("#position")).includes("0000000100000000") &&
        (await text("#dialog-title")) === "Help")
        .catch(async (error) => {
            throw new Error(`${error.message}: ${JSON.stringify(await evaluate(`({
                position: document.querySelector("#position").textContent,
                status: document.querySelector("#status").textContent,
                title: document.querySelector("#dialog-title").textContent,
                slots: [...document.querySelectorAll('select[aria-label="Bookmarks in the current view"] option')]
                    .map((option) => ({ text: option.textContent, selected: option.selected })),
            })`))}`);
        });
    await key("Escape");

    await goto("0");
    await clickLabel("F7 Search");
    // A one-byte miss forces every byte of the logical 4 GiB file to be
    // inspected, keeping the scan active long enough to exercise session
    // isolation even on a fast browser runner.
    await submit("FF");
    await waitStatus("Searching");
    await key("F12", true);
    await poll("the tiny session during the old worker scan", async () =>
        (await text("#filename")) === "tiny-session.bin");
    const tinyPosition = await text("#position");
    await delay(50);
    assert.equal(await text("#filename"), "tiny-session.bin");
    assert.equal(await text("#position"), tinyPosition);
    assert(await evaluate('document.querySelector("#popup").hidden'));
    await key("F11", true);
    await poll("the isolated large-file search session", async () =>
        (await text("#filename")) === "large.bin" && (await text("#status")).startsWith("Searching"))
        .catch(async (error) => {
            throw new Error(`${error.message}: ${JSON.stringify(await evaluate(`({
                filename: document.querySelector("#filename").textContent,
                position: document.querySelector("#position").textContent,
                status: document.querySelector("#status").textContent,
            })`))}`);
        });
    await key("Escape");
    await waitStatus("Search canceled");
    await waitPosition("0000000000000000");
    // H07-05. Retry the interrupted byte query in this session without
    // publishing a match or replacing the completed F7 form.
    await key("F7", false, false, true);
    await waitStatus("Searching");
    await key("Escape");
    await waitStatus("Search canceled");
    await waitPosition("0000000000000000");
    await goto("0000000100000000");
    await evaluate(`
        (() => {
            const create = URL.createObjectURL;
            URL.createObjectURL = (blob) => {
                globalThis.verifiedDownload = blob;
                return create.call(URL, blob);
            };
        })()
    `);
    await runNamed("edit.begin");
    await poll("large file edit", async () => (await text("#position")).includes("EDITMODE"));
    await runNamed("edit.write-byte", '{"byte":"0xDE"}');
    await waitPosition("0000000100000001");
    await runNamed("file.save");
    await waitStatus("Patched copy ready");
    // Inspect a six-byte tail so we can verify high-offset export without
    // writing a sparse-like 4 GiB file to the runner's disk.
    const tail = await evaluate(`
        verifiedDownload.slice(4294967292).arrayBuffer()
            .then((buffer) => [verifiedDownload.size, ...new Uint8Array(buffer)])
    `);
    assert.deepEqual(tail, [4294967298, 0, 0, 0, 0, 0xde, 0xc3]);
    await runNamed("edit.undo");
    await poll("named undo invalidated the previous patched download", () =>
        evaluate('document.querySelector("#download").hidden'));
    await poll("named undo returned to a clean transaction", async () => !(await text("#position")).includes("*"));
    await discardEdits();
    await poll("discarded high-offset edit", async () => !(await text("#position")).includes("EDITMODE"));
    await goto("0000000000000000");
    await clickLabel("F7 Search");
    await submit("FF EE DD CC");
    await waitStatus("Searching");
    await key("Escape");
    await waitStatus("Search canceled");
    await waitPosition("0000000000000000");

    const fileSetA = join(directory, "file-set-a.bin");
    const fileSetB = join(directory, "file-set-b.bin");
    const fileSetC = join(directory, "file-set-c.bin");
    const fileSetCancel = join(directory, "file-set-cancel.bin");
    const fileSetAOriginal = Buffer.from("cat A cat");
    const fileSetBOriginal = Buffer.from("xx cat yy");
    const fileSetCOriginal = Buffer.from("no match");
    await writeFile(fileSetA, fileSetAOriginal);
    await writeFile(fileSetB, fileSetBOriginal);
    await writeFile(fileSetC, fileSetCOriginal);
    await writeFile(fileSetCancel, Buffer.alloc(0));
    await truncate(fileSetCancel, 32 * 1024 * 1024);
    // The active tab can render before background file workers are eligible
    // for the selection dialog. Wait for each requested file's opening frame.
    const fileSetNames = [fileSetA, fileSetB, fileSetC, fileSetCancel].map((path) => basename(path));
    await evaluate(`(() => {
        const remaining = new Set(${JSON.stringify(fileSetNames)});
        const post = Worker.prototype.postMessage;
        const observe = function(message, ...options) {
            const name = message?.kind === "open" && message.file?.name;
            if (remaining.has(name)) {
                this.addEventListener("message", function onOpeningFrame({ data }) {
                    if (data.kind === "error") fileSetWorkerErrorsForTest.push(name + ": " + data.text);
                    if (data.kind !== "frame" || data.name !== name) return;
                    this.removeEventListener("message", onOpeningFrame);
                    remaining.delete(name);
                    if (!remaining.size) Worker.prototype.postMessage = post;
                });
            }
            return Reflect.apply(post, this, [message, ...options]);
        };
        globalThis.fileSetOpeningFramesForTest = remaining;
        globalThis.fileSetWorkerErrorsForTest = [];
        Worker.prototype.postMessage = observe;
    })()`);
    await setFileInput("#file", [fileSetA, fileSetB, fileSetC, fileSetCancel]);
    await poll("all selected file-set opening frames", () => evaluate("fileSetOpeningFramesForTest.size === 0"))
        .catch(async (error) => {
            throw new Error(`${error.message}: ${JSON.stringify(await evaluate(`({
                remaining: [...fileSetOpeningFramesForTest],
                errors: fileSetWorkerErrorsForTest,
                filename: document.querySelector("#filename").textContent,
                status: document.querySelector("#status").textContent,
                dialog: document.querySelector("#popup").hidden ? null
                    : document.querySelector("#dialog-title").textContent,
            })`))}`);
        });
    await evaluate("delete globalThis.fileSetOpeningFramesForTest; delete globalThis.fileSetWorkerErrorsForTest");
    await poll("the first reviewed file-set session", async () =>
        (await text("#filename")) === "file-set-a.bin" && (await text("#position")).length > 0);

    const configureFileSet = (names, query, replacement = null, hex = false) => evaluate(`(() => {
        const form = document.querySelector("#dialog-form");
        for (const label of form.querySelectorAll("label")) {
            const checkbox = label.querySelector('input[type="checkbox"]');
            if (!checkbox || !label.textContent.includes("·") || !label.textContent.includes("bytes")) continue;
            checkbox.checked = ${JSON.stringify(names)}.some((name) => label.textContent.includes(name));
            checkbox.dispatchEvent(new Event("change", { bubbles: true }));
        }
        const fields = form.querySelectorAll('input[type="text"]');
        if (${JSON.stringify(query)} !== null) {
            fields[0].value = ${JSON.stringify(query)};
            fields[0].dispatchEvent(new Event("input", { bubbles: true }));
        }
        if (${JSON.stringify(replacement)} !== null) {
            fields[1].value = ${JSON.stringify(replacement)};
            fields[1].dispatchEvent(new Event("input", { bubbles: true }));
        }
        const hexLabel = [...form.querySelectorAll("label")]
            .find((label) => label.textContent.includes("Hex bytes"));
        hexLabel.querySelector('input[type="checkbox"]').checked = ${hex};
        hexLabel.querySelector('input[type="checkbox"]').dispatchEvent(new Event("change", { bubbles: true }));
        form.requestSubmit();
    })()`);
    const chooseFileSetHex = (checked) => evaluate(`(() => {
        const label = [...document.querySelectorAll("#dialog-form label")]
            .find((label) => label.textContent.includes("Hex bytes"));
        const toggle = label.querySelector("input");
        if (toggle.checked !== ${checked}) toggle.click();
        document.querySelector('#dialog-form input[type="text"]').focus();
    })()`);

    await runAction("search.files");
    assert.equal(await text("#dialog-title"), "Search selected files");
    await chooseFileSetHex(true);
    assert.deepEqual(await pasteActiveDialogText("GG"),
        ["", 0, 0, true, true, "Paste is outside the active field syntax"]);
    await chooseFileSetHex(false);
    assert.deepEqual(await pasteActiveDialogText("cat\n"),
        ["", 0, 0, true, true, "Paste contains control characters"]);
    assert.deepEqual(await pasteActiveDialogText("\ud800"),
        ["", 0, 0, true, true, "Paste is outside the active field syntax"]);
    assert.deepEqual(await pasteActiveDialogText("cat"), ["cat", 3, 3, true, true, ""]);
    assert.match(await text("#dialog-form pre"), /Query: Text.*cat/);
    await configureFileSet(["file-set-a.bin", "file-set-b.bin", "file-set-c.bin"], null);
    await poll("the deterministic file-set results", async () =>
        (await text("#dialog-title")) === "File-set search results" &&
        (await text("#dialog-form pre")).includes("Outcome: 3 retained hits"));
    const fileSetSearchSummary = await text("#dialog-form pre");
    assert.match(fileSetSearchSummary, /file-set-a\.bin: complete · 2 hits/);
    assert.match(fileSetSearchSummary, /file-set-b\.bin: complete · 1 hits/);
    assert.match(fileSetSearchSummary, /file-set-c\.bin: complete/);
    await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent.includes("file-set-b.bin") && button.textContent.includes("0000000000000003")).click()`);
    await poll("navigation to a reviewed file-set hit", async () =>
        (await text("#filename")) === "file-set-b.bin" && (await text("#position")).includes("0000000000000003"));
    await runAction("search.return-file-set");
    await poll("return to the original file-set session", async () =>
        (await text("#filename")) === "file-set-a.bin" && (await text("#position")).includes("0000000000000000"));

    await runAction("search.files");
    await configureFileSet(["file-set-a.bin"], "GG", null, true);
    await poll("the explicit invalid file-set outcome", async () =>
        (await text("#dialog-title")) === "File-set search results" &&
        (await text("#dialog-form pre")).includes("failed"));
    assert.match(await text("#dialog-form pre"), /'G' is not a hex digit/);
    await clickFormButton("Close");

    await runAction("search.replace");
    assert.equal(await text("#dialog-title"), "Replace in selected files");
    await chooseFileSetHex(true);
    assert.deepEqual(await pasteActiveDialogText("63 61 74"), ["63 61 74", 8, 8, true, true, ""]);
    await selectDialogText(1, 0, 0);
    assert.deepEqual(await pasteActiveDialogText("??"),
        ["", 0, 0, true, true, "Paste is outside the active field syntax"]);
    assert.deepEqual(await pasteActiveDialogText("64 6F 67"), ["64 6F 67", 8, 8, true, true, ""]);
    assert.match(await text("#dialog-form pre"), /Replacement: Hex bytes · 64 6F 67/);
    await configureFileSet(["file-set-a.bin", "file-set-b.bin", "file-set-c.bin"], null, null, true);
    await poll("the reviewed replacement hits", async () =>
        (await text("#dialog-title")) === "Reviewed file-set replacement" &&
        await evaluate('document.querySelectorAll(\'#dialog-form input[type="checkbox"]\').length === 3'));
    await evaluate(`(() => {
        const label = [...document.querySelectorAll("#dialog-form label")]
            .find((candidate) => candidate.textContent.includes("file-set-a.bin") &&
                candidate.textContent.includes("0000000000000006"));
        label.querySelector('input[type="checkbox"]').checked = false;
        [...document.querySelectorAll("#dialog-form button")]
            .find((button) => button.textContent === "Apply reviewed replacements").click();
    })()`);
    await poll("the separate reviewed file-set exports", () => evaluate(`(() => {
        const links = [...document.querySelectorAll("#dialog-form a[download]")];
        const summary = document.querySelector("#dialog-form pre")?.textContent ?? "";
        return links.length === 2 && summary.includes("patched copy ready") &&
            !summary.includes("staged ·") && !summary.includes("applying");
    })()`), 30_000);
    await evaluate(`for (const link of document.querySelectorAll("#dialog-form a[download]")) link.click()`);
    assert.deepEqual(await downloadBytes("file-set-a.bin.patched", fileSetAOriginal.length), Buffer.from("dog A cat"));
    assert.deepEqual(await downloadBytes("file-set-b.bin.patched", fileSetBOriginal.length), Buffer.from("xx dog yy"));
    assert.deepEqual(await readFile(fileSetA), fileSetAOriginal);
    assert.deepEqual(await readFile(fileSetB), fileSetBOriginal);
    assert.deepEqual(await readFile(fileSetC), fileSetCOriginal);
    console.log("PASS: Chromium bounded paste in structural edit, instruction search, and file-set Find and Replace while keeping explicit confirmation and exact result bytes.");
    await clickFormButton("Close");

    await evaluate(`(() => {
        globalThis.fileSetCommandsForTest = [];
        const post = Worker.prototype.postMessage;
        globalThis.restoreFileSetObserverForTest = () => { Worker.prototype.postMessage = post; };
        Worker.prototype.postMessage = function(message, ...options) {
            if (message?.command?.action?.startsWith("file_set_")) {
                globalThis.fileSetCommandsForTest.push(message.command.action);
            }
            return Reflect.apply(post, this, [message, ...options]);
        };
    })()`);
    await runAction("search.files");
    await configureFileSet(["file-set-cancel.bin"], "FF", null, true);
    await poll("the cancelable file-set scan", async () =>
        (await text("#dialog-title")) === "Search selected files" &&
        await evaluate(`[...document.querySelectorAll("#dialog-form button")]
            .some((button) => button.textContent === "Cancel scan")`));
    await clickFormButton("Cancel scan");
    await poll("the canceled file-set panel", () => evaluate('document.querySelector("#popup").hidden'));
    await poll("the file-set cancel request", () => evaluate(
        'globalThis.fileSetCommandsForTest.includes("file_set_search_cancel")'));
    await evaluate("globalThis.restoreFileSetObserverForTest()");
    assert.equal((await readFile(fileSetCancel)).length, 32 * 1024 * 1024);

    await runAction("edit.discard");
    await poll("the discarded first file-set transaction", async () => !(await text("#position")).includes("EDITMODE"));
    await runAction("file.history");
    await evaluate(`[...document.querySelectorAll("#dialog-form button")]
        .find((button) => button.textContent.includes("file-set-b.bin")).click()`);
    await poll("the second applied file-set session", async () => (await text("#filename")) === "file-set-b.bin");
    await runAction("edit.discard");
    await poll("the discarded second file-set transaction", async () => !(await text("#position")).includes("EDITMODE"));
    console.log("PASS: Chromium searched an explicit file set, revalidated navigation, reported failure and cancellation, applied reviewed exclusions, exported exact independent copies, and left every source File unchanged.");

    // Run the intentionally failed-worker scenario last. A dirty document must
    // keep its beforeunload protection; this isolated browser needs no reload.
    const failureFixture = join(directory, "failed-worker.bin");
    const failureOriginal = Buffer.from("ABCDEF");
    await writeFile(failureFixture, failureOriginal);
    await evaluate(`(() => {
        const post = Worker.prototype.postMessage;
        Worker.prototype.postMessage = function(message, ...options) {
            if (message?.kind === "open" && message.file?.name === "failed-worker.bin") {
                globalThis.failureWorkerForTest = this;
                Worker.prototype.postMessage = post;
            }
            return Reflect.apply(post, this, [message, ...options]);
        };
    })()`);
    await selectFile("#file", failureFixture);
    await mode("Hex");
    await runAction("edit.begin");
    await poll("the failure-path edit transaction", async () => (await text("#position")).includes("EDITMODE"));
    await cdpKey("5", "Digit5", 0, "5");
    await poll("the pending edit before worker failure", async () => (await text("#position")).includes("EDITMODE *"));
    await openActions();
    assert.equal(await evaluate(`document.querySelector(${JSON.stringify(actionButton("file.save-copy"))}).disabled`), false);
    // Terminate only this disposable test worker, then explicitly inject its
    // error event. This exercises the application's failure path, not an OS crash.
    await evaluate(`(() => {
        globalThis.failedWorkerMessagesForTest = [];
        const post = Worker.prototype.postMessage;
        globalThis.restoreWorkerObserverForTest = () => { Worker.prototype.postMessage = post; };
        Worker.prototype.postMessage = function(message, ...options) {
            globalThis.failedWorkerMessagesForTest.push(message.kind);
            return Reflect.apply(post, this, [message, ...options]);
        };
        globalThis.failureWorkerForTest.terminate();
        globalThis.failureWorkerForTest.dispatchEvent(new Event("error"));
    })()`);
    const failedWorkerStatus = await text("#status");
    assert.match(failedWorkerStatus, /worker stopped/i);
    await click(actionButton("file.save-copy"));
    assert.equal(await evaluate(`document.querySelector(${JSON.stringify(actionButton("file.save-copy"))}).disabled`), true);
    assert.match(await text(`${actionButton("file.save-copy")} .action-unavailable`), /worker stopped/i);
    assert.equal(await text("#status"), failedWorkerStatus);
    assert.equal(await evaluate('document.querySelector("#download").hidden'), true);
    assert.deepEqual(await evaluate("globalThis.failedWorkerMessagesForTest"), []);
    assert.deepEqual(await readFile(failureFixture), failureOriginal);
    await evaluate("globalThis.restoreWorkerObserverForTest()");
    console.log("PASS: Chromium rejected a stale Save action after a synthetic worker failure and retained its visible reason and exact original bytes.");
    assert(browserActions.every(({ method, url }) =>
        method === "GET" && (url.startsWith(`${base}/`) || url.startsWith(`blob:${base}/`))));
    assert(requests.every(([method, url]) => method === "GET" && (assets.has(url) || url === "/favicon.ico")));
    console.log("PASS: Chromium requested only packaged same-origin assets and blob downloads; ordinary use required no application network service.");
    // A fresh worker that fetched the module itself could stall in Chrome 120 (#568).
    const sessionWorkers = requests.filter(([, url]) => url === "/worker.mjs").length;
    assert.equal(wasmRequestCount() - firstDocumentWasmRequests, 1);
    assert(sessionWorkers > 1, `only ${sessionWorkers} file-session worker started`);
    console.log(`PASS: Chromium fetched the editor module once and shared it with ${sessionWorkers} file-session workers.`);
    console.log("PASS: Chromium preserved Hex viewport rows and focus through nibble edits and undo/redo, and downloaded exact bytes after resize.");
    console.log("PASS: Chromium preflighted and replayed a portable macro, kept the source unchanged, and downloaded exact patched bytes.");
    console.log("PASS: Chromium opened a local file, switched Text/Hex/Decode, followed and returned from a branch, assembled an instruction, searched and canceled a scan, edited with undo/redo, canceled a download, downloaded exact screen and patch bytes, ran a local extension with exact output, and replayed a named edit and download above 4 GiB.");
} catch (error) {
    process.stderr.write(stderr);
    throw error;
} finally {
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
    // Chromium subprocesses can hold the inherited diagnostic pipe open.
    browser?.stderr?.destroy();
    server.close();
    lookup.close();
    lookup.closeAllConnections();
    await rm(directory, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
