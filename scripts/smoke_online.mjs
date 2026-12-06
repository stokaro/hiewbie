// Run the repository's complete packaged-editor harness in Workers Builds,
// whose image does not include Google Chrome. Keep browser security enabled.
import { spawn } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import chromium from "@sparticuz/chromium";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const archive = resolve(process.argv[2] || join(root, "dist/hiewbie-web.zip"));
const temporary = await mkdtemp(join(tmpdir(), "hiewbie-online-smoke-"));
const wrapper = join(temporary, "chromium");
try {
    const executable = await chromium.executablePath();
    const quotedExecutable = `'${executable.replaceAll("'", "'\\''")}'`;
    // The existing harness accepts a browser executable and supplies its own
    // headless/CDP flags. Only container sandbox/shared-memory flags are added.
    // Chromium decodes native filesystem paths using its locale; the C locale
    // silently drops Unicode file selections before the application sees them.
    await writeFile(wrapper, `#!/bin/sh\nexport LANG=C.UTF-8 LC_ALL=C.UTF-8\nexec ${quotedExecutable} --no-sandbox --disable-dev-shm-usage "$@"\n`, { mode: 0o755 });
    await new Promise((resolveExit, reject) => {
        const child = spawn(process.execPath, [
            join(root, "scripts/web_smoke.mjs"), archive, wrapper,
            join(root, "dist/online-browser-edit.png"),
        ], { cwd: root, stdio: "inherit", timeout: 12 * 60 * 1000 });
        child.once("error", reject);
        child.once("exit", (code, signal) => {
            if (code === 0) resolveExit();
            else reject(new Error(`Packaged browser smoke failed (${signal || `exit ${code}`})`));
        });
    });
} finally {
    await rm(temporary, { recursive: true, force: true });
}
