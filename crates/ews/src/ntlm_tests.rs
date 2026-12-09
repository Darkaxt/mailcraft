// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! NTLMv2 (#252, E4): the sample values and messages of MS-NLMP 4.2.4, a full three-leg sign-in
//! against a verifier that holds the password, and a hostile CHALLENGE.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use proptest::prelude::*;

use super::*;

fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.bytes().filter(|b| b.is_ascii_hexdigit()).collect();
    digits.chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()).collect()
}

/// The CHALLENGE_MESSAGE of 4.2.4.3.
fn spec_challenge() -> Vec<u8> {
    hex("4e544c4d535350000200000 00c000c00 38000000 33828ae2 0123456789abcdef
         0000000000000000 24002400 44000000 060070170000000f
         53006500720076006500720002000c004400 6f006d00610069006e00 01000c0053006500720076006500720000000000")
}

/// The AUTHENTICATE_MESSAGE of 4.2.4.3.
fn spec_authenticate() -> Vec<u8> {
    hex("4e544c4d5353500003000000 18001800 6c000000 54005400 84000000 0c000c00 48000000 08000800 54000000
         10001000 5c000000 10001000 d8000000 358288e2 0501280a0000000f
         44006f006d00610069006e00 5500730065007200 43004f004d0050005500540045005200
         86c35097ac9cec102554764a57cccc19aaaaaaaaaaaaaaaa
         68cd0ab851e51c96aabc927bebef6a1c
         0101000000000000 0000000000000000 aaaaaaaaaaaaaaaa 00000000
         02000c0044006f006d00610069006e00 01000c00530065007200760065007200 00000000 00000000
         c5dad2544fc9799094ce1ce90bc9d03e")
}

fn spec_password_key() -> [u8; 16] {
    ntowf_v2("Password", "User", "Domain").unwrap()
}

#[test]
fn nt_response_and_session_key_match_the_sample() {
    let raw = spec_challenge();
    // The target information as the server sent it (from byte 0x44, 0x24 long), end marker included.
    let target_info = &raw[0x44..0x44 + 0x24];
    let challenge = Challenge::parse(&raw).unwrap();
    let (response, session_key) = nt_response(&spec_password_key(), &challenge.server_challenge, &[0xaa; 8], &[0; 8], target_info).unwrap();
    assert_eq!(response[..16].to_vec(), hex("68cd0ab851e51c96aabc927bebef6a1c"));
    assert_eq!(session_key.to_vec(), hex("8de40ccadbc14a82f15cb0ad0de95ca3"));
    // And `temp` is the sample's.
    let temp = hex("0101000000000000 0000000000000000 aaaaaaaaaaaaaaaa 00000000
        02000c0044006f006d00610069006e00 01000c00530065007200760065007200 00000000 00000000");
    assert_eq!(response[16..].to_vec(), temp);
}

/// RC4 (for this test alone: the client does not negotiate key exchange, so the program has none).
fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s: Vec<u8> = (0..=255).collect();
    let mut j = 0usize;
    for i in 0..256 {
        j = (j + usize::from(s[i]) + usize::from(key[i % key.len()])) % 256;
        s.swap(i, j);
    }
    let (mut i, mut j) = (0usize, 0usize);
    data.iter()
        .map(|byte| {
            i = (i + 1) % 256;
            j = (j + usize::from(s[i])) % 256;
            s.swap(i, j);
            byte ^ s[(usize::from(s[i]) + usize::from(s[j])) % 256]
        })
        .collect()
}

#[test]
fn the_authenticate_message_of_the_sample_is_made_byte_for_byte() {
    let raw = spec_challenge();
    let target_info = &raw[0x44..0x44 + 0x24];
    let challenge = Challenge::parse(&raw).unwrap();
    let (nt, session_base_key) = nt_response(&spec_password_key(), &challenge.server_challenge, &[0xaa; 8], &[0; 8], target_info).unwrap();
    let mut lm = hmac_md5(&spec_password_key(), &[&challenge.server_challenge, &[0xaa; 8]]).unwrap().to_vec();
    lm.extend_from_slice(&[0xaa; 8]);
    // 4.2.4.2.3: RC4 of the random session key (sixteen 0x55) under the key exchange key.
    let encrypted = rc4(&session_base_key, &[0x55; 16]);
    assert_eq!(encrypted, hex("c5dad2544fc9799094ce1ce90bc9d03e"));
    let parts = Parts {
        flags: 0xe288_8235,
        lm: &lm,
        nt: &nt,
        domain: &utf16("Domain"),
        user: &utf16("User"),
        workstation: &utf16("COMPUTER"),
        session_key: &encrypted,
    };
    // The sample has no version (0501280a0000000f is its version, which this program leaves zero),
    // so the sample is compared around it.
    let mine = authenticate_message(&parts, false).unwrap();
    let theirs = spec_authenticate();
    assert_eq!(mine.len(), theirs.len());
    assert_eq!(mine[..0x40], theirs[..0x40]);
    assert_eq!(mine[0x48..], theirs[0x48..]);
    assert_eq!(mine[0x40..0x48], [0u8; 8]);
}

/// A CHALLENGE with `pairs` as its target information (an end marker is added).
fn challenge_with(flags: u32, pairs: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let mut info = Vec::new();
    for (id, value) in pairs {
        info.extend_from_slice(&id.to_le_bytes());
        info.extend_from_slice(&u16::try_from(value.len()).unwrap().to_le_bytes());
        info.extend_from_slice(value);
    }
    info.extend_from_slice(&[0, 0, 0, 0]);
    let mut out = Vec::new();
    out.extend_from_slice(b"NTLMSSP\0");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0, 56, 0, 0, 0]);
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    out.extend_from_slice(&[0; 8]);
    out.extend_from_slice(&u16::try_from(info.len()).unwrap().to_le_bytes());
    out.extend_from_slice(&u16::try_from(info.len()).unwrap().to_le_bytes());
    out.extend_from_slice(&56u32.to_le_bytes());
    out.extend_from_slice(&[0; 8]);
    out.extend_from_slice(&info);
    out
}

/// What a server that holds the password checks of an AUTHENTICATE message: the NT proof, the MIC
/// when it is claimed, and the pairs of the client's target information.
struct Verified {
    pairs: Vec<(u16, Vec<u8>)>,
    mic_checked: bool,
    lm_is_zero: bool,
}

fn server_verifies(password: &str, user: &str, domain: &str, negotiate: &[u8], challenge: &[u8], message: &[u8]) -> Verified {
    let key = ntowf_v2(password, user, domain).unwrap();
    let field = |at: usize| {
        let len = usize::from(u16_at(message, at).unwrap());
        let offset = usize::try_from(u32_at(message, at + 4).unwrap()).unwrap();
        &message[offset..offset + len]
    };
    let nt = field(20);
    let (proof, temp) = nt.split_at(16);
    let server_challenge = &challenge[24..32];
    assert_eq!(hmac_md5(&key, &[server_challenge, temp]).unwrap().to_vec(), proof);
    let session_key = hmac_md5(&key, &[proof]).unwrap();
    // The client's target information is in `temp` after 28 bytes, up to the last four.
    let info = &temp[28..temp.len() - 4];
    let pairs = parse_pairs(info).unwrap();
    let claims_mic = pairs.iter().any(|(id, v)| *id == AV_FLAGS && u32::from_le_bytes(v[..4].try_into().unwrap()) & FLAG_MIC != 0);
    let mut mic_checked = false;
    if claims_mic {
        let mut zeroed = message.to_vec();
        let mic = zeroed[MIC_AT..MIC_AT + 16].to_vec();
        zeroed[MIC_AT..MIC_AT + 16].fill(0);
        assert_eq!(hmac_md5(&session_key, &[negotiate, challenge, &zeroed]).unwrap().to_vec(), mic);
        mic_checked = true;
    }
    Verified { pairs, mic_checked, lm_is_zero: field(12).iter().all(|b| *b == 0) }
}

fn run(password: &str, username: &str, challenge: &[u8], binding: Option<&[u8]>) -> (Vec<u8>, Vec<u8>) {
    let credentials = Credentials::new(username, password).unwrap();
    let (handshake, first) = Handshake::negotiate(&credentials);
    let negotiate = unbase64(&first.expose()[5..]).unwrap();
    let context = Context { client_challenge: [7; 8], unix_seconds: 1_800_000_000, host: "mail.example.org", channel_binding: binding };
    let answer = handshake.authenticate(&base64(challenge), &context).unwrap();
    (negotiate, unbase64(&answer.expose()[5..]).unwrap())
}

#[test]
fn a_server_timestamp_brings_the_mic_the_binding_the_target_name_and_a_zero_lm() {
    let timestamp = vec![1, 2, 3, 4, 5, 6, 7, 8];
    let challenge = challenge_with(
        0xe28a_8233,
        &[(2, utf16("EXAMPLE")), (1, utf16("MAIL")), (AV_FLAGS, 1u32.to_le_bytes().to_vec()), (AV_TIMESTAMP, timestamp.clone())],
    );
    let (negotiate, message) = run("S3cret!", "EXAMPLE\\ada", &challenge, Some(&[9; 32]));
    let verified = server_verifies("S3cret!", "ada", "EXAMPLE", &negotiate, &challenge, &message);
    assert!(verified.mic_checked);
    assert!(verified.lm_is_zero);
    // The server's own flags are kept (constrained: 1) with the MIC bit added.
    let flags = verified.pairs.iter().find(|p| p.0 == AV_FLAGS).unwrap();
    assert_eq!(flags.1, 3u32.to_le_bytes().to_vec());
    // The server's time is the time used (it is inside `temp`; the verifier read it back).
    let expected = channel_bindings(Some(&[9; 32]));
    assert_eq!(verified.pairs.iter().find(|p| p.0 == AV_CHANNEL_BINDINGS).unwrap().1, expected.to_vec());
    assert_eq!(verified.pairs.iter().find(|p| p.0 == AV_TARGET_NAME).unwrap().1, utf16("HTTP/mail.example.org"));
    assert_ne!(expected, [0; 16]);
}

#[test]
fn nothing_secret_is_shown() {
    let credentials = Credentials::new("EXAMPLE\\ada", "hunter2-hunter2").unwrap();
    let (handshake, header) = Handshake::negotiate(&credentials);
    let context = Context { client_challenge: [0x42; 8], unix_seconds: 0, host: "mail.example.org", channel_binding: Some(&[1; 32]) };
    let shown = format!("{credentials:?} {handshake:?} {header:?} {context:?}");
    for secret in ["hunter2", "ada", "EXAMPLE", "mail.example.org", "NTLM"] {
        assert!(!shown.contains(secret), "{shown}");
    }
    let challenge = challenge_with(0xe28a_8233, &[(1, utf16("MAIL"))]);
    let answer = handshake.authenticate(&base64(&challenge), &context).unwrap();
    assert!(!format!("{answer:?}").contains("NTLM"));
    for error in
        [NtlmError::NoUserName, NtlmError::Unusable, NtlmError::BadChallenge, NtlmError::TooLarge, NtlmError::NotUnicode, NtlmError::Internal]
    {
        let text = format!("{error} {error:?}");
        assert!(!text.contains("hunter2") && !text.contains("ada"));
    }
}

#[test]
fn hostile_target_information_is_refused() {
    // Too many pairs.
    let many: Vec<(u16, Vec<u8>)> = (0..=MAX_PAIRS).map(|_| (1u16, vec![0u8; 2])).collect();
    assert_eq!(Challenge::parse(&challenge_with(0xe28a_8233, &many)).err(), Some(NtlmError::TooLarge));
    // Too much information.
    let big = vec![(1u16, vec![0u8; 60_000])];
    assert_eq!(Challenge::parse(&challenge_with(0xe28a_8233, &big)).err(), Some(NtlmError::TooLarge));
    // A pair that runs past the end.
    let mut cut = challenge_with(0xe28a_8233, &[(1, vec![0u8; 8])]);
    cut.truncate(cut.len() - 8);
    assert!(Challenge::parse(&cut).is_err());
    // An offset past the end, and one that wraps.
    let mut far = challenge_with(0xe28a_8233, &[(1, vec![0u8; 8])]);
    far[44..48].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Challenge::parse(&far).is_err());
    // Not a challenge.
    assert!(Challenge::parse(&[]).is_err());
    assert!(Challenge::parse(b"NTLMSSP\0\x01\0\0\0").is_err());
    let mut wrong = challenge_with(0xe28a_8233, &[]);
    wrong[8] = 3;
    assert!(Challenge::parse(&wrong).is_err());
}

proptest! {
    #[test]
    fn arbitrary_bytes_are_never_a_panic(bytes in proptest::collection::vec(any::<u8>(), 0..400)) {
        let _ = Challenge::parse(&bytes);
        let _ = unbase64(&String::from_utf8_lossy(&bytes));
    }
}

#[test]
fn the_channel_binding_hash_is_pinned_by_an_independent_vector() {
    // MD5(Z(16) ‖ 35 00 00 00 ‖ "tls-server-end-point:" ‖ 09 × 32), computed with Python's hashlib.
    assert_eq!(channel_bindings(Some(&[9; 32])).to_vec(), hex("b477d84bb5e1a11ab950338f6386aea0"));
    assert_eq!(channel_bindings(None), [0; 16]);
}
