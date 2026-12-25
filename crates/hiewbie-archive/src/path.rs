//! The path of a member as components that stay inside the archive.

/// Split the name that an archive stores. The result has no empty, `.` or
/// `..` component and no separator of the host, so that a path made of it
/// names nothing outside the archive.
pub fn components(name: &str) -> Vec<String> {
    name.split('/')
        .filter(|part| !matches!(*part, "" | "."))
        .map(|part| match part {
            ".." => "%2E%2E".to_owned(),
            part if cfg!(windows) && part.contains(['\\', ':']) => {
                part.replace('\\', "%5C").replace(':', "%3A")
            }
            part => part.to_owned(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_name_never_leads_out_of_the_archive() {
        assert_eq!(components("a/b.txt"), ["a", "b.txt"]);
        assert_eq!(components("a//./b/"), ["a", "b"]);
        assert_eq!(components("/etc/passwd"), ["etc", "passwd"]);
        assert_eq!(components("../../x"), ["%2E%2E", "%2E%2E", "x"]);
        assert_eq!(components(""), Vec::<String>::new());
        #[cfg(windows)]
        assert_eq!(components("c:\\x\\y"), ["c%3A%5Cx%5Cy"]);
        for name in ["../a", "/a", "a/../../b", "..", "c:/a", "\\\\host\\share"] {
            let path = std::path::Path::new("archive.zip")
                .join(components(name).iter().collect::<std::path::PathBuf>());
            assert!(path.starts_with("archive.zip"), "{name}");
            assert!(
                path.components()
                    .all(|part| matches!(part, std::path::Component::Normal(_))),
                "{name}"
            );
        }
    }
}
