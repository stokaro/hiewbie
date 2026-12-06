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
const worker = new Worker("./worker.mjs", { type: "module" });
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
let downloadUrl;
let downloadKind;
let documentVersion = 0;

function size() {
    const font = getComputedStyle(viewport);
    textMeter.font = `${font.fontSize} ${font.fontFamily}`;
    return {
        columns: Math.floor(viewport.clientWidth / textMeter.measureText("0").width),
        rows: Math.floor(viewport.clientHeight / parseFloat(font.lineHeight)),
    };
}

function invalidateDownload() {
    if (downloadUrl) URL.revokeObjectURL(downloadUrl);
    downloadUrl = undefined;
    downloadKind = undefined;
    download.removeAttribute("href");
    download.hidden = true;
}

function send(action, args = {}) {
    if (!frame || exporting || (frame.replaying && action !== "resize")) return;
    if (["key", "undo", "redo", "restore", "restore_previous", "assembly", "assembly_apply", "discard", "begin", "run_extension"].includes(action)) {
        invalidateDownload();
    }
    worker.postMessage({ kind: "command", command: { action, ...args } });
}

function openFile(file, discard = false) {
    documentVersion++;
    worker.postMessage({ kind: "open", file, discard, viewport: size() });
}

fileInput.addEventListener("change", () => {
    const file = fileInput.files[0];
    fileInput.value = "";
    if (file) openFile(file);
    terminal.focus();
});

function chooseFile() {
    if (ready && !exporting && !frame?.replaying) fileInput.click();
}

let referencePanel = null;
let assemblyPanel = null;
let assemblyTicket = 0;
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
    if (!exporting && (download.hidden || downloadKind === "screen")) status.textContent = frame.status;
    updateKeys();
}

worker.addEventListener("message", ({ data }) => {
    switch (data.kind) {
    case "ready":
        if (data.catalog.schema_version !== 1 || !Array.isArray(data.catalog.commands)) {
            status.textContent = "The browser command catalog has an unsupported format.";
            break;
        }
        commandCatalog = data.catalog.commands.slice().sort((left, right) => left.id.localeCompare(right.id));
        ready = true;
        status.textContent = "F9 Files · Choose a local binary";
        updateKeys();
        terminal.focus();
        break;
    case "opened":
        documentVersion++;
        invalidateDownload();
        break;
    case "frame":
        renderFrame(data.frame, data.name, data.frameId);
        break;
    case "confirm_open":
        openPanel("Discard pending edits?", [button("Discard and open", () => {
            closePanel();
            invalidateDownload();
            openFile(data.file, true);
        }), button("Cancel", closePanel)]);
        break;
    case "exporting":
        exporting = true;
        if (!exportCanceled) status.textContent = "Preparing a patched copy · Esc cancels";
        updateKeys();
        break;
    case "export_canceled":
        exporting = false;
        status.textContent = "Download preparation canceled";
        updateKeys();
        break;
    case "export_failed":
        exporting = false;
        updateKeys();
        break;
    case "download":
        exporting = false;
        invalidateDownload();
        if (exportCanceled) {
            status.textContent = "Download preparation canceled";
            updateKeys();
            break;
        }
        offerDownload(data.blob, `${data.name}.patched`, "patch");
        updateKeys();
        break;
    case "screen_download":
        if (data.version === documentVersion && !exporting) {
            invalidateDownload();
            offerDownload(data.blob, `${data.name}.screen.txt`, "screen");
        }
        break;
    case "screen_unavailable":
        if (data.version === documentVersion && !exporting) {
            status.textContent = "The screen changed. Press Alt+P again.";
        }
        break;
    case "error":
        exporting = false;
        status.textContent = data.text;
        updateKeys();
        break;
    }
});

worker.addEventListener("error", () => {
    exporting = false;
    status.textContent = "The browser worker stopped. Reload to open a local file.";
    updateKeys();
});

function button(text, onClick, type = "button") {
    const control = document.createElement("button");
    control.type = type;
    control.textContent = text;
    if (onClick) control.addEventListener("click", onClick);
    return control;
}

function openPanel(title, controls, mode = false) {
    closeIntegerReview();
    pendingAssemblySeed = null;
    closeAssemblyReview();
    dialogTitle.textContent = title;
    dialogForm.replaceChildren(...controls);
    popup.classList.toggle("mode", mode);
    popup.hidden = false;
    extensionMenu.inert = true;
    keys.inert = true;
    download.inert = true;
    const active = dialogForm.querySelector('[aria-selected="true"], input:not([type="checkbox"]):not([hidden]), select, button:not(:disabled)');
    (dialogForm.querySelector('[aria-selected="true"]') ?? active)?.focus();
}

function closePanel() {
    closeIntegerReview();
    pendingAssemblySeed = null;
    closeAssemblyReview();
    popup.hidden = true;
    dialogForm.onsubmit = null;
    modes = [];
    extensionMenu.inert = false;
    keys.inert = false;
    download.inert = false;
    terminal.focus();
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

function inputPanel(title, label, initial, action, options = [], validatePaste = () => true) {
    const entry = input(label, initial);
    const error = document.createElement("div");
    error.setAttribute("role", "alert");
    error.hidden = true;
    entry.field.addEventListener("input", () => { error.hidden = true; });
    entry.field.addEventListener("paste", (event) => {
        event.preventDefault();
        const pasted = event.clipboardData?.getData("text/plain");
        if (!pasted) return;
        const field = entry.field;
        const start = field.selectionStart;
        const end = field.selectionEnd;
        let message;
        if (pasted.length > field.maxLength) message = "Paste exceeds the field limit";
        else if (unsafePromptInput.test(pasted)) message = "Paste contains control characters";
        else if (!validatePaste(pasted)) message = "Paste is outside the active field syntax";
        else {
            const value = field.value.slice(0, start) + pasted + field.value.slice(end);
            if (promptEncoder.encode(value).length > field.maxLength) message = "Paste exceeds the field limit";
        }
        if (message) {
            error.textContent = message;
            error.hidden = false;
        } else {
            field.setRangeText(pasted, start, end, "end");
            error.hidden = true;
        }
    });
    openPanel(title, [entry.wrapper, ...options.map((entry) => entry.wrapper), error,
        button("Enter", null, "submit"), button("Esc", closePanel)]);
    entry.field.select();
    dialogForm.onsubmit = (event) => {
        event.preventDefault();
        const value = entry.field.value;
        closePanel();
        action(value);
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
    const hex = option("Hex bytes (? masks)", frame.mode !== "Text");
    const instructions = option("Instructions (/ separated)");
    const byByte = option("Instruction search by byte");
    const backward = option("Backward");
    inputPanel("Search", "Find", "", (input) => {
        if (instructions.field.checked) {
            send("instruction_search", {
                input,
                by_byte: byByte.field.checked,
                backward: backward.field.checked,
            });
        } else {
            send("search", {
                input, hex: hex.field.checked, backward: backward.field.checked,
            });
        }
    }, [hex, instructions, byByte, backward], (text) =>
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
    const choices = integerEditors.map(([editor, label]) => button(label, () => openInteger(editor)));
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
    return inputPanel("Assembler", "Instruction", source, openAssemblyReview);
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
        button("Review", null, "submit"), apply, button("Edit instruction", () => assemblySource(source)),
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
        closePanel();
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
]);

function commandRestriction(command) {
    if (command.browser === "unsupported") return command.reason;
    if (command.browser === "download-copy" && !frame.editing) return "Enter edit mode first.";
    if (command.browser === "assembler" && (!frame.editing || frame.mode !== "Decode")) {
        return "The assembler requires Decode edit mode.";
    }
    if (command.browser === "integer" && !canEditInteger()) return "Enter Hex edit mode first.";
    if (command.browser === "extensions" && frame.editing) return "Leave edit mode before opening Extensions.";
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
        run.disabled = Boolean(restriction);
    });
    openPanel("Commands", [commandLabel, description, argumentInfo, argumentsInput.wrapper,
        note, run, button("Esc", closePanel)]);
    selector.focus();

    dialogForm.onsubmit = (event) => {
        event.preventDefault();
        if (!selected || run.disabled || version !== documentVersion || !frame || frame.searching || exporting) return;
        const restriction = commandRestriction(selected);
        if (restriction) {
            note.textContent = restriction;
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
                    return;
                }
            }
            closePanel();
            send("named", { id: selected.id, arguments: args });
        } else {
            const action = browserActions.get(selected.browser);
            if (action) {
                closePanel();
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
        closePanel();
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
        "F11 Hem · Portable extensions. Press * at each block endpoint in Hex or Decode.",
        "F3 Edit · F9 prepares a download · Esc discards",
        "In Hex edit, Tab switches byte entry columns.",
        "In Decode, a branch label follows the target and 0 returns.",
        "Ctrl+O opens a file. Ctrl+S prepares a patched copy.",
        "Alt+P prepares a screen download.",
        "The function bar also works with Tab and Enter.",
        "Downloads create a separate copy. The input stays local.",
    ];
    const list = document.createElement("div");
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
    openPanel("Help", [list, capture, commands, macro, numeric, button("Esc", closePanel)]);
}

function startExport() {
    if (!frame?.editing || frame.replaying || exporting) return;
    invalidateDownload();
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
        ["Help", ready && showHelp], [text ? "Unwrap" : "PutBlk", false],
        [text ? "" : "Edit", frame && !text && (() => send("begin"))],
        ["Mode", frame && selectMode], ["Goto", frame && goto],
        [text ? "LnFeed" : frame?.mode === "Decode" ? "Refer" : "DatRef", frame && !text && (() => {
            terminal.focus();
            send("named", { id: "analysis.find-references" });
        })],
        ["Search", frame && search],
        [text ? "Table" : "Header", false], ["Files", ready && chooseFile], ["Quit", false],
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
            action = referencePanel ? closeReferences : closePanel;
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
    } else if (frame && event.target === terminal) {
        if (key === "Escape" && frame.editing) action = () => send("discard");
        else if (event.ctrlKey && !event.shiftKey && key === "F6"
            && !frame.editing && frame.mode !== "Text") {
            action = () => send("named", { id: "analysis.next-reference" });
        } else if (key === "Enter" && !event.ctrlKey) {
            action = frame.editing ? assemble : () => send("cycle");
        } else if (event.ctrlKey && frame.editing && ["z", "y"].includes(key.toLowerCase())) {
            action = () => send(key.toLowerCase() === "z" ? "undo" : "redo");
        } else if (!event.ctrlKey && /^(Arrow(?:Left|Right|Up|Down)|Page(?:Up|Down))$/.test(key)) {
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
updateKeys();
terminal.focus();

window.addEventListener("beforeunload", (event) => {
    if (frame?.dirty) event.preventDefault();
});
