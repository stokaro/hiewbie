//! The places where the browser editor has to know about a native file.
//!
//! The probe changes the packaged text when it serves it, so that the size of
//! the change is visible here. A product would have these seams in `web/`.

/// Replacements in `worker.mjs`. Each text occurs exactly once.
const WORKER: [(&str, &str); 5] = [
    // Ranges of a native file go to the host, all others to the browser.
    (
        "    reader = new FileReaderSync();\n",
        "    reader = hostReader(new FileReaderSync());\n",
    ),
    (
        "            const file = message.file;\n            const mode = message.mode;\n",
        "            const file = hostFile(message.file);\n            const mode = message.mode;\n",
    ),
    (
        "            if (!(file instanceof File) || !Number.isSafeInteger(file.size) ||\n",
        "            if (!(file instanceof File || file instanceof HostFile) || !Number.isSafeInteger(file.size) ||\n",
    ),
    // Save writes the file on the disk instead of a copy in the browser.
    (
        "async function commitEdits() {\n    if (!source) throw new Error(\"Open a local file first.\");\n",
        "async function commitEdits() {\n    if (!source) throw new Error(\"Open a local file first.\");\n    if (source instanceof HostFile) return commitHostFile();\n",
    ),
    // No part of the host. A long operation waits 16 ms after every 512 KiB,
    // so the page cannot scan faster than 32 MiB/s. Work for a while instead.
    (
        "                for (let step = 0; step < steps; step++) request(command);\n                publish();\n",
        "                const pause = performance.now() + 24;\n                do {\n                    for (let step = 0; step < steps; step++) request(command);\n                } while (performance.now() < pause);\n                publish();\n",
    ),
];

pub fn worker(data: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut text = String::from_utf8(data).map_err(|error| error.to_string())?;
    for (before, after) in WORKER {
        if text.matches(before).count() != 1 {
            return Err(format!("worker.mjs changed: {before:?}"));
        }
        text = text.replace(before, after);
    }
    text.push_str(include_str!("host-worker.mjs"));
    Ok(text.into_bytes())
}

/// The page opens the native file by itself. A probe runs inside the module,
/// because the editor has no global functions.
pub fn page(data: Vec<u8>, probe: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let mut text = String::from_utf8(data).map_err(|error| error.to_string())?;
    text.push_str("\nconst hostMeta = await (await fetch(\"/host/file\")).json();\n");
    match probe {
        Some(probe) => {
            text.push_str("const plugin = await fetch(\"/host/extension\");\n");
            text.push_str("const hostExtension = plugin.ok ? await plugin.arrayBuffer() : null;\n");
            text.push_str(std::str::from_utf8(probe).map_err(|error| error.to_string())?);
        }
        None => text.push_str("startSession(hostMeta, true, \"hex\");\n"),
    }
    Ok(text.into_bytes())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_seams_fit_the_editor_of_this_checkout() {
        let worker = include_bytes!("../../../web/worker.mjs").to_vec();
        let served = String::from_utf8(super::worker(worker).unwrap()).unwrap();
        assert!(served.contains("class HostFile"));
    }
}
