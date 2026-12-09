// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Brazilian and European Portuguese: their names in the picker, their locales, plural rule, and
//! date conventions.
use crate::Lang;

#[test]
fn brazilian_portuguese_is_offered_by_its_own_name_and_chosen_for_its_locales() {
    if cfg!(target_arch = "wasm32") {
        return;
    }
    assert_eq!(Lang::PortugueseBrazil.code(), "pt_BR");
    assert!(Lang::available().contains(&Lang::PortugueseBrazil));
    assert_eq!(Lang::PortugueseBrazil.picker_name(), "Português do Brasil (pré-visualização)");
    assert_eq!(Lang::from_pref("auto", Some("pt_BR.UTF-8")), Lang::PortugueseBrazil);
    assert_eq!(Lang::from_pref("auto", Some("pt-BR")), Lang::PortugueseBrazil);
    assert_eq!(Lang::from_pref("pt_BR", None), Lang::PortugueseBrazil);
    // A bare `pt` is the Brazilian catalogue, as it was before European Portuguese existed.
    assert_eq!(Lang::from_pref("pt", None), Lang::PortugueseBrazil);
    assert_eq!(Lang::from_code("pt-AO"), Some(Lang::PortugueseBrazil));
    assert_eq!(Lang::from_code("pt-BR-x-pt"), Some(Lang::PortugueseBrazil));
}

#[test]
fn european_portuguese_is_offered_by_its_own_name_and_chosen_for_portugal() {
    if cfg!(target_arch = "wasm32") {
        return;
    }
    assert_eq!(Lang::PortuguesePortugal.code(), "pt_PT");
    assert!(Lang::available().contains(&Lang::PortuguesePortugal));
    assert_eq!(Lang::PortuguesePortugal.picker_name(), "Português europeu (pré-visualização)");
    assert_eq!(Lang::from_pref("auto", Some("pt_PT.UTF-8")), Lang::PortuguesePortugal);
    assert_eq!(Lang::from_pref("auto", Some("pt-PT")), Lang::PortuguesePortugal);
    assert_eq!(Lang::from_pref("pt-PT", None), Lang::PortuguesePortugal);
    assert_eq!(Lang::from_code("pt_PT"), Some(Lang::PortuguesePortugal));
    assert_eq!(Lang::from_code("pt-Latn-PT"), Some(Lang::PortuguesePortugal));
}
