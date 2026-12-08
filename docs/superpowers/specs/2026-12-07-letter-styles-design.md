# Writing styles (Letter first) — design

Status: approved by the owner, 2026-12-08. Fork Darkaxt/mailcraft only.

## Intent

Personal mail is usually sent as bare plain text because nobody bothers formatting it, while
corporate mail is formatted HTML. The owner wants his own mail to look like a traditional letter
without any effort: pick a style in the composer and the message is laid out for him, with the
recipient's name after "Dear" and a hand-signed-looking signature made from the account name.
"Letter" is the first style; more can be added later, written in an editor or generated.

## Goals

- A **Style** dropdown in the composer. Picking a style reformats the body and inserts the
  greeting, closing and signature that style defines, with fields filled in.
- The **Letter** style: a common serif body font, letter spacing, `Dear {first_name},`,
  `Kind regards,`, the handwritten-signature picture and the typed name under it.
- A **handwritten signature picture** per account: the account's display name drawn in a
  handwriting font installed on this PC, saved as a PNG, sent inline like a signature logo
  (the same approach as Adobe's and online signing services' "type your signature").
- Styles are **data files**, so new ones can be added without code changes.
- What the composer shows is what is sent (it is the existing rich-text editor's HTML).

## Non-goals

- No arbitrary HTML templates, cards, columns, letterheads or coloured header bands (option B,
  rejected for now; it would need sending HTML the editor cannot show).
- No web fonts, no bundled fonts (MailCraft ships none); no fetching anything.
- No style editor UI in this change (styles are files; an editor or generator comes later).
- No change to plain-text mail or to existing signatures.
- No styles for replies or forwards yet (later stage).

## Anti-goals

- A style must never send something different from what the composer shows.
- A recipient whose program blocks pictures must still see a correct, signed letter (the typed
  name under the picture).
- Must not override text the owner typed: applying a style never deletes his words.

## Constraints

- Default OFF (fork rule): the dropdown starts at **None** (today's behaviour) for every account;
  an account can be given a default style in its settings.
- Windows x64 only; no `unsafe`; no new network paths.
- Body fonts must be ones almost every reader has, sent as a fallback list, e.g. Letter =
  `Georgia, "Times New Roman", serif`.
- Signature pictures obey the existing limits in `crates/model/src/signature.rs`
  (`MAX_PICTURE_BYTES` 256 KiB etc.).
- Keyboard shortcuts, if any, use 2+ keys.

## Approaches considered

- **A. Style = preset over the existing rich-text editor (chosen by the owner, 2026-12-07).**
  The style sets fonts/sizes/spacing and inserts greeting/closing/signature runs into the
  existing `RichText` model; the HTML that goes out is written by the existing writer. WYSIWYG,
  keeps the editor's "nothing it can't show is sent" safety. Limit: only what the editor can
  express.
- B. Style = HTML template the body is poured into at send time. Any layout, but the composer
  no longer shows what is sent and arbitrary HTML goes out. Rejected for now.
- C. A now, B later if a wanted style truly needs it. Not chosen; B stays a possible later stage.

## How it works (decided)

- **Dropdown** in the composer toolbar: None, Letter (and any other installed style).
  Choosing a style:
  1. sets the body's font/size (and paragraph spacing, see below) on all of the owner's text;
  2. inserts the greeting at the top if none of the style's greeting is there yet;
  3. replaces the account's normal signature with the style's closing + signature block.
  Choosing None afterwards removes what the style inserted and restores the normal signature;
  the owner's own text keeps its words (formatting returns to the default).
- **Fields**: `{first_name}` (first To recipient: contact's given name, else the first word of
  the display name, else the part of the address before `@`), `{name}` (full display name),
  `{my_name}` (account display name), `{date}` (long local date). While the owner hasn't edited
  the greeting, it follows changes to the To field. Several To recipients: `Dear Maria and John,`
  for two, `Dear all,` for three or more.
- **Replies and forwards** (owner 2026-12-07: "New mail for now, we can consider adding reply
  styles later"): an account's default style applies to new mail only. Replies and forwards start
  with None; picking a style there by hand is not offered in this change (reply styles are a
  later stage).
- **Handwritten signature picture**: rendered from `{my_name}` in the account's chosen
  handwriting font (default: Segoe Script, else Ink Free, else Gabriola — whichever is installed),
  dark-blue ink (#1F3A93), transparent PNG at 2× the shown size, shown about 200 px wide.
  Re-rendered when the display name or font changes. Kept as a signature picture of the
  account; the plain-text part of the mail shows the typed name only.
- **Account settings**: "Writing style for new mail" (None by default), handwriting font picker
  with a live preview, closing text (default "Kind regards,").
- **Style files**: TOML in MailCraft's config folder (`styles/*.toml`), Letter built in.
  A style names: display name, body font list, body size, paragraph spacing, greeting template,
  closing template, whether to include the handwritten picture and the typed name.

## Calls made after the builder check (mine, for the owner to check)

- **Where the handwritten picture lives:** account data of its own (generated per account), not
  inside any of the owner's signatures. While a style is on, the style's block (closing, picture,
  typed name) stands where the account's normal signature would; None puts the normal signature
  back. Existing signatures are never edited.
- **Plain-text message:** picking a style switches that message to formatted (HTML) writing.
- **Edited greeting:** once the owner changes the greeting it is his text: it stops following the
  To field, and None leaves it in place.
- **His own formatting:** the style sets font and size only on text that has no font/size of his
  own; bold, italic, colours and links stay. None takes back only what the style set.
- **Drafts:** the style's name is saved with the draft, so a reopened draft still shows the style
  in the dropdown and None still works; the greeting follows To only until the draft is first
  saved.
- **`{first_name}`:** the contact's `first` field (`crates/model/src/contact.rs`) when the address
  is in Contacts, else the first word of the display name, else the address before `@`.

## Left to the builder

- Where the dropdown sits in the composer toolbar and its exact strings (i18n via `tl!`).
- Paragraph spacing: the rich-text model has no spacing attribute today. Either add one
  (written as `margin-bottom` on `<p>`) or approximate with an empty paragraph; builder's call,
  smallest change that keeps WYSIWYG.
- Rendering the PNG: use the fonts already read through `skrifa` and the `image` crate's PNG
  encoder (both already dependencies); no new crates unless unavoidable.
- How "the owner edited the greeting" is detected.
- Tests for: field filling (one/two/many recipients, no display name), applying and removing a
  style without losing typed words, picture size limits, fallback when no handwriting font is
  installed (style still works, typed name only).
