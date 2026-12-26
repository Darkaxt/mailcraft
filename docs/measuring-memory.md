# Measuring what the desktop program keeps in memory

> **Last reviewed:** 2026-12-26 · **Last updated:** 2026-12-26 · **Change:** new

(The fork.) How to find what holds memory in a running MailCraft on Windows, and what past
measurements showed. Measure before changing anything: several changes that looked right saved nothing.

## Steps

1. Note the private bytes, the working set and the peak working set about five minutes after the
   mailbox has opened, and again after an hour. Compare the same moment before and after a change.
2. Read `file.info` (its `memory` part) for the program's own counts: `deadLinks`, the parked
   archive, the word index.
3. Take a dump of a clone, so the window isn't held up: `procdump -r -ma <pid> <file.dmp>`. A dump
   holds mail: keep it on the machine and delete it afterwards.
4. Read the dump offline with `cdb -z <file.dmp>`: `!heap -s`, then `!heap -stat -h <heap>` for the
   sizes that take the most. Walking the live process instead is far too slow, and some builds of
   `cdb` have no `!heap -flt`.
5. Match a size to its type (`size_of`), and count the live values before calling the rest a leak:
   free blocks that the heap keeps for reuse look the same.

## What to watch for

- An `Arc` that only `Weak` handles still name keeps its whole allocation. Parking the Local archive
  saved nothing until those handles were let go of.
- Content that was read once and paged out counts little in the working set; a smaller cache for it
  hardly shows.
- `wgpu`'s `MemoryHints::Performance` reserves large blocks at the start; the program asks for
  `MemoryUsage` (`apps/mailcraft/src/graphics.rs`).
- Each SQLite connection has a page cache of its own (`WRITER_CACHE_KIB`, `READER_CACHE_KIB` in
  `crates/engine/src/content_index/db.rs`).
- Fallback fonts are read whole: they are loaded when a character first needs them.
- A pass over every message at the start unpacks the parked archive. The log says why each time.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-12-26 | new | The method and the findings of the memory work of 2026-11. |
