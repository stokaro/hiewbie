//! Research probe for the exact Wasm artifact without JavaScript host services.

use std::{env, fs::File, io::Read};
use wasmi::{Engine, ExternType, Linker, Module, Store};

const MAX_PROBE_BYTES: u64 = 16 * 1024 * 1024;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::args_os().nth(1).ok_or("expected a Wasm artifact")?;
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_PROBE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PROBE_BYTES {
        return Err("Wasm artifact exceeds research probe limit".into());
    }
    let engine = Engine::default();
    let module = Module::new(&engine, bytes.as_slice())?;
    println!("validated imports: {}", module.imports().count());
    if let Some(ExternType::Memory(memory)) = module.get_export("memory") {
        println!("linear memory maximum pages: {:?}", memory.maximum());
    }
    if module.imports().next().is_none() {
        return Err(
            "expected a host-dependent artifact; the probe will not start this module".into(),
        );
    }
    let mut store = Store::new(&engine, ());
    match Linker::new(&engine).instantiate_and_start(&mut store, &module) {
        Ok(_) => Err("the empty linker unexpectedly instantiated the module".into()),
        Err(error) => {
            println!("empty Wasmi linker: {error}");
            Ok(())
        }
    }
}
