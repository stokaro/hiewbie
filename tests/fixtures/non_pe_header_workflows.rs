//! Generate the non-PE H21 reference corpus into a directory.

#[path = "non_pe_headers.rs"]
mod corpus;

use std::{fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("usage: non_pe_header_workflows OUTPUT_DIRECTORY"))?;
    fs::create_dir_all(&output)?;
    for (name, bytes) in corpus::corpus() {
        fs::write(output.join(format!("{name}.bin")), bytes)?;
    }
    Ok(())
}
