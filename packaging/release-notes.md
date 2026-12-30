**MailCraft 0.19.8** — A message you just sent keeps what you did to it
- Fixed: a flag, category, reminder or task link you gave a Microsoft message right after sending it is kept when Sent Items lists the message before MailCraft has finished reading Drafts. Undo and an open reply keep working on it too.
- Fixed: a reply to a message you just sent stays in its conversation and marks the message as replied to, also when you save the reply and send it later.
- Fixed: a file you remove from a message you just sent no longer comes back.
- Fixed: a message found by a server search right after you sent it opens as the right one.
- Changed: a category on a message you just sent can be renamed or removed once Sent Items is up to date. MailCraft says so when it is too early.
- Fixed: the Bcc of a message you just sent, and what it replies to, are kept when MailCraft downloads the server's copy of it.
- Audited by Astra 6.3 at 4a8817597: AUTHORIZE (6 findings fixed; deferred #184, #185, #186, #188, #189).
- Everything from 0.19.7 stays.

**MailCraft 0.19.7** — Marks survive a move away and back
- Fixed: a flag, category or importance you changed on a Microsoft message right before moving it to another account and back reaches the server. Before, the change could be undone by the next sync.
- Audited by Astra 6.3 at 808bf1107: AUTHORIZE (1 finding fixed; deferred #153, #169, #177, #178, #179).
- Everything from 0.19.6 stays.

**MailCraft 0.19.6** — Marks on a message you just sent hold
- Fixed: flags and categories you gave a Microsoft message right after sending it could still be lost when the server, with Drafts already synced, said the message was gone before Sent Items listed it, or when you moved the message to another account and straight back.
- Fixed: a message sent from an Exchange or personal Microsoft account could go out a second time when you moved its copy to the Outbox before the server listed it.
- Fixed: when a delete was refused while the same message was open from a server search, MailCraft forgot that it was sent.
- When a scheduled reply went out but the server's answer got lost, the message you answered now shows as replied to, and an "if no reply" reminder counts from when it was sent.
- Audited by Astra 6.3 at e130b81d3: AUTHORIZE (6 findings fixed; deferred #153, #161, #162, #163).
- Everything from 0.19.5 stays.

**MailCraft 0.19.5** — What you sent stays sent
- Fixed: in a Microsoft account, a message you had sent or received could be sent again when you moved it to the Outbox and it then went from the server.
- Fixed: a flag or category you put on a message right after sending it could be lost when you had also moved it. MailCraft now waits up to 15 minutes for the server to list it in Sent Items, puts it there and keeps your marks. A message the server gave no Message-ID can still lose them.
- Fixed: a message that was sent although the server's answer got lost no longer says Held and offers Send Again, once the server lists it as sent.
- Fixed: when the server refused to delete a message you had just sent, MailCraft forgot that it was sent.
- Audited by Astra 6.3 at 46ac57ab3: AUTHORIZE (7 findings fixed; deferred #151 to #157).
- Everything from 0.19.4 stays.

**MailCraft 0.19.4** — Upstream through 30 December
- Account Problems at the top right lists an account whose sign-in ran out, with Sign in again. It stays until the sign-in goes through.
- The Rules window is laid out anew: a search by name, a switch and arrows on every rule, and each rule opens to show what it does.
- A message forwarded as an attachment opens in a MailCraft window, and the files inside it can be opened and saved.
- Calendar and People can open in windows of their own (right-click them in the bar on the left).
- Tracking codes such as `utm_source` and `fbclid` come off the links you open or copy from a message. The original stays in the right-click menu, and Options › Mail turns this off.
- People show contact pictures, a click on a phone number calls it, and numbers and addresses can be put in another order.
- New settings, all off until you turn them on: View › Compact Rows (for the Extended rows), the pin on the Favorites heading, whole dates in the message list, and editing the original as part of your reply.
- Tasks on this computer can repeat. A flagged message in the To-Do List shows its details beside the list.
- Changes to CalDAV and CardDAV calendars and contacts, and to a Microsoft 365 group's calendar, can be sent to the server. For CalDAV and CardDAV this is a preview, so keep a backup.
- Reminders you dismiss or snooze in your Microsoft 365 calendars no longer come up again in Outlook on other devices.
- Gmail with a very large Inbox no longer takes minutes at every Send/Receive, and large mailboxes download faster.
- Mail is safer when something goes wrong: a message whose text can't be read is never sent without it, a refused sign-in no longer forgets the password, and closing during a big move doesn't download the moved mail again.
- Emptying or deleting a folder says how many messages and folders go for good, and those buttons are red.
- Start in the tray gives Windows up to half a minute to get the taskbar ready. A window that came back to the taskbar without its icon returns to the tray with it, unless you used it meanwhile.
- Audited by Astra 6.3 at 63caebdd5: AUTHORIZE (4 findings fixed; deferred #131, #132, #133, #135, #136, #137, #139 to #148).
- Everything from 0.19.3 stays.

**MailCraft 0.19.3** — The tray icon stays, and new version numbers
- Fixed: with Close to system tray on, closing could hide MailCraft without an icon beside the clock to bring it back. Windows can refuse or lose that icon without saying so. MailCraft now looks for it before it hides, and regularly while it is hidden, and puts it back.
- While Windows doesn't show the icon, closing minimizes MailCraft to the taskbar and it keeps running. If the icon is lost while MailCraft is hidden, the window comes back to the taskbar without interrupting what you type.
- From now on version numbers can be upstream's version plus our own number, such as 0.20.0.1. This release is the first that can read them, so install it before any later one.
- Fixed: in Hebrew, File › Options and For you closed MailCraft.
- The message list names Control D's label where it is public.
- Audited by Fable at 148941f5a: AUTHORIZE (deferred #129, #130).
- Everything from 0.19.2 stays.

**MailCraft 0.19.2** — Search shows its first hits at once
- A search lists the messages it finds as it finds them. Words that start with what you type come first, and words that contain it elsewhere follow. Before, a large mailbox showed nothing until millions of indexed words had been read, again after every new mail.
- That reading is now shared between processor cores and takes about 3 seconds instead of 10 to 20 on a mailbox of 97,000 messages.
- The hits shown while a search runs are already in order of relevance.
- Agents: `list_messages` waits until its search is over. It used to answer at once with nothing found while the search was still running. If a search takes longer than 30 seconds, the answer says that it isn't finished.
- The indexed words are no longer kept in memory after a search, which held hundreds of megabytes on a large mailbox.
- Audited by Astra 6.3 at eef14a7a1: AUTHORIZE (10 findings fixed, 4 declined).
- Everything from 0.19.1 stays.

**MailCraft 0.19.1** — The mailbox can be encrypted
- File › Info › Encryption: upstream's mailbox encryption now works here in full. It is off until you turn it on there.
- Turned on, it encrypts the mail, attachments, calendars and contacts, and also what this program keeps beside the mailbox: the search index, the attachment scan results and the content files that were stored compressed.
- The search index is made again, encrypted. Until that is done, searches may miss text in messages and attachments.
- An encrypted mailbox takes more room on the disk, because its content isn't compressed. MailCraft says so beforehand when there isn't enough.
- It protects a copied mailbox or a stolen disk, not a computer you are signed in to. Keep the recovery key somewhere safe.
- Turning it off again gives back a plain mailbox. A mailbox that isn't encrypted keeps its search index as it is.
- Fixed: run without a window, 0.19.0 wrote the recent searches the settings keep encrypted into the settings file as plain text when it closed.
- Fixed: a search ignored Then By for messages that match equally well, and didn't put Then By back when it ended.
- `mailcraft-cli run --index` no longer indexes a mailbox that is open in MailCraft.
- Audited by Astra 6.3 at 710c368d7: AUTHORIZE (15 findings fixed, 1 part of #36 declined; maintenance #16, #31, #32 for a later change).
- Everything from 0.19.0 stays.

**MailCraft 0.19.0** — Upstream 0.19.0, with its security fixes
- Security: words, HTML or files that nobody signed can no longer be shown under somebody's Verified signature. Passwords and sign-in tokens are wiped from memory once used, and Windows' libraries are loaded from the system folder alone.
- A Folders view (the button after Tasks, or Ctrl+6): every folder, with each account's calendars, contacts and tasks under it. Move and Copy show the folders as a tree.
- All Inboxes and the other rows of All Accounts can be added to Favorites from their right-click menu.
- View › Highlight Unread Messages: a coloured bar at the left of unread mail instead of the dot, with the subject and time in colour too. Off unless you turn it on.
- Type in a table's cells while writing, add rows and columns, and zoom the message being written.
- The list can be arranged by Read, and by a second key (Then By). The calendar shows your to-dos on the days they are due, and its week can start on any day.
- Each account can have its own time zone for its mail. Reminders are shown as cards.
- After a message is deleted, moved or archived, the selection goes on the way you were going.
- Pictures are downloaded over an encrypted connection; MailCraft asks before using one that isn't.
- The senders, recent files and searches that the settings remember are encrypted in the settings file. An older version can't read them, so going back to one starts without them.
- Upstream's new mailbox encryption is not offered here yet: the fork's search index and compressed content files would still be readable beside the mailbox.
- Audit deferred to 2026-12-26: quota.
- Everything from 0.18.8 stays.

**MailCraft 0.18.8** — Upstream changes through 2ea8b03c2
- Copy to Folder in a message's menu, and dragging with Ctrl held copies instead of moving.
- File › Options can show what you write (and the original under a reply) on a light page in a dark window.
- The words you searched for are highlighted in the message list and in the message being read.
- A folded folder shows the unread mail of the folders under it.
- A webcal:// link opens Subscribe to Internet Calendar. Show Online Archive is offered again when the server keeps saying there is none, so a new archive needn't wait a week.
- Many upstream fixes to sync, Exchange runs, compose and the calendar.
- Folders that are folded, in the filing tree and Favorites too, show the unread mail inside them; Ctrl-dragging onto the filing tree copies; the letter sheet follows the light page.
- Audited by Fable at bbddd1dde: AUTHORIZE (4 findings fixed, 0 declined; maintenance #16, #31-#33 for later changes).
- Everything from 0.18.7 stays.

**MailCraft 0.18.7** — Right-click opens the menu at once
- A right click on a message opens its menu straight away, without loading the message, bringing up the reading pane or changing what is selected; the first right click is no longer lost to the pane coming up.
- The item you choose selects that message (not marked read) and acts on it; Escape leaves everything as it was.
- Nothing is marked read while a menu is open, or while the reading pane is still hidden: File › Options' seconds start once the message is in sight.
- Audited by Astra 6.3 at c3d0d8f6c: AUTHORIZE (10 findings fixed, 0 declined; maintenance #16 for a later change).
- Everything from 0.18.6 stays.

**MailCraft 0.18.6** — Right-click in For you, and leaving senders out of it
- A right click on a message selects it for its menu without marking it read, so a For you message no longer opens, gets read and disappears before its menu shows.
- For you: right-click a message › Leave Out of For You, for its sender or everyone at its domain (AliExpress's shop mail, say). File › Options › For you lists them, each with Take back.
- Parallel Send/Receive: mail whose earlier send got no answer is never sent a second time by an Outlook.com/Microsoft 365 or JMAP run either; another account's run no longer clears that doubt; a run waiting for send marks stays queued.
- Audited by Astra 6.3 at 7113980b9: AUTHORIZE (5 findings fixed, 1 declined; maintenance #16 for a later change).
- Everything from 0.18.5 stays.

**MailCraft 0.18.5** — The search box keeps up with your typing
- Typing in the search box no longer freezes it: the search runs once you pause (0.3 s), or at once on Enter or when you leave the box. A search, a clear or a view change made meanwhile wins over the half-typed text.
- A search that is refused says so, and is not added to your recent searches.
- Letter: a last line under your sign-off is only left out when it is your name ("Thanks," / "Call me tomorrow" keeps the second line).
- Audited by Astra 6.3 at 2515a9390: AUTHORIZE (5 findings fixed, 1 declined in part).
- Everything from 0.18.4 stays.

**MailCraft 0.18.4** — Translate offered for mail full of links
- Mail in a language you don't read shows the Translate globe again when its text is full of links (a newsletter's tracking links had hidden its language, e.g. a Greek one).
- Everything from 0.18.3 stays.

**MailCraft 0.18.3** — Letter is a real letter
- A message written in the Letter style goes out as an HTML letter: a paper sheet with your name and address as the letterhead, the date on the right, a serif face and a letter's line spacing. The composer shows it the same way while you write.
- Your handwritten signature signs it once, between the closing and the end, without your name typed again. A signature drawn later takes the typed name's place.
- If you have already written your own greeting or sign-off, the Letter keeps yours instead of adding its own.
- A first name taken from an address reads naturally (ana.lopez@ gives Ana).
- A reopened Letter draft opens with your text only; the sheet is drawn again around it.
- Everything from 0.18.2 stays.

**MailCraft 0.18.2** — Gmail Inbox fix, and Favorites in For you
- A Gmail Inbox no longer stops getting new mail when Gmail ends the connection while MailCraft asks for message sizes: it reconnects and carries on.
- Mail filed into a folder in Favorites always shows in All mail's For you.
- The For you option for the Inbox has the right label.
- Everything from 0.18.1 stays.

**MailCraft 0.18.1** — For you fix: mail you read leaves For you straight away
- A message you read (or mark as read) now leaves For you at once, instead of staying there until new mail came in or you switched views, and even while it is still open in the reading pane. It stays in the list below. Marking it unread brings it back.
- Everything from 0.18.0 stays.

**MailCraft 0.18.0** — the original project's 0.18.0: calendars and contacts from your own server (preview), sending from personal Microsoft accounts, encrypted JMAP mail
- From the original project: see calendars from a CalDAV server and contacts from a CardDAV server (iCloud, Fastmail, Nextcloud...), read-only for now and only once you set it up in File › Info › Calendars and Contacts.
- Personal Microsoft accounts (Outlook.com, Hotmail, Live) now send through Outlook.com's mail server, after Microsoft began bouncing mail sent through Graph; such an account asks once for the sending permission.
- JMAP accounts whose server stores mail encrypted can be read with your key; HTML signatures show and send their embedded pictures.
- Fixes from the original project: renamed or deleted IMAP folders and hidden Gmail labels leave the folder pane, an IMAP sent copy that couldn't go up to Sent is no longer lost, Exchange Archive is no longer reported at every Send/Receive, and mail rules no longer miss messages while much mail arrives.
- Updates still come only from this fork and only when you click Update now. Everything from 0.17.2 stays.

**MailCraft 0.17.2** — filing fix: dragging mail into a folder no longer lists unrelated folders, dark PDF previews
- Moving a message into a folder no longer asks "Where Should This Mail Go?" listing dozens of unrelated folders: rules for other senders (including ones brought over from Outlook) no longer count as conflicts.
- PDFs and other documents previewed in a message follow the message's dark mode button; the button sits below the file's name and size instead of over them.
- Mail filed into another account keeps its sender's verdict (sender label, picture and one-click unsubscribe).
- Everything from 0.17.1 stays.

**MailCraft 0.17.1** — the original project's 0.17.1 (signing in with your own identity provider, Clean Up › Senders, smoother Exchange folders) and clearer site icons
- From the original project: IMAP accounts can sign in with your own identity provider (OAuth, found from its address); Folder › Clean Up › Senders lists a folder's senders to unsubscribe from, delete or move their mail; Exchange server folders show what is on screen first; Archive and Move in a message's own window; a delay before a message counts as read and a choice of which message is selected after one is removed; signatures can be written in Basic Text; Google sign-ins are given back when an account is removed, and a removed Microsoft account says so; a refused SMTP sign-in no longer deletes the saved password.
- Reading-pane actions are icons only, on the right.
- Dark site icons in the message list get a light tile so they show on a dark theme.
- Updates still come only from this fork and only when you click Update now. Everything from 0.17.0 stays.

**MailCraft 0.17.0** — the original project's 0.17.0 (signing and encryption, printing, Exchange calendars and contacts), Writing styles, several accounts at once, choosier alerts
- From the original project: Digitally sign and Encrypt mail with S/MIME or OpenPGP and read Encrypted mail you receive; File › Print and Save as PDF for mail, calendar, contacts and tasks; Exchange server accounts keep calendars (preview) and contacts in step and get Automatic Replies; JMAP accounts in the desktop app; a To-Do List with your flagged mail; saved searches in Favorites; Right-click › Details shows where a message came from; Rules › Create Rule… from a message; Mail to keep offline for Gmail and other IMAP accounts; a message dragged to the desktop is saved as an .eml file; SVG pictures in mail are shown.
- Writing styles: the composer's Letter button lays out a message as a letter (off until you turn it on for an account).
- File › Options › Mail › "Send and receive several accounts at once" runs up to three accounts together (off until you turn it on).
- Desktop alerts can be limited to For you mail or to words you choose (off until you turn it on).
- For you no longer keeps a conversation for an older unread message once its newest is read; an expanded conversation stays in For you with its messages under it.
- Updates still come only from this fork and only when you click Update now. Everything from 0.16.1 stays.

**MailCraft 0.16.1** — now numbered after the original project (0.16), three additions from the OuroMail fork, and the newest fixes from the original project
- Version numbers now follow the original project's: this release contains everything up to its 0.16.0 and newer, so it is 0.16.1. Updating from 0.12.55 works as usual.
- Calendar: File › Options › Calendar can turn off the reminder pop-ups (on as before). View › Reminders still shows everything due.
- Shared mailboxes on a work or school Microsoft account: Add Shared Mailbox can search your organisation's directory as you type. Nothing is searched until you open that dialog, and the directory permission is asked only when you click Allow there.
- Signatures: the signature editor refuses changes made by agents while you are editing, and warns about hidden characters.
- From the original project: Exchange server accounts keep their contacts in step; a switch to keep downloaded pictures in memory only; a message the outgoing server refuses for good waits in the Outbox with the reason; sent mail no longer carries this mailbox's own marks; the reading pane's buttons have labels and wrap on a narrow pane; folders with unread mail are bold.
- Fixes: ControlD keeps Dragonfly's verdict when it answers with an error; Translate no longer breaks on mail with a doctype. Updates still come only from this fork and only when you click Update now. Everything from 0.12.55 stays.

**MailCraft 0.12.55** — ControlD labels for links and mail, tag: and folder: in search, and the newest fixes from the original project
- ControlD (off until you turn it on in Options): a small icon beside each link in the reading pane says how ControlD classifies its site, and each mail in the list gets a label. The label follows the sender's site; a link only raises it when it is adult or dangerous, never for social or tracking links. Only site names are sent to ControlD, never addresses or whole links.
- Search: type tag: or folder: and the box offers your tags and folders as you type each letter. The tag filter button next to the list is gone.
- The Start menu has one MailCraft entry again: the installer no longer adds its own.
- From the original project: copying from a message keeps its formatting and pictures, and the calendar's date navigator selects whole weeks.
- Updates still come only from this fork and only when you click Update now. Everything from 0.12.54 stays.

**MailCraft 0.12.54** — start in the tray, a Close button for the reading pane, folding groups, a columns view, printing, and the newest fixes from the original project
- Options › General › "Start in the tray when I sign in" opens MailCraft quietly in the tray when Windows starts (it needs "Close to system tray" on).
- The reading pane has a ✕ Close button that goes back to the two-column page.
- For you and Mails share the page half and half; drag the line between them to make one bigger.
- From the original project: conversation and sender groups fold and unfold (View › Collapse/Expand all), older mail can be grouped by month, a columns view for wide windows, sorting by attachments or flag, File › Print and Save as PDF, and a choice of what MailCraft opens on.
- Updates still come only from this fork and only when you click Update now. Everything from 0.12.53 stays.

**MailCraft 0.12.53** — For you beside your mail, a folder strip that opens on hover, and the newest fixes from the original project
- In a wide window, For you and Mails sit side by side instead of one above the other.
- With the folder pane collapsed, its strip shows your favourite folders by their icons, and opens the whole pane while the mouse rests on its empty space.
- Sign In from the title bar's shield while a Send/Receive is running now waits for it to finish and then opens the sign-in page, instead of doing nothing.
- From the original project: searches saved as Favorites, encrypted mail to Bcc recipients, Japanese kanji shapes, right-to-left layouts, and a window that opens on smaller graphics chips.
- Updates still come only from this fork and only when you click Update now. Everything from 0.12.52 stays.

**MailCraft 0.12.52** — signed and encrypted mail, faster search, and the newest fixes from the original project
- Encrypted mail you receive (S/MIME or OpenPGP) opens where you read it, with the certificate or key already on this PC or your smartcard. What it says stays in memory only.
- New mail can be Digitally signed (Options › Sign, or Always per account under Digital Signatures). A message that can't be signed waits in the Outbox instead of going unsigned.
- Search shows results as it finds them, with "Searching…" until it is done. A word search lists the best matches first (when the list is by date), keeps conversations together, and labels where each word was found beside the folder name.
- The tag filter in All mail scrolls instead of running off the window, and the empty band above the list controls is gone when For you is shown.
- A mailbox file open in MailCraft is locked against other programs saving over it.
- Updates still come only from this fork and only when you click Update now. Everything from 0.12.51 stays.

**MailCraft 0.12.51** — changelog in the update window, For you per view, and the newest fixes from the original project
- The update window now shows what changed in each version you don't have yet, instead of a fixed "fixes a security problem" line.
- For you in the Inbox lists only mail in the Inbox. Mail your rules filed into folders is raised in All mail's For you, and the per-folder "always" switch applies there.
- "For you" and "Mails" are bold. The sort and view controls sit on their own row above both lists, Show all is at the right of For you's title, and the day labels line up with the mail.
- Safer: agents, search and rules read what the reading pane shows, never a hidden plain-text part beside the HTML; a pasted table no longer carries text the pane hides.
- Search, rules and lists read message bodies within a time budget, so a large mailbox stays responsive; a search says how many older messages it had no time to read.
- Updates still come only from this fork and only when you click Update now. Everything from 0.12.50 stays.

**MailCraft 0.12.50** — translate mail on this computer
- Mail in a language you don't read shows a globe at the top right of the message. Click it and the message is translated on this computer, with its layout and links: nothing of it leaves your PC. A bar under the header says which languages, with Show original.
- The first translation downloads the translation program (about 60 MB) and each language's pack (about 40 MB) the first time it is needed, from Mozilla's Firefox Translations; every file is checked before it is used. Over 50 languages, to and from English, and between any two through English.
- File › Options › Translation picks the language mail is translated into (English to begin with), the languages you read (English and Spanish to begin with, never offered for translation), and removes the downloaded packs.
- Updates still come only from this fork and only when you click Update now.

**MailCraft 0.12.49** — the newest fixes from the original project
- Spelling is checked as you write: misspelt words are underlined in the message and the Subject, and a right-click offers suggestions, Ignore All and Add to Dictionary. Review › Spelling & Grammar (F7) goes through the whole message. File › Options › Spelling has the language, your own dictionary and whether words in capitals or with numbers are skipped. It all works offline, on this computer.
- An Exchange account's Online Archive shows in the folder pane, with Refresh, Hide Online Archive and Show Online Archive in its heading's menu.
- A folded account heading shows how much unread mail is under it.
- A new switch in File › Options downloads pictures in mail from your contacts. It only applies when pictures aren't already downloaded for all mail, which stays the default here.
- Rules can check a message header ("Header contains").
- Attachments of a message you are writing still preview with a click, and now also open with a double-click.
- On Windows, NVIDIA's overlay no longer mistakes a maximized MailCraft for a game.
- Updates still come only from this fork and only when you click Update now. Everything from 0.12.48 stays.

**MailCraft 0.12.48** — the newest fixes from the original project
- Messages laid out with tables (newsletters, receipts) look more like they do in Outlook: hidden rows and cells leave no gaps or stray coloured bars, and spacing and cell padding follow Outlook's own settings.
- Fonts and font weights in messages are shown more faithfully.
- Updates still come only from this fork and only when you click Update now. Everything from 0.12.47 stays.

**MailCraft 0.12.47** — For you settings, old mail and sender icons
- For you's settings are now a page of File, next to Options, in the same style as the rest of the settings. The gear on For you opens it.
- For you only lists mail from the last 30 days: a sender you read no longer brings back their unread mail of months ago. Change the number of days under File › For you › What qualifies.
- In the Inbox's Folder & subject rows, mail now shows its site's icon before the sender, as folders do: the icon of your folder for the same company (Amazon, for mail from any Amazon site), or otherwise the site's own for senders you know. Only for mail whose server confirms the sender, and never in Junk E-mail.
- Everything from 0.12.46 stays.

**MailCraft 0.12.46** — For you and Mails
- "For you" is now the title at the top of the list, and the list under it has its own "Mails" heading in the same style.
- All and Unread moved to the Mails heading: they filter that list. For you only ever shows unread mail.

**MailCraft 0.12.45** — For you is a list of its own
- For you now sits above the message list as a separate list with its own scroll, so both are in view at once and new mail is never buried.
- Drag the line under For you to make it taller or shorter; MailCraft remembers the height.
- For you lists the most important mail first: new senders, then people you reply to, then senders whose links you open, then senders you read. Within each group, the senders you reply to, open or read most come first.
- Each row in For you says why it is there: New, Replied, Links, Read or Folder.
- The list below still shows every message, including the ones in For you.
- Everything from 0.12.44 stays.

**MailCraft 0.12.44** — the newest fixes from the original project
- A picture shown inside a message, such as a logo in the sender's signature, is no longer listed as an attachment or marked with a paperclip.
- Drafts are kept as their server has them, and their parts are found in one pass.
- About no longer shows the original project's logo: its trademark terms ask changed versions to remove it.
- Updates still come only from this fork and only when you click Update now. Everything from 0.12.43 stays.

**MailCraft 0.12.43** — For you: the mail worth reading first
- All mail and the Inbox can start with a For you section: unread mail from new senders, from people you reply to, from senders whose links you open and from senders you usually read. Newsletters and bots never count as new senders, and mail with a sender warning or caused by you never shows there.
- In the Inbox, For you also brings back unread mail your rules filed into other folders. Mark a folder "Always" (Travels, Security) to have its mail there every time, with an age limit if you like (30 minutes for codes).
- Reading a message takes it out of For you. Pinned mail stays in Pinned. Show all lists everything that qualifies when there is more than fits.
- Turn it on and adjust it with the gear on its heading, or in File › Options › For you settings.
- A new row style, Folder & subject: the folder (the sender, for mail in an Inbox) on top and the subject larger under it, with no preview. The sender shows when you point at the row.
- View › Reading Pane › Hide When Nothing Is Selected: the list takes the whole width until you select a message.
- Fixed: the window's Maximize button works again when clicked.
- Everything from 0.12.42 stays.

**MailCraft 0.12.42** — move contacts between folders
- In People, select one or more contacts and use Move to put them in another contacts folder, or keep them on this computer only.
- People shows each contacts folder: which account it is kept in, whether it is read only, and contacts not sent to the server yet.
- Everything from 0.12.41 stays.

**MailCraft 0.12.41** — the newest MailCraft features from the original project
- Rules can look for much more (people, words, size, categories, flags, days) and can copy, flag or show a desktop alert. A rule's Delete never deletes for good.
- Spelling is checked as you write, with Windows' own dictionaries. Right-click a marked word for suggestions.
- The Font menu offers every font installed on your computer, and you can resize a picture in a message by dragging its corner.
- Put folders and Favorites in your own order, pick an accent colour of your own, and use Paste Text Only.
- Unsubscribe from the lists of several messages at once.
- Select several appointments and copy, cut, paste or delete them together.
- Many fixes: a reply quotes only what the reading pane shows, a changed signature is kept when MailCraft closes, and the reading pane scrolls with the keyboard after a click in it.
- Updates still come only from this fork and only when you click Update now. Everything from 0.12.40 stays.

**MailCraft 0.12.40** — see how far an update has downloaded
- While an update downloads, its window now shows a bar and how much is there of how much in all (for example "12 of 46 MB"), instead of only a spinning wheel.
- Everything from 0.12.39 stays.

**MailCraft 0.12.39** — tidier grouped rows
- On a grouped row (by sender or by conversation) an unread group now shows a blue arrow, instead of a blue dot drawn over the arrow.
- The number of messages in a group now sits before the time on the subject's line, instead of running into the time.
- Everything from 0.12.38 stays.

**MailCraft 0.12.38** — folder icons without the white square
- Folder icons now sit on the list as the emoji did, with no white square behind them. An icon with a white background of its own loses it.
- A plain black or white logo (GitHub, X) takes the colour of the text, so it reads in both light and dark themes.
- Everything from 0.12.37 stays.

**MailCraft 0.12.37** — group mail by sender, pin from the list, less memory held
- Messages in a row from the same sender now show as one line with a count. Click its arrow to see them all. Turn it off in View › Arrange By › Group by Sender.
- Each message line has a pin button next to delete. A pinned message stays at the top of the list.
- MailCraft now lets go of old copies of messages that changed (read, flagged, synced) right away, instead of holding on to them for a long time.
- Everything from 0.12.36 stays.

**MailCraft 0.12.36** — folder icons in the message list too
- Where the message list says which folder a message is in (searches, All inboxes, unified folders), it now shows the folder's company icon instead of its emoji, as the folder pane does.
- Everything from 0.12.35 stays.

**MailCraft 0.12.35** — folder icons replace the emoji
- A folder whose mail is nearly all from one company now shows that company's icon in place of its emoji. The emoji still shows where there is no icon.
- Everything from 0.12.34 stays.

**MailCraft 0.12.34** — folder icons, and the archive stays packed at startup
- A folder whose mail is nearly all from one company now shows that company's icon before its name. You can turn this off in File › Options.
- The Local archive no longer unpacks a few seconds after startup. The check that trims old Outlook mail did it, though it never touches the archive.
- The log now says why the archive was unpacked each time.
- Everything from 0.12.33 stays.

**MailCraft 0.12.33** — the archive never fully loads at startup
- The Local archive is now packed while your mailbox opens, instead of being fully loaded and packed a minute later. The startup memory peak is gone.
- On a copy of your mailbox the mail engine now holds 423 MB instead of 604 MB.
- Everything from 0.12.32 stays.

**MailCraft 0.12.32** — uses less memory for drawing and fonts
- The graphics card memory MailCraft reserves is now set aside in small pieces instead of big ones. In a test on this PC that was 28 MB instead of 192 MB.
- Fonts for other languages (Chinese, Korean and more) load only when a message needs them.
- Everything from 0.12.31 stays.

**MailCraft 0.12.31** — the packed archive really frees its memory
- 0.12.30 packed the Local archive, but MailCraft still held on to the memory the unpacked mail used. Now that memory is let go.
- Everything from 0.12.30 stays.

**MailCraft 0.12.30** — old archive mail loads when you need it
- Mail in the Local archive stays packed until you scroll to it, search, or open it. Folder counts stay the same.
- After 15 minutes unused it is packed again.
- Everything from 0.12.29 stays.

**MailCraft 0.12.29** — a smaller search cache
- The search index now keeps 8 MB of itself in memory instead of 64 MB, and each search 4 MB instead of 16 MB. Searches still read the index straight from the disk.
- Everything from 0.12.28 stays.

**MailCraft 0.12.28 in short** — one filter button in the search box
- The search box now has one filter button instead of two. It opens Advanced Search, which now also has the Look in checks (Subject, People, Body, Attachments).
- The button lights up when a search doesn't look in every part of a message.
- Everything from 0.12.27 stays.

**MailCraft 0.12.27 in short** — uses far less memory
- MailCraft no longer keeps the text of your newest mail in memory when it starts. The list takes its previews from the search index, and a message reads its text when you open it.
- With a large mailbox this saves a few hundred MB of memory. Nothing looks or works differently.
- Everything from 0.12.26 stays.

**MailCraft 0.12.26 in short** — choose how messages show in the list
- A new button beside the sort order picks the message rows: Compact (one line), Normal (subject first) or Extended (sender first, as before).
- Normal shows the folder and subject with the time on top, and the sender and a line of the message under them. More mail fits on screen.
- Everything from 0.12.25 stays.

**MailCraft 0.12.25 in short** — the folder leads the subject; previews without setup
- In the unified mailbox and in searches of every mailbox, a message's folder now starts its subject line: its emoji tag (or folder icon), its name, then the subject. Point at it to see whose account it is.
- Clicking an attachment, in a message or in a draft, previews it right away. You no longer need to turn on the Preview Pane or attachment previews first.
- After you sign in again, the account warning clears right away instead of a minute later.
- Everything from 0.12.24 stays.

**MailCraft 0.12.24 in short** — one Folders for all accounts, clearer stars
- The star after a folder's name means it is in Favorites. Click the star to remove it.
- "Folders" in the unified mailbox is now its own entry for all accounts, not your Outlook Inbox. It has no star, and right-click offers New Folder.
- The Tag menu no longer suggests a star, which looked like the Favorites star.
- Everything from 0.12.23 stays.

**MailCraft 0.12.23 in short** — the emoji browser stays open
- Clicking a group or the search box in a folder's Tag menu no longer closes it. Only picking an emoji does.
- All emoji now scroll in one list with a heading per group. The group buttons jump to it, and the emoji under the pointer shows its name.
- Everything from 0.12.22 stays.

**MailCraft 0.12.22 in short** — every emoji for folder tags
- A folder's Tag menu now has every emoji your system can show, in groups (smileys, people, animals, food, travel, activities, objects, symbols, flags), with a search by name.
- Everything from 0.12.21 stays.

**MailCraft 0.12.21 in short** — favourites show their star in the unified mailbox
- A folder you added to Favorites now has its small star in the unified mailbox's folder list too, not only in its account's list.
- Everything from 0.12.20 stays.

**MailCraft 0.12.20 in short** — MailCraft opens your mailbox however you start it
- The Start Menu, a mailto: link or a message file you open now bring up your own mailbox, with the same setup as your usual shortcut. If MailCraft is already open, they go to that window.
- Its temporary files go to the same folder as with your usual shortcut.
- Everything from 0.12.19 stays.

**MailCraft 0.12.19 in short** — sorting Favorites works
- Dragging a favourite up or down Favorites now moves it. Before, the line showed but the folder stayed where it was.
- Everything from 0.12.18 stays.

**MailCraft 0.12.18 in short** — updates when you choose
- When a new version is out, the update button at the bottom right shows a blue dot. Click it to see what's new.
- Update now downloads it, closes MailCraft, installs it and opens it again with your mailbox. Windows asks for your OK first.
- Nothing is downloaded or installed by itself any more, and nothing is installed when you close MailCraft.
- Everything from 0.12.17 stays.

**MailCraft 0.12.17 in short** — Favorites your way, every folder under Folders
- Favorites stay in the order you add them. Drag one up or down to change the order.
- A favourite folder can show the folders inside it under Favorites: click its arrow.
- A small star marks your favourite folders in each account's list.
- In the unified mailbox, folders that Outlook.com keeps beside the Inbox (such as Legacy) now sit under Folders with the rest. Folding Folders folds them too.
- Everything from 0.12.16 stays.

**MailCraft 0.12.16 in short** — your folders are back in the unified mailbox
- The unified mailbox shows your Outlook.com Inbox and every folder under it again. Since 0.12.13 they were hidden there (they were still in the account's own tab).
- Everything from 0.12.15 stays.

**MailCraft 0.12.15 in short** — the latest MailCraft improvements, merged in
- Brings in 484 changes from the main MailCraft project. Among them: one message that fails to download no longer stops Send/Receive; File › Info says which messages were left out, with Try again.
- Large mailboxes save with Save As without running out of memory, and Save Message As writes the message exactly as it was received.
- Microsoft accounts ask for their permissions on one sign-in page.
- Pasted tables survive Find and Replace.
- Everything from 0.12.14 stays (folder changes that reach the server, the attachment preview pane, recent folders).

**MailCraft 0.12.14 in short** — folders that reach the server, previews beside your mail
- Renaming, moving or deleting a folder of a Gmail or other IMAP account now changes it on the server too. A deleted folder's mail goes to Deleted Items first, and the folder goes in the next Send/Receive, unless new mail arrived in it. The Inbox and the server's own folders are never changed.
- A folder moved into Gmail's Trash is deleted instead, so no label is left under Trash.
- A preview pane on the right (View › Preview Pane, Alt+P) shows the attachment you click: text, tables, pictures, PDF, Word, Excel, PowerPoint, Photoshop and SVG files, web pages, saved messages and the list of a ZIP. Drag its edge to make it wider; MailCraft remembers.
- Attachments of a draft can be previewed too: click one in the message you are writing.
- The question before sending lists each attached file with its size.
- Recent folders: the folders you opened or filed into last are listed under Favorites, and Move to Folder and Copy to Folder offer your Favorites and recent folders first.
- Everything from 0.12.13 stays (a quieter status bar, a tidier folder tree).

**What's new**
- **All mail** (`view.allMail`): one list of every account's mail in any folder it arrives in or is filed to, newest first, with each row's folder named; Sent Items, Drafts, the Outbox, Deleted Items and Junk Email are left out.
- Filing a sender into a folder also moves that sender's received mail out of every account's Inbox; mail already filed elsewhere stays, and one Undo restores it.
- MailCraft can be started with `mailcraft:new-mail`, `mailcraft:new-appointment`, `mailcraft:new-meeting`, `mailcraft:new-contact` or `mailcraft:new-task`, the Tasks of its taskbar button and Start menu entry; each opens the new item, also in a MailCraft that is already open.
- **Romanian.** MailCraft's window now comes in Romanian as a preview language: every text is translated, not yet reviewed line by line by a native speaker, and File › Options names it Română (previzualizare). Dates read day first with a 24-hour clock and weeks from Monday, and counts take Romanian's three plural forms ([#1135](https://github.com/GITHUB_REPOSITORY/issues/1135)).
- Enable attachment previews in File › Options to preview PDFs and supported images in the reading pane with local PdfCraft or PhotoCraft. [#1053](https://github.com/UCS-Care-Group/mailcraft/issues/1053)
- Attachments of a message you read are scanned by Microsoft Defender from a temporary copy, never in the mailbox; one it flags is marked in the message and asks before it is opened or saved, and nothing is deleted.
- Headless, an agent's question waits for you for up to a day instead of two minutes; the agent is told at once and reads the outcome with `agent.answer`.
- Headless MailCraft asks the owner about what an agent wants (sending, permanent deletion and the like) in a small always-on-top window instead of refusing; the answer is no unless the owner clicks yes.
- A mailbox's bodies and attachments take much less space on disk: content that shrinks (text and HTML mail, most PDFs) is kept compressed in its folder beside the mailbox file, and what was written before is compressed in the background a little at a time; every file is still checked against its SHA-256 when it is read, and the mailbox file itself doesn't change.
- **Unified mailbox.** A root at the top of the folder pane holds every Inbox together, the filing account's real folder tree (its Inbox shown as Unfiled) and the saved search folders; the + beside it makes a new search folder, and its menu picks the filing account and how origin colours are drawn.
- Account and alias colours are strong, saturated colours, shown as a slim stripe or across the whole row; the choice sits beside the sort menu and is remembered.
- Search finds a word inside a longer one (`voice` finds `invoice`), plain and case-insensitive by default, with Match case, Match whole word and Regular expression toggles in the search box and a Search in menu (subject, people, body, attachments). Each result has a score from 0 to 100 (a whole-word match is 100) and the list can be sorted By Relevance.
- The content index is smaller and is written in batches; it indexes the Inbox and newest mail first, skips Junk E-mail and Deleted Items (searched directly instead), retries failed documents with a back-off, refuses oversized archives, and stops at once when the window closes. An index from an older version is rebuilt on first start.
- Pictures are downloaded by default for mail outside Junk E-mail. Tracking pictures (known trackers, one-pixel, hidden or off-page images) are blocked; a shield above the message says how many and can load them anyway.
- The reader's controls float over the message: the shield, a rendered/source toggle and Message appearance. The message source is one continuous, coloured view of up to 16 MiB.
- Import a .pst File now brings in notes and journal entries too, and mail kept as rich text keeps its HTML. The import is no longer a preview. Notes and the journal have no window of their own yet ([#815](https://github.com/GITHUB_REPOSITORY/issues/815)).
- OpenPGP Digital signatures are now checked in the reading pane; Public keys can be imported, listed and removed ([#30](https://github.com/GITHUB_REPOSITORY/issues/30)).
- File › Options › Security lists your own certificates and keys and imports a `.p12` or an OpenPGP secret key; the Public keys kept for other people are listed and removed there, an OpenPGP key is marked as verified after comparing its fingerprint, and a contact's card shows its certificates ([#30](https://github.com/GITHUB_REPOSITORY/issues/30)).
- Help › Report a Problem can now send a report straight to the MailCraft team, no GitHub account needed: press Send report, and the window shows the report's reference. Only what the window shows goes, and only when you press Send; the report is kept private unless the team makes a real problem public on GitHub, where you can choose to be mentioned by your GitHub username. Open on GitHub is still there ([#956](https://github.com/GITHUB_REPOSITORY/issues/956)).
- Import a .pst File now brings in calendar items, with their repeat patterns and time zones, and tasks. Nothing is sent to anybody ([#815](https://github.com/GITHUB_REPOSITORY/issues/815)).
- Typing `* ` or `- ` at the start of a line in a message now starts a bulleted list, and `1. ` or `1) ` a numbered one. Undo straight afterwards puts back what you typed, and File › Options › Mail › Automatic bulleted and numbered lists turns it off ([#973](https://github.com/GITHUB_REPOSITORY/issues/973)).
- **Pictures in all mail from the message.** The bar above a message whose pictures were not downloaded now also offers **Download pictures in all mail**, the switch from File › Options in one click. It first says what that means: every sender's server learns when you opened a message and from which internet address. It stays off until you say yes, mail in Junk E-mail still never downloads pictures by itself, and File › Options turns it off again. ([#910](https://github.com/GITHUB_REPOSITORY/issues/910))
- Each account can have a colour (Account Settings › Colour; a new account is given one): a dot beside its name in the folder pane, and a stripe on its mail in a search of All Mailboxes, so that whose mail is whose is seen at a glance ([#893](https://github.com/GITHUB_REPOSITORY/issues/893)).
- Import a .pst File brings in the members of a large distribution list too: past about 15,000 bytes Outlook keeps them in a form of their own, which the import now reads, up to 1,000 members a list ([#843](https://github.com/GITHUB_REPOSITORY/issues/843)).
- **Pictures in replies and forwards.** When you reply to or forward a message whose pictures are written into it rather than attached, the pictures now stay in the original below your text and go with your message, as they do from Outlook. Only pictures MailCraft would show are carried, within the same limits on size and number; nothing is downloaded for them ([#602](https://github.com/GITHUB_REPOSITORY/issues/602)).
- The fork's current release and application checks target Windows only; macOS, Linux, FreeBSD and web delivery are paused with their source recipes preserved.
- A contact's S/MIME certificates and OpenPGP keys in a vCard (`KEY`) are kept when the card is imported and written back when contacts are exported ([#30](https://github.com/GITHUB_REPOSITORY/issues/30)).
- An S/MIME Digitally signed message says what checking its signature found, in a bar above it: verified, signed but the signer not verified, changed after it was signed, or can't be checked (an algorithm that's no longer safe, for one), with Details of who signed and their certificate; its row in the list wears a seal of the same. Trust comes from the certification authorities your system trusts for mail (on Linux its mail bundle, on Windows the roots trusted for secure mail; none on FreeBSD, whose authorities are for web sites, and none yet on macOS). An opaque signed message shows what it holds, its attachments too; revocation isn't checked yet ([#30](https://github.com/GITHUB_REPOSITORY/issues/30)).
- Switch a message between Light, Dark and the app theme directly in the reader. Preview the complete current unsent draft in an independent light or dark presentation, then return to editing without saving, sending or changing its HTML.
- All inboxes combines the real inboxes across accounts without copying mail. Filtering, search and replies retain each message's account. Account and alias context menus offer persistent pastel or custom origin colours and reset; an alias can override its account's colour. Combined rows also name their origin so colour is not the only cue.
- File received mail from every account through Outlook's real folder tree. Drops learn exact sender rules automatically; competing destinations open a focused review with reuse, sender-only reroute/history, and durable one-time choices. Account/alias origin colours and reply identities survive relocation. Provider placement and unavailable messages remain explicit until confirmed.
- Saved search folders keep named local searches in the folder pane, with exact phrase, case-sensitive and alias filters and an explicit folder, mailbox or combined-inbox scope. Create one from the current or advanced search, preview it, edit it, or remove its definition with Undo. Definitions travel with the mailbox and are available through native commands. A missing folder binding is shown as unavailable for repair; saving or deleting a search never relocates messages or creates a provider folder. Search results retain index coverage reporting.
- Windows x64 packages include the source-bound native attachment indexing workers, local OCR, English/Spanish/Greek models and their licences. Portable and MSI formats carry the same manifest-bound runtime. This fork checks its own release repository and uses its own checksum-signing keys, preserving update preferences.
- Windows window controls share MailCraft's top row with search, quick actions and the account controls. Narrow windows retain search through compact diagnostic buttons. Native dragging, resize, system menu and Snap Layouts use the same rendered caption geometry; closing retains MailCraft's unsaved-draft handling.
- Read HTML mail in a coherent dark palette with separate background, text and border adaptation inspired by Dark Reader. Preserve readable sender-designed dark colours and original image pixels. Body text reaches 4.5:1 contrast; high contrast uses the owner's strong palette. Accent/high-contrast changes refresh already-open mail without changing its source or reply content.
- Search retained mail and supported attachment contents offline with literal phrases, case-sensitive matching, explicit coverage and located native/OCR evidence.
- A Gmail account's Inbox shows Gmail's categories, Primary, Social, Promotions, Updates and Forums, as five folders under it, each with its unread count, whether the account signs in with Google or an app password. Account Settings can hide them, or keep desktop alerts to mail in Primary, and the search finds them with `gmail:social` and the rest ([#911](https://github.com/UCS-Care-Group/mailcraft/issues/911)).
- View › Gmail Categories can show them as a row of tabs above the Inbox instead, each with its unread count ([#911](https://github.com/UCS-Care-Group/mailcraft/issues/911)).
- Native reading-pane Source/Message switching, selectable formatted HTML and plain text, and complete reconstructed `.eml` export with verified streaming attachments. MCP source/export pages support bounded, explicit continuation and owned cleanup.
- Inspect a message's cross-account filing state through `mail.filingStatus`, including pending placement and source removal, without fetching its body or changing mail.
- Inspect SimpleLogin's reported original sender and receiving alias while preserving private reply routing. Account-scoped alias filters work across downloaded folders, with explicit metadata gaps, separate search/rule fields and read-only MCP inspection.
- Manage local rules from their destination folders, with regex, case controls, exceptions, copy actions and non-mutating previews. Missing destinations pause a local rule before acting; action failures remain visible. Server-owned originals and cross-account placement safety are preserved.
- Compatible sender filing rules consolidate automatically into an editable sender list, retaining their originals and existing-mail execution scope. Nonadjacent groups combine only when intervening account or exact-sender constraints prove independence. Ordinary filing rules need no MCP owner prompt; deleting rule effects remain protected.
- Check overlapping rules across destination folders and prevent competing moves before any rule actions. Classification follows newly detected received messages, including historical/custom-folder sync, with durable content waiting and read-only MCP diagnostics.
- Deleting a destination folder or moving it under Deleted Items removes its move/copy rules, including descendant destinations and cross-account sources. Reversible folder changes restore their rules on undo; provider deletions remain pending until acknowledged, with refusals retained explicitly.
- Folder discovery retains exact provider labels separately from normalized display and sync names for reliable destination identity.
- Inspect resident mail and index buffers with opt-in memory attribution; ordinary mailbox inspection remains unchanged and the diagnostic does not load content.
- Run the live mail owner with `--headless` for authenticated MCP access and synchronization without creating a window or graphics runtime. Existing credentials and save/close protection are retained; interactive consent requires the desktop.
- Background desktop use supports native hidden startup, observed visibility/focus through MCP, and explicit hide and idle-only normal-close tools that preserve open work and wait for acknowledgement and saving.
- **Gmail labels on messages** ([#1153](https://github.com/UCS-Care-Group/mailcraft/issues/1153)). A Gmail message shows its labels as tags in the message list and the reading pane, read only; `label:` finds them in search. To change a label, move or copy the message between label folders, as before.
- **Blue grey dark theme back as a choice.** File › Options › General › Dark theme offers Neutral grey (the default) or Blue grey, the blue-tinted dark theme from before. Your accent colour and high contrast work with both ([#1384](https://github.com/GITHUB_REPOSITORY/issues/1384)).
- New mail on a mail-server (IMAP) account shows within moments when the server supports IDLE: MailCraft keeps one extra connection to your own mail server open on the Inbox while automatic Send/Receive is on, and runs a quick Send/Receive when the server says there is more mail. Turning automatic Send/Receive off, working offline or removing the account closes it. Servers without IDLE keep to the timer. (#276)
- **Courier New** in the font list of the message and signature editors, for text art and columns lined up with spaces: it is sent with a fixed-width fallback, so the columns hold for a recipient without it, and it is drawn fixed width while you write where it isn't installed ([#969](https://github.com/GITHUB_REPOSITORY/issues/969)).
- [#544](https://github.com/UCS-Care-Group/mailcraft/issues/544): File › Options › General has Close to system tray, off by default. While enabled, MailCraft’s icon offers Show, Send/Receive All Folders and Quit. The first close explains where the icon is, including Windows’ hidden-icons arrow; on macOS, clicking the Dock icon restores the window too. Quit saves and protects unsaved work. On Wayland, restart after enabling: MailCraft chooses X11/XWayland only if reachable; without a working tray or window hiding, closing exits normally.
- Agents, scripts and `mailcraft-cli --folder` can name a standard folder by its kind, such as `sent` or `inbox`, and it works whatever the mailbox's language calls the folder ([#1200](https://github.com/GITHUB_REPOSITORY/issues/1200)).
- The switch between Mail, Calendar, People and Tasks can sit at the foot of the pane on the left, where older mail programs had it, instead of the bar down the window's edge, which gives its column back to the window: View › Layout › Navigation Bar. Where the module in view has no pane for the row, with the folder pane hidden, the bar stays ([#1174](https://github.com/GITHUB_REPOSITORY/issues/1174)).
- Turn the window's animations off in File › Options › General › Animations, or let MailCraft follow Windows' Animation effects setting ([#1183](https://github.com/GITHUB_REPOSITORY/issues/1183)).
- Name an account in Account Settings, so the folder pane shows a name such as Work or Home instead of its address ([#1017](https://github.com/GITHUB_REPOSITORY/issues/1017)).
- **A neutral dark theme.** The dark theme is now neutral greys, as in the other Craft programs, instead of blue-tinted ones; only the accent colour you chose, and what it marks, is coloured. High contrast in the dark changed the same way.
- **Snooze, first part.** Mail can be snoozed by command (`mail.snooze` with a Return time, `mail.unsnooze` for Return now, `mail.returnDue` for the return step): the message waits in a Snoozed folder on its account's server, or on this computer, and comes back at its Return time to the folder it came from, unread. A new message in the same conversation brings it back at once, and one moved out of the Snoozed folder by hand is not brought back later. The Return time stays on this computer. The window's Snooze button and menu follow in the next release ([#949](https://github.com/GITHUB_REPOSITORY/issues/949)).
- Add Account also reads what a domain publishes for mail programs (the autoconfig document at `autoconfig.<domain>` or `<domain>/.well-known/autoconfig/…`), and then Mozilla's ISP database, when its DNS names no mail servers; an unencrypted server is never taken, and a server outside your address's own domain is named to you before your password goes there ([#1112](https://github.com/GITHUB_REPOSITORY/issues/1112)).
- **Simplified Chinese.** MailCraft now offers 简体中文（预览） in File › Options. The initial catalogue was reviewed by its contributor and remains a preview on desktop; the browser build awaits a CJK font; dates and times use Chinese conventions ([#1031](https://github.com/GITHUB_REPOSITORY/issues/1031)).
- Add Account finds an Exchange server from the address's domain: when a domain MailCraft doesn't know publishes Exchange's automatic setup (Autodiscover) in its DNS, you are asked whether it is an Exchange server (a hosted one or the organisation's own) or IMAP, since some hosting providers publish it for their IMAP mail too, and a domain whose automatic setup is Microsoft's goes to Microsoft 365 sign-in even when another server takes its mail in first. The search for the server also follows the domain's public `autodiscover.<domain>` alias to its hoster, so a domain whose SRV record is only in its own network's DNS is found too. Server settings show where automatic setup was found, with Search again. Only the domain is looked up, and nothing is sent to the servers named before you press Connect with your password and agree to each server outside your domain. [#1103](https://github.com/UCS-Care-Group/mailcraft/issues/1103)
- Add Account finds the mail servers of a domain MailCraft doesn't know from the domain's own DNS records (RFC 6186 SRV records: implicit TLS first, STARTTLS otherwise, never an unencrypted server), and shows them in Server settings for you to check; a server outside your address's own domain is named to you before your password goes there ([#1063](https://github.com/GITHUB_REPOSITORY/issues/1063)).
- A JMAP account sends mail, and what you do to its mail here goes up to its server: read and flagged marks, moves between the server's folders and deleting for good ([#1074](https://github.com/GITHUB_REPOSITORY/issues/1074)).

**Fixes**
- A sign-in that has run out no longer goes unnoticed: the account is marked as needing a sign-in until one succeeds, shown by the Account Problems shield at the top right and beside the account in the folder pane; headless MailCraft asks once in its own window, and `status` lists it as `signInNeeded`.
- While a sign-in waits for you on its page in the browser, the other accounts keep sending and receiving; before, everything stopped until that page came back.
- The sign-in page never comes back to a port browsers refuse (ERR_UNSAFE_PORT); Windows can hand those out where its free ports start at 1024.
- The headless question window takes no keyboard focus when it appears and is answered only by clicking Yes or No: Enter, Space or Escape typed for another window no longer answer it. Its time starts once it is on the screen and is at least a minute, and MailCraft's log says how each question window ended.
- The window that asks you about an agent's request when MailCraft runs without its main window keeps its answers in a row at the bottom, so the question and the message to be sent stay in sight.
- On any computer where MailCraft draws without the graphics card (Linux, or Windows when only the software renderer is there), MailCraft now tells you once, above the status bar, and redraws less often (its own animations, progress indicators and spinners about four times a second at most), so it keeps the processor less busy; typing and clicking still redraw at once. ([#1229](https://github.com/UCS-Care-Group/mailcraft/pull/1229))
- Phone app packages (`.apk`, `.apks`, `.xapk`, `.aab`, `.ipa`) attached to a message are now saved and never opened from mail, on every platform ([#1228](https://github.com/GITHUB_REPOSITORY/issues/1228)).
- Help › Copy Diagnostics now shows why IMAP and SMTP problems happened (the server's refusal, with names and addresses hidden); problems of other kinds (Microsoft 365, calendar, tasks, rules) are only counted in the log. ([#1205](https://github.com/UCS-Care-Group/mailcraft/pull/1205))
- On an IMAP server that doesn't say where it put a moved message (no UIDPLUS), moving it on again or deleting it for good right after the first move could leave a second copy in the first folder, with the second move or deletion never reaching the server; it now goes there once the server's copy is found, and an undo of it keeps the server's copy. If the copy can't be found for certain, the message is shown again. ([#1206](https://github.com/UCS-Care-Group/mailcraft/pull/1206))
- Italian: Add Account is in Italian throughout, its Google sign-in pages and the Exchange server setup with its certificate questions included; 107 of its texts were shown in English ([#1060](https://github.com/GITHUB_REPOSITORY/issues/1060)).
- Headless MailCraft can close normally after an agent opened and sent or closed a draft.
- The reading pane also recognises the open-tracking pictures of Salesforce Audience Studio (Krux), Alibaba (AliExpress) analytics and MoEngage, and blocks them with the other trackers.
- Week numbers in the calendar line up: in the Month view and in the date navigator every digit has a place of one width, where a number such as 20 used to start left of the others ([#1009](https://github.com/GITHUB_REPOSITORY/issues/1009)).
- HTML newsletters keep headings up to 48 pixels, inline line height, image spacing, and the width of centered tables that size to their contents. CSS table rows and cells use the same layout as HTML table tags ([#1021](https://github.com/GITHUB_REPOSITORY/issues/1021)).
- The Flatpak uses installed host fonts for Japanese and other scripts, and links in the reading pane are underlined close to their text ([#1016](https://github.com/UCS-Care-Group/mailcraft/issues/1016)).
- A message an earlier version left in the Outbox from a draft begun on another device, and that a run then held, goes again with Send Again (Microsoft and Exchange server accounts; [#738](https://github.com/GITHUB_REPOSITORY/issues/738)).
- Fork QA (0.11.3): SimpleLogin alias folders, colours and original senders are given only to mail relayed by SimpleLogin to that alias, so copied headers can't pose as an alias; one unreadable alias colour no longer drops an account's others. Rules: deleting and filing into Deleted Items count as one competing destination in conflict review, manual runs and previews classify received mail only, filing into a shared mailbox asks the owner as moving mail there does, and editing a merged rule's senders drops its stale merge history. Offline search: an attachment read before its message was downloaded is read again after, a document whose extraction crashes is recorded as failed instead of stopping indexing, a hung document or OCR worker is ended after two minutes, and closed source exports free their slots. Closing waits for open search inspections and gives up on an unreleased MCP bridge after 30 seconds; a failed headless save is retried and never makes later closes impossible.
- Import a .pst File no longer brings mail kept only as rich text in with an empty body: its text is the body, and the rich text is kept as an attachment ([#815](https://github.com/GITHUB_REPOSITORY/issues/815)).
- An IMAP account with more than 2,000 folders has them all read now, up to 10,000 in one Send/Receive, each in its place in the folder tree, and the folder pane shows every folder of an account (it showed at most 4,000); with more than that, the message says how many were left out and the first of them ([#991](https://github.com/GITHUB_REPOSITORY/issues/991)).
- In English, dates now follow your system's regional format: in the UK, Ireland, Australia, New Zealand, India, South Africa and elsewhere outside the US, Canada and the Philippines they are written day first (`14/10/2026`, `14 Oct 2026`), and the clock and the first day of the week are the region's unless you chose your own in File › Options. On Linux and FreeBSD the format is read from `LC_TIME` ([#978](https://github.com/GITHUB_REPOSITORY/issues/978)).
- An Exchange server account no longer downloads every message in full: like a Microsoft account, it keeps mail in full only within its Mail to keep offline (12 months unless you change it in File › Info or Account Settings), and older mail as headers and a preview that download when you open them. "Messages to download per folder" in File › Options is for IMAP accounts ([#966](https://github.com/GITHUB_REPOSITORY/issues/966)).
- In a plain-text message, Font, Font Size, Font Color and Text Highlight Color are greyed with the other formatting buttons, and say why ([#862](https://github.com/GITHUB_REPOSITORY/issues/862)).
- The reasons why your automatic replies weren't changed, and why desktop alerts can't be shown, are now translated on their own, apart from the heading they follow, so a translator writes each heading once ([#912](https://github.com/GITHUB_REPOSITORY/issues/912)).
- The Reminders window answers Dismiss, Dismiss All, Snooze and its close button while the main window is minimized ([#771](https://github.com/GITHUB_REPOSITORY/issues/771)).
- Sign-in and server errors of IMAP and SMTP accounts are shown in the interface's language in Send/Receive problems, the status bar and Add Account, not only in English; what a server says for itself is still shown as the server wrote it ([#872](https://github.com/GITHUB_REPOSITORY/issues/872)).
- Preserve the source-pinned native runtime asset when refreshing the prepared release draft, keeping its numeric download identity and verified checksum intact.
- Complete message exports preserve a retained signed or encrypted MIME body while streaming verified content, report its provenance, and refuse missing or damaged originals instead of silently reconstructing them.
- Help › Report a Problem no longer offers Send by Email: reports go through GitHub, so they arrive in one place where they can be triaged. A way to send a report without a GitHub account is coming ([#956](https://github.com/GITHUB_REPOSITORY/issues/956)).
- Text in Calibri, Cambria and other fonts that carry small bitmaps beside their outlines is drawn whole again: since 0.11.0 most of its letters were missing, drawn in white ([#889](https://github.com/GITHUB_REPOSITORY/issues/889)).
- A digitally signed (S/MIME or OpenPGP) message moved or copied to another IMAP account, saved as an `.eml` file or forwarded as an attachment now carries its signed body exactly as it arrived, so its signature still checks there; signed and encrypted mail is kept as it came for checking in a later version ([#30](https://github.com/GITHUB_REPOSITORY/issues/30)).
- Windows 32-bit builds retain the locked process dependency with its packed handle copied before borrowing; spawn ownership and consent behavior are preserved.
- Windows x64 release inputs use an exact committed asset ID and checksum, fetched before compilation through GitHub's read-only asset API. Source-hash inputs keep identical LF bytes on Windows and Unix checkouts.
- Preserve lazy headless mail checks and manual-only Microsoft To Do setup when integrating upstream improvements. Deferred rule content fetches respect queued mail and locally edited drafts.
- Local checksum signing uses the existing Rust signer on Git for Windows, where native OpenSSL cannot read Bash process-substitution descriptors. Private keys stay in memory.
- Preserve explicitly changed preferences, including offline mode, across normal headless restarts without replacing desktop layout or unrelated settings.
- Wait for startup content validation before retiring older cached mail, avoiding false missing-content warnings. Report content availability and refuse to present a cached preview as a full MCP message read. Request missing source content through the connected app without opening a window or replacing another foreground download.
- Native sign-in keeps its local callback listener ready while you finish on the provider's page, without a five-minute app deadline. Cancel Sign-in still ends the request explicitly.
- Remove blanket consent prompts for reads and reversible edits, including ordinary cross-account filing and saving a composer to Drafts. Protect unsaved signature edits and reject destructive approvals after their target state changes.
- Headless rules checks no longer open an invisible permission dialog that blocks normal close. MCP can explicitly request Microsoft's approval page; the person still approves there, and background checks never open it automatically.
- Keep large saved message bodies on disk during headless startup instead of warming the desktop reading cache. Content validation and on-demand offline reads are preserved.
- Microsoft To Do is off until explicitly connected from File › Info. Checking mail no longer starts its permission prompt; disconnecting keeps existing tasks and mail sign-ins.
- Connecting or signing back into another account queues its first download when Send/Receive is already running, without cancelling the current account or skipping the new one. The account-setup page says when that download is waiting.
- Coordinated live-app MCP workflows can use `--no-replay` to retain an unknown request outcome instead of reconnecting and sending it again.
- Gmail sign-in uses the fork's dedicated Google Desktop registration and native provider consent. Source builds can configure their own matching client-ID/secret pair as described in docs/google-accounts.md.
- The MCP server reads each request within a bound: an over-long one is answered with an error and the server carries on with the next (AU3-R4).
- With MCP connected to the running window, the bridge reads the window's answers within a bound, and an over-long answer from the control port is refused rather than read to the end (AU3-R3).
- With MCP connected to the running window, a command whose answer was lost is no longer sent a second time: the agent is told the app may have run it (AU3-R2).
- An agent connected through MCP now sees a message's source, the searches made from a message's subject or sender, an online meeting's link, and a contact's details and categories marked as text written by somebody else, like the rest of a message (AU3-R1) ([GHSA-hqm2-x252-pj57](https://github.com/UCS-Care-Group/mailcraft/security/advisories/GHSA-hqm2-x252-pj57)).
- File › Open & Export has Save Message As, and a message saved under a name typed without an extension is saved as `.eml`.
- A folder deleted for good in a Microsoft or Exchange server account is deleted on the server only when the server holds nothing more in it than you had: when mail arrived there since, or a folder was made in it elsewhere, it isn't deleted, comes back with what is new, and MailCraft says how many new items it has; when what the server holds there can't be checked, nothing is deleted (AU3-H7).
- On Windows, how much of a mailbox is read into memory now follows the computer's real memory instead of a fixed 8 GiB.
- Opening another mailbox while mail is being sent or received no longer lets that work change the newly opened mailbox, and a message whose sending was cut short (another mailbox opened, or MailCraft stopped) is held in the Outbox as one that may have been sent rather than sent a second time (AU3-08, AU3-09, AU3-10, AU3-21, AU3-26, AU3-V8).
- A draft begun on another device and sent from MailCraft is sent with the next Send/Receive instead of waiting in the Outbox, including one an earlier version left there (Microsoft and Exchange server accounts).
- Mail is vouched for only by its own server's word, also on Microsoft 365 and for mail moved onto a server; Safe Senders respect a failed check; server-kept meetings are changed only by their organizer; link warnings cover every layout of a message; a file is listed unless it is a picture the body shows (AU3-11, AU3-12, AU3-13, AU3-14, AU3-15, AU3-V5).
- A remembered password or sign-in is used only for the account it was remembered for, as that account is, a certificate it trusts included; a mailbox where two accounts have the same address asks you to confirm its servers before any is used; Remove all data removes every remembered sign-in it read, and removing an account removes its sign-in under every name it was kept by; Exchange server setup asks before your password goes to a server in your domain other than its Autodiscover server; a change to a meeting in a shared mailbox waits until sending from it is allowed (AU3-02, AU3-03, AU3-18, AU3-19, AU3-V1, AU3-V2).
- A late download of a message no longer changes a draft edited or queued to send meanwhile, and a change waiting through a server renumbering goes to the one matching message or is dropped with a word (AU3-16, AU3-17).
- Nine more kinds of file that run or hand off to a program that runs what is in them are never opened from mail, and a file kind with a non-ASCII letter is asked about before it opens instead of being taken for a harmless one (AU3-V3, AU3-V4).
- Security fixes AU3-24, AU3-25, AU3-23 and AU3-20: a yes to an agent's question now covers only what the question showed; anything that changed while it was asked is refused, and Empty Folder leaves mail and folders that arrived in the meantime. AU3-V6: on Windows and macOS, every file saved from mail, an agent's saves included, is marked as coming from the Internet when the system lets the mark be written; Linux and FreeBSD have no such mark ([GHSA-ppcq-57r6-r2cm](https://github.com/UCS-Care-Group/mailcraft/security/advisories/GHSA-ppcq-57r6-r2cm)).
- A mailbox file that would take more memory to open than MailCraft allows for it on this computer is refused with an error when it is opened, in every form it comes in, instead of using up the memory (AU3-05, AU3-06, AU3-07).
- Reading HTML mail and reopening a draft stay within bounded memory and time (AU3-01, AU3-22) ([GHSA-qwvc-cmh6-9h8x](https://github.com/UCS-Care-Group/mailcraft/security/advisories/GHSA-qwvc-cmh6-9h8x)).
- Safer releases: the signing steps are kept apart from the build (AU3-04).
- A folder that a Microsoft 365 or Exchange server keeps for itself, such as RSS Feeds, can no longer end up in Deleted Items here while the server still has it where it was: once the server says it is one of its own, the folder goes back where the server has it, you are told why, and Delete Folder, Rename and Move are greyed out for it from then on (and refused with the reason when an agent or a script asks). A move or deletion the server turns down for another reason puts the folder back too, rather than stopping Send/Receive on it every time ([#1069](https://github.com/GITHUB_REPOSITORY/issues/1069)).
- An imported `.ics` file no longer hides in your Microsoft 365 calendar without reaching it: when the account's calendar was the only one, an imported appointment went into it as if it were there, was never sent, and nothing offered to send it. It now goes into the calendar **On this computer**, with the bar above the calendar and **Move to Calendar** in its menu offering to move it to your account's calendar; one that an earlier import left behind goes there at the next Send/Receive ([#1050](https://github.com/GITHUB_REPOSITORY/issues/1050)).
- Empty Folder on a folder of many thousands of messages no longer leaves the window not responding: a folder of 200,000 now empties in about a second (it took about an hour), and Delete, Delete Permanently, Archive and Junk of a large selection are as quick. Undo works as it did, and the server is told the same as before ([#1037](https://github.com/GITHUB_REPOSITORY/issues/1037)).
- A server that can't be reached because it shares no encryption with MailCraft (often an old Exchange 2010 offering only CBC cipher suites) now says so, and that its administrator can turn on the AES-GCM suites, instead of a general connection failure ([#977](https://github.com/GITHUB_REPOSITORY/issues/977)).
- Add Account recognises legacy Outlook.com custom domains from their Hotmail MX records and selects Microsoft sign-in instead of guessed IMAP and SMTP settings; owners can keep their custom-domain address after confirming that Microsoft's returned address is an alias of the same mailbox ([#1070](https://github.com/UCS-Care-Group/mailcraft/pull/1070)).
- Connecting Outlook's Favorites for an account whose organisation requires administrator approval for reading mailbox settings now shows the administrator approval message once instead of repeatedly prompting to connect ([#986](https://github.com/GITHUB_REPOSITORY/issues/986)).
- On Linux, a desktop alert for new mail or a reminder now asks the desktop for its own sound for it, so alerts on GNOME, which plays one only when asked, are no longer silent; the desktop's notification settings still decide whether it plays ([#1309](https://github.com/GITHUB_REPOSITORY/issues/1309)).
- Importing mail that is already there no longer duplicates it ([#1401](https://github.com/UCS-Care-Group/mailcraft/issues/1401)): Import and Import a Folder of Mailboxes leave out a message the folder already holds whole (same Message-ID, date, sender, subject and recipients) and say how many were already there. Mail imported into another folder, such as an archive on this computer, still comes in whole. An .mbox or .eml file dropped on the window, or opened from the file manager, now asks first how many messages it would import and where. Mail imported into a folder of an IMAP, JMAP or Exchange server account goes to the local folder Imported, as it already did for a Microsoft account, so it is never mistaken for the server's mail. Export Folder and Save Message As say what they saved. Folder › Remove Imported Duplicates removes the copies earlier imports left beside the server's mail: it asks first with the count, keeps any copy you flagged, categorised, read or made a to-do from, never touches the server's copy, sends nothing to the server, and can be undone until the next Send/Receive.
- Give the conversation buttons in the reading pane more padding and spacing ([#1403](https://github.com/GITHUB_REPOSITORY/issues/1403)). Thanks to [@ferivoq](https://github.com/ferivoq) for reporting it.
- Show the category color on calendar events marked Free, with their hollow edge preserved ([#1398](https://github.com/GITHUB_REPOSITORY/issues/1398)).
- A shared mailbox can be given a name of its own, as an account can: Settings on its card in File › Info, and the folder pane shows that name instead of its address. The name stays on this computer ([#1385](https://github.com/GITHUB_REPOSITORY/issues/1385)).
- Pictures bar: when your mail server did not confirm who a message is from, "Always download pictures from" is now shown greyed out with the reason beside it, instead of being missing, and pointing at either shows the whole reason ([#1347](https://github.com/GITHUB_REPOSITORY/issues/1347), [#1386](https://github.com/GITHUB_REPOSITORY/issues/1386)).
- The mark at the top left of the window is now the MailCraft app icon itself, the same picture the system shows for the program, instead of a flat drawing that looked like another program's ([#1377](https://github.com/UCS-Care-Group/mailcraft/issues/1377)).
- The browser build starts again: since 0.12.0 it stopped at start-up with "time not implemented on this platform" ([#1337](https://github.com/GITHUB_REPOSITORY/issues/1337)).
- An organisation's own Exchange 2010 server can be added as an Exchange server account, and its mail is read and marked: MailCraft asks for the newest version of the service the server knows, leaves out the preview and the follow-up flag that Exchange 2010 doesn't have, asks for each message's recipients separately, and names a message with its change key when it changes it ([#1349](https://github.com/GITHUB_REPOSITORY/issues/1349)).
- An IONOS account now offers "Always download pictures from" a sender or a domain, and sender images, for mail its servers confirm came from that sender ([#1311](https://github.com/UCS-Care-Group/mailcraft/issues/1311)): MailCraft didn't recognise the name IONOS signs its checks with, so it never counted any IONOS mail as confirmed.
- A repeating meeting in a time zone whose clocks jump over midnight (for example America/Nuuk on the last Saturday of March, or Santiago and Havana on the night summer time begins), with the occurrence on that day skipped, no longer comes back with the following day's occurrence skipped instead when it is exported or sent as an invitation and read again. A time in such a jump in an invitation that defines its own time zone is no longer reported as a time zone defined otherwise than its name.
- A large mailbox takes far less memory and disk: the header lines of a message that nothing in MailCraft reads by name (the trace, spam filters' reports and signatures Microsoft 365 writes on every message, often several kilobytes) are kept beside the mailbox file and read only by View Source and what writes a message whole. On a copy of one real mailbox of 66,000 messages, the mailbox file went from 738 MB to 208 MB, the memory held after opening from 1.45 GB to 0.6 GB, and opening from 2.8 s to 0.8 s. The first time this version opens your mailbox it writes the mailbox file anew and keeps the old one beside it as `<file>.before-<version>`, as large as the old file was (hundreds of megabytes for a large mailbox); earlier versions of MailCraft don't open the new file, only that kept one. Once this version has opened your mail and you don't mean to go back to an earlier one, the kept file can be deleted.
- Opening and changing many messages no longer keeps their bodies and attachments in memory through the steps Undo can take back, for Microsoft, Exchange and JMAP accounts too: what the memory budget lets go of, the Undo and Redo steps let go of too, and Undo reads it from disk again when it is wanted ([#1340](https://github.com/GITHUB_REPOSITORY/issues/1340)).
- MailCraft keeps less in memory for showing things again quickly: at most 96 MB of picture textures (was 160 MB), 48 MB and 150 of the pictures downloaded from the web (was 96 MB and 300), 300 senders' pictures (was 1,000) and 64 MB of content read from disk (was 128 MB). What is on screen is always kept ([#1340](https://github.com/GITHUB_REPOSITORY/issues/1340)).
- MailCraft lets go of memory once its window has been minimised, or wholly covered, for three minutes: the pictures, the laid-out messages, the message fonts and the bodies and attachments read from disk (except those of messages open in a window, selected or being written) go, and come back from disk when they are shown again. Nothing goes while a Send/Receive, a save, an import or a sending is under way ([#1340](https://github.com/GITHUB_REPOSITORY/issues/1340)).
- [#1271](https://github.com/UCS-Care-Group/mailcraft/pull/1271): Turning Close to system tray off also removes an icon whose startup finishes while the tray is being removed.
- New mail on a mail-server (IMAP) account shows sooner in Send/Receive: the Inbox is read first, before the folder list and the other folders. (#276)
- Send/Receive on a mail-server (IMAP) account no longer opens and lists every folder each time: a folder whose message count, unread count and next UID are what they were when it was last read is passed over, so an account with dozens of folders (Gmail labels) finishes sooner. Every folder is read in full once an hour, so a change that no count shows (a star set in another program) arrives within the hour. (#276)
- When a virus scanner takes away part of a message as it is saved ([#1311](https://github.com/UCS-Care-Group/mailcraft/issues/1311)), the rest of the mailbox is still saved and mail can still be sent; that part shows as unavailable. Before, every save failed from then on.
- When a virus scanner such as Bitdefender refuses part of a message on Windows with "access denied" ([#1311](https://github.com/UCS-Care-Group/mailcraft/issues/1311)), MailCraft waits a few seconds in case it lets go, then saves the rest of the mailbox without that part, so mail can still be sent. Before, every save failed and nothing was sent.
- Keep Mail quick actions clear of the floating scrollbar and match its overlay style in People and Tasks on macOS ([#1272](https://github.com/GITHUB_REPOSITORY/issues/1272)).
- Ctrl+Shift+V (Cmd+Shift+V on a Mac) and Ctrl+Shift+Y ask which folder in Move Items and Copy Items, instead of saying that a folder is required ([#1176](https://github.com/GITHUB_REPOSITORY/issues/1176)).
- The row with the search box at the top of the window is lower (except in macOS' integrated title bar), so the message list and the reading pane get more room ([#1158](https://github.com/GITHUB_REPOSITORY/issues/1158)).
- Italian: the whole interface is translated; 1,063 of its texts were shown in English ([#1251](https://github.com/GITHUB_REPOSITORY/issues/1251)).
- In Flatpak, `mailcraft-cli mcp --connect` could not find the running app's control key because the key file was named after each Flatpak instance; it is now named after the control port, so the bridge finds it. ([#1199](https://github.com/UCS-Care-Group/mailcraft/issues/1199))
- In the Flatpak under Wayland, pasting a picture (a screenshot, "Copy Image") or formatted text into a message being written did nothing or came in as plain text; they are now read through the window's own Wayland clipboard, with no extra permission for the sandbox. ([#1217](https://github.com/UCS-Care-Group/mailcraft/issues/1217))
- A message window an agent opened (`ui.openWindow`) while the main window was minimized could close MailCraft when the main window was restored (macOS); the window now waits, still open, until the main window is on screen. ([#1224](https://github.com/UCS-Care-Group/mailcraft/issues/1224))
- Align folder pane labels and highlights, keep compose and reading headers usable in narrow panes, and show event titles first in compact Month view ([#1213](https://github.com/GITHUB_REPOSITORY/issues/1213)).
- An Exchange server account that signs in with NTLM now syncs with servers that keep a sign-in for one request only (IIS sending `Persistent-Auth: false`), instead of stopping every Send/Receive with "The server turned down the sign-in" although the user name and password were right ([#1085](https://github.com/GITHUB_REPOSITORY/issues/1085)).
- A draft you send from a Microsoft 365 or Outlook.com account, a shared mailbox's too, no longer turns up in Drafts again for a while as if it hadn't gone, where it could be sent a second time: it is in Sent Items as soon as Microsoft has taken it, and stays the one message there ([#1160](https://github.com/GITHUB_REPOSITORY/issues/1160)).
- A name that ends in a quote, such as `Ada "Countess"`, keeps its closing quote when the address is read back, instead of losing it ([#1045](https://github.com/UCS-Care-Group/mailcraft/pull/1045)).
- A group whose name holds an unclosed `[`, such as `[EXT Team: ada@example.org;`, again gives its members instead of one address made of the whole text; a `[` now starts a domain literal only right after `@`.
- On Debian, Ubuntu and Linux Mint, whose authorities are for web sites only, S/MIME signers from public authorities are verified now: where the system has no bundle of authorities for mail, MailCraft reads the roots Mozilla trusts for mail from NSS's own list (`libnssckbi.so`, part of `libnss3`), leaving out any root Mozilla distrusts for mail ([#1121](https://github.com/GITHUB_REPOSITORY/issues/1121)).
- An Exchange server account shows its folders inside the folders they are in, as the server has them, rather than all at the top in one list; an account set up before reads its folder list once afresh at the next Send/Receive of all folders, and its folders move into place ([#1108](https://github.com/GITHUB_REPOSITORY/issues/1108)).
- Check Calendar Connection and Remove MailCraft's Data show their whole report, up to 60% of the window's height before it scrolls, with Copy and Close right under its last line instead of below an empty band ([#1079](https://github.com/GITHUB_REPOSITORY/issues/1079)).
- The note on the ribbon's Help tab is shown in your language when it has a translation ([#1003](https://github.com/GITHUB_REPOSITORY/issues/1003)).

**Public beta.** For Microsoft accounts (personal, or work or school) MailCraft is a working mail, calendar and contacts program, kept in step with Outlook on the web; keep Outlook to hand while you try it, and tell us in an issue if anything is lost or out of step. Much of what a daily mail program needs is still to come, and other kinds of account are welcome but not part of the beta. What works is in the [README](https://github.com/GITHUB_REPOSITORY#what-works-today).

MailCraft for Windows, macOS, Linux, FreeBSD and the web. Every file is listed with its SHA-256 in `SHA256SUMS.txt`.

| Platform | File | |
|---|---|---|
| Windows 10/11 (x64, x86, ARM64) | `mailcraft-<ver>-windows-<arch>.msi` | Installer for all users: Program Files\MailCraft and the Start menu; offers MailCraft for `mailto:` links and for `.eml`, `.ics` and `.vcf` files without taking them over (choose it in Settings › Default apps); uninstall from Installed apps. `mailcraft-cli.exe` is installed next to the app. |
| | `mailcraft-<ver>-windows-<arch>-portable.zip` | Portable: unzip anywhere and run `mailcraft.exe`; includes `mailcraft-cli.exe`. Registers nothing. |
| macOS 11+ (Apple silicon and Intel) | `mailcraft-<ver>-macos-universal.dmg` | Drag MailCraft to Applications. |
| | `mailcraft-cli-<ver>-macos-universal.zip` | The command-line tool and MCP server alone. |
| Linux x86_64 and aarch64 (glibc 2.35+) | `mailcraft-<ver>-linux-<arch>.AppImage` | `chmod +x` and run (if it does not start, add `--appimage-extract-and-run`). The `.zsync` next to it enables delta updates. |
| | `mailcraft-<ver>-linux-<arch>.deb` / `.rpm` | `sudo apt install ./mailcraft-*.deb` or `sudo dnf install ./mailcraft-*.rpm`. |
| | `mailcraft-<ver>-linux-<arch>.flatpak` | `flatpak install --user mailcraft-*.flatpak` (the freedesktop runtime comes from Flathub). |
| | `mailcraft-<ver>-linux-<arch>.tar.gz` | `bin/mailcraft`, `bin/mailcraft-cli`, the desktop entry, metainfo and icons under `share/`. |
| FreeBSD 15 (x86_64) | `mailcraft-<ver>-freebsd-x86_64.tar.gz` | The two programs, the desktop entry and the icons. |
| Any modern browser | `mailcraft-web-<ver>.tar.gz` | The app as a static site (WebAssembly). From a browser it reaches JMAP servers only, to read ([docs/jmap.md](https://github.com/GITHUB_REPOSITORY/blob/main/docs/jmap.md)): bring other mail in with File › Import. |

MailCraft keeps your mailbox in its settings folder and saves as you go; one window per mailbox. With a Microsoft 365 or Outlook.com account you sign in on Microsoft's page, and the sign-in is kept by the system's credential store (Windows, macOS, and the Secret Service of GNOME Keyring or KWallet on Linux). What works, and how far each part is from Outlook, is in the [README](https://github.com/GITHUB_REPOSITORY#what-works-today) and in `docs/gaps.md`.

The builds are not signed with a publisher certificate yet: Windows SmartScreen and macOS Gatekeeper will ask before running them.
