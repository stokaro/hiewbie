//! Links the helper without the DEP-compatible mark, so that it can run
//! modules that predate data execution prevention. The helper turns DEP on
//! for itself when the modules it loads are marked compatible.

fn main() {
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if arch == "x86" && env == "msvc" {
        println!("cargo:rustc-link-arg-bins=/NXCOMPAT:NO");
    }
}
