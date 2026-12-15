// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

#[test]
fn a_language_is_told_only_when_the_guess_is_sure() {
    let ru = "Здравствуйте! Спасибо за ваше письмо. Мы получили вашу заявку и сейчас её рассматриваем. Наши специалисты свяжутся с вами в течение двух рабочих дней, чтобы обсудить все подробности. Если у вас появятся вопросы, пожалуйста, напишите нам или позвоните по телефону, указанному на сайте. С уважением, служба поддержки.";
    assert_eq!(detect(ru), Some("ru"));
    let de = "Sehr geehrte Damen und Herren, vielen Dank für Ihre Nachricht. Wir werden Ihre Anfrage so schnell wie möglich bearbeiten.";
    assert_eq!(detect(de), Some("de"));
    assert_eq!(detect("ok"), None);
    assert_eq!(detect(""), None);
}

#[test]
fn links_dont_hide_the_language() {
    // (The fork, owner 2026-12-15: a Greek newsletter showed no globe.) Its tracking links
    // outnumbered its Greek letters.
    let link = format!("<https://clicks.example.com/f/a/{}>", "Rnmdpm3WlJURRijaMu5MmGf8FLV7z2WYepl3gpMyLVNiq3w0PBTPcpABv0PYTnM6".repeat(6));
    let el = format!(
        "Οι γιορτές πλησιάζουν με γοργά βήματα! Ήρθε η ώρα να σκεφτούμε τα λαμπερά στολίδια για το χριστουγεννιάτικο δέντρο.\n\nΔες την συλλογή >> {link}\n\nΔες την συλλογή >> {link}\n\nΓια τις γυναίκες που αγαπούν τη μουσική και τα όμορφα εσωτερικά."
    );
    assert_eq!(detect(&el), Some("el"));
}

#[test]
fn a_long_text_is_cut_on_a_character() {
    let text = "é".repeat(SAMPLE);
    let _ = detect(&text);
}

#[test]
fn a_pair_is_had_straight_or_through_english() {
    let host = Host {
        into_english: vec!["ru".into(), "es".into()],
        from_english: vec!["es".into()],
        start: Box::new(|_| {
            let (_tx, rx) = std::sync::mpsc::channel();
            Job { progress: Arc::new(Progress::default()), answer: rx }
        }),
        kept: Box::new(|_| (0, 0)),
        remove: Box::new(|_| Ok(())),
    };
    assert!(host.can("ru", "en"));
    assert!(host.can("ru", "es"));
    assert!(host.can("en", "es"));
    assert!(!host.can("ru", "de"));
    assert!(!host.can("de", "en"));
    assert!(!host.can("en", "en"));
}

#[test]
fn every_language_told_has_a_name() {
    for lang in whatlang::Lang::all() {
        if let Some(c) = code(*lang) {
            assert!(LANGUAGES.iter().any(|(x, _)| *x == c), "{c}");
        }
    }
}

#[test]
fn the_html_handed_over_has_no_doctype_head_or_open_tags() {
    let m = Message {
        body: mailcraft_model::Body {
            text: String::new(),
            html: Some(
                "<!DOCTYPE html><html><head><title>x</title><style>p{color:red}</style></head><!-- c --><body>\
             <div><p>Alle Ihre Rechnungen <b>an einem Ort</p><ul><li>Alles zentral</ul></body></html>"
                    .into(),
            ),
        },
        ..Default::default()
    };
    let (text, html) = source(&m);
    assert!(html);
    let lower = text.to_ascii_lowercase();
    for gone in ["<!doctype", "<html", "<head", "<title", "<style", "<!--", "<body"] {
        assert!(!lower.contains(gone), "{gone} in {text}");
    }
    assert!(text.contains("Alle Ihre Rechnungen") && text.contains("Alles zentral"));
    for tag in ["div", "p", "b", "ul", "li"] {
        assert_eq!(lower.matches(&format!("<{tag}")).count(), lower.matches(&format!("</{tag}>")).count(), "{tag} in {text}");
    }
}

#[test]
fn html_with_nothing_shown_goes_over_as_text() {
    let m = Message {
        body: mailcraft_model::Body { text: "Hallo".into(), html: Some("<!DOCTYPE html><html><head></head><body></body></html>".into()) },
        ..Default::default()
    };
    assert!(!source(&m).1);
}
