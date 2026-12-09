// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

fn redactor(secrets: &[&str]) -> Redactor {
    let mut redactor = Redactor::new();
    for secret in secrets {
        redactor.add(secret);
    }
    redactor
}

// Requirement 3.5: every known secret is replaced, whatever its case or written form.
#[test]
fn secrets_are_replaced() {
    let mut redactor = redactor(&["s3cret-pass", "open sesame"]);
    redactor.add_personal("john@example.com");
    redactor.add_personal("https://jmap.example.com/session?t=abc");
    let excerpt = redactor.excerpt("bad password s3cret-pass for JOHN@EXAMPLE.COM (john%40example.com)");
    assert_eq!(excerpt.as_str(), "bad password [redacted] for [redacted] ([redacted])");
    let excerpt = redactor.excerpt("fetch https://jmap.example.com/session?t=abc failed");
    assert_eq!(excerpt.as_str(), "fetch [redacted] failed");
    for disguised in ["open\nsesame", "open  sesame", "open\u{a0}sesame", "OPEN\tSESAME", "open+sesame", "open%20sesame", "open\u{200B} sesame"] {
        let excerpt = redactor.excerpt(&format!("got {disguised} here"));
        assert_eq!(excerpt.as_str(), "got [redacted] here", "{disguised:?}");
    }
}

// Requirement 3.5: secrets are replaced before cutting, so one straddling the cut never shows in part.
#[test]
fn secret_across_the_cut_is_not_shown() {
    let secret = "VerySecretToken0123456789";
    let redactor = redactor(&[secret]);
    for prefix_len in 140..170 {
        let text = format!("{}{}{}", "x".repeat(prefix_len), secret, "y".repeat(50));
        let excerpt = redactor.excerpt(&text);
        for cut in 4..secret.len() {
            assert!(!excerpt.as_str().contains(&secret[..cut]), "prefix {prefix_len} shows {cut} octets");
        }
    }
    // A long secret repeated so that the scan window ends inside one of its occurrences, while the output
    // (each occurrence shrinking to "[redacted]") still reaches that far.
    let long: String = (0..900u32).map(|i| char::from(b'a' + u8::try_from(i * 7 % 26).unwrap())).collect();
    let redactor = redactor_with(&long);
    let text = format!("{long} ").repeat(20);
    let excerpt = redactor.excerpt(&text);
    for start in 0..long.len() - 8 {
        assert!(!excerpt.as_str().contains(&long[start..start + 8]), "{}", excerpt.as_str());
    }
}

fn redactor_with(secret: &str) -> Redactor {
    let mut redactor = Redactor::new();
    redactor.add(secret);
    redactor
}

// Requirement 3.5: overlapping secrets are covered together.
#[test]
fn overlapping_secrets() {
    let both = redactor(&["abcdef", "defghi"]);
    assert_eq!(both.excerpt("xx abcdefghi yy").as_str(), "xx [redacted] yy");
    let repeated = redactor(&["aaaa"]);
    assert_eq!(repeated.excerpt("baaaaab").as_str(), "b[redacted]b");
}
