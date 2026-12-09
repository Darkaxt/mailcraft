// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use proptest::prelude::*;

use crate::fake::{Canned, FakeAgent};
use crate::{Answer, Client, Error, MAX_DATA, MAX_INQUIRIES, MAX_LINE, MAX_LINES, MAX_STATUS};

#[test]
fn a_greeting_then_a_command_with_data_status_and_comments() {
    let agent = FakeAgent::new().on("GETINFO version", "# here it comes\nS PROGRESS x\nD 2.4%2E7\nD -beta\nOK done\n");
    let mut client = Client::connect(agent).unwrap();
    let r = client.command("GETINFO version").unwrap();
    assert_eq!(r.data, b"2.4.7-beta".to_vec());
    assert_eq!(r.status("PROGRESS"), Some("x"));
    assert_eq!(r.ok, "done");
    assert!(client.into_inner().done());
}

#[test]
fn junk_breaks_the_connection_for_good() {
    let agent = FakeAgent::new().on("NOP", "HELLO\n");
    let mut client = Client::connect(agent).unwrap();
    assert!(matches!(client.command("NOP"), Err(Error::Protocol(_))));
    assert_eq!(client.command("NOP").unwrap_err(), Error::Broken);
}

#[test]
fn commands_that_cant_go_on_one_line_are_never_sent() {
    let mut client = Client::connect(FakeAgent::new()).unwrap();
    for bad in ["", "NOP\nBYE", "NOP\r", "NOP\0"] {
        assert!(matches!(client.command(bad), Err(Error::Refused(_))), "{bad:?}");
    }
    assert!(matches!(client.command(&"A".repeat(MAX_LINE)), Err(Error::Refused(_))));
    let agent = client.into_inner();
    assert!(agent.sent.is_empty());
}

#[test]
fn too_many_inquiries_status_lines_lines_or_data_are_stopped() {
    let inquiries = "INQUIRE X\n".repeat(MAX_INQUIRIES + 1);
    let agent = FakeAgent::new().on("NOP", inquiries);
    let mut client = Client::connect(agent).unwrap();
    // Each inquiry is answered with an empty D … END that the script doesn't expect: what matters
    // is that the client stops.
    assert_eq!(client.transact("NOP", &mut |_| Answer::Data(Vec::new())).err(), Some(Error::TooMuch));

    let status = "S X y\n".repeat(MAX_STATUS + 1);
    let mut client = Client::connect(Canned::new(format!("OK\n{status}OK\n"))).unwrap();
    assert_eq!(client.command("NOP").err(), Some(Error::TooMuch));

    let comments = "#\n".repeat(MAX_LINES + 1);
    let mut client = Client::connect(Canned::new(format!("OK\n{comments}OK\n"))).unwrap();
    assert_eq!(client.command("NOP").err(), Some(Error::TooMuch));

    let line = format!("D {}\n", "x".repeat(MAX_LINE - 3));
    let data = line.repeat(MAX_DATA / (MAX_LINE - 3) + 1);
    let mut client = Client::connect(Canned::new(format!("OK\n{data}OK\n"))).unwrap();
    assert_eq!(client.command("NOP").err(), Some(Error::TooMuch));
}

#[test]
fn debug_never_shows_data() {
    let agent = FakeAgent::new().on("PKDECRYPT", "D secret\nOK\n");
    let mut client = Client::connect(agent).unwrap();
    let r = client.command("PKDECRYPT").unwrap();
    let shown = format!("{r:?} {:?}", Answer::Data(b"secret".to_vec()));
    assert!(!shown.contains("secret"), "{shown}");
}

proptest! {
    #[test]
    fn any_server_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..4096)) {
        if let Ok(mut client) = Client::connect(Canned::new(&bytes)) {
            for _ in 0..8 {
                let _ = client.transact("NOP", &mut |i| if i.keyword.len() % 2 == 0 { Answer::Data(b"x\n%".to_vec()) } else { Answer::Cancel });
            }
        }
    }
}

#[test]
fn growing_a_buffer_wipes_the_old_allocation() {
    let mut buf = Vec::with_capacity(4);
    buf.extend_from_slice(b"key!");
    let old = crate::grow(&mut buf, 9);
    assert!(old.iter().all(|b| *b == 0), "{old:?}");
    assert_eq!(buf, b"key!");
    crate::extend_wiped(&mut buf, b"more bytes");
    assert_eq!(buf, b"key!more bytes");

    let mut buf = b"0123456789".to_vec();
    crate::discard_front(&mut buf, 4);
    assert_eq!(buf, b"456789");
    crate::discard_front(&mut buf, 99);
    assert!(buf.is_empty());
}
