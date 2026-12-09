// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! File › Print (#32): the dialog opens for the selection, sends the job the owner set up to the
//! printer they picked, and without a printer opens the PDF to be printed from the viewer.

use std::sync::{Arc, Mutex};

use serde_json::json;

use crate::people_view::testing::{self, Window};
use crate::printing::{Host, Job, Printer};

/// A message of the sample mailbox.
const INVOICE: u64 = 15;

type Jobs = Arc<Mutex<Vec<Job>>>;

fn window(printers: bool) -> (Window, Jobs, Arc<Mutex<Vec<String>>>) {
    let mut h = testing::window("view.mail");
    let app = h.state_mut();
    let _ = app.execute("ui.dismissReminder", json!({"all": true}));
    let jobs: Jobs = Default::default();
    if printers {
        let sink = jobs.clone();
        app.services.print = Some(Host {
            printers: std::sync::Arc::new(|| {
                vec![
                    Printer { name: "Office_Laser".into(), label: "Laser".into(), default: false },
                    Printer { name: "Home_Inkjet".into(), label: "Inkjet".into(), default: true },
                ]
            }),
            submit: std::sync::Arc::new(move |job| {
                sink.lock().unwrap().push(job);
                Ok(())
            }),
        });
    }
    let opened: Arc<Mutex<Vec<String>>> = Default::default();
    let sink = opened.clone();
    app.services.open_file = Some(Box::new(move |name, bytes| {
        assert!(bytes.starts_with(b"%PDF-"));
        sink.lock().unwrap().push(name.to_string());
        Ok(())
    }));
    app.run("mail.select", json!({"id": INVOICE})).unwrap();
    h.run_steps(3);
    (h, jobs, opened)
}

/// The frames it takes the dialog to lay the pages out and list the printers.
fn settle(h: &mut Window) {
    for _ in 0..3000 {
        h.run_steps(1);
        let busy = matches!(&h.state().dialog, Some(crate::dialogs::Dialog::Print(d)) if d.busy(h.state()));
        if !busy {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the Print dialog was still busy after the wait");
}

#[test]
fn the_web_pictures_a_message_shows_are_handed_to_the_print_and_none_is_fetched() {
    let (mut h, _, _) = window(true);
    let asked: Arc<Mutex<Vec<String>>> = Default::default();
    let app = h.state_mut();
    let sink = asked.clone();
    app.services.pictures = Some(Box::new(move |url: String, _keep: bool| {
        sink.lock().unwrap().push(url);
        std::sync::mpsc::channel().1
    }));
    let inbox = app.session.mailbox.inbox().unwrap();
    let mut m = mailcraft_model::Message { folder: inbox, subject: "Only pictures".into(), ..Default::default() };
    m.body.html = Some(r#"<img src="https://pictures.example/a.png" alt="Spring sale" width="40" height="40"><img src="https://pictures.example/b.png" alt="Shop now" width="40" height="40">"#.into());
    let id = app.session.mailbox.add_message(m).unwrap();
    let ctx = h.ctx.clone();
    crate::reading::images::Pictures::of(&ctx).lock().unwrap().set_remote(
        Arc::from("https://pictures.example/a.png"),
        crate::reading::images::Remote::Ready(Arc::new(vec![1, 2, 3])),
        0,
    );
    let request = |h: &mut Window| {
        h.state_mut().run("file.print", json!({"id": id})).unwrap();
        settle(h);
        let Some(crate::dialogs::Dialog::Print(d)) = h.state_mut().dialog.take() else { panic!("no dialog") };
        d.request().clone()
    };
    // Pictures the owner hasn't let show: nothing of the window's is handed over. (The fork
    // shows web pictures by default: switched off here.)
    h.state_mut().ui.download_pictures = false;
    let r = request(&mut h);
    assert!(r.pictures_shown.is_empty() && r.web_pictures.is_empty());
    // Let show: what has come is, and nothing more is asked for.
    h.state_mut().ui.download_pictures = true;
    let r = request(&mut h);
    assert_eq!(r.pictures_shown, vec![id]);
    assert_eq!(r.web_pictures.keys().collect::<Vec<_>>(), ["https://pictures.example/a.png"]);
    assert!(asked.lock().unwrap().is_empty(), "printing fetches nothing");
}
