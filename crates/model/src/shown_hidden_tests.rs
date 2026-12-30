// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A picture the HTML names but the reading pane draws in none of the message's looks (#2806: in
//! a `<template>`, hidden by an attribute or a style, past the most blocks it lays out) is listed
//! as an attachment, so that no file is hidden by what the body says of it (AU3-15).

use proptest::prelude::*;

use crate::search::Query;
use crate::shown::shown_ids;
use crate::{Attachment, Body, Condition, Message};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
const ID: &str = "logo@a.example";
const IMG: &str = "<img src=\"cid:logo@a.example\">";

/// A message of `html` with an inline PNG whose `Content-ID` is [`ID`].
fn message(html: &str) -> Message {
    let logo = Attachment { content_id: ID.into(), inline: true, ..Attachment::new("logo.png", "image/png", PNG.to_vec()) };
    Message { body: Body { text: String::new(), html: Some(html.into()) }, attachments: vec![logo], ..Default::default() }
}

/// Whether the picture is listed: in the list, the paperclip, `has:attachment` and a rule's "has
/// an attachment", which must agree.
fn listed(html: &str) -> bool {
    let m = message(html);
    let all = [
        m.listed_attachments().count() == 1,
        m.has_attachments(),
        Query::parse("has:attachment").matches(&m, 0),
        Condition::HasAttachment.matches(&m),
        !shown_ids(html).shows(ID),
    ];
    assert!(all.iter().all(|x| *x == all[0]), "{all:?}: {}", html.get(..200).unwrap_or(html));
    all[0]
}

/// Whether some look of `html` draws the part [`ID`] names, laid out as the pane lays it out.
fn drawn(html: &str) -> bool {
    let (envs, every) = mailcraft_html::media_envs(&mailcraft_html::media_lists(html));
    assert!(every);
    envs.iter().any(|env| {
        let blocks = mailcraft_html::parse_in(html, env).blocks;
        mailcraft_html::images(&blocks).iter().any(|b| matches!(&b.kind, mailcraft_html::BlockKind::Image { src, .. } if src == "cid:logo@a.example"))
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]
    /// Tag soup that hides things: the picture is listed exactly when no look draws it.
    #[test]
    fn a_picture_is_listed_exactly_when_no_look_draws_it(pieces in proptest::collection::vec(prop_oneof![
        Just(IMG), Just(IMG), Just(IMG), Just("<img hidden src=\"cid:logo@a.example\">"), Just("<img class=n src=\"cid:logo@a.example\">"),
        Just("<template>"), Just("</template>"), Just("<div hidden>"), Just("<div style=\"display:none\">"), Just("<div class=h>"),
        Just("<div class=n>"), Just("<div class=w>"), Just("<div>"), Just("</div>"), Just("</div>"), Just("<p class=h>"), Just("<p>"), Just("</p>"),
        Just("<span style=\"visibility:hidden\">"), Just("</span>"), Just("<table><tr><td class=h>"), Just("<td>"), Just("<tr hidden>"),
        Just("</td></tr></table>"), Just("<svg>"), Just("</svg>"), Just("Hello "), Just("<!--"), Just("-->"), Just("<b>"), Just("</b>"),
    ], 0..24)) {
        let html = format!(
            "<style>.h {{ display: none }} .n {{ display: none }} @media (max-width: 600px) {{ .n {{ display: block }} .w {{ display: none }} }}</style>{}",
            pieces.concat()
        );
        prop_assert_eq!(listed(&html), !drawn(&html), "{}", html);
    }
}
