const terminal = document.querySelector("#terminal");
const viewport = document.querySelector("#viewport");
const filename = document.querySelector("#filename");
const position = document.querySelector("#position");
const status = document.querySelector("#status");
const keys = document.querySelector("#keys");
const fileInput = document.querySelector("#file");
const extensionMenu = document.querySelector("#extension-menu");
const download = document.querySelector("#download");
const popup = document.querySelector("#popup");
const dialogTitle = document.querySelector("#dialog-title");
const dialogForm = document.querySelector("#dialog-form");
const MAX_SESSIONS = 16;
const sessions = [];
let worker;
let activeSession;
let nextSessionId = 1;
const textMeter = document.createElement("canvas").getContext("2d");
const pointerHits = new WeakMap();
let pointerPress;
let frame;
let frameId;
let ready = false;
let commandCatalog = [];
let exporting = false;
let exportCanceled = false;
let modes = [];
const panelStack = [];
let downloadUrl;
let downloadKind;
let documentVersion = 0;
let pendingAfterDownload;
let nextRequestId = 1;

function createSession(file = null) {
    const session = {
        id: nextSessionId++, file, frame: null, frameId: 0, ready: false,
        callbacks: new Map(), searchDraft: null,
        worker: new Worker("./worker.mjs", { type: "module" }),
    };
    session.worker.addEventListener("message", ({ data }) => handleWorkerMessage(session, data));
    session.worker.addEventListener("error", () => handleWorkerError(session));
    sessions.push(session);
    return session;
}

function activateSession(session) {
    while (!popup.hidden) closePanel();
    panelStack.length = 0;
    activeSession = session;
    worker = session.worker;
    const nextFrame = session.frame;
    frame = null;
    frameId = session.frameId;
    documentVersion++;
    invalidateDownload();
    if (nextFrame) renderFrame(nextFrame, sessionLabel(session), frameId);
    else {
        filename.textContent = session.file?.name ?? "hiewbie";
        viewport.replaceChildren();
        position.textContent = "";
        status.textContent = session.file ? "Opening the local file…" : "Loading the editor…";
        updateKeys();
    }
}

function sessionLabel(session) {
    if (!session.file) return "hiewbie";
    const duplicates = sessions.filter((candidate) => candidate.file?.name === session.file.name);
    return duplicates.length > 1 ? `${session.file.name} [${session.id}]` : session.file.name;
}

function startSession(file, activate = true) {
    const retained = sessions.filter((session) => session.file);
    if (retained.length >= MAX_SESSIONS) {
        status.textContent = `The browser retains at most ${MAX_SESSIONS} files. Close one first.`;
        return null;
    }
    const bootstrap = sessions.find((session) => !session.file && session.ready && !session.frame);
    const session = bootstrap ?? createSession(file);
    session.file = file;
    if (activate) activateSession(session);
    if (session.ready) session.worker.postMessage({ kind: "open", file, discard: true, viewport: size() });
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

function send(action, args = {}) {
    if (!activeSession || !frame || exporting || (frame.replaying && action !== "resize")) {
        return Promise.resolve(null);
    }
    if (["key", "undo", "redo", "restore", "restore_previous", "assembly", "assembly_apply", "discard", "begin", "run_extension"].includes(action)) {
        invalidateDownload();
    }
    const requestId = nextRequestId++;
    const session = activeSession;
    const response = new Promise((resolve) => session.callbacks.set(requestId, resolve));
    worker.postMessage({ kind: "command", command: { action, ...args }, requestId });
    return response;
}

function openFiles(files, discard = false) {
    files = [...files];
    if (!files.length) return;
    const retained = sessions.filter((session) => session.file).length;
    if (files.length > MAX_SESSIONS - retained) {
        status.textContent = `The browser retains at most ${MAX_SESSIONS} files. Close one first.`;
        return;
    }
    const open = () => {
        const opened = files.map((file) => startSession(file, false));
        activateSession(opened[0]);
    };
    if (!activeSession?.file) {
        const first = files.shift();
        activeSession.file = first;
        if (activeSession.ready) activeSession.worker.postMessage({ kind: "open", file: first, discard: true, viewport: size() });
        for (const file of files) startSession(file, false);
        return;
    }
    if (frame?.dirty && !discard) {
        protectDirty("open another file", open, () => {
            send("discard");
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
    if (ready && !exporting && !frame?.replaying) fileInput.click();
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

function switchSession(target) {
    if (!target || target === activeSession || exporting) return;
    const activate = () => activateSession(target);
    if (frame?.dirty) {
        protectDirty("switch file", activate, () => {
            send("discard");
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
        session.frame = null;
        frame = null;
        session.worker.postMessage({ kind: "open", file: session.file, discard: true, viewport: size() });
        status.textContent = "Reloading the selected File object…";
    };
    if (frame?.dirty) {
        protectDirty("reload file", () => {}, reload, "Keep current session", reload);
    } else reload();
}

function closeSession() {
    const session = activeSession;
    if (!session?.file || exporting) return;
    const close = () => {
        const index = sessions.indexOf(session);
        session.worker.terminate();
        sessions.splice(index, 1);
        const next = sessions.filter((candidate) => candidate.file).at(Math.max(0, index - 1))
            ?? sessions[0] ?? createSession();
        activateSession(next);
    };
    if (frame?.dirty) {
        protectDirty("close file", () => {}, close, "Keep current session", close);
    } else close();
}

function showFileSessions() {
    if (!ready || exporting) return;
    const entries = sessions.filter((session) => session.file).map((session) => {
        const label = `${session === activeSession ? "▶" : " "} ${sessionLabel(session)}${session.frame?.dirty ? " *" : ""}`;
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
let assemblyPanel = null;
let calculatorPanel = null;
let analysisPanel = null;
let offsetPanel = null;
let assemblyTicket = 0;
let calculatorTicket = 0;
let pendingAssemblySeed = null;
let integerPanel = null;
let integerTicket = 0;

const integerEditors = [
    ["byte-bits", "Byte bits"],
    ["word-bits", "Word bits"],
    ["dword-bits", "Dword bits"],
    ["dword-value", "Dword value"],
    ["qword-value", "Qword value"],
];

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
            if (cell.text !== before?.text) span.textContent = cell.text;
        }
        while (row.children.length > cells.length) row.lastElementChild.remove();
    }
    while (viewport.children.length > lines.length) viewport.lastElementChild.remove();
}

function renderFrame(next, name, id) {
    if (downloadKind === "patch" && frame && next.generation !== frame.generation) {
        invalidateDownload();
    }
    renderViewport(next.lines, frame?.lines ?? []);
    frame = next;
    frameId = id;
    filename.textContent = name;
    const { mode, profile, cursor, editing, dirty, ascii_input: asciiInput } = frame;
    const access = editing ? (asciiInput && mode === "Hex" ? "ASCII" : "EDITMODE") : "--------";
    position.textContent = `↓ ${editing ? "FWO" : "FRO"} ${access} ${dirty ? "*" : " "} ${mode} ${mode === "Decode" ? profile : ""} ${cursor}│hiewbie`;
    renderReferencePanel(frame.reference_page);
    renderAssemblySeed(frame.assembly_seed);
    renderAssemblyReview(frame.assembly_review);
    renderIntegerReview(frame.integer_review);
    renderCalculator(frame.calculator);
    renderAnalysis(frame.analysis);
    renderOffsetTable(frame.offset_table);
    if (!exporting && (download.hidden || downloadKind === "screen")) status.textContent = frame.status;
    updateKeys();
}

function handleWorkerMessage(session, data) {
    switch (data.kind) {
    case "ready":
        if (data.catalog.schema_version !== 1 || !Array.isArray(data.catalog.commands)) {
            status.textContent = "The browser command catalog has an unsupported format.";
            return;
        }
        if (!commandCatalog.length) {
            commandCatalog = data.catalog.commands.slice().sort((left, right) => left.id.localeCompare(right.id));
        }
        session.ready = true;
        ready = true;
        if (session.file && !session.frame) {
            session.worker.postMessage({ kind: "open", file: session.file, discard: true, viewport: size() });
        } else if (session === activeSession) {
            status.textContent = "F9 Files · Choose a local binary";
            updateKeys();
            terminal.focus();
        }
        break;
    case "opened":
        if (session === activeSession) {
            documentVersion++;
            invalidateDownload();
        }
        break;
    case "frame":
        session.frame = data.frame;
        session.frameId = data.frameId;
        if (data.requestId != null) {
            session.callbacks.get(data.requestId)?.(data.frame);
            session.callbacks.delete(data.requestId);
        }
        if (session === activeSession) renderFrame(data.frame, sessionLabel(session), data.frameId);
        break;
    case "confirm_open":
        if (session !== activeSession) break;
        openPanel("Discard pending edits?", [button("Discard and open", () => {
            closePanel();
            invalidateDownload();
            session.worker.postMessage({ kind: "open", file: data.file, discard: true, viewport: size() });
        }), button("Cancel", closePanel)]);
        break;
    case "exporting":
        if (session !== activeSession) break;
        exporting = true;
        if (!exportCanceled) status.textContent = "Preparing a patched copy · Esc cancels";
        updateKeys();
        break;
    case "export_canceled":
        if (session !== activeSession) break;
        exporting = false;
        pendingAfterDownload = undefined;
        status.textContent = "Download preparation canceled";
        updateKeys();
        break;
    case "export_failed":
        if (session !== activeSession) break;
        exporting = false;
        pendingAfterDownload = undefined;
        updateKeys();
        break;
    case "download":
        if (session !== activeSession) break;
        exporting = false;
        invalidateDownload(false);
        if (exportCanceled) {
            pendingAfterDownload = undefined;
            status.textContent = "Download preparation canceled";
            updateKeys();
            break;
        }
        offerDownload(data.blob, `${data.name}.patched`, "patch");
        updateKeys();
        break;
    case "screen_download":
        if (session === activeSession && data.version === documentVersion && !exporting) {
            invalidateDownload();
            offerDownload(data.blob, `${data.name}.screen.txt`, "screen");
        }
        break;
    case "screen_unavailable":
        if (session === activeSession && data.version === documentVersion && !exporting) {
            status.textContent = "The screen changed. Press Alt+P again.";
        }
        break;
    case "error":
        if (data.requestId != null) {
            session.callbacks.get(data.requestId)?.(null);
            session.callbacks.delete(data.requestId);
        }
        if (session !== activeSession) break;
        exporting = false;
        status.textContent = data.text;
        updateKeys();
        break;
    }
}

function handleWorkerError(session) {
    if (session !== activeSession) return;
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

function openPanel(title, controls, mode = false) {
    closeIntegerReview();
    if (!popup.hidden) {
        const active = document.activeElement;
        panelStack.push({
            title: dialogTitle.textContent,
            controls: [...dialogForm.childNodes],
            onsubmit: dialogForm.onsubmit,
            mode: popup.classList.contains("mode"),
            modes,
            active,
            selectionStart: active?.selectionStart,
            selectionEnd: active?.selectionEnd,
            selectionDirection: active?.selectionDirection,
        });
    }
    pendingAssemblySeed = null;
    dialogTitle.textContent = title;
    dialogForm.replaceChildren(...controls);
    dialogForm.onsubmit = null;
    popup.classList.toggle("mode", mode);
    popup.hidden = false;
    modes = controls.filter((control) => control.getAttribute?.("role") === "option");
    extensionMenu.inert = true;
    keys.inert = true;
    download.inert = true;
    const active = dialogForm.querySelector('[aria-selected="true"], input:not([type="checkbox"]):not([hidden]), select, button:not(:disabled)');
    (dialogForm.querySelector('[aria-selected="true"]') ?? active)?.focus();
}

function closePanel() {
    closeIntegerReview();
    pendingAssemblySeed = null;
    const previous = panelStack.pop();
    if (previous) {
        dialogTitle.textContent = previous.title;
        dialogForm.replaceChildren(...previous.controls);
        dialogForm.onsubmit = previous.onsubmit;
        popup.classList.toggle("mode", previous.mode);
        modes = previous.modes;
        previous.active?.focus();
        if (typeof previous.selectionStart === "number") {
            previous.active?.setSelectionRange?.(
                previous.selectionStart,
                previous.selectionEnd,
                previous.selectionDirection,
            );
        }
        return;
    }
    closeAssemblyReview();
    popup.hidden = true;
    dialogForm.onsubmit = null;
    modes = [];
    extensionMenu.inert = false;
    keys.inert = false;
    download.inert = false;
    terminal.focus();
}

function closePanelStack() {
    panelStack.length = 0;
    closePanel();
}

function closeReferences() {
    send("named", { id: "analysis.close-reference-list" });
    closePanel();
    referencePanel = null;
}

function renderReferencePanel(page) {
    if (!page) {
        if (referencePanel) closePanel();
        referencePanel = null;
        return;
    }
    const changePage = (backward) => send("named", { id: "analysis.reference-page", arguments: { backward } });
    if (!referencePanel) {
        const replacesCommandCatalog = !popup.hidden && dialogTitle.textContent === "Commands";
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

const promptEncoder = new TextEncoder();
const unsafePromptInput = /[\u0000-\u001f\u007f-\u009f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/u;

function bindDataOnlyPaste(field, error, validatePaste = () => true) {
    field.addEventListener("input", () => { error.hidden = true; });
    field.addEventListener("paste", (event) => {
        event.preventDefault();
        const pasted = event.clipboardData?.getData("text/plain");
        if (!pasted) return;
        const start = field.selectionStart;
        const end = field.selectionEnd;
        const value = field.value.slice(0, start) + pasted + field.value.slice(end);
        let message;
        if (pasted.length > field.maxLength || promptEncoder.encode(value).length > field.maxLength) {
            message = "Paste exceeds the field limit";
        } else if (unsafePromptInput.test(pasted)) {
            message = "Paste contains control characters";
        } else if (!validatePaste(pasted, value)) {
            message = "Paste is outside the active field syntax";
        }
        if (message) {
            error.textContent = message;
            error.hidden = false;
        } else {
            field.setRangeText(pasted, start, end, "end");
            error.hidden = true;
        }
    });
}

function inputPanel(title, label, initial, action, options = [], validatePaste = () => true,
    waitForResult = true) {
    const entry = input(label, initial);
    const error = document.createElement("div");
    error.setAttribute("role", "alert");
    error.hidden = true;
    bindDataOnlyPaste(entry.field, error, validatePaste);
    openPanel(title, [entry.wrapper, ...options.map((entry) => entry.wrapper), error,
        button("Enter", null, "submit"), button("Esc", closePanel)]);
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
        if (!dialogForm.contains(entry.field)) return;
        submit.disabled = false;
        if (!next) return;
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

function goto() {
    if (frame && !frame.searching) {
        inputPanel("Goto", "Offset", frame.cursor, (input) => send("goto", { input }),
            [], (text) => /^[ -~]*$/.test(text));
    }
}

function search() {
    if (!frame || frame.searching || frame.editing) return;
    const draft = activeSession.searchDraft ?? { input: "", hex: frame.mode !== "Text" };
    const hex = option("Hex bytes (? masks)", draft.hex);
    const instructions = option("Instructions (/ separated)", draft.instructions);
    const byByte = option("Instruction search by byte", draft.byByte);
    const backward = option("Backward", draft.backward);
    const insensitive = option("Ignore ASCII case", draft.insensitive);
    const block = option("Marked block only", draft.block);
    inputPanel("Search", "Find", draft.input, (input) => {
        const nextDraft = {
            input,
            hex: hex.field.checked,
            instructions: instructions.field.checked,
            byByte: byByte.field.checked,
            backward: backward.field.checked,
            insensitive: insensitive.field.checked,
            block: block.field.checked,
        };
        let response;
        if (instructions.field.checked) {
            response = send("instruction_search", {
                input,
                by_byte: byByte.field.checked,
                backward: backward.field.checked,
            });
        } else {
            response = send("search", {
                input, hex: hex.field.checked, backward: backward.field.checked,
                insensitive: insensitive.field.checked, block: block.field.checked,
            });
        }
        return response.then((next) => {
            if (next && !next.request_failed) activeSession.searchDraft = nextDraft;
            return next;
        });
    }, [hex, instructions, byByte, backward, insensitive, block], (text) =>
        instructions.field.checked || !hex.field.checked || /^[0-9a-f? ]*$/i.test(text));
    dialogForm.append(button("Repeat previous search", () => {
        closePanel();
        repeatSearch();
    }));
}

function repeatSearch() {
    if (frame && !frame.editing && !frame.searching) send("search_repeat");
}

function canEditInteger() {
    return frame?.editing && frame.mode === "Hex" && !frame.replaying && !frame.searching && !exporting;
}

function chooseInteger() {
    if (!canEditInteger()) return;
    const choices = integerEditors.map(([editor, label]) => button(label, () => {
        closePanel();
        openInteger(editor);
    }));
    openPanel("Numeric edit", [...choices, button("Cancel", closePanel)]);
}

function openInteger(editor) {
    if (!canEditInteger()) return;
    const title = integerEditors.find(([id]) => id === editor)[1];
    const summary = document.createElement("p");
    const error = document.createElement("p");
    error.setAttribute("role", "alert");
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
        error.textContent = "";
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
        fields[0].field.focus();
    } else {
        const { wrapper, field } = input("Value", review.value);
        field.maxLength = 64;
        field.addEventListener("paste", (event) => {
            const data = event.clipboardData?.getData("text/plain") ?? "";
            const length = field.value.length - (field.selectionEnd - field.selectionStart) + data.length;
            if (!/^[\x20-\x7e]*$/.test(data) || length > field.maxLength) {
                event.preventDefault();
                panel.error.textContent = "Paste up to 64 printable characters.";
            }
        });
        panel.value = () => field.value;
        panel.contents.replaceChildren(wrapper);
        field.focus();
        field.select();
    }
}

function reverseSearch() {
    if (frame && !frame.editing && !frame.searching) send("search_reverse");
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
    return inputPanel("Assembler", "Instruction", source, openAssemblyReview, [], () => true, false);
}

function renderAssemblySeed(seed) {
    const pending = pendingAssemblySeed;
    if (!pending || seed?.ticket !== pending.ticket) return;
    pendingAssemblySeed = null;
    if (pending.documentVersion !== documentVersion || pending.frame.cursor !== frame.cursor ||
        pending.frame.generation !== frame.generation || pending.frame.profile !== frame.profile ||
        !frame.editing || frame.mode !== "Decode" || pending.field.value !== "") return;
    pending.field.value = seed.source;
    pending.field.select();
}

function openAssemblyReview(source) {
    const candidate = document.createElement("select");
    const encoding = document.createElement("label");
    encoding.append("Encoding", candidate);
    const span = input("Span (bytes)");
    span.field.type = "number";
    span.field.min = "1";
    span.field.max = "65536";
    const pad = option("Pad with NOPs");
    const address = document.createElement("div");
    const comparison = document.createElement("pre");
    comparison.className = "assembly-comparison";
    const error = document.createElement("div");
    error.setAttribute("role", "alert");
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
        if (!span.field.reportValidity()) return;
        panel.ticket = ++assemblyTicket;
        send("assembly_review", {
            ticket: panel.ticket,
            input: source,
            candidate: Number(candidate.value),
            span: span.field.value === "" ? null : span.field.valueAsNumber,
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

function showTextOptions() {
    if (!frame || frame.mode !== "Text" || frame.editing || frame.searching) return;
    const encoding = document.createElement("select");
    for (const [value, label] of [
        ["auto", "Auto"], ["cp437", "CP437"], ["cp866", "CP866"],
        ["utf8", "UTF-8"], ["utf16-le", "UTF-16LE"], ["utf16-be", "UTF-16BE"],
    ]) encoding.append(new Option(label, value));
    encoding.value = frame.text.encoding;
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
    detected.textContent = `Resolved: ${frame.text.resolved_encoding}`;
    openPanel("Text presentation", [encodingLabel, lineFeedLabel, wrap.wrapper, tabs.wrapper,
        detected, button("Apply", null, "submit"), button("Esc", closePanel)]);
    dialogForm.onsubmit = (event) => {
        event.preventDefault();
        send("text_options", {
            encoding: encoding.value,
            line_feed: lineFeed.value,
            wrap: wrap.field.checked,
            tabs: tabs.field.checked,
        });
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
    bindDataOnlyPaste(expression.field, error, (pasted) => /^[ -~]*$/.test(pasted));
    const evaluate = button("Evaluate", null, "submit");
    calculatorPanel = { ticket: 0, expression: expression.field, result, error, evaluate };
    openPanel("Calculator", [expression.wrapper, checked.wrapper, result, error, evaluate,
        button("Esc", closeCalculator)]);
    expression.field.select();
    dialogForm.onsubmit = (event) => {
        event.preventDefault();
        const ticket = ++calculatorTicket;
        calculatorPanel.ticket = ticket;
        evaluate.disabled = true;
        send("calculate", { ticket, input: expression.field.value, checked: checked.field.checked });
    };
}

function closeCalculator() {
    calculatorPanel = null;
    closePanel();
}

function renderCalculator(calculator) {
    const panel = calculatorPanel;
    if (!panel || !calculator || calculator.ticket !== panel.ticket) return;
    const title = calculator.checked ? "Calculator [checked i64]" : "Calculator";
    if (dialogForm.contains(panel.expression)) {
        dialogTitle.textContent = title;
    } else {
        const owner = panelStack.find((entry) => entry.controls.some((control) =>
            control.contains?.(panel.expression)));
        if (owner) owner.title = title;
    }
    panel.evaluate.disabled = false;
    panel.result.textContent = calculator.value ?? "";
    panel.error.textContent = calculator.error ?? "";
    panel.error.hidden = !calculator.error;
    if (calculator.error_column) {
        const column = Math.max(0, calculator.error_column - 1);
        panel.expression.setSelectionRange(column, column);
        panel.expression.focus();
    }
}

function hideAnalysis() {
    analysisPanel = null;
    closePanel();
}

function closeAnalysis() {
    send("inspect", { visible: false });
    hideAnalysis();
}

function showAnalysis(request = true) {
    if (!frame || frame.editing || frame.searching || frame.replaying || exporting) return;
    const summary = document.createElement("div");
    summary.className = "analysis-summary";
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
    recordPage.setAttribute("aria-live", "polite");
    const previousRecords = button("Previous records", () => {
        const page = Math.max(0, (analysisPanel?.data?.record_page ?? 0) - 1);
        send("inspect", { visible: true, record_page: page });
    });
    const nextRecords = button("Next records", () => {
        const page = (analysisPanel?.data?.record_page ?? 0) + 1;
        send("inspect", { visible: true, record_page: page });
    });
    const slices = document.createElement("select");
    slices.setAttribute("aria-label", "Universal binary member");
    const profile = document.createElement("select");
    profile.setAttribute("aria-label", "Decode architecture");
    for (const [value, label] of [
        ["", "Auto"], ["x86-16", "x86 16-bit"], ["x86-32", "x86 32-bit"],
        ["x86-64", "x86 64-bit"], ["arm", "ARM"], ["thumb", "Thumb"],
        ["aarch64", "AArch64"],
    ]) profile.append(new Option(label, value));
    const profileLabel = document.createElement("label");
    profileLabel.append("Profile", profile);
    const revision = document.createElement("select");
    for (const [value, label] of [["", "Unrestricted ARM"], ["armv6", "Armv6"], ["armv6t2", "Armv6T2"]]) {
        revision.append(new Option(label, value));
    }
    const revisionLabel = document.createElement("label");
    revisionLabel.append("ARM revision", revision);
    const endian = document.createElement("select");
    for (const [value, label] of [["", "Declared byte order"], ["little", "Little endian"], ["big", "Big endian"]]) {
        endian.append(new Option(label, value));
    }
    const endianLabel = document.createElement("label");
    endianLabel.append("Instruction order", endian);
    const goRecord = button("Go to record", async () => {
        if (records.selectedIndex >= 0) {
            const next = await send("inspect_navigate", {
                index: Number(records.value), target: false, token: analysisPanel.data.token,
            });
            if (next?.request_failed) problem.textContent = next.status;
            else hideAnalysis();
        }
    });
    const goTarget = button("Go to target", async () => {
        if (records.selectedIndex >= 0) {
            const next = await send("inspect_navigate", {
                index: Number(records.value), target: true, token: analysisPanel.data.token,
            });
            if (next?.request_failed) problem.textContent = next.status;
            else hideAnalysis();
        }
    });
    analysisPanel = {
        summary, problem, fields, records, recordDetail, recordPage, previousRecords, nextRecords,
        slices, profile, revision, endian, goRecord, goTarget,
    };
    profile.addEventListener("change", () => {
        send("named", { id: "analysis.set-architecture", arguments: { mode: profile.value || null } });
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
        const selected = analysisPanel?.data?.records[records.selectedIndex];
        recordDetail.textContent = selected
            ? `${selected.name} · ${selected.kind} · ${selected.status} · ${selected.detail}`
            : "";
        goRecord.disabled = !selected;
        goTarget.disabled = !selected?.target_offset;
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
    openPanel("Executable inspection", [summary, problem, profileLabel, revisionLabel, endianLabel,
        slices, fields, records, recordDetail,
        previousRecords, recordPage, nextRecords,
        goRecord, goTarget, offsets, base, fileOffsets, button("Esc", closeAnalysis)]);
    if (request) send("inspect", { visible: true });
}

function renderAnalysis(analysis) {
    if (!analysis) return;
    if (!analysisPanel) showAnalysis(false);
    const panel = analysisPanel;
    if (!panel) return;
    panel.data = analysis;
    panel.summary.textContent = analysis.raw
        ? `Raw bytes · ${analysis.slice_length} bytes · ${analysis.profile || "profile not selected"}`
        : `${analysis.format} · ${analysis.machine} · ${analysis.bitness}-bit · ${analysis.endian} · ${analysis.profile}`
            + `${analysis.entry ? ` · entry ${analysis.entry}` : ""}`;
    panel.problem.textContent = analysis.problem ?? "";
    panel.problem.hidden = !analysis.problem;
    panel.fields.replaceChildren(...analysis.fields.map((field) =>
        new Option(`${field.offset}+${field.length}  ${field.name} = ${field.value}`)));
    panel.records.replaceChildren(...analysis.records.map((record) =>
        new Option(`${record.record_offset}+${record.record_length}  ${record.name} · ${record.kind} · ${record.status}`, record.index)));
    panel.records.value = String(analysis.selected_record);
    panel.slices.replaceChildren(...analysis.slices.map((slice) =>
        new Option(`${slice.index}: ${slice.machine} ${slice.offset}+${slice.length}`, slice.index,
            false, slice.selected)));
    panel.slices.hidden = analysis.slices.length === 0;
    panel.profile.value = analysis.profile_mode ?? "";
    panel.revision.value = analysis.arm_revision ?? "";
    panel.endian.value = analysis.instruction_order ?? "";
    panel.recordPage.textContent = analysis.record_pages
        ? `Page ${analysis.record_page + 1} of ${analysis.record_pages} · ${analysis.record_total} records`
        : "No records";
    panel.previousRecords.disabled = analysis.record_page === 0;
    panel.nextRecords.disabled = analysis.record_page + 1 >= analysis.record_pages;
    const selected = analysis.records[panel.records.selectedIndex];
    panel.recordDetail.textContent = selected
        ? `${selected.name} · ${selected.kind} · ${selected.status} · ${selected.detail}`
        : "";
    panel.goRecord.disabled = !selected;
    panel.goTarget.disabled = !selected?.target_offset;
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
    inputPanel("Display base", "Base or current=target", frame.display_base, (expression) =>
        send("named", { id: "view.set-display-base", arguments: { expression } }),
    [], (text) => /^[ -~]*$/.test(text));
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
            await send("bookmark", { operation: "select", slot: Number(slots.value) });
            await send("bookmark", { operation: "delete" });
            closePanel();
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
    load.accept = ".hxe,text/plain";
    load.hidden = true;
    load.addEventListener("change", async () => {
        const file = load.files[0];
        if (!file) return;
        closePanel();
        if (file.size > 1024) {
            status.textContent = "Extension manifests are limited to 1024 bytes.";
            return;
        }
        // A slow read must not register a manifest in a different document.
        const opened = documentVersion;
        try {
            // Preserve a BOM so the same manifest grammar applies on both frontends.
            const input = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true })
                .decode(await file.arrayBuffer());
            if (opened === documentVersion) send("register_extension", { input });
        } catch {
            if (opened === documentVersion) status.textContent = "Cannot read the UTF-8 extension manifest.";
        }
    });
    const note = document.createElement("div");
    note.textContent = frame.block_marked
        ? "Original Windows HEM loader unavailable"
        : "Press * at both ends of a block. Original Windows HEM loader unavailable.";
    const entries = frame.extensions.map((name, index) => {
        const entry = button(name, () => {
            closePanel();
            send("run_extension", { index });
        });
        entry.disabled = !frame.block_marked || frame.mode === "Text";
        return entry;
    });
    openPanel("Extensions", [...entries, button("Load manifest", () => load.click()), load, note,
        button("Esc", closePanel)]);
}

function offerDownload(blob, name, kind) {
    downloadKind = kind;
    downloadUrl = URL.createObjectURL(blob);
    download.href = downloadUrl;
    download.download = name;
    download.hidden = false;
    download.textContent = kind === "screen" ? "Download screen" : "Download patched copy";
    status.textContent = kind === "screen" ? "Screen ready to download" : "Patched copy ready to download";
}

function saveScreen() {
    if (frame && !exporting) {
        worker.postMessage({ kind: "screen", frameId, version: documentVersion });
    }
}

const browserActions = new Map([
    ["open-file", chooseFile],
    ["download-copy", startExport],
    ["download-screen", saveScreen],
    ["assembler", assemble],
    ["integer", chooseInteger],
    ["extensions", showExtensions],
    ["help", showHelp],
    ["search", search],
    ["repeat-search", repeatSearch],
    ["reverse-search", reverseSearch],
    ["calculator", showCalculator],
    ["text-options", showTextOptions],
    ["analysis", showAnalysis],
    ["offset-table", showOffsetTable],
    ["display-base", showDisplayBase],
    ["file-sessions", showFileSessions],
    ["next-session", () => cycleSession(1)],
    ["previous-session", () => cycleSession(-1)],
    ["reload-file", reloadSession],
    ["close-file", closeSession],
]);

function commandRestriction(command) {
    if (command.browser === "unsupported") return command.reason;
    if (command.browser === "download-copy" && !frame.editing) return "Enter edit mode first.";
    if (command.browser === "assembler" && (!frame.editing || frame.mode !== "Decode")) {
        return "The assembler requires Decode edit mode.";
    }
    if (command.browser === "integer" && !canEditInteger()) return "Enter Hex edit mode first.";
    if (command.browser === "extensions" && frame.editing) return "Leave edit mode before opening Extensions.";
    if (["next-session", "previous-session"].includes(command.browser)
        && sessions.filter((session) => session.file).length < 2) return "Open another local file first.";
    if (["reload-file", "close-file"].includes(command.browser) && !activeSession?.file) {
        return "Open a local file first.";
    }
    return "";
}

function showCommands() {
    if (!frame || frame.searching || exporting) return;
    const selector = document.createElement("select");
    const commandLabel = document.createElement("label");
    commandLabel.append("Command", selector);
    const placeholder = document.createElement("option");
    placeholder.textContent = "Select a command";
    placeholder.value = "";
    placeholder.disabled = true;
    placeholder.selected = true;
    selector.append(placeholder);
    for (const command of commandCatalog) {
        const item = document.createElement("option");
        item.value = command.id;
        item.textContent = command.id;
        selector.append(item);
    }

    const description = document.createElement("div");
    const argumentInfo = document.createElement("div");
    const argumentsInput = input("Arguments (JSON)", "{}");
    argumentsInput.field.maxLength = 8192;
    const note = document.createElement("div");
    note.setAttribute("role", "alert");
    bindDataOnlyPaste(argumentsInput.field, note, (_pasted, value) => {
        try {
            const parsed = JSON.parse(value);
            return parsed && typeof parsed === "object" && !Array.isArray(parsed);
        } catch {
            return false;
        }
    });
    const run = button("Run", null, "submit");
    run.disabled = true;
    argumentsInput.wrapper.hidden = true;
    let selected;
    const version = documentVersion;

    selector.addEventListener("change", () => {
        selected = commandCatalog.find((command) => command.id === selector.value);
        const restriction = commandRestriction(selected);
        description.textContent = selected.description;
        argumentInfo.replaceChildren(...selected.arguments.map((argument) => {
            const line = document.createElement("div");
            line.textContent = [
                argument.name,
                argument.kind,
                argument.required ? "" : "(optional)",
                argument.choices?.join(", "),
            ].filter(Boolean).join(" ");
            return line;
        }));
        const acceptsArguments = selected.browser === "editor" && selected.arguments.length > 0;
        argumentsInput.wrapper.hidden = !acceptsArguments;
        argumentsInput.field.value = "{}";
        note.textContent = restriction;
        note.hidden = !restriction;
        run.disabled = Boolean(restriction);
    });
    openPanel("Commands", [commandLabel, description, argumentInfo, argumentsInput.wrapper,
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
        if (selected.browser === "editor") {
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
            closePanelStack();
        } else {
            const action = browserActions.get(selected.browser);
            if (action) {
                closePanelStack();
                action();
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

function showHelp() {
    const descriptions = [
        "Ctrl+T opens numeric editors in Hex edit.",
        "F9 Files · Open a local file",
        "F4 Mode · Text, Hex, Decode",
        "F5 Goto · File offset, relative offset or mapped address",
        "F6 in Hex or Decode · Find references. Ctrl+F6 continues.",
        "F7 Search · Text, hexadecimal bytes, or instructions",
        "Shift+F7 or Ctrl+R repeats the previous search. The Search dialog also offers Repeat previous search.",
        "F11 or Ctrl+N Hem · Portable extensions. Press * at each block endpoint in Hex or Decode.",
        "F3 Edit · F9 prepares a download · Esc discards",
        "In Hex edit, Tab switches byte entry columns.",
        "In Decode, a branch label follows the target and 0 returns.",
        "Ctrl+O opens one or more files. Ctrl+H lists sessions; Ctrl+F11/F12 cycles them.",
        "Ctrl+S prepares a patched copy.",
        "Alt+P prepares a screen download.",
        "The function bar also works with Tab and Enter.",
        "Downloads create a separate copy. The input stays local.",
        "Text presentation supports CP437, CP866, UTF-8, UTF-16, line feeds, tabs, wrapping, and horizontal scrolling.",
        "Alt+= or Ctrl+K opens Calculator. Expressions use the shared 64-bit evaluator and can read :le/:be values at file offsets.",
    ];
    const list = document.createElement("div");
    const context = document.createElement("div");
    context.className = "context-help";
    const state = frame?.editing ? `${frame.mode} edit` : frame?.searching ? "active search" : frame?.mode ?? "no document";
    const heading = document.createElement("strong");
    heading.textContent = `Current context: ${state}`;
    context.append(heading);
    for (const [index, [label, action]] of keySlots().entries()) {
        if (!label) continue;
        const line = document.createElement("div");
        line.textContent = `F${index + 1} ${label} — ${action ? "available" : "unavailable in this context"}`;
        context.append(line);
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
    const commands = button("Commands", showCommands);
    commands.disabled = !frame || frame.searching || frame.replaying || exporting;
    const macro = button("Play macro", showMacro);
    macro.disabled = !frame || frame.editing || frame.searching || frame.replaying || exporting;
    const numeric = button("Numeric edit", chooseInteger);
    numeric.disabled = !canEditInteger();
    const calculator = button("Calculator", showCalculator);
    calculator.disabled = !frame || frame.searching || frame.replaying || exporting;
    const bookmarks = button("Bookmarks", showBookmarks);
    bookmarks.disabled = !frame || frame.searching || frame.replaying || exporting;
    openPanel("Help", [
        context, list, capture, commands, calculator, bookmarks, macro, numeric, button("Esc", closePanel),
    ]);
}

function startExport() {
    if (!frame?.editing || frame.replaying || exporting) return;
    invalidateDownload(false);
    exporting = true;
    exportCanceled = false;
    status.textContent = "Preparing a patched copy · Esc cancels";
    updateKeys();
    worker.postMessage({ kind: "export" });
}

function cancelOperation() {
    if (exporting) exportCanceled = true;
    worker.postMessage({ kind: "cancel" });
}

function keySlots() {
    if (exporting || frame?.searching || frame?.replaying) {
        return [...Array.from({ length: 9 }, () => ["", false]),
            ["Cancel", cancelOperation]];
    }
    if (frame?.editing) {
        const code = frame.mode === "Decode";
        return [
            ["Help", showHelp], [code ? "Asm" : "", code && assemble],
            ["Undo", () => send("begin")],
            ["Byte", !code && (() => openInteger("byte-bits"))],
            ["Word", !code && (() => openInteger("word-bits"))],
            ["Dword", !code && (() => openInteger("dword-bits"))],
            ["Crypt", false], ["Xor", false],
            ["Update", startExport], ["Trunc", false],
        ];
    }
    const text = frame?.mode === "Text";
    return [
        ["Help", ready && showHelp], [text ? (frame.text.wrap ? "Unwrap" : "Wrap") : "PutBlk", text && toggleTextWrap],
        [text ? "" : "Edit", frame && !text && (() => send("begin"))],
        ["Mode", frame && selectMode], ["Goto", frame && goto],
        [text ? "LnFeed" : frame?.mode === "Decode" ? "Refer" : "DatRef", text ? showTextOptions : frame && (() => {
            terminal.focus();
            send("named", { id: "analysis.find-references" });
        })],
        ["Search", frame && search],
        [text ? "Table" : "Header", text ? showTextOptions : frame && showAnalysis], ["Files", ready && showFileSessions], ["Quit", false],
    ];
}

function updateKeys() {
    extensionMenu.disabled = !frame || frame.editing || frame.searching || frame.replaying || exporting;
    keySlots().forEach(([label, action], index) => {
        const node = keys.children[index];
        node.lastChild.textContent = label;
        node.disabled = !action;
        node.setAttribute("aria-label", `F${index + 1} ${label}`);
    });
}

for (let index = 0; index < 10; index++) {
    const node = button("", () => {
        const action = keySlots()[index][1];
        if (action) action();
    });
    const number = document.createElement("span");
    number.className = "number";
    number.textContent = String(index + 1);
    node.append(number, document.createElement("span"));
    keys.append(node);
}

extensionMenu.addEventListener("click", showExtensions);

function pointerAvailable(event) {
    return frame && popup.hidden && !exporting && !frame.searching && !frame.replaying
        && !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;
}

function pointerHit(event) {
    const hit = pointerHits.get(event.target);
    if (!hit || !frame.editing || hit.column !== "high" || event.target.textContent.length !== 2) return hit;
    const bounds = event.target.getBoundingClientRect();
    return event.clientX >= bounds.left + bounds.width / 2 ? { ...hit, column: "low" } : hit;
}

function sendPointer(action, args = {}) {
    worker.postMessage({ kind: "pointer", frameId, command: { action, ...args } });
}

viewport.addEventListener("pointerdown", (event) => {
    pointerPress = undefined;
    if (!pointerAvailable(event) || !event.isPrimary) return;
    if (event.button === 1 && !frame.editing) {
        event.preventDefault();
        sendPointer("pointer_return");
    }
    const hit = pointerHit(event);
    if (event.button !== 0 || !hit) return;
    event.preventDefault();
    terminal.focus({ preventScroll: true });
    pointerPress = { id: event.pointerId, frameId, hit };
});

viewport.addEventListener("pointerup", (event) => {
    const press = pointerPress;
    pointerPress = undefined;
    if (!pointerAvailable(event) || !press || press.id !== event.pointerId || press.frameId !== frameId) return;
    const hit = pointerHit(event);
    if (event.button !== 0 || !hit) return;
    if (press.hit.offset === hit.offset && press.hit.column === hit.column) {
        sendPointer("point", { hit });
    } else if (press.hit.offset !== hit.offset && !frame.editing && frame.mode !== "Text") {
        sendPointer("point", { hit, anchor: press.hit.offset });
    }
});

for (const name of ["pointercancel", "pointerleave"]) {
    viewport.addEventListener(name, () => { pointerPress = undefined; });
}

viewport.addEventListener("wheel", (event) => {
    pointerPress = undefined;
    if (!pointerAvailable(event) || event.deltaY === 0) return;
    const page = event.target.classList.contains("edge");
    if (event.target === viewport) return;
    event.preventDefault();
    sendPointer("move", { direction: Math.sign(event.deltaY), row: true, page });
}, { passive: false });

terminal.addEventListener("keydown", (event) => {
    if (event.isComposing || event.metaKey) return;
    const { key } = event;
    if (event.altKey) {
        if (!event.ctrlKey && !event.shiftKey && (key === "F3" || key === "F4") &&
            popup.hidden && canEditInteger()) {
            event.preventDefault();
            openInteger(key === "F3" ? "dword-value" : "qword-value");
            return;
        }
        if (!event.ctrlKey && !event.shiftKey && key.toLowerCase() === "p"
            && frame && !frame.replaying && !exporting && popup.hidden) {
            event.preventDefault();
            saveScreen();
        } else if (!event.ctrlKey && !event.shiftKey && key === "="
            && frame && !frame.searching && !frame.replaying && !exporting && popup.hidden) {
            event.preventDefault();
            showCalculator();
        } else if (!event.ctrlKey && !event.shiftKey && key === "F7"
            && frame && !frame.editing && !frame.searching && !frame.replaying && !exporting) {
            event.preventDefault();
            reverseSearch();
        }
        return;
    }
    let action;
    if (!popup.hidden) {
        if (integerPanel && key === "F1") {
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
        } else if (integerPanel && (key === "F9" || (event.ctrlKey && key.toLowerCase() === "s"))) {
            action = () => dialogForm.requestSubmit();
        } else if (key === "Escape") {
            if (panelStack.length) action = closePanel;
            else if (referencePanel) action = closeReferences;
            else if (analysisPanel) action = closeAnalysis;
            else if (offsetPanel) action = closeOffsetTable;
            else if (calculatorPanel) action = closeCalculator;
            else action = closePanel;
        } else if (key === "F1" && dialogTitle.textContent !== "Help") {
            action = showHelp;
        }
        if (modes.length && (key === "ArrowUp" || key === "ArrowDown")) {
            action = () => {
                const index = modes.indexOf(document.activeElement);
                modes[(index + (key === "ArrowUp" ? 2 : 1)) % 3].focus();
            };
        }
        if (modes.length && /^F[1-3]$/.test(key)) action = () => modes[Number(key[1]) - 1].click();
    } else if (event.ctrlKey && key.toLowerCase() === "t" && canEditInteger()) {
        action = chooseInteger;
    } else if (event.ctrlKey && !event.shiftKey && key.toLowerCase() === "n"
        && frame && !frame.editing && !frame.searching && !exporting) {
        action = showExtensions;
    } else if (event.ctrlKey && !event.shiftKey && key.toLowerCase() === "k"
        && frame && !frame.searching && !frame.replaying && !exporting) {
        action = showCalculator;
    } else if (event.ctrlKey && key === "Backspace" && ready && !exporting) {
        action = showFileSessions;
    } else if (event.ctrlKey && !event.shiftKey && key.toLowerCase() === "h" && ready && !exporting) {
        action = showFileSessions;
    } else if (event.ctrlKey && key === "F11" && ready && !exporting) {
        action = () => cycleSession(-1);
    } else if (event.ctrlKey && key === "F12" && ready && !exporting) {
        action = () => cycleSession(1);
    } else if (event.ctrlKey && key.toLowerCase() === "o" && ready && !exporting) {
        action = chooseFile;
    } else if (event.ctrlKey && key.toLowerCase() === "s" && frame?.editing && !exporting) {
        action = startExport;
    } else if (frame && !frame.editing && !frame.searching && !frame.replaying && !exporting
        && ((event.shiftKey && !event.ctrlKey && key === "F7")
            || (event.ctrlKey && !event.shiftKey && key.toLowerCase() === "r"))) {
        action = repeatSearch;
    } else if (!event.ctrlKey && key === "F11" && frame && !frame.editing && !frame.searching && !exporting) {
        action = showExtensions;
    } else if (!event.ctrlKey && /^F(?:[1-9]|10)$/.test(key)
        && (key !== "F6" || !event.shiftKey)) {
        action = keySlots()[Number(key.slice(1)) - 1][1];
    } else if (exporting || frame?.searching || frame?.replaying) {
        if (key === "Escape") action = cancelOperation;
    } else if (frame && !event.target.closest("input, textarea, select, [contenteditable=true]")) {
        if (key === "Escape" && frame.editing) action = () => send("discard");
        else if (event.ctrlKey && !event.shiftKey && key === "F6"
            && !frame.editing && frame.mode !== "Text") {
            action = () => send("named", { id: "analysis.next-reference" });
        } else if (key === "Enter" && !event.ctrlKey) {
            action = frame.editing ? assemble : () => send("cycle");
        } else if (event.ctrlKey && frame.editing && ["z", "y"].includes(key.toLowerCase())) {
            action = () => send(key.toLowerCase() === "z" ? "undo" : "redo");
        } else if (!event.ctrlKey && !event.shiftKey && frame.editing && frame.mode === "Hex"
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
            if (key === "Backspace") action = () => send("restore_previous");
            else if (frame.mode === "Decode" && key === "Tab" && !event.shiftKey) action = assemble;
            else if (frame.mode === "Hex") {
                if (key === "Tab" && !event.shiftKey) action = () => send("input_column");
                else if (/^[ -~]$/.test(key)) action = () => send("key", { input: key });
            }
        } else if (!event.ctrlKey && key === "Backspace") {
            action = () => send("named", { id: "navigate.return" });
        } else if (!event.ctrlKey && key === "*" && frame.mode !== "Text" && !event.repeat) {
            action = () => send("mark_block");
        } else if (!event.ctrlKey && frame.mode === "Decode" && /^[0-9a-z]$/i.test(key)) {
            action = () => key === "0" ? send("return_branch") : send("follow", { label: key.toUpperCase() });
        }
    }
    if (action) {
        event.preventDefault();
        action();
    }
});

download.addEventListener("click", () => {
    status.textContent = downloadKind === "screen"
        ? "Handed the screen to your browser"
        : "Handed the patched copy to your browser";
    // The document stays based on the selected File. An OS download is not
    // an acknowledgment that the original file was replaced.
});
new ResizeObserver(() => {
    pointerPress = undefined;
    if (frame && !exporting) send("resize", size());
}).observe(viewport);
activateSession(createSession());
updateKeys();
terminal.focus();

window.addEventListener("beforeunload", (event) => {
    if (sessions.some((session) => session.frame?.dirty)) event.preventDefault();
});
