// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A category a rule puts on mail joins the list of categories, as one put on by hand does
//! (#2171), so that it can be given a colour. (Which list, and where mail is taken into another
//! account, has its tests in the model: `rule_categories_tests`.)

use mailcraft_model::GREY_CATEGORY;
use serde_json::{Value, json};

use crate::Session;

const NOW: i64 = 1_800_000_000;

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap()
}

/// The sample mailbox with a rule kept here that gives `category` to mail with an "e" in its subject.
fn sample(category: &str) -> Session {
    let mut s = Session::at(crate::sample::mailbox(NOW, 0), NOW, 0);
    let conditions = json!([{"type": "subjectContains", "value": "e"}]);
    let actions = json!([{"type": "categorize", "value": category}]);
    run(&mut s, "rules.add", json!({"name": "T", "conditions": conditions, "actions": actions, "server": false}));
    s
}

fn color(s: &mut Session, name: &str) -> Option<String> {
    let list = run(s, "category.list", json!({}));
    list["categories"].as_array().unwrap().iter().find(|c| c["name"] == name).map(|c| c["color"].as_str().unwrap().to_string())
}

#[test]
fn undoing_the_run_takes_the_name_off_the_list_and_redo_puts_it_back() {
    let mut s = sample("Rule Made");
    let before = s.mailbox.categories.clone();
    run(&mut s, "rules.run", json!({}));
    let carry = |s: &Session| s.mailbox.messages.values().filter(|m| m.has_category("Rule Made")).count();
    let carried = carry(&s);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!((&s.mailbox.categories, carry(&s)), (&before, 0));
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(carry(&s), carried);
    assert_eq!(color(&mut s, "Rule Made"), Some(GREY_CATEGORY.hex()));
}
