# Folder icons from the sender's site (fork)

Agreed with the owner on 2026-11-23, built in 0.12.34 and corrected in 0.12.35.

- A custom folder whose mail comes almost all from one site shows that site's icon **instead of** the tag's emoji. The emoji shows only where there is no icon: a mixed folder, a mail provider, a failed fetch.
- One site means at least 90% of at least 3 messages. Own replies are ignored, the original sender counts behind a SimpleLogin alias, and one brand across several top-level domains counts once.
- A small folder takes its parent's icon, an archive twin its original's. Mail providers, public suffixes and hosting platforms have none.
- Order of fetching ("be proactive first, reactive later and fallback to the emoji at the end"): the domain's own site (`<link rel=icon>` of the home page, else `/favicon.ico`, the largest size), then favicon.im or Google, then the emoji. Kept on disk per domain and asked again about monthly, with the safety rules of sender pictures: https, size limits, no private network. DMARC is not required, as these are the owner's own folders.
- Options has "Show folder icons" (`ui.folderIcons`), on by default.
- Since 2026-12-10 a dark icon gets a light tile on the dark theme and a light one a dark tile on the light theme (`SiteIcon::paint`). Keep this on upstream merges.

Code: `folder_sites.rs` in the model and the engine, `site_icon` in the app's `sender_images.rs`, `folder_row` in `nav.rs`.
