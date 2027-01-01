// Runs inside the editor's module. It drives the editor through the functions
// that its buttons and keys call, and reports once.
const report = { shared_memory: crossOriginIsolated, agent: navigator.userAgent };
const step = (name) => window.ipc.postMessage(`step: ${name}`);
const until = async (label, test, limit = 60_000) => {
    const end = performance.now() + limit;
    step(label);
    while (performance.now() < end) {
        const result = test();
        if (result) return result;
        await new Promise((resolve) => setTimeout(resolve, 5));
    }
    throw new Error(`timed out: ${label}; status: ${status.textContent}`);
};
const timed = async (name, work) => {
    step(name);
    const start = performance.now();
    const result = await work();
    report[name] = Math.round(performance.now() - start);
    return result;
};
const rows = () => [...document.querySelectorAll("#viewport .row")].map((row) => row.textContent);
const at = (offset) => send("goto", { input: offset.toString(16) });
try {
    report.page_ms = Math.round(performance.now());
    await timed("open_ms", async () => {
        startSession(hostMeta, true, "hex");
        await until("the first frame", () => frame?.mode === "Hex" && rows().length);
    });
    report.first_row = rows()[0];
    const size = hostMeta.size;
    await timed("go_to_end_ms", () => at(size - 1));
    report.cursor_at_end = frame.cursor;
    const jumps = 200;
    await timed("200_random_jumps_ms", async () => {
        for (let index = 0; index < jumps; index++) await at(Math.floor(size * ((index * 0.618034) % 1)));
    });

    if (hostExtension) {
        activeSession.worker.postMessage({ kind: "extension_load", file: new File([hostExtension], "same-bytes.hxe") });
        await until("the registered plugin", () => status.textContent.includes("registered"));
        await at(0);
        await send("run_extension_command", { id: "extension.same-bytes.open", arguments: [] });
        const list = document.querySelector("#extension-resident");
        await until("the resident plugin view", () => !list.hidden && list.querySelectorAll("#extension-resident-view > button").length);
        report.plugin_rows = [...list.querySelectorAll("#extension-resident-view > button")].map((row) => row.textContent);
        await at(0x18);
        await until("the plugin view after a move", () => list.textContent.includes("00000040"));
        report.plugin_follows = true;
    }

    await at(8);
    // The engine takes no edit while a plugin that follows the cursor runs.
    await until("the end of the plugin run", () => !frame.extension_run);
    await send("begin");
    await until("the edit", () => frame.editing);
    await send("named", { id: "edit.write-byte", arguments: { byte: 0xE7 } });
    await until("the changed byte", () => frame.dirty);
    await timed("save_ms", async () => {
        const saved = new Promise((resolve, reject) => activeSession.worker.addEventListener("message", ({ data }) => {
            if (data.kind === "committed") resolve();
            if (["error", "commit_failed", "commit_canceled"].includes(data.kind)) reject(new Error(data.text ?? data.kind));
        }));
        activeSession.worker.postMessage({ kind: "commit" });
        await saved;
    });
    await until("the frame after the save", () => frame.dirty === false);
    report.modified_after_save = frame.session_modified;

    await timed("reopen_ms", async () => {
        const meta = await (await fetch("/host/file")).json();
        openSessionFile(activeSession, meta, true, "hex");
        await until("the reopened file", () => frame?.cursor.endsWith("0000") && rows().length);
    });
    report.row_after_reopen = rows()[0];

    // A sparse file of many gigabytes is for the jumps and the save.
    if (size <= 2 ** 31) {
        await timed("search_whole_file_ms", async () => {
            await send("search", { input: "DE AD BE EF 01 02 03 04", hex: true, backward: false, insensitive: false, block: false });
            await until("the end of the search", () => !frame.searching, 600_000);
        });
        report.search_status = status.textContent;
    }
} catch (error) {
    report.error = `${error} ${error.stack ?? ""}`;
}
report.status = status.textContent;
window.ipc.postMessage(JSON.stringify(report, null, 1));
