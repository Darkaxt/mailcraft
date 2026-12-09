// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The arguments the openers are given: the path alone, never as an option, never through a shell;
//! and which opener is started where some aren't installed (#445).

use super::*;

fn args(c: &Command) -> Vec<String> {
    c.get_args().map(|a| a.to_string_lossy().to_string()).collect()
}

/// The one command `opener` has for `path`, on a platform with a single opener.
fn only(opener: Opener, path: &str) -> Command {
    let mut commands = commands_for(opener, Target::File, Path::new(path));
    assert_eq!(commands.len(), 1, "{opener:?}");
    commands.remove(0)
}

fn not_found() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::NotFound, "no such program")
}

const PNG: &[&str] = &["image/png", "image/apng"];

/// What `gio info` writes for a file of `kind`.
fn gio_says(kind: &str) -> Vec<u8> {
    format!("uri: file:///tmp/x.png\nlocal path: /tmp/x.png\nattributes:\n  standard::content-type: {kind}\n").into_bytes()
}

/// [`open_typed`] with stand-ins: the typers answer from `say` (by program), and what was run
/// comes back with what was started.
fn typed(kinds: &[&str], mut say: impl FnMut(&str) -> std::io::Result<Vec<u8>>) -> (std::io::Result<String>, Vec<String>) {
    let mut ran = Vec::new();
    let mut started = Vec::new();
    let r = open_typed(
        Path::new("/tmp/x.png"),
        kinds,
        |c| {
            let program = c.get_program().to_string_lossy().to_string();
            ran.push(program.clone());
            say(&program)
        },
        |c| {
            let program = c.get_program().to_string_lossy().to_string();
            started.push(program.clone());
            if program == "kde-open" { Err(not_found()) } else { Ok(program) }
        },
    );
    ran.extend(started.iter().map(|p| format!("started {p}")));
    (r, ran)
}

#[test]
fn a_file_the_desktop_takes_for_another_kind_is_never_opened() {
    // A program sent as `x.png`: GIO types a name with two kinds by what is in the file.
    for said in ["application/vnd.microsoft.portable-executable", "application/x-ms-dos-executable", "text/html", "image/svg+xml", "", "garbage"] {
        let (r, ran) = typed(PNG, |_| Ok(gio_says(said)));
        assert_eq!(r.unwrap_err().kind(), std::io::ErrorKind::InvalidData, "{said}");
        assert_eq!(ran, ["gio"], "{said}: nothing is started");
    }
    // No kind at all (a kind of no known name): nothing is ever accepted.
    let (r, ran) = typed(&[], |_| Ok(gio_says("image/png")));
    assert_eq!((r.unwrap_err().kind(), ran), (std::io::ErrorKind::InvalidData, vec!["gio".to_string()]));
    // A typer that fails is no yes.
    let (r, ran) = typed(PNG, |_| Err(std::io::Error::other("no")));
    assert!(r.is_err() && ran == ["gio"]);
}

#[test]
fn an_attachment_of_no_known_kind_is_not_written_where_the_desktop_types_by_content() {
    use mailcraft_engine::opening::Chooser;
    let dir = std::env::temp_dir().join(format!("mc-sec2-{}", std::process::id()));
    let opened = crate::opened_files::Opened::at(dir.clone());
    let r = opened.write("invoice.qzx", b"MZ");
    if Chooser::THIS == Chooser::NameOrContent {
        let e = r.unwrap_err();
        assert!(e.contains("doesn't open invoice.qzx") && e.contains("Save As"), "{e}");
    } else {
        assert!(r.is_ok());
    }
    opened.clear();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn explorer_gets_the_path_alone_and_no_shell_is_named() {
    for p in [r"C:\Users\u\AppData\Local\x.pdf", r"\\server\share\x.pdf", "D:/x.pdf"] {
        let c = only(Opener::Explorer, p);
        assert_eq!(c.get_program(), "explorer.exe");
        assert_eq!(args(&c), [p]);
    }
}

#[test]
fn shell_metacharacters_stay_inside_the_one_argument() {
    let p = "/tmp/a; rm -rf ~ $(x) `y` & | > z.pdf";
    for c in commands_for(Opener::XdgOpen, Target::File, Path::new(p))
        .into_iter()
        .chain(commands_for(Opener::XdgOpen, Target::Folder, Path::new(p)))
        .chain(typers_for(Path::new(p)))
    {
        assert_eq!(args(&c).last().map(String::as_str), Some(p));
    }
}

#[test]
fn a_path_that_could_be_an_option_or_is_not_absolute_is_refused() {
    for p in ["", "-h", "--help", "relative/x.pdf", "./x", "file.pdf", "/\0x", "~/x"] {
        let unix = Path::new(p);
        if !p.starts_with('/') || p.contains('\0') {
            for target in [Target::File, Target::Folder] {
                assert!(commands_for(Opener::XdgOpen, target, unix).is_empty(), "{p:?}");
                assert!(commands_for(Opener::MacOpen, target, unix).is_empty(), "{p:?}");
            }
            assert!(typers_for(unix).is_empty(), "{p:?}");
        }
    }
    for p in ["", "/select,C:\\x", "/e,C:\\", "-x", "x.pdf", "C:x.pdf", "1:\\x", "\\x", "C:\\x\0"] {
        assert!(commands_for(Opener::Explorer, Target::File, Path::new(p)).is_empty(), "{p:?}");
    }
}
