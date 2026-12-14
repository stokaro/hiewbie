//! Repository alias for the standalone HXE author's utility.

use std::ffi::OsString;

pub use hiewbie_hxe::Request;

pub fn parse(args: &[String]) -> Result<Request, String> {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    hiewbie_hxe::parse(&args).map_err(|error| error.to_string())
}

pub fn run(request: Request) -> crate::Result<()> {
    hiewbie_hxe::run(request).map_err(Into::into)
}
