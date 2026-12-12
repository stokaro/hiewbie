import init, { new_emulator, Status } from "./glue.js";

const MAX_FILE_BYTES = 64 * 1024;
const MAX_OUTPUT = 64 * 1024;
const INSTRUCTION_BUDGET = 500_000;
const GUEST_PATHS = new Set(["peentrypointhere.hem.dll", "xorblock.hem.dll"]);

class ReadOnlyFile {
    constructor(bytes) {
        this.bytes = bytes;
        this.position = 0;
    }

    info() { return BigInt(this.bytes.length); }

    seek(origin, offset) {
        const base = [0, this.bytes.length, this.position][origin];
        const next = base + offset;
        if (!Number.isSafeInteger(next) || next < 0 || next > this.bytes.length) {
            throw new RangeError("File seek outside the fixture");
        }
        this.position = next;
        return next;
    }

    read(buffer) {
        const present = this.bytes.subarray(this.position, this.position + buffer.length);
        buffer.set(present);
        this.position += present.length;
        return present.length;
    }

    write() { throw new Error("Fixture writes are unavailable"); }
}

async function replay({ wasm, executable, library, libraryName, budget = INSTRUCTION_BUDGET }) {
    if (!GUEST_PATHS.has(libraryName) || !Number.isInteger(budget) || budget <= 0 || budget > INSTRUCTION_BUDGET
        || [executable, library].some((file) => !(file instanceof Uint8Array) || file.length === 0 || file.length > MAX_FILE_BYTES)) {
        throw new Error("Invalid HEM fixture input");
    }
    const { memory } = await init({ module_or_path: wasm });
    const files = new Map([["probe.exe", executable], [libraryName, library]]);
    const output = new Uint8Array(MAX_OUTPUT);
    let stdoutBytes = 0;
    let loggedBytes = 0;
    const opened = new Set();
    const denied = [];
    function countLog(message) {
        loggedBytes += 1 + new TextEncoder().encode(message).length;
        if (loggedBytes + stdoutBytes > MAX_OUTPUT) throw new Error("HEM output limit");
    }
    const emulator = new_emulator({
        open(path, options) {
            const name = path.toLowerCase().replace(/^z:\\/, "");
            const readOnly = options.read && !options.write && !options.create && !options.create_new && !options.truncate;
            options.free();
            const bytes = files.get(name);
            if (!readOnly || !bytes) {
                countLog(path);
                denied.push(name);
                return null;
            }
            opened.add(name);
            return new ReadOnlyFile(bytes);
        },
        stdout(bytes) {
            if (loggedBytes + stdoutBytes + bytes.length > MAX_OUTPUT) throw new Error("HEM output limit");
            output.set(bytes, stdoutBytes);
            stdoutBytes += bytes.length;
        },
        log(_level, message) { countLog(message); },
        win32_trace(context, message) { countLog(context + message); },
        get_event() { return undefined; },
        ensure_timer() { throw new Error("Guest timers are unavailable"); },
        create_window() { throw new Error("Guest windows are unavailable"); },
        screen() { throw new Error("Guest graphics are unavailable"); },
        audio() { throw new Error("Guest audio is unavailable"); },
    });
    const started = performance.now();
    try {
        emulator.start_exe("Z:\\probe.exe", false);
        let status = Status.Running;
        while (status === Status.Running && emulator.instr_count < budget) {
            const before = emulator.instr_count;
            // Upstream run(1) enters its debugger single-step path, which does not update the batch counter.
            status = emulator.run(Math.max(2, Math.min(2048, budget - before)));
            if (status === Status.Running && emulator.instr_count === before) throw new Error("Guest made no progress");
        }
        return {
            status: status === Status.Exit ? "exit" : status === Status.Running ? "instruction-limit" : Status[status],
            exitCode: status === Status.Exit ? emulator.exit_code : null,
            instructions: emulator.instr_count,
            wallMs: performance.now() - started,
            memoryBytes: memory.buffer.byteLength,
            stdout: new TextDecoder("ascii").decode(output.subarray(0, stdoutBytes)),
            opened: [...opened],
            denied,
        };
    } finally {
        emulator.free();
    }
}

self.onmessage = async ({ data }) => {
    try {
        self.postMessage(await replay(data));
    } catch (error) {
        self.postMessage({ status: "error", error: String(error) });
    }
};
