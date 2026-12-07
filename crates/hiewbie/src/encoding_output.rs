//! Inspect the offline native codec catalog without opening a file or terminal.

use std::io::{self, Write};

pub(super) fn write(json: bool, output: &mut impl Write) -> io::Result<()> {
    let report = hiewbie_core::encoding::support_matrix();
    if json {
        serde_json::to_writer_pretty(&mut *output, &report).map_err(io::Error::other)?;
        return writeln!(output);
    }
    writeln!(
        output,
        "{} distinct native mappings; {} selectable profiles (schema {})",
        report.distinct_mappings,
        report.profiles.len(),
        report.schema_version
    )?;
    writeln!(
        output,
        "{:<24} {:<22} DECODE ENCODE SEARCH EDIT EXPORT",
        "ID", "FAMILY"
    )?;
    for profile in report.profiles {
        let yes = |value| if value { "yes" } else { "no" };
        writeln!(
            output,
            "{:<24} {:<22} {:<6} {:<6} {:<6} {:<4} {}",
            profile.id,
            profile.family,
            yes(profile.decode),
            yes(profile.encode),
            yes(profile.search),
            yes(profile.edit),
            yes(profile.export)
        )?;
    }
    writeln!(
        output,
        "\nAliases and BOM negotiation modes do not add distinct mappings. Case-insensitive search folds ASCII letters only; multibyte profiles use exact search. Capabilities describe the native engine; individual frontends may expose fewer operations."
    )
}
