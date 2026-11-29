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
