// Additive browser chrome. All editor operations stay in terminal.mjs and its
// existing worker/transaction routes; this module never reads a selected file.

/** A deterministic, redistributable ELF64 example. It is inspected, never run. */
export function createSampleFile() {
    const bytes = new Uint8Array(512);
    const view = new DataView(bytes.buffer);
    bytes.set([0x7f, 0x45, 0x4c, 0x46, 2, 1, 1]);
    view.setUint16(16, 2, true);
    view.setUint16(18, 62, true);
    view.setUint32(20, 1, true);
    view.setBigUint64(24, 0x400100n, true);
    view.setBigUint64(32, 64n, true);
    view.setUint16(52, 64, true);
    view.setUint16(54, 56, true);
    view.setUint16(56, 1, true);
    view.setUint16(58, 64, true);
    view.setUint32(64, 1, true); // One PT_LOAD segment.
    view.setUint32(68, 5, true); // Read + execute metadata, no actual execution.
    view.setBigUint64(80, 0x400000n, true);
    view.setBigUint64(88, 0x400000n, true);
    view.setBigUint64(96, BigInt(bytes.length), true);
    view.setBigUint64(104, BigInt(bytes.length), true);
    view.setBigUint64(112, 4096n, true);
    // mov eax, 42; add eax, 7; cmp eax, 49; jne +1; ret; xor eax,eax; ret.
    bytes.set([0xb8, 0x2a, 0, 0, 0, 0x83, 0xc0, 7, 0x83, 0xf8, 0x31, 0x75, 1, 0xc3, 0x31, 0xc0, 0xc3], 0x100);
    bytes.set(new TextEncoder().encode("Hello, binary explorer.\nThis sample was generated locally by hiewbie.\nTry Hex, Code, Headers, Search, and an edit.\n"), 0x140);
    return new File([bytes], "hello-x86_64.elf", { type: "application/octet-stream", lastModified: 0 });
}

const preferenceKey = "hiewbie.web.preferences";
function readPreferences() {
    const defaults = { palette: "modern", workspaceMode: "browser" };
    try {
        const saved = JSON.parse(localStorage.getItem(preferenceKey));
        if (saved?.version === 1) return {
            palette: ["modern", "classic"].includes(saved.palette) ? saved.palette : defaults.palette,
            workspaceMode: ["browser", "terminal"].includes(saved.workspaceMode) ? saved.workspaceMode : defaults.workspaceMode,
        };
    } catch { /* Restricted storage or invalid preferences use the default. */ }
    return defaults;
}

function savePreferences() {
    try {
        localStorage.setItem(preferenceKey, JSON.stringify({
            version: 1, palette: document.body.dataset.palette,
            workspaceMode: document.body.dataset.workspaceMode,
        }));
    } catch { /* Optional presentation preferences only. */ }
}

function formatSize(bytes) {
    if (!Number.isSafeInteger(bytes) || bytes < 0) return "—";
    if (bytes < 1024) return `${bytes.toLocaleString("en-US")} bytes`;
    const units = ["KiB", "MiB", "GiB", "TiB"];
    let value = bytes / 1024;
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) { value /= 1024; unit++; }
    return `${value.toFixed(value >= 10 ? 1 : 2)} ${units[unit]}`;
}

function icon(name) {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.classList.add("icon");
    svg.setAttribute("aria-hidden", "true");
    const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
    use.setAttribute("href", `#i-${name}`);
    svg.append(use);
    return svg;
}

export function createWorkbench(api) {
    const byId = (id) => document.getElementById(id);
    const preferences = readPreferences();
    // Packaged provenance describes this build, not a separately fetched
    // "latest" revision. It never contains or transmits local file metadata.
    fetch(new URL("./build-info.json", import.meta.url), { credentials: "same-origin" })
        .then((response) => response.ok ? response.json() : null)
        .then((metadata) => {
            if (!metadata || !/^[a-f0-9]{40}$/i.test(metadata.commit || "")) return;
            const commit = metadata.commit.toLowerCase();
            const source = `https://github.com/stokaro/hiewbie/commit/${commit}`;
            if (metadata.source_url !== source || metadata.channel !== "development") return;
            const branch = typeof metadata.branch === "string" && /^[a-z0-9._/-]{1,120}$/i.test(metadata.branch)
                ? metadata.branch : "development";
            const badge = byId("build-revision");
            badge.href = source;
            badge.textContent = `${branch}@${commit.slice(0, 7)}`;
            badge.title = `Development build · ${branch} · ${commit}`;
        })
        .catch(() => { /* An incomplete local copy still opens the editor. */ });
    let current;
    let sessionSignature = "";
    let dragDepth = 0;
    let announcementTimer;
    const controls = {
        open: ["shell-open", "shell-open-welcome", "shell-open-toolbar"],
        sample: ["shell-sample", "sidebar-sample"],
        sessions: ["shell-sessions"], help: ["shell-shortcuts"],
        search: ["shell-search"], goto: ["shell-goto"], analysis: ["shell-analysis"],
        commands: ["shell-commands"], edit: ["shell-edit"], download: ["shell-download"],
        editActions: ["shell-edit-actions"],
        cancel: ["shell-cancel-operation"],
        patches: ["shell-patches"], retry: ["shell-retry"],
    };
    const action = { ...api, sample: () => api.sample(createSampleFile()), editActions: () => api.commands("Edit") };
    for (const [name, ids] of Object.entries(controls)) {
        for (const id of ids) byId(id)?.addEventListener("click", () => {
            if (!byId(id).disabled && !current?.modal) action[name]?.();
        });
    }
    const modeButtons = [...document.querySelectorAll("[data-shell-mode]")];
    for (const control of modeButtons) control.addEventListener("click", () => {
        if (!control.disabled && !current?.modal) api.mode(control.dataset.shellMode);
    });

    const paletteButton = byId("shell-palette");
    const setPalette = (palette, save = false) => {
        document.body.dataset.palette = palette;
        const classic = palette === "classic";
        paletteButton.setAttribute("aria-pressed", String(classic));
        paletteButton.setAttribute("aria-label", classic ? "Use modern terminal colors" : "Use classic terminal colors");
        paletteButton.querySelector("span").textContent = classic ? "Modern colors" : "Classic colors";
        if (save) savePreferences();
    };
    setPalette(preferences.palette);
    paletteButton.addEventListener("click", () => setPalette(document.body.dataset.palette === "classic" ? "modern" : "classic", true));
    const workspaceModeButton = byId("shell-workspace-mode");
    const setWorkspaceMode = (mode, save = false) => {
        document.body.dataset.workspaceMode = mode;
        workspaceModeButton.setAttribute("aria-pressed", String(mode === "terminal"));
        workspaceModeButton.title = mode === "terminal"
            ? "Classic shortcuts are on. Return to browser actions without changing your file or edits."
            : "Enable classic keyboard shortcuts and function keys without changing your file or edits.";
        if (save) savePreferences();
        if (current) update(current);
        api.workspaceModeChanged?.();
    };
    setWorkspaceMode(preferences.workspaceMode);
    workspaceModeButton.addEventListener("click", () => setWorkspaceMode(
        document.body.dataset.workspaceMode === "terminal" ? "browser" : "terminal", true));

    function announce(message) {
        const box = byId("shell-announcement");
        box.textContent = message;
        box.hidden = false;
        clearTimeout(announcementTimer);
        announcementTimer = setTimeout(() => { box.hidden = true; }, 5000);
    }
    const fullscreen = byId("shell-fullscreen");
    fullscreen.disabled = !document.fullscreenEnabled;
    fullscreen.addEventListener("click", async () => {
        try {
            if (document.fullscreenElement) await document.exitFullscreen();
            else await document.documentElement.requestFullscreen();
            api.focus();
        } catch { announce("Fullscreen is unavailable in this browser window. The editor remains ready to use."); }
    });
    document.addEventListener("fullscreenchange", () => {
        fullscreen.setAttribute("aria-label", document.fullscreenElement ? "Leave fullscreen" : "Enter fullscreen");
        fullscreen.title = document.fullscreenElement ? "Leave fullscreen" : "Fullscreen";
    });

    const dropOverlay = byId("file-drop-overlay");
    const canOpen = () => current?.ready && !current.modal && !current.exporting && !current.frame?.replaying;
    document.addEventListener("keydown", (event) => {
        if (event.defaultPrevented || event.altKey || event.shiftKey
            || !(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== "o"
            || !canOpen()) return;
        // Keep the terminal's existing Ctrl+O route. Shell focus, and macOS
        // Command+O, use the same local picker instead of the browser's Open.
        if (event.target.closest("#terminal") && !event.metaKey) return;
        event.preventDefault();
        api.open();
    });
    const isFileDrag = (event) => [...(event.dataTransfer?.types ?? [])].includes("Files");
    window.addEventListener("dragenter", (event) => {
        if (!isFileDrag(event)) return;
        event.preventDefault();
        dragDepth++;
        if (canOpen()) dropOverlay.hidden = false;
    });
    window.addEventListener("dragover", (event) => {
        if (!isFileDrag(event)) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = canOpen() ? "copy" : "none";
    });
    window.addEventListener("dragleave", (event) => {
        if (!isFileDrag(event)) return;
        dragDepth = Math.max(0, dragDepth - 1);
        if (!dragDepth) dropOverlay.hidden = true;
    });
    window.addEventListener("drop", (event) => {
        if (!isFileDrag(event)) return;
        event.preventDefault();
        dragDepth = 0;
        dropOverlay.hidden = true;
        if (!canOpen()) { announce("Finish the current operation or close the dialog before opening another file."); return; }
        const files = [...event.dataTransfer.files];
        if (files.length) api.openFiles(files);
        else announce("Choose individual files. Dropped folders cannot be opened here.");
    });
    window.addEventListener("blur", () => { dragDepth = 0; dropOverlay.hidden = true; });

    function disable(name, disabled) {
        for (const id of controls[name]) byId(id).disabled = Boolean(disabled);
    }
    function updateSessions(state) {
        const signature = JSON.stringify(state.sessions.map((session) => [session.id, session.name, session.size, session.dirty, session.active]));
        if (signature === sessionSignature) return;
        sessionSignature = signature;
        const list = byId("session-list");
        if (!state.sessions.length) {
            const empty = document.createElement("li");
            empty.className = "no-sessions";
            const text = document.createElement("span");
            text.textContent = "Your files will appear here. They stay in this browser session.";
            empty.append(icon("file"), text);
            list.replaceChildren(empty);
            return;
        }
        const entries = state.sessions.map((session) => {
            const item = document.createElement("li");
            const control = document.createElement("button");
            control.type = "button";
            control.className = "session-entry";
            control.setAttribute("aria-current", String(session.active));
            control.title = `${session.name} · ${session.size.toLocaleString("en-US")} bytes${session.dirty ? " · pending edits" : ""}`;
            const text = document.createElement("span");
            text.className = "session-name";
            text.textContent = session.name;
            const detail = document.createElement("span");
            detail.className = "session-size";
            detail.textContent = session.dirty ? "Pending edits" : formatSize(session.size);
            const content = document.createElement("span");
            content.className = "session-description";
            content.append(text, detail);
            control.append(icon("file"), content);
            if (session.dirty) {
                const marker = document.createElement("span");
                marker.className = "dirty-dot";
                marker.setAttribute("aria-label", "Pending edits");
                control.append(marker);
            }
            control.addEventListener("click", () => { if (!current?.modal) api.session(session.id); });
            item.append(control);
            return item;
        });
        list.replaceChildren(...entries);
    }

    function update(state) {
        current = state;
        const { frame, file, ready, error, exporting, modal } = state;
        const terminalMode = document.body.dataset.workspaceMode === "terminal";
        const operationActive = Boolean(exporting || frame?.searching || frame?.replaying || [frame?.checksum_review, frame?.strings, frame?.logical, frame?.block_transfer].some((item) => item?.state === "scanning"));
        const busy = !ready || Boolean(error) || operationActive;
        workspaceModeButton.disabled = Boolean(busy || modal);
        document.body.classList.toggle("has-document", Boolean(frame));
        document.body.classList.toggle("has-pending-edits", Boolean(frame?.dirty));
        document.body.classList.toggle("editor-busy", Boolean(busy));
        byId("welcome").hidden = Boolean(frame);
        byId("welcome-loading").hidden = Boolean(error || (ready && !file));
        byId("welcome-loading-label").textContent = file ? `Opening ${file.name} locally…` : "Starting the WebAssembly engine…";
        byId("welcome-error").hidden = !error || Boolean(frame);
        byId("welcome-error-text").textContent = error || "";
        byId("engine-light").className = `engine-light${error ? " failed" : !ready ? " loading" : ""}`;
        byId("engine-status").textContent = error ? "Editor needs attention" : !ready ? "Starting WebAssembly" : busy ? "Working locally" : "WebAssembly ready";
        byId("edit-state").textContent = !frame ? "NO FILE OPEN" : frame.dirty ? "PENDING EDITS" : frame.editing ? "EDITING" : "VIEWING";
        byId("edit-state").classList.toggle("dirty", Boolean(frame?.dirty));
        byId("edit-label").textContent = frame?.editing ? "Editing" : "Edit";
        byId("shell-edit").hidden = !terminalMode && Boolean(frame?.editing || operationActive);
        byId("shell-edit-actions").hidden = terminalMode || !frame?.editing || operationActive;
        byId("shell-cancel-operation").hidden = !operationActive || modal;
        byId("shell-download").querySelector("span").textContent = exporting ? "Preparing…" : "Download copy";
        byId("shell-download").title = frame?.dirty
            ? terminalMode ? "Prepare a separate patched copy (F9 or Ctrl+S)" : "Prepare a separate edited copy"
            : "Stage an edit before preparing a separate copy";
        byId("shell-shortcuts").title = terminalMode ? "Keyboard shortcuts and commands (F1)" : "Help and available actions";
        byId("shell-search").title = terminalMode ? "Search bytes, text, or instructions (F7)" : "Search bytes, text, or instructions";
        byId("shell-goto").title = terminalMode ? "Go to a file offset or address (F5)" : "Go to a file offset or address";
        byId("shell-edit").title = terminalMode ? "Begin an edit transaction (F3)" : "Begin an edit transaction";
        byId("extension-menu").textContent = terminalMode ? "Hem" : "Extensions";
        byId("extension-menu").title = terminalMode ? "Portable extensions (F11 or Ctrl+N)" : "Portable extensions";
        byId("session-count").textContent = `${state.sessions.length} / 16`;
        byId("detail-size").textContent = file ? formatSize(file.size) : "—";
        byId("detail-size").title = file ? `${file.size.toLocaleString("en-US")} original bytes` : "";
        byId("detail-mode").textContent = frame?.mode === "Decode" ? "Code" : frame?.mode || "—";
        byId("detail-profile").textContent = frame?.profile || "—";
        byId("detail-offset").textContent = frame ? `0x${frame.cursor}` : "—";
        byId("detail-changes").textContent = !frame ? "No file open" : frame.dirty ? "Unsaved changes" : frame.editing ? "Edit transaction open" : "Original unchanged";
        byId("detail-changes").classList.toggle("pending", Boolean(frame?.dirty));
        byId("workspace-hint").textContent = terminalMode
            ? frame?.editing ? "F9 prepares a copy · Esc discards this transaction · Original unchanged" : "F1 for help · F9 for files · Your original is never overwritten"
            : "Ctrl/Cmd+K for Commands · Your files stay on this device";
        disable("open", !ready || exporting || frame?.replaying || modal);
        disable("sample", !ready || exporting || frame?.replaying || modal);
        disable("sessions", !ready || busy || modal);
        disable("help", !ready || busy || modal);
        for (const name of ["search", "goto", "analysis"]) disable(name, !frame || busy || modal || frame.editing);
        disable("commands", busy || modal);
        disable("editActions", !frame?.editing || busy || modal);
        disable("cancel", !ready || !operationActive || modal);
        disable("edit", !frame || frame.mode === "Text" || frame.editing || busy || modal);
        disable("download", !frame?.editing || !frame.dirty || busy || modal);
        disable("patches", !frame?.editing || !frame.dirty || busy || modal);
        disable("retry", !error || Boolean(frame));
        for (const control of modeButtons) {
            control.disabled = !frame || frame.editing || busy || modal;
            control.setAttribute("aria-pressed", String(Boolean(frame) && frame.mode.toLowerCase() === control.dataset.shellMode));
        }
        for (const region of document.querySelectorAll("[data-shell-inert]")) region.inert = modal;
        if (modal) dropOverlay.hidden = true;
        updateSessions(state);
    }
    return { update, announce };
}
