// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
use super::*;

const SVG: &[u8] = include_bytes!("../../assets/app-icon/source/mailcraft.svg");

#[test]
fn an_svg_that_draws_nothing_is_refused() {
    assert!(Drawing::parse(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"/>"#).is_err());
    assert!(Drawing::parse(b"not svg").is_err());
}

#[test]
fn renders_and_packs() {
    let d = Drawing::parse(SVG).unwrap();
    let data = d.png(32, 1.0).unwrap();
    assert_eq!(crate::ico::png_size(&data).unwrap(), (32, 32));
    let icns = icns(&[(b"icp5", data.clone())]);
    assert_eq!(&icns[..4], b"icns");
    assert_eq!(u32::from_be_bytes([icns[4], icns[5], icns[6], icns[7]]) as usize, icns.len());
    assert_eq!(icns.len(), 16 + data.len());
}
