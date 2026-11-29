// Exercise wall-clock termination with the generated unmetered loop fixture.
// This worker is a test control. The proposed host runs through Wasmi.
const { instance } = await WebAssembly.instantiateStreaming(fetch("/spin.wasm"));
postMessage({ active: true });
instance.exports.transform(5);
postMessage({ error: "the loop unexpectedly returned" });
