#[cfg(unix)]
mod unix;

#[cfg(unix)]
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [authorization, library] = args.as_slice() else {
        return Err(unix::USAGE.into());
    };
    if authorization != "--allow-native-execution" {
        return Err(unix::USAGE.into());
    }
    unix::qualify(std::path::Path::new(library))
}

#[cfg(not(unix))]
fn main() {
    eprintln!("This native HEM rebuild probe needs a Unix shared library and loader.");
    std::process::exit(2);
}
