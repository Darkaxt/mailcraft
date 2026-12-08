# Writing Styles (Letter first) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Style menu in the composer that lays a new message out as a traditional letter: serif body, `Dear {first_name},`, a closing, a handwritten-looking signature picture drawn from the account's name, and the typed name.

**Architecture:** A style is data (`WritingStyle`, built-in Letter plus `styles/*.toml`). Applying one is a preset over the existing rich-text editor: it styles the owner's unstyled runs, inserts a greeting paragraph, and puts a generated in-memory `Signature` (closing + picture + typed name) through the existing `put_signature` path, so the existing writer sends exactly what the editor shows. The engine owns styles, account settings and the compose logic; ui-egui owns the font index, so it draws the handwriting PNG (skrifa outlines filled with tiny-skia) and hands the bytes to the engine.

**Tech Stack:** Rust workspace (model, engine, ui-egui crates), egui + egui_kittest, skrifa 0.50, tiny-skia 0.12 (already in Cargo.lock through resvg), image 0.25 (PNG), toml 1 (already in Cargo.lock).

**Spec:** `docs/superpowers/specs/2026-12-07-letter-styles-design.md`

## Global Constraints

- Owner rule: no local compilation, tests or clippy. Locally only `cargo fmt --all -- --check`, plus the gated i18n write when strings change. GitHub CI is the test gate. Write every task's tests first, then the code. One push at the end runs CI; read its log for RED/GREEN.
- Default OFF: the dropdown starts at **None** for every account; an account's "Writing style for new mail" defaults to None.
- Windows x64 only; no `unsafe`; no new network paths; no web or bundled fonts.
- Letter body font list: `Georgia, "Times New Roman", serif`.
- Handwriting font: the account's choice, else the first installed of `Segoe Script`, `Ink Free`, `Gabriola`. Ink `#1F3A93`, transparent PNG at 2× the shown size, shown 200 px wide.
- Default closing `Kind regards,`. Greeting template `Dear {first_name},`. Fields: `{first_name}`, `{name}`, `{my_name}`, `{date}`.
- Two To recipients give `Dear Maria and John,`; three or more give `Dear all,`.
- Signature picture limits from `crates/model/src/signature.rs` (`MAX_PICTURE_BYTES` 256 KiB etc.) hold for the handwriting picture.
- Styles apply to **new mail only**: replies and forwards start with None, and the Style menu is disabled for them.
- Applying a style never deletes the owner's words; None takes back only what the style set.
- Strings through `tl!`; keyboard shortcuts (if any) use 2+ keys.
- New commands are classified in `crates/engine/src/agent.rs` `access()` under the fork's policy (settings and account preferences: `Access::Safe`) and in `crates/engine/src/agent/bind.rs`, as the existing exhaustive tests require.
- Commit trailer: `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. The owner edits the greeting, then changes To: the greeting must stay his text (owned by Task 3, test `an_edited_greeting_stops_following_to`).
2. A recipient whose display name is `Doe, Jane`, empty, or only an address: `{first_name}` must still read naturally: `Jane`, then the local part (Task 1, `first_name_reads_naturally_for_odd_names`).
3. No handwriting font installed: the style still applies, with the closing and typed name and no picture (Task 3 `a_style_without_a_picture_still_signs`, Task 4 `no_font_draws_nothing`).
4. A very long display name: the PNG stays within `MAX_PICTURE_BYTES` and its width within the limit, or nothing is drawn (Task 4 `a_long_name_stays_within_the_picture_limits`).
5. A broken or hostile file in `styles/`: it is skipped, the others and Letter still load (Task 1 `a_broken_style_file_is_skipped`).

---

### Task 1: Style data, fields, account and message fields (model)

**Files:**
- Create: `crates/model/src/writing_style.rs`, `crates/model/src/writing_style_tests.rs`
- Modify: `crates/model/src/lib.rs` (module), `crates/model/src/mailbox.rs` (`Account`), `crates/model/src/message.rs` (`Message`), `crates/model/Cargo.toml` (`toml = "1"`)

**Interfaces:**
- Produces:
  - `pub struct WritingStyle { pub key: String, pub name: String, pub body_font: String, pub body_size: u8, pub greeting: String, pub closing: Option<String>, pub handwritten: bool, pub typed_name: bool }` (serde `camelCase`; `closing: None` means "the account's closing").
  - `pub fn letter() -> WritingStyle`: key `letter`, name `Letter`, body font `Georgia, "Times New Roman", serif`, size 12, greeting `Dear {first_name},`, closing `None`, handwritten and typed name `true`.
  - `pub fn parse(key: &str, toml: &str) -> Result<WritingStyle, String>`: key from the file stem; an unknown field, an empty name, or a body font `Font::parse` refuses is an error. Size goes through `rich::clamp_size`.
  - `pub fn load_all(files: &[(String, String)]) -> Vec<WritingStyle>`: Letter first, then each file that parses, sorted by name. A file keyed `letter` or a duplicate key is skipped.
  - `pub struct Fields { pub first_name: String, pub name: String, pub my_name: String, pub date: String }` and `pub fn fill(template: &str, f: &Fields) -> String`. Unknown `{...}` is left as typed. An empty `{first_name}` takes the space before it (`Dear,`).
  - `pub fn greeting_name(to: &[Address], first_of: impl Fn(&str) -> Option<String>) -> String`: 0 recipients give empty; 1 gives that person's first name; 2 give `A and B`; 3 or more give `all`. One person's first name comes from: `first_of(email)` (the contact's `first`), else the display name (`Last, First` takes the word after the comma, otherwise the first word), else the address before `@`.
  - `Account.writing: AccountWriting` with `#[serde(default, skip_serializing_if = "AccountWriting::is_default")]`, holding `pub new_mail: String` (style key, empty = None), `pub font: String` (empty = default chain), `pub closing: String` (empty = `Kind regards,`) and `pub picture: Option<HandPicture>`. `HandPicture { #[serde(with = "crate::b64")] pub data: Arc<Vec<u8>>, pub drawn: String }`, where `drawn` = `"{font}\n{display name}"` it was drawn from.
  - `pub const DEFAULT_CLOSING: &str = "Kind regards,";` and `pub const HAND_FONTS: [&str; 3] = ["Segoe Script", "Ink Free", "Gabriola"];`
  - `Message.writing_style: String` (`skip_serializing_if = "String::is_empty"`).

- [ ] **Step 1: Write the tests in `writing_style_tests.rs`**

```rust
#[test] fn letter_is_built_in() { let l = letter(); assert_eq!((l.key.as_str(), l.body_font.as_str(), l.greeting.as_str()), ("letter", "Georgia, \"Times New Roman\", serif", "Dear {first_name},")); }
#[test] fn fields_fill_and_unknown_stays() { let f = Fields { first_name: "Ana".into(), name: "Ana Lopez".into(), my_name: "Me".into(), date: "8 December 2026".into() };
    assert_eq!(fill("Dear {first_name}, {x} {my_name} {date}", &f), "Dear Ana, {x} Me 8 December 2026");
    assert_eq!(fill("Dear {first_name},", &Fields::default()), "Dear,"); }
#[test] fn greeting_counts_recipients() { /* 1: "Maria"; 2: "Maria and John"; 3: "all"; 0: "" */ }
#[test] fn first_name_reads_naturally_for_odd_names() { /* "Doe, Jane" <j@x> -> "Jane"; "" <ana.lopez@x> -> "ana.lopez"; contact first "Ana" wins over display "A. Lopez" */ }
#[test] fn a_broken_style_file_is_skipped() { let all = load_all(&[("bad".into(), "name = ".into()), ("letter".into(), "name = \"Hijack\"".into()), ("memo".into(), "name = \"Memo\"\nbodyFont = \"Arial\"\nbodySize = 11\ngreeting = \"Hi {first_name},\"".into())]);
    assert_eq!(all.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["letter", "memo"]); assert_eq!(all[0].name, "Letter"); }
#[test] fn account_writing_round_trips_and_old_files_read() { /* an account JSON without "writing" reads as default; a set one round-trips, picture bytes included */ }
```

- [ ] **Step 2: Implement `writing_style.rs`, the `Account`/`Message` fields and the Cargo dependency, as the Interfaces say.**
- [ ] **Step 3: `cargo fmt --all -- --check`.** Expected: no output.
- [ ] **Step 4: Commit** `Writing styles: style data, fields, account and message fields`.

### Task 2: Engine: styles in the session and account commands

**Files:**
- Modify: `crates/engine/src/session.rs` (`Session.styles: Vec<WritingStyle>`, default `vec![letter()]`; `pub fn set_styles(&mut self, files: &[(String, String)])` = `load_all`), `crates/engine/src/cmd/account.rs` (two commands), `crates/engine/src/agent.rs`, `crates/engine/src/agent/bind.rs`
- Create: `crates/engine/src/cmd/writing_style_tests.rs`

**Interfaces:**
- Consumes: Task 1.
- Produces:
  - `account.writingStyle` `{account, newMail?: string ("" none; must be a key in session.styles), font?: string, closing?: string (trimmed, at most 60 chars, no line breaks)}`. Answers the account's `writing` without picture bytes.
  - `account.handwriting` `{account, data: base64 PNG | null, drawn: string}`. The bytes pass `signature::picture_mime` (PNG only) and `MAX_PICTURE_BYTES`; `null` clears. Answers `{drawn}`.
  - `styles.list` answers `[{key, name}]`.
  - All three: `Access::Safe` (fork policy; account preferences, nothing destructive).

- [ ] **Step 1: Write the tests**: `writing_style_is_set_and_checked` (unknown style key refused; a closing over 60 chars or with `\n` refused; `""` resets), `a_handwriting_picture_must_be_a_small_png` (JPEG refused, a PNG over `MAX_PICTURE_BYTES` refused, `null` clears), `styles_list_has_letter_and_files` (after `set_styles` with one memo file: letter, memo), and `an_agent_may_set_writing_preferences_without_asking` (`agent::check(..)` gives `Verdict::Run` for all three).
- [ ] **Step 2: Implement** the commands, register them, and classify them in `access()` and `bind.rs`.
- [ ] **Step 3: fmt check.** **Step 4: Commit** `Writing styles: session styles and account commands`.

### Task 3: Engine: applying a style in the composer

**Files:**
- Modify: `crates/engine/src/session.rs` (`Compose.style: Option<AppliedStyle>`), `crates/engine/src/cmd/compose.rs` (`mail.new`, the To update, the account swap, the draft `Message` builder, `reopened`), `crates/engine/src/agent.rs`, `crates/engine/src/agent/bind.rs`, `crates/engine/src/agent_signature_tests.rs` (`CANT_CHANGE_THE_EDITOR`: `("compose.style", MESSAGE)`)
- Create: `crates/engine/src/cmd/compose_style.rs`, `crates/engine/src/cmd/compose_style_tests.rs`

**Interfaces:**
- Consumes: Tasks 1–2.
- Produces:
  - `pub struct AppliedStyle { pub key: String, pub greeting: String, pub follows_to: bool }` (Serialize/Deserialize, camelCase). `greeting` is the text inserted.
  - `compose.style` `{value: string}` (a style key, `""` for None), New mode only (refused otherwise). Answers `{value}`. Access `Safe`.
  - `pub(crate) fn style_block(s: &Session, account: Id, style: &WritingStyle) -> Signature`: name `"\u{1}style"`. Its body is an empty paragraph, the closing (style's or account's), the handwriting picture run when `style.handwritten` and the account has one (alt `""`, width 200), then the typed name (`{my_name}` = account display name, else its address) when `style.typed_name`.

Apply (`value` = a key):
1. If the format is plain, switch to HTML as `compose.formatHtml` does.
2. Every run with `font == None` gets `Font::parse(body_font)`; every run with `size == None` gets `body_size`.
3. If no greeting is present, insert the filled greeting plus an empty paragraph at 0. Record `AppliedStyle { greeting, follows_to: true }`.
4. Run `put_signature(c, Some(&style_block(..)), at)` with the same `at` a signature would get.

Applying another style first removes the current one. Applying the same one does nothing.

None (`""`):
1. Runs whose font equals the style's `Font::parse(body_font)` lose it; runs whose size equals `body_size` lose it.
2. If the first paragraph still equals `greeting`, remove it and the empty paragraph after it.
3. Put the account's normal new-mail signature back through the existing path (`put_signature` with the account's signature, or remove).
4. Set `c.style = None`.

Also:
- **To changes:** when `follows_to` and the first paragraph still equals `greeting`, replace it with the refilled greeting and update `greeting`. Otherwise set `follows_to = false`.
- **`mail.new`:** if the account's `writing.new_mail` names a style in `session.styles`, apply it after the signature is put in. The start is not an undo step (as `start_with`).
- **From account swap in a styled message:** put the new account's style block instead of its signature.
- **Draft builder:** `writing_style: c.style.map(key)`.
- **`reopened`:** if `m.writing_style` names a known style, set `AppliedStyle { greeting: first paragraph text, follows_to: false }`. Mark as signature the paragraphs from the last paragraph equal to the closing to the end of the owner's text, so None still works.

- [ ] **Step 1: Write the tests in `compose_style_tests.rs`**
  - `letter_lays_out_a_new_message`: To `Maria Lopez <m@x>`. The body starts `Dear Maria,` then an empty paragraph. The signature paragraphs are the empty one, `Kind regards,`, the picture run, and the account name. Owner text runs carry the Letter font and size 12. The format is HTML.
  - `none_takes_back_only_what_the_style_set`: owner text with his own bold and his own `Arial` run. After Letter then None: his words, bold and Arial stay, the Letter font/size is gone, and the greeting is gone. The normal signature is back.
  - `the_greeting_follows_to_until_edited`: To becomes two recipients and the greeting reads `Dear Maria and John,`.
  - `an_edited_greeting_stops_following_to`: after the owner types into the greeting, a To change leaves it, and None leaves it too.
  - `a_style_without_a_picture_still_signs`: no `HandPicture`, so the block is the closing and the name, with no picture run.
  - `replies_and_forwards_start_with_none_and_refuse_a_style`
  - `the_accounts_default_style_starts_new_mail` (and `""` gives none)
  - `a_reopened_draft_keeps_its_style_and_none_still_works`
  - `applying_twice_is_one_application`
  - `what_is_sent_is_what_the_editor_holds`: the sent `Message` HTML contains the greeting, `Georgia`, the closing, an `<img` for the picture, and the typed name. The plain part has the typed name and no picture alt text.
- [ ] **Step 2: Implement** `compose_style.rs` and the hooks listed, and classify `compose.style`.
- [ ] **Step 3: fmt check.** **Step 4: Commit** `Writing styles: Letter in the composer`.

### Task 4: ui-egui: drawing the handwritten signature

**Files:**
- Create: `crates/ui-egui/src/handwriting.rs`, `crates/ui-egui/src/handwriting_tests.rs`
- Modify: `crates/ui-egui/Cargo.toml` (`tiny-skia = "0.12"`, the version already in Cargo.lock), `crates/ui-egui/src/lib.rs` (module; call `handwriting::keep_drawn(self)` from `logic`)

**Interfaces:**
- Consumes: `font_index::FontIndex::{has, face}`, Task 1 `HandPicture`/`HAND_FONTS`, Task 2 `account.handwriting`.
- Produces:
  - `pub fn chosen_font(index: &FontIndex, wanted: &str) -> Option<String>`: `wanted` when installed, else the first installed of `HAND_FONTS`.
  - `pub fn draw(face: &font_index::Face, text: &str) -> Option<Vec<u8>>`:
    - Glyphs come from skrifa outlines, via an `OutlinePen` → `tiny_skia::PathBuilder` adapter, filled `#1F3A93` on a transparent `Pixmap`.
    - The target is 400 px wide (2× the 200 px shown), with the font size scaled to fit and height trimmed to the ink plus 8 px.
    - The result is PNG-encoded with `image`. If it is over `MAX_PICTURE_BYTES`, or the text is empty or has no glyphs, it returns `None`.
  - `pub fn keep_drawn(app: &mut MailApp)`:
    - For each account with a non-empty `writing.new_mail`, or a picture, it computes `drawn = "{font}\n{name}"`.
    - When that differs from the stored `drawn`, it draws on a worker (the font index is already loaded) and runs `account.handwriting` with the result, or `null`.
    - Comparing strings is the only per-frame cost.

- [ ] **Step 1: Write the tests**:
  - `draws_a_transparent_png_400_wide` uses a script font face from `font_index` if the CI runner has one, else `crates/print`'s bundled test face. It asserts the PNG signature, width 400, a transparent corner pixel, and ink pixels `#1F3A93` at alpha > 0.
  - `no_font_draws_nothing` asserts that `chosen_font` over an empty index is `None`.
  - `a_long_name_stays_within_the_picture_limits`: a 200-char name gives `None` or a PNG `<= MAX_PICTURE_BYTES` and 400 wide.
  - `a_changed_name_is_drawn_again`: `keep_drawn` with a fake drawer gives a second `account.handwriting` after `account.edit` changes the display name.
- [ ] **Step 2: Implement.** **Step 3: fmt check.** **Step 4: Commit** `Writing styles: handwritten signature picture`.

### Task 5: ui-egui: Style menu, account settings, styles folder

**Files:**
- Modify:
  - `crates/ui-egui/src/ribbon.rs`: `Menu::Style`, an `Item::small_menu("style", ..)` beside Signature in the Message tab's Include group and in the compact layout. It shows the current style's name ("None" when off) and is disabled unless the compose mode is New.
  - `crates/ui-egui/src/account_setup.rs`, `settings_page`: a "Writing style for new mail" combo (None + `styles.list`), a "Handwriting font" combo of `FontIndex` script families with a live preview (the drawn PNG as an egui texture, or "No handwriting font is installed"), and a "Closing" text field.
  - `crates/ui-egui/src/lib.rs`:
    - Add `Services.read_styles: Option<Box<dyn Fn() -> Vec<(String, String)>>>`.
    - At startup and on `ui.reloadStyles`, call `session.set_styles(read())`.
  - The desktop host: `read_styles` reads `styles/*.toml` from MailCraft's own settings folder, where `ui.json` lives, at most 64 files of at most 64 KiB each.
  - `.po` files via the gated i18n write.
- Create: `crates/ui-egui/src/writing_style_ui_tests.rs`

- [ ] **Step 1: Write the kittest tests**:
  - `the_style_menu_applies_letter_and_none`: clicking Style › Letter puts the greeting in the body, and Style › None takes it out.
  - `the_style_menu_is_disabled_for_a_reply`
  - `account_settings_set_the_default_style_closing_and_font`: the changes reach `account.writingStyle`.
  - `styles_from_the_folder_are_listed`: a fake `read_styles` with one memo file makes the menu show Letter and Memo.
  - `no_handwriting_font_says_so`
  - Run each in both themes, as the existing UI tests do.
- [ ] **Step 2: Implement.**
- [ ] **Step 3: Gated i18n write** (the project's `xtask i18n` write through its gate), then `cargo fmt --all -- --check`.
- [ ] **Step 4: Commit** `Writing styles: Style menu and account settings`.

### Task 6: Integration through CI

- [ ] **Step 1:** `git fetch`, then push `main` (the fork's push command), and let CI run.
- [ ] **Step 2:** Read the Windows job's log (`test .* FAILED`, `panicked at`, `^error`). Fix what fails, then push again until CI is green.
- [ ] **Step 3:** Record in `plan/STATUS.md`: unreleased, ships with the next release. Writing styles stay OFF until an account picks a style.
