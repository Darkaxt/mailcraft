// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::socket_file::{SocketFile, SocketFileError, parse};

const NONCE: [u8; 16] = *b"\x00\x01\n\r%nonce-bytes";

fn file(port: &str) -> Vec<u8> {
    let mut f = format!("{port}\n").into_bytes();
    f.extend_from_slice(&NONCE);
    f
}

#[test]
fn the_loopback_port_and_nonce() {
    assert_eq!(parse(&file("51234")).unwrap(), SocketFile::Loopback { port: 51234, nonce: NONCE });
    assert_eq!(parse(&file("1")).unwrap(), SocketFile::Loopback { port: 1, nonce: NONCE });
}

#[test]
fn the_nonce_is_never_shown() {
    let shown = format!("{:?}", parse(&file("51234")).unwrap());
    assert_eq!(shown, "Loopback { port: 51234, .. }");
}

#[test]
fn a_redirect_to_another_computer_is_refused() {
    for remote in [
        "//host/share/S.gpg-agent",
        "\\\\host\\share\\S.gpg-agent",
        "\\\\?\\C:\\S.gpg-agent",
        "/\\host\\share",
        "\\/host/share",
        "1:/x",
        "/home/x\\..\\y",
    ] {
        let file = format!("%Assuan%\nsocket={remote}\n");
        assert_eq!(parse(file.as_bytes()), Err(SocketFileError::BadRedirect), "{remote}");
    }
}
