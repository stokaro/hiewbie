import { createWorkbench } from "./shell.mjs";
import { createActionPalette } from "./actions.mjs";
import { createContextMenu, createMenuBar } from "./context-menu.mjs";

// The editor and HXE do not depend on the build badge or the optional HEM worker.
const buildInfo = fetch(new URL("./build-info.json", import.meta.url), { credentials: "same-origin" })
    .then((response) => response.ok ? response.json() : null)
    .catch(() => null);
let hemUnavailableReason = "Checking this package for original HEM support.";
buildInfo.then((metadata) => {
    hemUnavailableReason = metadata?.legacy_hem !== true
        ? "This package does not include the opt-in original HEM worker."
        : !crossOriginIsolated || typeof SharedArrayBuffer !== "function"
            ? "Original HEM requires cross-origin isolation and SharedArrayBuffer. Check the server's COOP and COEP headers."
            : "";
    // Only live panels need the result. A dismissed panel must not be retained by a pending fetch.
    for (const panel of panelStack) panel.state?.refreshHem?.();
    dialogState?.refreshHem?.();
});

const terminal = document.querySelector("#terminal");
const viewport = document.querySelector("#viewport");
const inspector = document.querySelector("#inspector");
const filename = document.querySelector("#filename");
const position = document.querySelector("#position");
const status = document.querySelector("#status");
const keys = document.querySelector("#keys");
const fileInput = document.querySelector("#file");
const extensionMenu = document.querySelector("#extension-menu");
const extensionResidentToggle = document.querySelector("#extension-resident-toggle");
const extensionResident = document.querySelector("#extension-resident");
const extensionResidentBack = document.querySelector("#extension-resident-back");
const extensionResidentClose = document.querySelector("#extension-resident-close");
const extensionResidentTitle = document.querySelector("#extension-resident-title");
const extensionResidentSummary = document.querySelector("#extension-resident-summary");
const extensionResidentStopped = document.querySelector("#extension-resident-stopped");
const extensionResidentView = document.querySelector("#extension-resident-view");
const download = document.querySelector("#download");
const popup = document.querySelector("#popup");
const dialogTitle = document.querySelector("#dialog-title");
const dialogDocumentation = document.querySelector("#dialog-documentation");
const dialogForm = document.querySelector("#dialog-form");
const dialogBackdrop = document.createElement("div");
dialogBackdrop.id = "dialog-backdrop";
dialogBackdrop.hidden = true;
dialogBackdrop.setAttribute("aria-hidden", "true");
document.body.append(dialogBackdrop);
const MAX_SESSIONS = 16;
const MAX_FILE_SET_HITS = 4096;
const sessions = [];
let worker;
let activeSession;
let nextSessionId = 1;
const textMeter = document.createElement("canvas").getContext("2d");
const pointerHits = new WeakMap();
const pointerPreview = new Set();
let pointerPress;
let pointerCommit;
let pointerClick;
let frame;
let frameId;
let ready = false;
let commandCatalog = [];
let encodingCatalog = [];
let exporting = false;
let exportCanceled = false;
let modes = [];
const panelStack = [];
let dialogState;
let dialogDismissConfirmation;
let downloadUrl;
let downloadKind;
let documentVersion = 0;
let pendingAfterDownload;
let nextRequestId = 1;
let workbench;
let contextMenu;
let menuBar;
let pendingContextTarget;
let pendingEditExit;
let physicalKeyLayer = "normal";
let residentExtensionData;
let residentExtensionSignature = "";
let residentExtensionSize = "";

function workspaceMode() {
    return document.body.dataset.workspaceMode === "terminal" ? "terminal" : "browser";
}

function emptyStatus() {
    return workspaceMode() === "terminal" ? "F9 Files · Choose a local binary" : "Choose a local binary";
}

function operationBusy() {
    return exporting || frame?.searching || frame?.replaying || Boolean(frame?.block_fill)
        || Boolean(frame?.extension_run) || Boolean(frame?.text_index)
        || frame?.text_patch?.state === "preparing"
        || [frame?.checksum_review, frame?.strings, frame?.logical, frame?.block_transfer, frame?.crypt]
            .some((operation) => operation?.state === "scanning");
}

function keyLayer(event) {
    const layers = [event.shiftKey && "shift", event.ctrlKey && "ctrl", event.altKey && "alt", event.metaKey && "meta"].filter(Boolean);
    return layers.length > 1 ? "mixed" : layers[0] ?? "normal";
}

function textControl(target) {
    return target instanceof Element && Boolean(target.closest("input, textarea, select, [contenteditable]:not([contenteditable=false])"));
}

function shortcutKey(event) {
    // Keep logical ASCII keys for alternate layouts. Option and non-Latin
    // layouts can supply a transformed character for a physical shortcut key.
    if ((event.altKey || event.ctrlKey || event.metaKey) && !/^[ -~]$/.test(event.key)) {
        if (/^Key[A-Z]$/.test(event.code)) return event.code.slice(3).toLowerCase();
        if (event.code === "Equal") return "=";
    }
    return event.key;
}

function branchKey(event) {
    if (/^[0-9a-z]$/i.test(event.key)) return event.key.toUpperCase();
    if (event.shiftKey && /^Digit[1-9]$/.test(event.code)) return event.code.slice(5);
    return null;
}

function navigateBoundary(end) {
    send("boundary", { end });
}

function hasSessionChanges(candidate = frame) {
    return Boolean(candidate?.dirty || candidate?.session_modified);
}

function updateWorkbench() {
    menuBar?.update();
    workbench?.update({
        frame, file: activeSession?.file, exporting, modal: !popup.hidden,
        ready: Boolean(activeSession?.ready && !activeSession.error),
        error: activeSession?.error,
        sessions: sessions.filter((session) => session.file).map((session) => ({
            id: session.id, name: sessionLabel(session), size: session.file.size,
            dirty: hasSessionChanges(session.frame), active: session === activeSession,
        })),
    });
}

function focusEditor() {
    if (popup.hidden) terminal.focus({ preventScroll: true });
}

function retryEditor() {
    // Retry an empty/failed initial load only. Never replace a live document or
    // its pending transaction to recover the surrounding interface.
    if (!activeSession?.error || activeSession.frame) return;
    const previous = activeSession;
    previous.worker.terminate();
    sessions.splice(sessions.indexOf(previous), 1);
    activateSession(createSession(previous.file, previous.startupMode));
    updateWorkbench();
}

// The page fetches and compiles the editor module once and posts the compiled
// module to each file-session worker. A worker that fetched the module itself
// could stall in Chrome 120: the browser stopped reading the response part way,
// so the session never became ready (#568).
let editorModule;

function loadEditorModule() {
    if (!editorModule) {
        const loading = (async () => {
            const response = await fetch("./hiewbie_web.wasm");
            if (!response.ok) throw new Error("Could not load the hiewbie editor module.");
            return WebAssembly.compile(await response.arrayBuffer());
        })();
        editorModule = loading;
        // Retry after a failed load fetches the module again.
        loading.catch(() => {
            if (editorModule === loading) editorModule = undefined;
        });
    }
    return editorModule;
}

function createSession(file = null, startupMode = "text") {
    const session = {
        id: nextSessionId++, file, frame: null, frameId: 0, ready: false, error: null,
        startupMode,
        callbacks: new Map(), searchDraft: null, pendingSearchDraft: null, searchChange: null,
        exporting: false, exportCanceled: false,
        pendingDownload: null, analysisRecordSelection: null, resourceStringSelection: null,
        disposeTimer: undefined,
        worker: new Worker("./worker.mjs", { type: "module" }),
    };
    session.worker.addEventListener("message", ({ data }) => handleWorkerMessage(session, data));
    session.worker.addEventListener("error", () => handleWorkerError(session));
    loadEditorModule().then(
        (module) => session.worker.postMessage({ kind: "module", module }),
        (error) => session.worker.postMessage({ kind: "module", error: String(error.message ?? error) }),
    );
    sessions.push(session);
    return session;
}

const instructionDescriptionsKey = "hiewbie.instruction-descriptions";
let instructionDescriptions = true;
try {
    instructionDescriptions = localStorage.getItem(instructionDescriptionsKey) !== "off";
} catch { /* The preference still works for the open editor. */ }

function toggleInstructionDescriptions() {
    instructionDescriptions = !instructionDescriptions;
    try { localStorage.setItem(instructionDescriptionsKey, instructionDescriptions ? "on" : "off"); }
    catch { /* This session keeps the active preference. */ }
    return send("set_instruction_descriptions", { enabled: instructionDescriptions });
}

function openSessionFile(session, file = session.file, discard = true, startupMode = session.startupMode) {
    session.file = file;
    session.startupMode = startupMode;
    session.worker.postMessage({
        kind: "open", file, discard, mode: startupMode, viewport: size(), instructionDescriptions,
    });
}

function activateSession(session) {
    pendingEditExit = null;
    pendingContextTarget = null;
    cancelPointerGesture();
    viewportTextSelection()?.removeAllRanges();
    contextMenu?.close({ restoreFocus: false });
    menuBar?.close();
    while (!popup.hidden) closePanel();
    panelStack.length = 0;
    activeSession = session;
    worker = session.worker;
    exporting = session.exporting;
    exportCanceled = session.exportCanceled;
    const nextFrame = session.frame;
    frame = null;
    frameId = session.frameId;
    documentVersion++;
    invalidateDownload();
    if (nextFrame) {
        renderFrame(nextFrame, sessionLabel(session), frameId);
        if (nextFrame.instruction_descriptions !== instructionDescriptions) {
            send("set_instruction_descriptions", { enabled: instructionDescriptions });
        }
    }
    else {
        filename.textContent = session.file?.name ?? "hiewbie";
        viewport.replaceChildren();
        renderInspector(null);
        position.textContent = "";
        status.textContent = session.file ? "Opening the local file…" : "Loading the editor…";
        updateKeys();
    }
    if (session.pendingDownload) {
        const pending = session.pendingDownload;
        session.pendingDownload = null;
        offerDownload(pending.blob, pending.name, pending.kind);
    }
    updateWorkbench();
}

function sessionLabel(session) {
    if (!session.file) return "hiewbie";
    const duplicates = sessions.filter((candidate) => candidate.file?.name === session.file.name);
    return duplicates.length > 1 ? `${session.file.name} [${session.id}]` : session.file.name;
}

function startSession(file, activate = true, startupMode = "text") {
    const retained = sessions.filter((session) => session.file);
    if (retained.length >= MAX_SESSIONS) {
        status.textContent = `The browser retains at most ${MAX_SESSIONS} files. Close one first.`;
        return null;
    }
    const bootstrap = sessions.find((session) => !session.file && session.ready && !session.frame);
    const session = bootstrap ?? createSession(file, startupMode);
    session.file = file;
    session.startupMode = startupMode;
    if (activate) activateSession(session);
    if (session.ready) openSessionFile(session);
    return session;
}

function size() {
    const font = getComputedStyle(viewport);
    textMeter.font = `${font.fontSize} ${font.fontFamily}`;
    return {
        columns: Math.floor(viewport.clientWidth / textMeter.measureText("0").width),
        rows: Math.floor(viewport.clientHeight / parseFloat(font.lineHeight)),
    };
}

function invalidateDownload(cancelContinuation = true) {
    if (downloadUrl) URL.revokeObjectURL(downloadUrl);
    downloadUrl = undefined;
    downloadKind = undefined;
    if (cancelContinuation) pendingAfterDownload = undefined;
    download.removeAttribute("href");
    download.hidden = true;
}

download.addEventListener("click", () => {
    if (!pendingAfterDownload) return;
    const continuation = pendingAfterDownload;
    pendingAfterDownload = undefined;
    // Let the browser consume the Blob URL before session activation revokes it.
    setTimeout(continuation, 0);
});

function requestSession(session, message, requestId = nextRequestId++) {
    const response = new Promise((resolve) => session.callbacks.set(requestId, resolve));
    session.worker.postMessage({ ...message, requestId });
    return response;
}

// Saved Allow and Deny decisions for edit extensions: IDs, module hashes and
// decisions only. Every session restores them after its first frame.
const extensionDecisionsKey = "hiewbie.extension-decisions";

function storedExtensionDecisions() {
    try {
        const text = localStorage.getItem(extensionDecisionsKey);
        const records = text ? JSON.parse(text) : [];
        return Array.isArray(records) ? records : [];
    } catch {
        // Without storage the session refuses Always and Never.
        return null;
    }
}

function restoreExtensionDecisions(session, records = storedExtensionDecisions()) {
    if (records) sendToSession(session, "extension_decisions_restore", { records });
}

function storeExtensionDecisions(origin, records) {
    try {
        localStorage.setItem(extensionDecisionsKey, JSON.stringify(records));
    } catch {
        if (origin === activeSession) status.textContent = "This browser could not store the extension decision.";
        return;
    }
    for (const other of sessions) {
        if (other !== origin && other.extensionDecisionsRestored) restoreExtensionDecisions(other, records);
    }
}

// Private data of extensions, one hexadecimal item per extension ID. The page
// passes it to the session before each run, so every tab and file sees the
// newest one. Data the browser refuses to store lasts until the page reloads.
const extensionDataKey = (id) => `hiewbie.extension-data.${id}`;
const unstoredExtensionData = new Map();

function storedExtensionData(id) {
    if (unstoredExtensionData.has(id)) return unstoredExtensionData.get(id);
    try {
        return localStorage.getItem(extensionDataKey(id)) ?? "";
    } catch {
        return "";
    }
}

function storeExtensionData(session, { id, data }) {
    try {
        if (data) localStorage.setItem(extensionDataKey(id), data);
        else localStorage.removeItem(extensionDataKey(id));
        unstoredExtensionData.delete(id);
    } catch {
        unstoredExtensionData.set(id, data);
        if (session === activeSession) {
            status.textContent = "This browser could not store the extension's data. It lasts until the page reloads.";
        }
    }
}

function sendToSession(session, action, args = {}) {
    if (!session?.ready || session.error || !session.frame || session.exporting
        || (session.frame.replaying && action !== "resize")) {
        return Promise.resolve(null);
    }
    const requestId = nextRequestId++;
    if (action === "inspect" && args.visible === false) session.closeInspectionRequest = requestId;
    if (["key", "undo", "redo", "restore", "restore_previous", "assembly", "assembly_apply", "patch_take_back", "text_patch_apply", "discard", "begin", "run_extension", "file_set_replace", "fill_block"].includes(action)
        || action === "named" && ["block.fill", "block.fill-random"].includes(args.id)) {
        if (session === activeSession) invalidateDownload();
        session.pendingDownload = null;
        session.lastEditRequest = requestId;
    }
    const afterHexEditStart = action === "key" ? session.hexEditStart?.requestId : undefined;
    const response = requestSession(session, { kind: "command", command: { action, ...args }, afterHexEditStart }, requestId);
    if (action === "named" && args.id === "navigate.return") {
        session.returning = response;
        response.then(() => {
            if (session.returning === response) session.returning = undefined;
        });
    }
    return response;
}

function startHexEdit(session, message) {
    if (session.hexEditStart) return session.hexEditStart.response;
    invalidateDownload();
    session.pendingDownload = null;
    // The worker receives subsequent input after this request, even while the
    // main thread is still displaying its last read-only frame.
    const requestId = nextRequestId++;
    const response = requestSession(session, { ...message, startsHexEdit: true }, requestId);
    session.hexEditStart = { requestId, response };
    response.then(() => {
        if (session.hexEditStart?.requestId === requestId) session.hexEditStart = undefined;
    });
    return response;
}

function send(action, args = {}) {
    if (action !== "resize") pendingEditExit = null;
    pendingContextTarget = null;
    if (!activeSession?.ready || activeSession.error || !frame || exporting || (frame.replaying && action !== "resize")) {
        return Promise.resolve(null);
    }
    if (action === "begin" && frame.mode === "Hex" && !frame.editing) {
        return startHexEdit(activeSession, { kind: "command", command: { action } });
    }
    return sendToSession(activeSession, action, args);
}

function exportSessionCopy(session) {
    if (!session?.ready || session.error || !session.frame || session.exporting) {
        return Promise.resolve(null);
    }
    const requestId = nextRequestId++;
    const response = new Promise((resolve) => session.callbacks.set(requestId, resolve));
    session.worker.postMessage({ kind: "batch_export", requestId });
    return response;
}

function openFiles(files, discard = false, startupMode = "text") {
    files = [...files];
    if (!files.length) return;
    const retained = sessions.filter((session) => session.file).length;
    if (files.length > MAX_SESSIONS - retained) {
        status.textContent = `The browser retains at most ${MAX_SESSIONS} files. Close one first.`;
        return;
    }
    const open = () => {
        const opened = files.map((file) => startSession(file, false, startupMode));
        activateSession(opened[0]);
    };
    if (!activeSession?.file) {
        const first = files.shift();
        activeSession.file = first;
        activeSession.startupMode = startupMode;
        if (activeSession.ready) openSessionFile(activeSession);
        for (const file of files) startSession(file, false, startupMode);
        status.textContent = "Opening the local file…";
        updateWorkbench();
        return;
    }
    if (hasSessionChanges() && !discard) {
        protectDirty("open another file", open, () => {
            resetSessionToOriginal(activeSession);
            open();
        });
    } else open();
}

fileInput.addEventListener("change", () => {
    const files = [...fileInput.files];
    fileInput.value = "";
    openFiles(files);
    terminal.focus();
});

function chooseFile() {
    if (ready && !exporting && !frame?.replaying) {
        pendingEditExit = null;
        fileInput.click();
    }
}

async function leaveEditMode() {
    const session = activeSession;
    const version = documentVersion;
    if (!session?.ready || session.error || !frame || !popup.hidden || operationBusy()
        || (!frame.editing && !session.callbacks.size)
        || pendingEditExit?.session === session && pendingEditExit.version === version) return;
    const request = { session, version };
    pendingEditExit = request;
    const current = () => pendingEditExit === request && activeSession === session
        && documentVersion === version && session.ready && !session.error && frame
        && popup.hidden && !operationBusy() && !menuBar?.isOpen() && !contextMenu?.isOpen()
        && !textControl(document.activeElement);
    try {
        // A preceding F3 or byte entry may still be awaiting its worker frame.
        // Resize is an ordered, read-only barrier; never discard from stale dirty=false.
        while (session.callbacks.size) {
            const next = await send("resize", size());
            if (!next || next.request_failed || !current()) return;
        }
        if (!current() || !frame.editing) return;
        // Native HIEW and hiewbie both make Esc the explicit edit-transaction
        // discard command. Keep that one-keystroke contract in the browser as
        // well; the ordered barrier above prevents a queued byte from escaping
        // the transaction before it is discarded.
        await send("discard");
        focusEditor();
    } finally {
        if (pendingEditExit === request) pendingEditExit = null;
    }
}

function protectDirty(action, keep, discard, keepLabel = "Keep edits", afterDownload = keep) {
    openPanel(`Pending edits · ${action}`, [
        button(keepLabel, () => { closePanel(); keep(); }),
        button("Discard edits", () => { closePanel(); discard(); }),
        button("Download copy first", () => {
            closePanel();
            pendingAfterDownload = afterDownload;
            startExport();
        }),
        button("Cancel", closePanel),
    ]);
}

function resetSessionToOriginal(session) {
    if (!session?.file) return;
    session.frame = null;
    openSessionFile(session);
    if (session === activeSession) {
        frame = null;
        renderInspector(null);
        status.textContent = "Reloading the original selected file…";
    }
}

function switchSession(target) {
    if (!target || target === activeSession) return;
    const activate = () => activateSession(target);
    if (hasSessionChanges()) {
        protectDirty("switch file", activate, () => {
            resetSessionToOriginal(activeSession);
            activate();
        });
    } else activate();
}

function cycleSession(direction) {
    const retained = sessions.filter((session) => session.file);
    if (retained.length < 2) {
        status.textContent = "No other local file session";
        return;
    }
    const index = retained.indexOf(activeSession);
    switchSession(retained[(index + direction + retained.length) % retained.length]);
}

function reloadSession() {
    const session = activeSession;
    if (!session?.file || exporting) return;
    const reload = () => {
        resetSessionToOriginal(session);
    };
    if (hasSessionChanges()) {
        protectDirty("reload file", () => {}, reload, "Keep current session", reload);
    } else reload();
}

function closeSession() {
    const session = activeSession;
    if (!session?.file || exporting) return;
    const close = () => {
        const index = sessions.indexOf(session);
        const closingWorker = session.worker;
        closingWorker.postMessage({ kind: "dispose" });
        // The worker acknowledges after releasing origin-private snapshots.
        // Keep a deadline for a stuck worker, but clear it as soon as cleanup
        // completes so this closure does not retain a closed worker and its
        // WebAssembly memory during rapid file-session churn.
        session.disposeTimer = setTimeout(() => closingWorker.terminate(), 2500);
        sessions.splice(index, 1);
        const next = sessions.filter((candidate) => candidate.file).at(Math.max(0, index - 1))
            ?? sessions[0] ?? createSession();
        activateSession(next);
    };
    if (hasSessionChanges()) {
        protectDirty("close file", () => {}, close, "Keep current session", close);
    } else close();
}

function showFileSessions() {
    if (!ready) return;
    const entries = sessions.filter((session) => session.file).map((session) => {
        const label = `${session === activeSession ? "▶" : " "} ${sessionLabel(session)}${hasSessionChanges(session.frame) ? " *" : ""}`;
        const entry = button(label, () => {
            closePanel();
            switchSession(session);
        });
        entry.setAttribute("aria-current", String(session === activeSession));
        return entry;
    });
    openPanel("File sessions", [...entries, button("Open another file", () => {
        closePanel();
        chooseFile();
    }), button("Previous session", () => {
        closePanel();
        cycleSession(-1);
    }), button("Next session", () => {
        closePanel();
        cycleSession(1);
    }), button("Reload current File", () => {
        closePanel();
        reloadSession();
    }), button("Close current session", () => {
        closePanel();
        closeSession();
    }), button("Esc", closePanel)]);
}

let referencePanel = null;
let instructionRelocationPanel = null;
let assemblyPanel = null;
let calculatorPanel = null;
let analysisPanel = null;
let offsetPanel = null;
let assemblyTicket = 0;
let calculatorTicket = 0;
let pendingAssemblySeed = null;
let overwriteQuestion = null;
let integerPanel = null;
let integerTicket = 0;
let checksumPanel = null;
let checksumTicket = 0;
let stringsPanel = null;
let extensionResultsPanel = null;
// The screen of a format view: what it shows, and the field of its prompt.
let extensionScreenPanel = null;
// What the user does on a screen reaches the module in this order. While a
// long call runs, the next event waits, and Esc drops all that wait.
let extensionScreenQueue = Promise.resolve();
let extensionScreenWaiters = [];
let extensionScreenTyped = 0;
// The question about a request of the running extension.
let extensionRequestPanel = null;
// Original HEM request or review shown for the active file session.
let hemPanel = null;
// HIEW's alert on opening the active file (HDR-08), one at a time.
let openAlertPanel = null;
// The selected character in the rows of an extension's view. It stays when
// the module draws the view again.
let extensionViewColumn = 0;
// The row that had the focus last, for a key or a button of the view.
let extensionViewRow = 0;
// What the module was told last, so that one size is sent once.
let extensionViewSize = "";
let extensionOutputUrl;
let stringsTicket = 0;
let resourceStringsPanel = null;
let logicalPanel = null;
let logicalTicket = 0;
let blockTransferPanel = null;
let blockTransferTicket = 0;
let blockImportTicket = 0;
let patchPanel = null;
let cryptPanel = null;
let characterPanel = null;
let textPatchTicket = 0;
let textPatchPanel = null;
let textCharacterTicket = 0;
let cryptTicket = 0;
let cryptDraft = null;
let patchTicket = 0;
let fileSetTicket = 0;
let fileSetPanel = null;
let fileSetNavigationOrigin = null;
const fileSetUrls = new Set();

const integerEditors = [
    ["byte-bits", "Byte bits"],
    ["word-bits", "Word bits"],
    ["dword-bits", "Dword bits"],
    ["dword-value", "Dword value"],
    ["qword-value", "Qword value"],
];

function renderInspector(panel) {
    inspector.hidden = !panel;
    if (!panel) {
        inspector.replaceChildren();
        return;
    }
    inspector.style.setProperty("--column", panel.column);
    const bytesByLine = new Map((panel.byte_spans ?? []).map(([row, from, to]) => [row, [from, to]]));
    const content = document.createDocumentFragment();
    for (const [row, line] of panel.lines.entries()) {
        if (row) content.append("\n");
        const range = bytesByLine.get(row);
        if (!range) {
            content.append(line);
            continue;
        }
        const [start, end] = range.map((position) => position + 2);
        const bytes = document.createElement("span");
        bytes.className = "inspector-bytes";
        bytes.textContent = line.slice(start, end);
        content.append(line.slice(0, start), bytes, line.slice(end));
    }
    inspector.replaceChildren(content);
}

function renderViewport(lines, previousLines) {
    for (const [y, cells] of lines.entries()) {
        let row = viewport.children[y];
        if (!row) {
            row = document.createElement("div");
            row.className = "row";
            viewport.append(row);
        }
        const previous = previousLines[y];
        for (const [x, cell] of cells.entries()) {
            const before = previous?.[x];
            const span = row.children[x] ?? row.appendChild(document.createElement("span"));
            if (cell.hit) pointerHits.set(span, cell.hit);
            else pointerHits.delete(span);
            if (cell.style !== before?.style) span.className = cell.style;
            if (cell.columns !== before?.columns) {
                span.style.width = cell.columns === undefined ? "" : `${cell.columns}ch`;
            }
            if (cell.text !== before?.text) span.textContent = cell.text;
        }
        while (row.children.length > cells.length) row.lastElementChild.remove();
    }
    while (viewport.children.length > lines.length) viewport.lastElementChild.remove();
}

function residentPartAt(row, column) {
    if (!row.parts?.length) return -1;
    return Math.max(0, row.parts.findLastIndex(([start]) => start <= column));
}

function fillResidentRow(element, row) {
    const address = document.createElement("span");
    address.className = "resident-row-address";
    address.textContent = `${row.offset ?? " ".repeat(8)} `;
    element.append(address);
    const ends = (row.parts ?? []).flatMap(([start, length]) => [start, start + length]);
    let column = 0;
    for (const { text, style } of row.segments?.length ? row.segments : [{ text: row.text }]) {
        const characters = [...text];
        const end = column + characters.length;
        const cuts = [column, ...ends.filter((at) => at > column && at < end), end];
        for (let cut = 1; cut < cuts.length; cut++) {
            if (cuts[cut] === cuts[cut - 1]) continue;
            const piece = document.createElement("span");
            piece.textContent = characters.slice(cuts[cut - 1] - column, cuts[cut] - column).join("");
            if (style) piece.className = `row-${style}`;
            if (row.parts?.length) piece.dataset.column = cuts[cut - 1];
            element.append(piece);
        }
        column = end;
    }
}

function paintResidentSelection() {
    const data = residentExtensionData;
    if (!data) return;
    for (const [index, element] of [...extensionResidentView.children].entries()) {
        const row = data.view[index];
        const selected = index === data.selected;
        element.setAttribute("aria-selected", String(selected));
        element.querySelector(".resident-row-address").textContent = `${row.offset ?? " ".repeat(8)} `;
        for (const piece of element.querySelectorAll("[data-column]")) {
            piece.classList.remove("row-selected");
        }
        const part = residentPartAt(row, data.column);
        if (!selected || part < 0) continue;
        const [start, length, offset] = row.parts[part];
        element.querySelector(".resident-row-address").textContent = `${offset} `;
        for (const piece of element.querySelectorAll("[data-column]")) {
            const column = Number(piece.dataset.column);
            piece.classList.toggle("row-selected", column >= start && column < start + length);
        }
    }
}

function selectResidentRow(row, column, focus = true) {
    const data = residentExtensionData;
    if (!data?.view.length) return;
    data.selected = Math.min(data.view.length - 1, Math.max(0, row));
    data.column = Math.max(0, column);
    paintResidentSelection();
    const entry = extensionResidentView.children[data.selected];
    if (focus) entry?.focus({ preventScroll: true });
    entry?.scrollIntoView({ block: "nearest", inline: "nearest" });
    send("extension_resident_select", { row: data.selected, column: data.column });
}

// The element that takes keys in the resident view: the grid of a pixels
// view, or the selected row.
function residentFocusTarget(data) {
    if (data.pixels) return extensionResidentView.querySelector("canvas");
    return extensionResidentView.children[data.selected];
}

function setResidentFocus(focused) {
    if (!residentExtensionData) return;
    residentExtensionData.focused = focused;
    document.querySelector("#editor-stage").dataset.residentFocused = String(focused);
    send("extension_resident_focus", { focused });
    if (focused) {
        residentFocusTarget(residentExtensionData)?.focus({ preventScroll: true });
    } else {
        focusEditor();
    }
}

// The pixels view of an extension (ADR 0015): one square for each cell, in
// the colors of the plugin's palette. The selected cell has a frame in black
// or white, whichever stands out from its color, as in the native view.
function pixelScale(pixels) {
    const width = Math.max(1, extensionResidentView.clientWidth - 12);
    const height = Math.max(1, extensionResidentView.clientHeight - 40);
    const fit = Math.floor(Math.min(width / Math.max(1, pixels.width), height / Math.max(1, pixels.height)));
    return Math.min(16, Math.max(2, fit));
}

function contrastColor(color) {
    const value = parseInt(color?.slice(1) || "0", 16);
    const luminance = 0.299 * (value >> 16) + 0.587 * ((value >> 8) & 255) + 0.114 * (value & 255);
    return luminance < 128 ? "#ffffff" : "#000000";
}

function paintPixels(data) {
    const canvas = extensionResidentView.querySelector("canvas");
    const pixels = data.pixels;
    if (!canvas || !pixels) return;
    const scale = pixelScale(pixels);
    canvas.width = pixels.width * scale;
    canvas.height = pixels.height * scale;
    const context = canvas.getContext("2d");
    context.clearRect(0, 0, canvas.width, canvas.height);
    pixels.rows.forEach((row, y) => {
        [...row].forEach((digit, x) => {
            const color = pixels.palette[parseInt(digit, 16)];
            if (!color) return;
            context.fillStyle = color;
            context.fillRect(x * scale, y * scale, scale, scale);
        });
    });
    if (pixels.width && pixels.height) {
        const color = pixels.palette[parseInt(pixels.rows[pixels.y]?.[pixels.x] ?? "0", 16)];
        context.strokeStyle = contrastColor(color);
        context.lineWidth = Math.max(1, Math.floor(scale / 4));
        const inset = context.lineWidth / 2;
        context.strokeRect(pixels.x * scale + inset, pixels.y * scale + inset,
            scale - context.lineWidth, scale - context.lineWidth);
    }
    canvas.dataset.scale = String(scale);
    canvas.setAttribute("aria-label", `${data.name}: ${pixels.width} x ${pixels.height} cells. ${pixels.cell}`);
    extensionResidentView.querySelector(".resident-pixel-cell").textContent = pixels.cell;
}

function selectResidentCell(x, y, focus = true) {
    const data = residentExtensionData;
    const pixels = data?.pixels;
    if (!pixels?.width || !pixels.height) return;
    pixels.x = Math.min(pixels.width - 1, Math.max(0, x));
    pixels.y = Math.min(pixels.height - 1, Math.max(0, y));
    paintPixels(data);
    if (focus) residentFocusTarget(data)?.focus({ preventScroll: true });
    send("extension_resident_select", { row: pixels.y, column: pixels.x });
}

function pixelCellAt(event) {
    const canvas = event.currentTarget;
    const scale = Number(canvas.dataset.scale) || 1;
    const box = canvas.getBoundingClientRect();
    return [Math.floor((event.clientX - box.left) / scale), Math.floor((event.clientY - box.top) / scale)];
}

function pixelGrid() {
    const canvas = document.createElement("canvas");
    canvas.tabIndex = 0;
    canvas.setAttribute("role", "img");
    canvas.className = "resident-pixels";
    canvas.addEventListener("click", (event) => {
        if (frame?.extension_run) return;
        const [x, y] = pixelCellAt(event);
        selectResidentCell(x, y);
        if (event.detail === 2) send("extension_resident_open", { row: y, column: x });
    });
    const cell = document.createElement("p");
    cell.className = "resident-pixel-cell";
    return [canvas, cell];
}

function sendResidentViewSize() {
    if (!residentExtensionData || extensionResident.hidden || !extensionResidentView.clientWidth
        || !extensionResidentView.clientHeight) return;
    const style = getComputedStyle(extensionResidentView);
    textMeter.font = `${style.fontSize} ${style.fontFamily}`;
    const character = textMeter.measureText("0").width;
    const line = parseFloat(style.lineHeight);
    if (!(character > 0 && line > 0)) return;
    const columns = Math.max(1, Math.floor(extensionResidentView.clientWidth / character) - 10);
    const rows = Math.max(1, Math.floor(extensionResidentView.clientHeight / line));
    const size = `${residentExtensionData.id} ${columns} ${rows}`;
    if (size === residentExtensionSize) return;
    residentExtensionSize = size;
    send("extension_resident_size", { columns, rows });
}

function renderResidentExtension(data) {
    if (!data) {
        residentExtensionData = undefined;
        residentExtensionSignature = "";
        residentExtensionSize = "";
        extensionResident.hidden = true;
        extensionResidentToggle.hidden = true;
        document.querySelector("#editor-stage").removeAttribute("data-resident-focused");
        extensionResidentView.replaceChildren();
        return;
    }
    const opened = !residentExtensionData || residentExtensionData.id !== data.id;
    const signature = JSON.stringify([data.id, data.kind, data.summary, data.stopped, data.view,
        Boolean(data.pixels)]);
    const previousScroll = extensionResidentView.scrollTop;
    residentExtensionData = data;
    extensionResident.hidden = false;
    extensionResidentToggle.hidden = false;
    extensionResidentToggle.textContent = data.name;
    extensionResidentTitle.textContent = data.name;
    extensionResidentSummary.textContent = data.summary;
    extensionResidentStopped.hidden = !data.stopped;
    extensionResidentStopped.textContent = data.stopped ?? "";
    extensionResident.dataset.kind = data.kind;
    extensionResident.querySelector(":scope>footer").textContent = data.pixels
        ? "Esc returns to the editor · Enter opens the cell's bytes · printable keys act on the selected cell"
        : "Esc returns to the editor · Enter opens · printable keys act on the selected row";
    document.querySelector("#editor-stage").dataset.residentFocused = String(data.focused);
    if (signature !== residentExtensionSignature && data.pixels) {
        residentExtensionSignature = signature;
        extensionResidentView.replaceChildren(...pixelGrid());
    } else if (signature !== residentExtensionSignature) {
        residentExtensionSignature = signature;
        extensionResidentView.replaceChildren(...data.view.map((row, index) => {
            const entry = document.createElement("button");
            entry.type = "button";
            entry.dataset.row = index;
            fillResidentRow(entry, row);
            entry.addEventListener("click", (event) => {
                if (frame?.extension_run) return;
                const piece = event.target.closest("[data-column]");
                const column = piece ? Number(piece.dataset.column) : (residentExtensionData?.column ?? 0);
                selectResidentRow(index, column, false);
                if (event.detail === 2 && (row.offset || row.parts?.length)) {
                    send("extension_resident_open", { row: index, column });
                }
            });
            entry.addEventListener("focus", () => {
                if (residentExtensionData?.selected !== index) {
                    selectResidentRow(index, residentExtensionData?.column ?? 0, false);
                }
            });
            return entry;
        }));
        extensionResidentView.scrollTop = opened ? 0 : previousScroll;
    }
    if (data.pixels) paintPixels(data);
    else paintResidentSelection();
    const busy = Boolean(frame?.extension_run);
    extensionResident.setAttribute("aria-busy", String(busy));
    if (opened && data.focused) {
        requestAnimationFrame(() => {
            residentFocusTarget(data)?.focus({ preventScroll: true });
            sendResidentViewSize();
        });
    } else {
        requestAnimationFrame(sendResidentViewSize);
    }
}

extensionResidentToggle.addEventListener("click", () => setResidentFocus(true));
extensionResidentBack.addEventListener("click", () => setResidentFocus(false));
extensionResidentClose.addEventListener("click", () => send("extension_resident_close"));
viewport.addEventListener("pointerdown", () => {
    if (residentExtensionData?.focused) setResidentFocus(false);
});
extensionResidentView.addEventListener("keydown", (event) => {
    if (!residentExtensionData || event.ctrlKey || event.altKey || event.metaKey) return;
    if (frame?.extension_run && event.key !== "Escape") {
        event.preventDefault();
        event.stopPropagation();
        return;
    }
    const data = residentExtensionData;
    if (data.pixels) {
        pixelKey(event, data.pixels);
        return;
    }
    const row = data.selected;
    const listed = data.view[row];
    if (!listed) return;
    if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        setResidentFocus(false);
        return;
    }
    const rowStep = { ArrowUp: -1, ArrowDown: 1 }[event.key];
    if (rowStep && !event.shiftKey) {
        event.preventDefault();
        event.stopPropagation();
        selectResidentRow(row + rowStep, data.column);
        return;
    }
    const partStep = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
    if (partStep && !event.shiftKey && listed.parts?.length) {
        event.preventDefault();
        event.stopPropagation();
        const part = Math.min(listed.parts.length - 1,
            Math.max(0, residentPartAt(listed, data.column) + partStep));
        selectResidentRow(row, listed.parts[part][0]);
        return;
    }
    if (event.key === "Enter" && !event.shiftKey) {
        event.preventDefault();
        event.stopPropagation();
        send("extension_resident_open", { row, column: data.column });
        return;
    }
    if (!event.shiftKey && /^[ -~]$/.test(event.key)) {
        event.preventDefault();
        event.stopPropagation();
        send("extension_resident_action", { row, column: data.column, key: event.key });
    }
});

// Keys of a pixels view: arrows move by a cell, PageUp and PageDown by a
// page, which is the whole grid that the view fits, Home and End to the ends
// of the row, Enter goes to the cell's bytes, and a printable key goes to the
// plugin with the cell.
function pixelKey(event, pixels) {
    const handled = () => {
        event.preventDefault();
        event.stopPropagation();
    };
    if (event.key === "Escape" || event.key === "Tab") {
        handled();
        setResidentFocus(false);
        return;
    }
    if (event.shiftKey && event.key.length > 1) return;
    const step = {
        ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1],
        PageUp: [0, -pixels.height], PageDown: [0, pixels.height],
    }[event.key];
    if (step) {
        handled();
        selectResidentCell(pixels.x + step[0], pixels.y + step[1]);
        return;
    }
    if (event.key === "Home" || event.key === "End") {
        handled();
        selectResidentCell(event.key === "Home" ? 0 : pixels.width - 1, pixels.y);
        return;
    }
    if (event.key === "Enter") {
        handled();
        send("extension_resident_open", { row: pixels.y, column: pixels.x });
        return;
    }
    if (/^[ -~]$/.test(event.key)) {
        handled();
        send("extension_resident_action", { row: pixels.y, column: pixels.x, key: event.key });
    }
}

function renderPosition() {
    if (!frame) return;
    const { mode, profile, cursor, editing, ascii_input: asciiInput } = frame;
    const changed = hasSessionChanges(frame);
    const access = editing ? "EDITMODE" : "--------";
    const inputMode = editing ? asciiInput && mode === "Hex" ? "ASCII" : frame.insert_mode ? "INS" : "OVR" : "";
    // Help can cover Search while the title still shows its F2 and F4 choices.
    const prompt = dialogState?.search ?? panelStack.findLast(panel => panel.state?.search)?.state.search;
    const { backward, block } = prompt
        ? { backward: prompt.F2.checked, block: prompt.F4.checked }
        : searchOptions();
    const prefix = `${backward ? "↑" : "↓"}${block ? "B" : "F"}${editing ? "WO" : "RO"}`;
    const section = frame.code_section ? `[${frame.code_section}] ` : "";
    const offset = document.createElement("span");
    offset.className = "current-offset";
    offset.textContent = cursor;
    position.replaceChildren(
        `${section}${prefix} ${access} ${changed ? "*" : " "} ${inputMode} ${mode} ${mode === "Decode" ? profile : ""} `,
        offset,
        "│hiewbie",
    );
}

function renderFrame(next, name, id, requestId) {
    contextMenu?.close();
    menuBar?.close();
    if (["copy", "portable-patch", "raw-block"].includes(downloadKind) && frame
        && (next.generation !== frame.generation || next.member !== frame.member)) {
        invalidateDownload();
    }
    const press = pointerPress;
    const ownStep = press?.requestId !== undefined && press.requestId === requestId;
    if (frame && frame.pointer_view !== next.pointer_view) {
        viewportTextSelection()?.removeAllRanges();
        if (press && !ownStep) cancelPointerGesture();
    }
    renderViewport(next.lines, frame?.lines ?? []);
    // A worker frame may still use the dimensions before a resize.
    const measured = next.inspector && size();
    renderInspector(measured && measured.columns >= next.columns && measured.rows >= next.lines.length
        ? next.inspector : null);
    frame = next;
    frameId = id;
    viewport.toggleAttribute("data-scrollbar-enabled", !frame.editing);
    if (pointerCommit !== undefined && pointerCommit === requestId) {
        pointerCommit = undefined;
        paintPointerPreview();
    }
    filename.textContent = frame.member ?? name;
    renderPosition();
    // An accepted extension row can open the reference list in this frame, so
    // close the extension panel before the list opens.
    closeExtensionRequest(frame.extension_run);
    if (!frame.extension_results) renderExtensionResults(null);
    if (!frame.extension_screen) renderExtensionScreen(null);
    renderReferencePanel(frame.reference_page);
    renderInstructionRelocations(frame.instruction_relocations);
    renderAssemblySeed(frame.assembly_seed);
    renderAssemblyReview(frame.assembly_review);
    renderIntegerReview(frame.integer_review);
    renderTextPatch(frame.text_patch);
    renderChecksumReview(frame.checksum_review);
    renderStrings(frame.strings);
    renderExtensionResults(frame.extension_results);
    if (frame.extension_screen) renderExtensionScreen(frame.extension_screen);
    renderResidentExtension(frame.extension_resident);
    askExtensionRequest(frame.extension_run);
    renderHem(frame.hem);
    renderLogical(frame.logical);
    renderBlockTransfer(frame.block_transfer);
    renderPatchReview(frame.patch_review);
    renderCrypt(frame.crypt);
    renderCalculator(frame.calculator);
    renderAnalysis(frame.analysis);
    renderOffsetTable(frame.offset_table);
    renderOpenAlert(frame.open_alert);
    if (frame.own_header) showAnalysis();
    if (!frame.extension_run) {
        for (const resume of extensionScreenWaiters.splice(0)) resume();
    }
    if (!exporting && (download.hidden || downloadKind === "screen")) {
        status.textContent = frame.block_fill
            ? "Checking block fill · " + frame.block_fill.checked + " / " + frame.block_fill.total + " bytes · Esc cancels"
            : frame.status || (frame.session_modified
                ? "Modified in this browser session; download a copy before closing"
                : "");
    }
    updateKeys();
    if (ownStep && pointerPress === press) {
        press.scrollBlocked = press.view === next.pointer_view;
        press.view = next.pointer_view;
        press.requestId = undefined;
        if (next.request_failed) cancelPointerGesture();
        else if (press.released) finishPointerGesture(press);
        else updatePointerGesture(press);
    }
}

function handleWorkerMessage(session, data) {
    switch (data.kind) {
    case "disposed":
        clearTimeout(session.disposeTimer);
        session.disposeTimer = undefined;
        session.worker.terminate();
        break;
    case "ready":
        if (data.catalog.schema_version !== 1 || !Array.isArray(data.catalog.commands)) {
            status.textContent = "The browser command catalog has an unsupported format.";
            session.error = status.textContent;
            updateWorkbench();
            return;
        }
        if (!commandCatalog.length) {
            commandCatalog = data.catalog.commands.slice().sort((left, right) => left.id.localeCompare(right.id));
        }
        if (data.encodings?.schema_version === 1 && Array.isArray(data.encodings.profiles)) {
            encodingCatalog = data.encodings.profiles;
        }
        session.ready = true;
        session.error = null;
        ready = true;
        if (session.file && !session.frame) {
            openSessionFile(session);
        } else if (session === activeSession) {
            status.textContent = emptyStatus();
            updateKeys();
            terminal.focus();
        }
        break;
    case "opened":
        session.extensionDecisionsRestored = false;
        session.searchDraft = session.pendingSearchDraft = session.searchChange = null;
        if (session === activeSession) {
            documentVersion++;
            cancelPointerGesture();
            viewportTextSelection()?.removeAllRanges();
            invalidateDownload();
        }
        break;
    case "frame":
        session.frame = data.frame;
        session.frameId = data.frameId;
        // A running scan can still be canceled. Keep the form and Repeat
        // on the same completed query, including in an inactive session.
        if (session.pendingSearchDraft && !data.frame.searching) {
            if (data.frame.search_completed) session.searchDraft = session.pendingSearchDraft;
            session.pendingSearchDraft = null;
        }
        if (data.frame.saved_extension_decisions) storeExtensionDecisions(session, data.frame.saved_extension_decisions);
        if (data.frame.extension_data) storeExtensionData(session, data.frame.extension_data);
        if (!session.extensionDecisionsRestored) {
            session.extensionDecisionsRestored = true;
            restoreExtensionDecisions(session);
        }
        if (data.requestId != null) {
            session.callbacks.get(data.requestId)?.(data.frame);
            session.callbacks.delete(data.requestId);
        }
        if (session === activeSession) renderFrame(data.frame, sessionLabel(session), data.frameId, data.requestId);
        break;
    case "request_skipped":
    case "gesture_canceled":
        session.callbacks.get(data.requestId)?.(null);
        session.callbacks.delete(data.requestId);
        if (session === activeSession && isPointerReply(data.requestId)) cancelPointerGesture();
        break;
    case "confirm_open":
        if (session !== activeSession) break;
        openPanel("Discard pending edits?", [button("Discard and open", () => {
            closePanel();
            invalidateDownload();
            openSessionFile(session, data.file, true, data.mode);
        }), button("Cancel", closePanel)]);
        break;
    case "exporting":
        session.exporting = true;
        if (session === activeSession) {
            exporting = true;
            if (!session.exportCanceled) status.textContent = "Preparing a patched copy · Esc cancels";
            updateKeys();
        }
        break;
    case "committing":
        session.exporting = true;
        if (session === activeSession) {
            exporting = true;
            if (!session.exportCanceled) status.textContent = "Saving changes in this browser session · Esc cancels";
            updateKeys();
        }
        break;
    case "patch_exporting":
        session.exporting = true;
        if (session === activeSession) {
            exporting = true;
            status.textContent = "Preparing portable patch · Esc cancels";
            updateKeys();
        }
        break;
    case "block_import_progress":
        if (session === activeSession) {
            status.textContent = "Staging block import · " + data.checked + " / " + data.total + " bytes · Esc cancels";
        }
        break;
    case "block_import_canceled":
    case "export_canceled":
    case "commit_canceled":
    case "patch_export_canceled":
        session.exporting = false;
        session.exportCanceled = false;
        if (session === activeSession) {
            exporting = false;
            exportCanceled = false;
            pendingAfterDownload = undefined;
            status.textContent = data.message ?? (data.kind === "commit_canceled"
                ? (data.unchanged ? "No changes to save" : "Browser-session save canceled")
                : data.kind === "block_import_canceled"
                    ? "Block import canceled"
                    : "Download preparation canceled");
            updateKeys();
        }
        break;
    case "annotations_finished":
    case "block_import_finished":
    case "export_failed":
    case "commit_failed":
    case "patch_export_failed":
        session.exporting = false;
        if (session === activeSession) {
            exporting = false;
            pendingAfterDownload = undefined;
            updateKeys();
        }
        break;
    case "committed":
        session.exporting = false;
        if (session === activeSession) {
            exporting = false;
            exportCanceled = false;
            invalidateDownload();
            status.textContent = "Modified in this browser session; download a copy before closing";
            updateKeys();
            focusEditor();
        }
        break;
    case "batch_download":
        session.exporting = false;
        session.callbacks.get(data.requestId)?.({ blob: data.blob, name: data.name });
        session.callbacks.delete(data.requestId);
        if (session === activeSession) {
            exporting = false;
            updateKeys();
        }
        break;
    case "batch_export_failed":
        session.exporting = false;
        session.callbacks.get(data.requestId)?.(null);
        session.callbacks.delete(data.requestId);
        if (session === activeSession) {
            exporting = false;
            updateKeys();
        }
        break;
    case "download":
    case "annotations_download":
    case "raw_block_download":
    case "patch_download": {
        const portable = data.kind === "patch_download";
        const annotations = data.kind === "annotations_download";
        const rawBlock = data.kind === "raw_block_download";
        const kind = portable ? "portable-patch" : annotations ? "annotations" : rawBlock ? "raw-block" : "copy";
        const name = portable || annotations || rawBlock ? data.name : data.name + ".patched";
        session.exporting = false;
        if (session.exportCanceled) {
            session.exportCanceled = false;
            if (session === activeSession) {
                exporting = false;
                exportCanceled = false;
                pendingAfterDownload = undefined;
                status.textContent = "Download preparation canceled";
                updateKeys();
            }
            break;
        }
        if (session !== activeSession) {
            session.pendingDownload = { blob: data.blob, name, kind };
            break;
        }
        exporting = false;
        invalidateDownload(false);
        offerDownload(data.blob, name, kind);
        updateKeys();
        break;
    }
    case "extension_file_read":
        session.callbacks.get(data.requestId)?.(data.read);
        session.callbacks.delete(data.requestId);
        break;
    case "crypt_preview_download":
    case "crypt_export_error":
        if (cryptPanel?.session === session && session === activeSession
            && data.ticket === cryptPanel.ticket && frame?.crypt?.state === "ready") {
            if (data.kind === "crypt_export_error") cryptPanel.showError("The Crypt preview is unavailable.");
            else offerCryptDownload(data.blob, session.file.name + ".crypt.bin");
        }
        break;
    case "extension_output_download":
        if (session === activeSession && extensionResultsPanel?.ticket === data.ticket) {
            if (data.copy) copyExtensionOutput(data.blob);
            else offerExtensionOutput(data.blob);
        } else if (session === activeSession && extensionScreenPanel?.prompt?.kind === "store"
            && extensionScreenPanel.data.ticket === data.ticket) offerScreenOutput(data.blob);
        break;
    case "screen_download":
        if (session === activeSession && data.version === documentVersion && !exporting) {
            invalidateDownload();
            offerDownload(data.blob, `${data.name}.screen.txt`, "screen");
        }
        break;
    case "screen_unavailable":
        if (session === activeSession && data.version === documentVersion && !exporting) {
            status.textContent = "Could not capture the displayed screen.";
        }
        break;
    case "error":
        if (!session.ready) session.error = data.text;
        if (data.requestId != null) {
            session.callbacks.get(data.requestId)?.(null);
            session.callbacks.delete(data.requestId);
        }
        session.exporting = false;
        if (session === activeSession) {
            if (isPointerReply(data.requestId)) cancelPointerGesture();
            exporting = false;
            status.textContent = data.text;
            updateKeys();
        }
        break;
    }
    updateWorkbench();
}

function handleWorkerError(session) {
    session.exporting = false;
    session.error = "The browser worker stopped. Your original file is unchanged.";
    for (const resolve of session.callbacks.values()) resolve(null);
    session.callbacks.clear();
    if (session !== activeSession) return;
    cancelPointerGesture();
    pendingEditExit = null;
    pendingContextTarget = null;
    contextMenu?.close({ restoreFocus: false });
    menuBar?.close();
    exporting = false;
    status.textContent = "The browser worker stopped. Reload to open a local file.";
    updateKeys();
}

function button(text, onClick, type = "button") {
    const control = document.createElement("button");
    control.type = type;
    control.textContent = text;
    if (onClick) control.addEventListener("click", onClick);
    return control;
}

function dialogFieldValue(field) {
    return field.type === "checkbox" || field.type === "radio" ? field.checked : field.value;
}

function rememberDialogFields(root = dialogForm) {
    if (!dialogState || !dialogForm.contains(root) && root !== dialogForm) return;
    for (const field of root.querySelectorAll("input, textarea, select")) {
        // List selection, command filtering and immediately applied view options
        // are navigation, rather than an unsubmitted form draft.
        if (field.hidden || field.type === "hidden" || field.type === "search" || field.readOnly
            || field.matches("select[size], [data-dialog-immediate]")
            || dialogState.fields.has(field)) continue;
        dialogState.fields.set(field, dialogFieldValue(field));
    }
}

function captureDialogDraft() {
    return dialogState && {
        owner: dialogState,
        fields: new Map([...dialogState.fields.keys()].filter((field) => dialogForm.contains(field))
            .map((field) => [field, dialogFieldValue(field)])),
    };
}

function acceptDialogDraft(draft) {
    if (!draft) return;
    for (const [field, value] of draft.fields) draft.owner.fields.set(field, value);
}

function acceptInitializedDialogField(field) {
    // Async defaults can arrive while Help covers their panel. Accept only the
    // initialized field in its owner; unrelated edits remain unsubmitted.
    const owner = dialogState?.fields.has(field) ? dialogState
        : panelStack.findLast((panel) => panel.state?.fields.has(field))?.state;
    owner?.fields.set(field, dialogFieldValue(field));
}

function clearDialogDismissConfirmation(restoreFocus = true) {
    const confirmation = dialogDismissConfirmation;
    if (!confirmation) return;
    dialogDismissConfirmation = undefined;
    confirmation.element.remove();
    dialogForm.inert = false;
    dialogDocumentation.inert = false;
    updateKeys(false);
    if (restoreFocus && confirmation.active?.isConnected) {
        confirmation.active.focus({ preventScroll: true });
        if (typeof confirmation.selectionStart === "number") {
            confirmation.active.setSelectionRange?.(confirmation.selectionStart,
                confirmation.selectionEnd, confirmation.selectionDirection);
        }
    }
}

function dialogActionNavigation(event) {
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey
        || !["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(event.key)) return;
    const active = document.activeElement;
    const group = active instanceof Element
        ? active.closest(".dialog-actions, .dialog-confirm-actions") : null;
    if (!group || !active.matches("button")) return;
    const buttons = [...group.querySelectorAll("button:not(:disabled)")]
        .filter((control) => !control.hidden && control.getClientRects().length);
    const index = buttons.indexOf(active);
    if (index < 0 || buttons.length < 2) return;
    const direction = ["ArrowLeft", "ArrowUp"].includes(event.key) ? -1 : 1;
    return () => buttons[(index + direction + buttons.length) % buttons.length]
        .focus({ preventScroll: true });
}

function dismissDialogFromBackdrop() {
    if (popup.hidden) return;
    if (dialogDismissConfirmation) {
        clearDialogDismissConfirmation();
        return;
    }
    const owner = dialogState;
    const dismiss = () => {
        if (dialogState !== owner || popup.hidden) return;
        // Use the active panel's own close command so review tickets, scans and
        // nested panels are cleaned up exactly as with its visible Cancel key.
        if (owner?.dismiss) owner.dismiss.click();
        else closePanel();
    };
    const changed = [...(owner?.fields ?? [])].some(([field, value]) =>
        dialogForm.contains(field) && dialogFieldValue(field) !== value);
    if (!changed) { dismiss(); return; }
    const active = document.activeElement;
    const confirmation = document.createElement("div");
    confirmation.className = "dialog-dismiss-confirmation";
    confirmation.setAttribute("role", "alertdialog");
    confirmation.setAttribute("aria-labelledby", "dialog-dismiss-title");
    confirmation.setAttribute("aria-describedby", "dialog-dismiss-description");
    const title = document.createElement("h2");
    title.id = "dialog-dismiss-title";
    title.textContent = "Discard dialog changes?";
    const description = document.createElement("p");
    description.id = "dialog-dismiss-description";
    description.textContent = "This dialog has unapplied changes. The file's pending edits will be kept.";
    const actions = document.createElement("div");
    actions.className = "dialog-confirm-actions";
    const keep = button("Keep editing", () => clearDialogDismissConfirmation());
    const discard = button("Discard draft", () => {
        clearDialogDismissConfirmation(false);
        // Explicit discard includes Search preferences. Esc alone retains them.
        if (owner?.search && owner === dialogState) closePanel();
        else dismiss();
    });
    actions.append(keep, discard);
    confirmation.append(title, description, actions);
    dialogDismissConfirmation = {
        element: confirmation, active,
        selectionStart: active?.selectionStart, selectionEnd: active?.selectionEnd,
        selectionDirection: active?.selectionDirection,
    };
    dialogForm.inert = true;
    dialogDocumentation.inert = true;
    popup.append(confirmation);
    keep.focus();
    updateKeys(false);
}

dialogBackdrop.addEventListener("pointerdown", (event) => {
    event.preventDefault();
    event.stopPropagation();
});
dialogBackdrop.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    if (event.button === 0) dismissDialogFromBackdrop();
});
dialogBackdrop.addEventListener("contextmenu", (event) => event.preventDefault());

function openPanel(title, controls, mode = false) {
    pendingEditExit = null;
    cancelPointerGesture();
    clearDialogDismissConfirmation();
    pendingContextTarget = null;
    contextMenu?.close({ restoreFocus: false });
    menuBar?.close();
    closeIntegerReview();
    if (!popup.hidden) {
        const active = document.activeElement;
        panelStack.push({
            title: dialogTitle.textContent,
            controls: [...dialogForm.childNodes],
            onsubmit: dialogForm.onsubmit,
            mode: popup.classList.contains("mode"),
            modes,
            state: dialogState,
            scrollTop: dialogForm.querySelector(".dialog-content")?.scrollTop || 0,
            active,
            selectionStart: active?.selectionStart,
            selectionEnd: active?.selectionEnd,
            selectionDirection: active?.selectionDirection,
        });
    }
    fillPanel(title, controls, mode);
}

// The link beside the title leads to the topic of the window, so a touch screen
// without F1 reaches it too.
function setDialogTitle(title) {
    dialogTitle.textContent = title;
    const topic = documentationTopic(title);
    dialogDocumentation.hidden = !topic;
    if (topic) dialogDocumentation.href = documentationAddress(topic);
}

// Show other controls in the panel on top.
function fillPanel(title, controls, mode = false) {
    pendingAssemblySeed = null;
    setDialogTitle(title);
    const content = document.createElement("div");
    content.className = "dialog-content";
    const actions = document.createElement("div");
    actions.className = "dialog-actions";
    for (const control of controls) {
        // A file/choice list belongs to scrollable content; ordinary top-level
        // commands stay together in the footer without changing form ownership.
        const footer = control.matches?.("button:not([data-dialog-content]):not([role=option]):not([aria-current]), [data-dialog-actions]");
        (footer ? actions : content).append(control);
    }
    dialogForm.replaceChildren(content, actions);
    dialogState = {
        fields: new Map(),
        dismiss: [...dialogForm.querySelectorAll("button")].findLast((control) =>
            ["Esc", "Cancel", "Close"].includes(control.textContent.trim())),
    };
    rememberDialogFields();
    dialogForm.onsubmit = null;
    popup.classList.toggle("mode", mode);
    popup.hidden = false;
    dialogBackdrop.hidden = false;
    modes = controls.filter((control) => control.getAttribute?.("role") === "option");
    extensionMenu.inert = true;
    keys.inert = true;
    download.inert = true;
    const active = dialogForm.querySelector('[aria-selected="true"], input:not([type="checkbox"]):not([hidden]), select, button:not(:disabled)');
    (dialogForm.querySelector('[aria-selected="true"]') ?? active)?.focus();
    updateKeys();
}

function closePanel(options = {}) {
    clearDialogDismissConfirmation(false);
    closeIntegerReview();
    pendingAssemblySeed = null;
    if (textPatchPanel && (!panelStack.length || dialogForm.contains(textPatchPanel.offset))) {
        const { session, version, ticket } = textPatchPanel;
        textPatchPanel = null;
        if (ticket !== null && session === activeSession && version === documentVersion) {
            send("text_patch_cancel", { ticket });
        }
    }
    if (characterPanel && (!panelStack.length || dialogForm.contains(characterPanel.field))) {
        const { session, version, ticket } = characterPanel;
        characterPanel = null;
        if (session === activeSession && version === documentVersion) {
            send("text_character_cancel", { ticket });
        }
    }
    const previous = panelStack.pop();
    if (previous) {
        setDialogTitle(previous.title);
        dialogForm.replaceChildren(...previous.controls);
        dialogForm.onsubmit = previous.onsubmit;
        popup.classList.toggle("mode", previous.mode);
        modes = previous.modes;
        dialogState = previous.state;
        previous.active?.focus({ preventScroll: true });
        if (typeof previous.selectionStart === "number") {
            previous.active?.setSelectionRange?.(
                previous.selectionStart,
                previous.selectionEnd,
                previous.selectionDirection,
            );
        }
        const content = dialogForm.querySelector(".dialog-content");
        if (content) content.scrollTop = previous.scrollTop;
        renderTextPatch(frame?.text_patch);
        updateKeys(false);
        return;
    }
    closeAssemblyReview();
    if (cryptPanel) {
        const panel = cryptPanel;
        cryptPanel = null;
        cancelAnimationFrame(panel.inspect);
        if (panel.url) URL.revokeObjectURL(panel.url);
        if (panel.session === activeSession && frame?.crypt?.ticket === panel.ticket) {
            send("crypt_cancel", { close: true });
        }
    }
    popup.hidden = true;
    dialogBackdrop.hidden = true;
    const closedSearch = dialogState?.search;
    dialogState = undefined;
    if (closedSearch) renderPosition();
    dialogForm.onsubmit = null;
    modes = [];
    extensionMenu.inert = false;
    keys.inert = false;
    download.inert = false;
    if (frame?.annotations && !exporting && !options.keepAnnotations) send("annotation_hide");
    terminal.focus();
    updateKeys();
}

function closePanelStack(options) {
    panelStack.length = 0;
    closePanel(options);
}

function closeReferences() {
    send("named", { id: "analysis.close-reference-list" });
    closePanel();
    referencePanel = null;
}

function showReferenceQuery() {
    if (!frame || frame.editing || frame.mode === "Text" || frame.searching || frame.replaying || exporting) return;
    const config = frame.reference_query;
    const scope = document.createElement("select");
    scope.setAttribute("aria-label", "Reference scope");
    scope.append(
        new Option(config.image_scope, "image"),
        new Option("Current file-backed region", "region"),
        new Option("Completed selection", "selection"),
    );
    const scopeLabel = document.createElement("label");
    scopeLabel.append("Scope", scope);
    const stride = document.createElement("select");
    stride.setAttribute("aria-label", "Reference scan stride");
    stride.append(new Option("Cmd — checked instruction starts", "command"), new Option("1b — every byte", "byte"));
    stride.value = config.bytewise ? "byte" : "command";
    const strideLabel = document.createElement("label");
    strideLabel.append("Stride", stride);
    const raw = option("Include heuristic raw-pointer candidates", false);
    raw.field.disabled = !config.raw_pointers_available;
    if (!config.raw_pointers_available) raw.wrapper.title = "Available only in a raw file interpretation";
    const description = document.createElement("p");
    const note = document.createElement("p");
    note.setAttribute("role", "alert");
    note.hidden = true;
    const open = button("Open references", null, "submit");
    const updateDescription = () => {
        const selection = scope.value === "selection" && !config.selection_ready
            ? " Complete the marked block first."
            : "";
        const pointer = raw.field.disabled
            ? " Heuristic pointers require a raw file interpretation."
            : " Raw candidates are labeled separately and are opt-in.";
        description.textContent = `${scope.selectedOptions[0].textContent} · ${stride.selectedOptions[0].textContent}.${selection}${pointer}`;
    };
    scope.addEventListener("change", updateDescription);
    stride.addEventListener("change", updateDescription);
    updateDescription();
    const version = documentVersion;
    openPanel("Reference query", [
        scopeLabel, strideLabel, raw.wrapper, description, note, open, button("Esc", closePanel),
    ]);
    dialogForm.onsubmit = async (event) => {
        event.preventDefault();
        if (version !== documentVersion || open.disabled) return;
        open.disabled = true;
        note.hidden = true;
        const next = await send("reference_open", {
            scope: scope.value,
            bytewise: stride.value === "byte",
            raw_pointers: raw.field.checked,
        });
        if (next?.request_failed) {
            open.disabled = false;
            note.textContent = next.status;
            note.hidden = false;
            return;
        }
        // The result panel is rendered by the response frame over this chooser.
        // Discard the chooser from its return stack without closing the result.
        panelStack.length = 0;
    };
}

function showBranchTargets() {
    if (!frame || frame.mode !== "Decode" || frame.editing || frame.searching || frame.replaying || exporting) return;
    const branches = frame.branches ?? [];
    if (!branches.length) {
        status.textContent = "No labeled destination in the current Decode window";
        return;
    }
    const rows = document.createElement("select");
    rows.size = Math.min(10, branches.length);
    rows.setAttribute("aria-label", "Decode destinations");
    rows.replaceChildren(...branches.map((branch) =>
        new Option(`${branch.label}  ${branch.source}  ${branch.instruction}`, branch.number)));
    rows.selectedIndex = 0;
    const detail = document.createElement("pre");
    const note = document.createElement("p");
    note.setAttribute("role", "alert");
    note.hidden = true;
    const destination = button("Go to destination", null, "submit");
    const slot = button("Open pointer slot", null);
    const selected = () => branches[rows.selectedIndex];
    const update = () => {
        const branch = selected();
        detail.textContent = [
            branch.target ? `Destination ${branch.target}` : "Destination unresolved",
            branch.slot ? `Pointer slot ${branch.slot}` : "No pointer slot",
            branch.problem ?? "Checked against the current file interpretation",
        ].join("\n");
        destination.disabled = Boolean(branch.slot) && !branch.target;
        slot.disabled = !branch.slot;
        note.hidden = true;
    };
    rows.addEventListener("change", update);
    update();
    const navigate = async (id) => {
        destination.disabled = true;
        slot.disabled = true;
        const next = await send("named", { id, arguments: { index: selected().number } });
        if (next?.request_failed) {
            update();
            note.textContent = next.status;
            note.hidden = false;
        } else {
            closePanelStack();
        }
    };
    slot.addEventListener("click", () => navigate("navigate.open-branch-slot"));
    openPanel("Decode destinations", [rows, detail, note, destination, slot, button("Esc", closePanel)]);
    dialogForm.onsubmit = (event) => {
        event.preventDefault();
        navigate("navigate.follow-branch");
    };
}

function labeledRows(rows) {
    const list = document.createElement("dl");
    list.className = "labeled-rows";
    for (const [label, text] of rows) {
        const term = document.createElement("dt");
        term.textContent = label;
        const value = document.createElement("dd");
        value.textContent = text;
        list.append(term, value);
    }
    return list;
}

/** The complete text of the current Decode row. The page cuts a long one. */
function showCodeRow() {
    if (!frame || frame.mode !== "Decode" || frame.editing || operationBusy() || !frame.code_row?.length) return;
    openPanel("Row", [labeledRows(frame.code_row), button("Esc", closePanel)]);
}

/** What the file is, after the few details that the browser tells a page. */
async function showFileInformation() {
    if (!frame || operationBusy()) return;
    const session = activeSession;
    const next = await send("file_information");
    if (!next?.file_information || session !== activeSession) return;
    const { name, size, lastModified } = session.file;
    openPanel("File information", [labeledRows([
        ["File", name],
        ["File size", `${size} bytes`],
        ["Modified UTC", new Date(lastModified).toISOString().slice(0, 19).replace("T", " ")],
        ...next.file_information,
    ]), button("Esc", closePanel)]);
}

function closeInstructionRelocations() {
    instructionRelocationPanel = null;
    closePanel();
    send("close_instruction_relocations");
}

function renderInstructionRelocations(page) {
    if (!page) {
        if (dialogForm.contains(instructionRelocationPanel?.rows ?? null)) closePanel();
        instructionRelocationPanel = null;
        return;
    }
    if (instructionRelocationPanel && panelStack.some((panel) => panel.state === instructionRelocationPanel.state)) return;
    if (!dialogForm.contains(instructionRelocationPanel?.rows ?? null)) {
        const replacesCatalog = !popup.hidden && dialogTitle.textContent === "Advanced commands";
        const rows = document.createElement("select");
        rows.size = Math.min(10, Math.max(2, page.rows.length));
        rows.setAttribute("aria-label", "Relocation records");
        const summary = document.createElement("p");
        const follow = button("Go to record", null, "submit");
        openPanel(`Instruction relocations @ ${page.address}`, [summary, rows, follow,
            button("Close", closeInstructionRelocations)]);
        instructionRelocationPanel = { rows, summary, follow, state: dialogState };
        if (replacesCatalog) panelStack.length = 0;
        const openRecord = () => {
            if (rows.selectedIndex >= 0) {
                send("follow_instruction_relocation", { index: rows.selectedIndex });
            }
        };
        rows.addEventListener("dblclick", openRecord);
        rows.addEventListener("keydown", (event) => {
            if (event.key === "Enter") {
                event.preventDefault();
                openRecord();
            }
        });
        dialogForm.onsubmit = (event) => {
            event.preventDefault();
            openRecord();
        };
    }
    const { rows, summary, follow } = instructionRelocationPanel;
    const selected = rows.selectedIndex;
    rows.replaceChildren(...page.rows.map((label) => new Option(label)));
    rows.hidden = !page.rows.length;
    follow.disabled = rows.hidden;
    if (!rows.hidden) rows.selectedIndex = Math.max(0, Math.min(selected, rows.length - 1));
    summary.textContent = page.warning ?? (rows.hidden ? "No relocations write to this instruction" : "");
    summary.hidden = !summary.textContent;
    if (rows.hidden && document.activeElement === rows) dialogState.dismiss?.focus();
}

function renderReferencePanel(page) {
    if (!page) {
        if (referencePanel) closePanel();
        referencePanel = null;
        return;
    }
    const changePage = (backward) => send("named", { id: "analysis.reference-page", arguments: { backward } });
    if (!referencePanel) {
        const replacesCommandCatalog = !popup.hidden && dialogTitle.textContent === "Advanced commands";
        const scope = document.createElement("p");
        const summary = document.createElement("p");
        const rows = document.createElement("select");
        rows.size = 10;
        rows.setAttribute("aria-label", "Reference results");
        const follow = button("Go to source", null, "submit");
        const previous = button("Previous page", () => changePage(true));
        const next = button("Next page", () => changePage(false));
        referencePanel = { scope, summary, rows, follow, previous, next, page: null };
        openPanel(page.title, [scope, summary, rows, follow, previous, next, button("Close", closeReferences)]);
        if (replacesCommandCatalog) panelStack.length = 0;
        dialogForm.onsubmit = (event) => {
            event.preventDefault();
            if (rows.selectedIndex < 0) return;
            send("named", { id: "navigate.reference-hit", arguments: { index: rows.selectedIndex } });
        };
    }
    const panel = referencePanel;
    const selected = panel.page === page.page ? panel.rows.selectedIndex : page.selected;
    panel.page = page.page;
    panel.scope.textContent = `${page.scope} · ${page.classes}`;
    const state = {
        scanning: page.metadata_bytes_read == null
            ? `Scanning ${page.position}`
            : `Preparing metadata · ${page.metadata_bytes_read} B read`,
        more: "More results",
        complete: page.rows.length ? "End of results" : "No references",
        incomplete: page.incomplete_reason ?? "Incomplete reference metadata",
    };
    const count = page.rows.length;
    const hits = count === 1 ? "1 hit" : `${count} hits`;
    panel.summary.textContent = `Page ${page.page} · ${hits} · ${state[page.state]}`;
    const options = page.rows.map((row) => {
        const option = document.createElement("option");
        option.textContent = `${row.offset}  ${row.kind}  ${row.bytes}`;
        return option;
    });
    panel.rows.replaceChildren(...options);
    if (options.length) panel.rows.selectedIndex = Math.max(0, Math.min(selected, options.length - 1));
    panel.follow.disabled = !options.length;
    panel.previous.disabled = !page.has_previous;
    panel.next.disabled = page.state !== "more";
}

function selectMode() {
    if (!frame || frame.editing || frame.searching) return;
    const active = frame.mode.toLowerCase();
    modes = ["text", "hex", "decode"].map((mode) => {
        const control = button(mode[0].toUpperCase() + mode.slice(1), () => {
            closePanel();
            send("mode", { mode });
        });
        control.setAttribute("role", "option");
        control.setAttribute("aria-selected", String(mode === active));
        control.addEventListener("focus", () => {
            for (const item of modes) item.setAttribute("aria-selected", String(item === control));
        });
        return control;
    });
    openPanel("Select mode", modes, true);
}

function input(label, initial = "") {
    const wrapper = document.createElement("label");
    const field = document.createElement("input");
    field.type = "text";
    field.value = initial;
    field.maxLength = 4096;
    field.spellcheck = false;
    wrapper.append(label, field);
    return { wrapper, field };
}

function option(text, initiallyChecked = false) {
    const wrapper = document.createElement("label");
    const field = document.createElement("input");
    field.type = "checkbox";
    field.checked = initiallyChecked;
    wrapper.append(field, text);
    return { wrapper, field };
}

// A list with a key that selects the next entry. Each entry has a value, a
// text and the label of the key while it is the next one.
function cycledChoice(text, choices, selected) {
    const wrapper = document.createElement("label");
    const field = document.createElement("select");
    field.append(...choices.map(([value, name]) => new Option(name, value)));
    field.value = choices.some(([value]) => value === selected) ? selected : choices[0][0];
    wrapper.append(text, field);
    const next = button("", () => {
        field.selectedIndex = (field.selectedIndex + 1) % choices.length;
        field.dispatchEvent(new Event("change"));
    });
    const label = () => { next.textContent = choices[(field.selectedIndex + 1) % choices.length][2]; };
    field.addEventListener("change", label);
    label();
    return { wrapper, field, next };
}

const promptEncoder = new TextEncoder();
const unsafePromptInput = /[\u0000-\u001f\u007f-\u009f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/u;
const isPrintableAscii = (value) => /^[ -~]*$/.test(value);
const isUnicodeScalar = (value) => /^[^\uD800-\uDFFF]$/u.test(value);
// The characters of a list of bytes. The core reads it and explains a refusal.
const isHexListText = (value) => /^[0-9a-fx?\\\s,;:\-{}[\]()]*$/i.test(value);
const hexRowsToLine = (value) => value.replaceAll(/[\t\r\n]+/g, " ");
const maxSymbolBytes = 4096;
const isAddressText = (value) => /^[0-9a-fht.:+%$` -]*$/i.test(value);
const normalizeNumericPaste = (value) => value.replace(/^([+-]?)0[xX]([0-9a-f]+)$/i, "$1$2");

function bindDataOnlyPaste(field, error, { validate = () => true, byteLimit = field.maxLength,
    multiline = false, normalize = (value) => value } = {}) {
    field.addEventListener("input", () => { error.hidden = true; });
    field.addEventListener("paste", (event) => {
        event.preventDefault();
        const clipboard = event.clipboardData?.getData("text/plain");
        if (!clipboard) return;
        const pasted = normalize(multiline ? clipboard.replaceAll("\r\n", "\n") : clipboard);
        const start = field.selectionStart;
        const end = field.selectionEnd;
        const value = field.value.slice(0, start) + pasted + field.value.slice(end);
        let message;
        if (value.length > field.maxLength || promptEncoder.encode(value).length > byteLimit) {
            message = "Paste exceeds the field limit";
        } else if (unsafePromptInput.test(multiline ? pasted.replaceAll(/[\t\n]/g, "") : pasted)) {
            message = "Paste contains control characters";
        } else if (/[\uD800-\uDFFF]/u.test(value) || !validate(pasted, value)) {
            message = "Paste is outside the active field syntax";
        }
        if (message) {
            error.textContent = message;
            error.hidden = false;
        } else {
            field.setRangeText(pasted, start, end, "end");
            field.dispatchEvent(new Event("input", { bubbles: true }));
        }
    });
}

// `$` in an address entry becomes the last Calculator result, as in HIEW 8.63.
// A sign or a dot at the start stays, so the result can also be a distance or
// a mapped address. `accepts` tells such an entry from a name with a `$`.
function bindCalculatorResult(field, digits, accepts = () => true) {
    field.addEventListener("input", () => {
        const { value, selectionEnd } = field;
        if (!value.includes("$") || !accepts(value)) return;
        const start = /^[-+.]/.exec(value)?.[0] ?? "";
        const result = frame.calculator_last.padStart(digits, "0");
        const rest = value.slice(value.lastIndexOf("$") + 1, selectionEnd);
        field.value = `${start}${result}h${rest}`;
    });
}

function inputPanel(title, label, initial, action, {
    options = [], buttons = [], validatePaste, normalizePaste, waitForResult = true, maxLength, pasteByteLimit,
    cancel = closePanel,
} = {}) {
    const entry = input(label, initial);
    if (maxLength !== undefined) entry.field.maxLength = maxLength;
    const error = document.createElement("div");
    error.setAttribute("role", "alert");
    error.hidden = true;
    bindDataOnlyPaste(entry.field, error, {
        validate: validatePaste, byteLimit: pasteByteLimit, normalize: normalizePaste,
    });
    openPanel(title, [entry.wrapper, ...options.map((entry) => entry.wrapper), error,
        button("Enter", null, "submit"), ...buttons, button("Esc", cancel)]);
    entry.field.select();
    dialogForm.onsubmit = async (event) => {
        event.preventDefault();
        const value = entry.field.value;
        if (!waitForResult) {
            closePanel();
            action(value);
            return;
        }
        const submit = dialogForm.querySelector('[type="submit"]');
        submit.disabled = true;
        const next = await action(value);
        submit.disabled = false;
        if (!next || !dialogForm.contains(entry.field)) return;
        if (next.request_failed) {
            error.textContent = next.status;
            error.hidden = false;
            entry.field.focus();
            return;
        }
        closePanel();
    };
    return entry.field;
}

async function showTextCharacter() {
    if (!popup.hidden || !frame?.editing || frame.mode !== "Text" || !frame.text.can_edit || operationBusy()) return;
    const session = activeSession;
    const version = documentVersion;
    textCharacterTicket = (textCharacterTicket + 1) >>> 0;
    const ticket = textCharacterTicket;
    const opened = await send("text_character_open", { ticket });
    if (!opened || opened.request_failed || session !== activeSession || version !== documentVersion
        || ticket !== textCharacterTicket || !popup.hidden) return;
    const panel = { session, version, ticket };
    panel.field = inputPanel("Write character", "Character", "", async (input) => {
        if (characterPanel !== panel || session !== activeSession || version !== documentVersion) return null;
        if (!isUnicodeScalar(input)) return { request_failed: true, status: "Enter one character." };
        const result = await send("text_character_apply", { ticket, input });
        if (characterPanel === panel && result && !result.request_failed) characterPanel = null;
        return result;
    }, {
        maxLength: 2,
        pasteByteLimit: 4,
        validatePaste: (_pasted, value) => isUnicodeScalar(value),
    });
    characterPanel = panel;
}

function showTextPatch() {
    if (!popup.hidden || frame?.mode !== "Text" || !frame.text.can_patch || operationBusy()) return;
    const offset = input("Source offset (hex)", frame.block_marked ? frame.block_offset : frame.cursor);
    const length = input("Source length (hex)", frame.block_marked ? frame.block_length : "0");
    const replacement = document.createElement("textarea");
    replacement.rows = 3;
    replacement.maxLength = 4096;
    replacement.spellcheck = false;
    const label = document.createElement("label");
    label.append("Replacement text", replacement);
    const progress = document.createElement("div");
    progress.setAttribute("role", "status");
    const error = document.createElement("div");
    error.setAttribute("role", "alert");
    error.hidden = true;
    const review = document.createElement("pre");
    review.tabIndex = 0;
    review.setAttribute("aria-label", "Reviewed source range and replacement bytes");
    review.hidden = true;
    const preview = button("Preview", null, "submit");
    const apply = button("Apply", async () => {
        if (panel.ticket === null || apply.disabled) return;
        apply.disabled = true;
        preview.disabled = true;
        const next = await send("text_patch_apply", { ticket: panel.ticket });
        if (textPatchPanel !== panel) return;
        if (next && !next.request_failed) {
            panel.ticket = null;
            closePanel();
        } else {
            failed(next?.status || "The patch could not be applied.");
        }
    });
    apply.disabled = true;
    const panel = {
        session: activeSession, version: documentVersion, ticket: null, offset: offset.field,
        preview, apply, progress, error, review,
    };
    const failed = (message) => {
        progress.textContent = "";
        preview.disabled = false;
        error.textContent = message;
        error.hidden = false;
    };
    for (const field of [offset.field, length.field, replacement]) {
        const numeric = field !== replacement;
        if (numeric) field.maxLength = 18;
        bindDataOnlyPaste(field, error, numeric
            ? { validate: (_pasted, value) => /^(?:0x)?[0-9a-f]*$/i.test(value), byteLimit: 18 }
            : { multiline: true, byteLimit: 4096 });
        field.addEventListener("input", () => {
            if (panel.ticket !== null) send("text_patch_cancel", { ticket: panel.ticket });
            panel.ticket = null;
            progress.textContent = "";
            review.hidden = true;
            error.hidden = true;
            preview.disabled = false;
            apply.disabled = true;
        });
    }
    textPatchPanel = panel;
    openPanel("Edit ISO-2022-JP text", [offset.wrapper, length.wrapper, label, progress, error,
        review, preview, apply, button("Cancel", closePanel)]);
    dialogForm.onsubmit = async (event) => {
        event.preventDefault();
        if (preview.disabled) return;
        const ticket = textPatchTicket = (textPatchTicket + 1) >>> 0;
        panel.ticket = ticket;
        preview.disabled = true;
        apply.disabled = true;
        review.hidden = true;
        error.hidden = true;
        progress.textContent = "Checking decoder context";
        const next = await send("text_patch_prepare", {
            ticket, offset: offset.field.value, length: length.field.value, input: replacement.value,
        });
        if (textPatchPanel === panel && panel.ticket === ticket && (!next || next.request_failed)) {
            failed(next?.status || "The preview could not be prepared.");
        }
    };
}

function renderTextPatch(patch) {
    const panel = textPatchPanel;
    if (!panel || !patch || patch.ticket !== panel.ticket || panel.session !== activeSession
        || panel.version !== documentVersion || !dialogForm.contains(panel.offset)) return;
    if (patch.state !== "ready") {
        const failed = patch.state === "failed";
        panel.progress.textContent = failed ? "" : patch.status;
        panel.error.hidden = !failed;
        if (failed) panel.error.textContent = patch.status;
        panel.preview.disabled = !failed;
        return;
    }
    if (!panel.review.hidden) return;
    panel.progress.textContent = "";
    panel.review.textContent = [
        `Source range 0x${patch.offset} + 0x${patch.length}`,
        `Length change ${patch.delta} bytes`,
        "", "Replacement bytes", patch.bytes || "(empty)",
        "", "State transitions at replacement offsets",
        ...(patch.transitions.length ? patch.transitions : ["(none)"]),
    ].join("\n");
    panel.review.hidden = false;
    panel.preview.disabled = false;
    panel.apply.disabled = false;
    panel.apply.focus();
}

function goto() {
    if (frame && !frame.searching) {
        const field = inputPanel("Goto", "Offset or name", frame.cursor, (input) => send("goto", { input }),
            { normalizePaste: normalizeNumericPaste, maxLength: maxSymbolBytes + 2 });
        bindCalculatorResult(field, 16, isAddressText);
    }
}

async function copyBlock(characters) {
    if (!frame || frame.editing || operationBusy()) return;
    const answer = await send("copy_block", { characters });
    if (typeof answer?.clipboard !== "string") return;
    try {
        await navigator.clipboard.writeText(answer.clipboard);
    } catch {
        status.textContent = "Clipboard unavailable. Use Download raw block.";
    }
}

async function copyAddress() {
    if (!frame || frame.editing || operationBusy() || !frame.address_copy) return;
    const address = frame.address_copy;
    try {
        await navigator.clipboard.writeText(address);
        status.textContent = `Address copied: ${address}`;
    } catch {
        const shown = input("Address", address);
        shown.field.readOnly = true;
        const note = document.createElement("p");
        note.textContent = "Clipboard unavailable. Select the address and copy it manually.";
        openPanel("Current address", [shown.wrapper, note, button("Close", closePanel)]);
        shown.field.select();
    }
}

const utf16Offsets = [["even", "Even", "Even"], ["odd", "Odd", "Odd"], ["both", "Even and odd", "Both"]];
const outsideTextEncodings = [
    ["utf8", "UTF-8", "Utf8"], ["utf16-le", "UTF-16LE", "Utf16"], ["utf16-be", "UTF-16BE", "Utf16B"],
];

function searchOptions() {
    return activeSession.searchChange ?? { backward: frame.search_backward, block: frame.search_block };
}

function changeSearchOptions(action, options) {
    // F7 may arrive before the worker has answered Escape or Alt+F7.
    const session = activeSession;
    session.searchChange = options;
    send(action, action === "search_dismiss" ? options : {}).then(() => {
        if (session.searchChange !== options) return;
        session.searchChange = null;
        if (session === activeSession) renderPosition();
    });
}

function search() {
    if (!frame || frame.searching || frame.editing) return;
    const session = activeSession;
    const version = documentVersion;
    const profile = frame.text;
    const saved = session.searchDraft;
    const outsideText = frame.mode !== "Text";
    const draft = saved && (saved.hex || saved.instructions || (outsideText
        ? outsideTextEncodings.some(([encoding]) => encoding === saved.encoding)
        : saved.encoding === profile.search_encoding))
        ? saved : { input: "", hex: outsideText };
    const original = searchOptions();
    const hex = option("Hex bytes (? masks)", draft.hex);
    const instructions = option("Instructions (/ separated)", draft.instructions);
    const byByte = option("Instruction search by byte", draft.byByte);
    const backward = option("Backward", original.backward);
    const caseLabel = profile.search_case === "oem"
        ? "Ignore case (" + profile.search_encoding.toUpperCase() + ")" : "Ignore ASCII case";
    const insensitive = option(caseLabel, profile.search_case !== "exact" && (draft.insensitive ?? true));
    // Hex and Decode have no Text encoding. UTF-16 there can start anywhere.
    const utf16 = outsideText
        ? cycledChoice("Text encoding", outsideTextEncodings, draft.encoding)
        : profile.search_alignment ? cycledChoice("UTF-16 offsets", utf16Offsets, draft.alignment) : null;
    const block = option("Marked block only", original.block);
    const updateTextOptions = () => {
        const character = !hex.field.checked && !instructions.field.checked;
        insensitive.field.disabled = !character || profile.search_case === "exact";
        if (utf16) {
            utf16.field.disabled = utf16.next.disabled = !character;
            utf16.field.title = utf16.next.title = character ? "" : "Choose a character query.";
        }
        insensitive.field.title = !character ? "Choose a character query."
            : insensitive.field.disabled ? "This encoding requires exact case." : "";
        if (dialogState?.search) updateKeys(false);
    };
    hex.field.addEventListener("change", updateTextOptions);
    instructions.field.addEventListener("change", updateTextOptions);
    updateTextOptions();
    const cancel = () => {
        const options = { backward: backward.field.checked, block: block.field.checked };
        if (session === activeSession && version === documentVersion
            && (options.backward !== original.backward || options.block !== original.block)) {
            changeSearchOptions("search_dismiss", options);
        }
        closePanel();
    };
    let counting = false;
    inputPanel("Search", "Find", draft.input, (input) => {
        const nextDraft = {
            input,
            encoding: outsideText ? utf16.field.value : profile.search_encoding,
            hex: hex.field.checked,
            instructions: instructions.field.checked,
            byByte: byByte.field.checked,
            insensitive: insensitive.field.checked,
            alignment: outsideText ? undefined : utf16?.field.value,
        };
        const count = counting;
        counting = false;
        let response;
        if (instructions.field.checked) {
            response = send("instruction_search", {
                input, count,
                by_byte: byByte.field.checked,
                backward: backward.field.checked,
                block: block.field.checked,
            });
        } else {
            response = send("search", {
                input, count, hex: hex.field.checked, backward: backward.field.checked,
                insensitive: !insensitive.field.disabled && insensitive.field.checked,
                ...(hex.field.checked || !utf16 ? {} : { [outsideText ? "encoding" : "alignment"]: utf16.field.value }),
                block: block.field.checked,
            });
        }
        return response.then((next) => {
            if (next?.searching && !next.request_failed) {
                // A count ends without a match, so its text is kept at once.
                if (count) session.searchDraft = nextDraft;
                else session.pendingSearchDraft = nextDraft;
            }
            return next;
        });
    }, {
        options: [hex, instructions, byByte, backward, insensitive, block, ...(utf16 ? [utf16] : [])],
        cancel,
        validatePaste: (text) => instructions.field.checked
            ? isPrintableAscii(text)
            : !hex.field.checked || isHexListText(text),
        normalizePaste: (text) => hex.field.checked && !instructions.field.checked ? hexRowsToLine(text) : text,
    });
    const last = button("F5 GoLast", () => {
        closePanel();
        send("named", { id: "navigate.last-search-hit" });
    });
    const count = button("F11 Count", () => {
        counting = true;
        dialogForm.requestSubmit();
    });
    count.title = "Count the matches in the area without moving";
    last.disabled = !frame.can_go_last;
    if (last.disabled) last.title = "Find a match in the current document first.";
    dialogState.search = {
        F2: backward.field, F3: insensitive.field, F4: block.field, F5: last,
        ...(utf16 ? { F6: utf16.next } : {}), F11: count, Escape: dialogState.dismiss,
    };
    backward.field.addEventListener("change", renderPosition);
    block.field.addEventListener("change", renderPosition);
    for (const { field } of [backward, block, insensitive, ...(utf16 ? [utf16] : [])]) {
        field.addEventListener("change", () => updateKeys(false));
    }
    updateKeys(false);
    renderPosition();
    dialogForm.querySelector(".dialog-actions").append(last, count, button("Repeat previous search", () => {
        closePanel();
        repeatSearch();
    }));
}

function closeFileSetPanel() {
    const state = fileSetPanel;
    if (state?.running || state?.applying) {
        state.canceled = true;
        if (state.running && state.current) {
            void sendToSession(state.current, "file_set_search_cancel", { ticket: state.ticket });
        }
    }
    fileSetPanel = null;
    for (const url of fileSetUrls) URL.revokeObjectURL(url);
    fileSetUrls.clear();
    closePanelStack();
}

function fileSetReviewText(state) {
    const selected = state.choices.filter((choice) => choice.field.checked);
    const mode = state.hex.field.checked ? "Hex bytes" : "Text using each file's active encoding";
    const lines = [
        `Files (${selected.length}):`,
        ...selected.map((choice) => `  ${sessionLabel(choice.session)} · ${choice.session.file.size} bytes`),
        `Query: ${mode} · ${state.query.field.value || "(empty)"}`,
        `Direction: ${state.backward.field.checked ? "Backward" : "Forward"}`,
    ];
    if (!state.hex.field.checked) {
        lines.push(`Case: ${state.insensitive.field.checked ? "ASCII-insensitive" : "Exact"}`);
    }
    if (state.replace) {
        lines.push(`Replacement: ${mode} · ${state.replacement.field.value || "(delete matches)"}`);
    }
    return lines.join("\n");
}

function updateFileSetProgress(state, message = "") {
    if (fileSetPanel !== state || !state.progress?.isConnected) return;
    const rows = state.results.map((result) =>
        `${sessionLabel(result.session)}: ${result.status}${result.hits.length ? ` · ${result.hits.length} hits` : ""}`);
    state.progress.textContent = [message, ...rows].filter(Boolean).join("\n");
}

async function scanReviewedFileSet(state) {
    state.running = true;
    state.scan.disabled = true;
    state.cancel.textContent = "Cancel scan";
    state.results = state.selected.map((session) => ({
        session, generation: null, hits: [], status: "queued",
    }));
    for (let index = 0; index < state.results.length; index++) {
        const result = state.results[index];
        if (state.canceled || fileSetPanel !== state) {
            result.status = "canceled before scan";
            continue;
        }
        if (state.totalHits >= MAX_FILE_SET_HITS) {
            result.status = "not scanned · shared result limit reached";
            state.limitReached = true;
            continue;
        }
        state.current = result.session;
        result.status = "starting";
        updateFileSetProgress(state, `Scanning ${index + 1} / ${state.results.length}`);
        let next = await sendToSession(result.session, "file_set_search_start", {
            ticket: state.ticket,
            input: state.queryValue,
            hex: state.hexValue,
            backward: state.backwardValue,
            insensitive: state.insensitiveValue,
        });
        if (!next || next.request_failed || !next.file_set_search) {
            result.status = `failed · ${next?.status || "worker did not return a search frame"}`;
            continue;
        }
        result.generation = next.file_set_search.generation;
        result.status = "searching";
        for (;;) {
            if (state.canceled || fileSetPanel !== state) {
                next = await sendToSession(result.session, "file_set_search_cancel", {
                    ticket: state.ticket,
                });
                result.status = "canceled";
                break;
            }
            if (state.totalHits >= MAX_FILE_SET_HITS) {
                await sendToSession(result.session, "file_set_search_cancel", { ticket: state.ticket });
                result.status = "partial · shared result limit reached";
                state.limitReached = true;
                break;
            }
            next = await sendToSession(result.session, "file_set_search_step", {
                ticket: state.ticket,
            });
            const searchFrame = next?.file_set_search;
            if (!next || next.request_failed || !searchFrame) {
                result.status = `failed · ${next?.status || "worker did not return a search frame"}`;
                break;
            }
            if (searchFrame.hit) {
                result.hits.push({ ...searchFrame.hit, session: result.session, result });
                state.totalHits++;
            }
            result.status = searchFrame.state === "match" ? "searching" : searchFrame.state;
            updateFileSetProgress(state, `Scanning ${index + 1} / ${state.results.length}`);
            if (["complete", "partial", "canceled", "failed"].includes(searchFrame.state)) break;
        }
    }
    state.current = null;
    state.running = false;
    if (fileSetPanel !== state) return;
    renderFileSetResults(state);
}

async function navigateFileSetHit(state, hit, error) {
    const next = await sendToSession(hit.session, "file_set_navigate", {
        ticket: state.ticket,
        generation: hit.result.generation,
        offset: hit.offset,
        original: hit.original,
    });
    if (!next || next.request_failed) {
        error.textContent = next?.status || "The file-set result is no longer available.";
        error.hidden = false;
        return;
    }
    const origin = state.origin;
    fileSetPanel = null;
    for (const url of fileSetUrls) URL.revokeObjectURL(url);
    fileSetUrls.clear();
    closePanelStack();
    fileSetNavigationOrigin = sessions.includes(origin) && origin.file ? origin : null;
    activateSession(hit.session);
    status.textContent = `Opened reviewed match at ${hit.display_offset}`
        + (fileSetNavigationOrigin ? " · use Return to file-set origin from Commands" : "");
}

function fileSetOutcomeText(state) {
    return state.results.map((result) =>
        `${sessionLabel(result.session)}: ${result.status}${result.hits.length ? ` · ${result.hits.length} hits` : ""}`)
        .join("\n");
}

async function applyReviewedFileSet(state, selected, error) {
    if (state.applying || state.applied) return;
    const chosen = selected.filter((entry) => entry.field.checked);
    if (!chosen.length) {
        error.textContent = "Select at least one reviewed match.";
        error.hidden = false;
        return;
    }
    state.applying = true;
    error.hidden = true;
    const groups = new Map();
    for (const entry of chosen) {
        const rows = groups.get(entry.hit.result) ?? [];
        rows.push(entry.hit);
        groups.set(entry.hit.result, rows);
    }
    for (const [result, hits] of groups) result.status = `staged · ${hits.length} replacements`;
    renderFileSetResults(state);
    for (const [result, hits] of groups) {
        if (state.canceled || fileSetPanel !== state) {
            result.status = "canceled before apply";
            continue;
        }
        const next = await sendToSession(result.session, "file_set_replace", {
            ticket: state.ticket,
            generation: result.generation,
            replacement: state.replacementValue,
            hex: state.hexValue,
            replacements: hits.map((hit) => ({ offset: hit.offset, original: hit.original })),
        });
        if (!next || next.request_failed || !next.file_set_replace) {
            result.status = `failed · ${next?.status || "worker rejected the replacement plan"}`;
            continue;
        }
        result.status = next.file_set_replace.state === "unchanged"
            ? "unchanged" : `applied · ${hits.length} replacements`;
        if (next.file_set_replace.state === "unchanged") continue;
        const exported = await exportSessionCopy(result.session);
        if (!exported) {
            result.status += " · export failed; edits remain pending";
            continue;
        }
        const url = URL.createObjectURL(exported.blob);
        fileSetUrls.add(url);
        result.download = { url, name: exported.name };
        result.status += " · patched copy ready";
    }
    state.applying = false;
    state.applied = true;
    if (fileSetPanel === state) renderFileSetResults(state);
}

function renderFileSetResults(state) {
    const summary = document.createElement("pre");
    summary.textContent = [
        `Reviewed query: ${state.hexValue ? "Hex" : "Text"} ${state.queryValue}`,
        state.replace ? `Reviewed replacement: ${state.replacementValue || "(delete matches)"}` : "",
        `Outcome: ${state.totalHits} retained hits${state.limitReached ? ` (limited to ${MAX_FILE_SET_HITS})` : ""}`,
        fileSetOutcomeText(state),
    ].filter(Boolean).join("\n");
    const error = document.createElement("div");
    error.setAttribute("role", "alert");
    error.hidden = true;
    const controls = [summary, error];
    const selected = [];
    for (const result of state.results) {
        for (const hit of result.hits) {
            const description = `${sessionLabel(result.session)}  ${hit.display_offset}  `
                + hit.original.map((byte) => byte.toString(16).padStart(2, "0").toUpperCase()).join(" ");
            if (state.replace && !state.applied) {
                const choice = option(description, true);
                choice.wrapper.dataset.dialogContent = "";
                selected.push({ field: choice.field, hit });
                controls.push(choice.wrapper);
            } else {
                const row = button(description, () => navigateFileSetHit(state, hit, error));
                row.dataset.dialogContent = "";
                controls.push(row);
            }
        }
        if (result.download) {
            const link = document.createElement("a");
            link.href = result.download.url;
            link.download = result.download.name;
            link.textContent = `Download ${result.download.name}`;
            controls.push(link);
        }
    }
    if (state.replace && !state.applied) {
        controls.push(button(state.applying ? "Applying…" : "Apply reviewed replacements", () => {
            void applyReviewedFileSet(state, selected, error);
        }));
    }
    controls.push(button(state.applying ? "Cancel remaining files" : "Close", closeFileSetPanel));
    openPanel(state.replace ? "Reviewed file-set replacement" : "File-set search results", controls);
    panelStack.length = 0;
    fileSetPanel = state;
}

function showFileSetSearch(replace = false) {
    const eligible = sessions.filter((session) => session.file && session.ready && !session.error
        && session.frame && !session.exporting && !session.frame.replaying);
    if (!eligible.length || !popup.hidden) {
        status.textContent = "Open at least one ready local file session first.";
        return;
    }
    for (const url of fileSetUrls) URL.revokeObjectURL(url);
    fileSetUrls.clear();
    fileSetTicket = (fileSetTicket + 1) >>> 0;
    const state = {
        ticket: fileSetTicket, replace, origin: activeSession, canceled: false, running: false,
        applying: false, applied: false, totalHits: 0, limitReached: false, results: [], current: null,
    };
    state.choices = eligible.map((session) => {
        const choice = option(`${sessionLabel(session)} · ${session.file.size} bytes`, true);
        choice.session = session;
        choice.wrapper.dataset.dialogContent = "";
        return choice;
    });
    state.query = input("Find", "");
    state.hex = option("Hex bytes (? masks)", frame?.mode !== "Text");
    state.backward = option("Backward", false);
    state.insensitive = option("Ignore ASCII case", false);
    state.replacement = input("Replace with", "");
    const review = document.createElement("pre");
    const error = document.createElement("div");
    error.setAttribute("role", "alert");
    error.hidden = true;
    bindDataOnlyPaste(state.query.field, error, {
        validate: (text) => !state.hex.field.checked || isHexListText(text),
        normalize: (text) => state.hex.field.checked ? hexRowsToLine(text) : text,
    });
    if (replace) {
        bindDataOnlyPaste(state.replacement.field, error, {
            validate: (text) => !state.hex.field.checked || isHexListText(text) && !text.includes("?"),
            normalize: (text) => state.hex.field.checked ? hexRowsToLine(text) : text,
        });
    }
    state.progress = document.createElement("pre");
    state.scan = button("Scan reviewed files", null, "submit");
    state.cancel = button("Cancel", closeFileSetPanel);
    const updateReview = () => { review.textContent = fileSetReviewText(state); };
    for (const field of [state.query.field, state.hex.field, state.backward.field,
        state.insensitive.field, state.replacement.field, ...state.choices.map((choice) => choice.field)]) {
        field.addEventListener("input", updateReview);
        field.addEventListener("change", updateReview);
    }
    updateReview();
    const controls = [
        ...state.choices.map((choice) => choice.wrapper),
        state.query.wrapper, state.hex.wrapper, state.backward.wrapper, state.insensitive.wrapper,
        ...replace ? [state.replacement.wrapper] : [],
        review, state.progress, error, state.scan, state.cancel,
    ];
    openPanel(replace ? "Replace in selected files" : "Search selected files", controls);
    fileSetPanel = state;
    dialogForm.onsubmit = (event) => {
        event.preventDefault();
        if (state.running) return;
        state.selected = state.choices.filter((choice) => choice.field.checked)
            .map((choice) => choice.session);
        if (!state.selected.length) {
            error.textContent = "Select at least one file.";
            error.hidden = false;
            return;
        }
        if (!state.query.field.value) {
            error.textContent = "Enter a non-empty search query.";
            error.hidden = false;
            return;
        }
        state.queryValue = state.query.field.value;
        state.hexValue = state.hex.field.checked;
        state.backwardValue = state.backward.field.checked;
        state.insensitiveValue = state.insensitive.field.checked;
        state.replacementValue = state.replacement.field.value;
        error.hidden = true;
        void scanReviewedFileSet(state);
    };
    state.query.field.focus();
}

function returnFileSetOrigin() {
    const origin = fileSetNavigationOrigin;
    fileSetNavigationOrigin = null;
    if (!origin || !sessions.includes(origin) || !origin.file) {
        status.textContent = "The original file-set session is no longer open.";
        return;
    }
    activateSession(origin);
    status.textContent = "Returned to the original file-set session and pending edit state";
}

async function countMatches() {
    if (!frame || frame.editing || frame.searching) return;
    const next = await send("search_count");
    if (next?.search_prompt) search();
}

async function repeatSearch() {
    if (!frame || frame.editing || frame.searching) return;
    const next = await send("search_repeat");
    // HIEW 8.63 opens Search when there is no query to repeat.
    if (next?.search_prompt) search();
}

function canEditInteger() {
    return frame?.editing && frame.mode === "Hex" && !frame.replaying && !frame.searching && !exporting;
}

function chooseInteger() {
    if (!canEditInteger()) return;
    const choices = integerEditors.map(([editor, label]) => {
        const choice = button(label, () => {
            closePanel();
            openInteger(editor);
        });
        choice.dataset.dialogContent = "";
        return choice;
    });
    openPanel("Numeric edit", [...choices, button("Cancel", closePanel)]);
}

function openInteger(editor) {
    if (!canEditInteger()) return;
    const title = integerEditors.find(([id]) => id === editor)[1];
    const summary = document.createElement("p");
    const error = document.createElement("p");
    error.setAttribute("role", "alert");
    error.hidden = true;
    const order = document.createElement("select");
    const orderLabel = document.createElement("label");
    orderLabel.append("Byte order", order);
    for (const [value, label] of [["LE", "Little-endian"], ["BE", "Big-endian"]]) {
        order.add(new Option(label, value));
    }
    const contents = document.createElement("div");
    const help = document.createElement("details");
    const helpTitle = document.createElement("summary");
    helpTitle.textContent = "Help";
    const bits = editor.endsWith("-bits");
    const helpText = bits
        ? "Select bits to change the value, then apply the draft as one edit."
        : "Enter hexadecimal, or append t for decimal. A leading minus sign uses the signed range.";
    help.append(helpTitle, helpText);
    const apply = button("Apply", null, "submit");
    openPanel(title, [summary, orderLabel, contents, error, help, apply, button("Cancel", closePanel)]);
    const panel = { contents, summary, error, order, help, helpTitle, apply, bits, documentVersion };
    integerPanel = panel;
    function loadValue() {
        panel.ticket = ++integerTicket;
        panel.loaded = false;
        apply.disabled = true;
        summary.textContent = "Reading the selected bytes…";
        error.hidden = true;
        send("integer_open", { ticket: panel.ticket, editor, big_endian: order.value === "BE" });
    }
    order.addEventListener("change", loadValue);
    dialogForm.onsubmit = (event) => {
        event.preventDefault();
        if (apply.disabled || !canEditInteger()) return;
        apply.disabled = true;
        send("integer_apply", { ticket: panel.ticket, input: panel.value() });
    };
    loadValue();
}

function closeIntegerReview() {
    if (!integerPanel) return;
    integerPanel = null;
    send("integer_cancel");
}

function renderIntegerReview(review) {
    const panel = integerPanel;
    if (!panel) return;
    if (panel.documentVersion !== documentVersion || !canEditInteger()) {
        closePanel();
        return;
    }
    if (review?.ticket !== panel.ticket) return;
    if (review.applied) {
        closePanel();
        return;
    }
    panel.error.textContent = review.error ?? "";
    panel.error.hidden = !review.error;
    panel.apply.disabled = !review.width;
    if (!review.width || panel.loaded) return;
    panel.loaded = true;
    panel.summary.textContent = `${review.start}–${review.end} · ${review.width} bits · ${review.order}`;
    if (panel.bits) {
        const value = BigInt(`0x${review.value}`);
        const fields = [];
        const group = document.createElement("div");
        group.className = "integer-bits";
        for (let bit = review.width - 1; bit >= 0; bit--) {
            const mask = 1n << BigInt(bit);
            const { wrapper, field } = option(String(bit), Boolean(value & mask));
            field.setAttribute("aria-label", `Bit ${bit}`);
            fields.push({ field, mask });
            group.append(wrapper);
        }
        panel.value = () => fields.reduce((value, { field, mask }) =>
            field.checked ? value | mask : value, 0n).toString(16);
        panel.contents.replaceChildren(group);
        rememberDialogFields(panel.contents);
        fields[0].field.focus();
    } else {
        const { wrapper, field } = input("Value", review.value);
        field.maxLength = 64;
        bindDataOnlyPaste(field, panel.error, {
            validate: isPrintableAscii,
            normalize: normalizeNumericPaste,
        });
        panel.value = () => field.value;
        panel.contents.replaceChildren(wrapper);
        rememberDialogFields(panel.contents);
        field.focus();
        field.select();
    }
}

function reverseSearch() {
    if (!frame || frame.editing || frame.searching) return;
    const { backward, block } = searchOptions();
    changeSearchOptions("search_reverse", { backward: !backward, block });
}

function findDifferentByte() {
    if (frame && !frame.editing && !operationBusy()) send("search_different_byte");
}

function assemble() {
    if (frame?.editing && frame.mode === "Decode") {
        const field = assemblySource("");
        const ticket = ++assemblyTicket;
        pendingAssemblySeed = { ticket, field, documentVersion, frame };
        field.addEventListener("input", () => { pendingAssemblySeed = null; }, { once: true });
        send("assembly_seed", { ticket });
    }
}

function assemblySource(source) {
    const field = inputPanel("Assembler", "Instruction", source, writeInstruction, {
        maxLength: 256, // hiewbie_core::assembly::MAX_SOURCE_BYTES
        validatePaste: isPrintableAscii,
        buttons: [button("Preview", () => {
            const value = field.value;
            closePanel();
            openAssemblyReview(value);
        })],
    });
    return field;
}

// Write the shortest encoding and open the field for the next instruction.
async function writeInstruction(source, overwrite = false) {
    const ticket = ++assemblyTicket;
    const review = (await send("assembly_review", {
        ticket, input: source, candidate: 0, span: null, pad: false,
    }))?.assembly_review;
    if (review?.ticket !== ticket) return null;
    const asks = !review.error && review.following > 0 && overwrite !== true;
    const applied = review.error || asks ? null : (await send("assembly_apply", { ticket }))?.assembly_review;
    send("assembly_cancel");
    if (asks) {
        askOverwrite(source, review.following);
        return null;
    }
    if (!applied?.applied) {
        return { request_failed: true, status: review.error ?? applied?.error ?? "Preview the instruction again" };
    }
    closePanelStack();
    if (applied.more) assemble();
    return null;
}

function askOverwrite(source, count) {
    const question = document.createElement("p");
    question.textContent = `Overwrite the next ${count === 1 ? "byte" : `${count} bytes`}?`;
    const yes = button("Yes", async () => {
        closePanel();
        const error = dialogForm.querySelector('[role="alert"]');
        const result = await writeInstruction(source, true);
        if (!result?.request_failed) return;
        error.textContent = result.status;
        error.hidden = false;
    });
    const no = button("No", closePanel);
    openPanel("Assembler", [question, yes, no]);
    overwriteQuestion = { y: yes, n: no };
    no.focus();
}

function renderAssemblySeed(seed) {
    const pending = pendingAssemblySeed;
    if (!pending || seed?.ticket !== pending.ticket) return;
    pendingAssemblySeed = null;
    if (pending.documentVersion !== documentVersion || pending.frame.cursor !== frame.cursor ||
        pending.frame.generation !== frame.generation || pending.frame.profile !== frame.profile ||
        !frame.editing || frame.mode !== "Decode" || pending.field.value !== "") return;
    pending.field.value = seed.source;
    acceptInitializedDialogField(pending.field);
    pending.field.select();
}

function openAssemblyReview(source) {
    const candidate = document.createElement("select");
    const encoding = document.createElement("label");
    encoding.append("Encoding", candidate);
    const span = input("Span (bytes)");
    const maxSpan = 65_536;
    const validSpan = (value) => value === "" ||
        (/^[0-9]+$/.test(value) && Number(value) >= 1 && Number(value) <= maxSpan);
    span.field.inputMode = "numeric";
    span.field.maxLength = String(maxSpan).length;
    const pad = option("Pad with NOPs");
    const address = document.createElement("div");
    const comparison = document.createElement("pre");
    comparison.className = "assembly-comparison";
    const error = document.createElement("div");
    error.setAttribute("role", "alert");
    bindDataOnlyPaste(span.field, error, { validate: (_pasted, value) => validSpan(value) });
    const apply = button("Apply", () => {
        apply.disabled = true;
        send("assembly_apply", { ticket: panel.ticket });
    });
    const panel = { ticket: null, candidate, span: span.field, address, comparison, error, apply };
    function invalidate() {
        panel.ticket = null;
        comparison.hidden = true;
        apply.disabled = true;
        error.hidden = true;
    }
    function preview() {
        invalidate();
        if (!validSpan(span.field.value)) {
            error.textContent = `Enter a whole number from 1 to ${maxSpan} or leave the span blank.`;
            error.hidden = false;
            return;
        }
        panel.ticket = ++assemblyTicket;
        send("assembly_review", {
            ticket: panel.ticket,
            input: source,
            candidate: Number(candidate.value),
            span: span.field.value === "" ? null : Number(span.field.value),
            pad: pad.field.checked,
        });
    }
    openPanel("Review instruction", [address, encoding, span.wrapper, pad.wrapper, comparison, error,
        button("Review", null, "submit"), apply, button("Edit instruction", () => {
            closePanel();
            assemblySource(source);
        }),
        button("Cancel", closePanel)]);
    assemblyPanel = panel;
    span.field.addEventListener("input", invalidate);
    for (const field of [candidate, span.field, pad.field]) field.addEventListener("change", preview);
    dialogForm.onsubmit = (event) => {
        event.preventDefault();
        preview();
    };
    preview();
}

function renderAssemblyReview(review) {
    if (!assemblyPanel || !review || assemblyPanel.ticket !== review.ticket) return;
    if (review.applied) {
        closePanelStack();
        return;
    }
    const { candidate, span, address, comparison, error, apply } = assemblyPanel;
    if (!candidate.length && review.candidates.length) {
        candidate.replaceChildren(...review.candidates.map((bytes, index) => new Option(bytes, index)));
        acceptInitializedDialogField(candidate);
    }
    span.placeholder = review.length ? `Current: ${review.length}` : "";
    address.textContent = review.address;
    comparison.textContent = review.comparison ?? "";
    comparison.hidden = !review.comparison;
    error.textContent = review.error ?? "";
    error.hidden = !review.error;
    apply.disabled = !review.comparison;
}

function closeAssemblyReview() {
    if (!assemblyPanel) return;
    assemblyPanel = null;
    send("assembly_cancel");
}

function appendNativeEncodings(select, query = "") {
    const groups = new Map();
    const term = query.trim().toLowerCase();
    for (const profile of encodingCatalog) {
        if (!profile.decode || ![profile.id, profile.name, profile.family, ...profile.aliases]
            .some((value) => value.toLowerCase().includes(term))) continue;
        let group = groups.get(profile.family);
        if (!group) {
            group = document.createElement("optgroup");
            group.label = profile.family;
            groups.set(profile.family, group);
            select.append(group);
        }
        group.append(new Option(`${profile.name}${profile.edit ? "" : " (view only)"}`, profile.id));
    }
}

function showTextOptions() {
    if (!frame || frame.mode !== "Text" || frame.editing || frame.searching) return;
    const encoding = document.createElement("select");
    for (const [value, label] of [
        ["auto", "Auto"], ["cp437", "CP437"], ["cp866", "CP866"],
        ["utf8", "UTF-8"], ["utf16-le", "UTF-16LE"], ["utf16-be", "UTF-16BE"],
    ]) encoding.append(new Option(label, value));
    appendNativeEncodings(encoding);
    encoding.value = frame.text.encoding;
    const query = document.createElement("input");
    query.type = "search";
    query.placeholder = "Name, alias, family or code page";
    query.setAttribute("aria-label", "Filter encodings");
    query.oninput = () => {
        const selected = encoding.value;
        encoding.replaceChildren();
        if (!query.value.trim()) encoding.append(new Option("Auto", "auto"), new Option("As Is / CP437", "cp437"));
        appendNativeEncodings(encoding, query.value);
        if ([...encoding.options].some((option) => option.value === selected)) encoding.value = selected;
    };
    const lineFeed = document.createElement("select");
    for (const [value, label] of [
        ["auto", "Auto"], ["cr-lf", "CR/LF"], ["cr", "CR"], ["lf", "LF"], ["null", "NULL"],
    ]) lineFeed.append(new Option(label, value));
    lineFeed.value = frame.text.line_feed;
    const encodingLabel = document.createElement("label");
    encodingLabel.append("Encoding", encoding);
    const lineFeedLabel = document.createElement("label");
    lineFeedLabel.append("Line feed", lineFeed);
    const wrap = option("Wrap long lines", frame.text.wrap);
    const tabs = option("Expand tabs", frame.text.tabs);
    const detected = document.createElement("div");
    detected.textContent = [
        `Resolved: ${frame.text.resolved_encoding}`,
        frame.text.detection_evidence,
    ].filter(Boolean).join(" · ");
    const report = document.createElement("div");
    report.setAttribute("role", "status");
    const detect = async (selection) => {
        const session = activeSession;
        const version = documentVersion;
        const requestedProfile = encoding.value;
        detectFile.disabled = detectSelection.disabled = true;
        report.textContent = "Detecting encoding…";
        const next = await send("text_detect", { selection });
        if (session !== activeSession || version !== documentVersion || !dialogForm.contains(report)) return;
        detectFile.disabled = false;
        detectSelection.disabled = !frame.block_marked;
        const result = next?.text_detection;
        if (!result) {
            report.textContent = next?.status || "No detection result";
            return;
        }
        if (result.generation !== frame.generation || result.profile !== frame.text.encoding
            || requestedProfile !== encoding.value
            || selection && (result.offset !== frame.block_offset || result.length !== frame.block_length)) {
            report.textContent = "";
            return;
        }
        const scope = result.selection ? "Selection" : "File";
        const extent = result.complete ? "complete" : "prefix";
        report.textContent = `${result.encoding ?? "No encoding proposed"} · ${result.evidence} · ${scope} 0x${result.offset} + 0x${result.length} · ${result.sampled_bytes} bytes sampled (${extent})`;
    };
    const detectFile = button("Detect file", () => detect(false));
    const detectSelection = button("Detect selection", () => detect(true));
    const apply = button("Apply", null, "submit");
    detectSelection.disabled = !frame.block_marked;
    openPanel("Text presentation", [query, encodingLabel, lineFeedLabel, wrap.wrapper, tabs.wrapper,
        detected, detectFile, detectSelection, report, apply, button("Esc", closePanel)]);
    const owner = dialogState;
    dialogForm.onsubmit = async (event) => {
        event.preventDefault();
        if (!encoding.value || apply.disabled) return;
        apply.disabled = true;
        const next = await send("text_options", {
            encoding: encoding.value,
            line_feed: lineFeed.value,
            wrap: wrap.field.checked,
            tabs: tabs.field.checked,
        });
        if (dialogState !== owner || popup.hidden) return;
        if (!next || next.request_failed) {
            apply.disabled = false;
            report.textContent = next?.status || "Text presentation could not be updated.";
            return;
        }
        closePanel();
    };
}

function toggleTextWrap() {
    if (!frame || frame.mode !== "Text" || frame.editing || frame.searching) return;
    send("text_options", {
        encoding: frame.text.encoding,
        line_feed: frame.text.line_feed,
        wrap: !frame.text.wrap,
        tabs: frame.text.tabs,
    });
}

function showCalculator() {
    if (!frame || frame.searching || frame.replaying || exporting) return;
    const expression = input("Expression", "");
    expression.field.maxLength = 512;
    const checked = option("Checked overflow");
    const result = document.createElement("pre");
    result.className = "calculator-result";
    const error = document.createElement("div");
    error.setAttribute("role", "alert");
    error.hidden = true;
    bindDataOnlyPaste(expression.field, error, { validate: isPrintableAscii });
    const evaluate = button("Evaluate", null, "submit");
    calculatorPanel = { ticket: 0, expression: expression.field, result, error, evaluate };
    openPanel("Calculator", [expression.wrapper, checked.wrapper, result, error, evaluate,
        button("Esc", closeCalculator)]);
    expression.field.select();
    dialogForm.onsubmit = (event) => {
        event.preventDefault();
        const ticket = ++calculatorTicket;
        calculatorPanel.ticket = ticket;
        calculatorPanel.submittedDraft = captureDialogDraft();
        evaluate.disabled = true;
        send("calculate", { ticket, input: expression.field.value, checked: checked.field.checked });
    };
}

function closeCalculator() {
    calculatorPanel = null;
    closePanel();
}

function closeChecksum() {
    checksumPanel = null;
    send("checksum_cancel");
    closePanel();
}

function showChecksum() {
    if (!frame || frame.searching || frame.replaying || exporting) return;
    const ticket = ++checksumTicket;
    const summary = document.createElement("p");
    summary.setAttribute("aria-live", "polite");
    summary.textContent = "Starting a bounded scan of the logical PE file…";
    const comparison = document.createElement("pre");
    comparison.className = "checksum-comparison";
    const warning = document.createElement("p");
    warning.setAttribute("role", "alert");
    warning.hidden = true;
    const coverage = document.createElement("p");
    const apply = button("Stage CheckSum", null, "submit");
    apply.disabled = true;
    checksumPanel = {
        ticket, summary, comparison, warning, coverage, apply,
        version: documentVersion, seen: false,
    };
    openPanel("PE CheckSum", [
        summary, comparison, coverage, warning, apply, button("Esc", closeChecksum),
    ]);
    dialogForm.onsubmit = (event) => {
        event.preventDefault();
        const panel = checksumPanel;
        if (!panel || panel.ticket !== ticket || panel.version !== documentVersion || apply.disabled) return;
        apply.disabled = true;
        send("checksum_apply", { ticket });
    };
    send("checksum_open", { ticket }).then((next) => {
        const panel = checksumPanel;
        if (!panel || panel.ticket !== ticket || !next?.request_failed) return;
        panel.summary.textContent = "PE CheckSum is unavailable for this document.";
        panel.warning.textContent = next.status;
        panel.warning.hidden = false;
    });
}

function renderChecksumReview(review) {
    const panel = checksumPanel;
    if (!panel) return;
    if (!review) {
        if (panel.seen) {
            checksumPanel = null;
            closePanel();
        }
        return;
    }
    if (review.ticket !== panel.ticket || panel.version !== documentVersion) return;
    panel.seen = true;
    if (review.applied) {
        checksumPanel = null;
        send("checksum_cancel");
        closePanel();
        return;
    }
    panel.warning.textContent = review.error ?? "";
    panel.warning.hidden = !review.error;
    panel.apply.disabled = true;
    if (review.state === "scanning") {
        panel.summary.textContent = "Calculating checksum of the logical PE file";
        panel.coverage.textContent = `Scanned ${review.scanned} / ${review.total} bytes · Esc cancels`;
        panel.comparison.textContent = "";
        return;
    }
    if (review.state === "error") {
        panel.summary.textContent = "PE CheckSum review failed.";
        panel.coverage.textContent = "Reopen the review after correcting the document or format.";
        return;
    }
    const unchanged = review.stored === review.proposed;
    panel.summary.textContent = `${review.format} · folded little-endian words plus file length`;
    panel.comparison.textContent = [
        `FO 0x${review.offset}  ${review.stored} -> ${review.proposed}`,
        `${review.stored_bytes} -> ${review.proposed_bytes}`,
    ].join("\n");
    panel.coverage.textContent = `Coverage: ${review.total} bytes; CheckSum treated as zero. `
        + "CheckSum is outside the Authenticode image hash.";
    if (review.has_certificate) {
        panel.warning.textContent = "Certificate present. Other edits may invalidate its signature.";
        panel.warning.hidden = false;
    }
    panel.apply.disabled = review.read_only || unchanged;
    if (review.read_only) panel.apply.textContent = "Read-only";
    else if (unchanged) panel.apply.textContent = "Already current";
    else panel.apply.textContent = "Stage CheckSum";
}

// HIEW 8.63 shows its alerts on opening a damaged file one at a time; the
// core decides which and in what order. Any key, or Close, closes one.
function renderOpenAlert(alert) {
    const panel = openAlertPanel;
    const shown = panel?.session === activeSession && dialogForm.contains(panel.message);
    if (!alert) {
        if (!panel) return;
        openAlertPanel = null;
        if (shown) closePanel();
        return;
    }
    if (shown) {
        if (panel.number === alert.number) return;
    } else {
        const progress = document.createElement("p");
        const message = document.createElement("pre");
        message.className = "context-help";
        message.setAttribute("role", "alert");
        progress.dataset.openAlertProgress = "";
        const close = button("Close", closeOpenAlert);
        openAlertPanel = { session: activeSession, progress, message, close };
        openPanel(sessionLabel(activeSession), [progress, message, close]);
    }
    const current = openAlertPanel;
    current.number = alert.number;
    current.progress.textContent = alert.progress ?? "";
    current.progress.hidden = !alert.progress;
    current.message.textContent = alert.message;
    current.message.dataset.openAlert = String(alert.number);
    current.close.focus({ preventScroll: true });
}

function closeOpenAlert() {
    const panel = openAlertPanel;
    if (!panel || panel.session !== activeSession) return;
    send("open_alert_close", { number: panel.number });
}

function closeStrings() {
    stringsPanel = null;
    send("strings_cancel");
    closePanel();
}

function showStringsGoto() {
    const panel = stringsPanel;
    if (!panel || panel.version !== documentVersion || frame?.strings?.state === "stale") return;
    const field = inputPanel("Strings Goto", "Offset", "",
        (input) => send("strings_goto", { ticket: panel.ticket, input }),
        { validatePaste: isPrintableAscii, normalizePaste: normalizeNumericPaste, maxLength: 32 });
    bindCalculatorResult(field, 16);
}

function showStrings(start = true, current = null) {
    if (!frame || frame.editing || frame.searching || frame.replaying || exporting) return;
    const ticket = current?.ticket ?? ++stringsTicket;
    const encoding = document.createElement("select");
    encoding.setAttribute("aria-label", "String encoding");
    for (const [value, label] of [
        ["ascii", "ASCII"], ["cp437", "CP437"], ["cp866", "CP866"],
        ["utf8", "UTF-8"], ["utf16le", "UTF-16LE"], ["utf16be", "UTF-16BE"],
    ]) encoding.append(new Option(label, value));
    for (const mask of ["A01", "A--", "-0-", "--1", "-01"]) {
        encoding.append(new Option(mask, mask));
    }
    appendNativeEncodings(encoding);
    const encodingLabel = document.createElement("label");
    encodingLabel.append("Encoding", encoding);
    const scope = document.createElement("select");
    scope.setAttribute("aria-label", "String collection scope");
    scope.append(new Option("File", "file"), new Option("Completed selection", "selection"),
        new Option("Selected image", "image"));
    const scopeLabel = document.createElement("label");
    scopeLabel.append("Scope", scope);
    const policy = document.createElement("select");
    policy.setAttribute("aria-label", "String character policy");
    policy.append(new Option("Printable", "printable"), new Option("Alphanumeric", "alphanumeric"));
    const policyLabel = document.createElement("label");
    policyLabel.append("Characters", policy);
    const minimum = input("Minimum characters", current?.minimum ?? "4");
    minimum.field.inputMode = "numeric";
    minimum.field.pattern = "[0-9]+";
    minimum.field.maxLength = 20;
    const filter = input("Filter (* and ?)", current?.filter ?? "");
    filter.field.maxLength = 128;
    const summary = document.createElement("p");
    summary.setAttribute("aria-live", "polite");
    const rows = document.createElement("select");
    rows.size = 12;
    rows.setAttribute("aria-label", "Collected strings");
    const note = document.createElement("p");
    note.setAttribute("role", "alert");
    note.hidden = true;
    bindDataOnlyPaste(minimum.field, note, { validate: (text) => /^[0-9]+$/.test(text) });
    bindDataOnlyPaste(filter.field, note, { byteLimit: filter.field.maxLength * 4 });
    const collect = button("Collect", null, "submit");
    const openBytes = button("Open byte span", null);
    const findReferences = button("Find references", null);
    const gotoAddress = button("F5 Goto", showStringsGoto);
    openBytes.disabled = true;
    findReferences.disabled = true;
    const previous = button("Previous page", () => send("strings_page", { ticket, backward: true }));
    const next = button("Next page", () => send("strings_page", { ticket, backward: false }));
    const navigate = async (references) => {
        const index = rows.selectedIndex;
        if (index < 0) return;
        openBytes.disabled = true;
        findReferences.disabled = true;
        const result = await send("strings_navigate", { ticket, index, references });
        if (result?.request_failed) {
            note.textContent = result.status;
            note.hidden = false;
            openBytes.disabled = false;
            findReferences.disabled = false;
        }
    };
    openBytes.addEventListener("click", () => navigate(false));
    findReferences.addEventListener("click", () => navigate(true));
    stringsPanel = {
        ticket, encoding, scope, policy, minimum: minimum.field, filter: filter.field,
        summary, rows, note, collect, openBytes, findReferences, gotoAddress, previous, next,
        version: documentVersion, seen: Boolean(current), page: null,
    };
    if (current) {
        const native = encodingCatalog.find((profile) => profile.name === current.encoding || profile.id === current.encoding);
        const exactValue = [...encoding.options].find((item) => item.value === current.encoding)?.value;
        encoding.value = native?.id ?? exactValue ?? current.encoding.toLowerCase().replaceAll("-", "");
        scope.value = current.scope.toLowerCase();
        policy.value = current.policy.toLowerCase();
    } else {
        const resolved = frame.text?.resolved_encoding;
        const legacy = resolved?.replaceAll("-", "");
        const usesMixed = frame.mode !== "Text" || (frame.text?.encoding === "auto" && legacy === "cp437");
        const inherited = [...encoding.options].find((item) => item.value === resolved || item.value === legacy)?.value;
        encoding.value = usesMixed ? "A01" : inherited ?? "A01";
        scope.value = frame.block_marked ? "selection" : "file";
    }
    openPanel("Strings", [encodingLabel, scopeLabel, policyLabel, minimum.wrapper, filter.wrapper,
        summary, rows, note, collect, openBytes, findReferences, gotoAddress, previous, next,
        button("Esc", closeStrings)]);
    dialogForm.onsubmit = async (event) => {
        event.preventDefault();
        const panel = stringsPanel;
        if (!panel || panel.version !== documentVersion || panel.collect.disabled) return;
        const parsedMinimum = Number(panel.minimum.value);
        if (!Number.isSafeInteger(parsedMinimum) || parsedMinimum < 4) {
            panel.note.textContent = "Minimum string length must be an integer of at least four.";
            panel.note.hidden = false;
            panel.minimum.focus();
            return;
        }
        panel.note.hidden = true;
        panel.collect.disabled = true;
        const submittedDraft = captureDialogDraft();
        const result = await send("strings_open", {
            ticket, encoding: panel.encoding.value, minimum: parsedMinimum,
            scope: panel.scope.value, policy: panel.policy.value, filter: panel.filter.value,
        });
        if (result?.request_failed) {
            panel.collect.disabled = false;
            panel.note.textContent = result.status;
            panel.note.hidden = false;
        } else if (result) acceptDialogDraft(submittedDraft);
    };
    if (start) dialogForm.requestSubmit();
}

function renderStrings(data) {
    if (!data) {
        if (stringsPanel?.seen) {
            stringsPanel = null;
            panelStack.length = 0;
            closePanel();
        }
        return;
    }
    if (!stringsPanel) showStrings(false, data);
    const panel = stringsPanel;
    if (!panel || panel.ticket !== data.ticket || panel.version !== documentVersion) return;
    panel.seen = true;
    panel.collect.disabled = false;
    panel.note.textContent = data.error ?? "";
    panel.note.hidden = !data.error;
    const state = {
        scanning: data.index_status ?? `Scanning ${data.scanned} bytes of range length 0x${data.range_length}`,
        more: "Page cap reached; Next page continues the bounded scan",
        complete: data.rows.length ? "Collection complete" : "No matching strings",
        stale: "Collection is stale",
    }[data.state];
    panel.summary.textContent = `${data.encoding} · ${data.scope} ${data.range_start}+${data.range_length}`
        + ` · ${data.policy} · minimum ${data.minimum} · page ${data.page || "—"} · ${state}`;
    const selected = panel.page === data.page ? panel.rows.selectedIndex : data.selected;
    panel.page = data.page;
    panel.rows.replaceChildren(...data.rows.map((row) =>
        new Option(`${row.offset}+${row.length}  ${row.characters}c  ${row.encoding}  ${row.preview}`, row.index)));
    if (data.rows.length) panel.rows.selectedIndex = Math.max(0, Math.min(selected, data.rows.length - 1));
    panel.openBytes.disabled = !data.rows.length || data.state === "stale";
    panel.findReferences.disabled = !data.rows.length || data.state === "stale";
    panel.gotoAddress.disabled = data.state === "stale";
    panel.previous.disabled = !data.has_previous;
    panel.next.disabled = !data.has_next;
}

function renderCalculator(calculator) {
    const panel = calculatorPanel;
    if (!panel || !calculator || calculator.ticket !== panel.ticket) return;
    const title = calculator.checked ? "Calculator [checked i64]" : "Calculator";
    if (dialogForm.contains(panel.expression)) {
        setDialogTitle(title);
    } else {
        const owner = panelStack.find((entry) => entry.controls.some((control) =>
            control.contains?.(panel.expression)));
        if (owner) owner.title = title;
    }
    panel.evaluate.disabled = false;
    panel.result.textContent = calculator.value ?? "";
    panel.error.textContent = calculator.error ?? "";
    panel.error.hidden = !calculator.error;
    if (!calculator.error) acceptDialogDraft(panel.submittedDraft);
    if (calculator.error_column) {
        const column = Math.max(0, calculator.error_column - 1);
        panel.expression.setSelectionRange(column, column);
        panel.expression.focus();
    }
}

function hideAnalysis() {
    analysisPanel = null;
    resourceStringsPanel = null;
    closePanel();
}

function closeAnalysis() {
    send("inspect", { visible: false });
    hideAnalysis();
}

function closeResourceStrings() {
    resourceStringsPanel = null;
    send("inspect_resources", { visible: false });
    closePanel();
}

function showResourceStrings(request = true) {
    const owner = analysisPanel;
    const data = owner?.data?.resource_strings;
    if (!owner || !data || !data.total) return;
    if (request) {
        owner.resources.disabled = true;
        // The inspection frame already carries the bounded resource page. Open it
        // synchronously so a delayed worker acknowledgement cannot make the button
        // appear unresponsive on a busy browser or CI runner.
        showResourceStrings(false);
        send("inspect_resources", { visible: true }).then((next) => {
            if (next && !next.request_failed) return;
            if (resourceStringsPanel) {
                resourceStringsPanel = null;
                closePanel();
            }
            if (analysisPanel !== owner) return;
            owner.resources.disabled = false;
            if (next?.request_failed) {
                owner.problem.textContent = next.status;
                owner.problem.hidden = false;
            }
        });
        return;
    }
    const rows = document.createElement("select");
    rows.size = 12;
    rows.setAttribute("aria-label", "PE resource strings");
    let panel;
    const detail = document.createElement("pre");
    detail.setAttribute("aria-live", "polite");
    const page = document.createElement("span");
    page.dataset.dialogActions = "";
    const note = document.createElement("p");
    note.setAttribute("role", "alert");
    note.hidden = true;
    const previous = button("Previous page", () => {
        send("inspect_resources", { visible: true, page: Math.max(0, panel.data.page - 1) });
    });
    const next = button("Next page", () => {
        send("inspect_resources", { visible: true, page: panel.data.page + 1 });
    });
    const record = button("Open length-word record", null);
    const value = button("Open UTF-16 value", null);
    const selected = () => panel?.data?.rows[rows.selectedIndex];
    const update = () => {
        const row = selected();
        detail.textContent = row ? [
            `ID ${row.id} · language #${row.language} · ${row.status}`,
            `Record ${row.record_offset}+${row.record_length}`,
            row.target_offset ? `Value ${row.target_offset}+${row.target_length}` : "Empty or invalid slot: no value target",
            row.value || "<empty>",
        ].join("\n") : "";
        record.disabled = !row;
        value.disabled = !row?.target_offset;
        note.hidden = true;
    };
    rows.addEventListener("change", () => {
        const row = selected();
        if (row && activeSession) {
            activeSession.resourceStringSelection = {
                generation: panel.generation,
                page: panel.data.page,
                index: row.index,
            };
        }
        update();
    });
    const navigate = async (target) => {
        const row = selected();
        if (!row) return;
        record.disabled = true;
        value.disabled = true;
        const result = await send("inspect_navigate", {
            index: row.index, target, token: owner.data.token, resource: true,
        });
        if (result?.request_failed) {
            note.textContent = result.status;
            note.hidden = false;
            update();
        } else {
            panelStack.length = 0;
            hideAnalysis();
        }
    };
    record.addEventListener("click", () => navigate(false));
    value.addEventListener("click", () => navigate(true));
    panel = {
        rows, detail, page, note, previous, next, record, value, data,
        generation: owner.data.generation,
    };
    resourceStringsPanel = panel;
    openPanel("PE resource strings", [rows, detail, page, note, previous, next, record, value,
        button("Esc", closeResourceStrings)]);
    renderResourceStrings(data);
}

function renderResourceStrings(data) {
    const panel = resourceStringsPanel;
    if (!panel || !data) return;
    const current = panel.data?.page === data.page
        ? panel.data.rows[panel.rows.selectedIndex]?.index
        : undefined;
    const remembered = activeSession?.resourceStringSelection;
    const selected = current ?? (remembered?.generation === panel.generation
        && remembered.page === data.page ? remembered.index : undefined);
    panel.data = data;
    panel.rows.replaceChildren(...data.rows.map((row) =>
        new Option(`${String(row.id).padStart(5)}  ${row.language.toString(16).toUpperCase().padStart(4, "0")}  ${row.value || "<empty>"}`, row.index)));
    if (data.rows.length) {
        const selectedIndex = data.rows.findIndex((row) => row.index === selected);
        panel.rows.selectedIndex = selectedIndex < 0 ? 0 : selectedIndex;
    }
    panel.page.textContent = data.pages
        ? `Page ${data.page + 1} of ${data.pages} · ${data.total} slots`
        : "No PE resource strings";
    panel.previous.disabled = data.page === 0;
    panel.next.disabled = data.page + 1 >= data.pages;
    panel.rows.dispatchEvent(new Event("change"));
}

function closeLogical() {
    logicalPanel = null;
    send("logical_cancel");
    closePanel();
}

function cancelLogical() {
    worker.postMessage({ kind: "cancel" });
    logicalPanel = null;
    closePanel();
}

function showLogical(role = "default", request = true, owner = analysisPanel) {
    const record = owner?.data?.records[owner.records.selectedIndex];
    if (!owner || (request && !record)) return;
    const summary = document.createElement("div");
    summary.className = "analysis-summary";
    const progress = document.createElement("div");
    progress.setAttribute("aria-live", "polite");
    const rows = document.createElement("pre");
    rows.className = "logical-rows";
    rows.tabIndex = 0;
    rows.setAttribute("aria-label", "Read-only logical bytes");
    const error = document.createElement("div");
    error.setAttribute("role", "alert");
    const page = document.createElement("span");
    page.dataset.dialogActions = "";
    const previous = button("Previous page", () => {
        const data = logicalPanel?.data;
        if (data) send("logical_page", { ticket: data.ticket, page: Math.max(0, data.page - 1) });
    });
    const next = button("Next page", () => {
        const data = logicalPanel?.data;
        if (data) send("logical_page", { ticket: data.ticket, page: data.page + 1 });
    });
    const parts = document.createElement("select");
    parts.setAttribute("aria-label", "Logical range provenance");
    parts.dataset.dialogImmediate = "";
    const sectionRecord = button("Open section or segment record", null);
    const compressionRecord = button("Open compression or page record", null);
    const payload = button("Open stored payload", null);
    const partRecord = button("Open selected provenance record", null);
    const partRaw = button("Open selected stored bytes", null);
    const navigate = async (target) => {
        const data = logicalPanel?.data;
        if (!data) return;
        const result = await send("logical_navigate", {
            ticket: data.ticket,
            target,
            part: parts.selectedIndex >= 0 ? Number(parts.value) : null,
        });
        if (result?.request_failed) {
            error.textContent = result.status;
            error.hidden = false;
        } else {
            panelStack.length = 0;
            logicalPanel = null;
            hideAnalysis();
        }
    };
    sectionRecord.addEventListener("click", () => navigate("section-record"));
    compressionRecord.addEventListener("click", () => navigate("compression-record"));
    payload.addEventListener("click", () => navigate("payload"));
    partRecord.addEventListener("click", () => navigate("part-record"));
    partRaw.addEventListener("click", () => navigate("part-raw"));
    parts.addEventListener("change", () => {
        const selected = logicalPanel?.data?.parts.find((part) => part.index === Number(parts.value));
        partRecord.disabled = !selected;
        partRaw.disabled = !selected?.raw;
    });
    logicalPanel = {
        summary, progress, rows, error, page, previous, next, parts,
        sectionRecord, compressionRecord, payload, partRecord, partRaw, data: null,
    };
    openPanel("Read-only logical view", [summary, progress, rows, error,
        previous, page, next, parts,
        sectionRecord, compressionRecord, payload, partRecord, partRaw,
        button("Esc", closeLogical)]);
    rows.focus({ preventScroll: true });
    if (request) {
        const ticket = ++logicalTicket;
        send("logical_open", {
            ticket, index: record.index, role, token: owner.data.token,
        });
    }
}

function renderLogical(data) {
    if (!data) return;
    if (!logicalPanel) showLogical(data.role, false);
    const panel = logicalPanel;
    if (!panel) return;
    panel.data = data;
    panel.summary.textContent = `${data.title} · record ${data.record} · ${data.role}`
        + `${data.logical_start ? ` · start ${data.logical_start}` : ""}`
        + `${data.length ? ` · ${data.length}h bytes` : ""}`;
    panel.progress.textContent = data.progress;
    panel.rows.textContent = data.rows.map((row) =>
        `${row.offset}  ${row.bytes.padEnd(47)}  ${row.text}`).join("\n");
    panel.error.textContent = data.error ?? "";
    panel.error.hidden = !data.error;
    panel.page.textContent = data.pages ? `Page ${data.page + 1} of ${data.pages}` : data.state;
    panel.previous.disabled = data.state !== "ready" || data.page === 0;
    panel.next.disabled = data.state !== "ready" || data.page + 1 >= data.pages;
    const selected = Number(panel.parts.value);
    panel.parts.replaceChildren(...data.parts.map((part) => new Option(
        `${part.logical_offset}+${part.length} · ${part.origin} · ${part.backing}`,
        part.index,
    )));
    if (data.parts.some((part) => part.index === selected)) panel.parts.value = String(selected);
    panel.parts.hidden = data.parts.length === 0;
    panel.sectionRecord.hidden = !data.section_record;
    panel.compressionRecord.hidden = !data.compression_record;
    panel.payload.hidden = !data.payload;
    panel.partRecord.hidden = data.parts.length === 0;
    panel.partRaw.hidden = data.parts.length === 0;
    panel.sectionRecord.disabled = !data.section_record;
    panel.compressionRecord.disabled = !data.compression_record;
    panel.payload.disabled = !data.payload;
    panel.parts.dispatchEvent(new Event("change"));
}

// Show the header of the file: the screens or the view of an extension that
// names its format, or the executable inspection. When the format view that
// the user named cannot open, the status says why and the inspection opens.
async function showHeader() {
    if (frame?.format_view && !operationBusy() && !frame.editing) {
        const next = await send("extension_format_view");
        if (next?.request_failed) showAnalysis();
        return;
    }
    const reader = frame?.extensions[frame.format_reader ?? -1];
    if (!reader || operationBusy() || frame.editing) showAnalysis();
    else runExtension(reader, frame.format_reader);
}

function showAnalysis(request = true) {
    if (!frame || frame.editing || frame.searching || frame.replaying || exporting) return;
    let panel;
    const summary = document.createElement("div");
    summary.className = "analysis-summary";
    summary.tabIndex = 0;
    summary.setAttribute("aria-label", "Executable inspection summary");
    const problem = document.createElement("div");
    problem.setAttribute("role", "alert");
    const fields = document.createElement("select");
    fields.size = 8;
    fields.setAttribute("aria-label", "Executable header fields");
    const records = document.createElement("select");
    records.size = 10;
    records.setAttribute("aria-label", "Executable records");
    const recordDetail = document.createElement("div");
    recordDetail.className = "analysis-record-detail";
    recordDetail.setAttribute("aria-live", "polite");
    const recordPage = document.createElement("span");
    recordPage.dataset.dialogActions = "";
    recordPage.setAttribute("aria-live", "polite");
    const previousRecords = button("Previous records", () => {
        const page = Math.max(0, (panel?.data?.record_page ?? 0) - 1);
        send("inspect", { visible: true, record_page: page });
    });
    const nextRecords = button("Next records", () => {
        const page = (panel?.data?.record_page ?? 0) + 1;
        send("inspect", { visible: true, record_page: page });
    });
    const slices = document.createElement("select");
    slices.setAttribute("aria-label", "Universal binary member");
    const profile = document.createElement("select");
    profile.setAttribute("aria-label", "Decode architecture");
    profile.dataset.dialogImmediate = "";
    for (const [value, label] of [
        ["", "Auto"], ["x86-16", "x86 16-bit"], ["x86-32", "x86 32-bit"],
        ["x86-64", "x86 64-bit"], ["arm", "ARM"], ["thumb", "Thumb"],
        ["aarch64", "AArch64"],
    ]) profile.append(new Option(label, value));
    const profileLabel = document.createElement("label");
    profileLabel.append("Profile", profile);
    const cpu = document.createElement("select");
    cpu.dataset.dialogImmediate = "";
    cpu.setAttribute("aria-label", "CPU profile");
    cpu.append(new Option("Backend default", ""));
    for (const [group, options] of [
        ["x86", [["intel-x87", "Intel x87 compatibility"], ["intel-90672", "Intel 90672"],
            ["amd-x87", "AMD x87 opcode map"], ["amd-800f12", "AMD 800F12"],
            ["x86-strict", "Strict reserved encodings"]]],
        ["ARM and Thumb", [["cortex-a9-r2p0", "Cortex-A9 r2p0"], ["cortex-a9-r3p0", "Cortex-A9 r3p0"]]],
        ["AArch64", [["cortex-a53-r0p4", "Cortex-A53 r0p4"], ["cortex-a710-r2p0", "Cortex-A710 r2p0"],
            ["cortex-a710-r2p1", "Cortex-A710 r2p1"]]],
    ]) {
        const optgroup = document.createElement("optgroup");
        optgroup.label = group;
        for (const [value, label] of options) optgroup.append(new Option(label, value));
        cpu.append(optgroup);
    }
    const cpuLabel = document.createElement("label");
    cpuLabel.append("CPU", cpu);
    const revision = document.createElement("select");
    revision.dataset.dialogImmediate = "";
    revision.append(new Option("Unrestricted ARM", ""));
    for (const version of ["4T", "5T", "5TE", "5TEJ", "6", "6K", "6T2", "7", "8"]) {
        revision.append(new Option(`ARMv${version}`, `armv${version.toLowerCase()}`));
    }
    const revisionLabel = document.createElement("label");
    revisionLabel.append("ARM revision", revision);
    const endian = document.createElement("select");
    endian.dataset.dialogImmediate = "";
    for (const [value, label] of [["", "Declared byte order"], ["little", "Little endian"], ["big", "Big endian"]]) {
        endian.append(new Option(label, value));
    }
    const endianLabel = document.createElement("label");
    endianLabel.append("Instruction order", endian);
    slices.dataset.dialogImmediate = "";
    const chooseFile = button("", () => {
        const needed = decoderFile(panel.data, profile.value);
        if (needed) showDecoderFile(profile.value, needed);
    });
    chooseFile.hidden = true;
    const goRecord = button("Go to record", async () => {
        if (records.selectedIndex >= 0) {
            const next = await send("inspect_navigate", {
                index: Number(records.value), target: false, token: panel.data.token,
            });
            if (next?.request_failed) problem.textContent = next.status;
            else hideAnalysis();
        }
    });
    const goTarget = button("Go to target", async () => {
        if (records.selectedIndex >= 0) {
            const next = await send("inspect_navigate", {
                index: Number(records.value), target: true, token: panel.data.token,
            });
            if (next?.request_failed) problem.textContent = next.status;
            else hideAnalysis();
        }
    });
    const logical = button("Open logical bytes", () => showLogical("default", true, panel));
    const logicalSource = button("Open logical source", () => showLogical("source", true, panel));
    const logicalTarget = button("Open logical destination", () => showLogical("target", true, panel));
    panel = {
        summary, problem, fields, records, recordDetail, recordPage, previousRecords, nextRecords,
        slices, profile, decoderFile: chooseFile, cpu, revision, endian, goRecord, goTarget,
        logical, logicalSource, logicalTarget,
    };
    analysisPanel = panel;
    profile.addEventListener("change", () => {
        // A decoder that needs a file asks for it once.
        const needed = decoderFile(panel.data, profile.value);
        if (needed && !needed.title) {
            showDecoderFile(profile.value, needed);
            profile.value = panel.data.profile_mode ?? "";
            return;
        }
        send("named", { id: "analysis.set-architecture", arguments: { mode: profile.value || null } });
        send("inspect", { visible: true });
    });
    cpu.addEventListener("change", () => {
        send("named", { id: "analysis.set-cpu-profile", arguments: { profile: cpu.value || null } });
        send("inspect", { visible: true });
    });
    revision.addEventListener("change", () => {
        send("named", { id: "analysis.set-arm-revision", arguments: { revision: revision.value || null } });
        send("inspect", { visible: true });
    });
    endian.addEventListener("change", () => {
        send("named", { id: "analysis.set-endian", arguments: { order: endian.value || null } });
        send("inspect", { visible: true });
    });
    slices.addEventListener("change", () => {
        send("named", { id: "analysis.select-slice", arguments: { index: Number(slices.value) } });
        send("inspect", { visible: true });
    });
    records.addEventListener("change", () => {
        const selected = panel?.data?.records[records.selectedIndex];
        if (selected && activeSession) {
            activeSession.analysisRecordSelection = {
                generation: panel.data.generation,
                page: panel.data.record_page,
                index: selected.index,
            };
        }
        recordDetail.textContent = selected
            ? `${selected.name} · ${selected.kind} · ${selected.status} · ${selected.detail}`
            : "";
        goRecord.disabled = !selected;
        goTarget.disabled = !selected?.target_offset;
        logical.disabled = !selected?.logical_default;
        logicalSource.disabled = !selected?.logical_source;
        logicalTarget.disabled = !selected?.logical_target;
    });
    const offsets = button("Offset table", () => {
        closeAnalysis();
        showOffsetTable();
    });
    const base = button("Display base", () => {
        closeAnalysis();
        showDisplayBase();
    });
    const fileOffsets = button(frame.file_offsets ? "Show mapped addresses" : "Show file offsets", async () => {
        const next = await send("named", { id: "view.toggle-file-offsets" });
        if (!next?.request_failed) closeAnalysis();
        else problem.textContent = next.status;
    });
    const checksum = button("PE CheckSum", () => {
        closeAnalysis();
        showChecksum();
    });
    const resources = button("PE resource strings", () => showResourceStrings());
    resources.disabled = true;
    openPanel("Executable inspection", [summary, problem, profileLabel, chooseFile, cpuLabel, revisionLabel, endianLabel,
        slices, fields, records, recordDetail,
        previousRecords, recordPage, nextRecords,
        goRecord, goTarget, logical, logicalSource, logicalTarget,
        offsets, base, fileOffsets, checksum, resources, button("Esc", closeAnalysis)]);
    summary.focus({ preventScroll: true });
    analysisPanel.checksum = checksum;
    analysisPanel.resources = resources;
    if (request) send("inspect", { visible: true });
}

function renderAnalysis(analysis) {
    // Both opening F8 and leaving a nested view can return an inspection
    // after Escape. Ignore it until the worker acknowledges the close.
    if (!analysis || activeSession.callbacks.has(activeSession.closeInspectionRequest)) return;
    if (!analysisPanel) showAnalysis(false);
    const panel = analysisPanel;
    if (!panel) return;
    const currentRecord = panel.data?.generation === analysis.generation
        && panel.data.record_page === analysis.record_page
        && panel.records.selectedIndex >= 0
        ? Number(panel.records.value)
        : undefined;
    const rememberedRecord = activeSession?.analysisRecordSelection;
    const selectedRecord = currentRecord ?? (rememberedRecord?.generation === analysis.generation
        && rememberedRecord.page === analysis.record_page ? rememberedRecord.index : undefined);
    panel.data = analysis;
    panel.summary.textContent = analysis.raw
        ? `Raw bytes · ${analysis.slice_length} bytes · ${analysis.profile || "profile not selected"}`
        : `${analysis.format} · ${analysis.machine} · ${analysis.bitness}-bit · ${analysis.endian} · ${analysis.profile}`
            + `${analysis.entry ? ` · entry ${analysis.entry}` : ""}`
            + `${analysis.entry_code ? ` · code entry ${analysis.entry_code}` : ""}`
            + (analysis.machine_decoder
                ? ` · decoder ${analysis.machine_decoder.filter(Boolean).join(", ")}` : "");
    panel.problem.textContent = analysis.problem ?? "";
    panel.problem.hidden = !analysis.problem;
    panel.fields.replaceChildren(...analysis.fields.map((field) =>
        new Option(`${field.offset}+${field.length}  ${field.name} = ${field.value}`)));
    panel.records.replaceChildren(...analysis.records.map((record) =>
        new Option(`${record.record_offset}+${record.record_length}  ${record.name} · ${record.kind} · ${record.status}`, record.index)));
    panel.records.value = String(analysis.records.some((record) => record.index === selectedRecord)
        ? selectedRecord : analysis.selected_record);
    panel.slices.replaceChildren(...analysis.slices.map((slice) =>
        new Option(`${slice.index}: ${slice.machine} ${slice.offset}+${slice.length}`, slice.index,
            false, slice.selected)));
    panel.slices.hidden = analysis.slices.length === 0;
    // The decoders of loaded extensions follow the built-in architectures
    // and leave the lists with their extension.
    const mode = analysis.profile_mode ?? "";
    const cpuProfile = analysis.cpu_profile ?? "";
    const modes = document.createElement("optgroup");
    const cpus = document.createElement("optgroup");
    for (const group of [modes, cpus]) {
        group.label = "Extensions";
        group.dataset.extensions = "";
    }
    for (const architecture of analysis.architectures ?? []) {
        const described = architecture.file?.title ? `: ${architecture.file.title}` : "";
        modes.append(new Option(`${architecture.title}${described} (${architecture.mode})`, architecture.mode));
        for (const [value, title] of architecture.profiles) {
            cpus.append(new Option(`${architecture.title}: ${title}`, value));
        }
    }
    if (mode && ![...panel.profile.options, ...modes.children].some((option) => option.value === mode)) {
        modes.append(new Option(`${mode} (not loaded)`, mode));
    }
    if (cpuProfile.includes(".") && ![...cpus.children].some((option) => option.value === cpuProfile)) {
        cpus.append(new Option(`${cpuProfile} (not loaded)`, cpuProfile));
    }
    for (const [select, group] of [[panel.profile, modes], [panel.cpu, cpus]]) {
        select.querySelector("optgroup[data-extensions]")?.remove();
        if (group.children.length) select.append(group);
    }
    panel.profile.value = mode;
    const needed = decoderFile(analysis, mode);
    panel.decoderFile.hidden = !needed;
    if (needed) panel.decoderFile.textContent = `${needed.label}...`;
    // A recording or the command palette can name any valid AMD signature
    // or Arm core revision.
    if (![...panel.cpu.options].some((option) => option.value === cpuProfile)) {
        const core = /^cortex-(a\d+)-(r\d+p\d+)$/.exec(cpuProfile);
        const label = core
            ? `Cortex-${core[1].toUpperCase()} ${core[2]}`
            : `AMD ${cpuProfile.slice(4).toUpperCase()}`;
        panel.cpu.append(new Option(label, cpuProfile));
    }
    panel.cpu.value = cpuProfile;
    panel.revision.value = analysis.arm_revision ?? "";
    panel.endian.value = analysis.instruction_order ?? "";
    panel.recordPage.textContent = analysis.record_pages
        ? `Page ${analysis.record_page + 1} of ${analysis.record_pages} · ${analysis.record_total} records`
        : "No records";
    panel.previousRecords.disabled = analysis.record_page === 0;
    panel.nextRecords.disabled = analysis.record_page + 1 >= analysis.record_pages;
    panel.records.dispatchEvent(new Event("change"));
    panel.checksum.disabled = !["PE32", "PE32+"].includes(analysis.format);
    panel.resources.disabled = !["PE32", "PE32+"].includes(analysis.format)
        || !analysis.resource_strings.total;
    if (analysis.resource_strings.visible) {
        if (!resourceStringsPanel) showResourceStrings(false);
        else renderResourceStrings(analysis.resource_strings);
    } else if (resourceStringsPanel) {
        resourceStringsPanel = null;
        closePanel();
    }
}

function closeOffsetTable() {
    offsetPanel = null;
    send("offset_table", { visible: false });
    closePanel();
}

function showOffsetTable() {
    if (!frame || frame.mode === "Text" || frame.editing || frame.searching || exporting) return;
    const source = document.createElement("div");
    const rows = document.createElement("pre");
    const width = document.createElement("select");
    width.dataset.dialogImmediate = "";
    for (const value of ["byte", "word", "dword", "qword"]) {
        width.append(new Option(value[0].toUpperCase() + value.slice(1), value));
    }
    const widthLabel = document.createElement("label");
    widthLabel.append("Width", width);
    const follow = (order, relative, decode = false) => async () => {
        const next = await send("offset_navigate", {
            width: width.value, order, relative, decode,
        });
        if (!next?.request_failed) closeOffsetTable();
        else status.textContent = next.status;
    };
    offsetPanel = { source, rows, width };
    openPanel("Offset table", [source, rows, widthLabel,
        button("Follow LE in Hex", follow("little", false)),
        button("Follow LE in Decode", follow("little", false, true)),
        button("Add LE displacement", follow("little", true)),
        button("Add BE displacement", follow("big", true)),
        button("Esc", closeOffsetTable)]);
    send("offset_table", { visible: true });
}

function showDisplayBase() {
    if (!frame || frame.mode === "Text" || frame.editing || frame.searching || exporting) return;
    const field = inputPanel("Display base", "Base or current=target", frame.display_base, (expression) =>
        send("named", { id: "view.set-display-base", arguments: { expression } }),
    { validatePaste: isPrintableAscii, normalizePaste: normalizeNumericPaste });
    bindCalculatorResult(field, 8);
}

async function showAnnotations(kind = "list") {
    if (!frame || frame.editing || operationBusy()) return;
    const session = activeSession;
    const version = documentVersion;
    const id = kind === "list" ? "annotations.open" : kind === "color" ? "annotations.open-color" : "annotations.open-text";
    const next = await send("named", { id, arguments: kind === "name" || kind === "comment" ? { kind } : {} });
    if (!next?.annotations || next.request_failed || session !== activeSession || version !== documentVersion || !popup.hidden) return;
    if (kind === "list") showAnnotationList(next.annotations);
    else showAnnotationEditor(kind);
}

function showAnnotationList(data) {
    const rows = document.createElement("select");
    rows.size = 9;
    rows.setAttribute("aria-label", "Annotations");
    const error = document.createElement("p");
    error.setAttribute("role", "alert");
    const snapshot = document.createElement("input");
    snapshot.type = "checkbox";
    snapshot.dataset.dialogImmediate = "";
    const snapshotLabel = document.createElement("label");
    snapshotLabel.append(snapshot, " Include view bookmarks in sidecar");
    const input = document.createElement("input");
    input.type = "file";
    input.accept = ".json,application/json";
    input.hidden = true;
    const owner = () => dialogForm.contains(rows);
    const selected = () => data.rows.find((row) => row.id === rows.value);
    const updateButtons = () => {
        const row = selected();
        follow.disabled = !row?.resolved;
        edit.disabled = !row || row.value.kind === "color";
        remove.disabled = retarget.disabled = !row;
    };
    const refresh = (next) => {
        if (!next?.annotations) return;
        const id = rows.value;
        data = next.annotations;
        snapshot.checked = data.bookmarks;
        const labels = { file: "FO", virtual: "VA", slice: "SL" };
        rows.replaceChildren(...data.rows.map((row) => new Option(
            labels[row.domain] + " " + row.address + " · " + row.value.kind + " · "
            + (row.owner ? "[" + row.owner + "] " : "") + annotationValueText(row.value)
            + (row.value.kind === "color" ? " · " + row.length + " bytes" : "")
            + (row.virtual_only ? " · Virtual only (no file offset)" : row.resolved ? "" : " · Unresolved"), row.id,
        )));
        const retained = data.rows.findIndex((row) => row.id === id);
        rows.selectedIndex = retained >= 0 ? retained : data.rows.length ? 0 : -1;
        updateButtons();
    };
    const applyRow = async (command) => {
        const row = selected();
        if (!row) return;
        const next = await send("named", { id: command, arguments: { id: row.id } });
        if (!owner() || !next) return;
        error.textContent = next.request_failed ? next.status : "";
        if (!next.request_failed && command === "annotations.goto") closePanel();
        else refresh(next);
    };
    const follow = button("Go to", () => applyRow("annotations.goto"));
    const edit = button("Edit text", () => {
        const row = selected();
        if (row && row.value.kind !== "color") showAnnotationEditor(row.value.kind, row, refresh);
    });
    const remove = button("Delete", () => applyRow("annotations.remove"));
    const retarget = button("Reattach", () => applyRow("annotations.retarget"));
    rows.addEventListener("change", updateButtons);
    rows.addEventListener("dblclick", () => follow.click());
    rows.addEventListener("keydown", (event) => {
        if (event.key === "Enter" && !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey) {
            event.preventDefault();
            follow.click();
        }
    });
    snapshot.addEventListener("change", async () => {
        const next = await send("annotation_bookmarks", { enabled: snapshot.checked });
        if (owner() && next) refresh(next);
    });
    input.addEventListener("change", () => {
        const file = input.files[0];
        if (owner() && file) startAnnotationTransfer(file);
    });
    refresh({ annotations: data });
    openPanel("Names and annotations", [rows, snapshotLabel, input, error, follow, edit, retarget, remove,
        button("Add name", () => showAnnotationEditor("name", null, refresh)),
        button("Add comment", () => showAnnotationEditor("comment", null, refresh)),
        button("Mark color", () => showAnnotationEditor("color", null, refresh)),
        button("Import and replace", () => input.click()),
        button("Export sidecar", () => startAnnotationTransfer()),
        button("Close", closePanel)]);
    rows.focus();
}

function annotationValueText(value) {
    return value.kind === "color" && typeof value.value === "number"
        ? "color " + value.value.toString(16).toUpperCase().padStart(2, "0")
        : value.value;
}

function showAnnotationEditor(kind, row, refresh = () => {}) {
    const color = kind === "color";
    const field = document.createElement(color ? "select" : "input");
    field.setAttribute("aria-label", color ? "Color" : kind === "name" ? "Name" : "Comment");
    if (color) {
        // Any console attribute, as HIEW's Alt+M palette offers; one of these
        // needs sidecar version 4.
        const attributes = document.createElement("optgroup");
        attributes.label = "Console attribute";
        attributes.replaceChildren(...Array.from({ length: 256 }, (_, value) => {
            const hex = value.toString(16).toUpperCase().padStart(2, "0");
            return new Option(hex, hex);
        }));
        field.replaceChildren(...["Yellow", "Cyan", "Green", "Magenta"].map((name) => new Option(name, name.toLowerCase())),
            attributes);
    } else {
        field.type = "text";
        field.maxLength = 160;
        field.value = row?.value.value ?? "";
    }
    const domain = document.createElement("select");
    domain.setAttribute("aria-label", "Address domain");
    domain.replaceChildren(new Option("File offset", "file"), new Option("Virtual address", "virtual"),
        new Option("Slice offset", "slice"));
    domain.value = row?.domain ?? "file";
    domain.disabled = Boolean(row);
    const note = document.createElement("p");
    note.setAttribute("role", "alert");
    if (!color) bindDataOnlyPaste(field, note);
    const save = button("Apply", null, "submit");
    openPanel(color ? "Mark color" : kind === "name" ? "Name" : "Comment",
        [field, ...(!color && !row ? [domain] : []), note, save, button("Cancel", closePanel)]);
    dialogForm.onsubmit = async (event) => {
        event.preventDefault();
        if (save.disabled) return;
        save.disabled = true;
        const next = await send("named", color
            ? { id: "annotations.set-color", arguments: { color: field.value } }
            : { id: "annotations.set-text", arguments: { kind, domain: domain.value, text: field.value, id: row?.id ?? null } });
        if (!dialogForm.contains(save)) return;
        save.disabled = false;
        if (!next || next.request_failed) {
            note.textContent = next?.status ?? "The annotation request was interrupted.";
            note.hidden = false;
            field.focus();
            return;
        }
        closePanel();
        refresh(next);
    };
    field.focus();
}

function startAnnotationTransfer(file) {
    if (!activeSession || frame?.editing || operationBusy()) return;
    closePanelStack();
    invalidateDownload(false);
    exporting = activeSession.exporting = true;
    exportCanceled = activeSession.exportCanceled = false;
    status.textContent = "Verifying annotation source · Esc cancels";
    updateKeys();
    worker.postMessage({ kind: "annotations_transfer", file });
}

function cryptKind(id) {
    return id === "crypt.block" ? "block" : id === "crypt.settings" ? "settings" : "value";
}

async function showCrypt(kind) {
    if (!frame || operationBusy()) return;
    const session = activeSession;
    const version = documentVersion;
    const ticket = ++cryptTicket;
    const next = await send("crypt_open", { ticket, kind, draft: cryptDraft });
    if (session !== activeSession || version !== documentVersion || !popup.hidden || next?.crypt?.ticket !== ticket) return;

    const source = document.createElement("textarea");
    source.maxLength = 16 * 1024;
    source.rows = 7;
    source.wrap = "off";
    source.spellcheck = false;
    const listing = document.createElement("div");
    listing.className = "crypt-listing";
    const gutter = document.createElement("span");
    gutter.className = "crypt-gutter";
    gutter.setAttribute("aria-hidden", "true");
    const numbers = document.createElement("span");
    gutter.append(numbers);
    const syncGutter = () => { numbers.style.transform = "translateY(" + -source.scrollTop + "px)"; };
    source.addEventListener("scroll", syncGutter);
    const registers = document.createElement("div");
    registers.className = "crypt-registers";
    registers.setAttribute("role", "group");
    registers.setAttribute("aria-label", "Crypt registers");
    const position = document.createElement("span");
    position.className = "crypt-position";
    position.setAttribute("role", "status");
    const sourceLabel = document.createElement("label");
    sourceLabel.className = "crypt-source";
    const caption = document.createElement("span");
    caption.textContent = "Program";
    sourceLabel.append(caption, gutter, source);
    listing.append(sourceLabel, registers);
    const width = document.createElement("select");
    const widthLabel = document.createElement("label");
    widthLabel.append("Value width", width);
    width.replaceChildren(...[[1, "Byte"], [2, "Word"], [4, "Dword"], [8, "Qword"]]
        .map(([bytes, name]) => new Option(name, bytes)));
    const direction = document.createElement("select");
    const directionLabel = document.createElement("label");
    directionLabel.append("Direction", direction);
    direction.replaceChildren(new Option("Forward", "forward"), new Option("Backward", "backward"));
    const offset = input("File offset", next.crypt.offset ?? "");
    const length = input("Byte length", next.crypt.length ?? "");
    offset.field.maxLength = length.field.maxLength = 24;
    const preview = document.createElement("pre");
    preview.setAttribute("aria-label", "Crypt preview bytes");
    const note = document.createElement("p");
    note.setAttribute("role", "status");
    const error = document.createElement("p");
    error.setAttribute("role", "alert");
    const showError = (message) => {
        error.textContent = message;
        error.hidden = !message;
    };
    showError("");
    bindDataOnlyPaste(source, error, { multiline: true });
    bindDataOnlyPaste(offset.field, error, { validate: isPrintableAscii });
    bindDataOnlyPaste(length.field, error, { validate: isPrintableAscii });
    const file = document.createElement("input");
    file.type = "file";
    file.accept = ".cry,text/plain";
    file.hidden = true;
    const link = document.createElement("a");
    link.hidden = true;
    const draft = () => ({ source: source.value, width: Number(width.value), backward: direction.value === "backward" });
    const panel = { ticket, session, kind, source, width, direction, offset, length, preview, note, showError, link, draft };
    cryptPanel = panel;

    const sendDraft = async (action, extra = {}) => {
        if (cryptPanel !== panel) return;
        showError("");
        const settings = draft();
        const result = await send(action, { ticket, draft: settings, ...extra });
        if (cryptPanel !== panel || !result) return;
        if (result.request_failed) {
            showError(result.status);
        } else {
            cryptDraft = settings;
            if (action === "crypt_save_settings") closePanel();
        }
    };
    const run = button(kind === "settings" ? "Save settings" : "Preview", null, "submit");
    const apply = button("Apply", async () => {
        const result = await send("crypt_apply", { ticket });
        if (cryptPanel !== panel || !result) return;
        if (result.request_failed) showError(result.status);
        else closePanel();
    });
    const cancel = button("Cancel", () => {
        if (frame?.crypt?.state === "scanning") cancelOperation();
        else if (frame?.crypt?.state === "ready") send("crypt_cancel");
        else closePanel();
    });
    const clear = button("Clear program", () => send("crypt_clear", { ticket, program: true }));
    const reset = button("Clear registers", () => send("crypt_clear", { ticket, program: false }));
    const control = async (command) => {
        if (cryptPanel !== panel || panel.state !== "draft" || session !== activeSession) return;
        cancelAnimationFrame(panel.inspect);
        const text = source.value;
        if (command !== "inspect") showError("");
        const result = await send("crypt_control", { ticket, command, source: text });
        if (cryptPanel !== panel || text !== source.value || !result) return;
        if (result.request_failed) showError(result.status);
        else if (command !== "inspect") {
            const line = result.crypt.trace.arrow;
            const height = parseFloat(getComputedStyle(source).lineHeight);
            if (line * height < source.scrollTop || (line + 1) * height > source.scrollTop + source.clientHeight - 10) {
                source.scrollTop = Math.max(0, line * height - source.clientHeight / 2);
            }
        }
    };
    source.addEventListener("input", () => {
        cancelAnimationFrame(panel.inspect);
        panel.inspect = requestAnimationFrame(() => control("inspect"));
    });
    const previous = button("−", () => control("previous"));
    previous.setAttribute("aria-label", "Previous start instruction");
    const nextStart = button("+", () => control("next"));
    nextStart.setAttribute("aria-label", "Next start instruction");
    const trace = button("F11 Trace", () => control("trace"));
    trace.setAttribute("aria-keyshortcuts", "F11");
    const stepping = document.createElement("div");
    stepping.className = "crypt-stepping";
    stepping.append(position, previous, nextStart, trace);
    const load = button("Load program", () => file.click());
    const store = button("Prepare program download", () => sendDraft("crypt_store"));
    const exportPreview = button("Prepare preview download", () => worker.postMessage({ kind: "crypt_preview", ticket }));
    const draftControls = [listing, sourceLabel, stepping, widthLabel, directionLabel, run, clear, reset, load, store];
    if (kind !== "settings") draftControls.push(offset.wrapper, length.wrapper);
    Object.assign(panel, { apply, cancel, run, clear, reset, load, store, exportPreview, draftControls,
        previous, nextStart, trace, position, numbers, syncGutter, registers });
    width.addEventListener("change", () => {
        if (kind === "value" && length.field.dataset.edited !== "true") {
            length.field.value = width.value;
            acceptInitializedDialogField(length.field);
        }
    });
    length.field.addEventListener("input", () => { length.field.dataset.edited = "true"; });
    file.addEventListener("change", async () => {
        const selected = file.files[0];
        file.value = "";
        if (!selected || cryptPanel !== panel) return;
        if (selected.size > 16 * 1024) {
            showError("Choose a Crypt program of at most 16 KiB.");
            return;
        }
        try {
            const input = new TextDecoder("utf-8", { fatal: true }).decode(await selected.arrayBuffer());
            if (cryptPanel !== panel) return;
            showError("");
            const result = await send("crypt_load", { ticket, input });
            if (cryptPanel === panel && result?.request_failed) showError(result.status);
        } catch {
            if (cryptPanel === panel) showError("Could not read the Crypt program as UTF-8.");
        }
    });
    openPanel(next.crypt.title, [listing, stepping, widthLabel, directionLabel,
        ...kind === "settings" ? [] : [offset.wrapper, length.wrapper],
        preview, note, error, file, link, run, apply, exportPreview, load, store, clear, reset, cancel]);
    dialogForm.onsubmit = (event) => {
        event.preventDefault();
        if (run.hidden || cryptPanel !== panel) return;
        if (kind === "settings") sendDraft("crypt_save_settings");
        else sendDraft("crypt_run", { offset: offset.field.value, length: length.field.value });
    };
    const initial = frame.crypt?.ticket === ticket ? frame.crypt : next.crypt;
    renderCrypt(initial.changed_draft ? initial : { ...initial, changed_draft: next.crypt.changed_draft });
    if (next.request_failed) showError(next.status);
    if (initial.state === "draft") source.focus();
    updateKeys(false);
}

function offerCryptDownload(blob, name) {
    if (!cryptPanel) return;
    if (cryptPanel.url) URL.revokeObjectURL(cryptPanel.url);
    const url = URL.createObjectURL(blob);
    cryptPanel.url = url;
    cryptPanel.link.href = url;
    cryptPanel.link.download = name;
    cryptPanel.link.textContent = "Download " + name;
    cryptPanel.link.hidden = false;
}

function renderCrypt(data) {
    const panel = cryptPanel;
    if (!panel || data?.ticket !== panel.ticket) return;
    if (data.changed_draft) {
        const { source, width, backward } = data.changed_draft;
        panel.source.value = source;
        panel.width.value = width;
        panel.direction.value = backward ? "backward" : "forward";
        if (panel.kind === "value" && panel.length.field.dataset.edited !== "true") {
            panel.length.field.value = width;
            acceptInitializedDialogField(panel.length.field);
        }
        for (const field of [panel.source, panel.width, panel.direction]) acceptInitializedDialogField(field);
        cryptDraft = data.changed_draft;
    }
    if (data.program_file) {
        offerCryptDownload(new Blob([data.program_file], { type: "text/plain;charset=utf-8" }), "hiewbie.cry");
    }
    const drafting = data.state === "draft";
    const ready = data.state === "ready";
    for (const control of panel.draftControls) control.hidden = !drafting;
    if (data.trace) {
        const { lines, arrow, registers } = data.trace;
        const rows = [];
        for (const [index, line] of lines.entries()) {
            rows[line] = String(index + 1).padStart(3) + (line === arrow ? "→" : " ");
        }
        if (lines.length && !rows[arrow]) rows[arrow] = "   →";
        panel.numbers.textContent = rows.join("\n");
        panel.syncGutter();
        const start = lines.indexOf(arrow);
        panel.position.textContent = !lines.length ? "No instructions"
            : start < 0 ? "Past the last instruction" : "Start " + (start + 1) + " of " + lines.length;
        panel.trace.disabled = panel.previous.disabled = panel.nextStart.disabled = !lines.length;
        panel.registers.replaceChildren(...registers.map((text) => {
            const entry = document.createElement("span");
            entry.textContent = text;
            return entry;
        }));
    }
    panel.preview.hidden = panel.apply.hidden = panel.exportPreview.hidden = !ready;
    panel.apply.disabled = data.read_only;
    panel.preview.textContent = data.output_preview + (data.input_bytes > 24 ? " …" : "");
    panel.note.textContent = ready ? data.input_bytes + " output bytes" + (data.read_only ? " · Read-only" : "")
        : drafting ? "" : "Processed " + data.processed + " / " + data.input_bytes + " bytes";
    if (panel.state === "scanning" && drafting) {
        panel.showError(frame.status === "Crypt preview canceled" ? "" : frame.status);
        if (dialogForm.contains(panel.source)) panel.source.focus();
    }
    if (!drafting && panel.state !== data.state && dialogForm.contains(panel.source)) {
        const focus = ready && !data.read_only ? panel.apply : panel.cancel;
        focus.focus();
    }
    panel.state = data.state;
}

function showBookmarks() {
    if (!frame || frame.searching || frame.replaying || exporting) return;
    const slots = document.createElement("select");
    slots.size = 8;
    slots.setAttribute("aria-label", "Bookmarks in the current view");
    slots.replaceChildren(...frame.bookmarks.map((mark, index) =>
        new Option(`${index + 1} ${mark === "*" ? "current" : mark === "+" ? "stored" : "empty"}`, index + 1,
            false, mark === "*")));
    const select = async () => {
        const next = await send("bookmark", { operation: "select", slot: Number(slots.value) });
        if (!next?.request_failed) closePanel();
    };
    const store = async () => {
        const stored = await send("bookmark", { operation: "store" });
        if (!stored?.request_failed) closePanel();
    };
    openPanel("Bookmarks", [slots, button("Go", select), button("Store in next slot", store),
        button("Delete selected", async () => {
            const next = await send("bookmark", { operation: "delete", slot: Number(slots.value) });
            if (next && !next.request_failed) closePanel();
        }), button("Clear all views", async () => {
            await send("bookmark", { operation: "clear" });
            closePanel();
        }), button("Esc", closePanel)]);
}

function renderOffsetTable(table) {
    if (!offsetPanel || !table) return;
    offsetPanel.source.textContent = `Source ${table.source}`;
    offsetPanel.rows.textContent = ["Width   Little endian     Big endian", ...table.rows.map((row) =>
        `${row.width.padEnd(7)} ${String(row.little ?? "—").padEnd(17)} ${row.big ?? "—"}`)].join("\n");
}

function showExtensions() {
    if (!frame || frame.editing || frame.searching || exporting) return;
    const load = document.createElement("input");
    load.type = "file";
    load.accept = ".hxe";
    load.hidden = true;
    load.addEventListener("change", () => {
        const [file] = load.files;
        if (!file) return;
        closePanel();
        if (!file.name.toLowerCase().endsWith(".hxe")) {
            status.textContent = "Choose one extension file (.hxe).";
            return;
        }
        // The current worker owns the read, validation and registration. The
        // file's MIME type does not determine whether its bytes are an HXE.
        worker.postMessage({ kind: "extension_load", file });
    });
    const hemLoad = document.createElement("input");
    hemLoad.type = "file";
    hemLoad.accept = ".hem";
    hemLoad.hidden = true;
    hemLoad.addEventListener("change", () => {
        if (hemLoad.disabled) return;
        const [file] = hemLoad.files;
        if (!file) return;
        closePanel();
        if (!file.name.toLowerCase().endsWith(".hem")) {
            status.textContent = "Choose one original HEM module (.hem).";
            return;
        }
        worker.postMessage({ kind: "hem_load", file });
    });
    const blockNeeded = frame.extensions.some((entry) => entry.block);
    const note = document.createElement("div");
    const hemNote = frame.block_marked || !blockNeeded
        ? "Original HEM runs in an isolated portable x86 worker."
        : "Press * at both ends of a block. Original HEM uses an isolated portable x86 worker.";
    const entries = frame.extensions.flatMap((extension, index) => {
        const entry = button(extension.name, () => {
            if (extension.arguments.length) {
                showExtensionArguments(extension, index);
                return;
            }
            closePanel();
            runExtension(extension, index);
        });
        entry.title = extension.description;
        entry.dataset.dialogContent = "";
        entry.dataset.extension = index;
        entry.disabled = extension.block && (!frame.block_marked || frame.mode === "Text");
        if (extension.follows != null) {
            const follow = button(extension.follows
                ? `Stop following with ${extension.name}` : `Follow with ${extension.name}`, () => {
                closePanel();
                send("extension_follow", { index });
            });
            follow.title = "Run the extension again as the cursor moves and mark its findings";
            return [entry, follow];
        }
        const kept = [extension.decided && "decision", extension.storage && "data"].filter(Boolean).join(" and ");
        if (!kept) return [entry];
        const forget = button(`Forget ${extension.name} ${kept}`, () => {
            closePanel();
            send("extension_forget", { index });
        });
        forget.title = extension.decided
            ? `Remove the saved and session decisions; the extension asks again before ${extension.decided}`
            : "Remove what the extension keeps in this browser";
        return [entry, forget];
    });
    const hem = button("Load original HEM (.hem)", () => hemLoad.click());
    function refreshHem() {
        hem.disabled = hemLoad.disabled = Boolean(hemUnavailableReason);
        hem.title = hemUnavailableReason || "Run a validated x86 HEM module in the portable worker";
        note.textContent = hemUnavailableReason || hemNote;
    }
    refreshHem();
    openPanel("Extensions", [...entries, button("Load extension (.hxe)", () => load.click()), load,
        hem, hemLoad, note,
        button("Esc", closePanel)]);
    dialogState.refreshHem = refreshHem;
}

function sendHemAction(kind, data, answer = {}) {
    if (hemPanel?.data !== data || hemPanel.session !== activeSession) return;
    hemPanel.session.worker.postMessage({ kind, ticket: data.ticket, ...answer });
    hemPanel = null;
    closePanel();
}

function sendHemAnswer(data, answer) {
    sendHemAction("hem_answer", data, answer);
}

function parseHemHex(value, capacity) {
    const numbers = value.trim().split(/\s+/);
    if (!numbers.every((digits) => /^[0-9a-f]+$/i.test(digits) && digits.length % 2 === 0)) return null;
    const digits = numbers.join("");
    const bytes = [];
    for (let at = 0; at < digits.length && bytes.length < capacity; at += 2) {
        bytes.push(Number.parseInt(digits.slice(at, at + 2), 16));
    }
    return bytes;
}

function renderHem(data) {
    const marker = dialogForm.querySelector("[data-hem-panel]");
    if (!data) {
        hemPanel = null;
        if (marker) closePanel();
        return;
    }
    const request = data.request;
    const identity = JSON.stringify([
        data.ticket, data.state, data.outcome, data.proposal?.summary, request?.kind,
        request?.title, request?.text, request?.selected, request?.initial,
    ]);
    if (hemPanel?.identity === identity && marker) return;
    if (data.state !== "asking" && data.state !== "review" && data.state !== "failed") {
        if (marker) closePanel();
        hemPanel = null;
        return;
    }
    const tag = document.createElement("div");
    tag.dataset.hemPanel = "";
    const controls = [tag];
    if (request) {
        const body = document.createElement("pre");
        body.className = "context-help";
        body.textContent = request.text || request.lines.join("\n");
        controls.push(body);
        if (request.kind === "menu") {
            controls.push(...request.lines.map((line, index) => {
                const choice = button(line, () => sendHemAnswer(data, { status: index + 1, key: 0 }));
                choice.setAttribute("role", "option");
                choice.setAttribute("aria-selected", String(index === request.selected));
                return choice;
            }));
        } else if (request.kind === "text" || request.kind === "dual") {
            const input = document.createElement("input");
            input.type = "text";
            input.value = request.initial;
            input.autocomplete = "off";
            input.spellcheck = false;
            if (request.kind === "text") input.maxLength = Math.max(0, request.capacity - 1);
            let dualHex = request.hex;
            if (request.kind === "dual") {
                const toggle = button(dualHex ? "F2 ASCII" : "F2 Hex", () => {
                    if (dualHex) {
                        const bytes = parseHemHex(input.value, request.capacity);
                        if (!bytes) {
                            status.textContent = "Enter pairs of hexadecimal digits.";
                            return;
                        }
                        input.value = new TextDecoder().decode(Uint8Array.from(bytes));
                    } else {
                        input.value = [...promptEncoder.encode(input.value)]
                            .slice(0, request.capacity)
                            .map((byte) => byte.toString(16).padStart(2, "0").toUpperCase())
                            .join(" ");
                    }
                    dualHex = !dualHex;
                    toggle.textContent = dualHex ? "F2 ASCII" : "F2 Hex";
                    input.focus();
                    updateKeys(false);
                });
                toggle.dataset.hemDualToggle = "";
                controls.push(toggle);
            }
            controls.push(input, button("Enter", () => {
                if (request.kind === "dual") {
                    const bytes = dualHex
                        ? parseHemHex(input.value, request.capacity)
                        : [...promptEncoder.encode(input.value)].slice(0, request.capacity);
                    if (!bytes?.length) {
                        status.textContent = dualHex
                            ? "Enter pairs of hexadecimal digits."
                            : "Enter at least one byte.";
                        return;
                    }
                    sendHemAnswer(data, { status: bytes.length, bytes, hex: dualHex });
                } else {
                    sendHemAnswer(data, { status: 1, text: input.value });
                }
            }));
        } else if (request.kind === "message" && /\[y\/n\]/i.test(request.text)) {
            controls.push(
                button("Y", () => sendHemAnswer(data, { status: 0x59, key: 0 })),
                button("N", () => sendHemAnswer(data, { status: 0x4e, key: 0 })),
            );
        } else {
            controls.push(button("Enter", () => sendHemAnswer(data, {
                status: request.kind === "message" ? 0x0d : 0,
                key: 0,
            })));
        }
        controls.push(...request.keys.map((key) => button(key.label, () => sendHemAnswer(data, {
            status: 0,
            key: key.code,
        }))));
        controls.push(button("Esc", () => sendHemAnswer(data, {
            status: request.kind === "message" ? 0x1b : 0,
            key: 0,
            text: request.initial,
            bytes: request.kind === "dual"
                ? (request.hex ? parseHemHex(request.initial, request.capacity) ?? []
                    : [...promptEncoder.encode(request.initial)].slice(0, request.capacity))
                : undefined,
            hex: request.hex,
        })));
        openPanel(request.title || data.module || "Original HEM", controls);
    } else {
        const summary = document.createElement("pre");
        summary.className = "context-help";
        summary.textContent = [data.outcome, data.proposal?.summary,
            data.proposal && `Before: ${data.proposal.before}`,
            data.proposal && `After:  ${data.proposal.after}`,
            ...data.notes].filter(Boolean).join("\n");
        controls.push(summary);
        if (data.proposal) {
            controls.push(
                button("Apply", () => sendHemAction("hem_apply", data)),
                button("Discard", () => sendHemAction("hem_discard", data)),
            );
        }
        controls.push(button("Close", () => sendHemAction("hem_close", data)));
        openPanel(data.module || "Original HEM", controls);
    }
    hemPanel = { identity, data, request, session: activeSession };
}

function runExtension(extension, index, values = [], commandId = null) {
    if (extension.storage) {
        send("extension_data", { id: extension.storage, data: storedExtensionData(extension.storage) });
    }
    return commandId
        ? send("run_extension_command", { id: commandId, arguments: values })
        : send("run_extension", { index, arguments: values });
}

// The extension that F1 is about, if its manifest has help: the one whose form
// or results are shown, or the one with the focus in the catalog.
function extensionWithHelp() {
    const shown = dialogForm.querySelector(".extension-help")?.dataset.extension
        ?? document.activeElement?.dataset.extension;
    const extension = shown === undefined ? null : frame?.extensions[shown];
    return extension?.help.length ? extension : null;
}

function extensionHelpButton(index) {
    const extension = frame.extensions[index];
    if (!extension?.help.length) return [];
    const help = button("F1 Help", () => showExtensionHelp(extension));
    help.classList.add("extension-help");
    help.dataset.extension = index;
    return [help];
}

function showExtensionHelp(extension) {
    const text = document.createElement("div");
    text.className = "context-help extension-help-text";
    // The keys of an open screen, as the native Help lists them.
    const keys = panelStack.length ? [] : extensionScreenPanel?.data.keys ?? [];
    text.textContent = [...extension.help,
        ...keys.map(({ slot, label, description }) => `F${slot} ${label.trim()}: ${description}`)].join("\n");
    openPanel(`Help · ${extension.name} ${extension.version}`,
        [text, button("Editor help", showHelp), button("Esc", closePanel)]);
}

// The field for one value of a module, and `note` for its errors.
function extensionField(argument, note) {
    if (argument.choices.length) {
        const wrapper = document.createElement("label");
        const field = document.createElement("select");
        field.replaceChildren(...argument.choices.map((choice) => new Option(choice, choice)));
        field.value = argument.text;
        wrapper.append(argument.label, field);
        return { wrapper, field };
    }
    const entry = input(argument.label, argument.file_limit ? "" : argument.text);
    if (argument.file_limit) {
        // A page cannot fill in a file, so the last choice is named beside
        // the field and stays in use until another one replaces it.
        entry.field.type = "file";
        if (argument.text) entry.wrapper.append(`Last: ${argument.text}`);
        const paste = button("Use clipboard text", async () => {
            try {
                const content = new DataTransfer();
                content.items.add(new File([await navigator.clipboard.readText()], "clipboard.txt"));
                entry.field.files = content.files;
                note.hidden = true;
            } catch {
                note.textContent = "The browser did not allow to read the clipboard.";
                note.hidden = false;
            }
        });
        return { ...entry, paste, limit: argument.file_limit, last: argument.text };
    }
    entry.field.maxLength = 256;
    entry.field.placeholder = argument.hint;
    entry.field.title = `Enter ${argument.hint}`;
    bindDataOnlyPaste(entry.field, note);
    return entry;
}

function extensionNote() {
    const note = document.createElement("p");
    note.setAttribute("role", "alert");
    note.hidden = true;
    return note;
}

// Opens over the results, so Cancel returns there. The module gets the function
// key after the worker has accepted the value that the key asks for.
function askExtensionValue(data, { key, label, description, asks }, index) {
    const note = extensionNote();
    const { wrapper, field } = extensionField(asks, note);
    const line = document.createElement("p");
    line.textContent = description;
    const pass = button(label, null, "submit");
    openPanel(`Extensions · ${data.name}`, [line, wrapper, note, pass,
        ...extensionHelpButton(frame.extensions.findIndex(({ name }) => name === data.name)),
        button("Cancel", closePanel)]);
    field.focus();
    dialogForm.onsubmit = async (event) => {
        event.preventDefault();
        if (pass.disabled) return;
        pass.disabled = true;
        const next = await send("extension_view_value",
            { ticket: data.ticket, index, column: extensionViewColumn, key, value: field.value });
        // The new view can be there before this answer.
        if (!dialogForm.contains(pass)) return;
        if (next && !next.request_failed) {
            closePanel();
            return;
        }
        note.textContent = next?.status ?? "The extension did not get the value.";
        note.hidden = false;
        pass.disabled = false;
    };
}

// Give the worker the file in `field` with a message for an extension. When the
// browser cannot read the file, `note` says so and the answer is false.
async function sendExtensionFile(field, note, message) {
    const [file] = field.files;
    if (await requestSession(activeSession, { ...message, file })) return true;
    // Every later read of this choice fails too.
    field.value = "";
    note.textContent = `${file.name} cannot be read. If it changed after you chose it, choose it again.`;
    note.hidden = false;
    return false;
}

// The file that a decoder of an extension needs, if it does.
function decoderFile(analysis, mode) {
    return analysis?.architectures?.find((architecture) => architecture.mode === mode)?.file ?? null;
}

// Opens over the inspector. Record 0 is at the cursor. A file that the decoder
// does not take changes nothing.
function showDecoderFile(decoder, needed) {
    const note = extensionNote();
    const { wrapper, field, paste } = extensionField(
        { label: needed.label, choices: [], text: "", file_limit: needed.limit }, note);
    const apply = button("Decode", null, "submit");
    openPanel(needed.label, [wrapper, paste, note, apply, button("Cancel", closePanel)]);
    dialogForm.onsubmit = async (event) => {
        event.preventDefault();
        if (apply.disabled) return;
        const [chosen] = field.files;
        const problem = !chosen ? "Choose a file."
            : chosen.size > needed.limit ? `${chosen.name} has more than ${needed.limit / 2 ** 10} KiB.` : "";
        if (problem) {
            note.textContent = problem;
            note.hidden = false;
            return;
        }
        apply.disabled = true;
        const read = await sendExtensionFile(field, note,
            { kind: "extension_file", index: needed.extension, argument: needed.argument });
        if (!dialogForm.contains(apply)) return;
        if (!read) {
            apply.disabled = false;
            return;
        }
        const next = await send("configure_decoder", { decoder });
        if (!dialogForm.contains(apply)) return;
        if (next && !next.request_failed) {
            closePanel();
            send("inspect", { visible: true });
            return;
        }
        note.textContent = next?.status ?? "The decoder did not take the file.";
        note.hidden = false;
        apply.disabled = false;
    };
}

// Opens over the catalog, so Cancel returns there. The worker checks the text.
function showExtensionArguments(extension, index, commandId = null) {
    const note = extensionNote();
    const fields = extension.arguments.map((argument) => extensionField(argument, note));
    const run = button("Run", null, "submit");
    openPanel(`Extensions · ${extension.name}`,
        [...fields.flatMap(({ wrapper, paste }) => paste ? [wrapper, paste] : [wrapper]), note, run,
            ...extensionHelpButton(index),
            button("Cancel", closePanel)]);
    dialogForm.onsubmit = async (event) => {
        event.preventDefault();
        if (run.disabled) return;
        const large = fields.find(({ field, limit }) => field.files?.[0]?.size > limit);
        if (large) {
            note.textContent = `${large.field.files[0].name} has more than ${large.limit / 2 ** 20} MiB.`;
            note.hidden = false;
            return;
        }
        run.disabled = true;
        const values = [];
        for (const [argument, { field, limit, last }] of fields.entries()) {
            const [chosen] = limit ? field.files : [];
            values.push(!limit ? field.value : chosen?.name ?? last);
            if (!chosen) continue;
            const read = await sendExtensionFile(field, note, { kind: "extension_file", index, argument });
            if (!dialogForm.contains(run)) return;
            if (!read) {
                run.disabled = false;
                return;
            }
        }
        const next = await runExtension(extension, index, values, commandId);
        if (!dialogForm.contains(run)) return;
        if (next && !next.request_failed) {
            closePanelStack();
            return;
        }
        note.textContent = next?.status ?? "The extension did not start.";
        note.hidden = false;
        run.disabled = false;
    };
}

// The decision closed the question about a request, or the run ended.
function closeExtensionRequest(run) {
    const asked = extensionRequestPanel;
    if (!asked || (asked.session === activeSession && run?.state === "asking"
        && run.ticket === asked.ticket && run.request.url === asked.url)) return;
    extensionRequestPanel = null;
    closePanel();
}

// Ask before the worker sends a request, with everything the server gets.
function askExtensionRequest(run) {
    if (run?.state !== "asking" || extensionRequestPanel) return;
    const { ticket, request: { method, url, origin, headers, body_length: length } } = run;
    const lines = [`${run.name} wants to send a request`, `${method} to`, url];
    const sent = [headers.length && `headers ${headers.map(([name]) => name).join(", ")}`,
        length && `${length} bytes of data`].filter(Boolean);
    if (sent.length) lines.push(`with ${sent.join(" and ")}`);
    lines.push("It can contain parts of the open file.");
    const rows = lines.map((text) => {
        const line = document.createElement("p");
        line.textContent = text;
        return line;
    });
    rows[0].classList.add("extension-request");
    rows[2].classList.add("extension-request-url");
    const decide = (label, title, decision) => {
        const control = button(label, () => send("extension_request_decide", { ticket, ...decision }));
        control.title = title;
        return control;
    };
    const refuse = decide("Esc Refuse", `Send nothing to ${origin} during this run`, { allow: false });
    extensionRequestPanel = { session: activeSession, ticket, url, refuse };
    openPanel(`Extensions · ${run.name}`, [...rows,
        decide("Send", "Send this request", { allow: true }),
        decide("Allow", `Send every request of this module to ${origin} until the page reloads`,
            { allow: true, session: true }),
        decide("Deny", `Refuse every request of this module to ${origin} until the page reloads`,
            { allow: false, session: true }),
        decide("Always", `Save the decision to send requests of this module to ${origin}`,
            { allow: true, session: true, save: true }),
        decide("Never", `Save the decision to refuse requests of this module to ${origin}`,
            { allow: false, session: true, save: true }),
        refuse]);
    dialogState.dismiss = refuse;
}

// Ask before a row opens a page of another server, over the results.
function askExtensionLink(name, url) {
    const rows = [`${name} wants to open a link`, url, "Your web browser sends it to that server.",
        "It can contain parts of the open file."].map((text) => {
        const line = document.createElement("p");
        line.textContent = text;
        return line;
    });
    rows[0].classList.add("extension-request");
    rows[1].classList.add("extension-request-url");
    const back = button("Esc Back", () => closePanel());
    openPanel(`Extensions · ${name}`, [...rows,
        button("Open", () => {
            closePanel();
            window.open(url, "_blank", "noopener,noreferrer");
            status.textContent = "The browser has the link";
        }),
        button("Copy", async () => {
            closePanel();
            try {
                await navigator.clipboard.writeText(url);
                status.textContent = "Copied the link";
            } catch {
                status.textContent = "The browser did not allow the copy";
            }
        }),
        back]);
    dialogState.dismiss = back;
}

function discardExtensionProposal() {
    if (extensionResultsPanel) send("extension_discard", { ticket: extensionResultsPanel.ticket });
}

function extensionOpensFormat(name) {
    return frame?.extensions[frame.format_reader ?? -1]?.name === name;
}

function showOwnHeader() {
    if (frame?.extension_run) return;
    closeExtensionResults();
    showAnalysis();
}

// The module only derives the bytes. The browser asks where to save them.
function requestExtensionOutput(copy) {
    const { ticket, output } = extensionResultsPanel;
    worker.postMessage({ kind: "extension_output", ticket, copy, text: output.kind === "text" });
}

async function copyExtensionOutput(blob) {
    try {
        await navigator.clipboard.writeText(await blob.text());
        status.textContent = `Copied ${blob.size} bytes of text`;
    } catch {
        status.textContent = "The browser did not allow the copy. Use F2 Save.";
    }
}

function offerExtensionOutput(blob) {
    const save = dialogForm.querySelector(".extension-output");
    if (!save) return;
    if (!blob) {
        status.textContent = "The extension output is unavailable. Run the extension again.";
        return;
    }
    releaseExtensionOutput();
    extensionOutputUrl = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.className = "extension-output";
    link.href = extensionOutputUrl;
    link.download = `${activeSession.file.name}.${extensionResultsPanel.output.kind === "text" ? "txt" : "bin"}`;
    link.textContent = `Download ${link.download}`;
    save.replaceWith(link);
    link.focus();
}

function releaseExtensionOutput() {
    if (extensionOutputUrl) URL.revokeObjectURL(extensionOutputUrl);
    extensionOutputUrl = undefined;
}

function closeExtensionResults() {
    // The first Escape stops a view event; the rows stay until the next one.
    if (frame?.extension_run) {
        cancelOperation();
        return;
    }
    releaseExtensionOutput();
    extensionResultsPanel = null;
    send("extension_results_close");
    closePanel();
}

// Pass what the user did on the open screen to the session. A screen that
// changed in the meantime refuses what named the old one.
function sendScreen(event, ticket) {
    const session = activeSession;
    const typed = extensionScreenTyped;
    const pass = async () => {
        if (frame?.extension_run) await new Promise((resolve) => extensionScreenWaiters.push(resolve));
        const shown = session === activeSession && typed === extensionScreenTyped && frame?.extension_screen;
        return shown ? send("extension_screen", { ticket: ticket ?? shown.ticket, ...event }) : null;
    };
    extensionScreenQueue = extensionScreenQueue.then(pass, pass);
    return extensionScreenQueue;
}

// One element for each part of a line. Every character takes one cell, also
// one that another font draws, and half blocks fill their cell.
function fillScreenLine(element, line) {
    for (const { text, role, color, background } of line.segments) {
        for (const piece of text.match(/\u2580+|\u2584+|[\u2190-\u25ff]|[^\u2190-\u25ff]+/gu) ?? []) {
            const part = document.createElement("span");
            part.textContent = piece;
            part.style.width = `${[...piece].length}ch`;
            if (role) part.className = `screen-${role}`;
            if (color) part.style.color = color;
            if (background) part.style.background = background;
            if (piece[0] === "\u2580" || piece[0] === "\u2584") {
                const halves = [color ?? "currentColor", background ?? "transparent"];
                if (piece[0] === "\u2584") halves.reverse();
                part.style.background = `linear-gradient(${halves[0]} 50%, ${halves[1]} 50%)`;
                part.style.color = "transparent";
            }
            element.append(part);
        }
    }
}

function screenWindow(data, front) {
    const shown = document.createElement("section");
    shown.className = `screen-window screen-${data.form}`;
    const title = document.createElement("h2");
    title.textContent = data.title.trim();
    title.hidden = !title.textContent;
    const lines = document.createElement("div");
    lines.className = "screen-lines";
    lines.style.minWidth = `${data.columns}ch`;
    lines.setAttribute("aria-label", title.textContent || data.form);
    const list = data.lines.some(({ item }) => item !== undefined);
    lines.setAttribute("role", list ? "listbox" : "group");
    for (const line of data.lines) {
        const row = document.createElement("div");
        row.className = `screen-line screen-${line.role}`;
        fillScreenLine(row, line);
        if (line.item !== undefined) {
            row.dataset.item = line.item;
            row.setAttribute("role", "option");
            row.setAttribute("aria-selected", String(line.role === "selected"));
            if (front && line.role === "selected") {
                row.id = "extension-screen-selected";
                lines.setAttribute("aria-activedescendant", row.id);
            }
        }
        lines.append(row);
    }
    if (front) lines.tabIndex = 0;
    const bottom = document.createElement("p");
    bottom.textContent = data.bottom.trim();
    bottom.hidden = !bottom.textContent;
    shown.append(title, lines, bottom);
    shown.inert = !front;
    return shown;
}

// What the page asks or says over the windows of a screen: a red message, the
// prompt of the module, or the bytes that it proposes.
function screenOverlay(data, note) {
    const box = document.createElement("section");
    box.className = "screen-window screen-dialog screen-overlay";
    const line = (text) => {
        const shown = document.createElement("p");
        shown.textContent = text;
        return shown;
    };
    const dismiss = (label) => button(label, () => sendScreen({ event: "dismiss" }, data.ticket));
    if (data.alert) {
        box.classList.add("screen-alert");
        box.setAttribute("role", "alert");
        box.append(line(data.alert));
        return { box, actions: [dismiss("Esc")] };
    }
    if (data.review) {
        const decide = (label, title, action, decision = {}) => {
            const control = button(label, () => send(action, { ticket: data.ticket, ...decision }));
            control.title = title;
            return control;
        };
        box.append(...data.review.map((text) => line(text.trim())),
            line("Applied bytes stay pending until F9 saves the session; Undo reverts them."), note);
        return { box, actions: [
            decide("Apply", "Stage these bytes", "extension_apply"),
            decide("Allow", "Apply, and apply this module's later proposals until the page reloads",
                "extension_apply", { session: true }),
            decide("Deny", "Discard, and discard this module's later proposals until the page reloads",
                "extension_discard", { session: true }),
            decide("Always", "Apply, and save the decision to apply this module's proposals",
                "extension_apply", { session: true, save: true }),
            decide("Never", "Discard, and save the decision to discard this module's proposals",
                "extension_discard", { session: true, save: true }),
            decide("Cancel", "Discard these bytes", "extension_discard"),
        ] };
    }
    const { kind, title, label, value, length } = data.prompt;
    const heading = document.createElement("h2");
    heading.textContent = title.trim();
    // Without a label the title names the field.
    heading.hidden = !label || !heading.textContent;
    // A new size of the page draws the windows again, but what the user has
    // typed stays.
    const same = JSON.stringify(data.prompt);
    const kept = extensionScreenPanel?.prompt;
    const entry = kept?.same === same ? kept.entry : input(label || title.trim(), value);
    if (kept?.same !== same) {
        entry.field.maxLength = 256;
        if (kind === "file") entry.field.type = "file";
        else bindDataOnlyPaste(entry.field, note);
    }
    box.append(heading, entry.wrapper, note);
    const accept = button({ text: "OK", file: "Load", store: `Save ${length} bytes` }[kind], null, "submit");
    if (kind === "store") accept.classList.add("extension-output");
    return { box, actions: [accept, dismiss("Cancel")], prompt: { same, entry, kind, length }, submit: () => {
        const [file] = entry.field.files ?? [];
        if (kind === "text") sendScreen({ event: "answer", text: entry.field.value }, data.ticket);
        else if (kind === "store") {
            worker.postMessage({ kind: "extension_output", ticket: data.ticket, copy: false, text: false });
        } else if (!file || file.size > length) {
            note.textContent = file ? `${file.name} has more than ${length / 2 ** 20} MiB.` : "Choose a file.";
            note.hidden = false;
        } else sendExtensionFile(entry.field, note, { kind: "extension_screen_file", ticket: data.ticket });
    } };
}

// The module derived the bytes, and the browser asks where to save them.
function offerScreenOutput(blob) {
    const { data, prompt } = extensionScreenPanel;
    const save = dialogForm.querySelector(".extension-output");
    if (!save || !blob) return;
    releaseExtensionOutput();
    extensionOutputUrl = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.className = "extension-output";
    link.href = extensionOutputUrl;
    link.download = prompt.entry.field.value.trim() || data.prompt.value || "data.bin";
    link.textContent = `Download ${link.download}`;
    link.addEventListener("click", () => sendScreen({ event: "stored" }, data.ticket));
    save.replaceWith(link);
    link.focus();
}

function renderExtensionScreen(data) {
    if (!data) {
        if (extensionScreenPanel) {
            extensionScreenPanel = null;
            closePanelStack();
        }
        return;
    }
    if (extensionScreenPanel?.data.ticket === data.ticket) return;
    const opened = !extensionScreenPanel;
    // Help can cover the screen.
    while (panelStack.length) closePanel();
    const screen = document.createElement("div");
    screen.className = "extension-screen";
    screen.append(...data.windows.map((shown, index) => screenWindow(shown, index === data.windows.length - 1)));
    const status = document.createElement("p");
    status.className = "screen-status";
    status.setAttribute("role", "status");
    status.textContent = data.message ?? data.status ?? "";
    const note = document.createElement("p");
    note.setAttribute("role", "alert");
    note.textContent = frame.request_failed ? frame.status : "";
    note.hidden = !note.textContent;
    const covered = data.alert || data.prompt || data.review;
    let actions;
    let overlay = {};
    if (covered) {
        for (const shown of screen.children) shown.inert = true;
        overlay = screenOverlay(data, note);
        screen.append(overlay.box);
        ({ actions } = overlay);
    } else {
        const keyButtons = data.keys.filter(({ label }) => label.trim()).map(({ slot, label, description, available }) => {
            const control = button(`F${slot} ${label.trim()}`, () => pressScreen(`F${slot}`));
            control.title = description;
            control.disabled = !available;
            return control;
        });
        const help = extensionHelpButton(frame.extensions.findIndex(({ name }) => name === data.name));
        actions = [...keyButtons, ...help, button("Esc", () => pressScreen("Esc"))];
    }
    extensionScreenPanel = { data, prompt: overlay.prompt };
    const show = opened ? openPanel : fillPanel;
    show(`Extensions · ${data.name}`, [screen, status, ...actions]);
    if (overlay.submit) {
        dialogForm.onsubmit = (event) => {
            event.preventDefault();
            overlay.submit();
        };
        overlay.prompt.entry.field.focus();
        overlay.prompt.entry.field.select?.();
        return;
    }
    dialogForm.onsubmit = (event) => event.preventDefault();
    if (covered) {
        dialogForm.querySelector(".dialog-actions button")?.focus();
        return;
    }
    screen.querySelector(".screen-window:last-child .screen-lines")?.focus({ preventScroll: true });
    screen.querySelector("#extension-screen-selected")?.scrollIntoView({ block: "nearest", inline: "nearest" });
}

function pressScreen(key) {
    if (key === "Esc" && frame?.extension_run) {
        extensionScreenTyped++;
        cancelOperation();
    } else sendScreen({ event: "key", key });
}

// What a key does while the screen of a format view has the keyboard. The
// fields and buttons of the page keep their own keys.
function extensionScreenKey(event, layer) {
    const { key } = event;
    if (!extensionScreenPanel || panelStack.length || layer !== "normal" && layer !== "shift") return null;
    if (key === "Escape") return () => dialogState.dismiss?.click();
    const { data } = extensionScreenPanel;
    if (data.alert || data.prompt || data.review) return null;
    if (/^F([2-9]|1[0-2])$/.test(key)) return layer === "normal" ? () => pressScreen(key) : () => {};
    const active = document.activeElement;
    if (active?.closest(".dialog-actions") || key === "Tab" && layer === "shift") return null;
    const name = {
        Enter: "Enter", Tab: "Tab", ArrowUp: "Up", ArrowDown: "Down", ArrowLeft: "Left", ArrowRight: "Right",
        PageUp: "PgUp", PageDown: "PgDn", Home: "Home", End: "End",
    }[key] ?? (/^[ -~]$/.test(key) ? key : null);
    return name && (() => pressScreen(name));
}

// A click selects the item of a line, and a second one opens it. The first
// click draws the screen again, so the browser may not see a double click.
let extensionScreenClick = null;
dialogForm.addEventListener("click", (event) => {
    const row = event.target.closest?.(".extension-screen [data-item]");
    if (!row || !extensionScreenPanel) return;
    const item = Number(row.dataset.item);
    const last = extensionScreenClick;
    const open = last?.item === item && event.timeStamp - last.time < 500;
    extensionScreenClick = open ? null : { item, time: event.timeStamp };
    sendScreen({ event: "item", item, open });
});

function renderExtensionResults(data) {
    if (!data) {
        if (extensionResultsPanel) {
            releaseExtensionOutput();
            extensionResultsPanel = null;
            panelStack.length = 0;
            closePanel();
        }
        return;
    }
    const reviewing = Boolean(data.proposal);
    const shown = {
        ticket: data.ticket, reviewing, marked: data.marked, interactive: data.interactive,
        kept: data.kept, markAvailable: data.mark_available, keepAvailable: data.keep_available,
        live: data.live, earlier: data.earlier,
    };
    const problem = [];
    if (data.problem) {
        problem.push(document.createElement("p"));
        problem[0].textContent = data.problem;
    }
    // While a view event runs, the rows it may replace stay as they are. An
    // analysis that shows results early replaces them itself.
    if (extensionResultsPanel && ((frame?.extension_run && !data.live)
        || Object.entries(shown).every(([name, value]) => extensionResultsPanel[name] === value))) return;
    const opened = !extensionResultsPanel;
    if (opened) extensionViewColumn = extensionViewRow = 0;
    // The question of a function key can still cover the view it is about.
    else while (panelStack.length) closePanel();
    const previous = extensionResultsPanel && dialogForm.querySelector(".extension-view");
    const position = previous && {
        row: [...previous.children].indexOf(document.activeElement),
        // New rows of a running analysis come into view, unless the user
        // scrolled away from the end.
        scrollTop: data.live && previous.scrollTop + previous.clientHeight >= previous.scrollHeight - 1
            ? Number.MAX_SAFE_INTEGER : previous.scrollTop,
        scrollLeft: previous.scrollLeft,
        action: document.activeElement?.dataset.extensionKey,
    };
    if (extensionResultsPanel) {
        // Replace the review with the findings instead of stacking them.
        panelStack.length = 0;
        closePanel();
    }
    const summary = document.createElement("p");
    summary.setAttribute("aria-live", "polite");
    summary.textContent = data.summary;
    if (reviewing) {
        const lines = [`${data.name} proposes changes`, data.proposal.changes, data.proposal.preview,
            data.proposal.movement]
            .filter(Boolean)
            .map((text) => {
                const line = document.createElement("p");
                line.textContent = text;
                return line;
            });
        lines[0].classList.add("extension-proposal");
        const note = document.createElement("p");
        note.textContent = "Applied bytes stay pending until F9 saves the session; Undo reverts them.";
        extensionResultsPanel = shown;
        const allow = button("Allow", () => send("extension_apply", { ticket: data.ticket, session: true }));
        allow.title = "Apply, and apply this module's later proposals until the page reloads";
        const deny = button("Deny", () => send("extension_discard", { ticket: data.ticket, session: true }));
        deny.title = "Discard, and discard this module's later proposals until the page reloads";
        const always = button("Always",
            () => send("extension_apply", { ticket: data.ticket, session: true, save: true }));
        always.title = "Apply, and save the decision to apply this module's proposals";
        const never = button("Never",
            () => send("extension_discard", { ticket: data.ticket, session: true, save: true }));
        never.title = "Discard, and save the decision to discard this module's proposals";
        openPanel(`Extensions · ${data.name}`, [...lines, summary, ...problem, note,
            button("Apply", () => send("extension_apply", { ticket: data.ticket })),
            allow, deny, always, never, button("Esc Discard", discardExtensionProposal)]);
        return;
    }
    const rows = data.rows.map((row, index) => {
        // Labels are plugin text the runtime has already checked for
        // controls and bidirectional formatting.
        const entry = button("", () => send("extension_finding", { ticket: data.ticket, index }));
        // The offset has the color that the bytes get with F3.
        const offset = document.createElement("span");
        offset.textContent = row.offset;
        if (row.color) offset.className = `extension_${row.color}`;
        entry.append(offset, ` ${row.length.padStart(5)}  ${row.label}`);
        entry.dataset.dialogContent = "";
        entry.classList.add("extension-finding");
        entry.disabled = data.live;
        return entry;
    });
    // The module's own view comes before its findings. Rows with an address
    // go to it or run the named command on it. The others are text, unless
    // the view is interactive: then they pass Enter to the module, and every
    // row passes it the printable characters.
    const view = [];
    const sendViewKey = (index, key) =>
        send("extension_view_event", { ticket: data.ticket, index, column: extensionViewColumn, key });
    const openViewRow = async (index) => {
        const next = await send("extension_view_row",
            { ticket: data.ticket, index, column: extensionViewColumn });
        // The row named a command with a dialog of this page.
        if (next?.extension_action) executeBrowserAction(next.extension_action);
        if (next?.extension_link) askExtensionLink(data.name, next.extension_link);
    };
    if (data.view.length) {
        const list = document.createElement("div");
        list.className = "extension-view";
        list.setAttribute("aria-label", `${data.name} view`);
        // The text of a row, with a class on each part that has a style. A
        // part with an offset of its own is an element of its own as well.
        const fill = (element, row) => {
            const address = document.createElement("span");
            address.textContent = `${row.offset ?? " ".repeat(8)} `;
            element.append(address);
            const ends = (row.parts ?? []).flatMap(([start, length]) => [start, start + length]);
            let column = 0;
            for (const { text, style } of row.segments ?? [{ text: row.text }]) {
                const characters = [...text];
                const end = column + characters.length;
                const cuts = [column, ...ends.filter((at) => at > column && at < end), end];
                for (let cut = 1; cut < cuts.length; cut++) {
                    if (cuts[cut] === cuts[cut - 1]) continue;
                    const piece = document.createElement("span");
                    piece.textContent = characters.slice(cuts[cut - 1] - column, cuts[cut] - column).join("");
                    if (style) piece.className = `row-${style}`;
                    if (row.parts) piece.dataset.column = cuts[cut - 1];
                    element.append(piece);
                }
                column = end;
            }
            return element;
        };
        // The last part that starts at or before the column, as the module
        // and the native editor count it, or the first one.
        const partAt = (row) => Math.max(0, row.parts.findLastIndex(([start]) => start <= extensionViewColumn));
        const showPart = (element, row, selected) => {
            const [start, length, offset] = row.parts[partAt(row)];
            element.firstChild.textContent = `${selected ? offset : row.offset ?? " ".repeat(8)} `;
            for (const piece of element.querySelectorAll("[data-column]")) {
                const column = Number(piece.dataset.column);
                piece.classList.toggle("row-selected", selected && column >= start && column < start + length);
            }
        };
        // A click selects a part and a double click goes to it, so that a key
        // can ask the module about the part first.
        const partRow = (index, row) => {
            const entry = fill(button("", (event) => {
                if (event.detail === 0) {
                    openViewRow(index);
                    return;
                }
                const piece = event.target.closest("[data-column]");
                if (piece) extensionViewColumn = Number(piece.dataset.column);
                showPart(entry, row, true);
                if (event.detail === 2) openViewRow(index);
            }), row);
            entry.addEventListener("focus", () => showPart(entry, row, true));
            entry.addEventListener("blur", () => showPart(entry, row, false));
            entry.addEventListener("keydown", (event) => {
                const step = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
                if (!step || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
                event.preventDefault();
                event.stopPropagation();
                // A part wider than the view scrolls to its end first.
                const view = list.getBoundingClientRect();
                const pieces = [...entry.querySelectorAll(".row-selected")].map((piece) => piece.getBoundingClientRect());
                const hidden = step > 0
                    ? Math.max(...pieces.map(({ right }) => right)) - (view.left + list.clientWidth)
                    : view.left - Math.min(...pieces.map(({ left }) => left));
                if (hidden > 1) {
                    list.scrollLeft += step * Math.min(hidden, list.clientWidth / 2);
                    return;
                }
                const part = Math.min(row.parts.length - 1, Math.max(0, partAt(row) + step));
                [extensionViewColumn] = row.parts[part];
                showPart(entry, row, true);
                entry.querySelector(".row-selected")?.scrollIntoView({ block: "nearest", inline: "nearest" });
            });
            return entry;
        };
        for (const [index, row] of data.view.entries()) {
            if (row.parts) {
                const entry = partRow(index, row);
                entry.disabled = data.live;
                list.append(entry);
            } else if (row.offset || row.command) {
                const entry = fill(button("", () => openViewRow(index)), row);
                if (row.command && data.directory) {
                    entry.title = row.command;
                    entry.setAttribute("aria-label", `${entry.textContent} · ${row.command}`);
                } else if (row.command) {
                    const command = document.createElement("small");
                    command.textContent = ` · ${row.command}`;
                    entry.append(command);
                }
                entry.disabled = data.live;
                list.append(entry);
            } else if (data.interactive) {
                list.append(fill(button("", () => sendViewKey(index, "Enter")), row));
            } else {
                list.append(fill(document.createElement("div"), row));
            }
        }
        list.addEventListener("keydown", (event) => {
            const step = { ArrowUp: -1, ArrowDown: 1 }[event.key];
            if (!step || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
            const entries = [...list.querySelectorAll("button:not(:disabled)")];
            const index = entries.indexOf(document.activeElement);
            if (index < 0) return;
            event.preventDefault();
            event.stopPropagation();
            entries[Math.min(entries.length - 1, Math.max(0, index + step))].focus();
        });
        list.addEventListener("focusin", (event) => {
            extensionViewRow = Math.max(0, [...list.children].indexOf(event.target));
        });
        if (data.interactive) {
            const printable = (event) => /^[ -~]$/.test(event.key) && !event.ctrlKey && !event.altKey && !event.metaKey;
            list.addEventListener("keydown", (event) => {
                const index = [...list.children].indexOf(document.activeElement);
                if (index < 0 || !printable(event)) return;
                event.preventDefault();
                event.stopPropagation();
                if (!frame?.extension_run) sendViewKey(index, event.key);
            });
            // Some browsers press a focused button when Space is released.
            list.addEventListener("keyup", (event) => {
                if (event.key === " ") event.preventDefault();
            });
        }
        view.push(list);
    }
    // The function keys of the module, which work on the last selected row.
    const actions = data.actions.map((action) => {
        const { key, label, description, available, asks } = action;
        const entry = button(`${key} ${label}`, () => {
            const index = Math.min(extensionViewRow, data.view.length - 1);
            if (asks) askExtensionValue(data, action, index);
            else sendViewKey(index, key);
        });
        entry.title = description;
        entry.disabled = !available;
        entry.dataset.extensionKey = key;
        return entry;
    });
    const findingActions = [];
    if (data.mark_available) {
        const mark = button(data.marked ? "F3 Clear marks" : "F3 Mark in views",
            () => send("extension_mark", { ticket: data.ticket }));
        mark.title = data.marked
            ? "Remove this extension's marks from the views"
            : "Underline the findings in the views until the document changes";
        mark.dataset.extensionKey = "F3";
        findingActions.push(mark);
    }
    if (data.keep_available) {
        const keep = button(data.kept ? "F4 Remove from Names" : "F4 Keep in Names",
            () => send("extension_keep", { ticket: data.ticket }));
        keep.title = data.kept
            ? "Remove this extension's earlier findings from Names"
            : "Add the findings to Names";
        keep.dataset.extensionKey = "F4";
        findingActions.push(keep);
    }
    releaseExtensionOutput();
    extensionResultsPanel = { ...shown, output: data.output };
    const save = [];
    if (data.output) {
        const { kind, length } = data.output;
        save.push(button(`F2 Save ${length} ${kind === "text" ? "bytes of text" : "bytes"}`,
            () => requestExtensionOutput(false)));
        save[0].classList.add("extension-output");
        save[0].title = "Prepare a download of what the extension derived";
        if (kind === "text") save.push(button("Copy", () => requestExtensionOutput(true)));
    }
    if (data.live) {
        // The run owns the session. Escape stops it and keeps these rows.
        openPanel(`Extensions · ${data.name}`, [summary, ...view, ...rows, button("Esc Stop", closeExtensionResults)]);
        if (view.length) view[0].scrollTo(position?.scrollLeft ?? 0, position?.scrollTop ?? Number.MAX_SAFE_INTEGER);
        return;
    }
    const header = [];
    if (extensionOpensFormat(data.name)) {
        header.push(button("F8 Executable inspection", showOwnHeader));
        header[0].title = "Show the editor's own page for this file";
    }
    const help = extensionHelpButton(frame.extensions.findIndex(({ name }) => name === data.name));
    openPanel(`Extensions · ${data.name}`,
        [summary, ...problem, ...view, ...actions, ...rows, ...save, ...findingActions, ...header, ...help,
            button("Esc", closeExtensionResults)]);
    if (position && view.length) {
        const [list] = view;
        if (position.row >= 0) {
            list.children[Math.min(position.row, list.children.length - 1)].focus?.({ preventScroll: true });
        } else if (position.action) {
            const again = actions.concat(findingActions)
                .find((entry) => entry.dataset.extensionKey === position.action && !entry.disabled);
            (again ?? list.children[Math.min(extensionViewRow, list.children.length - 1)])
                .focus?.({ preventScroll: true });
        }
        list.scrollTo(position.scrollLeft, position.scrollTop);
    } else if (opened && view.length && data.selected != null) {
        view[0].children[data.selected]?.focus();
    }
    // A redrawn view already has the size that was sent for it.
    if (opened) sendExtensionViewSize();
}

// The button of a function key that the open view has. A key of a view that is
// busy or cannot use it now does nothing, and the page does not get it either.
function extensionAction(layer, key) {
    if (popup.hidden || panelStack.length || !extensionResultsPanel || !/^F\d+$/.test(key)) return null;
    const prefix = { normal: "", shift: "Shift+", ctrl: "Ctrl+", alt: "Alt+" }[layer];
    return dialogForm.querySelector(`[data-extension-key="${prefix}${key}"]`);
}

function runExtensionAction(entry) {
    if (entry.disabled) status.textContent = entry.title;
    else if (!frame?.extension_run) entry.click();
}

// Tell a module that asked for it how much of its view the dialog can show.
function sendExtensionViewSize() {
    const data = frame?.extension_results;
    const list = dialogForm.querySelector(".extension-view");
    if (!extensionResultsPanel || !data?.sized || data.live || frame.extension_run || !list?.children.length) return;
    const probe = document.createElement("button");
    probe.type = "button";
    // The dialog is as wide as its rows, up to a limit of its own. A row that
    // is too long for any page shows where that limit is.
    const text = document.createElement("span");
    text.textContent = "0".repeat(1000);
    probe.append(text);
    list.append(probe);
    const character = text.getBoundingClientRect().width / 1000;
    const box = probe.getBoundingClientRect();
    const width = list.clientWidth - (box.width - character * 1000);
    // A row with the gap above it. One more gap follows the last row.
    const row = box.bottom - probe.previousElementSibling.getBoundingClientRect().bottom;
    const height = parseFloat(getComputedStyle(list).maxHeight) - (row - box.height);
    probe.remove();
    if (!(character > 0 && row > 0 && width > 0 && height > 0)) return;
    // The address and a space come before the text.
    const columns = Math.max(1, Math.floor(width / character) - 9);
    const rows = Math.max(1, Math.floor(height / row));
    const size = `${data.ticket} ${columns} ${rows}`;
    if (size === extensionViewSize) return;
    extensionViewSize = size;
    const index = Math.max(0, [...list.children].indexOf(document.activeElement));
    send("extension_view_size", { ticket: data.ticket, index, column: extensionViewColumn, columns, rows });
}

function parseHexQuantity(field, label, allowZero = false) {
    const text = field.value.trim().replace(/^0x/i, "");
    if (!/^[0-9a-f]+$/i.test(text)) throw new Error(`${label} must be hexadecimal.`);
    const value = BigInt(`0x${text}`);
    if ((!allowZero && value === 0n) || value > 0xffffffffffffffffn) {
        throw new Error(`${label} is outside the supported range.`);
    }
    return value;
}

function confirmStructural(title, description, id) {
    const note = document.createElement("p");
    note.textContent = description;
    openPanel(title, [note, button("Confirm", async () => {
        const next = await send("named", { id });
        if (!next?.request_failed) closePanelStack();
    }), button("Cancel", closePanel)]);
}

function showStructural() {
    if (!frame || frame.mode === "Text" || frame.searching || frame.replaying || exporting) return;
    const summary = document.createElement("p");
    summary.textContent = frame.editing
        ? `${frame.insert_mode ? "Insert" : "Overwrite"} mode · cursor ${frame.cursor}`
        : "Enter edit mode to insert or delete bytes.";
    const error = document.createElement("p");
    error.setAttribute("role", "alert");
    const length = input("Length (hex)", "1");
    length.field.maxLength = 16;
    const byte = input("Fill byte (hex)", "00");
    byte.field.maxLength = 2;
    error.hidden = true;
    bindDataOnlyPaste(length.field, error, { validate: (_pasted, value) => /^(?:0x)?[0-9a-f]*$/i.test(value.trim()) });
    bindDataOnlyPaste(byte.field, error, { validate: (_pasted, value) => /^[0-9a-f]*$/i.test(value.trim()) });
    const showError = (message) => {
        error.textContent = message;
        error.hidden = false;
    };
    const run = async (id, arguments_) => {
        error.hidden = true;
        const next = await send("named", { id, arguments: arguments_ });
        if (next?.request_failed) showError(next.status);
        else closePanelStack();
    };
    const insert = button("Insert fill", () => {
        try {
            const count = parseHexQuantity(length.field, "Length");
            const fill = parseHexQuantity(byte.field, "Fill byte", true);
            if (fill > 0xffn) throw new Error("Fill byte must fit in one byte.");
            run("edit.insert-fill", { length: count.toString(), byte: Number(fill) });
        } catch (problem) {
            showError(problem.message);
        }
    });
    const remove = button("Delete bytes", () => {
        try {
            const count = parseHexQuantity(length.field, "Length");
            run("edit.delete-bytes", { length: count.toString() });
        } catch (problem) {
            showError(problem.message);
        }
    });
    const toggle = button(frame.insert_mode ? "Use overwrite" : "Use insert", () =>
        run("edit.toggle-insert", {}));
    insert.disabled = remove.disabled = toggle.disabled = !frame.editing;
    const truncate = button("Truncate at cursor", () => confirmStructural(
        "Confirm truncate", `Set the document length to cursor ${frame.cursor}?`, "edit.truncate"));
    truncate.disabled = !frame.editing;
    const deleteBlock = button("Delete marked block", () => confirmStructural(
        "Confirm block deletion",
        `Delete ${frame.block_length ?? "the selected"} bytes at ${frame.block_offset ?? "the marked block"}?`,
        "block.delete"));
    deleteBlock.disabled = !frame.block_marked;
    const begin = button("Begin edit", async () => {
        const next = await send("begin");
        if (!next?.request_failed) {
            closePanelStack();
            showStructural();
        }
    });
    begin.hidden = frame.editing;
    openPanel("Structural editing", [summary, begin, toggle, length.wrapper, byte.wrapper, insert, remove,
        truncate, deleteBlock, button("Copy block…", () => showBlockTransfer("copy")),
        button("Move block…", () => showBlockTransfer("move")), error, button("Esc", closePanelStack)]);
}

function showBlockFill() {
    if (!frame?.block_marked || frame.editing || frame.mode === "Text" || operationBusy()) return;
    const pattern = input("Hexadecimal fill pattern", "00");
    pattern.field.maxLength = 160;
    const range = document.createElement("p");
    range.textContent = "Offset " + frame.block_offset + " · " + BigInt("0x" + frame.block_length) + " bytes";
    const note = document.createElement("p");
    note.setAttribute("role", "alert");
    const apply = button("Fill block", null, "submit");
    bindDataOnlyPaste(pattern.field, note, {
        validate: (text) => isHexListText(text) && !text.includes("?"), normalize: hexRowsToLine,
    });
    const random = button("Random bytes", () => {
        const seed = crypto.getRandomValues(new BigUint64Array(1))[0].toString();
        return fill("named", { id: "block.fill-random", arguments: { seed } });
    });
    openPanel("Fill block", [range, pattern.wrapper, note, apply, random, button("Cancel", closePanel)]);
    const fill = async (action, command) => {
        if (apply.disabled) return;
        apply.disabled = random.disabled = true;
        invalidateDownload();
        const next = await send(action, command);
        if (!dialogForm.contains(apply)) return;
        if (next && !next.request_failed) closePanel();
        else {
            note.textContent = next?.status ?? "The fill request was interrupted.";
            note.hidden = false;
            apply.disabled = random.disabled = false;
        }
    };
    dialogForm.onsubmit = async (event) => {
        event.preventDefault();
        await fill("fill_block", { pattern: pattern.field.value });
    };
}

function showBlockImport() {
    if (!frame || frame.editing || frame.mode === "Text" || operationBusy()) return;
    const session = activeSession;
    const file = document.createElement("input");
    file.type = "file";
    const source = document.createElement("label");
    source.append("Source file", file);
    const offset = input("Source offset", "0");
    const length = input("Byte length (blank to end)");
    offset.field.maxLength = length.field.maxLength = 24;
    const placement = document.createElement("select");
    const label = document.createElement("label");
    label.append("Placement", placement);
    placement.replaceChildren(new Option("Overwrite", "overwrite"), new Option("Insert", "insert"));
    placement.value = frame.insert_mode ? "insert" : "overwrite";
    const note = document.createElement("p");
    note.setAttribute("role", "alert");
    note.hidden = true;
    bindDataOnlyPaste(offset.field, note, { validate: isPrintableAscii });
    bindDataOnlyPaste(length.field, note, { validate: isPrintableAscii });
    const showNotice = (message) => {
        note.textContent = message;
        note.hidden = false;
    };
    let reviewed = null;
    const check = button("Review import", null, "submit");
    const apply = button("Import block", () => {
        if (!reviewed || reviewed.file !== file.files[0] || activeSession !== session || operationBusy()) return;
        closePanelStack();
        invalidateDownload();
        exporting = session.exporting = true;
        exportCanceled = session.exportCanceled = false;
        status.textContent = "Preparing block import · Esc cancels";
        updateKeys();
        worker.postMessage({ kind: "block_import", ticket: reviewed.ticket, file: reviewed.file });
    });
    const readForm = () => ({
        file: file.files[0],
        offset: offset.field.value,
        length: length.field.value,
        insertion: placement.value === "insert",
    });
    const invalidate = () => {
        reviewed = null;
        note.textContent = "";
        note.hidden = true;
        apply.disabled = true;
    };
    for (const field of [file, offset.field, length.field, placement]) {
        field.addEventListener("input", invalidate);
        field.addEventListener("change", invalidate);
    }
    const cancel = button("Cancel", () => {
        send("block_import_cancel");
        closePanel();
    });
    apply.disabled = true;
    openPanel("Import block", [source, offset.wrapper, length.wrapper, label, note, check, apply, cancel]);
    dialogForm.onsubmit = async (event) => {
        event.preventDefault();
        if (check.disabled) return;
        const values = readForm();
        if (!values.file) {
            showNotice("Choose a local file to import.");
            return;
        }
        const ticket = ++blockImportTicket;
        check.disabled = true;
        invalidate();
        const next = await send("block_import_review", {
            ticket, size: values.file.size, offset: values.offset, length: values.length,
            insertion: values.insertion,
        });
        if (!dialogForm.contains(check) || session !== activeSession) return;
        check.disabled = false;
        const current = readForm();
        if (Object.keys(current).some((key) => current[key] !== values[key])) return;
        if (!next?.block_import || next.request_failed) {
            showNotice(next?.status ?? "The import review was interrupted.");
            return;
        }
        const review = next.block_import;
        reviewed = { ticket, file: values.file };
        showNotice((values.insertion ? "Insert " : "Overwrite ") + review.length + " bytes at "
            + review.destination_offset.toString(16).toUpperCase() + ".");
        apply.disabled = false;
    };
}

function startRawBlockExport() {
    if (!activeSession || frame?.editing || !frame?.block_marked || operationBusy()) return;
    invalidateDownload(false);
    exporting = activeSession.exporting = true;
    exportCanceled = activeSession.exportCanceled = false;
    status.textContent = "Preparing raw block";
    updateKeys();
    worker.postMessage({ kind: "raw_block" });
}

function showBlockOperations() {
    if (!frame?.block_marked || frame.searching || frame.replaying || exporting) return;
    const summary = document.createElement("p");
    summary.textContent = `Marked block ${frame.block_offset}+${frame.block_length} · target ${frame.cursor}`;
    openPanel("Block transfer", [summary,
        button("Copy block…", () => showBlockTransfer("copy")),
        button("Move block…", () => showBlockTransfer("move")), button("Esc", closePanelStack)]);
}

function showBlockTransfer(transfer) {
    if (!frame?.block_marked || frame.searching || frame.replaying || exporting) return;
    const placement = document.createElement("select");
    placement.append(new Option("Overwrite at cursor", "overwrite"), new Option("Insert at cursor", "insert"));
    const placementLabel = document.createElement("label");
    placementLabel.append("Placement", placement);
    const summary = document.createElement("p");
    summary.textContent = `${transfer === "copy" ? "Copy" : "Move"} ${frame.block_length} bytes from ${frame.block_offset} to ${frame.cursor}.`;
    const progress = document.createElement("p");
    const apply = button("Apply", () => {
        apply.disabled = true;
        send("block_transfer_apply", { ticket: blockTransferPanel.ticket });
    });
    apply.disabled = true;
    const start = button("Check transfer", () => {
        start.disabled = true;
        placement.disabled = true;
        send("block_transfer_open", {
            ticket: blockTransferPanel.ticket, transfer, placement: placement.value,
        });
    });
    const cancel = button("Cancel", closeBlockTransfer);
    blockTransferPanel = { ticket: ++blockTransferTicket, progress, apply, start, documentVersion };
    openPanel(`${transfer === "copy" ? "Copy" : "Move"} block`,
        [summary, placementLabel, progress, start, apply, cancel]);
}

function closeBlockTransfer() {
    if (blockTransferPanel) send("block_transfer_cancel");
    blockTransferPanel = null;
    closePanelStack();
}

function renderBlockTransfer(review) {
    const panel = blockTransferPanel;
    if (!panel || review?.ticket !== panel.ticket) return;
    if (panel.documentVersion !== documentVersion) {
        closeBlockTransfer();
        return;
    }
    panel.progress.textContent = review.error ?? (review.state === "scanning"
        ? `Checking ${review.checked} / ${review.total} bytes…`
        : review.no_op ? "No-op: applying preserves Undo/Redo history."
            : review.applied ? "Applied as one undoable edit." : "Validated and ready.");
    panel.apply.disabled = review.state !== "ready" || Boolean(review.error);
    if (review.applied) {
        blockTransferPanel = null;
        closePanelStack();
    }
}

function showPatches() {
    if (!frame?.editing || !frame.dirty || frame.searching || frame.replaying || exporting) return;
    if (patchPanel && frame.patch_review?.ticket === patchPanel.ticket) {
        openPanel("Pending patches", patchPanel.controls);
        send("patch_reopen", { ticket: patchPanel.ticket });
        return;
    }
    const rows = document.createElement("select");
    rows.size = 10;
    rows.setAttribute("aria-label", "Pending patch ranges");
    const summary = document.createElement("p");
    const preview = document.createElement("pre");
    const impact = document.createElement("p");
    const error = document.createElement("p");
    error.setAttribute("role", "alert");
    const go = button("Go to range", () => {
        const index = Number(rows.value);
        if (Number.isInteger(index)) send("patch_navigate", { ticket: patchPanel.ticket, index })
            .then((next) => { if (!next?.request_failed) closePanelStack(); });
    });
    const takeBack = button("Take back", () => {
        const index = Number(rows.value);
        if (Number.isInteger(index)) send("patch_take_back", { ticket: patchPanel.ticket, index });
    });
    const exportPatch = button("Export .hbp", () => startPatchExport(patchPanel.ticket));
    rows.addEventListener("change", () => {
        const index = Number(rows.value);
        if (Number.isInteger(index)) send("patch_select", { ticket: patchPanel.ticket, index });
    });
    patchPanel = {
        ticket: ++patchTicket, rows, summary, preview, impact, error, go, takeBack, exportPatch,
        documentVersion,
    };
    patchPanel.controls = [summary, rows, preview, impact, error, go, takeBack, exportPatch,
        button("Close", closePatchReview)];
    openPanel("Pending patches", patchPanel.controls);
    send("patch_open", { ticket: patchPanel.ticket });
}

function closePatchReview() {
    patchPanel = null;
    send("patch_hide");
    closePanelStack();
}

function renderPatchReview(review) {
    const panel = patchPanel;
    if (!panel || review?.ticket !== panel.ticket) return;
    if (panel.documentVersion !== documentVersion) {
        closePatchReview();
        return;
    }
    panel.summary.textContent = `${review.total} range(s) · source ${review.source_length} · current ${review.target_length} · delta ${review.length_delta}`;
    panel.rows.replaceChildren(...review.rows.map((range) => new Option(
        `${range.index + 1}: ${range.original_offset}+${range.original_length} → ${range.current_offset}+${range.current_length}`,
        range.index,
    )));
    panel.rows.value = String(review.selected);
    panel.preview.textContent = `Original: ${review.original_preview || "(empty)"}\nCurrent:  ${review.current_preview || "(empty)"}`;
    panel.impact.textContent = review.signature_impact ?? "No recognized signature impact.";
    panel.error.textContent = review.error ?? "";
    panel.go.disabled = panel.takeBack.disabled = panel.exportPatch.disabled =
        review.state !== "ready" || Boolean(review.error) || exporting;
}

function startPatchExport(ticket) {
    if (!activeSession || exporting) return;
    invalidateDownload(false);
    exporting = true;
    exportCanceled = false;
    activeSession.exporting = true;
    activeSession.exportCanceled = false;
    status.textContent = "Preparing portable patch · Esc cancels";
    updateKeys();
    worker.postMessage({ kind: "patch_export", ticket });
}

function offerDownload(blob, name, kind) {
    downloadKind = kind;
    downloadUrl = URL.createObjectURL(blob);
    download.href = downloadUrl;
    download.download = name;
    download.hidden = false;
    download.textContent = kind === "screen" ? "Download screen"
        : kind === "portable-patch" ? "Download portable patch"
        : kind === "annotations" ? "Download annotations"
        : kind === "raw-block" ? "Download raw block" : "Download patched copy";
    status.textContent = kind === "screen" ? "Screen ready to download"
        : kind === "portable-patch" ? "Portable patch ready to download"
        : kind === "annotations" ? "Annotations ready to download"
        : kind === "raw-block" ? "Raw block ready to download" : "Patched copy ready to download";
}

function saveScreen() {
    if (frame && !exporting) {
        pendingEditExit = null;
        const textView = frame.mode === "Text";
        worker.postMessage({
            kind: "screen",
            version: documentVersion,
            body: {
                columns: frame.columns - 1,
                // Screen export takes one scalar per terminal column.
                rows: frame.lines.map((row) => row.slice(1)
                    .map(({ text, columns }) => textView
                        ? String.fromCodePoint(text.codePointAt(0) ?? 0x20) + " ".repeat((columns ?? 1) - 1)
                        : text)
                    .join("")),
            },
        });
    }
}

const browserCommandActions = new Map([
    ["open-file", chooseFile],
    ["download-screen", saveScreen],
    ["assembler", assemble],
    ["integer", chooseInteger],
    ["character", showTextCharacter],
    ["structural", showStructural],
    ["block-transfer", showBlockOperations],
    ["patches", showPatches],
    ["checksum", showChecksum],
    ["code-row", showCodeRow],
    ["file-information", showFileInformation],
    ["strings", showStrings],
    ["extensions", showExtensions],
    ["help", showHelp],
    ["file-set-search", () => showFileSetSearch(false)],
    ["file-set-replace", () => showFileSetSearch(true)],
    ["calculator", showCalculator],
    ["goto", goto],
    ["file-sessions", showFileSessions],
    ["next-session", () => cycleSession(1)],
    ["previous-session", () => cycleSession(-1)],
    ["reload-file", reloadSession],
    ["close-file", closeSession],
]);

function getBrowserActions() {
    const opened = Boolean(frame);
    const liveSession = Boolean(activeSession?.ready && !activeSession.error);
    const busy = operationBusy();
    const available = liveSession && opened && !busy;
    const viewing = available && !frame.editing;
    const editing = available && frame.editing;
    const binary = opened && frame.mode !== "Text";
    const selected = available && frame.block_marked;
    const waiting = !liveSession ? activeSession?.error || "Wait for the editor to become ready."
        : !opened ? "Open a file first." : "Finish or cancel the current operation first.";
    const viewReason = !available ? waiting : "Finish editing or discard changes first.";
    const editReason = !available ? waiting : "Begin editing first.";
    const binaryReason = !available ? waiting : !binary ? "Switch to Hex or Code first." : viewReason;
    const blockReason = !available ? waiting : "Complete a block selection first.";
    const action = (id, label, group, handler, enabled, reason, description = "", shortcut = "", keywords = []) => ({
        id, label, group, handler, enabled: Boolean(enabled), reason: enabled ? "" : reason,
        description, shortcut, keywords,
    });
    const actions = [
        action("file.browse", "Open local file", "File", chooseFile,
            liveSession && !exporting && !frame?.replaying, !liveSession ? waiting : "Finish or cancel the current operation first.",
            "Choose one or more files on this device.", "⌘O / Ctrl+O", ["open", "binary"]),
        action("file.save-copy", "Save a modified copy", "File", startExport,
            available && !frame.member && canPrepareCopy(),
            frame?.member ? "Return to the parent file first." : !available ? waiting : "Stage or save a change first.",
            "Prepare a separate download with the current browser-session bytes.", "⌘S / Ctrl+S", ["download", "export"]),
        action("file.history", "Switch file", "File", showFileSessions,
            liveSession && !busy, waiting, "Browse the files open in this session."),
        action("file.information", "File information", "File", showFileInformation,
            available, waiting, "Show the type of the file and the facts about a program.", "", ["type", "identify", "properties"]),
        action("file.reload", "Reload current file", "File", reloadSession,
            available, waiting, "Reopen the original selected file; pending changes require a decision."),
        action("file.close", "Close file", "File", closeSession,
            available, waiting, "Close the current session; pending changes require a decision."),
        action("view.export-screen", "Export current view", "File", saveScreen,
            available, waiting, "Prepare a text copy of the visible bytes or instructions.", "", ["screen", "text", "save"]),

        action("edit.begin", "Begin editing", "Edit", () => { send("begin"); focusEditor(); },
            viewing && !frame.member && (binary || frame.text.can_edit),
            frame?.member ? "Embedded images are read-only." : viewing ? "Choose an editable Text encoding or switch to Hex." : viewReason,
            "Stage changes in an undoable transaction.", frame?.mode === "Text" ? "Ctrl+E" : "F3"),
        action("edit.text-patch", "Edit ISO-2022-JP text", "Edit", showTextPatch,
            available && !binary && frame.text.can_patch, !available ? waiting : "Select ISO-2022-JP in Text first.",
            "Preview a checked replacement, insertion, or deletion.", "Ctrl+E"),
        action("edit.write-character", "Write character", "Edit", showTextCharacter,
            editing && !binary && frame.text.can_edit, !available ? waiting : "Begin editing in Text first.",
            "Write one character using the selected Text encoding.", "F2"),
        action("edit.undo", "Undo", "Edit", () => send("undo"),
            editing, editReason, "Undo the previous change.", "⌘Z / Ctrl+Z"),
        action("edit.redo", "Redo", "Edit", () => send("redo"),
            editing, editReason, "Restore an undone change.", "⇧⌘Z / Ctrl+Y"),
        action("edit.discard", "Discard changes", "Edit", () => send("discard"),
            editing, editReason, "End this edit transaction and return to the original bytes."),
        action("edit.open-integer", "Edit a numeric value", "Edit", chooseInteger,
            available && canEditInteger(), !available ? waiting : "Begin editing in Hex mode first.",
            "Choose byte bits, word bits, dword bits, or a dword/qword value.", "", ["number", "integer", "bits", "dword", "qword"]),
        action("edit.open-assembly", "Assemble instruction", "Edit", assemble,
            editing && frame.mode === "Decode", !available ? waiting : "Begin editing in Code mode first.",
            "Preview an instruction encoding before applying it."),
        action("edit.nop-instruction", "Replace instruction with NOPs", "Edit", () => send("named", { id: "edit.nop-instruction" }),
            editing && frame.mode === "Decode", !available ? waiting : "Begin editing in Code mode first.",
            "Stage no-operation bytes covering the current instruction."),
        action("edit.toggle-insert", frame?.insert_mode ? "Switch to overwrite" : "Switch to insertion", "Edit",
            () => send("named", { id: "edit.toggle-insert" }), editing && frame.mode !== "Decode",
            !available ? waiting : "Begin editing in Text or Hex first.",
            "Choose whether the next edit inserts new bytes or replaces existing bytes.", "Insert", ["insert", "overwrite"]),
        action("edit.structure", "Insert or remove bytes", "Edit", showStructural,
            available && binary, binaryReason, "Insert bytes, delete a range, or review truncation.", "", ["insert", "delete", "truncate"]),
        action("block.fill", "Fill selected block", "Edit", showBlockFill,
            viewing && binary && selected, blockReason, "Repeat a checked byte pattern over the selected range.", "Alt+F2"),
        action("block.import", "Import block", "Edit", showBlockImport,
            viewing && binary, binaryReason, "Review a local file range before staging it.", "Ctrl+F2"),
        action("block.export", "Download raw block", "File", startRawBlockExport,
            viewing && selected, !viewing ? viewReason : blockReason, "Prepare a separate download of the selected bytes.", "F2"),
        action("block.copy-bytes", "Copy block bytes to the clipboard", "Edit", () => copyBlock(false),
            viewing && selected, !viewing ? viewReason : blockReason,
            "Copy the selected bytes as pairs of hex digits. Hex edit takes them back.", "Ctrl+Insert", ["hex", "clipboard"]),
        action("block.copy-text", "Copy block text to the clipboard", "Edit", () => copyBlock(true),
            viewing && selected, !viewing ? viewReason : blockReason,
            "Copy the characters that Hex shows for the selected bytes.", "Shift+Delete", ["text", "clipboard"]),
        action("block.copy", "Copy selected block", "Edit", () => showBlockTransfer("copy"),
            selected, blockReason, "Choose a destination and Insert or Overwrite placement."),
        action("block.move", "Move selected block", "Edit", () => showBlockTransfer("move"),
            selected, blockReason, "Preview a checked move before applying it."),
        action("block.delete", "Delete selected block", "Edit", () => confirmStructural("Confirm block deletion",
            `Delete ${frame.block_length} bytes at ${frame.block_offset}?`, "block.delete"),
            selected, blockReason, "Review deletion of the completed block selection."),
        action("block.select-all", "Select all bytes", "Edit", () => send("named", { id: "block.select-all" }),
            viewing && binary, binaryReason, "Mark the whole document for block operations."),
        action("block.clear", "Clear block selection", "Edit", () => send("named", { id: "block.clear" }),
            available && binary, binaryReason, "Remove the current block mark without changing bytes."),
        action("crypt.block", "Transform selected block", "Edit", () => showCrypt("block"),
            viewing && binary && selected, blockReason, "Run a bounded Crypt preview over the marked bytes.", "Alt+F3"),
        action("crypt.value", "Transform value at cursor", "Edit", () => showCrypt("value"),
            editing && binary, editReason, "Preview the current Crypt program on one value.", "F7"),
        action("crypt.settings", "Crypt settings", "Edit", () => showCrypt("settings"),
            editing && binary, editReason, "Edit or load a Crypt program and choose width and direction.", "Ctrl+F7"),
        action("patch.review", "Review pending changes", "Edit", showPatches,
            editing && frame.dirty, !editing ? editReason : "Stage a change first.",
            "Inspect changed ranges or export a portable patch.", "", ["patches", "diff", "hbp"]),

        action("search.open", "Find bytes or text", "Navigate", search,
            viewing, viewReason, "Search text, hexadecimal bytes, or instructions.", "⌘F / Ctrl+F", ["search"]),
        action("search.files", "Search selected files", "Navigate", () => showFileSetSearch(false),
            available, waiting,
            "Review open local files, then scan their isolated current session bytes with bounded shared matching.",
            "", ["file set", "multiple files", "batch search"]),
        action("search.replace", "Replace in selected files", "Edit", () => showFileSetSearch(true),
            available, waiting,
            "Review file-set matches and exclusions, apply per-file transactions, and prepare separate patched copies.",
            "", ["file set", "replace", "batch edit"]),
        action("search.return-file-set", "Return to file-set origin", "Navigate", returnFileSetOrigin,
            Boolean(fileSetNavigationOrigin && sessions.includes(fileSetNavigationOrigin)),
            "Navigate from a file-set result first.",
            "Return to the file session and pending edit state active before file-set navigation."),
        action("search.repeat", "Find next match", "Navigate", repeatSearch,
            viewing, viewReason, "Continue the previous search."),
        action("search.count", "Count the matches", "Navigate", countMatches,
            viewing, viewReason, "Count the matches of the previous query in its area without moving."),
        action("search.reverse-direction", "Reverse search direction", "Navigate", reverseSearch,
            viewing, viewReason, "Continue the previous query in the opposite direction."),
        action("search.different-byte", "Find different byte", "Navigate", findDifferentByte,
            viewing, viewReason, "Find the next byte that differs from the cursor byte in the current direction.", "Ctrl+F7", ["other"]),
        action("navigate.open-goto", "Go to offset", "Navigate", goto,
            available, waiting, "Enter a file offset, relative offset, or mapped address.", "", ["goto", "jump", "address"]),
        action("navigate.copy-address", "Copy current address", "Navigate", copyAddress,
            viewing && Boolean(frame.address_copy), !viewing ? viewReason : "No address is available to copy.",
            "Copy the displayed file, mapped, or Base address without leading whitespace.", "$", ["clipboard", "address"]),
        action("navigate.show-addresses", "Addresses of this byte", "Navigate",
            () => send("named", { id: "navigate.show-addresses" }), available, waiting,
            "Show the file offset, the address, the RVA and the section in the status line.", "", ["rva", "section"]),
        action("navigate.first-byte", "Go to first byte", "Navigate", () => navigateBoundary(false),
            available, waiting, "Move to the beginning of the document.", "⌘↑ / Ctrl+Home"),
        action("navigate.last-byte", "Go to last byte", "Navigate", () => navigateBoundary(true),
            available, waiting, "Move to the end of the document; insertion mode permits its end position.", "⌘↓ / Ctrl+End"),
        action("navigate.forward", "Go forward again", "Navigate", () => send("named", { id: "navigate.forward" }),
            viewing, viewReason, "Go to the place that the last return left.", "Alt+Backspace"),
        action("navigate.return", "Return to previous location", "Navigate", () => send("named", { id: "navigate.return" }),
            viewing, viewReason, "Return after a jump, search, or reference navigation."),
        action("analysis.next-reference", "Go to next reference", "Navigate", () => send("named", { id: "analysis.next-reference" }),
            viewing && binary, binaryReason, "Continue the current reference navigation."),
        ...["text", "hex", "decode"].map((mode) => action(`view.mode.${mode}`,
            `Switch to ${mode === "decode" ? "Code" : mode[0].toUpperCase() + mode.slice(1)}`, "View",
            () => { send("mode", { mode }); focusEditor(); }, viewing, viewReason,
            mode === "decode" ? "Disassemble with the selected architecture." : `Inspect the document in ${mode === "hex" ? "hexadecimal" : "text"} form.`)),
        action("bookmark.open", "Bookmarks", "Navigate", showBookmarks,
            available, waiting, "Store and recall positions in the current view."),
        action("annotations.open", "Names and annotations", "Navigate", () => showAnnotations(),
            viewing, viewReason, "Manage annotations, import a sidecar, or download annotations.", "F12", ["bookmarks"]),
        action("annotations.name", "Add a name", "Navigate", () => showAnnotations("name"),
            viewing && binary, binaryReason, "Name the current byte or instruction.", "Alt+F12"),
        action("annotations.comment", "Add a comment", "Navigate", () => showAnnotations("comment"),
            viewing && binary, binaryReason, "Comment at the current byte or instruction.", ";"),
        action("annotations.open-color", "Color a byte range", "Navigate", () => showAnnotations("color"),
            viewing && binary, binaryReason, "Mark the selected block or current byte with a color.", "Alt+M"),
        action("annotations.next-color", "Go to next color mark", "Navigate", () => send("named", { id: "annotations.next-color" }),
            viewing && binary, binaryReason, "Navigate to the next active color range.", "Alt+N"),

        action("analysis.open-header", "Executable headers", "Analyze", showHeader,
            viewing, viewReason, "Inspect format records and choose the decoding architecture.", "", ["profile", "architecture", "sections", "ELF", "PE", "Mach-O"]),
        action("analysis.reference-query", "Find references", "Analyze", showReferenceQuery,
            viewing && binary, binaryReason, "Choose File, Image, Region, or Selection scope and scan stride."),
        action("analysis.branch-targets", "Branch destinations", "Analyze", showBranchTargets,
            viewing && frame.mode === "Decode" && Boolean(frame.branches?.length),
            !viewing ? viewReason : "Choose Code view with a labeled branch first.",
            "Open a checked destination or its separate pointer slot."),
        action("analysis.show-row", "Show the complete row", "Analyze", showCodeRow,
            viewing && frame.mode === "Decode", !viewing ? viewReason : "Choose Code view first.",
            "Read the address, bytes, names and comment of the current row without cuts.", "Ctrl+F8"),
        action("tools.strings", "Find strings", "Analyze", showStrings,
            viewing, viewReason, "Collect encoded strings with bounded filtering and navigation."),
        action("navigate.offset-table", "Inspect pointer values", "Analyze", showOffsetTable,
            viewing && binary, binaryReason, "Compare widths and byte orders before following a pointer.", "", ["offset", "table", "endian"]),
        action("view.open-display-base", "Set display base", "View", showDisplayBase,
            viewing && binary, binaryReason, "Change address presentation without changing file bytes."),
        action("view.toggle-file-offsets", frame?.file_offsets ? "Show mapped addresses" : "Show file offsets", "View",
            () => send("named", { id: "view.toggle-file-offsets" }), viewing && binary, binaryReason,
            "Switch address presentation without moving or changing bytes.", "", ["offsets", "mapped", "addresses"]),
        action("view.toggle-inspector", frame?.inspector_enabled ? "Hide Inspector" : "Show Inspector", "View",
            () => send("toggle_inspector"), available && binary, binaryReason,
            "Show cursor values or a direct branch destination when there is room.", "", ["bytes", "preview", "destination"]),
        action("view.instruction-descriptions", instructionDescriptions ? "Hide instruction descriptions" : "Show instruction descriptions", "View",
            toggleInstructionDescriptions, available && binary, binaryReason),
        action("view.toggle-function-keys", workspaceMode() === "terminal" ? "Hide function keys" : "Show function keys", "View",
            () => document.querySelector("#shell-workspace-mode").click(), ready && !busy, waiting,
            "Show or hide the F1–F12 bar. Menus, hotkeys, and mouse controls stay available."),
        action("view.toggle-palette", document.body.dataset.palette === "modern" ? "Use classic colors" : "Use modern colors", "View",
            () => workbench.usePalette(document.body.dataset.palette === "modern" ? "classic" : "modern"), ready && !busy, waiting,
            "Change colors without changing the document or command bindings."),
        action("view.use-forest-palette", "Use Forest colors", "View",
            () => workbench.usePalette("forest"), ready && !busy && document.body.dataset.palette !== "forest",
            document.body.dataset.palette === "forest" ? "Forest colors are active." : waiting,
            "Use the dark green palette from the Hex and Decode layout study."),
        action("analysis.toggle-reference-alignment", frame?.reference_query?.bytewise ? "Scan references at instruction starts" : "Scan references byte by byte", "Analyze",
            () => send("named", { id: "analysis.toggle-reference-alignment" }), viewing && frame.mode === "Decode",
            !viewing ? viewReason : "Switch to Code mode first.", "Choose the stride for reference scans.", "", ["alignment", "bytewise", "command"]),
        action("repair.pe-checksum", "Review PE checksum", "Analyze", showChecksum,
            available, waiting, "Preview a PE checksum repair before staging it."),

        action("tools.calculator", "Calculator", "Tools", showCalculator,
            available, waiting, "Evaluate 64-bit expressions and read typed values at file offsets."),
        action("text.options", "Text encoding and layout", "Tools", showTextOptions,
            viewing && frame.mode === "Text", !viewing ? viewReason : "Switch to Text mode first.",
            "Choose an encoding, line endings, wrapping, and tab expansion."),
        action("extensions.open", "Local extensions", "Tools", showExtensions,
            viewing, viewReason, "Open the portable extension catalog."),
        action("browser.native-capabilities", "Browser and native capabilities", "Tools", showNativeCapabilities,
            ready && !busy, waiting,
            "Explain local-file support, raw-device limits, and optional original HEM execution.", "", ["device", "disk", "HEM", "DLL"]),
        action("macro.play", "Replay a macro", "Tools", showMacro,
            viewing, viewReason, "Preflight and replay a local portable command recording."),
        action("view.help", "Help and shortcuts", "Tools", showHelp,
            ready, "Wait for the editor to become ready.", "Read the current controls and browser shortcuts."),
        action("advanced.commands", "Advanced commands", "Tools", showCommands,
            available, waiting, "Use command IDs and structured JSON arguments.", "", ["developer", "catalog", "schema"]),
        ...(frame?.extension_commands ?? []).filter((command) => command.main).map((command) => {
            const catalogCommand = { ...command, browser: "extension" };
            const restriction = commandRestriction(catalogCommand);
            const shortcut = contributedCommandShortcut(command);
            const description = command.shortcut && !shortcut
                ? `${command.description} Suggested shortcut ${command.shortcut} conflicts with another extension.`
                : command.description;
            return action(command.id, command.name, "Tools", () => runContributedCommand(command.id),
                !restriction, restriction, description, shortcut, ["extension", "plugin"]);
        }),
    ];
    // The names and words of the shared catalog find an action as in the terminal.
    const shared = new Map(commandCatalog.map((command) => [command.id, [command.name, ...command.terms]]));
    return actions.map((item) => shared.has(item.id)
        ? { ...item, keywords: [...item.keywords, ...shared.get(item.id)] } : item);
}

function executeBrowserAction(id) {
    const action = getBrowserActions().find((candidate) => candidate.id === id);
    if (!popup.hidden || !action?.enabled) {
        status.textContent = !popup.hidden ? "Close the current dialog first."
            : action?.reason || "This action is no longer available.";
        return false;
    }
    pendingEditExit = null;
    action.handler();
    return true;
}

function showActionPalette(group = "All") {
    if (!ready || !popup.hidden) return;
    let panel;
    panel = createActionPalette(getBrowserActions(), {
        group: typeof group === "string" ? group : "All",
        onClose: closePanel,
        onAction: (id) => {
            if (!dialogForm.contains(panel)) return;
            const selected = getBrowserActions().find((action) => action.id === id);
            if (!selected?.enabled) {
                const item = [...panel.querySelectorAll("[data-action-id]")].find((node) => node.dataset.actionId === id);
                if (item) {
                    item.disabled = true;
                    item.title = selected?.reason ?? "This action is no longer available.";
                    let reason = item.querySelector(".action-unavailable");
                    if (!reason) {
                        reason = document.createElement("span");
                        reason.className = "action-unavailable";
                        (item.querySelector(".action-copy") ?? item).append(reason);
                    }
                    reason.textContent = item.title;
                }
                return;
            }
            closePanel();
            executeBrowserAction(id);
        },
    });
    const footer = panel.querySelector(".action-footer");
    footer.dataset.dialogActions = "";
    openPanel("Commands", [panel, footer]);
    dialogForm.onsubmit = (event) => event.preventDefault();
}

// These catalog entries open the same local actions as the palette. Some
// native commands share a single browser chooser for the entire family.
const catalogActions = new Map([
    ["macro", "macro.play"],
    ["search", "search.open"],
    ["repeat-search", "search.repeat"],
    ["reverse-search", "search.reverse-direction"],
    ["different-byte-search", "search.different-byte"],
    ["analysis", "analysis.open-header"],
    ["text-options", "text.options"],
    ["copy-address", "navigate.copy-address"],
    ["addresses", "navigate.show-addresses"],
    ["offset-table", "navigate.offset-table"],
    ["display-base", "view.open-display-base"],
    ["block-import", "block.import"],
    ["block-export", "block.export"],
    ["download-copy", "file.save-copy"],
]);

function commandRestriction(command) {
    if (command.browser === "unsupported") return command.reason;
    if (command.browser === "extension") return command.unavailable ?? "";
    const actionId = catalogActions.get(command.browser);
    if (actionId) {
        const action = getBrowserActions().find((item) => item.id === actionId);
        return action?.reason ?? "This action is no longer available.";
    }
    if (command.browser === "assembler" && (!frame.editing || frame.mode !== "Decode")) {
        return "The assembler requires Decode edit mode.";
    }
    if (command.browser === "integer" && !canEditInteger()) return "Enter Hex edit mode first.";
    if (command.browser === "character" && (!frame.editing || frame.mode !== "Text" || !frame.text.can_edit)) {
        return "Begin editing in Text first.";
    }
    if (command.id === "edit.begin" && frame.mode === "Text" && !frame.text.can_edit) {
        return "Choose an editable Text encoding or switch to Hex.";
    }
    if (command.id === "analysis.instruction-relocations" && frame.instruction_relocations_unavailable) {
        return frame.instruction_relocations_unavailable;
    }
    if (command.browser === "structural" && frame.mode === "Text") return "Use Hex or Decode mode.";
    if (command.browser === "block-transfer" && !frame.block_marked) return "Complete the marked block first.";
    if (command.browser === "patches" && (!frame.editing || !frame.dirty)) return "Stage an edit first.";
    if (command.browser === "checksum" && (frame.searching || frame.replaying || exporting)) {
        return "Finish the active operation first.";
    }
    if (command.browser === "strings" && (frame.editing || frame.searching || frame.replaying || exporting)) {
        return "Finish the active edit or operation first.";
    }
    if (command.browser === "extensions" && frame.editing) return "Leave edit mode before opening Extensions.";
    if (command.browser === "annotations" && frame.editing) return "Leave edit mode before opening annotations.";
    if (command.browser === "crypt") {
        const kind = cryptKind(command.id);
        if (frame.mode === "Text") return "Switch to Hex or Code first.";
        if (kind === "block" && (frame.editing || !frame.block_marked)) return "Mark a block in view mode.";
        if (kind !== "block" && !frame.editing) return "Begin editing first.";
    }
    if (["next-session", "previous-session"].includes(command.browser)
        && sessions.filter((session) => session.file).length < 2) return "Open another local file first.";
    if (["reload-file", "close-file"].includes(command.browser) && !activeSession?.file) {
        return "Open a local file first.";
    }
    return "";
}

function currentCommandCatalog() {
    const contributed = (frame?.extension_commands ?? []).map((command) => ({
        ...command,
        browser: "extension",
    }));
    return [...commandCatalog, ...contributed]
        .sort((left, right) => left.id.localeCompare(right.id));
}

function contributedCommandShortcut(command) {
    if (!command.shortcut) return "";
    const owners = (frame?.extension_commands ?? [])
        .filter((candidate) => candidate.shortcut === command.shortcut);
    return owners.length === 1 ? command.shortcut : "";
}

function extensionShortcutMatches(shortcut, event) {
    const parts = shortcut.split("+");
    const code = parts.pop();
    const modifiers = new Set(parts);
    if (event.shiftKey !== modifiers.has("Shift")
        || event.ctrlKey !== modifiers.has("Ctrl")
        || event.altKey !== modifiers.has("Alt")
        || event.metaKey) return false;
    if (/^F(?:[1-9]|1[0-2])$/.test(code)) return event.key === code;
    return [...code].length === 1 && event.key.toLowerCase() === code.toLowerCase();
}

function runContributedShortcut(event) {
    // Plain typing and function keys belong to the editor. Function keys and
    // browser/OS-reserved chords have already been handled before this call.
    if ((!event.altKey && !event.ctrlKey) || !frame || operationBusy()) return false;
    const commands = (frame.extension_commands ?? [])
        .filter((command) => command.shortcut && extensionShortcutMatches(command.shortcut, event));
    if (!commands.length) return false;
    if (commands.length !== 1) {
        status.textContent = "Extension shortcut conflict; use Advanced commands.";
        return true;
    }
    runContributedCommand(commands[0].id);
    return true;
}

async function runContributedCommand(id) {
    const command = frame?.extension_commands?.find((candidate) => candidate.id === id);
    if (!command) {
        status.textContent = "Extension command is no longer registered.";
        return false;
    }
    const restriction = commandRestriction({ ...command, browser: "extension" });
    if (restriction) {
        status.textContent = restriction;
        return false;
    }
    const extension = frame.extensions[command.extension];
    if (!extension) {
        status.textContent = "Extension command is no longer registered.";
        return false;
    }
    closePanelStack();
    if (command.asks) {
        showExtensionArguments(extension, command.extension, command.id);
    } else {
        await runExtension(extension, command.extension, [], command.id);
    }
    return true;
}

// The steps of a worked example. They only explain, and nothing runs them.
function commandExampleLines(example) {
    if (!example) return [];
    return [
        `Example: ${example.task}`,
        `Before: ${example.needs}`,
        ...example.steps.map((step, index) =>
            `${index + 1}. ${step.id}${step.arguments ? ` ${JSON.stringify(step.arguments)}` : ""}`),
    ];
}

function showCommands() {
    if (!frame || frame.searching || exporting) return;
    const commands = currentCommandCatalog();
    const selector = document.createElement("select");
    const commandLabel = document.createElement("label");
    commandLabel.append("Command", selector);
    const placeholder = document.createElement("option");
    placeholder.textContent = "Select a command";
    placeholder.value = "";
    placeholder.disabled = true;
    placeholder.selected = true;
    selector.append(placeholder);
    for (const command of commands) {
        const item = document.createElement("option");
        item.value = command.id;
        item.textContent = `${command.id} (${command.name})`;
        selector.append(item);
    }

    const description = document.createElement("div");
    const argumentInfo = document.createElement("div");
    const example = document.createElement("div");
    example.id = "command-example";
    const argumentsInput = input("Arguments (JSON)", "{}");
    argumentsInput.field.maxLength = 8192;
    const note = document.createElement("div");
    note.setAttribute("role", "alert");
    bindDataOnlyPaste(argumentsInput.field, note, {
        validate: (_pasted, value) => {
            try {
                const parsed = JSON.parse(value);
                return parsed && typeof parsed === "object" && !Array.isArray(parsed);
            } catch {
                return false;
            }
        },
    });
    const run = button("Run", null, "submit");
    run.disabled = true;
    argumentsInput.wrapper.hidden = true;
    let selected;
    const version = documentVersion;

    selector.addEventListener("change", () => {
        selected = commands.find((command) => command.id === selector.value);
        const restriction = commandRestriction(selected);
        description.textContent = selected.description;
        const describedArguments = selected.browser === "character" ? [] : selected.arguments;
        argumentInfo.replaceChildren(...describedArguments.map((argument) => {
            const line = document.createElement("div");
            line.textContent = [
                argument.name,
                argument.kind,
                argument.required ? "" : "(optional)",
                argument.choices?.join(", "),
            ].filter(Boolean).join(" ");
            return line;
        }));
        example.replaceChildren(...commandExampleLines(selected.example).map((text) => {
            const line = document.createElement("div");
            line.textContent = text;
            return line;
        }));
        const acceptsArguments = ["editor", "annotations"].includes(selected.browser) && selected.arguments.length > 0;
        argumentsInput.wrapper.hidden = !acceptsArguments;
        argumentsInput.field.value = selected.id === "annotations.open-text" ? '{"kind":"name"}' : "{}";
        note.textContent = restriction;
        note.hidden = !restriction;
        run.disabled = Boolean(restriction);
    });
    openPanel("Advanced commands", [commandLabel, description, argumentInfo, example, argumentsInput.wrapper,
        note, run, button("Esc", closePanel)]);
    selector.focus();

    dialogForm.onsubmit = async (event) => {
        event.preventDefault();
        if (!selected || run.disabled || version !== documentVersion || !frame || frame.searching || exporting) return;
        const restriction = commandRestriction(selected);
        if (restriction) {
            note.textContent = restriction;
            note.hidden = false;
            return;
        }
        if (selected.browser === "extension") {
            await runContributedCommand(selected.id);
        } else if (["editor", "annotations"].includes(selected.browser)) {
            const command = selected;
            let args = {};
            if (!argumentsInput.wrapper.hidden) {
                try {
                    args = JSON.parse(argumentsInput.field.value, (_key, value) => {
                        if (typeof value === "number" && !Number.isSafeInteger(value)) {
                            throw new RangeError("Use strings for command integers outside JavaScript's safe range.");
                        }
                        return value;
                    });
                    if (!args || typeof args !== "object" || Array.isArray(args)) throw new Error();
                } catch (error) {
                    note.textContent = error instanceof RangeError
                        ? error.message : "Enter arguments as a JSON object.";
                    note.hidden = false;
                    return;
                }
            }
            run.disabled = true;
            const next = await send("named", { id: selected.id, arguments: args });
            if (!dialogForm.contains(selector)) return;
            run.disabled = false;
            if (next?.request_failed) {
                note.textContent = next.status;
                note.hidden = false;
                argumentsInput.field.focus();
                return;
            }
            closePanelStack({ keepAnnotations: command.browser === "annotations" });
            if (command.browser === "annotations" && next?.annotations) {
                if (command.id === "annotations.open") showAnnotationList(next.annotations);
                else showAnnotationEditor(command.id === "annotations.open-color" ? "color" : args.kind);
            }
        } else if (selected.browser === "analysis" && selected.id !== "analysis.open-header") {
            // Profile choices must stay accessible even with an active format reader.
            closePanelStack();
            showAnalysis();
        } else if (catalogActions.has(selected.browser)) {
            const id = catalogActions.get(selected.browser);
            closePanelStack();
            executeBrowserAction(id);
        } else {
            const action = browserCommandActions.get(selected.browser);
            if (action) {
                closePanelStack();
                action();
            } else if (selected.browser === "crypt") {
                closePanelStack();
                showCrypt(cryptKind(selected.id));
            }
        }
    };
}

function showMacro() {
    if (!frame || frame.editing || frame.searching || frame.replaying || exporting) return;
    const selectedFile = document.createElement("input");
    selectedFile.type = "file";
    selectedFile.accept = ".json,application/json";
    const label = document.createElement("label");
    label.append("Local macro", selectedFile);
    const play = button("Play", null, "submit");
    play.disabled = true;
    selectedFile.addEventListener("change", () => {
        play.disabled = selectedFile.files.length === 0;
    });
    const version = documentVersion;
    openPanel("Play macro", [label, play, button("Esc", closePanel)]);
    dialogForm.onsubmit = (event) => {
        event.preventDefault();
        const file = selectedFile.files[0];
        if (!file || version !== documentVersion || frame.editing || frame.searching ||
            frame.replaying || exporting) return;
        closePanelStack();
        invalidateDownload();
        worker.postMessage({ kind: "macro", file });
    };
}

function showNativeCapabilities() {
    const summary = document.createElement("div");
    summary.className = "context-help";
    for (const [name, state, detail] of [
        ["Local regular files", "Available", "Open one or more files with the browser picker. Bytes stay on this device."],
        ["Reviewed file sets", "Available", "Search explicitly selected open files, review matches and exclusions, and export separate patched copies. Original File objects stay unchanged."],
        ["Portable extensions", "Limited", "Load one .hxe file for a built-in operation, key map, or WebAssembly plugin with findings, views, formats, commands, and resident views. The browser runs no other programs."],
        ["Raw disks and devices", "Unavailable", "Browser security does not expose native raw-device handles. Use a native hiewbie build when an OS adapter becomes available."],
    ]) {
        const row = document.createElement("p");
        const heading = document.createElement("strong");
        heading.textContent = `${name}: ${state}. `;
        row.append(heading, detail);
        summary.append(row);
    }
    const hem = document.createElement("p");
    function refreshHem() {
        const heading = document.createElement("strong");
        heading.textContent = hemUnavailableReason ? "Original HEM DLLs: Unavailable. " : "Original HEM DLLs: Limited. ";
        hem.replaceChildren(heading, hemUnavailableReason || "Run a validated x86 HEM module in a dedicated restricted worker. Exact artifacts with browser replay evidence are qualified; others run as best effort without a parity claim. The worker has no browser filesystem, network, process, device, console, GUI, audio, or timer authority beyond the copied HiewGate requests.");
    }
    refreshHem();
    summary.append(hem);
    openPanel("Browser and native capabilities", [
        summary,
        button("Open local files", () => {
            closePanelStack();
            chooseFile();
        }),
        button("Portable extensions", () => {
            closePanelStack();
            showExtensions();
        }),
        button("Esc", closePanelStack),
    ]);
    dialogState.refreshHem = refreshHem;
}

// Dialog titles and views with a page of the documentation. The names are those
// of docs/site/src/data/topics.json; other states open the guide index.
const documentationTopics = {
    "no document": "start", Text: "keys", Hex: "keys", Decode: "keys",
    "Text edit": "saving", "Hex edit": "saving", "Decode edit": "saving", "Pending patches": "saving",
    Search: "search", "active search": "search", Strings: "search",
    "Block transfer": "blocks", "Fill block": "blocks", "Import block": "blocks",
    "Copy block": "blocks", "Move block": "blocks",
    "Text presentation": "encodings", Calculator: "calculator", "Calculator [checked i64]": "calculator",
    "Names and annotations": "names", Name: "names", Comment: "names", "Mark color": "names",
    "Play macro": "macros", Extensions: "plugins",
};

function documentationTopic(state) {
    // The rest of such a title is the name of the extension.
    if (/^(Extensions|Help) · /.test(state)) return "plugins";
    return Object.hasOwn(documentationTopics, state) ? documentationTopics[state] : "";
}

function documentationAddress(topic) {
    // The name follows #, so no request contains it.
    return `https://docs.hiewbie.com/go/${topic && `#${topic}`}`;
}

function documentationLink(state) {
    const link = document.createElement("a");
    link.className = "documentation-topic";
    link.href = documentationAddress(documentationTopic(state));
    link.target = "_blank";
    link.rel = "noopener";
    link.textContent = "Read about this in the documentation (opens in a new tab)";
    return link;
}

function showHelp() {
    const descriptions = [
        "The File, Edit, View, Navigate, Analyze, and Tools menus expose the application actions. Commands searches the same actions by name.",
        "Right-click a byte, address, or instruction for relevant actions. Opening or closing that menu leaves the cursor, selected block, and pending edits unchanged.",
        "The function-key switch only shows or hides the F1–F12 bar. Hotkeys, menus, and mouse controls work with either setting.",
        "Escape first closes a menu or dialog, or cancels an active operation. In the editor, Esc matches the native command and immediately discards the current edit transaction. When an action button has focus, any arrow key cycles through the enabled dialog actions.",
        "Drag across Hex bytes to select a block. Alt+F2 fills a marked block; Ctrl+F2 reviews a local file range for import.",
        "F2 downloads a raw block in Hex or Decode view. Formatted printing and user XLT output tables use the native terminal editor.",
        "The browser opens regular files through its local picker. Raw devices need native integrations. An opt-in package runs original HEM modules in a restricted worker.",
        "Cmd+K searches Commands. Ctrl+K opens Calculator. Cmd/Ctrl+O opens files, Cmd/Ctrl+F searches, and Cmd/Ctrl+S prepares a modified copy.",
        "Cmd/Ctrl+Z undoes; Shift+Cmd/Ctrl+Z or Ctrl+Y redoes. Text fields keep their own native editing shortcuts.",
        "Cmd+Up/Down and Ctrl+Home/End navigate to the document boundaries.",
        "Browser tab, window, history, reload, and source shortcuts retain their browser actions. Use the menus when the browser or operating system reserves a chord.",
        "Edit > Edit a numeric value opens numeric editors in Hex edit.",
        "F9 Files · Open a local file",
        "F4 Mode · Text, Hex, Decode",
        "F5 Goto · File offset, relative offset or mapped address. $ enters the last Calculator result",
        "$ in a document view copies the current displayed address; $ in assembly uses the current instruction address.",
        "F6 in Hex or Decode · Find references. Ctrl+F6 continues.",
        "Shift+F8 in DOS or PE Decode · Show relocation records for the current instruction.",
        "Shift+F6 moves a completed block. Without a block it opens Reference query; Commands offers both actions by name.",
        "F7 Search · Text, hexadecimal bytes, or instructions",
        "In Search, F2 switches direction and F4 switches between File and Block. Esc keeps both settings for repeat.",
        "F3 toggles case where supported. F5 GoLast restores the last valid pattern hit. F6 selects even, odd or both offsets for UTF-16 in Text, and UTF-8 or UTF-16 for text typed in Hex or Decode.",
        "Shift+F7 repeats the previous search. The Search dialog also offers Repeat previous search.",
        "Ctrl+F7 Other in view mode finds a different byte in the current direction. Navigate > Find different byte also opens this action.",
        "Alt+F3 CryBlk previews a marked block. In edit mode, F7 Crypt runs at the cursor and Ctrl+F7 CrySet configures the program.",
        "F11 Hem · Portable extensions. Press * at each block endpoint in Hex or Decode. In the opt-in package, the restricted x86 worker accepts HEM modules up to 16 MiB and document snapshots up to 4 MiB.",
        "F12 Names manages names, comments, color marks and annotation sidecars. Ctrl+F11/F12 switches retained files.",
        "F3 Edit · F9 saves changes in the browser session · Esc discards the edit transaction and leaves edit mode · use Download copy before closing",
        "In Hex edit, Tab switches byte entry columns.",
        "In Text, Ctrl+E begins editing with the selected encoding. Type a character or use Edit > Write character. Insert switches between insertion and overwrite.",
        "With ISO-2022-JP, Ctrl+E opens a checked edit. Preview the source range and replacement bytes before applying.",
        "In Decode, a branch label follows the target and 0 returns.",
        "In Decode, Shift+branch label opens its checked pointer slot. Ctrl+B lists both actions.",
        "Ctrl+O opens one or more files. File > Switch file lists sessions; Ctrl+F11/F12 cycles them.",
        "Ctrl+S prepares a patched copy.",
        "Alt+P prepares a screen download.",
        "The function bar also works with Tab, Enter, and Space; held modifiers show their contextual bindings.",
        "Downloads create a separate copy. The input stays local.",
        "Text presentation supports CP437, CP866, UTF-8, UTF-16, line feeds, tabs, wrapping, and horizontal scrolling.",
        "Alt+= or Ctrl+K opens Calculator. Expressions use the shared 64-bit evaluator and can read :le/:be values or #b/#w/#d/#q big-endian values at file offsets.",
        "Alt+K opens a bounded PE CheckSum review from view or edit mode.",
        "Alt+F6 or Analyze > Find strings opens bounded Strings collection for File, Selection, or Image scopes. F5 Goto opens a checked address and Backspace returns to the list.",
    ];
    const list = document.createElement("div");
    const context = document.createElement("div");
    context.className = "context-help";
    const state = !popup.hidden ? dialogTitle.textContent
        : frame?.editing ? `${frame.mode} edit` : frame?.searching ? "active search" : frame?.mode ?? "no document";
    const heading = document.createElement("strong");
    heading.textContent = `Current context: ${state}`;
    context.append(heading);
    const prefix = { normal: "", shift: "Shift+", ctrl: "Ctrl+", alt: "Alt+", meta: "Cmd+", mixed: "Modified+" }[physicalKeyLayer];
    for (const [index, [label, action, detail]] of keySlots().entries()) {
        if (!label) continue;
        const line = document.createElement("div");
        line.textContent = `${prefix}F${index + 1} ${label} — ${detail || (action ? "available" : "unavailable in this context")}`;
        context.append(line);
    }
    if (!popup.hidden) {
        const back = document.createElement("div");
        back.textContent = `Esc returns to ${state}.`;
        context.append(back);
    }
    for (const description of descriptions) {
        const line = document.createElement("div");
        line.textContent = description;
        list.append(line);
    }
    const capture = button("Save screen", () => {
        closePanel();
        saveScreen();
    });
    capture.disabled = !frame || exporting;
    const actions = button("Commands", () => { closePanel(); showActionPalette(); });
    actions.disabled = !ready || !popup.hidden || operationBusy();
    const commands = button("Advanced commands", showCommands);
    commands.disabled = !frame || frame.searching || frame.replaying || exporting;
    const macro = button("Play macro", showMacro);
    macro.disabled = !frame || frame.editing || frame.searching || frame.replaying || exporting;
    const numeric = button("Numeric edit", chooseInteger);
    numeric.disabled = !canEditInteger();
    const calculator = button("Calculator", showCalculator);
    calculator.disabled = !frame || frame.searching || frame.replaying || exporting;
    const bookmarks = button("Bookmarks", showBookmarks);
    bookmarks.disabled = !frame || frame.searching || frame.replaying || exporting;
    const references = button("Reference query", showReferenceQuery);
    references.disabled = !frame || frame.editing || frame.mode === "Text" || frame.searching
        || frame.replaying || exporting;
    const branches = button("Decode destinations", showBranchTargets);
    branches.disabled = !frame || frame.mode !== "Decode" || frame.editing || frame.searching
        || frame.replaying || exporting || !frame.branches?.length;
    const strings = button("Strings", showStrings);
    strings.disabled = !frame || frame.editing || frame.searching || frame.replaying || exporting;
    openPanel("Help", [
        context, documentationLink(state), list, actions, capture, commands, calculator, bookmarks, references, branches, strings, macro, numeric,
        button("Esc", closePanel),
    ]);
}

function canPrepareCopy() {
    // Undo or Redo can restore changes before its frame reaches the UI.
    // The worker processes export after the edit and checks the actual bytes.
    return hasSessionChanges() || (frame?.editing && activeSession.callbacks.has(activeSession.lastEditRequest));
}

function startExport() {
    if (!activeSession?.ready || activeSession.error || !frame || frame.member || !canPrepareCopy()
        || frame.replaying || exporting) return;
    pendingEditExit = null;
    invalidateDownload(false);
    exporting = true;
    exportCanceled = false;
    activeSession.exporting = true;
    activeSession.exportCanceled = false;
    status.textContent = "Preparing a patched copy · Esc cancels";
    updateKeys();
    worker.postMessage({ kind: "export" });
}

function saveBrowserSession() {
    const queuedHexEdit = frame && frame.mode !== "Text" && (frame.editing || activeSession?.hexEditStart)
        && activeSession?.callbacks.size;
    if (!activeSession?.ready || activeSession.error || !frame || (!(frame.editing && frame.dirty) && !queuedHexEdit)
        || frame.replaying || exporting) return;
    pendingEditExit = null;
    invalidateDownload(false);
    exporting = true;
    exportCanceled = false;
    activeSession.exporting = true;
    activeSession.exportCanceled = false;
    status.textContent = "Saving changes in this browser session · Esc cancels";
    updateKeys();
    worker.postMessage({ kind: "commit", afterHexEditStart: activeSession.hexEditStart?.requestId });
}

function cancelOperation() {
    if (textPatchPanel && dialogForm.contains(textPatchPanel.offset)) {
        closePanel();
        return;
    }
    if (exporting) {
        exportCanceled = true;
        activeSession.exportCanceled = true;
    }
    worker.postMessage({ kind: "cancel" });
}

function functionSlots(layer = "normal") {
    const slots = Array.from({ length: 12 }, () => ["", false]);
    const put = (number, label, action) => { slots[number - 1] = [label, action || false]; };
    if (layer === "ctrl") {
        // A background job belongs to its file worker. Switching sessions
        // remains guarded by switchSession and must not cancel that worker.
        const multiple = sessions.filter((session) => session.file).length > 1;
        put(11, "PrvFil", multiple && (() => cycleSession(-1)));
        put(12, "NxtFil", multiple && (() => cycleSession(1)));
    }
    if (operationBusy()) {
        if (layer === "normal") put(10, "Cancel", cancelOperation);
        return slots;
    }
    const opened = Boolean(frame);
    const editing = opened && frame.editing;
    const viewing = opened && !editing;
    const text = opened && frame.mode === "Text";
    const code = opened && frame.mode === "Decode";
    const binary = opened && !text;
    const block = binary && frame.block_marked;
    const deleteBlock = () => confirmStructural("Confirm block deletion",
        `Delete ${frame.block_length} bytes at ${frame.block_offset}?`, "block.delete");
    if (layer === "normal") {
        put(1, "Help", ready && showHelp);
        if (editing) {
            if (text && frame.text.can_patch) put(2, "Patch", showTextPatch);
            else put(2, text ? "Char" : code ? "Asm" : "", text ? showTextCharacter : code && assemble);
            put(3, "Undo", () => send(text ? "undo" : "begin"));
            put(4, "Byte", binary && !code && (() => openInteger("byte-bits")));
            put(5, "Word", binary && !code && (() => openInteger("word-bits")));
            put(6, "Dword", binary && !code && (() => openInteger("dword-bits")));
            put(7, "Crypt", binary && (() => showCrypt("value")));
            put(8, "Xor", false);
            put(9, "Update", saveBrowserSession);
            put(10, "Trunc", binary && (() => confirmStructural("Confirm truncate",
                `Set the document length to cursor ${frame.cursor}?`, "edit.truncate")));
        } else {
            put(2, text ? (frame.text.wrap ? "Unwrap" : "Wrap") : "PutBlk", opened && (text ? toggleTextWrap : block && startRawBlockExport));
            put(3, text ? "" : "Edit", binary && (() => send("begin")));
            put(4, "Mode", opened && selectMode);
            put(5, "Goto", opened && goto);
            put(6, text ? "LnFeed" : code ? "Refer" : "DatRef", opened && (text ? showTextOptions : (() => {
                focusEditor();
                send("named", { id: "analysis.find-references" });
            })));
            put(7, "Search", opened && search);
            put(8, text ? "Table" : "Header", opened && (text ? showTextOptions : showHeader));
            put(9, "Files", ready && showFileSessions);
            put(10, "Quit", false);
        }
        put(11, "Hem", viewing && showExtensions);
        if (!text) put(12, "Names", viewing && (() => showAnnotations()));
    } else if (layer === "shift") {
        put(1, "Profil", viewing && showAnalysis);
        put(2, "DelBlk", block && deleteBlock);
        put(3, "Insert", binary && showStructural);
        put(4, "PrtBlk", false);
        put(5, "CpyBlk", block && (() => showBlockTransfer("copy")));
        // A completed block retains the native Move binding. The browser's
        // reference chooser remains available by name and without a block.
        put(6, block ? "MovBlk" : "RefQry", block ? (() => showBlockTransfer("move"))
            : viewing && binary && showReferenceQuery);
        put(7, "NextSr", viewing && repeatSearch);
        if (viewing && code && !frame.instruction_relocations_unavailable) {
            put(8, "Reloc", () => send("named", { id: "analysis.instruction-relocations" }));
        }
        put(9, "OffTbl", viewing && binary && showOffsetTable);
        if (!code && !text) put(12, "AddNam", viewing && (() => showAnnotations("name")));
    } else if (layer === "ctrl") {
        put(1, "OpSize", false);
        put(2, "GetBlk", viewing && binary && showBlockImport);
        put(4, "ReRead", viewing && reloadSession);
        put(5, "Base", viewing && binary && showDisplayBase);
        put(6, text ? (frame.text.tabs ? "TabOff" : "TabOn") : "NextRf", viewing && (text ? (() => send("text_options", {
            encoding: frame.text.encoding, line_feed: frame.text.line_feed,
            wrap: frame.text.wrap, tabs: !frame.text.tabs,
        })) : (() => send("named", { id: "analysis.next-reference" }))));
        put(7, editing ? "CrySet" : "Other", editing
            ? binary && (() => showCrypt("settings")) : viewing && findDifferentByte);
        put(8, code && viewing ? "Row" : "Encode", viewing && (code ? showCodeRow : text && showTextOptions));
        put(9, "FilArg", ready && showFileSessions);
    } else if (layer === "alt") {
        put(1, "Global", viewing && binary && (() => send("named", { id: "view.toggle-file-offsets" })));
        put(2, editing && code ? "NOPs" : "FilBlk", editing && code
            ? (() => send("named", { id: "edit.nop-instruction" })) : viewing && block && showBlockFill);
        put(3, editing && !code ? "Dword" : "CryBlk", editing && !code
            ? (() => openInteger("dword-value")) : viewing && block && (() => showCrypt("block")));
        put(4, editing && !code ? "Qword" : "ReLoad", editing && !code
            ? (() => openInteger("qword-value")) : viewing && reloadSession);
        put(6, "String", viewing && showStrings);
        put(7, "Direct", viewing && reverseSearch);
        // HIEW 8.63 names the scan step that Alt+F9 selects next.
        put(9, frame.reference_query?.bytewise ? "Comand" : "1byte",
            viewing && code && (() => send("named", { id: "analysis.toggle-reference-alignment" })));
        put(10, "Leave", viewing && closeSession);
        if (!text) put(12, "AddNam", viewing && (() => showAnnotations("name")));
    }
    return slots;
}

dialogForm.addEventListener("focusin", () => {
    if (cryptPanel && dialogForm.contains(cryptPanel.source)) updateKeys(false);
});

function keySlots(layer = physicalKeyLayer) {
    if (popup.hidden) return functionSlots(layer);
    // The modal owns the keyboard. Its background bar is inert, but still
    // visible. Help and the bar must describe the same controls as keydown.
    const slots = Array.from({ length: 12 }, () => ["", false]);
    if (dialogDismissConfirmation || dialogTitle.textContent === "Help"
        || (openAlertPanel && dialogForm.contains(openAlertPanel.message))) return slots;
    const bind = (number, label, control, value) => {
        slots[number - 1] = [label, !control.disabled, control.disabled ? control.title : value];
    };
    if (extensionResultsPanel && !panelStack.length) {
        for (const control of dialogForm.querySelectorAll("[data-extension-key]")) {
            const key = control.dataset.extensionKey;
            const fn = key.match(/F([1-9]|1[0-2])$/);
            if (fn && extensionAction(layer, fn[0]) === control) {
                const number = Number(fn[1]);
                bind(number, control.textContent.slice(key.length + 1), control);
            }
        }
    }
    if (layer !== "normal") return slots;
    if (extensionScreenPanel && !panelStack.length) {
        const { data } = extensionScreenPanel;
        if (data.alert || data.prompt || data.review) return slots;
        for (const { slot, label, description, available } of data.keys) slots[slot - 1] = [label, available, description];
    }
    if (!slots[0][0]) slots[0] = ["Help", true];
    const prompt = dialogState?.search;
    if (prompt) {
        bind(2, "Direct", prompt.F2, prompt.F2.checked ? "Backward" : "Forward");
        bind(3, "Case", prompt.F3, prompt.F3.checked ? prompt.F3.parentElement.textContent : "Exact case");
        bind(4, "Area", prompt.F4, prompt.F4.checked ? "Block" : "File");
        bind(5, "GoLast", prompt.F5);
        if (prompt.F6) bind(6, prompt.F6.textContent, prompt.F6);
        bind(11, "Count", prompt.F11);
    } else if (popup.classList.contains("mode")) {
        // F1 opens Help before the mode chooser handles the remaining keys.
        for (const [index, control] of modes.entries()) {
            if (index && index < 3) bind(index + 1, control.textContent, control);
        }
    } else if (integerPanel && dialogForm.contains(integerPanel.apply)) {
        bind(9, "Apply", integerPanel.apply);
    } else if (stringsPanel && !panelStack.length) {
        bind(5, "Goto", stringsPanel.gotoAddress);
    } else if (cryptPanel && dialogForm.contains(cryptPanel.source)) {
        if (cryptPanel.state === "draft") {
            bind(2, "Width", cryptPanel.width);
            bind(3, "Direct", cryptPanel.direction);
            bind(4, "Clear", cryptPanel.clear);
            bind(5, "Reset", cryptPanel.reset);
            bind(7, cryptPanel.run.textContent, cryptPanel.run);
            bind(9, "Store", cryptPanel.store);
            bind(10, "Load", cryptPanel.load);
            if (!textControl(document.activeElement)) bind(11, "Trace", cryptPanel.trace);
        } else if (cryptPanel.state === "ready") {
            bind(9, "Export", cryptPanel.exportPreview);
        }
    } else if (extensionResultsPanel && !panelStack.length) {
        const output = dialogForm.querySelector(".extension-output");
        if (output && !slots[1][0]) bind(2, "Save", output);
        if (!slots[7][0] && !extensionResultsPanel.reviewing
            && extensionOpensFormat(frame?.extension_results?.name)) slots[7] = ["Header", true];
    }
    const toggle = dialogForm.querySelector("[data-hem-dual-toggle]");
    if (toggle) bind(2, toggle.textContent.slice(3), toggle);
    return slots;
}

function updateKeys(syncWorkbench = true) {
    extensionMenu.disabled = !frame || frame.editing || operationBusy();
    const prefix = { normal: "", shift: "Shift+", ctrl: "Ctrl+", alt: "Alt+", meta: "Cmd+", mixed: "Modified+" }[physicalKeyLayer];
    keys.dataset.layer = physicalKeyLayer;
    keySlots().forEach(([label, action, detail], index) => {
        const node = keys.children[index];
        node.lastChild.textContent = label;
        node.disabled = !action;
        const caption = `${prefix}F${index + 1} ${label}`;
        node.setAttribute("aria-label", caption);
        const explanation = detail || (action ? "" : "Unavailable in the current context.");
        node.title = explanation ? caption + " — " + explanation : caption;
    });
    if (!frame && ready && !activeSession?.file && status.textContent.includes("Choose a local binary")) {
        status.textContent = emptyStatus();
    }
    if (syncWorkbench) updateWorkbench();
}

for (let index = 0; index < 12; index++) {
    const node = button("", (event) => {
        if (!popup.hidden) return;
        const deliveredLayer = keyLayer(event);
        const layer = deliveredLayer === "normal" ? physicalKeyLayer : deliveredLayer;
        const action = functionSlots(layer)[index][1];
        if (action) action();
    });
    const number = document.createElement("span");
    number.className = "number";
    number.textContent = String(index + 1);
    node.append(number, document.createElement("span"));
    keys.append(node);
}

extensionMenu.addEventListener("click", showExtensions);

function contextTarget(event, keyboard) {
    if (keyboard) {
        const offset = Number.parseInt(frame.cursor, 16);
        if (!Number.isSafeInteger(offset)) return null;
        const column = frame.editing && frame.mode === "Hex"
            ? frame.ascii_input ? "ascii" : frame.low_nibble ? "low" : "high"
            : frame.editing && frame.mode === "Decode" ? frame.low_nibble ? "low" : "high" : "byte";
        const cells = [...viewport.querySelectorAll(".row > span")];
        const matches = cells.filter((cell) => pointerHits.get(cell)?.offset === offset);
        const anchor = matches.find((cell) => pointerHits.get(cell)?.column === column)
            ?? matches[0] ?? cells.find((cell) => cell.classList.contains("selected") || cell.classList.contains("caret"));
        return { hit: { offset, column }, anchor: (anchor ?? viewport).getBoundingClientRect() };
    }
    const hit = pointerHit(event.target, event.clientX);
    if (hit) return { hit: { ...hit } };
    // Address cells may display a mapped address. Derive their physical byte
    // from the rendered row's hit metadata instead of parsing that address.
    const row = event.target instanceof Element ? event.target.closest(".row") : null;
    if (frame.mode !== "Hex" || row?.parentElement !== viewport) return null;
    // The renderer prefixes every row with an edge indicator before its address.
    const edge = row.firstElementChild;
    const address = edge?.classList.contains("edge") ? edge.nextElementSibling : edge;
    if (event.target !== address && event.target !== edge) return null;
    const first = [...row.children].map((cell) => pointerHits.get(cell)).find(Boolean);
    return first ? { hit: { offset: first.offset, column: "high" } } : null;
}

function contextActions() {
    const registry = new Map(getBrowserActions().map((action) => [action.id, action]));
    const actions = [];
    const add = (id, targeted = false, label = undefined) => {
        const action = registry.get(id);
        if (action) actions.push({ ...action, ...(label ? { label } : {}), targeted });
    };
    const navigation = registry.get("navigate.open-goto");
    actions.push({ ...navigation, id: "navigate.context-target", label: frame.mode === "Decode"
        ? "Go to this instruction" : "Go to this byte", targeted: true, shortcut: "",
        description: "Move the cursor here without changing the selected block or file bytes." });
    if (frame.editing) {
        const editor = { Decode: "edit.open-assembly", Hex: "edit.open-integer", Text: "edit.write-character" };
        add(editor[frame.mode], true);
        if (frame.mode === "Decode") add("edit.nop-instruction", true);
        add("edit.undo");
        add("edit.redo");
        add("patch.review");
        add("file.save-copy");
        add("edit.discard");
    } else {
        add("edit.begin", true, "Begin editing here");
        if (frame.mode === "Hex") actions.push({
            id: "context.mark-byte", label: "Mark this byte as a block", group: "Block",
            enabled: true, reason: "", shortcut: "", targeted: true,
            description: "Select a one-byte block starting at the clicked byte.",
        });
        add("edit.undo");
        add("edit.redo");
        for (const mode of ["text", "hex", "decode"]) {
            if (mode !== frame.mode.toLowerCase()) add(`view.mode.${mode}`, true);
        }
        add("search.open");
        if (frame.mode === "Text") add("text.options");
        else {
            add("analysis.reference-query", true);
            add("navigate.offset-table", true);
        }
    }
    if (frame.block_marked) {
        for (const id of ["block.copy-bytes", "block.copy-text", "block.copy", "block.move", "block.delete",
            "block.clear"]) add(id);
    } else if (!frame.editing && frame.mode !== "Text") add("block.select-all");
    for (const command of frame.extension_commands ?? []) {
        if (!command.context) continue;
        const restriction = commandRestriction({ ...command, browser: "extension" });
        actions.push({
            id: command.id,
            label: command.name,
            group: "Extensions",
            enabled: !restriction,
            reason: restriction,
            shortcut: "",
            targeted: true,
            description: command.description,
        });
    }
    actions.push({ id: "context.commands", label: "All commands…", group: "Tools",
        enabled: true, reason: "", shortcut: "⌘K", targeted: false });
    return actions;
}

function contextSnapshotCurrent(snapshot) {
    return activeSession === snapshot.session && documentVersion === snapshot.version
        && frame === snapshot.frame && frameId === snapshot.frameId
        && activeSession.ready && !activeSession.error && popup.hidden && !operationBusy();
}

async function executeContextAction(snapshot, id) {
    if (!contextSnapshotCurrent(snapshot)) {
        if (activeSession === snapshot.session) status.textContent = "The view changed. Open the context menu again.";
        return;
    }
    const action = contextActions().find((candidate) => candidate.id === id);
    if (!action?.enabled) {
        status.textContent = action?.reason || "This action is no longer available.";
        return;
    }
    if (id === "context.commands") {
        showActionPalette();
        return;
    }
    if (id === "context.mark-byte") {
        sendPointer("point", { hit: snapshot.hit, anchor: snapshot.hit.offset });
        focusEditor();
        return;
    }
    if (id === "edit.begin" && frame.mode === "Hex") {
        startHexEdit(snapshot.session, { kind: "pointer", frameId: snapshot.frameId,
            command: { action: "pointer_edit", hit: snapshot.hit } });
        focusEditor();
        return;
    }
    if (action.targeted) {
        const requestId = nextRequestId++;
        const ticket = { snapshot, requestId };
        pendingContextTarget = ticket;
        const response = new Promise((resolve) => snapshot.session.callbacks.set(requestId, resolve));
        snapshot.session.worker.postMessage({ kind: "pointer", frameId: snapshot.frameId, requestId,
            command: { action: "point", hit: snapshot.hit } });
        const next = await response;
        // Other commands may run while the worker is preparing this reply.
        // Never apply the old menu action to their cursor or transaction.
        if (pendingContextTarget !== ticket) return;
        pendingContextTarget = null;
        if (!next || next.request_failed) return;
        if (activeSession !== snapshot.session || documentVersion !== snapshot.version
            || !activeSession.ready || activeSession.error || frame !== next || !popup.hidden || operationBusy()
            || next.generation !== snapshot.frame.generation || next.mode !== snapshot.frame.mode
            || next.editing !== snapshot.frame.editing || next.dirty !== snapshot.frame.dirty
            || next.block_marked !== snapshot.frame.block_marked
            || next.block_offset !== snapshot.frame.block_offset || next.block_length !== snapshot.frame.block_length
            || next.cursor !== snapshot.hit.offset.toString(16).toUpperCase().padStart(16, "0")) {
            if (activeSession === snapshot.session) status.textContent = "The view changed. Open the context menu again.";
            return;
        }
        if (id === "navigate.context-target") {
            focusEditor();
            return;
        }
    }
    if (id.startsWith("extension.")) await runContributedCommand(id);
    else executeBrowserAction(id);
}

function requestContextMenu(event, { keyboard = false } = {}) {
    pendingEditExit = null;
    cancelPointerGesture();
    pendingContextTarget = null;
    if (!frame || !activeSession?.ready || activeSession.error || !popup.hidden || operationBusy()
        || textControl(event.target)) return null;
    const target = contextTarget(event, keyboard);
    if (!target) return null;
    menuBar?.close();
    const snapshot = { session: activeSession, version: documentVersion, frame, frameId, hit: target.hit };
    const kind = frame.mode === "Decode" ? "Instruction" : "Byte";
    const selection = frame.block_marked ? ` · Selected block: 0x${frame.block_offset} + 0x${frame.block_length}` : "";
    return {
        title: `${kind} at 0x${target.hit.offset.toString(16).toUpperCase()}`,
        detail: `${frame.mode} · File offset${selection}`,
        anchor: target.anchor,
        actions: contextActions(),
        onAction: (id) => executeContextAction(snapshot, id),
    };
}

function pointerAvailable(event) {
    return frame && activeSession?.ready && !activeSession.error && popup.hidden && !operationBusy()
        && !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;
}

function pointerHit(cell, x) {
    const hit = pointerHits.get(cell);
    if (hit && (hit.column !== "high" || cell.textContent.length !== 2)) return hit;
    if (!hit && (frame.mode !== "Hex" || !cell?.matches(".row > span") || ![" ", "-"].includes(cell.textContent))) return;
    const bounds = cell.getBoundingClientRect();
    const rightHalf = x >= bounds.left + bounds.width / 2;
    if (hit) return rightHalf ? { ...hit, column: "low" } : hit;
    const left = pointerHits.get(cell.previousElementSibling);
    const right = pointerHits.get(cell.nextElementSibling);
    if (left && (left.column === "high" || left.column === "low") && right?.column === "high"
        && left.offset + 1 === right.offset) {
        return rightHalf ? right : { offset: left.offset, column: "low" };
    }
}

function sendPointer(action, args = {}, requestId) {
    pendingEditExit = null;
    pendingContextTarget = null;
    const message = { kind: "gesture", pointerView: frame.pointer_view, command: { action, ...args } };
    if (action === "pointer_edit") startHexEdit(activeSession, message);
    else worker.postMessage({ ...message, requestId });
}

function isPointerReply(id) {
    return id !== undefined && (id === pointerCommit || id === pointerPress?.requestId);
}

function paintPointerPreview(anchor, end) {
    const cells = new Set();
    if (end !== undefined) {
        const low = Math.min(anchor, end);
        const high = Math.max(anchor, end);
        for (const row of viewport.children) {
            for (const cell of row.children) {
                const offset = pointerHits.get(cell)?.offset;
                if (offset >= low && offset <= high) cells.add(cell);
            }
        }
    }
    for (const cell of pointerPreview) {
        if (!cells.has(cell)) {
            cell.removeAttribute("data-block-preview");
            pointerPreview.delete(cell);
        }
    }
    for (const cell of cells) {
        if (pointerPreview.has(cell)) continue;
        cell.setAttribute("data-block-preview", "");
        pointerPreview.add(cell);
    }
    viewport.toggleAttribute("data-block-drag", end !== undefined);
}

function cancelPointerGesture() {
    const press = pointerPress;
    pointerPress = undefined;
    pointerClick = undefined;
    pointerCommit = undefined;
    clearTimeout(press?.timer);
    if (press && viewport.hasPointerCapture(press.id)) viewport.releasePointerCapture(press.id);
    paintPointerPreview();
}

function viewportTextSelection() {
    const selection = document.getSelection();
    return selection && !selection.isCollapsed && (viewport.contains(selection.anchorNode) || viewport.contains(selection.focusNode))
        ? selection : null;
}

function dragTarget(press) {
    const { x, y } = press.position;
    if (frame.mode !== "Hex" || frame.editing) return { hit: pointerHit(document.elementFromPoint(x, y), x) };
    const first = viewport.firstElementChild.getBoundingClientRect();
    const last = viewport.lastElementChild.getBoundingClientRect();
    const bottom = Math.min(last.bottom, viewport.getBoundingClientRect().bottom);
    const direction = y < first.top ? -1 : y >= bottom ? 1 : 0;
    if (direction === 0) return { hit: pointerHit(document.elementFromPoint(x, y), x) };
    const hitInRow = (row) => {
        const bounds = row.getBoundingClientRect();
        return pointerHit(document.elementFromPoint(x, Math.min(bounds.top + bounds.height / 2, bottom - 0.5)), x);
    };
    if (direction < 0) return { hit: hitInRow(viewport.firstElementChild), direction };
    let row = viewport.lastElementChild;
    while (row.children.length === 1 && row.previousElementSibling) row = row.previousElementSibling;
    let hit = hitInRow(row);
    if (!hit && row.previousElementSibling) {
        const column = hitInRow(row.previousElementSibling)?.column;
        // A short final row can end to the left of the held pointer. Keep
        // its last byte as the endpoint if the pointer is over a byte column.
        if (column) {
            const ascii = column === "ascii";
            hit = [...row.children].map((cell) => pointerHits.get(cell))
                .findLast((cell) => cell && (cell.column === "ascii") === ascii);
        }
    }
    return { hit, direction };
}

function scrollTrack(press) {
    const track = viewport.children;
    if (track.length < 3) return;
    const first = track[0].getBoundingClientRect();
    const row = Math.max(1, Math.min(track.length - 2, Math.floor((press.position.y - first.top) / first.height)));
    if (row === press.trackRow) return;
    press.trackRow = row;
    press.requestId = nextRequestId++;
    sendPointer("pointer_seek", { row }, press.requestId);
}

function updatePointerGesture(press) {
    if (press.scrollbar) {
        if (press.requestId === undefined) scrollTrack(press);
        return;
    }
    const { hit, direction } = dragTarget(press);
    if (frame.mode !== "Hex" || frame.editing) return;
    if (hit && hit.offset !== press.hit.offset) press.marking = true;
    const end = press.marking ? hit?.offset : undefined;
    if (end !== press.previewEnd || (end !== undefined && press.previewView !== frame.pointer_view)) {
        paintPointerPreview(press.hit.offset, end);
        press.previewEnd = end;
        press.previewView = frame.pointer_view;
    }
    if (!hit || !direction || press.scrollBlocked) {
        clearTimeout(press.timer);
        press.timer = undefined;
        return;
    }
    if (press.timer !== undefined || press.requestId !== undefined) return;
    press.timer = setTimeout(() => {
        press.timer = undefined;
        const { hit, direction } = dragTarget(press);
        if (!hit || !direction) return;
        press.requestId = nextRequestId++;
        sendPointer("pointer_scroll", { hit, direction }, press.requestId);
    }, 65);
}

function finishPointerGesture(press) {
    clearTimeout(press.timer);
    if (press.scrollbar && press.requestId === undefined) scrollTrack(press);
    if (press.requestId !== undefined) {
        press.released = true;
        return;
    }
    pointerPress = undefined;
    if (press.scrollbar) return;
    const hit = press.released ? press.releaseHit : dragTarget(press).hit;
    if (hit && !frame.editing && frame.mode !== "Text" && (press.marking || press.hit.offset !== hit.offset)) {
        if (frame.mode === "Hex") paintPointerPreview(press.hit.offset, hit.offset);
        pointerCommit = nextRequestId++;
        sendPointer("point", { hit, anchor: press.hit.offset }, pointerCommit);
    } else {
        paintPointerPreview();
        if (!hit || press.hit.offset !== hit.offset) return;
        if (press.hit.column === hit.column || frame.mode === "Hex" && press.hit.column !== "ascii" && hit.column !== "ascii") {
            pointerClick = press.hit;
            sendPointer("point", { hit: press.hit });
        }
    }
}

viewport.addEventListener("pointerdown", (event) => {
    cancelPointerGesture();
    if (event.isPrimary && event.button === 0 && event.shiftKey && !event.altKey && !event.ctrlKey && !event.metaKey
        && popup.hidden && !operationBusy()) {
        viewport.setAttribute("data-copy-text", "");
        const caret = document.caretPositionFromPoint?.(event.clientX, event.clientY);
        const range = caret ? null : document.caretRangeFromPoint?.(event.clientX, event.clientY);
        const node = caret?.offsetNode ?? range?.startContainer;
        if (node && viewport.contains(node)) document.getSelection()?.collapse(node, caret?.offset ?? range.startOffset);
        return;
    }
    if (event.isPrimary && event.button === 0) {
        viewport.removeAttribute("data-copy-text");
        viewportTextSelection()?.removeAllRanges();
    }
    if (!pointerAvailable(event) || !event.isPrimary) return;
    if (event.button === 1 && !frame.editing) {
        event.preventDefault();
        sendPointer("pointer_return");
    }
    const scrollbar = !frame.editing && event.target.classList.contains("edge");
    const hit = pointerHit(event.target, event.clientX);
    if (event.button !== 0 || !(hit || scrollbar)) return;
    event.preventDefault();
    terminal.focus({ preventScroll: true });
    if (scrollbar && ["↑", "↓"].includes(event.target.textContent)) {
        sendPointer("move", { direction: event.target.textContent === "↑" ? -1 : 1, row: true, page: false });
        return;
    }
    const press = {
        id: event.pointerId, view: frame.pointer_view, hit, scrollbar,
        position: { x: event.clientX, y: event.clientY },
    };
    pointerPress = press;
    viewport.setPointerCapture(event.pointerId);
    if (scrollbar) scrollTrack(press);
});

viewport.addEventListener("pointermove", (event) => {
    const press = pointerPress;
    if (press?.id !== event.pointerId || press.released) return;
    if (!pointerAvailable(event)) {
        cancelPointerGesture();
        return;
    }
    press.position = { x: event.clientX, y: event.clientY };
    press.scrollBlocked = false;
    updatePointerGesture(press);
});

viewport.addEventListener("pointerup", (event) => {
    const press = pointerPress;
    if (press?.id !== event.pointerId || event.button !== 0) return;
    if (!pointerAvailable(event) || press.view !== frame.pointer_view) {
        cancelPointerGesture();
        return;
    }
    press.position = { x: event.clientX, y: event.clientY };
    if (!press.scrollbar) press.releaseHit = dragTarget(press).hit;
    press.released = true;
    finishPointerGesture(press);
});

viewport.addEventListener("dblclick", (event) => {
    if (!pointerClick || !pointerAvailable(event) || frame.editing || frame.mode !== "Hex") return;
    const hit = pointerHit(document.elementFromPoint(event.clientX, event.clientY), event.clientX);
    if (hit?.offset === pointerClick.offset) sendPointer("pointer_edit", { hit });
    pointerClick = undefined;
});

for (const name of ["pointercancel", "lostpointercapture"]) {
    viewport.addEventListener(name, (event) => {
        if (pointerPress?.id === event.pointerId && !pointerPress.released) cancelPointerGesture();
    });
}

viewport.addEventListener("wheel", (event) => {
    cancelPointerGesture();
    if (!pointerAvailable(event) || event.deltaY === 0) return;
    const page = event.target.classList.contains("edge");
    if (event.target === viewport) return;
    event.preventDefault();
    sendPointer("move", { direction: Math.sign(event.deltaY), row: true, page });
}, { passive: false });

function syncKeyLayer(event) {
    const next = keyLayer(event);
    if (next !== physicalKeyLayer) {
        physicalKeyLayer = next;
        // Modifier feedback does not invalidate a menu's document snapshot.
        updateKeys(false);
    }
}
function resetKeyLayer() {
    if (physicalKeyLayer !== "normal") {
        physicalKeyLayer = "normal";
        updateKeys(false);
    }
}
document.addEventListener("keydown", syncKeyLayer, true);
document.addEventListener("keyup", syncKeyLayer, true);
window.addEventListener("blur", resetKeyLayer);
document.addEventListener("visibilitychange", () => { if (document.hidden) resetKeyLayer(); });

document.addEventListener("keydown", function pressKey(event) {
    if (dialogDismissConfirmation) {
        if (event.key === "Escape") {
            event.preventDefault();
            clearDialogDismissConfirmation();
        } else {
            const navigate = dialogActionNavigation(event);
            if (navigate) {
                event.preventDefault();
                navigate();
            }
        }
        return;
    }
    if (contextMenu?.isOpen() || menuBar?.isOpen()) return;
    // Any key closes HIEW's open alert and does nothing else, wherever the
    // focus is. The browser keeps its own chords.
    if (openAlertPanel && !popup.hidden && dialogForm.contains(openAlertPanel.message)) {
        if (event.metaKey || (event.ctrlKey && /^[wntruh]$/i.test(event.key)) || event.isComposing
            || ["Shift", "Control", "Alt", "Meta", "AltGraph", "CapsLock", "Dead", "Process"].includes(event.key)) return;
        event.preventDefault();
        closeOpenAlert();
        return;
    }
    if (event.defaultPrevented || event.isComposing || ["Dead", "Process"].includes(event.key)
        || event.getModifierState?.("AltGraph") || (event.ctrlKey && event.altKey)) return;
    const target = event.target instanceof Element ? event.target : null;
    const field = textControl(target);
    const nativeControl = target?.closest("button, a[href], input, textarea, select, [contenteditable]:not([contenteditable=false])");
    // Native controls own activation and focus movement, including the F-key
    // buttons. Do not turn Enter on a button into editor mode cycling.
    if (nativeControl && ["Enter", " ", "Tab"].includes(event.key)) return;
    const key = shortcutKey(event);
    const lower = key.toLowerCase();
    if (key === "Escape" && pointerPress) {
        event.preventDefault();
        cancelPointerGesture();
        return;
    }
    if (lower === "c" && (event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey
        && viewportTextSelection()) return;
    const layer = keyLayer(event);
    const fn = /^F(?:[1-9]|1[0-2])$/.test(key) ? Number(key.slice(1)) : 0;
    if (field && target.id !== "shell-palette" && (event.metaKey || event.altKey || event.ctrlKey)) {
        // The native integer dialog has an explicit legacy Ctrl+S Apply key.
        // Every ordinary text editing chord, including Command undo/redo,
        // belongs to the field instead of the underlying binary document.
        if (!(integerPanel && event.ctrlKey && !event.altKey && !event.metaKey
            && !event.shiftKey && lower === "s")) return;
    }
    if (popup.hidden && (event.metaKey || event.ctrlKey) && !event.altKey && !(event.metaKey && event.ctrlKey)) {
        let id;
        if (lower === "z") id = event.shiftKey ? "edit.redo" : "edit.undo";
        else if (!event.shiftKey) {
            id = { o: "file.browse", f: "search.open", s: "file.save-copy", y: "edit.redo" }[lower];
            if (event.metaKey && ["ArrowUp", "ArrowDown"].includes(key)) {
                id = key === "ArrowUp" ? "navigate.first-byte" : "navigate.last-byte";
            } else if (event.ctrlKey && ["Home", "End"].includes(key)) {
                id = key === "Home" ? "navigate.first-byte" : "navigate.last-byte";
            } else if (event.ctrlKey && lower === "e" && frame?.mode === "Text") {
                id = frame.text.can_patch ? "edit.text-patch" : "edit.begin";
            }
        }
        if (lower === "k" && !event.shiftKey) {
            event.preventDefault();
            if (event.ctrlKey && !event.metaKey) executeBrowserAction("tools.calculator");
            else if (ready && !operationBusy()) showActionPalette();
            return;
        }
        if (id) {
            event.preventDefault();
            executeBrowserAction(id);
            return;
        }
    }
    // The function-key bar is only a presentation preference. Keep the same
    // bindings with it hidden, and leave common browser/OS chords alone.
    if (event.metaKey || (event.ctrlKey && /^[wntruh]$/i.test(key))) return;
    if (fn && popup.hidden) {
        const session = activeSession;
        if (session?.returning) {
            // A return can bring back the window that it left. The key belongs
            // to that window: on the old screen F5 would open Goto, and the
            // Strings list would then cover it.
            event.preventDefault();
            session.returning.then(() => {
                if (session === activeSession) pressKey(new KeyboardEvent("keydown", event));
            });
            return;
        }
        const action = layer === "normal" && fn === 9 && activeSession?.hexEditStart && !operationBusy()
            ? saveBrowserSession : functionSlots(layer)[fn - 1][1];
        if (action) {
            event.preventDefault();
            action();
        }
        return;
    }
    const extensionKey = extensionAction(layer, key);
    if (extensionKey) {
        event.preventDefault();
        runExtensionAction(extensionKey);
        return;
    }
    if (event.altKey) {
        if (!popup.hidden || event.ctrlKey || !frame || operationBusy()) return;
        let action;
        if (!event.shiftKey) {
            if (lower === "p") action = saveScreen;
            else if (key === "=") action = showCalculator;
            else if (lower === "k") action = showChecksum;
            else if (lower === "m" && !frame.editing && frame.mode === "Hex") action = () => showAnnotations("color");
            else if (lower === "n" && !frame.editing && frame.mode === "Hex") action = () => send("named", { id: "annotations.next-color" });
            else if (lower === "j" && frame.editing && frame.dirty) action = showPatches;
            else if (key === "Backspace" && !frame.editing) action = () => send("named", { id: "navigate.forward" });
        }
        if (action) { event.preventDefault(); action(); }
        else if (!field && runContributedShortcut(event)) event.preventDefault();
        return;
    }
    if (popup.hidden && !field && runContributedShortcut(event)) {
        event.preventDefault();
        return;
    }
    let action;
    if (!popup.hidden) {
        const navigate = extensionScreenKey(event, layer) ?? dialogActionNavigation(event);
        if (navigate) action = navigate;
        // Help returns to the window below it, also when that window has its own Escape.
        else if (key === "Escape" && panelStack.length && dialogTitle.textContent === "Help") action = closePanel;
        else if (layer === "normal" && dialogState?.search && Object.hasOwn(dialogState.search, key)) {
            action = () => dialogState.search[key].click();
        }
        else if (cryptPanel && dialogForm.contains(cryptPanel.source) && layer === "normal" && key === "Escape") action = () => cryptPanel.cancel.click();
        else if (cryptPanel && dialogForm.contains(cryptPanel.source) && cryptPanel.state === "draft"
            && !field && (layer === "normal" || layer === "shift" && key === "+") && (key === "+" || key === "-")) {
            action = () => (key === "+" ? cryptPanel.nextStart : cryptPanel.previous).click();
        }
        else if (cryptPanel && dialogForm.contains(cryptPanel.source) && layer === "normal" && cryptPanel.state === "draft") {
            if (key === "F2") action = () => {
                const width = cryptPanel.width;
                width.selectedIndex = (width.selectedIndex + 1) % width.options.length;
                width.dispatchEvent(new Event("change"));
            };
            else if (key === "F3") action = () => {
                cryptPanel.direction.selectedIndex = 1 - cryptPanel.direction.selectedIndex;
            };
            else if (key === "F4") action = () => cryptPanel.clear.click();
            else if (key === "F5") action = () => cryptPanel.reset.click();
            else if (key === "F7") action = () => dialogForm.requestSubmit();
            else if (key === "F9") action = () => cryptPanel.store.click();
            else if (key === "F10") action = () => cryptPanel.load.click();
            else if (key === "F11") action = () => {
                if (!field) cryptPanel.trace.click();
            };
            else if (key === "F1") action = showHelp;
        }
        else if (cryptPanel && dialogForm.contains(cryptPanel.source) && layer === "normal" && key === "F9" && cryptPanel.state === "ready") action = () => cryptPanel.exportPreview.click();
        else if (integerPanel && key === "F1" && layer === "normal") {
            action = () => {
                if (integerPanel.help.open) {
                    integerPanel.help.open = false;
                    integerPanel.helpReturn?.focus();
                } else {
                    integerPanel.helpReturn = document.activeElement;
                    integerPanel.help.open = true;
                    integerPanel.helpTitle.focus();
                }
            };
        } else if (integerPanel?.help.open && key === "Escape") {
            action = () => {
                integerPanel.help.open = false;
                integerPanel.helpReturn?.focus();
            };
        } else if (integerPanel && ((key === "F9" && layer === "normal")
            || (event.ctrlKey && !event.shiftKey && lower === "s"))) {
            action = () => dialogForm.requestSubmit();
        } else if (blockTransferPanel && key === "Escape") action = closeBlockTransfer;
        else if (patchPanel && key === "Escape") action = closePatchReview;
        else if (checksumPanel && frame?.checksum_review?.state === "scanning" && key === "Escape") action = cancelOperation;
        else if (stringsPanel && frame?.strings?.state === "scanning" && key === "Escape") action = cancelOperation;
        else if (logicalPanel && frame?.logical?.state === "scanning" && key === "Escape") action = cancelLogical;
        else if (logicalPanel && frame?.logical?.state === "ready"
            && ["PageUp", "PageDown", "Home", "End"].includes(key) && layer === "normal" && !field) {
            action = () => {
                const data = logicalPanel.data;
                const page = key === "Home" ? 0 : key === "End" ? data.pages - 1
                    : Math.max(0, Math.min(data.pages - 1, data.page + (key === "PageUp" ? -1 : 1)));
                send("logical_page", { ticket: data.ticket, page });
            };
        } else if (logicalPanel && frame?.logical?.state === "ready" && !event.ctrlKey && lower === "r" && !field) {
            action = () => {
                if (event.shiftKey) (logicalPanel.parts.hidden ? logicalPanel.compressionRecord : logicalPanel.partRecord).click();
                else (logicalPanel.parts.hidden ? logicalPanel.payload : logicalPanel.partRaw).click();
            };
        } else if (logicalPanel && key === "Escape") action = closeLogical;
        else if (dialogForm.contains(overwriteQuestion?.y ?? null) && !event.ctrlKey && ["y", "n"].includes(lower)) {
            action = () => overwriteQuestion[lower].click();
        } else if (analysisPanel && !logicalPanel && !event.ctrlKey && lower === "d" && !field) {
            action = () => showLogical(event.shiftKey ? "source" : "default");
        } else if (stringsPanel && key === "F5" && layer === "normal" && !panelStack.length) action = showStringsGoto;
        else if (stringsPanel && key === "Escape" && !panelStack.length) action = closeStrings;
        else if (key === "Escape" && dialogForm.contains(extensionRequestPanel?.refuse ?? null)) {
            action = () => extensionRequestPanel.refuse.click();
        }
        else if (extensionResultsPanel?.reviewing && key === "Escape" && !panelStack.length) action = discardExtensionProposal;
        else if (extensionResultsPanel && !extensionResultsPanel.reviewing && key === "F8" && !panelStack.length
            && extensionOpensFormat(frame?.extension_results?.name)) {
            action = showOwnHeader;
        }
        else if (extensionResultsPanel?.output && key === "F2" && !panelStack.length) {
            action = () => dialogForm.querySelector(".extension-output")?.click();
        }
        else if (extensionResultsPanel && key === "Escape" && !panelStack.length) action = closeExtensionResults;
        else if (checksumPanel && key === "Escape" && !panelStack.length) action = closeChecksum;
        else if (key === "Escape") {
            if (panelStack.length) action = closePanel;
            else if (instructionRelocationPanel) action = closeInstructionRelocations;
            else if (referencePanel) action = closeReferences;
            else if (analysisPanel) action = closeAnalysis;
            else if (offsetPanel) action = closeOffsetTable;
            else if (calculatorPanel) action = closeCalculator;
            else action = closePanel;
        } else if (key === "F1" && layer === "normal" && extensionWithHelp()) {
            const extension = extensionWithHelp();
            action = () => showExtensionHelp(extension);
        } else if (key === "F1" && layer === "normal" && dialogTitle.textContent !== "Help") action = showHelp;
        if (!action && modes.length && (key === "ArrowUp" || key === "ArrowDown") && layer === "normal") {
            action = () => {
                const index = modes.indexOf(document.activeElement);
                modes[(index + (key === "ArrowUp" ? 2 : 1)) % 3].focus();
            };
        }
        if (!action && modes.length && /^F[1-3]$/.test(key) && layer === "normal") action = () => modes[Number(key[1]) - 1].click();
    } else if (event.ctrlKey && !event.shiftKey && lower === "b"
        && frame?.mode === "Decode" && !frame.editing && !operationBusy()) action = showBranchTargets;
    else if (event.ctrlKey && key === "Backspace" && ready) action = showFileSessions;
    else if (event.ctrlKey && !event.shiftKey && key === "Insert" && ready && !field
        && !frame.editing && frame.mode !== "Text" && !operationBusy()) action = () => copyBlock(false);
    else if (operationBusy()) {
        if (key === "Escape") action = cancelOperation;
    } else if (frame && !field) {
        if (key === "Escape" && layer === "normal" && (frame.editing || activeSession?.callbacks.size)) action = leaveEditMode;
        else if (key === "Enter" && !event.ctrlKey) action = frame.editing ? assemble : () => send("cycle");
        else if (!event.ctrlKey && !event.shiftKey && frame.editing && frame.mode !== "Text"
            && !frame.ascii_input && ["ArrowLeft", "ArrowRight"].includes(key)) {
            action = () => {
                if (key === "ArrowRight" && !frame.low_nibble) send("input_nibble", { low: true });
                else if (key === "ArrowLeft" && frame.low_nibble) send("input_nibble", { low: false });
                else {
                    send("move", { direction: key === "ArrowLeft" ? -1 : 1, row: false, page: false });
                    if (key === "ArrowLeft") send("input_nibble", { low: true });
                }
            };
        } else if (!event.ctrlKey && event.shiftKey && frame.mode === "Text"
            && !frame.text.wrap && ["ArrowLeft", "ArrowRight"].includes(key)) {
            action = () => send("text_horizontal", { direction: key === "ArrowLeft" ? -1 : 1 });
        } else if (!event.ctrlKey && !event.shiftKey && /^(Arrow(?:Left|Right|Up|Down)|Page(?:Up|Down))$/.test(key)) {
            const direction = ["ArrowLeft", "ArrowUp", "PageUp"].includes(key) ? -1 : 1;
            action = () => send("move", { direction, row: ["ArrowUp", "ArrowDown"].includes(key), page: key.startsWith("Page") });
        } else if (!event.ctrlKey && frame.editing) {
            // The browser turns Shift+Insert into a paste.
            if (key === "Insert") action = event.shiftKey ? null : () => send("named", { id: "edit.toggle-insert" });
            else if (frame.mode === "Text") {
                if ([...key].length === 1) action = () => send("key", { input: key });
            } else if (key === "Delete") action = () => send("named", { id: "edit.delete-bytes", arguments: { length: "1" } });
            else if (key === "Backspace") action = () => send("restore_previous");
            else if (frame.mode === "Decode") {
                if (key === "Tab" && !event.shiftKey) action = assemble;
                else if (/^[0-9a-f]$/i.test(key)) action = () => send("key", { input: key });
            }
            else if (frame.mode === "Hex") {
                if (key === "Tab" && !event.shiftKey) action = () => send("input_column");
                else if (/^[ -~]$/.test(key)) action = () => send("key", { input: key });
            }
        } else if (!event.ctrlKey && frame.mode === "Hex" && activeSession?.hexEditStart && /^[ -~]$/.test(key)) {
            action = () => send("key", { input: key });
        } else if (!event.ctrlKey && key === "Backspace") action = () => send("named", { id: "navigate.return" });
        else if (!event.ctrlKey && key === ";" && frame.mode !== "Text") action = () => showAnnotations("comment");
        else if (!event.ctrlKey && key === "$") action = copyAddress;
        else if (!event.ctrlKey && event.shiftKey && key === "Delete" && frame.mode !== "Text") action = () => copyBlock(true);
        else if (!event.ctrlKey && key === "*" && frame.mode !== "Text" && !event.repeat) action = () => send("mark_block");
        else if (!event.ctrlKey && !event.shiftKey && key === " " && frame.mode === "Decode") action = showCodeRow;
        else if (!event.ctrlKey && frame.mode === "Decode" && branchKey(event)) {
            const label = branchKey(event);
            const branch = frame.branches?.find((candidate) => candidate.label === label);
            action = () => label === "0" ? send("return_branch")
                : event.shiftKey && branch
                    ? send("named", { id: "navigate.open-branch-slot", arguments: { index: branch.number } })
                    : send("follow", { label });
        }
    }
    if (action) {
        event.preventDefault();
        action();
    }
});

// Only Hex edit takes bytes. The browser delivers Ctrl+V, Cmd+V, Shift+Insert
// and its menu as this event, so a paste never arrives as keys.
document.addEventListener("paste", (event) => {
    if (textControl(event.target) || !popup.hidden || !frame?.editing || frame.mode !== "Hex" || operationBusy()) return;
    event.preventDefault();
    const text = event.clipboardData?.getData("text/plain");
    if (text) send("paste_bytes", { text });
});

download.addEventListener("click", () => {
    status.textContent = downloadKind === "screen"
        ? "Handed the screen to your browser"
        : downloadKind === "portable-patch"
            ? "Handed the portable patch to your browser"
            : "Handed the patched copy to your browser";
    // The document stays based on the selected File. An OS download is not
    // an acknowledgment that the original file was replaced.
});
window.addEventListener("resize", () => {
    sendExtensionViewSize();
    sendResidentViewSize();
});
new ResizeObserver(() => {
    cancelPointerGesture();
    if (frame?.inspector && !exporting) renderInspector(null);
    if (frame && !exporting) send("resize", size());
}).observe(viewport);
new ResizeObserver(() => {
    sendResidentViewSize();
}).observe(extensionResidentView);
document.fonts.ready.then(() => {
    // The local monospace face can finish after the initial worker viewport.
    // Re-measure once so rendered columns and pointer hit geometry agree.
    if (frame && !exporting) send("resize", size());
});
popup.addEventListener("keydown", (event) => {
    if (hemPanel?.request?.kind === "dual" && event.key === "F2") {
        event.preventDefault();
        event.stopPropagation();
        popup.querySelector("[data-hem-dual-toggle]")?.click();
        return;
    }
    if (hemPanel?.request?.kind === "message" && !event.ctrlKey && !event.altKey
        && !event.metaKey && !event.shiftKey && /^[a-z0-9]$/i.test(event.key)) {
        event.preventDefault();
        event.stopPropagation();
        sendHemAnswer(hemPanel.data, {
            status: event.key.toUpperCase().codePointAt(0),
            key: 0,
        });
        return;
    }
    if (event.key !== "Tab" || event.ctrlKey || event.altKey || event.metaKey) return;
    const controls = [...popup.querySelectorAll('button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), a[href], [tabindex="0"]')]
        .filter((control) => control.getClientRects().length && !control.closest("[hidden], [inert]"));
    if (!controls.length) return;
    const first = controls[0];
    const last = controls[controls.length - 1];
    if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
    }
});
workbench = createWorkbench({
    buildInfo,
    open: chooseFile, sessions: showFileSessions, help: showHelp,
    search, goto, analysis: showAnalysis, commands: showActionPalette, advancedCommands: showCommands,
    menu: (group) => menuBar?.open(group),
    cancel: cancelOperation, workspaceModeChanged: updateKeys,
    download: startExport, patches: showPatches, retry: retryEditor, focus: focusEditor,
    edit: () => executeBrowserAction("edit.begin"),
    mode: (mode) => { send("mode", { mode }); focusEditor(); },
    session: (id) => { switchSession(sessions.find((session) => session.id === id)); focusEditor(); },
    openFiles: (files) => { openFiles(files); focusEditor(); },
    sample: (file) => { openFiles([file], false, "hex"); focusEditor(); },
});
menuBar = createMenuBar(document.querySelector("#application-menu"), {
    getActions: getBrowserActions,
    onAction: executeBrowserAction,
    onBeforeOpen: () => {
        pendingEditExit = null;
        cancelPointerGesture();
        pendingContextTarget = null;
        contextMenu?.close({ restoreFocus: false });
    },
});
contextMenu = createContextMenu(document.querySelector("#editor-stage"), {
    keyboardTarget: terminal,
    request: requestContextMenu,
    onClose: cancelPointerGesture,
});
activateSession(createSession());
updateKeys();
terminal.focus();

window.addEventListener("beforeunload", (event) => {
    if (sessions.some((session) => hasSessionChanges(session.frame))) event.preventDefault();
});
