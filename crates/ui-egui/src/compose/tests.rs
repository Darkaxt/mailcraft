// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! The body of a message being written, driven with the keyboard and the pointer in a window
//! without a window: typing, the formatting keys (the body's only while it has the keyboard),
//! lists, moving about, the clipboard, and a long message.

use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use mailcraft_engine::Session;
use mailcraft_model::rich::{ListKind, Selection};
use serde_json::json;

use super::editor;
use crate::{MailApp, Services};

/// Wednesday 2026-10-14 16:00 UTC.
const NOW: i64 = 1_791_993_600;

pub(super) type Window = Harness<'static, MailApp>;

pub(super) fn app() -> MailApp {
    let mut app = MailApp::new(Session::at(mailcraft_engine::sample::mailbox(NOW, 0), NOW, 0), Services::default());
    app.autosave = false;
    app
}

pub(super) fn window(app: MailApp) -> Window {
    window_at(app, 1.0)
}

/// The window on a screen of `ppp` pixels to the point.
pub(super) fn window_at(app: MailApp, ppp: f32) -> Window {
    let builder = Harness::builder().with_accessibility_check(false).allow_missing_glyphs().with_size(egui::vec2(1280.0, 800.0));
    let mut harness = builder.with_pixels_per_point(ppp).build_ui_state(
        |ui, app: &mut MailApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    harness.run_steps(3);
    harness
}

/// A new message, with the keyboard in its body and nothing in it.
pub(super) fn writing() -> Window {
    writing_at(1.0)
}

/// [`writing`] on a screen of `ppp` pixels to the point.
pub(super) fn writing_at(ppp: f32) -> Window {
    let mut a = app();
    a.execute("mail.new", json!({"to": "maya@lumen.example"})).unwrap();
    a.execute("compose.set", json!({"body": ""})).unwrap();
    a.execute("compose.select", json!({"from": 0})).unwrap();
    a.want_body_focus();
    let mut h = window_at(a, ppp);
    h.run_steps(2);
    assert!(editor::has_focus(&h.ctx));
    h
}

pub(super) fn key_with(h: &mut Window, modifiers: Modifiers, key: Key) {
    for pressed in [true, false] {
        h.event(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
        h.step();
    }
    h.run_steps(1);
}

pub(super) fn key(h: &mut Window, key: Key) {
    key_with(h, Modifiers::NONE, key);
}

pub(super) fn type_in(h: &mut Window, text: &str) {
    h.event(Event::Text(text.into()));
    h.run_steps(2);
}

pub(super) fn plain(h: &Window) -> String {
    h.state().session.compose.as_ref().unwrap().body.plain()
}

pub(super) fn sel(h: &Window) -> Selection {
    h.state().session.compose.as_ref().unwrap().body.selection()
}

fn kinds(h: &Window) -> Vec<ListKind> {
    h.state().session.compose.as_ref().unwrap().body.text().paragraphs().iter().map(|p| p.list).collect()
}

#[test]
fn typing_and_the_formatting_keys() {
    let mut h = writing();
    type_in(&mut h, "Hello");
    key_with(&mut h, Modifiers::COMMAND, Key::B);
    // The ribbon says what the next character will be.
    assert!(crate::ribbon::look_now(h.state()).bold);
    type_in(&mut h, " world");
    key_with(&mut h, Modifiers::COMMAND, Key::B);
    key_with(&mut h, Modifiers::COMMAND, Key::I);
    key_with(&mut h, Modifiers::COMMAND, Key::U);
    type_in(&mut h, "!");
    let body = h.state().session.compose.as_ref().unwrap().body.clone();
    let runs = &body.text().paragraphs()[0].runs;
    assert_eq!(runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["Hello", " world", "!"]);
    assert!(!runs[0].style.bold && runs[1].style.bold && !runs[1].style.italic);
    assert!(runs[2].style.italic && runs[2].style.underline && !runs[2].style.bold);
    // Enter starts a paragraph; Backspace takes back a character; the caret follows.
    key(&mut h, Key::Enter);
    type_in(&mut h, "Second");
    key(&mut h, Key::Backspace);
    assert_eq!(plain(&h), "Hello world!\nSecon");
    assert_eq!(sel(&h), Selection::caret(18));
    // A selection and a key: the selection takes it.
    key_with(&mut h, Modifiers::COMMAND, Key::A);
    assert_eq!(sel(&h), Selection { anchor: 0, head: 18 });
    key_with(&mut h, Modifiers::COMMAND, Key::B);
    assert!(h.state().session.compose.as_ref().unwrap().body.text().paragraphs().iter().all(|p| p.runs.iter().all(|r| r.style.bold)));
    // Undo inside the message, step by step; redo.
    key_with(&mut h, Modifiers::COMMAND, Key::Z);
    assert!(!h.state().session.compose.as_ref().unwrap().body.text().paragraphs()[0].runs[0].style.bold);
    key_with(&mut h, Modifiers::COMMAND, Key::Y);
    assert!(h.state().session.compose.as_ref().unwrap().body.text().paragraphs()[0].runs[0].style.bold);
    key_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert!(h.state().session.compose.as_ref().unwrap().body.text().paragraphs()[0].runs[0].style.bold, "nothing more to redo");
    // Tab is a tab character in the text, not a way out of it.
    key_with(&mut h, Modifiers::NONE, Key::End);
    key(&mut h, Key::Tab);
    assert!(plain(&h).ends_with("Secon\t") && editor::has_focus(&h.ctx));
}

#[test]
fn input_methods_type_what_they_commit() {
    let mut h = writing();
    h.event(Event::Ime(egui::ImeEvent::Preedit { text: "ni".into(), active_range_chars: None }));
    h.run_steps(2);
    assert_eq!(plain(&h), "", "what is being composed is not typed yet");
    h.event(Event::Ime(egui::ImeEvent::Commit("你".into())));
    h.run_steps(2);
    assert_eq!(plain(&h), "你");
    // The window tells the input method where the caret is.
    assert!(h.output().platform_output.ime.is_some());
}

#[test]
fn enter_goes_on_with_a_list_and_ends_it_on_an_empty_item() {
    let mut h = writing();
    type_in(&mut h, "Shopping:");
    key(&mut h, Key::Enter);
    h.state_mut().run("format.bullets", json!({})).unwrap();
    h.run_steps(2);
    // The ribbon button left the keyboard in the text.
    assert!(editor::has_focus(&h.ctx));
    type_in(&mut h, "bread");
    key(&mut h, Key::Enter);
    type_in(&mut h, "milk");
    key(&mut h, Key::Enter);
    assert_eq!(kinds(&h), [ListKind::None, ListKind::Bullet, ListKind::Bullet, ListKind::Bullet]);
    key(&mut h, Key::Enter);
    assert_eq!(kinds(&h), [ListKind::None, ListKind::Bullet, ListKind::Bullet, ListKind::None]);
    assert_eq!(plain(&h), "Shopping:\nBread\nMilk\n");
    // Shift+Tab takes an item out of its list; Backspace at an item's start does too.
    key(&mut h, Key::ArrowUp);
    key_with(&mut h, Modifiers::SHIFT, Key::Tab);
    assert_eq!(kinds(&h), [ListKind::None, ListKind::Bullet, ListKind::None, ListKind::None]);
    key(&mut h, Key::ArrowUp);
    key(&mut h, Key::Home);
    key(&mut h, Key::Backspace);
    assert_eq!(kinds(&h), [ListKind::None; 4]);
    assert_eq!(plain(&h), "Shopping:\nBread\nMilk\n");
}

#[test]
fn moving_about_and_selecting_with_the_keys() {
    let mut h = writing();
    type_in(&mut h, "one two three");
    key(&mut h, Key::Enter);
    type_in(&mut h, "four");
    key(&mut h, Key::Home);
    assert_eq!(sel(&h), Selection::caret(14));
    key(&mut h, Key::ArrowUp);
    assert_eq!(sel(&h), Selection::caret(0));
    key_with(&mut h, Modifiers::CTRL, Key::ArrowRight);
    assert_eq!(sel(&h), Selection::caret(3));
    key_with(&mut h, Modifiers::CTRL | Modifiers::SHIFT, Key::ArrowRight);
    assert_eq!(sel(&h), Selection { anchor: 3, head: 7 });
    key_with(&mut h, Modifiers::SHIFT, Key::End);
    assert_eq!(sel(&h), Selection { anchor: 3, head: 13 });
    // An arrow without Shift lets go of the selection at its end.
    key(&mut h, Key::ArrowRight);
    assert_eq!(sel(&h), Selection::caret(13));
    key(&mut h, Key::ArrowRight);
    assert_eq!(sel(&h), Selection::caret(14), "over the paragraph's end");
    key(&mut h, Key::ArrowLeft);
    key_with(&mut h, Modifiers::CTRL, Key::ArrowLeft);
    assert_eq!(sel(&h), Selection::caret(8));
    key_with(&mut h, Modifiers::CTRL, Key::Backspace);
    assert_eq!(plain(&h), "one three\nfour");
    key_with(&mut h, Modifiers::CTRL, Key::End);
    assert_eq!(sel(&h), Selection::caret(14));
    key(&mut h, Key::PageUp);
    assert_eq!(sel(&h), Selection::caret(0));
    key(&mut h, Key::PageDown);
    assert_eq!(sel(&h), Selection::caret(14));
    key(&mut h, Key::Delete);
    key_with(&mut h, Modifiers::CTRL, Key::Home);
    key(&mut h, Key::Delete);
    assert_eq!(plain(&h), "ne three\nfour");
}

#[test]
fn the_clipboard_copies_cuts_and_pastes_through_commands() {
    let mut h = writing();
    type_in(&mut h, "alpha beta");
    key_with(&mut h, Modifiers::CTRL | Modifiers::SHIFT, Key::ArrowLeft);
    h.event(Event::Copy);
    h.step();
    let copied = h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == "beta"));
    assert!(copied, "{:?}", h.output().platform_output.commands);
    h.run_steps(1);
    h.event(Event::Cut);
    h.run_steps(2);
    assert_eq!(plain(&h), "alpha ");
    h.event(Event::Paste("gamma\ndelta".into()));
    h.run_steps(2);
    assert_eq!(plain(&h), "alpha gamma\ndelta");
    // The paste is one step back.
    key_with(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(plain(&h), "alpha ");
}

#[test]
fn the_pointer_puts_the_caret_and_selects_words() {
    let mut h = writing();
    type_in(&mut h, "first second");
    h.run_steps(1);
    let r = h.state().hit.rect("composeBody", 0).unwrap();
    let at = r.min + egui::vec2(1.0, 8.0);
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    h.run_steps(1);
    assert_eq!(sel(&h), Selection::caret(0));
    // A second click soon after: the word (the harness's frames are a quarter of a second apart,
    // so "soon" is a second here); a third: the paragraph.
    h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 1.0);
    let click = |h: &mut Window| {
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            h.step();
        }
    };
    click(&mut h);
    assert_eq!(sel(&h), Selection { anchor: 0, head: 5 });
    click(&mut h);
    assert_eq!(sel(&h), Selection { anchor: 0, head: 12 });
}

#[test]
fn a_plain_text_message_has_no_formatting_and_ctrl_k_asks_for_a_link() {
    let mut h = writing();
    type_in(&mut h, "see");
    key_with(&mut h, Modifiers::CTRL | Modifiers::SHIFT, Key::ArrowLeft);
    key_with(&mut h, Modifiers::COMMAND, Key::K);
    assert_eq!(h.state().dialog.as_ref().map(|d| d.name()), Some("link"));
    h.state_mut().dialog = None;
    assert_eq!(crate::dialogs::link_address("someone@example.org"), "mailto:someone@example.org");
    assert_eq!(crate::dialogs::link_address(" www.example.org "), "https://www.example.org");
    assert_eq!(crate::dialogs::link_address("tel:+15550100"), "tel:+15550100");
    assert_eq!(crate::dialogs::link_address("tel:5550100"), "tel:5550100");
    assert_eq!(crate::dialogs::link_address("tel:911"), "tel:911");
    assert_eq!(crate::dialogs::link_address("ms-settings:network-vpn"), "ms-settings:network-vpn");
    assert_eq!(crate::dialogs::link_address("www.example.org:8443/x"), "https://www.example.org:8443/x");
    assert_eq!(crate::dialogs::link_address("intranet:8080/wiki"), "https://intranet:8080/wiki");
    assert_eq!(crate::dialogs::link_address("intranet:8080"), "https://intranet:8080");
    assert_eq!(crate::dialogs::link_address("example.org:443"), "https://example.org:443");
    assert_eq!(crate::dialogs::link_address("localhost:8080"), "https://localhost:8080");
    assert_eq!(
        crate::dialogs::link_address("x-apple.systempreferences:com.apple.preference.network"),
        "x-apple.systempreferences:com.apple.preference.network"
    );
    assert_eq!(crate::dialogs::link_address("com.example.app://callback"), "com.example.app://callback");
    assert_eq!(crate::dialogs::link_address("sip:1001"), "sip:1001");
    assert_eq!(crate::dialogs::link_address("sip:911"), "sip:911");
    assert_eq!(crate::dialogs::link_address("sms:12345"), "sms:12345");
    assert_eq!(crate::dialogs::link_address("callto:4711"), "callto:4711");
    assert_eq!(crate::dialogs::link_address("fax:5550100"), "fax:5550100");
    assert_eq!(crate::dialogs::link_address("xmpp:ada@example.org"), "xmpp:ada@example.org");
    assert_eq!(crate::dialogs::link_address("slack://channel?id=1"), "slack://channel?id=1");
    h.state_mut().run("compose.link", json!({"url": "https://www.example.org"})).unwrap();
    assert!(crate::ribbon::look_now(h.state()).link);
    h.state_mut().run("compose.formatPlain", json!({})).unwrap();
    h.run_steps(2);
    assert!(!h.state().enabled("format.bold") && !h.state().enabled("compose.link"));
    key(&mut h, Key::End);
    key_with(&mut h, Modifiers::COMMAND, Key::B);
    key_with(&mut h, Modifiers::COMMAND, Key::K);
    assert!(h.state().dialog.is_none());
    type_in(&mut h, "!");
    let body = h.state().session.compose.as_ref().unwrap().body.clone();
    assert!(body.text().paragraphs()[0].runs.iter().all(|r| !r.style.bold));
    assert_eq!(body.plain(), "see!");
}

/// A long message costs a frame what is on screen: a key lays out the paragraph it changed,
/// not the message.
#[test]
fn a_long_message_lays_out_only_what_changes() {
    let mut a = app();
    a.execute("mail.new", json!({})).unwrap();
    let long: Vec<String> =
        (0..2000).map(|i| format!("Paragraph {i} of a long message, with enough words in it to wrap now and then on a narrow window.")).collect();
    a.execute("compose.set", json!({"body": long.join("\n")})).unwrap();
    a.execute("compose.select", json!({"from": 0})).unwrap();
    a.want_body_focus();
    let mut h = window(a);
    h.run_steps(2);
    let before = editor::laid(&h.ctx, h.state());
    assert!(before >= 2000);
    h.run_steps(5);
    assert_eq!(editor::laid(&h.ctx, h.state()), before, "nothing is laid out again while nothing changes");
    type_in(&mut h, "x");
    assert!(editor::laid(&h.ctx, h.state()) - before <= 2, "{}", editor::laid(&h.ctx, h.state()) - before);
    key(&mut h, Key::Enter);
    assert!(editor::laid(&h.ctx, h.state()) - before <= 5);
    key_with(&mut h, Modifiers::CTRL, Key::End);
    assert!(plain(&h).starts_with("X\nParagraph 0"));
    let t0 = std::time::Instant::now();
    h.run_steps(10);
    // Generous: a debug build on whatever machine runs the tests.
    assert!(t0.elapsed().as_secs() < 20, "{:?}", t0.elapsed());
}

/// A clipboard that takes HTML, as the desktop's does: what was put on it, and what it holds.
#[derive(Clone, Default)]
struct Board(std::rc::Rc<std::cell::RefCell<(Vec<(String, String)>, Option<String>)>>, std::rc::Rc<std::cell::RefCell<Vec<String>>>);

impl crate::RichClipboard for Board {
    fn put(&self, html: &str, text: &str) -> Result<(), String> {
        self.0.borrow_mut().0.push((html.to_string(), text.to_string()));
        Ok(())
    }
    fn put_text(&self, text: &str) -> Result<(), String> {
        self.1.borrow_mut().push(text.to_string());
        Ok(())
    }
    fn html(&self) -> Option<String> {
        self.0.borrow().1.clone()
    }
}

#[test]
fn copy_puts_html_and_text_on_the_clipboard_and_paste_takes_html_first() {
    let board = Board::default();
    let mut a = app();
    a.services.clipboard = Some(Box::new(board.clone()));
    a.execute("mail.new", json!({"to": "maya@lumen.example"})).unwrap();
    a.execute("compose.set", json!({"body": "Plan\nfirst\nsecond"})).unwrap();
    a.execute("format.bold", json!({"from": 0, "to": 4})).unwrap();
    a.execute("format.numbering", json!({"from": 5, "to": 17})).unwrap();
    a.execute("format.indent", json!({"from": 11, "to": 11})).unwrap();
    a.execute("compose.select", json!({"from": 0, "to": 17})).unwrap();
    a.want_body_focus();
    let mut h = window(a);
    h.run_steps(2);
    h.event(Event::Copy);
    h.run_steps(2);
    let (html, text) = board.0.borrow().0.last().cloned().expect("the selection went on the clipboard");
    assert_eq!(text, "Plan\n1. first\n   1. second");
    assert!(html.starts_with("<div><b>Plan</b></div>") && html.contains("<ol style=\"margin-top:0;margin-bottom:0\"><li>first\r\n<ol"), "{html}");
    // Nothing went through egui's text clipboard as well (it would take the HTML's place).
    assert!(!h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(_))));
    // A paste takes the clipboard's HTML (reduced to the set) over the text egui read.
    key_with(&mut h, Modifiers::CTRL, Key::End);
    key(&mut h, Key::Enter);
    key(&mut h, Key::Enter);
    board.0.borrow_mut().1 = Some("<p>Then <i>this</i><script>x()</script></p><ul><li>a<ul><li>b</li></ul></li></ul>".into());
    h.event(Event::Paste("text that is not used".into()));
    h.run_steps(2);
    let body = h.state().session.compose.as_ref().unwrap().body.clone();
    // (The paragraph and the list are a blank line apart, as a reader shows them.)
    assert!(body.plain().ends_with("second\nThen this\n\na\nb"), "{:?}", body.plain());
    let n = body.text().paragraphs().len();
    let tail: Vec<(ListKind, u8)> = body.text().paragraphs()[n - 2..].iter().map(|p| (p.list, p.level)).collect();
    assert_eq!(tail, [(ListKind::Bullet, 0), (ListKind::Bullet, 1)]);
    assert!(body.text().paragraphs()[n - 4].runs.iter().any(|r| r.style.italic && r.text == "this"));
    // Without HTML on it, the text.
    board.0.borrow_mut().1 = None;
    h.event(Event::Paste("!".into()));
    h.run_steps(2);
    assert!(plain(&h).ends_with("b!"));
    // Cut: on the clipboard, and out of the text.
    key_with(&mut h, Modifiers::SHIFT, Key::ArrowLeft);
    h.event(Event::Cut);
    h.run_steps(2);
    assert_eq!(board.0.borrow().0.last().map(|(_, t)| t.as_str()), Some("   - !"), "a piece of an item is copied as one");
    assert!(plain(&h).ends_with("\nb"));
}

pub(super) fn click(h: &mut Window, at: egui::Pos2) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.step();
    h.event(Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
}

/// What a message being written opens as, for [`picks_then_types_in_the_body`].
#[derive(Clone, Copy, Debug)]
enum Opened {
    New,
    /// A reply to a message in plain text: the original is quoted in the body.
    Reply,
    /// A reply to, and a forward of, a message in HTML: the original is shown below the body.
    ReplyHtml,
    ForwardHtml,
}

/// Picks an address from the suggestions under a recipient line (`line`: To, Cc, Bcc) with the
/// mouse or the keys, then clicks the body and types.
fn picks_then_types_in_the_body(opened: Opened, line: usize, mouse: bool) {
    use egui_kittest::kittest::Queryable;
    let mut a = app();
    let html = |a: &MailApp| a.session.mailbox.messages.values().find(|m| m.body.html.is_some()).map(|m| m.id).unwrap();
    let plain_one = |a: &MailApp| a.session.mailbox.messages.values().find(|m| m.body.html.is_none()).map(|m| m.id).unwrap();
    match opened {
        Opened::New => a.execute("mail.new", json!({})).map(drop).unwrap(),
        Opened::Reply => a.execute("mail.reply", json!({"id": plain_one(&a)})).map(drop).unwrap(),
        Opened::ReplyHtml => a.execute("mail.reply", json!({"id": html(&a)})).map(drop).unwrap(),
        Opened::ForwardHtml => a.execute("mail.forward", json!({"id": html(&a)})).map(drop).unwrap(),
    }
    (a.ui.show_cc, a.ui.show_bcc) = (true, true);
    let mut h = window(a);
    let quoted = matches!(opened, Opened::ReplyHtml | Opened::ForwardHtml);
    assert_eq!(h.state().session.compose.as_ref().unwrap().quote.is_some(), quoted, "{opened:?}");
    // The original below is laid out whole before anything is clicked.
    h.run_steps(10);
    // The search box, then To, Cc, Bcc.
    let at = h.query_all_by_role(egui::accesskit::Role::TextInput).nth(1 + line).map(|n| n.rect()).unwrap();
    click(&mut h, at.center());
    key_with(&mut h, Modifiers::COMMAND, Key::A);
    key(&mut h, Key::Backspace);
    type_in(&mut h, "ma");
    let value = |h: &Window| {
        let c = h.state().session.compose.as_ref().unwrap();
        [&c.to, &c.cc, &c.bcc][line].clone()
    };
    if mouse {
        // The first suggestion, just under the line.
        click(&mut h, egui::pos2(at.min.x + 30.0, at.max.y + 2.0 + 4.0 + 13.0));
    } else {
        key(&mut h, Key::ArrowDown);
        key(&mut h, Key::Enter);
    }
    let picked = value(&h);
    assert!(picked.contains('@') && picked.ends_with("; "), "{opened:?} {line} {mouse}: picked {picked:?}");
    assert!(!editor::has_focus(&h.ctx));
    let body = h.state().hit.rect("composeBody", 0).unwrap();
    click(&mut h, egui::pos2(body.min.x + 20.0, body.min.y + 10.0));
    assert!(editor::has_focus(&h.ctx), "{opened:?} {line} {mouse}: the body has the keyboard");
    type_in(&mut h, "Typed after a pick");
    assert!(plain(&h).contains("Typed after a pick"), "{opened:?} {line} {mouse}");
    assert_eq!(value(&h), picked);
}

/// After an address was picked from the suggestions, a click in the body gives it the keyboard
/// again. Under a reply or forward in HTML, the original shown below the body sensed the pointer
/// over the whole view, the body too, and took that click: the body never got the keyboard back.
#[test]
fn the_body_takes_typing_after_an_address_was_picked() {
    for opened in [Opened::New, Opened::Reply, Opened::ReplyHtml, Opened::ForwardHtml] {
        for line in 0..3 {
            for mouse in [true, false] {
                picks_then_types_in_the_body(opened, line, mouse);
            }
        }
    }
}

// ---- the primary selection ----

/// Edit original, above the original of a reply in HTML, makes it part of the text, where the
/// keyboard reaches it; Remove original leaves it out; undo puts it back (#1006).
#[test]
fn the_original_of_a_reply_is_edited_or_removed_from_the_links_above_it() {
    let mut a = app();
    let id = a.session.mailbox.messages.values().find(|m| m.body.html.is_some()).map(|m| m.id).unwrap();
    a.execute("mail.reply", json!({"id": id})).unwrap();
    let mut h = window(a);
    h.run_steps(2);
    let quote = |h: &Window| h.state().session.compose.as_ref().unwrap().quote.is_some();
    let before = plain(&h);
    assert!(quote(&h));
    let edit = h.state().hit.rect("composeEditQuote", 0).unwrap();
    click(&mut h, edit.center());
    assert!(!quote(&h) && plain(&h).len() > before.len(), "{:?}", plain(&h));
    assert!(h.state().hit.rect("composeEditQuote", 0).is_none() && h.state().hit.rect("composeRemoveQuote", 0).is_none());
    h.state_mut().execute("compose.undo", json!({})).unwrap();
    h.run_steps(2);
    assert!(quote(&h) && plain(&h) == before);
    let remove = h.state().hit.rect("composeRemoveQuote", 0).unwrap();
    click(&mut h, remove.center());
    assert!(!quote(&h) && plain(&h) == before);
}
