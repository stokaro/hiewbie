// Browser menus present action descriptors; the editor remains responsible for
// availability, fresh-context validation, and all document commands.
let activePopup;

const nativeControl = (target) => target instanceof Element
    && Boolean(target.closest("input, textarea, select, button, a[href], [contenteditable]:not([contenteditable=false])"));

function createPopupMenu(id, { onClose, onHorizontal, keepOutsidePress } = {}) {
    const root = document.createElement("div");
    root.id = id;
    root.className = "workspace-menu";
    root.setAttribute("role", "menu");
    root.tabIndex = -1;
    root.hidden = true;
    document.body.append(root);
    let model;
    let restoreTarget;
    let choices = [];
    let search = "";
    let lastSearch = 0;
    let note;
    const hint = "↑ ↓ Navigate · Enter Select · Esc Close";

    function close({ restoreFocus = true } = {}) {
        if (root.hidden) return;
        const target = restoreTarget;
        root.hidden = true;
        model = undefined;
        choices = [];
        search = "";
        if (activePopup === api) activePopup = undefined;
        onClose?.();
        if (restoreFocus && target?.isConnected && !target.closest("[hidden], [inert]")) {
            target.focus({ preventScroll: true });
        }
    }

    function focus(index) {
        const item = choices[(index + choices.length) % choices.length];
        if (!item) { root.focus({ preventScroll: true }); return; }
        for (const choice of choices) choice.tabIndex = choice === item ? 0 : -1;
        item.focus({ preventScroll: true });
        item.scrollIntoView({ block: "nearest", inline: "nearest" });
    }

    function position({ x = 0, y = 0, anchor } = {}) {
        const view = window.visualViewport;
        const left = (view?.offsetLeft || 0) + 8;
        const top = (view?.offsetTop || 0) + 8;
        const right = left + (view?.width || window.innerWidth) - 16;
        const bottom = top + (view?.height || window.innerHeight) - 16;
        root.style.maxWidth = Math.max(0, right - left) + "px";
        root.style.maxHeight = Math.max(0, bottom - top) + "px";
        root.style.left = left + "px";
        root.style.top = top + "px";
        const rect = root.getBoundingClientRect();
        let nextX = anchor ? anchor.left : x + 2;
        let nextY = anchor ? anchor.bottom + 5 : y + 2;
        if (nextY + rect.height > bottom) nextY = (anchor ? anchor.top - 5 : y) - rect.height;
        nextX = Math.max(left, Math.min(nextX, right - rect.width));
        nextY = Math.max(top, Math.min(nextY, bottom - rect.height));
        root.style.left = nextX + "px";
        root.style.top = nextY + "px";
    }

    function open(next, placement, target, focusLast = false) {
        activePopup?.close({ restoreFocus: false });
        model = next;
        restoreTarget = target;
        root.replaceChildren();
        root.setAttribute("aria-label", next.title || "Editor actions");
        root.dataset.menuTitle = next.title || "";
        if (next.detail) {
            const heading = document.createElement("div");
            heading.className = "workspace-menu-heading";
            heading.setAttribute("role", "presentation");
            const title = document.createElement("strong");
            title.textContent = next.title;
            const detail = document.createElement("span");
            detail.textContent = next.detail;
            heading.append(title, detail);
            root.append(heading);
        }
        const items = document.createElement("div");
        items.className = "workspace-menu-items";
        items.setAttribute("role", "presentation");
        let previousGroup;
        choices = next.actions.map((action, index) => {
            if (previousGroup && previousGroup !== action.group) {
                const separator = document.createElement("div");
                separator.className = "workspace-menu-separator";
                separator.setAttribute("role", "separator");
                items.append(separator);
            }
            previousGroup = action.group;
            const item = document.createElement("button");
            item.type = "button";
            item.className = "workspace-menu-item";
            item.dataset.contextAction = action.id;
            item.setAttribute("role", typeof action.checked === "boolean" ? "menuitemcheckbox" : "menuitem");
            if (typeof action.checked === "boolean") item.setAttribute("aria-checked", String(action.checked));
            item.setAttribute("aria-disabled", String(!action.enabled));
            item.tabIndex = -1;
            const label = document.createElement("span");
            label.className = "workspace-menu-label";
            label.textContent = action.label;
            item.append(label);
            if (action.shortcut) {
                const shortcut = document.createElement("kbd");
                shortcut.textContent = action.shortcut;
                item.append(shortcut);
            }
            const description = action.enabled ? action.description : action.reason;
            if (description) {
                const explanation = document.createElement("span");
                explanation.id = id + "-description-" + index;
                explanation.className = "menu-accessible-description";
                explanation.textContent = description;
                item.setAttribute("aria-describedby", explanation.id);
                item.title = description;
                item.append(explanation);
            }
            item.addEventListener("focus", () => { if (note) note.textContent = description || hint; });
            item.addEventListener("pointermove", (event) => {
                if (event.pointerType === "mouse" && document.activeElement !== item) focus(index);
            });
            item.addEventListener("click", () => {
                if (root.hidden || model !== next || !action.enabled) return;
                close();
                next.onAction(action.id);
            });
            items.append(item);
            return item;
        });
        note = document.createElement("div");
        note.className = "workspace-menu-note";
        note.setAttribute("role", "presentation");
        note.textContent = hint;
        root.append(items, note);
        root.hidden = false;
        activePopup = api;
        position(placement);
        focus(focusLast ? choices.length - 1 : 0);
    }

    document.addEventListener("keydown", (event) => {
        if (root.hidden) return;
        // A menu owns editor keystrokes while open. Unhandled browser shortcuts
        // retain their browser default but cannot edit the document behind it.
        event.stopPropagation();
        if (event.isComposing || event.ctrlKey || event.altKey || event.metaKey) return;
        const current = choices.indexOf(document.activeElement);
        if (event.key === "Escape") {
            event.preventDefault();
            close();
        } else if (event.key === "Tab") {
            // Restore the invoker before allowing native Tab navigation.
            close();
        } else if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
            event.preventDefault();
            if (event.key === "Home") focus(0);
            else if (event.key === "End") focus(choices.length - 1);
            else focus(current + (event.key === "ArrowDown" ? 1 : -1));
        } else if (["ArrowLeft", "ArrowRight"].includes(event.key) && onHorizontal) {
            event.preventDefault();
            onHorizontal(event.key === "ArrowRight" ? 1 : -1);
        } else if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            if (current !== -1) choices[current].click();
        } else if (event.key.length === 1 && /\S/u.test(event.key)) {
            event.preventDefault();
            const now = performance.now();
            const character = event.key.toLocaleLowerCase();
            search = now - lastSearch > 700 ? character : search + character;
            lastSearch = now;
            if ([...search].every((letter) => letter === character)) search = character;
            const start = search.length === 1 ? current + 1 : Math.max(current, 0);
            for (let step = 0; step < choices.length; step++) {
                const index = (start + step) % choices.length;
                if (choices[index].querySelector(".workspace-menu-label").textContent.toLocaleLowerCase().startsWith(search)) {
                    focus(index);
                    break;
                }
            }
        }
    }, true);
    document.addEventListener("pointerdown", (event) => {
        if (!root.hidden && !root.contains(event.target) && !keepOutsidePress?.(event.target)) {
            close({ restoreFocus: false });
        }
    }, true);
    document.addEventListener("focusin", (event) => {
        if (!root.hidden && !root.contains(event.target) && !keepOutsidePress?.(event.target)) {
            close({ restoreFocus: false });
        }
    });
    root.addEventListener("contextmenu", (event) => event.preventDefault());
    window.addEventListener("blur", () => close({ restoreFocus: false }));
    window.addEventListener("resize", () => close());
    window.visualViewport?.addEventListener("resize", () => close());
    document.addEventListener("scroll", (event) => {
        if (!root.hidden && !root.contains(event.target)) close();
    }, true);
    const api = { open, close, isOpen: () => !root.hidden };
    return api;
}

export function createContextMenu(surface, { keyboardTarget = surface, request, onClose }) {
    const popup = createPopupMenu("editor-context-menu", { onClose });
    let hold;
    let releasedHold;
    const cancelHold = () => {
        if (hold) clearTimeout(hold.timer);
        hold = undefined;
    };

    function show(event, keyboard = false) {
        if (nativeControl(event.target) || event.target.closest?.("[inert]")) return false;
        const model = request(event, { keyboard });
        if (!model) return false;
        popup.open(model, keyboard ? { anchor: model.anchor || surface.getBoundingClientRect() }
            : { x: event.clientX, y: event.clientY }, keyboardTarget);
        return true;
    }
    surface.addEventListener("contextmenu", (event) => {
        if (nativeControl(event.target)) return;
        // The editor canvas owns this gesture even between rendered bytes or
        // while no action model is available. Native controls keep their menu.
        event.preventDefault();
        if (hold?.opened || (releasedHold && performance.now() - releasedHold.time < 800
            && Math.hypot(event.clientX - releasedHold.x, event.clientY - releasedHold.y) < 16)) {
            return;
        }
        if (show(event, event.button === 0 && event.clientX === 0 && event.clientY === 0)) {
            if (hold) {
                clearTimeout(hold.timer);
                hold.opened = true;
            }
        }
    });
    keyboardTarget.addEventListener("keydown", (event) => {
        if (event.defaultPrevented || event.isComposing || nativeControl(event.target)) return;
        if ((event.key === "ContextMenu" && !event.ctrlKey && !event.altKey && !event.metaKey)
            || (event.key === "F10" && event.shiftKey && !event.ctrlKey && !event.altKey && !event.metaKey)) {
            if (show(event, true)) {
                event.preventDefault();
                event.stopPropagation();
            }
        }
    }, true);
    surface.addEventListener("pointerdown", (event) => {
        cancelHold();
        releasedHold = undefined;
        if (event.pointerType !== "touch" || !event.isPrimary || event.button !== 0 || nativeControl(event.target)) return;
        const pending = { id: event.pointerId, x: event.clientX, y: event.clientY, opened: false };
        pending.timer = setTimeout(() => {
            if (hold === pending) pending.opened = show(event);
        }, 550);
        hold = pending;
    }, true);
    document.addEventListener("pointermove", (event) => {
        if (hold && event.pointerId === hold.id && !hold.opened
            && Math.hypot(event.clientX - hold.x, event.clientY - hold.y) > 10) cancelHold();
    }, true);
    document.addEventListener("pointerup", (event) => {
        if (!hold || event.pointerId !== hold.id) return;
        if (hold.opened) {
            releasedHold = { x: hold.x, y: hold.y, time: performance.now() };
            event.preventDefault();
            event.stopPropagation();
        }
        cancelHold();
    }, true);
    document.addEventListener("pointercancel", cancelHold, true);
    document.addEventListener("pointerdown", (event) => {
        if (hold && event.pointerId !== hold.id) cancelHold();
    }, true);
    document.addEventListener("click", (event) => {
        if (releasedHold && performance.now() - releasedHold.time < 800
            && Math.hypot(event.clientX - releasedHold.x, event.clientY - releasedHold.y) < 16) {
            event.preventDefault();
            event.stopPropagation();
            releasedHold = undefined;
        }
    }, true);
    window.addEventListener("blur", cancelHold);
    document.addEventListener("visibilitychange", () => { if (document.hidden) cancelHold(); });
    return {
        isOpen: popup.isOpen,
        close(options) { cancelHold(); popup.close(options); },
    };
}

export function createMenuBar(host, { getActions, onAction, onBeforeOpen }) {
    const groups = ["File", "Edit", "View", "Navigate", "Analyze", "Tools"];
    let activeGroup;
    let activeSignature;
    let lastGroup = 0;
    host.setAttribute("role", "menubar");
    const popup = createPopupMenu("application-dropdown-menu", {
        keepOutsidePress: (target) => target instanceof Element
            && host.contains(target) && Boolean(target.closest("[data-menu-group]")),
        onClose() {
            activeGroup = undefined;
            activeSignature = undefined;
            for (const button of buttons) button.setAttribute("aria-expanded", "false");
        },
        onHorizontal(direction) { open(groups[(lastGroup + direction + groups.length) % groups.length]); },
    });
    const actionGroup = (action) => action.id.startsWith("view.mode.")
        || ["view.toggle-file-offsets", "view.open-display-base", "text.options",
            "view.toggle-function-keys", "view.toggle-palette"].includes(action.id) ? "View" : action.group;
    const buttons = groups.map((group, index) => {
        const button = document.createElement("button");
        button.type = "button";
        button.textContent = group;
        button.dataset.menuGroup = group;
        button.setAttribute("role", "menuitem");
        button.setAttribute("aria-haspopup", "menu");
        button.setAttribute("aria-controls", "application-dropdown-menu");
        button.setAttribute("aria-expanded", "false");
        button.tabIndex = index === 0 ? 0 : -1;
        button.addEventListener("click", () => {
            if (popup.isOpen() && activeGroup === group) popup.close();
            else open(group);
        });
        button.addEventListener("pointerenter", (event) => {
            if (event.pointerType === "mouse" && popup.isOpen() && activeGroup !== group) open(group);
        });
        button.addEventListener("focus", () => {
            for (const other of buttons) other.tabIndex = other === button ? 0 : -1;
        });
        button.addEventListener("keydown", (event) => {
            if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
            const index = buttons.indexOf(button);
            if (["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) {
                event.preventDefault();
                event.stopPropagation();
                const next = event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1
                    : (index + (event.key === "ArrowRight" ? 1 : -1) + buttons.length) % buttons.length;
                buttons[next].focus();
            } else if (["ArrowDown", "ArrowUp", "Enter", " "].includes(event.key)) {
                event.preventDefault();
                event.stopPropagation();
                open(group, { focusLast: event.key === "ArrowUp" });
            } else if (event.key.length === 1) {
                event.preventDefault();
                event.stopPropagation();
                const initial = event.key.toLocaleLowerCase();
                for (let step = 1; step <= buttons.length; step++) {
                    const next = (index + step) % buttons.length;
                    if (groups[next].toLocaleLowerCase().startsWith(initial)) {
                        buttons[next].focus();
                        break;
                    }
                }
            } else if (["Backspace", "Delete", "Insert", "Escape"].includes(event.key)) {
                event.preventDefault();
                event.stopPropagation();
                if (event.key === "Escape") host.closest("main")?.focus({ preventScroll: true });
            }
        });
        host.append(button);
        return button;
    });
    function open(group, { anchor, focusLast = false } = {}) {
        const index = groups.indexOf(group);
        if (index === -1 || host.closest("[inert]")) return;
        onBeforeOpen?.();
        const actions = getActions().filter((action) => actionGroup(action) === group);
        if (!actions.length) return;
        popup.open({ title: group + " menu", actions, onAction: (id) => {
            host.closest("main")?.focus({ preventScroll: true });
            onAction(id);
        } }, {
            anchor: anchor || buttons[index].getBoundingClientRect(),
        }, buttons[index], focusLast);
        activeGroup = group;
        // JSON ignores handler functions. Background workers may refresh the
        // shell without changing any action in the active menu.
        activeSignature = JSON.stringify(actions);
        lastGroup = index;
        buttons[index].setAttribute("aria-expanded", "true");
    }
    return {
        open, close: popup.close, isOpen: popup.isOpen,
        update() {
            if (!popup.isOpen()) return;
            const actions = getActions().filter((action) => actionGroup(action) === activeGroup);
            if (JSON.stringify(actions) !== activeSignature) popup.close();
        },
    };
}
