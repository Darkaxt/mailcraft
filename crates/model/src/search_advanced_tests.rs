// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Advanced Search's fields, read out of the search box's query and written back into it (#329).

use mailcraft_time::Date;

use crate::Importance;
use crate::search::{Advanced, Reading};

fn day(s: &str) -> Date {
    Date::parse_iso(s).unwrap()
}

fn read(q: &str) -> Advanced {
    Reading::of(q).fields
}

/// `q` with its fields changed by `change`.
fn written(q: &str, change: impl FnOnce(&mut Advanced)) -> String {
    let r = Reading::of(q);
    let mut fields = r.fields.clone();
    change(&mut fields);
    r.write(&fields)
}

#[test]
fn each_field_is_read_out_of_the_box() {
    let a = read(
        r#"lunch from:ada to:bob cc:carol subject:"q4 plan" body:numbers category:Red attachment:xlsx has:attachment is:unread importance:high received:2026-10-01..2026-10-22"#,
    );
    let want = Advanced {
        from: "ada".into(),
        to: "bob".into(),
        cc: "carol".into(),
        subject: "q4 plan".into(),
        body: "numbers".into(),
        category: "Red".into(),
        attachment: "xlsx".into(),
        attachments: Some(true),
        received_from: Some(day("2026-10-01")),
        received_to: Some(day("2026-10-22")),
        read: Some(false),
        importance: Some(Importance::High),
    };
    assert_eq!(a, want);
    // The other names a keyword is written by, a space after its colon, any case.
    let b = read("FROM: ada Categories:Red attachments:xlsx hasattachments:yes is:read importance:Low");
    assert_eq!((b.from.as_str(), b.category.as_str(), b.attachment.as_str()), ("ada", "Red", "xlsx"));
    assert_eq!((b.attachments, b.read, b.importance), (Some(true), Some(true), Some(Importance::Low)));
    // A whole address, a quote and a backslash in a value.
    let c = read(r#"from:"\"ada smith\"@example.org" subject:"say \"hi\" \\ bye""#);
    assert_eq!((c.from.as_str(), c.subject.as_str()), (r#""ada smith"@example.org"#, r#"say "hi" \ bye"#));
}

#[test]
fn a_changed_field_is_written_where_it_stood() {
    assert_eq!(written("lunch  FROM: ada  soon", |a| a.from = "bob smith".into()), "lunch  from:\"bob smith\"  soon");
    // Emptied: taken out, with the spaces after it.
    assert_eq!(written("lunch from:ada soon", |a| a.from.clear()), "lunch soon");
    assert_eq!(written("lunch from:ada", |a| a.from.clear()), "lunch");
    assert_eq!(written("from:ada", |a| a.from.clear()), "");
    // Days received in two keywords: the first takes the new range, the second goes.
    assert_eq!(
        written("received:>=2026-10-01 x received:<=2026-10-22 y", |a| a.received_to = Some(day("2026-10-23"))),
        "received:2026-10-01..2026-10-23 x y"
    );
    // A day received twice over (`received:A received:<=B`): the panel shows the first, and what it
    // writes replaces both, so that no leftover keyword narrows the list (#329).
    assert_eq!(
        written("received:2026-10-05 received:<=2026-10-20 x", |a| a.received_to = Some(day("2026-10-25"))),
        "received:2026-10-05..2026-10-25 x"
    );
    assert_eq!(written("received:2026-10-05 x received:<=2026-10-20", |a| (a.received_from, a.received_to) = (None, None)), "x");
    // A field that was empty is added at the end, in the panel's order.
    assert_eq!(
        written("lunch ", |a| {
            a.body = "x".into();
            a.from = "ada".into();
            a.received_from = Some(day("2026-10-01"));
            a.read = Some(false);
        }),
        "lunch from:ada received:>=2026-10-01 is:unread body:x"
    );
    // Only what changed is written: the others keep their spelling.
    assert_eq!(written("Categories:Red  FROM: ada", |a| a.subject = "q4".into()), "Categories:Red  FROM: ada subject:q4");
}

fn text() -> impl proptest::strategy::Strategy<Value = String> {
    proptest::string::string_regex(r#"([a-zA-Z0-9Đđ][a-zA-Z0-9 "\\Đđ.@]{0,8})?"#).unwrap()
}

fn date() -> impl proptest::strategy::Strategy<Value = Option<Date>> {
    use proptest::strategy::Strategy;
    proptest::option::of((1900i32..2200, 1u8..=12, 1u8..=28).prop_map(|(y, m, d)| Date::new(y, m, d).unwrap()))
}

/// A query of pieces in any order: words, keywords the panel reads (each field's once, so that
/// emptying it leaves no second one to be read in its place), keywords it leaves, quotes.
fn query() -> impl proptest::strategy::Strategy<Value = String> {
    use proptest::strategy::Strategy;
    const PIECES: &[&str] = &[
        "budget",
        "-x",
        "\"two words\"",
        "\"open",
        "from:ada",
        "-from:zed",
        "\"cc:q\"",
        "subject:",
        "is:read",
        "is:flagged",
        "-has:attachment",
        "received:10/22",
        "Categories:Red",
        "re:",
        "日本",
        "\\",
        "--",
        "-",
        "  ",
    ];
    proptest::sample::subsequence(PIECES, 0..PIECES.len()).prop_shuffle().prop_map(|p| p.join(" "))
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(512))]

    /// Any query and any fields: no panic, the fields are read back as written, and what the
    /// panel didn't touch is still in the query.
    #[test]
    fn fields_written_into_any_query_are_read_back(
        query in query(),
        from in text(), subject in text(), category in text(), cc in text(),
        attachments in proptest::option::of(proptest::bool::ANY),
        read_status in proptest::option::of(proptest::bool::ANY),
        from_day in date(), to_day in date(),
    ) {
        let r = Reading::of(&query);
        let fields = Advanced {
            from: from.trim().to_string(),
            subject: subject.trim().to_string(),
            category: category.trim().to_string(),
            cc: cc.trim().to_string(),
            attachments,
            read: read_status,
            received_from: from_day,
            received_to: to_day,
            ..r.fields.clone()
        };
        let w = r.write(&fields);
        let back = Reading::of(&w).fields;
        proptest::prop_assert_eq!(&back, &fields, "{:?} → {:?}", query, w);
        // Unchanged, it stays as it is.
        proptest::prop_assert_eq!(r.write(&r.fields), query);
    }
}
