import init, { new_emulator, Status } from "./glue.js";

const MAX_FILE_BYTES = 64 * 1024;
const MAX_OUTPUT = 64 * 1024;
const MAX_ERROR_TRACE = 4 * 1024;
const MAX_FILE_READ_BYTES = 192 * 1024;
const MAX_OPEN_CALLS = 32;
const INSTRUCTION_BUDGET = 500_000;
const PROMPT_BUDGET_MS = 5_000;
const GUEST_PATHS = new Set(["peentrypointhere.hem.dll", "xorblock.hem.dll"]);

class ReadOnlyFile {
    constructor(bytes, countRead) {
        this.bytes = bytes;
        this.countRead = countRead;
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
        this.countRead(present.length);
        buffer.set(present);
        this.position += present.length;
        return present.length;
    }

    write() { throw new Error("Fixture writes are unavailable"); }
}

async function replay({ wasm, executable, library, libraryName, budget = INSTRUCTION_BUDGET, promptBuffer, documentBytes }) {
    if (!GUEST_PATHS.has(libraryName) || !Number.isInteger(budget) || budget <= 0 || budget > INSTRUCTION_BUDGET
        || [executable, library].some((file) => !(file instanceof Uint8Array) || file.length === 0 || file.length > MAX_FILE_BYTES)) {
        throw new Error("Invalid HEM fixture input");
    }
    let response;
    if (promptBuffer !== undefined) {
        if (!(promptBuffer instanceof SharedArrayBuffer) || promptBuffer.byteLength !== Int32Array.BYTES_PER_ELEMENT) {
            throw new Error("Invalid prompt buffer");
        }
        response = new Int32Array(promptBuffer);
    }
    const { memory } = await init({ module_or_path: wasm });
    const files = new Map([["probe.exe", executable], [libraryName, library]]);
    if (documentBytes !== undefined) {
        if (!(documentBytes instanceof Uint8Array) || documentBytes.length !== 1024) {
            throw new Error("Invalid HEM editor snapshot");
        }
        files.set("hem-document", documentBytes);
    }
    const output = new Uint8Array(MAX_OUTPUT);
    let stdoutBytes = 0;
    let loggedBytes = 0;
    let fileReadBytes = 0;
    let openCalls = 0;
    let promptOpened = false;
    let promptTimedOut = false;
    let promptWaitMs = 0;
    const opened = new Set();
    const denied = [];
    function countRead(bytes) {
        if (bytes > MAX_FILE_READ_BYTES - fileReadBytes) throw new Error("HEM file read limit");
        fileReadBytes += bytes;
    }
    function countLog(message) {
        loggedBytes += 1 + new TextEncoder().encode(message).length;
        if (loggedBytes + stdoutBytes > MAX_OUTPUT) throw new Error("HEM output limit");
    }
    const emulator = new_emulator({
        open(path, options) {
            const name = path.toLowerCase().replace(/^z:\\/, "");
            const readOnly = options.read && !options.write && !options.create && !options.create_new && !options.truncate;
            options.free();
            if (++openCalls > MAX_OPEN_CALLS) throw new Error("HEM file open limit");
            if (readOnly && name === "hem-prompt" && response && !promptOpened) {
                promptOpened = true;
                opened.add(name);
                const reply = new ReadOnlyFile(new Uint8Array(1), countRead);
                const read = reply.read.bind(reply);
                reply.read = (buffer) => {
                    if (reply.position === 0 && buffer.length !== 0) {
                        if (Atomics.load(response, 0) !== 0) throw new Error("Prompt reply arrived before the request");
                        const started = performance.now();
                        self.postMessage({ phase: "prompt" });
                        const outcome = Atomics.wait(response, 0, 0, PROMPT_BUDGET_MS);
                        promptWaitMs = performance.now() - started;
                        const answer = Atomics.load(response, 0);
                        if (outcome === "timed-out") {
                            promptTimedOut = true;
                            return 0;
                        }
                        if (answer !== 1 && answer !== 2) throw new Error("Invalid HEM prompt reply");
                        reply.bytes[0] = answer === 1 ? 89 : 78; // ASCII Y or N
                    }
                    return read(buffer);
                };
                return reply;
            }
            const bytes = files.get(name);
            if (!readOnly || !bytes) {
                countLog(path);
                denied.push(name);
                return null;
            }
            opened.add(name);
            return new ReadOnlyFile(bytes, countRead);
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
    const stdout = () => new TextDecoder("ascii").decode(output.subarray(0, stdoutBytes));
    let status = Status.Running;
    try {
        emulator.start_exe("Z:\\probe.exe", false);
        self.postMessage({ phase: "loaded" });
        while (status === Status.Running && emulator.instr_count < budget) {
            const before = emulator.instr_count;
            // Upstream run(1) enters its debugger single-step path, which does not update the batch counter.
            status = emulator.run(Math.max(2, Math.min(2048, budget - before)));
            if (status === Status.Running && emulator.instr_count === before) throw new Error("Guest made no progress");
        }
    } catch (error) {
        // A trapped import can leave the Rust value borrowed. Only report host
        // counters and diagnostics; the parent will terminate this worker.
        const trace = stdout();
        return { status: "error", error: String(error).slice(0, MAX_ERROR_TRACE),
            stdout: trace.slice(0, MAX_ERROR_TRACE),
            reportedProposal: /^(?:patch |staged bytes match)/m.test(trace), fileReadBytes, openCalls,
            opened: [...opened], denied };
    }
    const result = {
        status: status === Status.Exit ? "exit" : status === Status.Running ? "instruction-limit" : Status[status],
        exitCode: status === Status.Exit ? emulator.exit_code : null,
        instructions: emulator.instr_count,
        wallMs: performance.now() - started,
        promptWaitMs,
        promptTimedOut,
        memoryBytes: memory.buffer.byteLength,
        fileReadBytes,
        openCalls,
        stdout: stdout(),
        opened: [...opened],
        denied,
    };
    emulator.free();
    return result;
}

self.onmessage = async ({ data }) => {
    self.onmessage = null;
    try {
        self.postMessage(await replay(data));
    } catch (error) {
        self.postMessage({ status: "error", error: String(error) });
    }
};
