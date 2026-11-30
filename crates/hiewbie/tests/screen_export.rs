use std::fs;

use hiewbie::file::{FileSource, Publication, SaveError, ScreenDestination};

#[test]
fn screen_output_requires_confirmation_and_never_overwrites_the_source() {
    let dir = tempfile::tempdir().unwrap();
    let source_path = dir.path().join("source.bin");
    let alias = dir.path().join("alias.bin");
    let output = dir.path().join("снимок.txt");
    fs::write(&source_path, b"source").unwrap();
    fs::hard_link(&source_path, &alias).unwrap();
    fs::write(&output, b"previous").unwrap();
    let source = FileSource::open(&source_path).unwrap();

    for path in [&source_path, &alias] {
        assert!(
            ScreenDestination::prepare(&source, path)
                .unwrap_err()
                .to_string()
                .contains("distinct from the open document")
        );
    }
    let attempted = ScreenDestination::prepare(&source, &output).unwrap();
    assert!(attempted.requires_confirmation());
    assert!(attempted.write("changed\n", false).is_err());
    let legacy = b"\x82\x7f    \r\n";
    let canceled = ScreenDestination::prepare(&source, &output).unwrap();
    let publication = Publication::default();
    assert!(publication.cancel());
    assert!(matches!(
        canceled.write_with_publication(legacy, true, &publication),
        Err(SaveError::Canceled)
    ));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
    assert_eq!(fs::read(&output).unwrap(), b"previous");

    let text = "╔═ café 界\n";
    ScreenDestination::prepare(&source, &output)
        .unwrap()
        .write(text, true)
        .unwrap();
    assert_eq!(fs::read(&output).unwrap(), text.as_bytes());
    assert_eq!(fs::read(&source_path).unwrap(), b"source");
    assert_eq!(fs::read(&alias).unwrap(), b"source");

    let publication = Publication::default();
    ScreenDestination::prepare(&source, &output)
        .unwrap()
        .write_with_publication(legacy, true, &publication)
        .unwrap();
    assert_eq!(fs::read(&output).unwrap(), legacy);
}

#[test]
fn screen_output_leaves_racing_files_and_invalid_destinations_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.bin");
    fs::write(&path, b"source").unwrap();
    let source = FileSource::open(&path).unwrap();

    let output = dir.path().join("output.txt");
    let new = ScreenDestination::prepare(&source, &output).unwrap();
    assert!(!new.requires_confirmation());
    fs::write(&output, b"raced").unwrap();
    assert!(new.write("screen\n", false).is_err());
    assert_eq!(fs::read(&output).unwrap(), b"raced");

    let overwrite = ScreenDestination::prepare(&source, &output).unwrap();
    fs::write(&output, b"new version of the output").unwrap();
    assert!(overwrite.write("screen\n", true).is_err());
    assert_eq!(fs::read(&output).unwrap(), b"new version of the output");

    let parent_missing = dir.path().join("missing/screen.txt");
    assert!(ScreenDestination::prepare(&source, &parent_missing).is_err());
    assert!(ScreenDestination::prepare(&source, dir.path()).is_err());
    #[cfg(unix)]
    {
        let symlink = dir.path().join("link.txt");
        std::os::unix::fs::symlink(&path, &symlink).unwrap();
        assert!(ScreenDestination::prepare(&source, &symlink).is_err());
    }

    let original_permissions = fs::metadata(&output).unwrap().permissions();
    let mut permissions = original_permissions.clone();
    permissions.set_readonly(true);
    fs::set_permissions(&output, permissions).unwrap();
    let result = ScreenDestination::prepare(&source, &output);
    fs::set_permissions(&output, original_permissions).unwrap();
    assert!(result.unwrap_err().to_string().contains("read-only"));
    assert_eq!(fs::read(&path).unwrap(), b"source");
}
