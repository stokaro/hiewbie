// Test-only observation of the HEM worker boundary on Linux Chromium runners.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";

export const metricsChannel = "hiewbie-hem-qualification";

export function instrumentHemWorker(source) {
    return `
const metrics = new BroadcastChannel(${JSON.stringify(metricsChannel)});
const startedAt = performance.now();
let linearMemory;
let exchangeCalls = 0;
let notificationCalls = 0;
let copiedBytes = 0;
let phase;
const instantiateWasm = WebAssembly.instantiate.bind(WebAssembly);
WebAssembly.instantiate = async (module, imports) => {
    const { hem_exchange, hem_notify } = imports.hiewbie;
    imports.hiewbie.hem_exchange = (request, length, reply, capacity) => {
        exchangeCalls++;
        const result = hem_exchange(request, length, reply, capacity);
        copiedBytes += 2 * length + Math.max(0, result);
        return result;
    };
    imports.hiewbie.hem_notify = (message, length) => {
        notificationCalls++;
        return hem_notify(message, length);
    };
    const instance = await instantiateWasm(module, imports);
    linearMemory = instance.exports.memory;
    return instance;
};
const sendFrame = self.postMessage.bind(self);
self.postMessage = (message, ...options) => {
    if (message.kind === "ready") {
        metrics.postMessage({
            phase: "ready",
            milliseconds: performance.now() - startedAt,
            linearBytes: linearMemory.buffer.byteLength,
        });
    } else if (message.kind === "frame") {
        copiedBytes += message.frame.byteLength;
        if (phase === "unload") {
            metrics.postMessage({
                phase, linearBytes: linearMemory.buffer.byteLength,
                exchangeCalls, notificationCalls, copiedBytes,
            });
        }
    }
    sendFrame(message, ...options);
};
${source}
const receive = self.onmessage;
self.onmessage = (event) => {
    const message = event.data;
    phase = message.kind;
    if (phase === "initialize") {
        copiedBytes += message.bytes.byteLength + message.grant.byteLength +
            new TextEncoder().encode(message.name).length;
    }
    return receive(event);
};
`;
}

// Sum the browser and its descendants. RSS includes shared mappings in each
// process that uses them, so the sum is not a unique-physical-memory estimate.
export function browserRssBytes(browserPid) {
    const processes = execFileSync("ps", ["-e", "-o", "pid=,ppid=,rss="], { encoding: "utf8" })
        .trim().split("\n").map((line) => line.trim().split(/\s+/).map(Number));
    const included = new Set([browserPid]);
    while (true) {
        const count = included.size;
        for (const [pid, parent] of processes) {
            if (included.has(parent)) included.add(pid);
        }
        if (included.size === count) break;
    }
    return 1024 * processes.reduce((total, [pid, , rss]) => total + (included.has(pid) ? rss : 0), 0);
}

export function timings(values) {
    const sorted = [...values].sort((a, b) => a - b);
    const percentile = (fraction) => Number(sorted[Math.ceil(fraction * sorted.length) - 1].toFixed(3));
    return { samples: sorted.length, p50_ms: percentile(0.5), p95_ms: percentile(0.95) };
}

export function artifactIdentity(bytes) {
    return { bytes: bytes.length, sha256: createHash("sha256").update(bytes).digest("hex") };
}
