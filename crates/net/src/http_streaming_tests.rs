// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! An answer that goes on for a long time, read as it comes ([`exchange_streaming`]).

use std::collections::VecDeque;
use std::io::{Read, Write};

use super::*;

/// What the fake server does next: says something, or lets a read wait out its time.
enum Step {
    Say(Vec<u8>),
    Wait,
}

struct Script {
    steps: VecDeque<Step>,
    sent: Vec<u8>,
    /// When the steps are done: wait for ever (a server that says nothing) instead of hanging up.
    quiet: bool,
}

impl Script {
    fn new(steps: Vec<Step>) -> Self {
        Self { steps: steps.into(), sent: Vec::new(), quiet: false }
    }

    /// A server that takes the request and says nothing, ever.
    fn quiet() -> Self {
        Self { steps: VecDeque::new(), sent: Vec::new(), quiet: true }
    }
}

impl Read for Script {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.steps.pop_front() {
            Some(Step::Say(bytes)) => {
                let n = bytes.len().min(buf.len());
                buf[..n].copy_from_slice(&bytes[..n]);
                if n < bytes.len() {
                    self.steps.push_front(Step::Say(bytes[n..].to_vec()));
                }
                Ok(n)
            }
            Some(Step::Wait) => Err(std::io::ErrorKind::TimedOut.into()),
            None if self.quiet => Err(std::io::ErrorKind::TimedOut.into()),
            None => Ok(0),
        }
    }
}

impl Write for Script {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.sent.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn say(text: &str) -> Step {
    Step::Say(text.as_bytes().to_vec())
}

const HEAD_200: &str = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: text/xml\r\n\r\n";

fn ask() -> Request<'static> {
    Request { method: "POST", headers: &[("Content-Type", "text/xml")], body: Some(b"<x/>"), patience: Duration::from_secs(5), max_body: 1024 }
}

fn url() -> Url {
    Url::parse("https://mail.example.org/EWS/Exchange.asmx").unwrap()
}

/// Runs a streamed exchange against `steps`: what was handed over, the answer, and how often `tick` was asked.
fn run(
    steps: Vec<Step>,
    mut tick: impl FnMut() -> bool,
    mut keep_going: impl FnMut(usize) -> bool,
) -> (Vec<String>, Result<Reply, NetError>, Vec<u8>) {
    let mut script = Script::new(steps);
    let mut pieces: Vec<String> = Vec::new();
    let result = exchange_streaming(&mut script, &url(), &ask(), Duration::from_secs(60), &mut tick, &mut |bytes: &[u8]| {
        pieces.push(String::from_utf8_lossy(bytes).into_owned());
        keep_going(pieces.len())
    });
    (pieces, result, script.sent)
}

#[test]
fn the_request_goes_out_whole_and_keeps_the_connection() {
    let (_, result, sent) = run(vec![say(&format!("{HEAD_200}0\r\n\r\n"))], || true, |_| true);
    assert_eq!(result.unwrap().status, 200);
    let sent = String::from_utf8(sent).unwrap();
    assert!(sent.starts_with("POST /EWS/Exchange.asmx HTTP/1.1\r\n"), "{sent}");
    assert!(sent.contains("Connection: keep-alive") && sent.ends_with("<x/>"), "{sent}");
}

#[test]
fn chunks_are_handed_over_as_they_arrive_with_waits_between() {
    let steps = vec![say(&format!("{HEAD_200}1\r\na\r\n")), Step::Wait, Step::Wait, say("2\r\nbc\r\n"), Step::Wait, say("0\r\n\r\n")];
    let mut ticks = 0;
    let (pieces, result, _) = run(
        steps,
        || {
            ticks += 1;
            true
        },
        |_| true,
    );
    assert_eq!(result.unwrap().status, 200);
    assert_eq!(pieces, vec!["a".to_string(), "bc".to_string()]);
    assert_eq!(ticks, 6, "each wait, and each read that brought bytes, was looked at");
}

#[test]
fn the_caller_can_stop_in_the_middle_of_a_chunk() {
    let steps = vec![say(&format!("{HEAD_200}9\r\nnews")), Step::Wait, say("-here\r\n0\r\n\r\n")];
    let (pieces, result, _) = run(steps, || true, |_| false);
    result.unwrap();
    assert_eq!(pieces, vec!["news".to_string()]);
}
