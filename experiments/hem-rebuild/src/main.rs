#[cfg(any(unix, windows))]
mod loader;
#[cfg(any(unix, windows))]
mod probe;

#[cfg(any(unix, windows))]
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [authorization, library] = args.as_slice() else {
        return Err(probe::USAGE.into());
    };
    if authorization != "--allow-native-execution" {
        return Err(probe::USAGE.into());
    }
    probe::qualify(std::path::Path::new(library))
}

#[cfg(not(any(unix, windows)))]
fn main() {
    eprintln!("This HEM rebuild probe needs a Unix or Windows native loader.");
    std::process::exit(2);
}
