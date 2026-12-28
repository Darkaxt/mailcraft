# Fork: what Windows offers and the phone must too

> The list the [Android client's specification](fork-android-client.md) is checked against
> (requirement C1). Taken from the source of the fork's main at 566deee11. Where each row goes is
> in the last section.

Comparison of user-reachable features in the MailCraft Windows fork against `crates/mobile` and `apps/mailcraft-android`.

Grep verification across `crates/mobile/src` and `apps/mailcraft-android/app/src/main/kotlin` (excluding `*_tests.rs`) returned zero matches for: `origin_color`, `filing`, `for_you`, `ForYou`, `simple_login`, `folder_tag`, `folder_site`, `controld`, `ControlD`, `twin_of`, `local_archive`, `parked`, `writing_style`, `WritingStyle`, `handwriting`, `row_style`, `group_by_sender`, `auto_hide`, `relevance`, `search_folder`, `content_index`, `parallel`, `attachment_scan`, `tracker`, `source_pane`, `send_preview`, `shortcuts`.

---

## 1. Unified Mailbox & Origin Colours (`UNI`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| UNI-1 | View All Accounts combined standard folders (All Inboxes, All Drafts, All Sent Items, All Deleted Items, All Archives) with aggregated unread counts | `crates/ui-egui/src/unified_inbox.rs:59` | engine / ui-egui | **works** (`apps/mailcraft-android/app/src/main/kotlin/work/mailcraft/android/UnifiedFolder.kt:6-29`, `crates/mobile/src/list.rs:154`) | Already present for the 5 standard folders |
| UNI-2 | Unified mailbox root node in folder tree with filing account's custom folder tree merged underneath | `crates/ui-egui/src/unified_inbox.rs:17`, `crates/ui-egui/src/unified_inbox.rs:42-55` | ui-egui | **missing** (grep for `unified_filing` / `UNIFIED_ROOT` in `crates/mobile` and `apps/mailcraft-android`: 0 matches) | Bridge call for filing-account tree + drawer tree UI |
| UNI-3 | Choose which account supplies the unified filing tree (`unified_filing_account`) via root context menu | `crates/ui-egui/src/unified_inbox.rs:66`, `crates/ui-egui/src/unified_inbox.rs:94`, `crates/ui-egui/src/lib.rs:1425` | ui-egui | **missing** (0 matches in `crates/mobile` / `apps/mailcraft-android`) | Setting + picker UI + sync of settings |
| UNI-4 | Per-account origin colour stripe on rows in combined views; mail filed into another account keeps its origin's colour | `crates/model/src/mailbox.rs:668`, `crates/ui-egui/src/mail_view.rs:1742-1744` | model / ui-egui | **data only**: a stripe is drawn, in the colour of the account the mail is in now (`crates/mobile/src/queries.rs:130`, `apps/mailcraft-android/app/src/main/kotlin/work/mailcraft/android/MailListScreen.kt:190`) | Origin account and alias on the row's record |
| UNI-5 | Per-alias origin colour (`alias_row_colors`) and custom colour picker for accounts/aliases | `crates/model/src/mailbox.rs:671`, `crates/ui-egui/src/unified_inbox.rs:194` | model / ui-egui | **missing** (grep for `origin_color` / `alias_row_colors`: 0 matches) | Bridge exposure of `alias_row_colors` + colour picker screen + sync of settings |
| UNI-6 | Choose origin colour display mode (`Stripe` vs `FullRow` tint with 4.5:1 contrast clamping) via dropdown or root menu | `crates/ui-egui/src/unified_inbox.rs:23-30`, `crates/ui-egui/src/unified_inbox.rs:103`, `crates/ui-egui/src/unified_inbox.rs:175`, `crates/ui-egui/src/lib.rs:1437` | ui-egui | **missing** (only fixed `StripeWidth = 3.dp` in `RowAccount.kt:28`) | Local UI setting + full-row tint painter in `MailRowView.kt` |

---

## 2. Sender Filing (`FIL`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| FIL-1 | File selected messages from a sender into a destination folder and optionally create/update a sender rule in one step | `crates/engine/src/cmd/filing.rs:11`, `crates/ui-egui/src/filing.rs:10` | engine / ui-egui | **missing** (grep for `filing`: 0 matches in `crates/mobile` / `apps/mailcraft-android`) | Bridge call to `filing` commands + filing sheet/dialog |
| FIL-2 | Filing form showing affected folders across accounts and rule split/exclusion preview | `crates/engine/src/cmd/filing.rs:302-318`, `crates/ui-egui/src/filing.rs:70` | engine / ui-egui | **missing** (0 matches) | Bridge call + Compose modal dialog |
| FIL-3 | Unfiled-view detection (messages still in an account's Inbox itself, not a subfolder) | `crates/engine/src/cmd/filing.rs:48-54` | engine | **missing** (0 matches) | Bridge call if unfiled filter is exposed |

---

## 3. For You (`FY`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| FY-1 | "For you" priority section at top of message list (stacked above or side-by-side on wide windows) with resizable divider and `Show all` / `Show fewer` toggle | `crates/engine/src/for_you.rs:1`, `crates/ui-egui/src/for_you_view.rs:34-82`, `crates/ui-egui/src/mail_view/for_you_panel.rs:40-77` | engine / ui-egui | **missing** (grep for `for_you` / `ForYou`: 0 matches in `crates/mobile` / `apps/mailcraft-android`) | Bridge call for For you rows + adaptive list section (stacked on cover, side-by-side on inner screen) |
| FY-2 | `File › For you` settings page: where For you shows, qualifying tiers (people you reply to, lookback window/count, cap, age limit), and per-folder bring-back list | `crates/engine/src/cmd/for_you.rs:1`, `crates/engine/src/session.rs:1533`, `crates/ui-egui/src/for_you_view.rs:101` | engine / ui-egui | **missing** (0 matches) | Bridge calls for `forYou` prefs + Compose settings screen + sync of settings |
| FY-3 | Leave-out list (exclude specific sender addresses or domains and their subdomains from For you) | `crates/engine/src/for_you.rs:99` | engine / ui-egui | **missing** (0 matches) | Bridge call + list editor in For you settings + sync of settings |
| FY-4 | Link history tracking for For you ranking and `Clear link history` action with confirmation | `crates/ui-egui/src/for_you_view.rs:20-24`, `crates/ui-egui/src/for_you_view.rs:101` | engine / ui-egui | **missing** (0 matches) | Bridge call to record/clear link history + confirmation dialog |

---

## 4. SimpleLogin & Alias Folders (`SL`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| SL-1 | Detect SimpleLogin relay headers and extract real sender identity and alias | `crates/model/src/simple_login.rs:25`, `crates/model/src/simple_login.rs:78`, `crates/model/src/simple_login.rs:118` | model | **missing** (grep for `simple_login`: 0 matches in `crates/mobile` / `apps/mailcraft-android`) | Bridge exposure of parsed `Identity` on message records |
| SL-2 | Alias inventory per account and alias folders in navigation | `crates/engine/src/aliases.rs:15-31`, `crates/engine/src/aliases.rs:104`, `crates/engine/src/cmd/aliases.rs:10` | engine | **missing** (only unrelated keystore/calendar `alias` matches in Android) | Bridge calls for alias inventory/commands + drawer section |

---

## 5. Folder Tags & `tag:` / `folder:` Search (`TAG`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| TAG-1 | Set or clear a folder's local tag (emoji or short word up to 16 chars) via `folder.tag`; inherited by child folders without their own tag | `crates/model/src/mailbox.rs:131`, `crates/engine/src/cmd/folder.rs:38` | model / engine | **missing** (grep for `folder_tag`: 0 matches; `tags` only matches `Languages.kt`) | Bridge call for `folder.tag` + folder menu/dialog + sync of settings |
| TAG-2 | Display folder tag before folder name in folder tree and on message rows in combined views | `crates/engine/src/cmd/folder.rs:38`, `crates/ui-egui/src/mail_view.rs:1285-1296` | ui-egui | **missing** (0 matches) | Expose `tag` on `FolderItem` and `MessageRow` records + render in drawer and row |
| TAG-3 | Search by `tag:` / `-tag:` and `folder:` / `-folder:` tokens with autocomplete suggestions | `crates/model/src/search.rs:560`, `crates/model/src/search.rs:1552`, `crates/engine/src/cmd/view.rs:474` | model / engine | **data only** (engine search parser in `crates/model/src/search.rs` is linked, but no UI sets folder tags or offers `tag:`/`folder:` suggestions in `crates/mobile`) | Bridge suggestion endpoint + search bar chips/autocomplete |

---

## 6. Folder Site Icons (`ICO`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| ICO-1 | Infer a folder's dominant sender site (min 3 messages, 90% share) and map to a site icon (`site:` key) | `crates/model/src/folder_sites.rs:23-62`, `crates/engine/src/folder_sites.rs:21-41` | model / engine | **missing** (grep for `folder_site`: 0 matches in `crates/mobile` / `apps/mailcraft-android`) | Bridge call returning folder site icons |
| ICO-2 | Show site icons on folders in the folder tree and on message rows (Normal and Folder & subject styles) | `crates/ui-egui/src/mail_view/fork_rows.rs:116`, `crates/ui-egui/src/mail_view/fork_rows.rs:207` | ui-egui | **missing** (0 matches) | Fetch/cache site icon bitmaps in Android + render in `AppDrawer.kt` and `MailRowView.kt` |

---

## 7. ControlD Labels (`CD`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| CD-1 | Query ControlD DNS resolvers (Malware, Ads, Social, Adult) and Dragonfly domain classification with local cache (`controld.json`) | `crates/model/src/controld.rs:29-70`, `crates/model/src/controld.rs:234-360`, `apps/mailcraft/src/controld.rs:24-102` | model / app | **missing** (grep for `controld` / `ControlD`: 0 matches) | Move lookup/cache worker from `apps/mailcraft` to a shared crate + bridge calls |
| CD-2 | Show ControlD verdict badge on message list rows and per-link security icons/tooltips in reading pane | `crates/ui-egui/src/controld.rs:241`, `crates/ui-egui/src/controld.rs:302`, `crates/ui-egui/src/controld.rs:409-426` | ui-egui | **missing** (0 matches) | Bridge verdict stream + row badge and link icon UI |
| CD-3 | Enable/disable ControlD lookups in Options (`ui.controld`) | `crates/ui-egui/src/controld.rs:475`, `crates/ui-egui/src/lib.rs:1499` | ui-egui | **missing** (0 matches) | Settings toggle + sync of settings |

---

## 8. Translate (`TR`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| TR-1 | Detect message language and offer one-click offline translation bar in reading pane using local Bergamot/translation packs | `crates/ui-egui/src/translate.rs:233`, `crates/ui-egui/src/translate.rs:308`, `crates/ui-egui/src/translate.rs:417`, `apps/mailcraft/src/translate.rs:98-177` | ui-egui / app | **missing** (grep for `translate` in Android only hits unrelated coordinate/scroll translation) | Move language detection + pack manager to shared crate (or use Android ML Kit / offline packs) + reader banner UI |
| TR-2 | Configure target language (`translate_to`) and languages already read (`translate_read`) in Options | `crates/ui-egui/src/translate.rs:466`, `crates/ui-egui/src/lib.rs:1501-1503` | ui-egui | **missing** (0 matches) | Settings screen + sync of settings |
| TR-3 | See the downloaded language packs and remove them | `apps/mailcraft/src/translate.rs:98-177` | app | **missing** | Settings screen |

---

## 9. Local Archive & Parking (`ARC`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| ARC-1 | Configure per-account automatic local archiving after N years (`archive_after`) and run archive moves into twin local folders (`twin_of`) | `crates/model/src/mailbox.rs:180`, `crates/model/src/mailbox.rs:738`, `crates/engine/src/cmd/archive.rs:28-172`, `crates/ui-egui/src/archive.rs:74` | model / engine / ui-egui | **missing** (grep for `twin_of` / `local_archive`: 0 matches) | The setting is shown and changed on the phone and carried out by Windows alone; archived mail listed from what Windows shares (C4) |
| ARC-2 | Pack (park) unused Local archive messages in compressed form after 15 min idle while preserving folder counts, thawing automatically on access | `crates/model/src/parked.rs:18-135`, `crates/model/src/mailbox.rs:2066`, `crates/engine/src/parking.rs:28-332` | model / engine | **missing** (grep for `parked`: 0 matches in `crates/mobile` / `apps/mailcraft-android`) | Nothing is packed on the phone; its list never unpacks the archive on Windows (C4) |

---

## 10. Writing Styles, Letter & Handwriting (`STY`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| STY-1 | Built-in `Letter` and custom TOML writing styles (greeting, closing, sheet layout, auto-filled recipient first name) | `crates/model/src/writing_style.rs:18-166`, `crates/engine/src/cmd/writing_style.rs:18`, `crates/engine/src/cmd/compose_style.rs:24-173` | model / engine | **missing** (grep for `writing_style` / `WritingStyle`: 0 matches) | Bridge calls for style list/apply + composer style menu |
| STY-2 | Per-account default writing style and closing (`AccountWriting`) in account setup | `crates/model/src/mailbox.rs:708`, `crates/model/src/writing_style.rs:300`, `crates/ui-egui/src/account_setup/writing.rs:1` | model / ui-egui | **missing** (0 matches) | Bridge call + account settings UI + sync of settings |
| STY-3 | Hand-drawn signature image rendered from a script font (`Segoe Script`, `Ink Free`, `Gabriola`) | `crates/model/src/writing_style.rs:20`, `crates/ui-egui/src/handwriting.rs:24-152` | model / ui-egui | **missing** (grep for `handwriting`: 0 matches) | Move font rasterizer or use Android Canvas font rendering + bridge call |

---

## 11. Selective Desktop Alerts (`ALR`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| ALR-1 | Restrict new-mail alerts to only For you mail (`alert_for_you`) or messages containing chosen keywords (`alert_words`, default `"code, verification"`), while always firing rule alerts | `crates/ui-egui/src/lib.rs:1533-1540`, `crates/ui-egui/src/alerts.rs:575-598`, `crates/ui-egui/src/alerts.rs:639-644` | ui-egui | **missing** (`crates/mobile/src/fetch.rs` and `sync.rs` fire upstream rule alerts only; no `alert_for_you` or `alert_words` filter) | Move alert filter predicate to engine + bridge settings + notification settings UI |

---

## 12. Message Row Styles, Pinning, Grouping & Reading Pane (`ROW`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| ROW-1 | Choose message row style (`view.rowStyle`: `compact`, `normal`, `extended`, `folder`) | `crates/engine/src/cmd/view.rs:102-104`, `crates/engine/src/cmd/view.rs:821`, `crates/ui-egui/src/mail_view.rs:358`, `crates/ui-egui/src/mail_view/fork_rows.rs:4` | engine / ui-egui | **missing** (grep for `row_style`: 0 matches) | Bridge pref + row layout variants in `MailRowView.kt` |
| ROW-2 | Group message list by sender (`view.senderGroups`) | `crates/engine/src/cmd/view.rs:87`, `crates/engine/src/cmd/view.rs:547` | engine / ui-egui | **missing** (grep for `group_by_sender` / `sender_groups`: 0 matches) | Bridge toggle + group headers in `MailListScreen.kt` |
| ROW-3 | Pin/unpin message directly from row quick-action button (`mail.pin`), keeping pinned messages at top | `crates/ui-egui/src/mail_view.rs:1689-1710`, `crates/ui-egui/src/mail_view.rs:1915-1917` | engine / ui-egui | **data only** (`crates/mobile/src/records.rs:62` and `crates/mobile/src/queries.rs:144` expose `pinned: bool`, but no pin action in `MailRowView.kt` or `RowActionsSheet.kt`) | Bridge `mail.pin` command + pin icon/action on row and action sheet |
| ROW-4 | Auto-hide reading pane when no message is selected (`view.paneAutoHide`) | `crates/engine/src/cmd/view.rs:105`, `crates/engine/src/cmd/view.rs:846`, `crates/engine/src/session.rs:1541`, `crates/ui-egui/src/mail_view.rs:239-252` | engine / ui-egui | **works** (`hideEmptyPane` in `apps/mailcraft-android/app/src/main/kotlin/work/mailcraft/android/ReadingPrefs.kt`; on by default on the phone, a switch in Settings) | Nothing |
| ROW-5 | Choose a light or dark page for messages, and for one message alone | `crates/ui-egui/src/reading/appearance.rs:17-134`, `crates/ui-egui/src/lib.rs:1326` | ui-egui | **works** (`apps/mailcraft-android/app/src/main/kotlin/work/mailcraft/android/ReadingPrefs.kt:11`, `apps/mailcraft-android/app/src/main/kotlin/work/mailcraft/android/ReadingScreen.kt:92`) | Compare the choices one by one |
| ROW-6 | Tracking pixel / tracker image scanner and indicator in reading pane | `crates/ui-egui/src/reading/trackers.rs:42-291` | ui-egui | **missing** (grep for `tracker`: 0 matches) | Move tracker detector to shared crate (`crates/model` or `crates/html`) + reader badge |
| ROW-7 | Open a message's menu without selecting, loading or marking it read, and without touching a draft | `crates/ui-egui/src/menu_hold.rs:1` | ui-egui | **missing** as a checked behaviour (a long press opens the menu) | Test, and a fix where it differs |

---

## 13. Search, Content Index & Search Folders (`SRCH`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| SRCH-1 | Sort search results by relevance (`view.sort` with `by: "relevance"`), displaying relevance score and matched fields on rows | `crates/engine/src/cmd/view.rs:61`, `crates/ui-egui/src/search_options.rs:85`, `crates/ui-egui/src/search_options.rs:189-213`, `crates/ui-egui/src/mail_view/fork_rows.rs:40` | engine / ui-egui | **missing** (grep for `relevance`: 0 matches) | Bridge sort option + relevance score/match line in `MailRowView.kt` |
| SRCH-2 | Narrow search to specific fields (`Subject`, `People`, `Body`, `Attachments`) via search options | `crates/ui-egui/src/search_options.rs:19-64`, `crates/ui-egui/src/search_options.rs:160-182` | engine / ui-egui | **missing** (0 matches) | Bridge query params + filter chips in search bar |
| SRCH-3 | Full-text content search index (sidecar DB) with instant hits, index status pane, and pause/resume indexing | `crates/engine/src/content_index/mod.rs:1`, `crates/engine/src/cmd/search_index.rs:15`, `crates/ui-egui/src/search_index_ui.rs:12-105`, `crates/ui-egui/src/mailbox_encryption.rs:315` | engine / ui-egui | **missing** (grep for `content_index`: 0 matches) | Bridge status/pause calls + background indexing policy for battery/storage |
| SRCH-4 | Saved Search Folders (`search_folders`) in navigation tree with create/edit form | `crates/model/src/mailbox.rs:1864`, `crates/engine/src/cmd/search_folders.rs:10`, `crates/ui-egui/src/search_folders.rs:16-100` | model / engine / ui-egui | **missing** (grep for `search_folder`: 0 matches) | Bridge CRUD calls + drawer section + editor screen + sync of settings |
| SRCH-5 | Search with case, whole words or a pattern | `crates/ui-egui/src/search_options.rs:1`, `crates/model/src/rule_text.rs:1` | model / ui-egui | **missing** | Bridge parameters + options in the search bar |
| SRCH-6 | See what a search could not cover, where a hit was found, and its details | `crates/engine/src/content_index/evidence.rs:1`, `crates/ui-egui/src/search_index_ui.rs:1` | engine / ui-egui | **missing** | Bridge call + line under the results |

---

## 14. Parallel Send/Receive (`SYN`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| SYN-1 | Sync up to three accounts concurrently (`parallelSync` pref in `file.prefs`) | `crates/engine/src/session.rs:1435`, `crates/engine/src/cmd/file.rs:53`, `crates/engine/src/cmd/file.rs:821` | engine / ui-egui | **missing** (grep for `parallel`: 0 matches in `crates/mobile` / `apps/mailcraft-android`) | Concurrent sync runner in `crates/mobile/src/sync.rs` + settings toggle |

---

## 15. Mailbox Encryption in the Fork (`ENC`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| ENC-1 | Encrypt mailbox database, content search index, attachment scans, and compressed content with AES cipher | `crates/ui-egui/src/mailbox_encryption.rs:304-356`, `docs/superpowers/specs/2026-12-25-mailbox-encryption-fork-design.md:1` | engine / ui-egui | **missing** (`crates/mobile/src/keep.rs:97-100` explicitly logs that an encrypted mailbox has no key on phone) | Android Keystore key wrapping + pass-through to `crates/mobile/src/keep.rs` |

---

## 16. Local Rules Enhancements (`RUL`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| RUL-1 | Detect and inspect rule conflicts (`rules_conflicts`), merge rules (`rules_merge`), and edit advanced rule conditions | `crates/engine/src/cmd/rules_conflicts.rs:75`, `crates/engine/src/cmd/rules_merge.rs:1`, `crates/ui-egui/src/forms/rules/advanced.rs:1` | model / engine / ui-egui | **missing** (no rules management screens in `apps/mailcraft-android`) | Bridge calls + rules management screens |
| RUL-2 | Preview what a rule would touch, and run it now | `docs/local-rules.md` (Preview; manual execution) | engine / ui-egui | **missing** | Bridge calls + rule screen |

---

## 17. Other Fork Features (`OTH`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| OTH-1 | Incremental mailbox backup and restore (`backup.json`, 7 kept states) | `crates/engine/src/backup.rs:46-157`, `crates/engine/src/backup.rs:427`, `crates/ui-egui/src/backup.rs:118-169` | engine / ui-egui | **missing** (Android `backup` matches are only Android OS backup exclusion flags) | Bridge calls + SAF folder picker + backup settings screen |
| OTH-2 | Scan attachments with Microsoft Defender before saving/opening, caching clean hashes for 7 days | `apps/mailcraft/src/attachment_scan.rs:48-91`, `crates/ui-egui/src/attachment_scan.rs:33-105` | ui-egui / app | **missing** (grep for `attachment_scan`: 0 matches) | Windows-only (Microsoft Defender CLI); see list (b) |
| OTH-3 | Live directory (GAL/Microsoft Graph) recipient search while typing in composer | `apps/mailcraft/src/directory_job.rs:29`, `crates/ui-egui/src/directory_search.rs:131-394` | model / ui-egui / app | **missing** (Android `directory` matches are local filesystem dirs only) | Move directory job to shared crate + bridge call + composer autocomplete |
| OTH-4 | Syntax-highlighted raw message source pane and source export | `crates/engine/src/source_exports.rs:1`, `crates/ui-egui/src/source_pane.rs:222-356` | engine / ui-egui | **missing** (grep for `source_pane`: 0 matches) | Bridge call + source viewer screen |
| OTH-5 | Send preview confirmation window before sending | `crates/ui-egui/src/send_preview.rs:38-161` | ui-egui | **missing** (grep for `send_preview`: 0 matches) | Compose confirmation dialog in Android |
| OTH-6 | See the keyboard shortcuts and give commands keys of the owner's own (for a keyboard on the phone) | `crates/ui-egui/src/shortcuts_page.rs:88` | ui-egui | **missing** (grep for `shortcuts`: 0 matches) | Keys for commands from an attached keyboard, a page to see and change them |
| OTH-7 | Updates window with parsed release changelog (`newer_than`) and MSI self-update | `crates/ui-egui/src/updates.rs:747`, `crates/ui-egui/src/update_changelog.rs:20`, `apps/mailcraft/src/self_update.rs:1` | ui-egui / app | **missing** (Android `update` matches are UI state updates, not app updater) | Windows-only MSI updater; Android uses Play Store or APK updater |
| OTH-8 | Custom frameless window chrome and caption buttons | `crates/ui-egui/src/window_chrome.rs:9-126`, `apps/mailcraft/src/window_caption.rs:1` | ui-egui / app | **missing** (not applicable to Android) | Windows-only; see list (b) |
| OTH-9 | Headless mode and MCP agent owner-question dialog | `apps/mailcraft/src/headless.rs:1`, `apps/mailcraft/src/owner_question.rs:1` | app | **missing** (desktop MCP host feature) | Desktop-only; see list (b) |
| OTH-10 | Built-in emoji picker with tabs and search | `crates/ui-egui/src/emoji_index.rs:15-84` | ui-egui | **missing** (Android uses system IME emoji keyboard) | Not needed on Android (system keyboard provides emoji) |
| OTH-11 | Remembered previously opened shared mailboxes (`shared_before`) | `crates/model/src/mailbox.rs:775`, `crates/ui-egui/src/shared_before.rs:1` | model / ui-egui | **missing** (0 matches in Android) | Bridge exposure + shared mailbox picker |

---

## 18. Folders, previews and accounts (`FLD`)

| ID | What the user can do, set or see on Windows | Where (file:line) | Logic lives in | Android today: works / data only / missing (file:line evidence) | Needs to get it |
|---|---|---|---|---|---|
| FLD-1 | Recent folders in the folder tree, and clearing them | `crates/engine/src/cmd/folder.rs:64-83` | engine | **missing** (no recent folders in the app's drawer) | Bridge call + drawer section |
| FLD-2 | Rename, move or delete a folder, done on the account's server too | `crates/engine/src/cmd/imap_folders.rs:1`, `crates/net/src/imap_folders.rs:1` | engine / net | **missing** (no folder commands in the app) | Folder menu in the drawer |
| FLD-3 | The folder pane's tabs with names of the owner's own | `crates/ui-egui/src/lib.rs` (`folder_tabs`, `tab_names`) | ui-egui | **missing** | Setting + drawer |
| FLD-4 | Favourites that open to show the folders under them | `crates/ui-egui/src/lib.rs` (`open_favorites`) | ui-egui | **missing** (the flag is there, the Favourites are not shown) | Drawer section |
| FLD-5 | Folder icons on or off | `crates/ui-egui/src/lib.rs` (`folder_icons`) | ui-egui | **missing** | Setting |
| FLD-6 | Look at an attached document page by page without opening another program | `crates/engine/src/attachment_pages.rs:1` | engine + Craft content runtime | **missing** (pictures only: `apps/mailcraft-android/app/src/main/kotlin/work/mailcraft/android/AttachmentController.kt:73`) | Viewer; Android draws PDF pages itself, Office files need the runtime |
| FLD-7 | Find mail by the text inside its attachments, scans included | `crates/engine/src/content_index/documents.rs:1`, `crates/craft-content/src/ocr.rs:1` | engine + Craft content runtime | **missing** | Runtime for Android, or results from Windows |
| FLD-8 | An account whose sign-in has run out says so until it is signed in again | `crates/ui-egui/src/sign_in_notice.rs:1` | ui-egui | **data only** (`apps/mailcraft-android/app/src/main/kotlin/work/mailcraft/android/AccountScreens.kt:217`: in the account's own page) | Notification + line over the list |
| FLD-9 | Calendar reminder pop-ups on or off | `crates/ui-egui/src/lib.rs` (`show_calendar_reminder_popups`) | ui-egui | **missing** as a setting (reminders are raised) | Setting |
| FLD-10 | Choose which accounts keep their to-dos in step | `crates/ui-egui/src/lib.rs` (`todo_sync_accounts`) | ui-egui | **missing** as a setting | Setting |

---

## (a) Settings Stored in the Local Mailbox / Desktop State Only

These settings live only in the local Windows mailbox file or desktop `UiState` / sidecar files, so an Android device cannot know them unless a settings-sync mechanism is added:

1. **Folder tags** — `Folder.tag` in `crates/model/src/mailbox.rs:131`.
2. **Account & alias origin colours** — `Account.row_color` and `Account.alias_row_colors` in `crates/model/src/mailbox.rs:668-671`.
3. **Origin colour display mode & unified filing account** — `UiState.origin_colors` (`crates/ui-egui/src/lib.rs:1437`) and `UiState.unified_filing_account` (`crates/ui-egui/src/lib.rs:1425`).
4. **For you preferences, tier thresholds, folder bring-back list, and leave-out list** — `Prefs.for_you` (`crates/engine/src/session.rs:1533`) and `UiState.for_you_height` / `for_you_share` (`crates/ui-egui/src/lib.rs:1403-1406`).
5. **Local archive schedule & twin folder links** — `Account.archive_after` (`crates/model/src/mailbox.rs:738`) and `Folder.twin_of` (`crates/model/src/mailbox.rs:180`).
6. **Per-account writing style & closing** — `Account.writing` (`crates/model/src/mailbox.rs:708`) plus custom TOML style files on disk.
7. **ControlD enabled toggle & local verdict cache** — `UiState.controld` (`crates/ui-egui/src/lib.rs:1499`) and `controld.json` (`apps/mailcraft/src/controld.rs:24`).
8. **Translate target & known languages** — `UiState.translate_to` and `UiState.translate_read` (`crates/ui-egui/src/lib.rs:1501-1503`).
9. **Selective desktop alert filter & keywords** — `UiState.alert_selective`, `UiState.alert_for_you`, `UiState.alert_words` (`crates/ui-egui/src/lib.rs:1535-1540`).
10. **Message row style, group by sender, reading pane auto-hide, parallel sync** — `Prefs` in `crates/engine/src/session.rs:1435` and `crates/engine/src/session.rs:1541`.
11. **Saved search folders** — `Mailbox.search_folders` (`crates/model/src/mailbox.rs:1864`).
12. **Remembered shared mailboxes** — `Account.shared_before` (`crates/model/src/mailbox.rs:775`).
13. **Per-message reading theme** — `UiState.message_theme` (`crates/ui-egui/src/lib.rs:1326`).

---

## (b) Windows-Only by Nature

1. **MSI self-update & Updates changelog window** (`apps/mailcraft/src/self_update.rs`, `crates/ui-egui/src/updates.rs`, `crates/ui-egui/src/update_changelog.rs`) — Windows Installer (`.msi`) packaging and desktop update flow; Android distributes via Play Store or APK.
2. **Microsoft Defender attachment scanning** (`apps/mailcraft/src/attachment_scan.rs`) — Invokes Windows-specific `MpCmdRun.exe` / Microsoft Defender CLI.
3. **Custom frameless window chrome & caption buttons** (`crates/ui-egui/src/window_chrome.rs`, `apps/mailcraft/src/window_caption.rs`) — Win32 titlebar/caption hit-testing and maximize/minimize/close controls.
4. **Headless mode & desktop MCP agent owner-question dialog** (`apps/mailcraft/src/headless.rs`, `apps/mailcraft/src/owner_question.rs`) — Local desktop control server and agent approval modal.
5. **Built-in emoji picker** (`crates/ui-egui/src/emoji_index.rs`) — Needed on desktop egui; Android's system IME provides emoji input natively.

---

## Where each row goes

| Stage of the plan | Rows |
|---|---|
| 3 The Fold7's screens | ROW-4 |
| 4 Mail the moment it arrives | FLD-8 |
| 5 One set-up for both | every setting under (a), without the caches named there, and the rules themselves (`crates/model/src/mailbox.rs:1861`); the shared decisions of CD-1, TR-1, ALR-1, ROW-6, OTH-3 |
| 6 Our mailbox on the phone | UNI-1 to UNI-6, FIL-1 to FIL-3, SL-1, SL-2, TAG-1, TAG-2, ICO-1, ICO-2, ARC-1, ARC-2, ROW-1 to ROW-3, ROW-5, ROW-7, FLD-1 to FLD-5 |
| 7 For you and alerts | FY-1 to FY-4, ALR-1, FLD-9 |
| 8 Search and attachments | TAG-3, SRCH-1 to SRCH-6, FLD-6, FLD-7 |
| 9 Reading and writing | CD-1 to CD-3, TR-1 to TR-3, ROW-6, STY-1 to STY-3, OTH-3 to OTH-5 |
| 10 Rules and the rest | RUL-1, RUL-2, SYN-1, ENC-1, OTH-1, OTH-6, OTH-11, FLD-10 |
| 11 Released with Windows | OTH-7 (the phone's own update notice and what changed) |

Left out, because something better for the same job is already on the phone:

| Row | In its place |
|---|---|
| OTH-10 emoji picker | the phone's keyboard: the system's emoji with search and recents, in every field |
| OTH-8 window buttons | Android's own navigation, split screen and pop-up windows |

Exceptions, named in requirement C1:

| Row | On the phone |
|---|---|
| OTH-2 Defender scan | Defender's scanner is a Windows program. The engine's verdict and questions before opening apply (`apps/mailcraft-android/app/src/main/kotlin/work/mailcraft/android/AttachmentController.kt:132-144`); nothing says that opening a file in another app scanned it |
| OTH-9 agents' control | kept to the Windows program by choice; agents can't reach what only the phone holds |
