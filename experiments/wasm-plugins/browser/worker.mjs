// This research worker has no editor object, source file, or host imports.
const host = WebAssembly.instantiateStreaming(fetch("/hiewbie_wasm_plugin_probe.wasm"));

self.onmessage = async ({ data: { module, input } }) => {
    try {
        const { instance: { exports: api } } = await host;
        if (!api.reserve(module.byteLength, input.byteLength)) {
            self.postMessage({ error: "module or selection exceeds its loading budget" });
            return;
        }
        new Uint8Array(api.memory.buffer, api.module_ptr(), module.byteLength).set(module);
        new Uint8Array(api.memory.buffer, api.input_ptr(), input.byteLength).set(input);
        const started = performance.now();
        const ok = api.propose();
        const output = new Uint8Array(api.memory.buffer, api.output_ptr(), api.output_len()).slice();
        if (ok) self.postMessage({ output, workMs: performance.now() - started }, [output.buffer]);
        else self.postMessage({ error: new TextDecoder().decode(output) });
    } catch (error) {
        self.postMessage({ error: String(error) });
    }
};
