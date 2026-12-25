# Upstream's mailbox encryption, working in the fork

Owner, 2026-12-25: a sync must deliver upstream's features. Upstream 0.19.0 can keep the mailbox encrypted (File › Info › Encryption). The fork had it switched off, because three things only the fork keeps beside a mailbox would have stayed readable.

## Requirements

- **R1** File › Info offers encryption as upstream does. It is off until the owner turns it on, by his own clicks.
- **R2** Content files kept compressed (`<hash>.z`) are converted and then removed like plain ones. One that is damaged stops the conversion, as damaged plain content does; none is taken for gone.
- **R3** An encrypted mailbox has a content index, and that index is encrypted, with its log and journal, under a key made from the mailbox's key. Search works as in a plain mailbox once the index is made.
- **R4** The verdicts of attachment scans are encrypted with the mailbox, and survive the change in both directions.
- **R5** After encryption is turned on, no index or scans file in the clear stays unsaid: it is removed, or listed in File › Info. Turning it off removes the encrypted ones.
- **R6** Without the mailbox's key nothing is written in the clear beside it.
- **R7** A mailbox that is not encrypted behaves and performs as before, and its existing index is used as it is.

## Design

- `crates/sqlite` builds SQLite3 Multiple Ciphers 2.8.0 (SQLite 3.54.1), ChaCha20-Poly1305 its default and the only cipher used (AES-256 is built too: the amalgamation keeps its shared definitions under the AES ones). `rusqlite` gives its bindings only (`in_gecko`).
- `crates/engine/src/store_beside.rs` names the index and the scans in both forms, opens and seals the scans, and gives the index its place and key.
- `store_convert.rs` reads `.z` files, has the scans written in the new form and read back before the mailbox file changes (a failure stops the conversion and leaves everything as it was), removes the other form's files and lists what stays. Compression in the background waits while a conversion runs.
- The index is made again rather than converted: it is derived, and a copy of it would need its size once more on the disk.
- The window closes the index before it asks for a conversion, and opens it again after.

## Rulings

- Content is not compressed inside an encrypted mailbox: its files stay upstream's format, so either program opens them. It takes more room; the conversion says so beforehand when there isn't enough.
- An encrypted index that its key doesn't open is replaced: only MailCraft writes under that name, nobody can read it, and it is derived.
- A file by the plain index's name that is not an index of ours (its header says which application a SQLite file is of) is never removed. File › Info lists it beside an encrypted mailbox.
- Scans that are there in the other form before a conversion begins (put back from a copy, say) are not that conversion's: they are moved aside (`<file>.scans.json.aside-<time>`) and listed beside an encrypted mailbox.
- `mailcraft-cli run --index` holds the lock of every mailbox it indexes, and doesn't index one that can't be locked. The window still changes the encryption where there are no locks to be had, as upstream does: nothing else indexes there.
- The windowless mode never writes what the settings keep sealed. A search made in it isn't remembered.
- File mapping (`mmap`) is off for an encrypted index: mapped pages would be read as they are on the disk.
- Attachments are still unpacked for indexing into the system's temporary folder and removed after each. The threat model says so.

## Review focus

1. A mailbox where most content is `.z`: every message still opens after turning encryption on, and after turning it off.
2. The conversion is stopped or fails half way: the plain index and `.z` files are still there and used.
3. The index file is held open by another program while it is to be removed: File › Info lists it.
4. Too little room: the estimate counts what `.z` files hold, not their size on the disk.
5. A plain mailbox updated from 0.19.0 keeps its index without making it again.
