use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let request = match hiewbie_hxe::parse(&args) {
        Ok(request) => request,
        Err(error) => {
            eprintln!("hxe: {error}");
            return ExitCode::from(2);
        }
    };
    match hiewbie_hxe::run(request) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("hxe: {error}");
            ExitCode::FAILURE
        }
    }
}
