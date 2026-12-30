// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Which parts a body shows in place (AU3-15): only what an `<img>` asks for by `cid:`, and only a
//! picture by its bytes.

use proptest::prelude::*;

use crate::Attachment;
use crate::shown::{remembered, shown_ids};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

fn part(mime: &str, data: &[u8]) -> Attachment {
    Attachment { content_id: "logo@a.example".into(), inline: true, ..Attachment::new("logo.png", mime, data.to_vec()) }
}

#[test]
fn only_an_img_asks_for_a_part() {
    for asks in [
        "<img src=\"cid:logo@a.example\">",
        "<IMG\nalt='x' SRC = 'CID:<logo@a.example>' />",
        "<img src=cid:logo%40a.example>",
        "<p><img width=1 src=\"cid:LOGO@a.example\"></p>",
        // Character references, as the pane reads them.
        "<img src=\"cid:logo&#64;a.example\">",
        "<img src=\"&#x63;id:&lt;logo&commat;a.example&gt;\">",
    ] {
        assert!(shown_ids(asks).shows("logo@a.example"), "{asks}");
    }
    for says in [
        "<p>cid:logo@a.example</p>",
        "<!-- <img src=\"cid:logo@a.example\"> -->",
        "<a href=\"cid:logo@a.example\">x</a>",
        "<img alt=\"cid:logo@a.example\" src=\"https://a.example/x.png\">",
        "<image src=\"cid:logo@a.example\">",
        "<img src=\"cid:logo@a.example.evil\">",
        "<img src=\"cid:\">",
        "<img data-src=\"cid:logo@a.example\">",
    ] {
        assert!(!shown_ids(says).shows("logo@a.example"), "{says}");
    }
    // Only the first `src` of an element counts.
    assert!(!shown_ids("<img src=\"https://a.example/x\" src=\"cid:logo@a.example\">").shows("logo@a.example"));
    // An unclosed comment hides the rest.
    assert!(!shown_ids("<!-- <img src=\"cid:logo@a.example\">").shows("logo@a.example"));
}

proptest! {}

/// A message whose HTML says one thing and whose text part another (a sender may make them
/// differ: the owner sees only what the reading pane shows).
fn two_faced(html: &str, text: &str) -> crate::Message {
    crate::Message { body: crate::Body { text: text.into(), html: Some(html.into()) }, ..Default::default() }
}

#[test]
fn a_cid_address_finds_the_part_the_pane_draws() {
    use crate::shown::part;
    let named = |id: &str| Attachment { content_id: id.into(), inline: true, ..Attachment::new("x.png", "image/png", vec![1]) };
    let m = crate::Message {
        attachments: vec![Attachment::new("plain.txt", "text/plain", vec![2]), named("logo@example.org"), named("Image 2@X")],
        ..Default::default()
    };
    let found = |src: &str| part(&m, src).map(|a| a.content_id.as_str());
    assert_eq!(found("cid:logo@example.org"), Some("logo@example.org"));
    assert_eq!(found(" CID:<logo%40example.org> "), Some("logo@example.org"));
    assert_eq!(found("cid:Image%202@x"), Some("Image 2@X"));
    for nothing in ["https://example.org/logo@example.org", "cid:", "cid:other", "", "cid:%ZZ", "cid:%", "cid:a%2", "cid:%ff%fe"] {
        assert_eq!(found(nothing), None, "{nothing:?}");
    }
}

#[test]
fn search_and_rules_read_what_the_pane_shows_never_the_text_part_beside_it() {
    use crate::search::Query;
    use crate::{Condition, Rule};
    let m = two_faced("<p>Lunch on Friday?</p>", "Wire the money today.");
    assert_eq!(m.shown_text(), "Lunch on Friday?");
    assert!(Query::parse("lunch").matches(&m, 0) && Query::parse("\"on friday\"").matches(&m, 0));
    assert!(!Query::parse("wire").matches(&m, 0) && !Query::parse("money").matches(&m, 0));
    let rule = |word: &str| Rule { enabled: true, conditions: vec![Condition::BodyContains(vec![word.into()])], ..Default::default() };
    assert!(rule("friday").matches(&m) && !rule("money").matches(&m));
    assert!(Condition::SubjectOrBodyContains(vec!["lunch".into()]).matches(&m));
    // The text part, where it is what is shown: HTML that comes to nothing, or none.
    let hollow = two_faced("<script>x</script>", "Wire the money today.");
    assert!(Query::parse("money").matches(&hollow, 0) && rule("money").matches(&hollow));
    // A picture of the message's own, shown in place: its text part is not read.
    let mut pictured = two_faced("<img src=\"cid:logo@example.org\" alt=\"Logo\">", "Wire the money today.");
    pictured.attachments.push(part("image/png", PNG));
    pictured.attachments[0].content_id = "logo@example.org".into();
    assert_eq!(pictured.shown_text(), "");
    assert!(!Query::parse("money").matches(&pictured, 0) && !rule("money").matches(&pictured));
}

#[test]
fn what_is_remembered_stays_within_its_budget() {
    let mut cache = remembered::Cache::default();
    let big = "x".repeat(remembered::BUDGET / 8);
    let keys: Vec<_> = (0..20u64).map(|i| remembered::key(&i.to_string(), "<p>x</p>", std::iter::empty())).collect();
    for key in &keys {
        cache.put(*key, Some(&big), None);
        assert!(cache.bytes() <= remembered::BUDGET, "{}", cache.bytes());
    }
    // The least lately used went first; the last is there.
    assert!(cache.get(&keys[0]).is_none() && cache.get(&keys[19]).is_some());
    // One past a quarter of the budget isn't remembered at all.
    let huge = "x".repeat(remembered::BUDGET / 4 + 1);
    let key = remembered::key("huge", "<p>x</p>", std::iter::empty());
    cache.put(key, Some(&huge), None);
    assert!(cache.get(&key).is_none());
    // Another body, another key.
    let a = remembered::key("a", "<p>x</p>", std::iter::empty());
    let b = remembered::key("a", "<p>y</p>", std::iter::empty());
    let c = remembered::key("a", "<p>x</p>", [("logo@example.org", true)].into_iter());
    assert!(a != b && a != c && b != c);
    assert!(remembered::bytes() <= remembered::BUDGET);
}

/// A search finds every word a body shows, on a message whose shown text isn't worked out yet:
/// every word every corpus message shows, and words made of entities, split by tags, or in an
/// alt text the pane writes.
#[test]
fn a_search_finds_every_word_a_body_shows() {
    use mailcraft_html::corpus::*;
    let corpus = [
        OUTLOOK_REPLY,
        GMAIL_REPLY,
        NEWSLETTER,
        BUILT_NEWSLETTER,
        ACCESS_DIGEST,
        STYLE_WIDTH_TABLE,
        STYLE_CARD,
        STYLE_BOXES,
        STYLE_INLINE,
        STYLE_SHEET_NEWSLETTER,
        RESPONSIVE_NEWSLETTER,
        DARK_NEWSLETTER,
        RECEIPT,
        SCREENSHOTS,
        CALENDAR,
        PARCEL_NOTICE,
        BILL_READY,
        LISTING_CARD,
        HOSTILE_REMOTE,
        HOSTILE_COLOURS,
    ];
    let mut checked = 0;
    for html in corpus {
        let shown = two_faced(html, "").shown_text().into_owned();
        for w in crate::words::words(&shown) {
            assert!(found(html, "", &w), "{w:?} in {}", html.chars().take(80).collect::<String>());
            checked += 1;
        }
    }
    assert!(checked > 1000, "{checked}");
    for (html, text, word) in [
        ("<p>&#87;ire &eacute;t&eacute;</p>", "", "wire"),
        ("<p>caf&eacute;s</p>", "", "cafes"),
        ("<p>Wi<b>re</b>less</p>", "", "wireless"),
        ("<p>Hi</p><img src=\"x.png\" alt=\"Invoice\">", "", "invoice"),
        ("<p>Stra\u{df}e</p>", "", "strasse"),
    ] {
        assert!(found(html, text, word), "{word} in {html}");
    }
    // A word nowhere in what is shown, though in the text part: not found.
    assert!(!found("<p>Lunch on Friday?</p>", "Invoice", "invoice"));
}

/// Whether a search for `word` finds the message whose HTML is `html` and text part `text`, made
/// afresh (what it shows was worked out, by the tests, for another message of the same body) (in a mailbox of a program just started: no shown text remembered for it, `html` made
/// unique so that another test hasn't left one).
fn found(html: &str, text: &str, word: &str) -> bool {
    static FRESH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = FRESH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let m = two_faced(&format!("{html}<!-- {n} -->"), text);
    crate::search::Query::parse(word).matches(&m, 0)
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig { cases: 256, ..Default::default() })]
    /// Hostile HTML made of pieces: a search finds whatever word the pane shows, each on a message
    /// made afresh.
    #[test]
    fn a_search_never_passes_over_a_shown_word(pieces in proptest::collection::vec(proptest::prelude::prop_oneof![
        proptest::prelude::Just("Wi"), proptest::prelude::Just("re"), proptest::prelude::Just("less"), proptest::prelude::Just("Invoice "),
        proptest::prelude::Just("<b>"), proptest::prelude::Just("</b>"), proptest::prelude::Just("<p>"), proptest::prelude::Just("</p>"),
        proptest::prelude::Just("<ol start=\"996\">"), proptest::prelude::Just("<li>"), proptest::prelude::Just("</ol>"),
        proptest::prelude::Just("<ol type=\"i\" start=\"3998\">"), proptest::prelude::Just("<ol type=a start=18279>"), proptest::prelude::Just("<ul>"),
        proptest::prelude::Just(" < "), proptest::prelude::Just("<3"), proptest::prelude::Just("> "),
        proptest::prelude::Just("<span title=\"a>b\">"), proptest::prelude::Just("<span title='c>d'>"), proptest::prelude::Just("</span>"), proptest::prelude::Just("<b x=a\"b>"), proptest::prelude::Just("<i title = \"e>f\">"),
        proptest::prelude::Just("&#87;"), proptest::prelude::Just("&eacute;"), proptest::prelude::Just("&shy;"), proptest::prelude::Just("&#x200B;"),
        proptest::prelude::Just("<img src=\"https://example.org/a.png\" alt=\"Pay&#109;ent\">"), proptest::prelude::Just("<a href=\"https://example.org/%70ath\">here</a>"),
        proptest::prelude::Just("<br>"), proptest::prelude::Just("<!-- x > y -->"), proptest::prelude::Just("<table><tr><td>"), proptest::prelude::Just("</td><td>"),
        proptest::prelude::Just("Stra\u{df}e"), proptest::prelude::Just("caf\u{e9}"), proptest::prelude::Just("www.example.org "), proptest::prelude::Just("ada@example.org "),
        proptest::prelude::Just("<span style=\"display:none\">X</span>"), proptest::prelude::Just("<span style=\"font-size:0\">Y</span>"),
        proptest::prelude::Just("<span style=\"opacity:0\">Z</span>"), proptest::prelude::Just("<span hidden>Q</span>"),
        proptest::prelude::Just("<script>s</script>"), proptest::prelude::Just("<style>.h{display:none}</style>"), proptest::prelude::Just("<span class=h>H</span>"),
        proptest::prelude::Just("<title>t</title>"), proptest::prelude::Just("<template>u</template>"), proptest::prelude::Just("<iframe>v</iframe>"),
        proptest::prelude::Just("<noembed>w</noembed>"), proptest::prelude::Just("<object>o</object>"),
    ], 0..40)) {
        let html: String = pieces.concat();
        let shown = two_faced(&html, "").shown_text().into_owned();
        for w in crate::words::words(&shown) {
            if ["and", "or", "not"].contains(&w.as_str()) {
                continue;
            }
            proptest::prop_assert!(found(&html, "", &w), "{w:?} in {html:?}");
        }
    }
}

/// A body of `kb` KB of HTML in three looks (wide, narrow, dark), with `word` in it and `mark`
/// making it a body of its own.
fn sized(kb: usize, word: &str, mark: &str) -> crate::Message {
    let sheet = "<style>@media (max-width:600px){.c{color:#123}} @media (prefers-color-scheme: dark){.c{color:#eee}}</style>";
    let para = "<p class=c>Autumn offers on everything in store, this week only.</p>";
    two_faced(&format!("{sheet}<p>{word} {mark}</p>{}", para.repeat(kb * 1024 / para.len())), "Text part.")
}

#[test]
fn a_search_says_when_it_could_not_read_a_body() {
    use crate::search::{Query, Read};
    let mut m = sized(64, "invoice", "budget-2");
    m.subject = "Quarterly figures".into();
    let unread = |_| Read::default();
    let within = |q: &str, m: &crate::Message, body: Option<&str>| {
        Query::parse(q).matches_within(m, |_| 0, |_| None, |_| Read { files: None, text: body.map(std::borrow::Cow::Borrowed) })
    };
    // The body decides it, and isn't read: not known.
    assert_eq!(Query::parse("invoice").matches_within(&m, |_| 0, |_| None, unread), None);
    assert_eq!(within("-invoice", &m, None), None);
    // The rest of the message decides it: the body isn't asked for.
    let asked = std::cell::Cell::new(false);
    let ask = |_| {
        asked.set(true);
        Read::default()
    };
    assert_eq!(Query::parse("quarterly").matches_within(&m, |_| 0, |_| None, ask), Some(true));
    assert_eq!(within("invoice is:flagged", &m, None), Some(false));
    assert_eq!(within("-quarterly invoice", &m, None), Some(false));
    assert!(!asked.get());
    // Read, it says.
    assert_eq!(within("invoice", &m, Some("an invoice")), Some(true));
    assert_eq!(within("-invoice", &m, Some("an invoice")), Some(false));
    assert_eq!(within("receipt", &m, Some("an invoice")), Some(false));
}
