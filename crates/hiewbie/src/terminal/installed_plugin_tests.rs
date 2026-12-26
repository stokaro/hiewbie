//! Installed plugins that load because the open file needs them.

use std::path::{Path, PathBuf};

use hiewbie_core::FileNavigation;
use hiewbie_core::extensions::{Artifact, BUNDLED, pack};

use super::*;
use crate::startup::{FileStartup, InitialPosition};

const COMMAND_MENU: &[u8] =
    include_bytes!("../../../../examples/plugins/command-menu/command-menu.hxe");
const ZIP_ENTRIES: &[u8] =
    include_bytes!("../../../../examples/plugins/zip-entries/zip-entries.hxe");

fn package(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins")
        .join(name)
        .join(name)
        .with_extension("hxe")
}

/// An extension directory with plugins under the given file names.
fn directory(packages: &[(&str, &str)]) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    for (file, plugin) in packages {
        std::fs::copy(package(plugin), directory.path().join(file)).unwrap();
    }
    directory
}

fn open(bytes: &[u8], directory: &Path) -> Ui<MemorySource> {
    let mut app = ui(bytes);
    app.extension_directory = Some(directory.to_owned());
    app.load_claiming_extensions();
    app
}

/// The ids of the loaded extensions, without the bundled commands.
fn loaded<S: ByteSource>(app: &Ui<S>) -> Vec<&str> {
    (BUNDLED.len()..app.extensions.len())
        .filter_map(|index| app.extensions.id(index))
        .collect()
}

fn riscv() -> Vec<u8> {
    let header = isa_images::Header {
        machine: isa_images::EM_RISCV,
        wide: true,
        big: false,
        flags: 0,
    };
    isa_images::elf(header, &isa_images::RISCV)
}

/// Every packed extension below `directory`, in no particular order.
fn packages_below(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            packages_below(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "hxe") {
            found.push(path);
        }
    }
}

#[test]
fn every_extension_of_the_repository_fits_in_one_directory() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut packages = Vec::new();
    for directory in ["plugins", "examples/plugins", "examples/key-maps"] {
        packages_below(&root.join(directory), &mut packages);
    }
    assert!(packages.len() > 40, "{packages:?}");
    let installed = tempfile::tempdir().unwrap();
    for package in &packages {
        let file = installed.path().join(package.file_name().unwrap());
        std::fs::copy(package, file).unwrap();
    }
    let mut app = open(&[0; 64], installed.path());
    assert!(loaded(&app).is_empty());
    app.discover_extensions_once();
    let failures = &app.extension_discovery.failures;
    assert!(failures.is_empty(), "{}", failures.len());
    assert_eq!(loaded(&app).len(), packages.len());
}

#[test]
fn a_cartridge_opens_with_its_plugin_and_no_other() {
    let packages = directory(&[
        ("alpha.hxe", "alpha"),
        ("nes-cartridge.hxe", "nes-cartridge"),
        ("riscv.hxe", "riscv"),
    ]);
    std::fs::write(packages.path().join("a-damaged.hxe"), "not a package").unwrap();
    let mut app = open(&nes_images::homebrew(), packages.path());
    assert_eq!(loaded(&app), ["nes-cartridge"]);
    // The damaged package waits for the list, which says why it failed.
    assert!(app.extension_discovery.failures.is_empty());
    for (width, height) in [(80, 25), (100, 35)] {
        app.dispatch(Command::Goto(FileOffset::new(0x4110)));
        app.dispatch(Command::SetMode(ViewMode::Hex));
        let hex = screen(&mut app, width, height);
        assert!(hex.lines().next().unwrap().contains(" NES "), "{hex}");
        assert!(hex.contains(".0000C100:  78 D8 4C 00-C1"), "{hex}");
        app.dispatch(Command::SetMode(ViewMode::Code));
        let code = screen(&mut app, width, height);
        assert!(code.contains("SEI"), "{code}");
        assert!(code.contains("JMP         $C100"), "{code}");
    }

    key(&mut app, KeyCode::F(11));
    assert_eq!(loaded(&app), ["alpha", "nes-cartridge", "riscv"]);
    assert_eq!(app.extension_discovery.failures.len(), 1);
    assert_eq!(app.extension_discovery.failures[0].0, "a-damaged.hxe");
}

/// The event loop reads the header in the background and does not refresh the
/// analysis while it draws.
#[test]
fn the_first_screen_after_a_background_header_has_the_map_of_the_plugin() {
    let packages = directory(&[("nes-cartridge.hxe", "nes-cartridge")]);
    for loaded_later in [false, true] {
        let mut app = Ui::new_deferred(
            Editor::new(
                Document::new(MemorySource::new(nes_images::homebrew())),
                false,
            ),
            "homebrew.nes".into(),
        );
        assert!(app.cooperative_analysis);
        if !loaded_later {
            app.extension_directory = Some(packages.path().to_owned());
        }
        app.load_claiming_extensions();
        app.dispatch(Command::Goto(FileOffset::new(0x4110)));
        app.dispatch(Command::SetMode(ViewMode::Hex));
        app.refresh_plugin_map();
        assert!(app.editor.address_map().is_none());
        let prepared = app
            .editor
            .prepare_analysis(false, &std::sync::atomic::AtomicBool::new(false))
            .unwrap();
        app.editor.apply_analysis(prepared).unwrap();
        if loaded_later {
            // The Extensions window loads the plugin into an open file.
            app.extension_directory = Some(packages.path().to_owned());
            app.discover_extensions_once();
        }
        app.refresh_plugin_map();
        let hex = screen(&mut app, 80, 25);
        assert!(hex.lines().next().unwrap().contains(" NES "), "{hex}");
        assert!(hex.contains(".0000C100:  78 D8 4C 00-C1"), "{hex}");
    }
}

/// No header names a 6502, so nothing loads its plugin before the user asks
/// for the decoders.
#[test]
fn the_decoder_window_offers_the_installed_decoders() {
    let packages = directory(&[("mos6502.hxe", "mos6502"), ("riscv.hxe", "riscv")]);
    for (width, height) in [(80, 25), (100, 35)] {
        let mut app = open(&[0xa9, 0x01, 0x60], packages.path());
        assert!(loaded(&app).is_empty());
        app.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
        assert_eq!(loaded(&app), ["mos6502", "riscv"]);
        let picker = screen(&mut app, width, height);
        assert!(picker.contains("mos6502.mos6502"), "{picker}");
        assert!(picker.contains("riscv.riscv"), "{picker}");
        key(&mut app, KeyCode::Char('7'));
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.editor.mode(), ViewMode::Code);
        let code = screen(&mut app, width, height);
        assert!(code.contains("LDA         #$01"), "{code}");
    }
}

#[test]
fn a_header_loads_the_decoder_of_its_machine_once_it_is_read() {
    let packages = directory(&[("riscv.hxe", "riscv"), ("superh.hxe", "superh")]);
    let editor = Editor::new(Document::new(MemorySource::new(riscv())), false);
    let mut app = Ui::new_deferred(editor, "deferred.elf".into());
    app.extension_directory = Some(packages.path().to_owned());
    app.load_claiming_extensions();
    assert!(loaded(&app).is_empty());
    app.editor.refresh_analysis();
    app.load_claiming_extensions();
    assert_eq!(loaded(&app), ["riscv"]);
    app.dispatch(Command::Goto(FileOffset::new(isa_images::ELF_OFFSET)));
    app.dispatch(Command::SetMode(ViewMode::Code));
    let code = screen(&mut app, 80, 25);
    assert!(code.contains("RISC E64"), "{code}");
    assert!(code.contains("beqz "), "{code}");

    // Raw bytes have no machine, and the plugin that is loaded stays.
    app.dispatch(Command::SetRaw(true));
    app.load_claiming_extensions();
    assert_eq!(loaded(&app), ["riscv"]);
}

#[test]
fn an_unclaimed_file_loads_nothing_and_a_bad_directory_is_quiet() {
    let packages = directory(&[("nes.hxe", "nes-cartridge"), ("riscv.hxe", "riscv")]);
    let app = open(b"ordinary file", packages.path());
    assert!(loaded(&app).is_empty());
    assert!(app.extension_plugins.is_empty());

    // The same signature in another place is another file.
    let app = open(b" NES\x1a", packages.path());
    assert!(loaded(&app).is_empty());

    let file = packages.path().join("nes.hxe");
    for directory in [packages.path().join("absent"), file] {
        let mut app = open(&nes_images::homebrew(), &directory);
        assert!(loaded(&app).is_empty());
        assert!(app.dialog.is_none());
        assert!(!screen(&mut app, 80, 25).contains("Extension"));
    }
}

#[cfg(unix)]
#[test]
fn a_pipe_in_the_directory_does_not_hold_up_the_file() {
    let packages = directory(&[("nes.hxe", "nes-cartridge")]);
    let pipe = packages.path().join("a-pipe.hxe");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    let app = open(&nes_images::homebrew(), packages.path());
    assert_eq!(loaded(&app), ["nes-cartridge"]);
}

#[test]
fn a_damaged_module_is_reported_by_the_list_and_not_while_the_file_opens() {
    let packages = directory(&[]);
    // The manifest is valid and claims the file, but the module is not.
    let bytes = std::fs::read(package("nes-cartridge")).unwrap();
    let artifact = Artifact::parse(&bytes).unwrap();
    // A WebAssembly module without a function.
    let damaged = pack(artifact.manifest(), Some(b"\0asm\x01\0\0\0")).unwrap();
    std::fs::write(packages.path().join("nes.hxe"), damaged).unwrap();
    let mut app = open(&nes_images::homebrew(), packages.path());
    assert!(loaded(&app).is_empty());
    assert!(app.dialog.is_none());
    key(&mut app, KeyCode::F(11));
    assert_eq!(app.extension_discovery.failures.len(), 1);
    assert_eq!(app.extension_discovery.failures[0].0, "nes.hxe");
}

#[test]
fn the_files_of_a_session_do_not_change_the_order_of_the_extensions() {
    let packages = directory(&[
        ("1.hxe", "alpha"),
        ("2.hxe", "nes-cartridge"),
        ("3.hxe", "riscv"),
    ]);
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("first.elf");
    let second = root.path().join("second.nes");
    std::fs::write(&first, riscv()).unwrap();
    std::fs::write(&second, nes_images::homebrew()).unwrap();
    // `--entry` applies to each file of the command line.
    let startup = FileStartup {
        position: InitialPosition::Entry,
        ..FileStartup::default()
    };
    let mut app = ui_for_picked_file(FileSource::open(&first).unwrap(), false);
    app.extension_directory = Some(packages.path().to_owned());
    app.editor.refresh_analysis();
    app.load_claiming_extensions();
    assert_eq!(loaded(&app), ["riscv"]);
    let mut files =
        file_history::FileSession::new(&app, Some(&first), vec![second.clone()], false, startup);
    files.advance(&mut app, FileNavigation::NextArgument);
    assert_eq!(app.source_path, std::path::absolute(&second).unwrap());
    assert_eq!(loaded(&app), ["nes-cartridge", "riscv"]);
    // RESET of the cartridge, which only the plugin knows.
    assert_eq!(app.editor.cursor().get(), 0x4110);

    key(&mut app, KeyCode::F(11));
    assert_eq!(loaded(&app), ["alpha", "nes-cartridge", "riscv"]);
    // The first decoder that claims a file wins.
    let decoders: Vec<&str> = app
        .editor
        .contributed_architectures()
        .iter()
        .map(|decoder| decoder.name.plugin())
        .collect();
    assert_eq!(decoders, ["alpha", "nes-cartridge", "riscv"]);
}

#[test]
fn a_file_that_cannot_open_leaves_the_extensions_to_the_current_one() {
    let packages = directory(&[("nes.hxe", "nes-cartridge"), ("riscv.hxe", "riscv")]);
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("first.nes");
    let second = root.path().join("second.bin");
    std::fs::write(&first, nes_images::homebrew()).unwrap();
    std::fs::write(&second, b"no entry point").unwrap();
    let startup = FileStartup {
        position: InitialPosition::Entry,
        ..FileStartup::default()
    };
    let mut app = ui_for_picked_file(FileSource::open(&first).unwrap(), false);
    app.extension_directory = Some(packages.path().to_owned());
    app.editor.refresh_analysis();
    app.load_claiming_extensions();
    app.dispatch(Command::SetMode(ViewMode::Hex));
    app.dispatch(Command::Goto(FileOffset::new(0x4110)));
    // The event loop reads the format before it draws.
    app.editor.refresh_analysis();
    let hex = screen(&mut app, 80, 25);
    assert!(hex.contains(".0000C100:"), "{hex}");
    let mut files =
        file_history::FileSession::new(&app, Some(&first), vec![second], false, startup);
    files.advance(&mut app, FileNavigation::NextArgument);
    assert_eq!(app.source_path, std::path::absolute(&first).unwrap());
    assert_eq!(loaded(&app), ["nes-cartridge"]);
    assert_eq!(app.extension_plugins.len(), 1);
    app.editor.refresh_analysis();
    let hex = screen(&mut app, 80, 25);
    // The message about the other file covers the last rows, one for each part
    // of its path that fits.
    assert!(hex.contains(".0000C000:"), "{hex}");
    let words: String = hex
        .lines()
        .flat_map(|row| row.chars().skip(1).filter(|symbol| *symbol != ' '))
        .collect();
    assert!(
        words.contains("second.bin:invalid--entry:noexecutableentrypointisavailable"),
        "{hex}"
    );
    key(&mut app, KeyCode::F(11));
    assert_eq!(loaded(&app), ["nes-cartridge", "riscv"]);
}

#[test]
fn a_shortcut_of_a_claiming_plugin_loads_the_directory_first() {
    let zip = Artifact::parse(ZIP_ENTRIES).unwrap();
    let manifest = zip.manifest().replace(
        "applies=browse:document,idle\n",
        "applies=browse:document,idle\nshortcut=browse:Alt+Shift+G\n",
    );
    let packages = directory(&[]);
    std::fs::write(
        packages.path().join("a.hxe"),
        pack(&manifest, Some(&zip.module_bytes())).unwrap(),
    )
    .unwrap();
    std::fs::write(packages.path().join("b.hxe"), COMMAND_MENU).unwrap();
    let mut app = open(b"PK\x03\x04 archive", packages.path());
    assert_eq!(loaded(&app), ["zip-entries"]);
    // The other plugin has the same key, so neither command runs.
    app.key(KeyEvent::new(
        KeyCode::Char('G'),
        KeyModifiers::ALT | KeyModifiers::SHIFT,
    ));
    assert_eq!(loaded(&app), ["zip-entries", "command-menu"]);
    assert!(app.dialog.is_none());
    assert!(screen(&mut app, 80, 25).contains("Extension shortcut conflict"));
}
