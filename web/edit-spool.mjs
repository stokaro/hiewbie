// Immutable import snapshots retained by the shared document and undo history.
const PAGE_BYTES = 64 * 1024;
const MAX_STAGED_BYTES = 256 * 1024 * 1024;
const MAX_SNAPSHOTS = 64;
const STALE_SWEEP_LIMIT = 128;
const SNAPSHOT_NAME = /^hiewbie-[a-f0-9-]{36}\.snapshot$/u;
const lockName = (name) => "hiewbie-edit-snapshot:" + name;
const snapshots = new Map();
let retained = 0;
let nextId = 1;
let directoryPromise;

async function spoolDirectory() {
    if (!navigator.storage?.getDirectory || !navigator.locks) {
        throw new Error("Block import needs origin-private browser storage in a secure context.");
    }
    const root = await navigator.storage.getDirectory();
    const directory = await root.getDirectoryHandle("hiewbie-imports", { create: true });
    let scanned = 0;
    for await (const [name, entry] of directory.entries()) {
        if (++scanned > STALE_SWEEP_LIMIT) break;
        if (entry.kind !== "file" || !SNAPSHOT_NAME.test(name)) continue;
        // A live edit, including another tab's undo history, holds this lock.
        await navigator.locks.request(lockName(name), { ifAvailable: true }, async (lock) => {
            if (lock) await directory.removeEntry(name).catch(() => {});
        });
    }
    return directory;
}

function acquire(name) {
    return new Promise((resolve, reject) => {
        navigator.locks.request(lockName(name), () => new Promise((release) => {
            resolve(release);
        })).catch(reject);
    });
}

async function erase(entry) {
    try {
        entry.access?.close();
        await entry.directory.removeEntry(entry.name);
    } catch {
        // If a worker or browser exits before removal, the next sweep can
        // reclaim this entry after the lock is released.
    } finally {
        entry.release();
    }
}

export function readSnapshot(id, offset, output) {
    const entry = snapshots.get(id);
    if (!entry || offset < 0n || offset + BigInt(output.length) > BigInt(entry.length)) return -1;
    return entry.access.read(output, { at: Number(offset) });
}

export function releaseSnapshot(id) {
    const entry = snapshots.get(id);
    if (!entry) return Promise.resolve();
    snapshots.delete(id);
    retained -= entry.length;
    return erase(entry);
}

export async function releaseAllSnapshots() {
    await Promise.all([...snapshots.keys()].map(releaseSnapshot));
}

export async function stageSnapshot(file, offset, length, task, progress) {
    if (snapshots.size >= MAX_SNAPSHOTS || length > MAX_STAGED_BYTES - retained || nextId > 0xffffffff) {
        throw new Error("Browser import storage is full. Close or discard unused edit history.");
    }
    try {
        directoryPromise ??= spoolDirectory();
        const directory = await directoryPromise;
        const { quota, usage } = await navigator.storage.estimate();
        if (Number.isFinite(quota) && Number.isFinite(usage) && length > quota - usage) {
            throw new DOMException("Insufficient browser import storage", "QuotaExceededError");
        }
        if (task.canceled) return null;
        const name = "hiewbie-" + crypto.randomUUID() + ".snapshot";
        const release = await acquire(name);
        const entry = { directory, name, release, length };
        let transferred = false;
        try {
            const handle = await directory.getFileHandle(name, { create: true });
            entry.access = await handle.createSyncAccessHandle();
            for (let at = 0; at < length;) {
                if (task.canceled) return null;
                const count = Math.min(PAGE_BYTES, length - at);
                const bytes = new Uint8Array(await file.slice(offset + at, offset + at + count).arrayBuffer());
                if (bytes.length !== count) throw new Error("The selected block import file was unreadable or truncated.");
                let written = 0;
                while (written < count) {
                    const step = entry.access.write(bytes.subarray(written), { at: at + written });
                    if (!Number.isInteger(step) || step <= 0 || step > count - written) {
                        throw new DOMException("The import snapshot could not be written", "QuotaExceededError");
                    }
                    written += step;
                }
                at += count;
                if (at === length || at % (16 * PAGE_BYTES) === 0) {
                    progress(at, length);
                    await new Promise((resolve) => setTimeout(resolve, 0));
                }
            }
            if (task.canceled) return null;
            entry.access.flush();
            if (entry.access.getSize() !== length) throw new Error("The import snapshot length changed.");
            const id = nextId++;
            snapshots.set(id, entry);
            retained += length;
            transferred = true;
            return id;
        } finally {
            if (!transferred) await erase(entry);
        }
    } catch (error) {
        directoryPromise = undefined;
        if (error?.name === "QuotaExceededError") {
            throw new Error("Not enough browser storage for this block import.");
        }
        throw error;
    }
}
