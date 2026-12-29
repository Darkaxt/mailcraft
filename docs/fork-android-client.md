# Fork: our own Android mail client

> Specification and staged plan. Status is kept in the GitHub milestone "Android client" and its
> stage issues, never here. The feature list it is checked against is
> [fork-android-inventory.md](fork-android-inventory.md).

## The request

The owner's words:

- 2026-11-23: "I think that we should consider our own take, decide between using as reference
  Mailcraft or FairEmail (https://github.com/m66b/fairemail) and from there we can work out all our
  customizations. I find that FairEmail is likely more mature but it also feels a bit bloated."
- 2026-11-23: "When designing the email client, lets try to make go use of the 4:3 Z fold 7 screen"
- 2026-12-27: "Yeah, we already had a plan. You may recollect it, analyze and suggest any improvments
  and start working on it"

"All our customizations" is the measure: what the fork does on Windows, the phone does too, unless
the inventory names a better feature already in place on the phone.

### What the owner asks of the whole product

These hold for every feature, on the phone as on Windows. Every new design is checked against all of
them, not only against the request that started it, and every audit gets them.

| Date | His words | What follows for the phone |
|---|---|---|
| 2026-11-11 | "something better integrated like a `Unified mailbox` tree root entry on top of the others" | all accounts in one mailbox, each account to be told apart |
| 2026-11-14 | "I would like it to be automatic. As a way to clean the Inbox" | mail is filed without being asked for |
| 2026-11-16 | "Still with the same unified folder design." | a new kind of mail or storage joins the same folders |
| 2026-11-17 | "the program cannot just change the path on its own. If the backup cannot happen, it should raise a warning (like the logged out accounts), not just decide where to dump everything" | what fails is said; nothing is redirected in silence |
| 2026-11-17 | "could we reorganize the toolbar based on the context of the element being inspected?" | the buttons fit what is open |
| 2026-11-17 | "That seems a very custom integration, not something escalable" | settings and features work for every account alike |
| 2026-11-19 | "just don't be aggresive" | an update shows a dot; installing is his tap |
| 2026-11-26 | "what I seek is to priorize what I should look at" | what matters comes first, over date and noise |
| 2026-11-26 | "the preview panel should just auto-hide when nothing is selected" | no empty panes |
| 2026-11-27 | "I don't want the new emails buried. I want the 2 lists at once" | For you never hides the mail list |
| 2026-11-27 | "the design is not consistent with the rest of the application at all" | new pages look like the ones in place |
| 2026-11-29 | "Can me make the language support dynamic? Instead of installing a set, just detect the language" | detect and fetch when needed, no set-up first |
| 2026-11-30 | "Why does the searches returns all the results at once instead of returning as soon as something is available?" | results show as they come; asked again on 2026-12-27: "can we not make it ajax like?" |
| 2026-12-25 | "What is the point in syncing upstream if you can just drop upstream features at your consideration?" | an upstream feature arrives working |
| 2026-12-29 | "each new source must be integrated in parity with what is already in place" | a new account type, storage or format gets all that the others have, in the same workflow |
| 2026-12-30 | "I think the app is a bit too green for rc.8, there is no unified views at all no for you or anything resembling the desktop app" | our own mailbox comes before further groundwork, and is recognisably the Windows program's |

Searched: this project's conversation since 2026-11-11, the pilot specification, the designs and the
old status file. The requests of 2026-11-06 and 2026-11-07 (the unified filing view, automatic filing
by sender, dark mail, the HTML source button, sender aliases) are kept there in summary only, not in
his words; the inventory lists those features.

## Base

MailCraft's own app (`apps/mailcraft-android`) over the shared Rust core (`crates/mobile`). Most
customizations live in the shared engine, and Microsoft accounts work through Microsoft Graph as on
Windows. FairEmail would mean writing every one of them again in a second code base. It stays the
reference for what it has proven on Android: mail the moment it arrives without draining the
battery, and careful privacy defaults.

Rejected: a new app from nothing (all of the above, and no reading view or composer), and FairEmail
as the base (as said).

## What the code has today

Checked in the source, on the fork's main and on upstream's main of 2026-12-27:

| | Fork's main | Upstream's main |
|---|---|---|
| Microsoft accounts | yes | yes |
| Gmail, other IMAP accounts | no | with a password (#2804); for Gmail that is an app password |
| Sign in with Google | no | no |
| New mail while closed | about every 15 minutes, and not while the battery is low | the same |
| List beside the message | from 840 dp of width | the same |
| All Accounts views (five folders), swipes, notification buttons, dark mail | yes | yes |
| The fork's own features | see the inventory | none |

What follows from it:

- The Fold7's inner screen reads as 832 × 750 dp at its default zoom (a reading by another developer
  on the same model; to be confirmed on the device), 8 dp short of 840, so the app stays in its phone
  layout when unfolded.
- What was set up on Windows (rules, folder tags, For you choices) is kept in the Windows mailbox, so
  the phone knows none of it. Folder and account numbers there mean something else on the phone.
- The Local archive removes old mail from Microsoft's server for good once it is safe on the
  computer. The phone can't get that mail from the server.
- Mail filed into another account keeps its origin's colour on Windows; the phone shows the colour of the
  account it is in now.
- Android gives a data-sync service six background hours a day. FairEmail holds its connections in a
  `specialUse` service, which has no such limit, and asks to be exempt from battery optimization.

## Requirements

**A. An app of our own**

- **A1** Installs beside upstream's app: its own application id, name shown as MailCraft, its own
  signing key, and a sign-in return address the two apps don't fight over.
- **A2** Every build that reaches a phone is signed with the same key and has a rising version code,
  so an update keeps accounts and mail.
- **A3** The app says when a newer release is there (the blue dot, as on Windows) and hands the
  download to Android's installer; installing is the owner's tap.
- **A4** No Google Play Services or Firebase (upstream's rule, kept).

**B. Accounts and mail**

- **B1** Microsoft, Gmail and other IMAP accounts can be added, sign in again when refused, and
  send, receive, move, flag and delete as on Windows.
- **B2** Gmail signs in on Google's page, if Google allows it for our registration on Android; the
  app password stays as the alternative.
- **B3** Moving mail needs no question. Deleting for good always asks.
- **B4** New mail in an Inbox is on the phone within a minute while it has a connection, also when it
  lies still with the screen off, all night, and after a restart. An account can be set to the timed
  check instead. Which of that mail raises an alert is a separate choice (the inventory's ALR-1).
  Settings shows the last successful check and its delay for each account.
- **B5** Over a day on battery with every account connected, the app's use is measured and shown to
  the owner; the default is what that measurement supports, not a guess.
- **B6** Pictures from the web, link warnings and sender checks keep the fork's Windows defaults.

**C. Our customizations**

- **C1** Every row of the inventory works on the phone, or names the better feature already there. Two
  exceptions: the Microsoft Defender scan, which is Windows' own program (the engine's verdict and its
  questions stay, and the app never says that opening a file elsewhere scanned it), and control by
  agents, which stays a feature of the Windows program by choice.
- **C2** What was set up on Windows comes to the phone without typing it again, and later changes on
  either side reach the other. Accounts and folders are matched by what their servers call them, never
  by local numbers. Passwords, sign-ins, paths and caches never travel. A change that can't be matched or
  that both sides made is shown, not guessed.
- **C3** Windows alone files new mail by itself. The phone edits the rules and files by hand. Neither
  ever yields two copies, a lost message or one moved back and forth. With the computer off, new mail waits in
  the Inbox, and the phone says so where the rules are.
- **C4** Mail in the Local archive is listed on the phone in its folder, marked as archived and
  counted once. Its content opens on request from what Windows shares; when that isn't
  there yet the phone says it is kept on the computer. Listing never unpacks the archive, and the phone never
  removes anything because of it.
- **C5** Rules and decisions that both programs need exist once, in shared Rust; what talks to the
  system stays with each program.

**D. The Fold7's screens**

- **D1** Unfolded and sideways: folder tree, list and message side by side. Unfolded and upright:
  list and message, the tree as a drawer.
- **D2** Cover screen: one pane at a time.
- **D3** Folding, unfolding and turning keep the open message, the selection, the scroll position, a
  half-written reply with its attachments and the search, and load nothing again. A fold during
  sending or attaching sends one message, once; when it isn't certain that a message went, it is held
  and said so, never sent again by itself.
- **D4** Half folded like a laptop (hinge across): message above, list or reply below. Half folded like a
  book (hinge upright): list left, message right. Nothing lies across the hinge.
- **D5** Decided by the window's size and the fold Android reports, never by a model name; split
  screen, large text, the keyboard and Samsung's zoom steps work, and too narrow a window falls back
  from three panes to two to one.

## Stages

**Order of work since 2026-12-30: 1, 3, 2, 6, 7, 4, 5, 8, 9, 10, 11.** The stages keep their numbers. The
unified mailbox and For you come first after the accounts, because they are what makes this app ours.
Until stage 5 they keep their settings on the phone, in the shared Rust record stage 5 then carries
between both programs, so nothing is set up twice in code. What truly needs Windows' data waits for stage 5.

A test build is not a release candidate before stage 11: from the next merge of main on, test builds
carry the plain number of our version scheme, without "rc".

One active stage at a time. Fork changes live in files of their own where possible, so that merging
upstream, which changes this app nearly every day, stays cheap.

### 1. Our own app, built by CI
A1, A2, A4. Upstream's app claims the return address `work.mailcraft.android://oauth2redirect`; with
both apps installed Android would ask which one to open. The fork gets a return of its own that the
provider supports, the same in the manifest, the Kotlin code, the Rust core and the test stand-in.
*Evidence:* the CI run (build, lint, screenshots, end-to-end test); id, rising version codes and the
same certificate read from two signed APKs, the second installed over the first with its data kept; the
sign-in started from each app in turn, cancelled once, and once with the app closed in between.

### 2. The accounts work, and three probes
B1, B2, B3, B6. Takes upstream's IMAP accounts (#2804) in through the normal upstream sync, then adds
Sign in with Google. Google's documentation calls the loopback return deprecated for mobile apps and custom
return addresses unsupported on Android. So first: is there a way Google supports without Play
Services, with the mail permission and a renewal that lasts? If not, the app password is the way for Gmail, for
receiving and sending.
*Evidence:* the end-to-end test for both kinds, each operation of B1, one account refused while the
others go on; moving with no question and deleting for good with one, also in bulk and from a
notification; which pictures are asked for, against Windows.

Three probes run here, because later stages rest on them:

- **Instant mail.** A `specialUse` service holding IMAP IDLE for Google, and for Microsoft an IMAP connection
  with a permission of its own, used only as a wake-up; Graph stays what brings the mail. Watched through
  forced sleep, more than six hours, a restart, a change of network and Samsung's restrictions.
- **Shared set-up.** A versioned file in a synced folder the owner already uses, opened through Android's document
  access, against an encrypted and signed record in one of his own accounts. Which one really carries
  changes both ways without a tap?
- **Runtimes.** The Office, scan-text and translation runtimes on the phone's processor, with one small file each.

### 3. The Fold7's screens
D1–D5, ROW-4. *Evidence:* screenshot tests at the cover size, 832 × 750, 750 × 832, both half-folded
postures, two zoom steps, large text, with the keyboard, and split screen; tests that fold with a reply
half written, an attachment on its way, a message being sent and a search running, counting what
the stand-in was asked for and sent; then the real device.

### 4. Mail the moment it arrives
B4, B5, FLD-8, by the way the probe proved. *Evidence:* delays and missed mail measured over
comparable days, timed against instant, with the battery used; a notice that says how to exempt the
app when the system held it back. If a kind of account can't do it, that account is called timed, with
its delay, and B4 stays open for it.

**From here the app is ready for daily use**: our mailbox is there (stages 6 and 7) and mail arrives at once.

### 5. One set-up for both
C2, C3, C4, C5, ARC-1, ARC-2. *Evidence:* two mailboxes with their accounts added in opposite order; the same setting changed on
both; a folder renamed and one deleted; a week offline, then no late notices and nothing brought
back; a stop between copy and delete; a new phone lists mail archived long ago; an old list from Windows
removes nothing; Windows' whole test suite.

### 6. Our mailbox on the phone
The inventory rows of this stage. It starts with the design: the Windows program's mail window and its folder
tree beside the phone's, at the cover size, unfolded and half folded, saying for each part where it is on the
phone; that and the rows go to an approach audit before any page is built. In this order: the
Unified mailbox root with the filing account's folders under it (UNI-1 to UNI-3), the colours of
origin (UNI-4 to UNI-6), the row styles, folder tags and site icons, then filing by hand and the rest.
With one account the root stands there too, if Windows shows it so.
*Evidence:* the rows with pictures of both programs side by side; two accounts of different kinds in one
list; filed mail keeps its origin's colour after a sync.

### 7. For you and alerts
For you above the list on the cover screen and beside it unfolded; it never hides the list.

### 8. Search and attachments
### 9. Reading and writing
### 10. Rules and the rest
C1 for the rows the inventory gives each. *Evidence:* as stage 6, each stage on its own.

### 11. Released with Windows
A3. The APK is part of every fork release. *Evidence:* an offer only for a newer release of our own
app with our certificate; what changed shown first; cancelled once, then installed by tap with
accounts, mail and settings kept; the side-by-side comparison of every inventory row, zero open.

## Interfaces between stages

- 1 → all: the application id, the signing key and the CI run that yields the APK.
- 2 → 4: an IMAP account's credentials as the shared host gives them to `mailcraft_net::idle::watch`.
- 2 → 4, 5, 8, 9: what each probe proved, written into the stage issue it decides.
- 6 → 5: the settings record in shared Rust, first kept on the phone alone.
- 5 → 8 to 10: the shared Rust rules, that record read by both programs, and the match between
  Windows' accounts and folders and the phone's (C4's list uses it too).
- 3 → 6 to 10: the pane frame new screens are placed in.

## Review Focus

- Both MailCraft apps installed: the Microsoft page returns to the app that asked.
- The phone was off for a week while Windows filed and archived: nothing is filed twice, announced
  late as new, or brought back.
- Samsung puts the app to sleep: the app notices it was held back and says how to exempt it.
- A fold in the middle of sending or attaching: one message goes out, once.
- Google ends a sign-in: the other accounts go on and one notice asks to sign in again.

## Rules for the work

- Test mail only among the owner's own accounts, removed afterwards.
- An emulator or the owner's phone is used only after he has said which, through the Android gate.
- A build is audited before it goes onto a phone.
