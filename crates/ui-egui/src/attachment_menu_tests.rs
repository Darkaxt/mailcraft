// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The `▾` at an attachment chip's right end (#785): it opens the menu a right-click on the chip
//! opens, from the pointer and from the keyboard, in the reading pane and in a message's window.

use std::sync::{Arc, Mutex};

use egui::{PointerButton, Rect, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};
use mailcraft_model::Attachment;
use serde_json::json;

use crate::people_view::testing::{self, Window, click};
use crate::reading::attachment_key;

/// Two messages of the sample mailbox that carry files.
const A: u64 = 13;
const B: u64 = 15;

type Opened = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// The sample mailbox with `A` in the reading pane holding `a_files` and `B` holding one file,
/// and a host that notes what it is asked to open.
fn window_with(a_files: &[&str]) -> (Window, Opened) {
    let mut h = testing::window("view.mail");
    let app = h.state_mut();
    let _ = app.execute("ui.dismissReminder", json!({"all": true}));
    let file = |name: &str, bytes: &[u8]| Attachment::new(name, "application/pdf", bytes.to_vec());
    app.session.mailbox.message_mut(A).unwrap().attachments = a_files.iter().enumerate().map(|(i, n)| file(n, format!("a{i}").as_bytes())).collect();
    app.session.mailbox.message_mut(B).unwrap().attachments = vec![file("other.pdf", b"b0")];
    let opened: Opened = Default::default();
    let sink = opened.clone();
    app.services.open_file = Some(Box::new(move |name, bytes| {
        sink.lock().unwrap().push((name.to_string(), bytes.to_vec()));
        Ok(())
    }));
    app.run("mail.select", json!({"id": A})).unwrap();
    h.run_steps(5);
    (h, opened)
}

fn window() -> (Window, Opened) {
    window_with(&["notes.pdf"])
}

fn chip(h: &Window, id: u64, index: usize) -> Rect {
    h.state().hit.rect_in(0, "attachment", attachment_key(id, index)).unwrap_or_else(|| panic!("no chip {id}:{index}"))
}

fn arrow(h: &Window, id: u64, index: usize) -> Rect {
    h.state().hit.rect_in(0, "attachmentMenu", attachment_key(id, index)).unwrap_or_else(|| panic!("no ▾ {id}:{index}"))
}

/// The menu entries labelled `entry` (a menu entry's label ends with its shortcut's text, here
/// none, after a space).
fn entry_nodes<'a>(h: &'a Window, entry: &'a str) -> impl Iterator<Item = egui_kittest::Node<'a>> + 'a {
    h.query_all_by_label_contains(entry)
        .filter(move |n| n.accesskit_node().role() == Role::Button && n.accesskit_node().label().is_some_and(|l| l.trim() == entry))
}

/// Click the entry `label` of the open menu.
fn choose(h: &mut Window, label: &str) {
    let at = entry_nodes(h, label).next().unwrap_or_else(|| panic!("no {label}")).rect().center();
    click(h, at, PointerButton::Primary, 1);
}

fn opened(o: &Opened) -> Vec<(String, Vec<u8>)> {
    o.lock().unwrap().clone()
}

#[test]
fn open_from_the_arrow_opens_that_file() {
    let (mut h, o) = window_with(&["first.pdf", "second.pdf"]);
    let at = arrow(&h, A, 1).center();
    click(&mut h, at, PointerButton::Primary, 1);
    choose(&mut h, "Open");
    assert_eq!(opened(&o), vec![("second.pdf".to_string(), b"a1".to_vec())]);
    assert!(!egui::Popup::is_any_open(&h.ctx), "the menu closed");
}

#[test]
fn one_click_previews_the_attachment_and_can_turn_a_page() {
    use crate::attachment_preview::{Format, Host, Page, Render};
    use std::sync::mpsc;

    let (mut h, opened_files) = window();
    let received = Arc::new(Mutex::new(Vec::new()));
    let recorded = received.clone();
    let bytes = b"%PDF-1.7 test input".to_vec();
    let app = h.state_mut();
    app.ui.attachment_previews = true;
    app.session.mailbox.message_mut(A).unwrap().attachments = vec![Attachment::new("notes.pdf", "application/pdf", bytes.clone())];
    app.services.attachment_preview = Some(Host {
        pdf: true,
        images: false,
        craft: Vec::new(),
        render: Box::new(move |request| {
            assert_eq!(request.render, Render::Helper(Format::Pdf));
            recorded.lock().unwrap().push((request.page, request.load().unwrap().to_vec()));
            let (send, receive) = mpsc::channel();
            send.send(Ok(Page { image: egui::ColorImage::filled([2, 2], egui::Color32::WHITE), pages: 2 })).unwrap();
            receive
        }),
    });
    h.run_steps(4);
    let at = chip(&h, A, 0).center();
    click(&mut h, at, PointerButton::Primary, 1);
    h.run_steps(30);
    let next = h.state().hit.rect("attachmentPreviewNext", A).unwrap().center();
    click(&mut h, next, PointerButton::Primary, 1);
    assert_eq!(*received.lock().unwrap(), vec![(1, bytes.clone()), (2, bytes)]);
    assert!(opened(&opened_files).is_empty());
    let back = h.state().hit.rect("attachmentPreviewBack", A).unwrap().center();
    click(&mut h, back, PointerButton::Primary, 1);
    h.run_steps(2);
    assert!(h.state().hit.rect("attachmentPreviewBack", A).is_none());
}

#[test]
fn without_a_helper_single_click_keeps_the_message_and_open_still_works() {
    let (mut h, opened_files) = window();
    let at = chip(&h, A, 0).center();
    click(&mut h, at, PointerButton::Primary, 1);
    h.run_steps(10);
    assert!(h.state().hit.rect("attachmentPreviewBack", A).is_none());
    assert!(opened(&opened_files).is_empty());
    let menu = arrow(&h, A, 0).center();
    click(&mut h, menu, PointerButton::Primary, 1);
    assert!(entry_nodes(&h, "Preview Attachment").next().is_none());
    choose(&mut h, "Open");
    assert_eq!(opened(&opened_files), vec![("notes.pdf".into(), b"a0".to_vec())]);
}

#[test]
fn a_disguised_pdf_and_an_oversized_attachment_never_start_the_helper() {
    use crate::attachment_preview::{Host, MAX_INPUT_BYTES};
    let (mut h, _) = window();
    let app = h.state_mut();
    app.ui.attachment_previews = true;
    app.services.attachment_preview =
        Some(Host { pdf: true, images: false, craft: Vec::new(), render: Box::new(|_| panic!("an invalid attachment reached the helper")) });
    let file = app.session.mailbox.message_mut(A).unwrap().attachments.first_mut().unwrap();
    file.data = Arc::new(b"<html>not a PDF</html>".to_vec());
    assert!(app.execute("ui.previewAttachment", json!({"id":A, "index":0})).is_err());
    let file = app.session.mailbox.message_mut(A).unwrap().attachments.first_mut().unwrap();
    file.data = Arc::new(Vec::new());
    file.kept = Some(mailcraft_model::ContentRef { sha256: [0; 32], len: MAX_INPUT_BYTES as u64 + 1 });
    assert!(!crate::attachment_preview::available(app, A, 0));
    assert!(app.execute("ui.previewAttachment", json!({"id":A, "index":0})).is_err());
}

#[test]
fn previews_are_off_by_default_and_double_click_only_opens_the_file() {
    use crate::attachment_preview::Host;
    let (mut h, opened_files) = window();
    let bytes = b"%PDF-1.7 test input".to_vec();
    let app = h.state_mut();
    app.session.mailbox.message_mut(A).unwrap().attachments = vec![Attachment::new("notes.pdf", "application/pdf", bytes.clone())];
    app.services.attachment_preview = Some(Host { pdf: true, images: false, craft: Vec::new(), render: Box::new(|_| panic!("no preview expected")) });
    h.run_steps(4);
    let at = chip(&h, A, 0).center();
    click(&mut h, at, PointerButton::Primary, 1);
    h.run_steps(30);
    assert!(opened(&opened_files).is_empty());
    assert!(!crate::attachment_preview::available(h.state(), A, 0));
    h.state_mut().ui.attachment_previews = true;
    click(&mut h, at, PointerButton::Primary, 2);
    h.run_steps(30);
    assert_eq!(opened(&opened_files), vec![("notes.pdf".to_string(), bytes)]);
    assert!(h.state().hit.rect("attachmentPreviewBack", A).is_none());
}

/// In Junk itself, only the attachment menu can start a preview.
#[test]
fn junk_requires_the_explicit_attachment_menu() {
    assert_junk_preview_restrictions(false);
}

/// A folder inside Junk inherits the same restrictions.
#[test]
fn a_subfolder_of_junk_requires_the_explicit_attachment_menu() {
    assert_junk_preview_restrictions(true);
}

/// Check both preview entry points and the explicit menu in the requested Junk folder.
fn assert_junk_preview_restrictions(in_subfolder: bool) {
    use crate::attachment_preview::{Host, Page};
    use std::sync::mpsc;

    let (mut h, _) = window();
    let app = h.state_mut();
    app.ui.attachment_previews = true;
    let message = app.session.mailbox.message(A).unwrap();
    let account = message.account;
    let junk = app.session.mailbox.folder_of_kind(account, mailcraft_model::FolderKind::Junk).unwrap();
    let folder = if in_subfolder { app.session.mailbox.add_folder(account, Some(junk), "Held").unwrap() } else { junk };
    let message = app.session.mailbox.message_mut(A).unwrap();
    message.attachments = vec![Attachment::new("notes.pdf", "application/pdf", b"%PDF-1.7".to_vec())];
    app.execute("mail.move", json!({"id": A, "folder": folder})).unwrap();
    app.execute("folder.select", json!({"id": folder})).unwrap();
    app.execute("mail.select", json!({"id": A})).unwrap();
    app.services.attachment_preview = Some(Host {
        pdf: true,
        images: false,
        craft: Vec::new(),
        render: Box::new(|request| {
            let (send, receive) = mpsc::channel();
            send.send(request.load().map(|_| Page { image: egui::ColorImage::filled([2, 2], egui::Color32::WHITE), pages: 1 })).unwrap();
            receive
        }),
    });
    let refused = app.execute("ui.previewAttachment", json!({"id": A, "index": 0})).unwrap_err();
    assert_eq!(refused, "In Junk E-mail, preview an attachment from its menu.");
    h.run_steps(4);
    let at = chip(&h, A, 0).center();
    click(&mut h, at, PointerButton::Primary, 1);
    h.run_steps(30);
    assert!(h.state().hit.rect("attachmentPreviewBack", A).is_none());
    let at = arrow(&h, A, 0).center();
    click(&mut h, at, PointerButton::Primary, 1);
    choose(&mut h, "Preview Attachment");
    h.run_steps(5);
    assert!(h.state().hit.rect("attachmentPreviewImage", A).is_some());
}

#[test]
fn the_latest_preview_retries_busy_and_is_discarded_when_its_attachment_is_removed() {
    use crate::attachment_preview::{Error, Host, Page, open};
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;

    let (mut h, _) = window_with(&["one.pdf", "two.pdf"]);
    let app = h.state_mut();
    app.ui.attachment_previews = true;
    for file in &mut app.session.mailbox.message_mut(A).unwrap().attachments {
        file.data = Arc::new(format!("%PDF-1.7 {}", file.name).into_bytes());
    }
    let first = std::sync::atomic::AtomicBool::new(true);
    let old = Arc::new(Mutex::new(None::<Arc<std::sync::atomic::AtomicBool>>));
    let cancelled = old.clone();
    let attempts = Arc::new(Mutex::new(Vec::new()));
    let recorded = attempts.clone();
    app.services.attachment_preview = Some(Host {
        pdf: true,
        images: false,
        craft: Vec::new(),
        render: Box::new(move |request| {
            let bytes = request.load().unwrap();
            let (send, receive) = mpsc::channel();
            recorded.lock().unwrap().push(bytes.clone());
            if bytes.ends_with(b"one.pdf") {
                *cancelled.lock().unwrap() = Some(request.cancel);
                return receive;
            }
            if first.swap(false, Ordering::Relaxed) {
                send.send(Err(Error::Busy)).unwrap();
            } else {
                send.send(Ok(Page { image: egui::ColorImage::filled([2, 2], egui::Color32::WHITE), pages: 1 })).unwrap();
            }
            receive
        }),
    });
    open(app, egui::ViewportId::ROOT, A, 0).unwrap();
    open(app, egui::ViewportId::ROOT, A, 1).unwrap();
    assert!(old.lock().unwrap().as_ref().unwrap().load(Ordering::Relaxed));
    h.run_steps(30);
    assert_eq!(attempts.lock().unwrap().len(), 3);
    assert!(h.state().hit.rect("attachmentPreviewImage", A).is_some());
    h.state_mut().session.mailbox.message_mut(A).unwrap().attachments.remove(0);
    h.run_steps(4);
    assert!(h.state().hit.rect("attachmentPreviewBack", A).is_none());
}
