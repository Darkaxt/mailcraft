// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

fn c(name: &str, deps: &[(&str, DepKind, bool)]) -> Crate {
    Crate { name: name.into(), deps: deps.iter().map(|(n, k, w)| Dep { name: (*n).into(), kind: *k, workspace: *w }).collect() }
}
use DepKind::*;

#[test]
fn clean_downward_graph_passes() {
    let g = [
        c("mailcraft-time", &[("kurbo", Normal, false)]),
        c("mailcraft-model", &[("mailcraft-time", Normal, true)]),
        c("mailcraft-engine", &[("mailcraft-model", Normal, true), ("mailcraft-testkit", Dev, true)]),
        c("mailcraft-ui-egui", &[("mailcraft-engine", Normal, true), ("egui", Normal, false)]),
        c("mailcraft-cli", &[("mailcraft-ui-egui", Normal, true)]),
    ];
    assert!(check(&g).is_empty(), "{:?}", check(&g));
}

#[test]
fn upward_dependency_flagged() {
    let v = check(&[c("mailcraft-model", &[("mailcraft-engine", Normal, true)])]);
    assert!(matches!(v[..], [Violation::Upward { from: 1, to: 4, .. }]));
}

#[test]
fn sideways_dependency_flagged() {
    let v = check(&[c("mailcraft-mime", &[("mailcraft-ical", Normal, true)])]);
    assert!(matches!(v[..], [Violation::Upward { from: 2, to: 2, .. }]));
}

#[test]
fn unregistered_crate_is_error() {
    let v = check(&[c("mailcraft-mystery", &[])]);
    assert!(matches!(&v[..], [Violation::Unregistered { krate }] if krate == "mailcraft-mystery"));
    assert!(v[0].to_string().contains("register"));
}

#[test]
fn testkit_only_as_dev_dependency() {
    let v = check(&[c("mailcraft-proto", &[("mailcraft-testkit", Normal, true)])]);
    assert!(matches!(v[..], [Violation::TestkitAsNormalDep { .. }]));
    assert!(check(&[c("mailcraft-proto", &[("mailcraft-testkit", Dev, true)])]).is_empty());
    // testkit itself may use anything up to L5 but not L6 crates.
    assert!(check(&[c("mailcraft-testkit", &[("mailcraft-engine", Normal, true)])]).is_empty());
    assert!(!check(&[c("mailcraft-testkit", &[("mailcraft-ui-egui", Normal, true)])]).is_empty());
}

#[test]
fn apps_and_xtask_exempt() {
    for app in ["mailcraft", "mailcraft-cli", "mailcraft-web", "xtask"] {
        assert!(check(&[c(app, &[("egui", Normal, false), ("mailcraft-ui-egui", Normal, true)])]).is_empty());
    }
}

#[test]
fn metadata_parsing() {
    let meta: Value = serde_json::from_str(
        r#"{"packages":[
            {"name":"mailcraft-model","dependencies":[
                {"name":"mailcraft-time","kind":null,"path":"/x/crates/time"},
                {"name":"serde","kind":null},
                {"name":"proptest","kind":"dev"}]},
            {"name":"mailcraft-time","dependencies":[]}
        ]}"#,
    )
    .unwrap();
    let g = from_metadata(&meta).unwrap();
    assert_eq!(g.len(), 2);
    let doc = g.iter().find(|c| c.name == "mailcraft-model").unwrap();
    assert!(doc.deps[0].workspace && !doc.deps[1].workspace);
    assert_eq!(doc.deps[2].kind, Dev);
    assert!(check(&g).is_empty());
}
