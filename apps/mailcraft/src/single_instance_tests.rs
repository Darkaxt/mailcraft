// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

fn temp_mailbox(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mailcraft-instance-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("mailbox.mailcraft")
}

/// A file beside the mailbox, with something in it; its whole path.
fn file_beside(mailbox: &Path, name: &str) -> String {
    let dir = mailbox.parent().unwrap();
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n").unwrap();
    path.to_string_lossy().into_owned()
}

fn first_of(start: Start) -> Guard {
    match start {
        Start::First(g, ..) => g,
        Start::Handed => panic!("handed over"),
        Start::Unreachable(e) => panic!("startup did not open the mailbox: {e}"),
    }
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn opened(open: &[&str]) -> Handed {
    Handed { open: strings(open), refused: 0, token: None }
}

#[test]
fn the_second_start_hands_over_to_the_first_and_the_next_first_starts_afresh() {
    let mailbox = temp_mailbox("hand");
    let first = first_of(start(&mailbox, &[]));
    assert!(beside(&mailbox, "lock").exists() && beside(&mailbox, "instance").exists());
    assert_eq!(first.handed_over(), None, "nobody asked yet");

    // A later start with a link and a file named from where it was started: the first gets
    // both, the file by its whole path.
    let note = file_beside(&mailbox, "note.eml");
    let here = std::env::current_dir().unwrap();
    let relative = pathdiff(Path::new(&note), &here);
    let link = "mailto:maya@lumen.example?subject=Hi";
    assert!(matches!(start(&mailbox, &[link.to_string(), relative]), Start::Handed));
    let got = first.handed_over().unwrap();
    assert_eq!(got.open.first().map(String::as_str), Some(link));
    let file = Path::new(got.open.get(1).unwrap());
    assert!(file.is_absolute() && file.ends_with("note.eml"), "{file:?}");
    assert_eq!(got.refused, 0);
    // The taskbar's Tasks: each of them, as it is named; nothing else in that scheme.
    let tasks = ["mailcraft:new-mail", "MailCraft:New-Meeting", "mailcraft:rm", "mailcraft:new-mail?to=x@evil.example"].map(String::from);
    assert!(matches!(start(&mailbox, &tasks), Start::Handed));
    let got = first.handed_over().unwrap();
    assert_eq!(got.open, ["mailcraft:new-mail", "mailcraft:new-meeting"]);
    assert_eq!(got.refused, 2);
    // A later start with nothing still asks for the window.
    assert!(matches!(start_within(&mailbox, &[], REACH), Start::Handed));
    assert_eq!(first.handed_over(), Some(Handed::default()));
    assert_eq!(first.handed_over(), None);

    // The first closes: the next start is a first again, even over what the last one left (a
    // crashed run's `.instance`, naming a port nobody answers on).
    first.close();
    assert!(!beside(&mailbox, "instance").exists());
    drop(first);
    std::fs::write(beside(&mailbox, "instance"), json!({"port": 1, "key": "stale"}).to_string()).unwrap();
    let again = first_of(start(&mailbox, &[]));
    let ics = file_beside(&mailbox, "a.ics");
    assert!(matches!(start_within(&mailbox, std::slice::from_ref(&ics), REACH), Start::Handed));
    assert_eq!(again.handed_over(), Some(opened(&[&ics])));
    drop(again);
    let _ = std::fs::remove_dir_all(mailbox.parent().unwrap());
}

/// `path` as named from `base`, by as many `..` as it takes.
fn pathdiff(path: &Path, base: &Path) -> String {
    let (p, b): (Vec<_>, Vec<_>) = (path.components().collect(), base.components().collect());
    let same = p.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut out = PathBuf::new();
    for _ in same..b.len() {
        out.push("..");
    }
    for c in p.iter().skip(same) {
        out.push(c);
    }
    out.to_string_lossy().into_owned()
}

#[test]
fn mailboxes_are_guarded_one_by_one() {
    let (a, b) = (temp_mailbox("one"), temp_mailbox("two"));
    let (first_a, first_b) = (first_of(start(&a, &[])), first_of(start(&b, &[])));
    let x = file_beside(&a, "x.eml");
    assert!(matches!(start(&a, &[x]), Start::Handed));
    assert_eq!(first_b.handed_over(), None);
    assert!(first_a.handed_over().is_some());
    for m in [a, b] {
        let _ = std::fs::remove_dir_all(m.parent().unwrap());
    }
}

#[test]
fn a_first_that_cannot_be_reached_is_said_so_and_the_mailbox_is_not_opened_twice() {
    let mailbox = temp_mailbox("deaf");
    let first = first_of(start(&mailbox, &[]));
    // No word of where it listens, then a port nobody answers on, then a wrong key.
    std::fs::remove_file(beside(&mailbox, "instance")).unwrap();
    assert!(matches!(start_within(&mailbox, &[], Duration::from_millis(300)), Start::Unreachable(_)));
    let (closed, _held) = crate::test_ports::refusing_port();
    std::fs::write(beside(&mailbox, "instance"), json!({"port": closed, "key": "k"}).to_string()).unwrap();
    assert!(matches!(start_within(&mailbox, &[], Duration::from_millis(300)), Start::Unreachable(_)));
    for junk in ["", "{", "[]", r#"{"port": 0, "key": "k"}"#, r#"{"port": 70000, "key": "k"}"#, r#"{"port": "x"}"#] {
        std::fs::write(beside(&mailbox, "instance"), junk).unwrap();
        assert!(matches!(start_within(&mailbox, &[], Duration::from_millis(50)), Start::Unreachable(_)), "{junk}");
    }
    assert_eq!(first.handed_over(), None);
    drop(first);
    let _ = std::fs::remove_dir_all(mailbox.parent().unwrap());
}

#[test]
fn only_the_key_holder_is_listened_to_and_only_within_bounds() {
    let mailbox = temp_mailbox("key");
    let first = first_of(start(&mailbox, &[]));
    let info: Value = serde_json::from_slice(&std::fs::read(beside(&mailbox, "instance")).unwrap()).unwrap();
    let (port, key) = (u16::try_from(info["port"].as_u64().unwrap()).unwrap(), info["key"].as_str().unwrap().to_string());
    assert_eq!(key.len(), 64);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(beside(&mailbox, "instance")).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "the key is the owner's alone: {mode:o}");
    }
    let ask = |line: String| {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let _ = s.write_all(line.as_bytes());
        let mut answer = String::new();
        let _ = BufReader::new(s).read_line(&mut answer);
        answer
    };
    // No key, a wrong key, a key of another length, junk, a line that never ends: nothing
    // reaches the window.
    assert!(ask(format!("{}\n", json!({"open": ["mailto:x@evil.example"]}))).contains("false"));
    assert!(ask(format!("{}\n", json!({"key": "0".repeat(64), "open": ["mailto:x@evil.example"]}))).contains("false"));
    assert!(ask(format!("{}\n", json!({"key": &key[..63], "open": ["mailto:x@evil.example"]}))).contains("false"));
    assert!(ask(format!("{}\n", json!({"key": 7, "open": ["mailto:x@evil.example"]}))).contains("false"));
    assert_eq!(ask("GET / HTTP/1.1\r\n\r\n".to_string()), "");
    assert_eq!(ask("\u{0}\u{ff}garbage\n".to_string()), "");
    assert_eq!(ask("x".repeat(MAX_LINE + 10)), "");
    assert_eq!(first.handed_over(), None);
    // The key holder: what it names is looked at, within bounds, and only what passes is taken.
    let ok = file_beside(&mailbox, "ok.vcf");
    let many: Vec<String> = (0..MAX_ARGS + 50).map(|_| ok.clone()).collect();
    assert!(ask(format!("{}\n", json!({"key": key, "open": many}))).contains("true"));
    assert_eq!(first.handed_over().map(|h| (h.open.len(), h.refused)), Some((MAX_ARGS, 50)));
    let missing = mailbox.parent().unwrap().join("missing.eml").to_string_lossy().into_owned();
    let junk = json!(["", 7, "x".repeat(MAX_ARG + 1), "relative.eml", missing, ok]);
    assert!(ask(format!("{}\n", json!({"key": key, "open": junk}))).contains("true"));
    assert_eq!(first.handed_over(), Some(Handed { open: vec![ok], refused: 5, token: None }));
    // Not a list at all: refused whole, and the window still comes forward.
    assert!(ask(format!("{}\n", json!({"key": key, "open": "mailto:x@lumen.example"}))).contains("true"));
    assert_eq!(first.handed_over(), Some(Handed { open: vec![], refused: 1, token: None }));
    drop(first);
    let _ = std::fs::remove_dir_all(mailbox.parent().unwrap());
}

#[test]
fn only_mail_links_and_readable_files_of_kinds_mailcraft_opens_pass() {
    let mailbox = temp_mailbox("checked");
    let dir = mailbox.parent().unwrap().to_path_buf();
    let eml = file_beside(&mailbox, "a.eml");
    let ics = file_beside(&mailbox, "b.ICS");
    let vcf = file_beside(&mailbox, "c.vcf");
    let mbox = file_beside(&mailbox, "d.mbox");
    let kept = file_beside(&mailbox, "e.mailcraft");
    // Links: mailto in any case, as it came (the compose command reads it).
    assert_eq!(checked("mailto:maya@lumen.example?subject=Hi").as_deref(), Some("mailto:maya@lumen.example?subject=Hi"));
    assert_eq!(checked("MAILTO:maya@lumen.example").as_deref(), Some("MAILTO:maya@lumen.example"));
    // A calendar link, when its address is one a subscription takes.
    assert_eq!(checked("webcal://lumen.example/club.ics").as_deref(), Some("webcal://lumen.example/club.ics"));
    assert_eq!(checked("WEBCALS://lumen.example/club.ics").as_deref(), Some("WEBCALS://lumen.example/club.ics"));
    // A calendar link is no message file, whatever its address ends in: it doesn't count towards
    // the message files opened at once.
    assert!(!is_message_file("webcal://lumen.example/feed.eml") && !is_message_file("mailto:maya@lumen.example?subject=a.eml"));
    assert!(is_message_file(&eml));
    for path in [&eml, &ics, &vcf, &mbox, &kept] {
        assert_eq!(checked(path).as_deref(), Some(path.as_str()), "{path}");
    }
    // A file URL as a desktop writes one is its path.
    #[cfg(unix)]
    assert_eq!(checked(&format!("file://{}", eml.replace(' ', "%20"))).as_deref(), Some(eml.as_str()));
    let pdf = file_beside(&mailbox, "f.pdf");
    let json_mailbox = file_beside(&mailbox, "g.json");
    let folder = dir.join("h.eml");
    std::fs::create_dir_all(&folder).unwrap();
    let refused = [
        String::new(),
        "https://lumen.example/a.eml".to_string(),
        "javascript:alert(1)".to_string(),
        "webcal://maya:secret@lumen.example/club.ics".to_string(),
        "webcal://".to_string(),
        "webcal://lumen.example/a b.ics".to_string(),
        "mailto:x@lumen.example\r\nBcc: y@evil.example".to_string(),
        "mailto:x@lumen.example\u{0}".to_string(),
        format!("mailto:{}", "a".repeat(MAX_ARG)),
        // Not a kind MailCraft opens from outside: it would be attached to a message being written.
        pdf,
        // A mailbox only by its own extension.
        json_mailbox,
        // Not there, a folder, relative, with a line break in it.
        dir.join("missing.eml").to_string_lossy().into_owned(),
        folder.to_string_lossy().into_owned(),
        "a.eml".to_string(),
        format!("{eml}\n"),
    ];
    for r in refused {
        assert_eq!(checked(&r), None, "{r:?}");
    }
    #[cfg(unix)]
    {
        // A file the owner can't read is no file to open.
        use std::os::unix::fs::PermissionsExt as _;
        let locked = file_beside(&mailbox, "locked.ics");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::File::open(&locked).is_err() {
            assert_eq!(checked(&locked), None);
        }
        let _ = std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600));
        let link = dir.join("link.vcf");
        std::os::unix::fs::symlink(&vcf, &link).unwrap();
        // A link to a readable file is the file.
        assert!(checked(&link.to_string_lossy()).is_some());
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The window's lock is the one `mailcraft-cli mcp --file` takes (#2184): it is taken while the
/// window holds the file, and free once the window lets go.
#[test]
fn the_windows_lock_is_the_one_a_headless_server_takes() {
    let mailbox = temp_mailbox("shared-lock");
    let guard = first_of(start(&mailbox, &[]));
    assert!(mailcraft_engine::mailbox_lock::lock(&mailbox).is_err());
    drop(guard);
    assert!(mailcraft_engine::mailbox_lock::lock(&mailbox).is_ok_and(|f| f.is_some()));
    let _ = std::fs::remove_dir_all(mailbox.parent().unwrap());
}
