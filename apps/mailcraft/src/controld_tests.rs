// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! ControlD's answers: asked once, kept on disk by a hash of the domain, asked again when out of
//! date, and Dragonfly left alone after a 429. Nothing here goes to the network.

use std::cell::RefCell;

use mailcraft_model::controld::{PENDING_AGAIN, RESOLVERS_KEPT, Security};

use super::*;

const NOW: i64 = 1_796_000_000;
const COMPLETE: &str = r#"{"body":{"features":{"classification":{"categories":[{"confidence":0.97,"confidenceLabel":"high","dangerous":false,"id":1005,"name":"Shopping","reasoning":"A shop.","sensitive":false}]}},"status":"complete"},"success":true}"#;
const PENDING: &str = r#"{"body":{"features":{},"status":"in_progress"},"success":true}"#;
const GROUPINGS: &str = r#"{"body":{"groupings":[{"categoryIds":[1005],"id":"commerce"}]},"success":true}"#;

/// A stand-in ControlD that notes what it is asked: blocks by `p2` and up, and answers Dragonfly
/// with `dragonfly`.
struct Fake {
    asked: RefCell<Vec<String>>,
    dragonfly: RefCell<(u16, String)>,
}

impl Fake {
    fn new(status: u16, body: &str) -> Fake {
        Fake { asked: RefCell::new(Vec::new()), dragonfly: RefCell::new((status, body.into())) }
    }

    fn look_up(&self, store: &Store, domain: &str, now: i64, alive: &Arc<()>) -> Result<Verdict, String> {
        let resolvers = |d: &str| -> Result<[bool; 4], String> {
            self.asked.borrow_mut().push(format!("resolvers {d}"));
            Ok([false, true, true, true])
        };
        let dragonfly = |d: &str| -> Result<(u16, Vec<u8>), String> {
            self.asked.borrow_mut().push(format!("dragonfly {d}"));
            let (status, body) = self.dragonfly.borrow().clone();
            Ok((status, body.into_bytes()))
        };
        let groupings = || -> Result<(u16, Vec<u8>), String> {
            self.asked.borrow_mut().push("groupings".into());
            Ok((200, GROUPINGS.as_bytes().to_vec()))
        };
        store.look_up(domain, &Arc::downgrade(alive), now, &Ask { resolvers: &resolvers, dragonfly: &dragonfly, groupings: &groupings })
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.borrow_mut())
    }
}

#[test]
fn a_domain_is_asked_about_once_and_kept_by_its_hash() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    let alive = Arc::new(());
    let fake = Fake::new(200, COMPLETE);
    let store = Store::at(Some(path.clone()));
    let verdict = fake.look_up(&store, "Shop.Example.", NOW, &alive).unwrap();
    assert_eq!(verdict.blocked, Some(Security::Ads));
    assert_eq!(verdict.categories[0].name, "Shopping");
    assert_eq!(verdict.categories[0].group.as_deref(), Some("commerce"));
    assert_eq!(fake.take(), ["resolvers shop.example", "groupings", "dragonfly shop.example"]);

    // Asked again a moment later, or by the next run: nothing goes out.
    assert_eq!(fake.look_up(&store, "shop.example", NOW + 60, &alive).unwrap(), verdict);
    let next_run = Store::at(Some(path.clone()));
    assert_eq!(fake.look_up(&next_run, "shop.example", NOW + 120, &alive).unwrap(), verdict);
    assert!(fake.take().is_empty());
    // The file names no domain, only its hash.
    let file = std::fs::read_to_string(&path).unwrap();
    assert!(!file.contains("shop.example") && file.contains(&Digest::of(b"shop.example").hex()), "{file}");

    // A day later the resolvers are asked again; Dragonfly's answer holds for 30 days.
    fake.look_up(&next_run, "shop.example", NOW + RESOLVERS_KEPT, &alive).unwrap();
    assert_eq!(fake.take(), ["resolvers shop.example"]);
}

#[test]
fn only_a_registrable_domain_is_asked_about_and_nothing_once_turned_off() {
    let fake = Fake::new(200, COMPLETE);
    let store = Store::at(None);
    let alive = Arc::new(());
    for wrong in ["", "someone@shop.example", "https://shop.example/", "mail.shop.example", "192.0.2.1 x"] {
        assert!(fake.look_up(&store, wrong, NOW, &alive).is_err(), "{wrong}");
    }
    let gone = Arc::new(());
    let weak = Arc::downgrade(&gone);
    drop(gone);
    let never = |_: &str| -> Result<[bool; 4], String> { panic!("asked") };
    let never_dragonfly = |_: &str| -> Result<(u16, Vec<u8>), String> { panic!("asked") };
    let never_groupings = || -> Result<(u16, Vec<u8>), String> { panic!("asked") };
    let ask = Ask { resolvers: &never, dragonfly: &never_dragonfly, groupings: &never_groupings };
    assert!(store.look_up("shop.example", &weak, NOW, &ask).is_err());
    assert!(fake.take().is_empty());
}

#[test]
fn still_classifying_is_asked_again_and_a_429_stops_dragonfly() {
    let store = Store::at(None);
    let alive = Arc::new(());
    let fake = Fake::new(200, PENDING);
    assert!(fake.look_up(&store, "new.example", NOW, &alive).unwrap().pending);
    fake.take();
    // Not before a few minutes.
    assert!(fake.look_up(&store, "new.example", NOW + 60, &alive).unwrap().pending);
    assert!(fake.take().is_empty());

    // Then Dragonfly says too many: nobody's asked of it until the time it gave.
    *fake.dragonfly.borrow_mut() = (429, r#"{"error":{"resetAt":1796001000}}"#.into());
    fake.look_up(&store, "new.example", NOW + PENDING_AGAIN, &alive).unwrap();
    assert_eq!(fake.take(), ["dragonfly new.example"]);
    *fake.dragonfly.borrow_mut() = (200, COMPLETE.into());
    let verdict = fake.look_up(&store, "other.example", NOW + PENDING_AGAIN, &alive).unwrap();
    assert_eq!(fake.take(), ["resolvers other.example"], "the resolvers alone");
    assert_eq!((verdict.blocked, verdict.categories.len()), (Some(Security::Ads), 0));
    // After it, Dragonfly is asked again.
    let verdict = fake.look_up(&store, "other.example", 1_796_001_000, &alive).unwrap();
    assert_eq!(fake.take(), ["dragonfly other.example"]);
    assert_eq!(verdict.categories.len(), 1);
}

#[test]
fn dragonfly_gone_leaves_the_resolvers_answer() {
    let store = Store::at(None);
    let alive = Arc::new(());
    let fake = Fake::new(404, "<html>gone</html>");
    let verdict = fake.look_up(&store, "shop.example", NOW, &alive).unwrap();
    assert_eq!(verdict, Verdict { blocked: Some(Security::Ads), categories: Vec::new(), pending: false });
}
