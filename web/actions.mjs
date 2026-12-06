// Browser action discovery. The terminal adapter owns availability, validation,
// and execution; this view only presents descriptors and returns a chosen ID.
export function createActionPalette(actions, { onAction, onClose, group = "All" }) {
    const root = document.createElement("div");
    root.className = "action-palette";

    const introduction = document.createElement("p");
    introduction.className = "action-introduction";
    introduction.textContent = "Find an action, or browse by task.";

    const search = document.createElement("input");
    search.id = "action-search";
    search.className = "action-search";
    search.type = "search";
    search.placeholder = "Search actions…";
    search.maxLength = 160;
    search.autocomplete = "off";
    search.spellcheck = false;
    search.setAttribute("aria-label", "Search commands");
    search.setAttribute("aria-controls", "action-results");

    const groups = ["All", ...new Set(actions.map((action) => action.group))];
    let activeGroup = groups.includes(group) ? group : "All";
    let enterAction;
    const categories = document.createElement("div");
    categories.className = "action-categories";
    categories.setAttribute("role", "group");
    categories.setAttribute("aria-label", "Command categories");
    for (const name of groups) {
        const category = document.createElement("button");
        category.type = "button";
        category.dataset.actionGroup = name;
        category.textContent = name;
        category.addEventListener("click", () => {
            activeGroup = name;
            render();
        });
        categories.append(category);
    }

    const results = document.createElement("div");
    results.id = "action-results";
    results.className = "action-results";
    results.setAttribute("aria-label", "Matching commands");

    const footer = document.createElement("div");
    footer.className = "action-footer";
    const count = document.createElement("span");
    count.className = "action-count";
    count.setAttribute("role", "status");
    count.setAttribute("aria-live", "polite");
    const hint = document.createElement("span");
    hint.className = "action-keyboard-hint";
    hint.textContent = "↑ ↓ to browse · Enter to run · Esc to close";
    const close = document.createElement("button");
    close.type = "button";
    close.className = "action-close";
    close.textContent = "Close";
    close.addEventListener("click", onClose);
    footer.append(count, hint, close);
    root.append(introduction, search, categories, results, footer);

    function render() {
        const query = search.value.toLocaleLowerCase().trim();
        const tokens = query.split(/\s+/).filter(Boolean);
        const matching = actions.map((action, index) => {
            const keywords = Array.isArray(action.keywords) ? action.keywords.join(" ") : action.keywords || "";
            const label = action.label.toLocaleLowerCase();
            const names = `${label} ${keywords}`.toLocaleLowerCase();
            const haystack = `${action.label} ${action.group} ${action.description || ""} ${keywords}`.toLocaleLowerCase();
            const rank = !query ? 0 : label === query ? 0 : label.startsWith(query) ? 1
                : tokens.every((token) => label.includes(token)) ? 2
                : tokens.every((token) => names.includes(token)) ? 3 : 4;
            return { action, index, rank, haystack };
        }).filter(({ action, haystack }) => (activeGroup === "All" || action.group === activeGroup)
            && tokens.every((token) => haystack.includes(token)))
            .sort((left, right) => left.rank - right.rank || left.index - right.index);
        // A disabled exact match must not silently turn Enter into a different
        // action. Description-only matches are discoverable, but require an
        // explicit focused result or click before they can execute.
        const first = matching[0];
        enterAction = first?.action.enabled && first.rank < 4 ? first.action.id : undefined;
        for (const category of categories.children) {
            category.setAttribute("aria-pressed", String(category.dataset.actionGroup === activeGroup));
        }
        const fragment = document.createDocumentFragment();
        let lastGroup;
        for (const { action } of matching) {
            if (action.group !== lastGroup) {
                const heading = document.createElement("h3");
                heading.className = "action-group-title";
                heading.textContent = action.group;
                fragment.append(heading);
                lastGroup = action.group;
            }
            const item = document.createElement("button");
            item.type = "button";
            item.className = "action-item";
            item.dataset.actionId = action.id;
            item.disabled = !action.enabled;
            const copy = document.createElement("span");
            copy.className = "action-copy";
            const label = document.createElement("span");
            label.className = "action-label";
            label.textContent = action.label;
            copy.append(label);
            if (action.description) {
                const description = document.createElement("span");
                description.className = "action-description";
                description.textContent = action.description;
                copy.append(description);
            }
            if (!action.enabled) {
                const unavailable = document.createElement("span");
                unavailable.className = "action-unavailable";
                unavailable.textContent = action.reason || "Unavailable in the current context.";
                copy.append(unavailable);
            }
            item.append(copy);
            if (action.shortcut) {
                const shortcut = document.createElement("kbd");
                shortcut.className = "action-shortcut";
                shortcut.textContent = action.shortcut;
                item.append(shortcut);
            }
            item.addEventListener("click", () => onAction(action.id));
            fragment.append(item);
        }
        if (!matching.length) {
            const empty = document.createElement("p");
            empty.className = "action-empty";
            empty.textContent = "No matching actions. Try another word or choose All.";
            fragment.append(empty);
        }
        results.replaceChildren(fragment);
        const available = matching.filter(({ action }) => action.enabled).length;
        count.textContent = `${matching.length} ${matching.length === 1 ? "action" : "actions"} · ${available} available`;
        hint.textContent = enterAction ? "↑ ↓ to browse · Enter to run · Esc to close"
            : "↑ ↓ to choose an action · Esc to close";
    }

    search.addEventListener("input", render);
    root.addEventListener("keydown", (event) => {
        if (event.isComposing || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
        if (event.key === "Escape") {
            event.preventDefault();
            event.stopPropagation();
            onClose();
            return;
        }
        const choices = [...results.querySelectorAll("button[data-action-id]:not(:disabled)")];
        const current = choices.indexOf(document.activeElement);
        const fromSearch = event.target === search;
        if (event.key === "Enter" && fromSearch) {
            event.preventDefault();
            event.stopPropagation();
            if (enterAction) choices.find((choice) => choice.dataset.actionId === enterAction)?.click();
        } else if (["ArrowDown", "ArrowUp"].includes(event.key) && (fromSearch || current !== -1)) {
            event.preventDefault();
            event.stopPropagation();
            if (!choices.length) return;
            const next = fromSearch ? (event.key === "ArrowDown" ? 0 : choices.length - 1)
                : current + (event.key === "ArrowDown" ? 1 : -1);
            if (next < 0 || next >= choices.length) search.focus();
            else choices[next].focus();
        } else if (["Home", "End"].includes(event.key) && current !== -1) {
            event.preventDefault();
            event.stopPropagation();
            choices[event.key === "Home" ? 0 : choices.length - 1]?.focus();
        }
    });
    render();
    return root;
}
