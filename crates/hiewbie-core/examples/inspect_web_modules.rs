//! Inspect the two modules extracted from a release ZIP without instantiating them.

use std::{env, error::Error, fmt::Write, fs, io::Read, path::Path};

use sha2::{Digest, Sha256};
use wasmparser::{
    CompositeInnerType, Parser, Payload, TypeRef, ValType,
    ValType::{F64, I32, I64},
    Validator, WasmFeatures,
};

// Match the six WebAssembly features in build/targets.json, independent of
// which newer proposals the validator enables by default.
const BASELINE: WasmFeatures = WasmFeatures::MVP
    .union(WasmFeatures::MUTABLE_GLOBAL)
    .union(WasmFeatures::SATURATING_FLOAT_TO_INT)
    .union(WasmFeatures::SIGN_EXTENSION)
    .union(WasmFeatures::MULTI_VALUE)
    .union(WasmFeatures::BULK_MEMORY)
    .union(WasmFeatures::REFERENCE_TYPES);

type Import = (&'static str, &'static [ValType], &'static [ValType]);

// The two workers have different import objects. Pointers and lengths
// in the browser build use wasm32. File offsets are always 64-bit.
const EDITOR: &[Import] = &[
    ("read_local_file", &[I64, I32, I32], &[I32]),
    ("read_edit_snapshot", &[I32, I64, I32, I32], &[I32]),
    ("release_edit_snapshot", &[I32], &[]),
    ("monotonic_ms", &[], &[F64]),
];
const HEM: &[Import] = &[
    ("hem_exchange", &[I32, I32, I32, I32], &[I32]),
    ("hem_notify", &[I32, I32], &[]),
];

fn validate(bytes: &[u8], required: &[Import]) -> Result<(), Box<dyn Error>> {
    let types = Validator::new_with_features(BASELINE).validate_all(bytes)?;
    let module = types.as_ref();
    let mut missing = required.to_vec();
    for payload in Parser::new(0).parse_all(bytes) {
        let Payload::ImportSection(section) = payload? else {
            continue;
        };
        for item in section.into_imports() {
            let item = item?;
            let TypeRef::Func(index) = item.ty else {
                return Err("only worker function imports are supported".into());
            };
            if item.module != "hiewbie" || index >= module.core_type_count_in_module() {
                return Err("unknown worker namespace or function type".into());
            }
            let position = missing
                .iter()
                .position(|(name, _, _)| *name == item.name)
                .ok_or("unexpected or repeated worker import")?;
            let (name, params, results) = missing.swap_remove(position);
            let ty = module
                .get(module.core_type_at_in_module(index))
                .ok_or("invalid type")?;
            let CompositeInnerType::Func(signature) = &ty.composite_type.inner else {
                return Err("expected a function type".into());
            };
            if signature.params() != params || signature.results() != results {
                return Err(format!("wrong signature for hiewbie.{name}").into());
            }
        }
    }
    if let Some((name, _, _)) = missing.first() {
        return Err(format!("missing worker import hiewbie.{name}").into());
    }
    Ok(())
}

fn inspect(directory: &Path, name: &str, imports: &[Import]) -> Result<(), Box<dyn Error>> {
    const MAX_MODULE: u64 = 64 * 1024 * 1024;
    let path = directory.join(name);
    if !fs::symlink_metadata(&path)?.is_file() {
        return Err("expected an extracted module file".into());
    }
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_MODULE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_MODULE {
        return Err("module exceeds the 64 MiB inspection budget".into());
    }
    validate(&bytes, imports).map_err(|error| format!("{name}: {error}"))?;
    let mut digest = String::with_capacity(64);
    for byte in Sha256::digest(&bytes) {
        write!(&mut digest, "{byte:02x}")?;
    }
    println!("{name} {digest} {} imports", imports.len());
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let Some(directory) = args.next().filter(|_| args.next().is_none()) else {
        return Err("usage: inspect_web_modules EXTRACTED_SITE".into());
    };
    let directory = Path::new(&directory);
    inspect(directory, "hiewbie_web.wasm", EDITOR)?;
    inspect(directory, "hiewbie_hem_browser.wasm", HEM)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Original core Wasm encoding of (import "hiewbie" "hem_notify" (func (param i32 i32))).
    fn notify() -> Vec<u8> {
        let mut bytes = b"\0asm\x01\0\0\0".to_vec();
        bytes.extend(b"\x01\x06\x01\x60\x02\x7f\x7f\x00");
        bytes.extend(b"\x02\x16\x01\x07hiewbie\x0ahem_notify\x00\x00");
        bytes
    }

    #[test]
    fn exact_function_imports_only() {
        let bytes = notify();
        let one = &HEM[1..];
        validate(&bytes, one).expect("one worker function");
        assert!(validate(&bytes, HEM).is_err());
        assert!(validate(&bytes, &[]).is_err());
        let mut wrong_parameter = bytes.clone();
        wrong_parameter[14] = 0x7e; // i64
        assert!(validate(&wrong_parameter, one).is_err());
        let mut wrong_result = bytes.clone();
        wrong_result[9] += 1;
        wrong_result[15] = 1;
        wrong_result.insert(16, 0x7f); // also returns i32
        assert!(validate(&wrong_result, one).is_err());
        let mut global = bytes.clone();
        global[17] += 1;
        global.truncate(global.len() - 2);
        global.extend(b"\x03\x7f\x00"); // immutable i32 global
        Validator::new_with_features(BASELINE)
            .validate_all(&global)
            .expect("valid global import");
        assert!(validate(&global, one).is_err());
        let mut other_module = bytes.clone();
        other_module[20] = b'H';
        assert!(validate(&other_module, one).is_err());
        let mut duplicate = bytes.clone();
        duplicate[17] += 21;
        duplicate[18] = 2;
        duplicate.extend_from_slice(&bytes[19..]);
        assert!(validate(&duplicate, HEM).is_err());
    }

    #[test]
    fn validates_bodies_and_excludes_tail_calls() {
        let mut bytes = notify();
        // One function with the same signature, no locals and an empty body.
        bytes.extend(b"\x03\x02\x01\x00\x0a\x04\x01\x02\x00\x0b");
        let one = &HEM[1..];
        validate(&bytes, one).expect("ordinary function");
        bytes.pop();
        assert!(validate(&bytes, one).is_err());
        let len = bytes.len();
        bytes[len - 4] += 6;
        bytes[len - 2] += 6;
        // local.get 0, local.get 1, return_call 0, end
        bytes.extend(b"\x20\x00\x20\x01\x12\x00\x0b");
        Validator::new_with_features(BASELINE | WasmFeatures::TAIL_CALL)
            .validate_all(&bytes)
            .expect("valid with tail calls enabled");
        assert!(validate(&bytes, one).is_err());
    }
}
