// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use proptest::prelude::*;

use super::*;
use crate::script::Script;

fn mailbox(name: &str, raw: &str, delimiter: Option<char>, flags: &[&str]) -> Mailbox {
    Mailbox { name: name.into(), raw: raw.into(), delimiter, flags: flags.iter().map(|f| f.to_string()).collect() }
}

fn fetched(uid: u32, flags: &[&str]) -> Fetched {
    Fetched {
        uid,
        flags: flags.iter().map(|f| f.to_string()).collect(),
        internal_date: None,
        body: None,
        flags_unsaid: false,
        gmail_id: None,
        gmail_labels: None,
    }
}

/// A FETCH response carrying `body` as a literal, between `before` and `after`.
fn with_literal(before: &str, body: &[u8], after: &str) -> Vec<u8> {
    let mut out = format!("{before}{{{}}}\r\n", body.len()).into_bytes();
    out.extend_from_slice(body);
    out.extend_from_slice(after.as_bytes());
    out
}

#[test]
fn greetings() {
    let mut s = Script::new("* OK [CAPABILITY IMAP4rev1 STARTTLS] mail.example.org ready\r\n");
    let imap = Imap::connect(&mut s).unwrap();
    assert!(!imap.is_authenticated());
    assert_eq!(imap.capabilities, Some(vec!["IMAP4REV1".to_string(), "STARTTLS".to_string()]));

    let mut s = Script::new("* PREAUTH welcome back\r\n");
    assert!(Imap::connect(&mut s).unwrap().is_authenticated());

    let mut s = Script::new("* BYE overloaded, try later\r\n");
    assert_eq!(Imap::connect(&mut s).unwrap_err(), ProtoError::Rejected("overloaded, try later".into()));

    for junk in ["hello\r\n", "+ go on\r\n", "* 3 EXISTS\r\n", "A0001 OK early\r\n", "* NO\r\n", "\r\n", "*\r\n", "220 smtp.example.org ESMTP\r\n"] {
        let mut s = Script::new(junk);
        assert!(matches!(Imap::connect(&mut s), Err(ProtoError::Protocol(_))), "{junk:?}");
    }
    let mut s = Script::new("");
    assert!(matches!(Imap::connect(&mut s), Err(ProtoError::Io(_))));
}

#[test]
fn login_quotes_its_strings() {
    let mut s = Script::new("A0001 OK [CAPABILITY IMAP4rev1] welcome\r\n");
    let mut imap = Imap::resume(&mut s);
    imap.login(r#"ada "the" \ lovelace"#, r#"p"w\d {5}"#).unwrap();
    assert!(imap.is_authenticated());
    assert_eq!(s.sent(), "A0001 LOGIN \"ada \\\"the\\\" \\\\ lovelace\" \"p\\\"w\\\\d {5}\"\r\n");
}

#[test]
fn a_wrong_password_is_an_auth_error_that_never_shows_it() {
    // A careless server repeats what it was sent.
    let mut s = Script::new("A0001 NO [AUTHENTICATIONFAILED] no user ada with password hunter2\r\n");
    let mut imap = Imap::resume(&mut s);
    let err = imap.login("ada", "hunter2").unwrap_err();
    assert_eq!(err, ProtoError::Auth(Text::verbatim_answer("[AUTHENTICATIONFAILED] no user ada with password ***", "NO", Some("LOGIN"))));
    assert!(!imap.is_authenticated());
    assert!(!format!("{err} {err:?} {imap:?}").contains("hunter2"));

    // BAD doesn't say that it is wrong, but it was shown and not taken (#2804).
    let mut s = Script::new("A0001 BAD what\r\n");
    let mut imap = Imap::resume(&mut s);
    assert_eq!(imap.login("ada", "hunter2"), Err(ProtoError::NotSignedIn(Text::verbatim_answer("what", "BAD", Some("LOGIN")))));
    assert!(imap.password_was_sent() && !imap.password_was_refused());
    // One with no words to it says how it answered too.
    let mut s = Script::new("A0001 NO\r\n");
    let refused = said!("the command was refused").answered("NO", Some("LOGIN"));
    assert_eq!(Imap::resume(&mut s).login("ada", "hunter2"), Err(ProtoError::NotSignedIn(refused)));

    // Refused before the literal went out: the password is never sent.
    let mut s = Script::new("A0001 NO no literals here\r\n");
    assert!(matches!(Imap::resume(&mut s).login("ada", "pässwörd"), Err(ProtoError::NotSignedIn(_))));
    assert_eq!(s.sent(), "A0001 LOGIN \"ada\" {10}\r\n");

    // Whatever ends LOGIN before the password's turn, it wasn't shown (#2804), and a no can't be about it.
    for (user, replies, sent) in [
        ("ada", "", false),
        ("ada", "A0001 NO [AUTHENTICATIONFAILED] no\r\n", false),
        ("ädä", "", false),
        ("ädä", "+ go on\r\n", false),
        ("ada", "+ go on\r\n", true),
        ("ädä", "+ go on\r\n+ go on\r\n", true),
    ] {
        let mut s = Script::new(replies);
        let mut imap = Imap::resume(&mut s);
        assert!(imap.login(user, "pässwörd").is_err());
        assert_eq!((imap.password_was_sent(), imap.password_was_refused()), (sent, false), "{user} {replies}");
        assert_eq!(s.sent().contains("pässwörd"), sent, "{user} {replies}");
    }
    for user in ["ada", "ädä"] {
        let mut s = Script::new(if user == "ada" { "" } else { "+ go on\r\n" });
        let mut imap = Imap::resume(&mut s);
        assert!(imap.login(user, "hunter2").is_err() && imap.password_was_sent(), "{user}");
    }

    // Nothing at all is sent when it can't be.
    let mut s = Script::new("A0001 OK welcome\r\n");
    assert!(matches!(Imap::resume(&mut s).login("ada", "nul\0"), Err(ProtoError::Unsent(_))));
    assert_eq!(s.sent(), "");
}

const TOKEN: &str = "tok.en-123";

#[test]
fn a_server_without_the_mechanism_never_sees_the_token() {
    for (server, expected) in [
        (
            "A0001 NO [CANNOT] unsupported authentication mechanism\r\n",
            ProtoError::Auth(Text::verbatim_answer("[CANNOT] unsupported authentication mechanism", "NO", Some("AUTHENTICATE"))),
        ),
        ("A0001 BAD what\r\n", ProtoError::Rejected(Text::verbatim_answer("what", "BAD", Some("AUTHENTICATE")))),
        // "Signed in" without having been shown anything can't be true.
        ("A0001 OK welcome\r\n", ProtoError::Protocol(said!("the server ended the command early"))),
    ] {
        let mut s = Script::new(format!("* OK [CAPABILITY IMAP4rev1 AUTH=PLAIN] ready\r\n{server}"));
        let mut imap = Imap::connect(&mut s).unwrap();
        assert_eq!(imap.authenticate_xoauth2("ada@example.org", TOKEN), Err(expected), "{server:?}");
        assert!(!imap.is_authenticated());
        assert_eq!(s.sent(), "A0001 AUTHENTICATE XOAUTH2\r\n", "{server:?}");
    }
}

#[test]
fn mailboxes_are_listed_with_names_in_every_form() {
    let mut server = String::new();
    server += "* LIST (\\HasNoChildren) \"/\" INBOX\r\n";
    server += "* LIST (\\HasNoChildren \\Sent) \"/\" \"Sent Items\"\r\n";
    server += "* LIST (\\Noselect \\HasChildren) \"/\" \"[Gmail]\"\r\n";
    server += "* LIST (\\HasNoChildren \\Trash) \"/\" [Gmail]/Trash\r\n";
    server += "* LIST () NIL \"Entw&APw-rfe\"\r\n";
    server += "* LIST (\\HasNoChildren) \".\" {12}\r\nINBOX.&Jjo-!\r\n";
    server += "* LIST () \"/\" \"quoted \\\"name\\\" \\\\ here\"\r\n";
    server += "* LSUB () \"/\" subscribed\r\n";
    server += "* 5 EXISTS\r\n";
    server += "* LIST (\\HasNoChildren) \"/\" INBOX\r\n";
    server += "* LIST broken\r\n";
    server += "A0001 OK done\r\n";
    let mut s = Script::new(server);
    let list = Imap::resume(&mut s).list().unwrap();
    assert_eq!(s.sent(), "A0001 LIST \"\" \"*\"\r\n");
    assert_eq!(
        list,
        [
            mailbox("INBOX", "INBOX", Some('/'), &["\\HasNoChildren"]),
            mailbox("Sent Items", "Sent Items", Some('/'), &["\\HasNoChildren", "\\Sent"]),
            mailbox("[Gmail]", "[Gmail]", Some('/'), &["\\Noselect", "\\HasChildren"]),
            mailbox("[Gmail]/Trash", "[Gmail]/Trash", Some('/'), &["\\HasNoChildren", "\\Trash"]),
            mailbox("Entwürfe", "Entw&APw-rfe", None, &[]),
            mailbox("INBOX.☺!", "INBOX.&Jjo-!", Some('.'), &["\\HasNoChildren"]),
            mailbox("quoted \"name\" \\ here", "quoted \"name\" \\ here", Some('/'), &[]),
        ]
    );
    assert!(list[2].has_flag("\\NOSELECT") && !list[0].has_flag("\\Noselect"));
}

#[test]
fn opening_a_mailbox() {
    let mut server = String::new();
    server += "* 172 EXISTS\r\n* 1 RECENT\r\n* OK [UNSEEN 12] Message 12 is first unseen\r\n";
    server += "* OK [UIDVALIDITY 3857529045] UIDs valid\r\n* OK [UIDNEXT 4392] Predicted next UID\r\n";
    server += "* FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)\r\n* OK [PERMANENTFLAGS ()] No permanent flags permitted\r\n";
    server += "A0001 OK [READ-ONLY] EXAMINE completed\r\n";
    // The next one is empty and says little.
    server += "* 0 EXISTS\r\n* OK [UIDVALIDITY 7]\r\nA0002 OK [READ-WRITE] SELECT completed\r\n";
    server += "A0003 NO [NONEXISTENT] no such mailbox\r\n";
    server += "+ go on\r\n* 3 EXISTS\r\n* OK [UIDVALIDITY 99999999999] too large to be one\r\nA0004 OK done\r\n";
    let mut s = Script::new(server);
    let mut imap = Imap::resume(&mut s);
    let sent = Selected { exists: 172, uid_validity: 3_857_529_045, uid_next: 4392, permanent: Some(Vec::new()) };
    assert_eq!(imap.select("Sent Items", true).unwrap(), sent);
    assert_eq!(imap.select("INBOX", false).unwrap(), Selected { exists: 0, uid_validity: 7, uid_next: 0, ..Default::default() });
    assert_eq!(imap.select("Nowhere", true), Err(ProtoError::Rejected("[NONEXISTENT] no such mailbox".into())));
    // A name the server wrote in UTF-8 goes back as a literal.
    assert_eq!(imap.select("Entwürfe", true).unwrap(), Selected { exists: 3, uid_validity: 0, uid_next: 0, ..Default::default() });
    assert_eq!(s.sent(), "A0001 EXAMINE \"Sent Items\"\r\nA0002 SELECT \"INBOX\"\r\nA0003 EXAMINE \"Nowhere\"\r\nA0004 EXAMINE {9}\r\nEntwürfe\r\n");
}

#[test]
fn opening_a_mailbox_skips_overlong_untagged_lines() {
    let keywords: String = (0..6_000).map(|n| format!(" $CustomTag{n:05}")).collect();
    assert!(keywords.len() > MAX_LINE);
    let mut server = String::new();
    server += &format!("* FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft{keywords})\r\n");
    server += &format!("* OK [PERMANENTFLAGS (\\Deleted \\Seen{keywords} \\*)] Flags permitted.\r\n");
    server += "* 172 EXISTS\r\n* 1 RECENT\r\n";
    server += "* OK [UIDVALIDITY 3857529045] UIDs valid\r\n* OK [UIDNEXT 4392] Predicted next UID\r\n";
    server += "A0001 OK [READ-ONLY] EXAMINE completed\r\n";
    // After SELECT/EXAMINE finishes, even over-long `* FLAGS` lines are refused again as usual.
    server += &format!("* FLAGS (\\Seen{keywords})\r\nA0002 OK done\r\n");
    let mut s = Script::whole(server);
    let mut imap = Imap::resume(&mut s);
    assert_eq!(imap.select("INBOX", true).unwrap(), Selected { exists: 172, uid_validity: 3_857_529_045, uid_next: 4392, ..Default::default() });
    assert!(matches!(imap.uid_search_header("Message-ID", "x"), Err(ProtoError::Protocol(_))));

    // Limit restoration also holds when SELECT/EXAMINE fails with tagged NO.
    let mut after_no = String::from("A0001 NO no such mailbox\r\n");
    after_no += &format!("* FLAGS (\\Seen{keywords})\r\nA0002 OK done\r\n");
    let mut s = Script::whole(after_no);
    let mut imap = Imap::resume(&mut s);
    assert!(matches!(imap.select("Nowhere", true), Err(ProtoError::Rejected(_))));
    assert!(matches!(imap.uid_search_header("Message-ID", "x"), Err(ProtoError::Protocol(_))));

    // Lowercase flag lines (and status text ending in `}`, which is not a literal) are skipped too.
    let mut lower = String::new();
    lower += &format!("* flags (\\Seen{keywords})\r\n");
    lower += &format!("* ok [permanentflags (\\Seen{keywords})] ok {{5}}\r\n");
    lower += "* 5 EXISTS\r\n* OK [UIDVALIDITY 7] ok\r\n* OK [UIDNEXT 9] ok\r\nA0001 OK done\r\n";
    let mut s = Script::whole(lower);
    assert_eq!(Imap::resume(&mut s).select("INBOX", true).unwrap(), Selected { exists: 5, uid_validity: 7, uid_next: 9, ..Default::default() });

    // An over-long UIDVALIDITY (or any non-flag untagged line) is never skipped, so select cannot
    // silently succeed with uid_validity = 0 and trigger a false FolderSync reset.
    let mut long_uv = String::new();
    long_uv += "* 172 EXISTS\r\n";
    long_uv += &format!("* OK [UIDVALIDITY 3857529045]{keywords}\r\n");
    long_uv += "* OK [UIDNEXT 4392] Predicted next UID\r\nA0001 OK done\r\n";
    let mut s = Script::whole(long_uv);
    assert!(matches!(Imap::resume(&mut s).select("INBOX", true), Err(ProtoError::Protocol(_))));

    // An over-long FLAGS line ending in a literal marker (`{n}`) is rejected rather than skipped,
    // so literal bytes cannot be smuggled in as a fake tagged OK completion.
    let mut smuggle = format!("* FLAGS (\\Seen{keywords} {{16}}\r\nA0001 OK inner\r\n");
    smuggle += ")\r\nA0001 OK real\r\n";
    let mut s = Script::whole(smuggle);
    assert!(matches!(Imap::resume(&mut s).select("INBOX", true), Err(ProtoError::Protocol(_))));

    // A tagged response longer than MAX_LINE is never skipped.
    let mut s = Script::whole(format!("A0001 OK{keywords}\r\n"));
    assert!(matches!(Imap::resume(&mut s).select("INBOX", true), Err(ProtoError::Protocol(_))));

    // A single untagged line past MAX_SKIPPED (4 MB) is still refused.
    let mut huge = b"* FLAGS (".to_vec();
    huge.extend(std::iter::repeat_n(b'x', 4 * 1024 * 1024 + 16));
    huge.extend_from_slice(b")\r\nA0001 OK done\r\n");
    let mut s = Script::whole(huge);
    assert!(matches!(Imap::resume(&mut s).select("INBOX", true), Err(ProtoError::Protocol(_))));

    // Skipped bytes count against MAX_COMMAND_TEXT (32 MB): 9 lines of 4 MB exceed the budget.
    let mut line = b"* FLAGS (".to_vec();
    line.extend(std::iter::repeat_n(b'x', 4 * 1024 * 1024 - 16));
    line.extend_from_slice(b")\r\n");
    let mut flood = Vec::with_capacity(line.len() * 9 + 32);
    for _ in 0..9 {
        flood.extend_from_slice(&line);
    }
    flood.extend_from_slice(b"A0001 OK done\r\n");
    let mut s = Script::whole(flood);
    let err = Imap::resume(&mut s).select("INBOX", true).unwrap_err();
    assert!(matches!(err, ProtoError::Protocol(ref m) if m.to_string().contains("too much")), "{err:?}");
}

#[test]
fn flags_of_every_message_with_other_news_in_between() {
    let mut server = String::new();
    server += "* 1 FETCH (UID 4 FLAGS (\\Seen \\Answered))\r\n";
    server += "* 2 FETCH (FLAGS (\\Flagged $Forwarded) UID 7)\r\n";
    server += "* 3 EXPUNGE\r\n* 9 EXISTS\r\n* 1 RECENT\r\n* FLAGS (\\Seen)\r\n";
    // Text for people may end like a literal without being one.
    server += "* OK [ALERT] still here {5}\r\n";
    // Without a UID there is no telling which message this is.
    server += "* 4 FETCH (FLAGS (\\Deleted))\r\n";
    server += "* 3 FETCH (UID 9 FLAGS ())\r\n";
    // The later word about a message counts.
    server += "* 2 FETCH (UID 7 FLAGS (\\Seen))\r\n";
    // A message named without its flags is there all the same, and one named again keeps the flags it had.
    server += "* 5 FETCH (UID 2 RFC822.SIZE 100)\r\n";
    server += "* 1 FETCH (UID 4)\r\n";
    server += "A0001 OK done\r\n";
    let mut s = Script::new(server);
    let got = Imap::resume(&mut s).uid_fetch_flags("1:*").unwrap();
    assert_eq!(
        got,
        [Fetched { flags_unsaid: true, ..fetched(2, &[]) }, fetched(4, &["\\Seen", "\\Answered"]), fetched(7, &["\\Seen"]), fetched(9, &[])]
    );
    assert_eq!(s.sent(), "A0001 UID FETCH 1:* (UID FLAGS)\r\n");

    let mut s = Script::new("A0001 OK nothing there\r\n");
    assert_eq!(Imap::resume(&mut s).uid_fetch_flags("5,9,12:20").unwrap(), []);
    assert_eq!(s.sent(), "A0001 UID FETCH 5,9,12:20 (UID FLAGS)\r\n");
}

#[test]
fn sets_that_are_not_sets_are_never_sent() {
    for bad in ["", "1:* (BODY[])", "1 2", "a", "1:*\r\nA0002 LOGOUT"] {
        let mut s = Script::new("A0001 OK done\r\n");
        let mut imap = Imap::resume(&mut s);
        assert!(matches!(imap.uid_fetch_flags(bad), Err(ProtoError::Protocol(_))), "{bad:?}");
        assert!(matches!(imap.uid_fetch_sizes(bad), Err(ProtoError::Protocol(_))), "{bad:?}");
        assert_eq!(s.sent(), "", "{bad:?}");
    }
}

#[test]
fn a_message_arrives_whole_whatever_is_in_it() {
    // A body full of things that look like protocol.
    let body = b"Subject: Hi\r\n\r\nA0001 OK fake\r\n* 1 FETCH (UID 2)\r\n{5}\r\n\"(\\\r\n)";
    let mut server = with_literal("* 5 FETCH (UID 12 FLAGS (\\Seen $Forwarded) INTERNALDATE \"17-Jul-1996 02:44:25 -0700\" BODY[] ", body, ")\r\n");
    server.extend_from_slice(b"A0001 OK done\r\n");
    let mut s = Script::new(server);
    let got = Imap::resume(&mut s).uid_fetch_message(12).unwrap().unwrap();
    assert_eq!(
        got,
        Fetched {
            flags_unsaid: false,
            uid: 12,
            flags: vec!["\\Seen".into(), "$Forwarded".into()],
            internal_date: Some("17-Jul-1996 02:44:25 -0700".into()),
            body: Some(body.to_vec()),
            gmail_id: None,
            gmail_labels: None
        }
    );
    assert_eq!(s.sent(), "A0001 UID FETCH 12 (UID FLAGS INTERNALDATE BODY.PEEK[])\r\n");
    assert!(s.finished());
}

#[test]
fn body_batches_keep_only_requested_messages_and_merge_their_items() {
    let mut s = Script::new(
        "* 2 FETCH (BODY[] {4}\r\nmail UID 8)\r\n* 1 FETCH (UID 4 BODY[] {3}\r\nold)\r\n* 3 FETCH (UID 99 BODY[] {5}\r\nother)\r\n* 2 FETCH (UID 8 FLAGS (\\Seen))\r\nA0001 OK done\r\n",
    );
    let got = Imap::resume(&mut s).uid_fetch_messages(&[8, 4, 9], 12).unwrap();
    assert_eq!(got.keys().copied().collect::<Vec<_>>(), [4, 8]);
    assert_eq!(got[&4].body.as_deref(), Some(&b"old"[..]));
    assert_eq!(got[&8].body.as_deref(), Some(&b"mail"[..]));
    assert_eq!(got[&8].flags, ["\\Seen"]);
}

#[test]
fn body_batches_obey_one_byte_budget_for_the_entire_command() {
    for (answer, rejected) in [
        ("* 1 FETCH (UID 4 BODY[] {3}\r\nold)\r\n* 2 FETCH (UID 8 BODY[] {4}\r\nmail)\r\nA0001 OK done\r\n", false),
        ("* 1 FETCH (UID 4 BODY[] {3}\r\nold)\r\n* 2 FETCH (UID 8 BODY[] \"mail\")\r\nA0001 OK done\r\n", true),
    ] {
        let mut s = Script::new(answer);
        let result = Imap::resume(&mut s).uid_fetch_messages(&[4, 8], 6);
        if rejected {
            assert!(matches!(result, Err(ProtoError::Rejected(_))));
        } else {
            assert!(matches!(result, Err(ProtoError::Protocol(_))));
        }
    }
}

#[test]
fn oversized_literals_are_refused_unread() {
    for size in [(MAX_LITERAL + 1).to_string(), "99999999999999999999999999".to_string(), u64::MAX.to_string()] {
        let mut s = Script::new(format!("* 1 FETCH (UID 3 BODY[] {{{size}}}\r\nxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"));
        let err = Imap::resume(&mut s).uid_fetch_message(3).unwrap_err();
        assert!(matches!(&err, ProtoError::Protocol(text) if text.to_string().contains("64 MB")), "{err:?}");
        // The x's were not read as if they were the message.
        assert!(!s.finished());
    }
    // Several literals that are only too much together.
    let mut s = Script::new(format!("* 1 FETCH (A {{2}}\r\nab B {{{}}}\r\n", MAX_LITERAL - 1));
    assert!(matches!(Imap::resume(&mut s).uid_fetch_message(3), Err(ProtoError::Protocol(_))));
}

#[test]
fn storing_flags() {
    let mut s = Script::new("A0001 OK done\r\nA0002 OK done\r\nA0003 NO [READ-ONLY] mailbox is read-only\r\n");
    let mut imap = Imap::resume(&mut s);
    imap.uid_store(7, true, &["\\Seen", "\\Flagged"]).unwrap();
    imap.uid_store(7, false, &["$Forwarded"]).unwrap();
    assert_eq!(imap.uid_store(8, true, &["\\Deleted"]), Err(ProtoError::Rejected("[READ-ONLY] mailbox is read-only".into())));
    assert_eq!(
        s.sent(),
        "A0001 UID STORE 7 +FLAGS.SILENT (\\Seen \\Flagged)\r\nA0002 UID STORE 7 -FLAGS.SILENT ($Forwarded)\r\nA0003 UID STORE 8 +FLAGS.SILENT (\\Deleted)\r\n"
    );

    // A keyword as long as servers take them, and one longer.
    let mut s = Script::new("A0001 OK done\r\n");
    let mut imap = Imap::resume(&mut s);
    imap.uid_store(7, true, &[&"k".repeat(128)]).unwrap();
    assert!(matches!(imap.uid_store(7, true, &[&"k".repeat(129)]), Err(ProtoError::Protocol(_))));

    // Nothing to store, or nothing to store it on: the server isn't asked.
    let mut s = Script::new("A0001 OK done\r\n");
    let mut imap = Imap::resume(&mut s);
    assert_eq!(imap.uid_store(7, true, &[]), Ok(()));
    assert!(matches!(imap.uid_store(0, true, &["\\Seen"]), Err(ProtoError::Protocol(_))));
    assert_eq!(s.sent(), "");

    for bad in ["", "\\", "two words", "\\Seen) (\\Deleted", "\\\\Seen", "a\r\nb", "sée"] {
        let mut s = Script::new("A0001 OK done\r\n");
        let mut imap = Imap::resume(&mut s);
        assert!(matches!(imap.uid_store(7, true, &[bad]), Err(ProtoError::Protocol(_))), "{bad:?}");
        assert!(matches!(imap.append("Sent", &["\\Seen", bad], b"x"), Err(ProtoError::Protocol(_))), "{bad:?}");
        assert_eq!(s.sent(), "", "{bad:?}");
    }
}

#[test]
fn moving_and_copying_say_where_the_messages_went() {
    // A copy answers in its last line, a move before the messages leave (RFC 6851).
    let mut server = String::new();
    server += "A0001 OK [COPYUID 38505 304,319:320 3956:3958] Done\r\n";
    server += "* OK [COPYUID 432432 42:43 1202:1203] moved\r\n* 2 EXPUNGE\r\n* 1 EXPUNGE\r\nA0002 OK Done\r\n";
    // Nothing matched, or a server without UIDPLUS: done, and nothing known.
    server += "A0003 OK No messages\r\nA0004 OK done\r\n";
    server += "A0005 NO [TRYCREATE] no such mailbox\r\n";
    let mut s = Script::new(server);
    let mut imap = Imap::resume(&mut s);
    assert_eq!(
        imap.uid_copy("304,319:320", "Archive").unwrap(),
        Some(Copied { uid_validity: 38_505, uids: vec![(304, 3956), (319, 3957), (320, 3958)] })
    );
    assert_eq!(imap.uid_move("42:43", "Entw&APw-rfe").unwrap(), Some(Copied { uid_validity: 432_432, uids: vec![(42, 1202), (43, 1203)] }));
    assert_eq!(imap.uid_move("99", "Archive"), Ok(None));
    assert_eq!(imap.uid_copy("7", "Sent \"old\" mail"), Ok(None));
    assert_eq!(imap.uid_copy("7", "Nowhere"), Err(ProtoError::Rejected("[TRYCREATE] no such mailbox".into())));
    assert_eq!(
        s.sent(),
        "A0001 UID COPY 304,319:320 \"Archive\"\r\nA0002 UID MOVE 42:43 \"Entw&APw-rfe\"\r\nA0003 UID MOVE 99 \"Archive\"\r\n\
         A0004 UID COPY 7 \"Sent \\\"old\\\" mail\"\r\nA0005 UID COPY 7 \"Nowhere\"\r\n"
    );
}

#[test]
fn starttls_hands_the_stream_back() {
    let mut s = Script::new("* OK ready\r\n* CAPABILITY IMAP4rev1 STARTTLS\r\nA0001 OK done\r\nA0002 OK begin TLS now\r\n");
    let mut imap = Imap::connect(&mut s).unwrap();
    assert!(imap.capabilities().unwrap().contains(&"STARTTLS".to_string()));
    let stream = imap.starttls().unwrap();
    assert_eq!(stream.sent(), "A0001 CAPABILITY\r\nA0002 STARTTLS\r\n");
    // The session starts afresh inside TLS.
    let mut s = Script::new("A0001 OK done\r\n");
    Imap::resume(&mut s).capabilities().unwrap();

    let mut s = Script::new("A0001 BAD no TLS here\r\n");
    assert_eq!(Imap::resume(&mut s).starttls().unwrap_err(), ProtoError::Rejected("no TLS here".into()));
}

#[test]
fn text_slipped_in_before_tls_is_refused() {
    // Both lines arrive in one read, as an attacker in the middle would send them.
    let mut s = Script::whole("A0001 OK begin TLS now\r\nA0002 OK [CAPABILITY IMAP4rev1] injected\r\n");
    assert!(matches!(Imap::resume(&mut s).starttls(), Err(ProtoError::Protocol(_))));
}

/// Everything a client does, against whatever the "server" says.
fn drive(server: &[u8]) {
    let mut s = Script::new(server);
    if let Ok(mut imap) = Imap::connect(&mut s) {
        let _ = imap.capabilities();
        let _ = imap.login("ada", "hunter2");
        let _ = imap.login("ädä", "pässword");
        let _ = imap.list();
        let _ = imap.select("INBOX", true);
        let _ = imap.uid_fetch_flags("1:*");
        let _ = imap.uid_fetch_sizes("1:*");
        let _ = imap.uid_fetch_message(1);
        let _ = imap.uid_fetch_header(1);
        let _ = imap.fetch_newest_fields(10, &["Message-ID"], 1_000);
        let _ = imap.uid_store(1, true, &["\\Seen"]);
        let _ = imap.uid_store_set("1:3,7", false, &["\\Flagged"]);
        let _ = imap.uid_move("1:3", "Archive");
        let _ = imap.uid_copy("7", "Entw&APw-rfe");
        let _ = imap.uid_expunge("7");
        let _ = imap.create("Projects/New");
        let _ = imap.subscribe("Projects/New");
        let _ = imap.append("Sent", &["\\Seen"], b"Subject: x\r\n\r\n");
        let _ = imap.uid_search_header("Message-ID", "<a.1@example.org>");
        let _ = imap.uid_fetch_flags_gmail("1:*");
        let _ = imap.uid_search_gmail("1:500", "category:social");
        let _ = imap.logout();
    }
    // Changes, by a session that was told it may make them.
    let mut s = Script::new(server);
    let mut imap = Imap::resume(&mut s);
    imap.capabilities = Some(vec!["MOVE".into(), "UIDPLUS".into()]);
    let _ = imap.select("INBOX", false);
    let _ = imap.uid_move("1,3:5", "Archive");
    let _ = imap.uid_copy("1", "Archive");
    let _ = imap.uid_expunge("1,3:5");
    let _ = imap.uid_store_set("2", true, &["\\Deleted"]);
    let mut s = Script::new(server);
    let mut imap = Imap::resume(&mut s);
    let _ = imap.uid_fetch_message(1);
    let _ = imap.uid_fetch_header(1);
    let _ = imap.list();
    let _ = imap.uid_fetch_flags("1:*");
    let _ = imap.starttls();
    // With a token: after a go-ahead, and with the command.
    let mut s = Script::new(server);
    let mut imap = Imap::resume(&mut s);
    let _ = imap.authenticate_xoauth2("ada@example.org", "tok.en-123");
    let _ = imap.list();
    let mut s = Script::new(server);
    let mut imap = Imap::resume(&mut s);
    imap.capabilities = Some(vec!["SASL-IR".into(), "AUTH=XOAUTH2".into()]);
    let _ = imap.authenticate_xoauth2("ada@example.org", "tok.en-123");
    let _ = imap.select("INBOX", true);
}

proptest! {
    #[test]
    fn arbitrary_server_bytes_never_panic_or_hang(server in proptest::collection::vec(any::<u8>(), 0..600)) {
        drive(&server);
        // And after a proper greeting, so the session gets going.
        let mut greeted = b"* OK ready\r\n".to_vec();
        greeted.extend_from_slice(&server);
        drive(&greeted);
    }
}

#[test]
fn the_start_of_a_message_arrives_without_setting_seen() {
    // #653: the header and the first bytes of the text of mail older than the window.
    let start = b"From: ada@example.org\r\nSubject: Old\r\n\r\nThe first wor";
    let mut server = with_literal("* 5 FETCH (UID 12 FLAGS () INTERNALDATE \"17-Jul-1996 02:44:25 -0700\" BODY[]<0> ", start, ")\r\n");
    server.extend_from_slice(b"A0001 OK done\r\n");
    let mut s = Script::new(server);
    let got = Imap::resume(&mut s).uid_fetch_start(12, 16_384).unwrap().unwrap();
    assert_eq!((got.uid, got.internal_date.as_deref(), got.body.as_deref()), (12, Some("17-Jul-1996 02:44:25 -0700"), Some(&start[..])));
    assert_eq!(s.sent(), "A0001 UID FETCH 12 (UID FLAGS INTERNALDATE BODY.PEEK[]<0.16384>)\r\n");
    // A short message may come whole, under the name of the whole.
    let mut s = Script::new("* 1 FETCH (UID 3 BODY[] {2}\r\nok)\r\nA0001 OK done\r\n");
    assert_eq!(Imap::resume(&mut s).uid_fetch_start(3, 100).unwrap().unwrap().body, Some(b"ok".to_vec()));
    // A header alone is not what was asked for, and no answer is none.
    let mut s = Script::new("* 1 FETCH (UID 3 BODY[HEADER] {2}\r\n\r\n)\r\nA0001 OK done\r\n");
    assert_eq!(Imap::resume(&mut s).uid_fetch_start(3, 100), Ok(None));
    let mut s = Script::new("A0001 OK nothing\r\n");
    assert_eq!(Imap::resume(&mut s).uid_fetch_start(3, 100), Ok(None));
    // A whole message is not the start of one: what a fetch of all of it is told stays its own.
    let mut s = Script::new("* 1 FETCH (UID 3 BODY[]<0> {2}\r\nok)\r\nA0001 OK done\r\n");
    assert_eq!(Imap::resume(&mut s).uid_fetch_message(3), Ok(None));
}
