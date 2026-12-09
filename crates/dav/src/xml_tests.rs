// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

#[test]
fn dtd_unknown_entities_namespaces_and_incomplete_trees_fail_closed() {
    for text in [
        "<!DOCTYPE x [<!ENTITY a SYSTEM 'file:///not-read'>]><multistatus xmlns='DAV:'/>",
        "<multistatus xmlns='DAV:'>&unknown;</multistatus>",
        "<d:multistatus/>",
        "<multistatus xmlns='DAV:'><response>",
        "<multistatus xmlns='DAV:'><response></multistatus>",
        "<multistatus xmlns='DAV:'/><multistatus xmlns='DAV:'/>",
        "not XML<multistatus xmlns='DAV:'/>",
        "\u{a0}<multistatus xmlns='DAV:'/>",
        "<multistatus xmlns='wrong'/>",
        "<multistatus xmlns='DAV:'>\0</multistatus>",
        "<multistatus xmlns='DAV:'>&#0;</multistatus>",
        "<multistatus xmlns='DAV:' name='&#0;'/>",
        "",
    ] {
        assert!(parse(text.as_bytes()).is_err(), "{text}");
    }
    assert!(parse(&[0xff]).is_err());
    assert!(parse(&vec![b' '; MAX_BYTES + 1]).is_err());
}

#[test]
fn depth_and_node_counts_are_bounded() {
    let deep = format!("<multistatus xmlns='DAV:'>{}{}{}</multistatus>", "<x>".repeat(MAX_DEPTH), "text", "</x>".repeat(MAX_DEPTH));
    assert!(parse(deep.as_bytes()).is_err());
    let many = format!("<multistatus xmlns='DAV:'>{}</multistatus>", "<response/>".repeat(MAX_NODES));
    assert!(parse(many.as_bytes()).is_err());
}
