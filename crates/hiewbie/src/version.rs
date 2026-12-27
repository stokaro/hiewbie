//! The version of the program, with the commit when the build knows it.

/// The digits of a commit that a person has to copy into a report.
const DIGITS: usize = 10;

/// `0.1.0`, or `0.1.0 (1ea61a4eb9)` for a program from a release workflow. A nightly
/// build has the version of the last release, so only the commit tells them apart.
#[must_use]
pub fn version() -> String {
    describe(env!("CARGO_PKG_VERSION"), option_env!("HIEWBIE_COMMIT"))
}

fn describe(version: &str, commit: Option<&str>) -> String {
    match commit {
        Some(commit)
            if commit.len() == 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()) =>
        {
            format!("{version} ({})", &commit[..DIGITS])
        }
        _ => version.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::describe;

    #[test]
    fn only_a_complete_commit_is_shown() {
        let commit = "1ea61a4eb91ffd36e7bdc339aab2695ced1ebc2c";
        assert_eq!(describe("0.1.0", Some(commit)), "0.1.0 (1ea61a4eb9)");
        for other in [None, Some(""), Some("main"), Some(&commit[1..])] {
            assert_eq!(describe("0.1.0", other), "0.1.0");
        }
    }
}
