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
| All Accounts views (five folders), pin, swipes, notification buttons, dark mail | yes | yes |
| The fork's own features | see the inventory | none |

Two consequences. The Fold7's inner screen reads as 832 × 750 dp at its default zoom (a reading by
another developer on the same model; to be confirmed on the device), 8 dp short of 840, so the app
stays in its phone layout when unfolded. And what an owner set up on Windows (filing rules, folder
tags, For you choices) is kept in the Windows mailbox, so the phone knows none of it.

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
- **B4** New mail in an Inbox is notified within a minute while the phone has a connection, also
  when it lies still with the screen off. An account can be set to the timed check instead.
- **B5** Over a day on battery with every account connected, the app's use is measured and shown to
  the owner; the default is what that measurement supports, not a guess.
- **B6** Pictures from the web, link warnings and sender checks keep the fork's Windows defaults.

**C. Our customizations**

- **C1** Every row of the inventory works on the phone, or names the better feature already there.
- **C2** What was set up on Windows comes to the phone without typing it again, and later changes on
  either side reach the other.
- **C3** Filing done by Windows and by the phone never yields two copies, a lost message or a
  message moved back and forth.
- **C4** The Local archive's mail stays recognisable as archived, keeps its counts, and is never
  unpacked just because the phone looks at it.
- **C5** Logic that both programs need exists once, in a shared crate.

**D. The Fold7's screens**

- **D1** Unfolded and sideways: folder tree, list and message side by side. Unfolded and upright:
  list and message, the tree as a drawer.
- **D2** Cover screen: one pane at a time.
- **D3** Folding, unfolding and turning keep the open message, the selection, the scroll position, a
  half-written reply and the search, and load nothing again.
- **D4** Half folded: message above the fold, list or reply below; nothing lies across the hinge.
- **D5** Decided by the window's size and the fold Android reports, never by a model name; split
  screen and Samsung's zoom steps work.

## Stages

One active stage at a time. Fork changes live in files of their own where possible, so that merging
upstream, which changes this app nearly every day, stays cheap.

### 1. Our own app, built by CI
A1, A2, A4. Upstream's app claims the return address `work.mailcraft.android://oauth2redirect`, which
is what Microsoft's page is registered to go back to; with both apps installed Android would ask
which one to open. The return through the phone's own loopback address, which Windows uses, avoids
the clash and is the same mechanism stage 2 tries for Google. The end-to-end emulator test runs again in the fork's CI, an installable APK comes out of
it, with our id and key. *Evidence:* the CI run (build, lint, screenshots, end-to-end test); the APK's
id, version code and signing certificate read from the file; both ids installed side by side on an
emulator.

### 2. Your accounts work
B1, B2, B3, B6. Takes upstream's IMAP accounts (#2804) in through the normal upstream sync, then adds
Sign in with Google. *First a probe:* does Google's page accept our registration from an Android app
(return through the phone's own loopback address, the way Windows does it)? Google's documentation calls that
return deprecated for mobile apps and custom return addresses unsupported on Android; if the probe
fails, the phone's own Google account list (the way FairEmail does it, without Play Services) is
tried next. *Evidence:* the end-to-end test for both account kinds; each of the owner's accounts
added and one message sent between them and removed. **From here the app is usable daily.**

### 3. The Fold7's screens
D1–D5. *Evidence:* screenshot tests at the cover size, 832 × 750, 750 × 832, half folded and at two
zoom steps; a test that folds with a message open, a reply half written and a search running; then the
real device.

### 4. Mail the moment it arrives
B4, B5. The connection-kept-open code for IMAP is in the shared network crate and used by Windows;
the phone needs a service that holds it, Graph's equivalent for Microsoft accounts, and a fall-back to the
timer. *Evidence:* delays measured with the screen off and the phone asleep (`dumpsys deviceidle`), after a
change of network, and the battery figures of B5.

### 5. One set-up for both
C2, C3, C5. Moves the logic that now sits in the Windows interface (ControlD lookups, translation,
icon fetching, origin colours) into shared crates, and carries settings between the two programs.
*First a design choice, with a probe:* a settings file the owner opens once, against a hidden
settings message in one of his own accounts that both sides keep current. *Evidence:* the same mail
filed by both at once in a test; Windows behaves as before (its whole test suite).

### 6. Our mailbox on the phone
C1 for the unified tree, origins, folder tags, folder and sender icons, SimpleLogin origins, sender
filing, row styles; C4. *Evidence:* inventory rows with pictures of both programs.

### 7. The rest of our features
C1 for For you, alerts by choice, ControlD labels, Translate, search order and keywords, writing
styles, and every row left. *Evidence:* as stage 6; zero rows open.

### 8. Released with Windows
A3. The APK is part of every fork release. *Evidence:* an update from one release to the next on the
phone that keeps accounts, mail and settings; the side-by-side comparison of every inventory row.

## Interfaces between stages

- 1 → all: the application id, the signing key and the CI run that yields the APK.
- 2 → 4: an IMAP account's credentials as the shared host gives them to `mailcraft_net::idle::watch`.
- 5 → 6, 7: shared crates with the moved logic, and the settings record both programs read.
- 3 → 6, 7: the pane frame new screens are placed in.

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
