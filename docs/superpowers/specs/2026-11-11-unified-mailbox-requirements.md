# Unified mailbox, reader and search: the owner's requirements (fork)

From the owner's review of 0.11.3 on 2026-11-11. What is built is recorded in the releases, not here.

## Folder pane
- A "Unified mailbox" root at the top, not named after an account. It holds the unified Inbox, the filing folders and the search folders. A + button beside it makes a new search folder.

## Where a message came from
- A stripe at the row's left edge in a strong, saturated account or alias colour; pale colours all look white.
- A setting beside the list's sort menu switches between Stripe and Full row and is remembered. Colours are set by right-clicking an account or alias.

## Reader
- Remote pictures of classified mail that is not junk load by default, as in a browser. Trackers are found and blocked before anything is fetched, on strong signals: known tracker hosts and paths, 1x1, hidden or tiny declared sizes, open-tracking endpoints of mailing services. A random-looking address alone is a weak signal.
- "Message appearance" is a small menu floating over the message, not a toolbar row, with an icon that switches between the rendered message and its source. The source looks finished: coloured, never seemingly cut off.

## Search
- Several words first narrow to messages that contain all of them, then match inside those. Plain text, any case, parts of words by default, with Match case, Match whole word and Regex switches at the right end of the field, beside `from:` and `has:`.
- Each result shows a score from 0 to 100: 100 times the length of the searched word divided by the length of the matched word, the best place per word, averaged over the words. "By relevance" sorts by it; a tie goes to the subject before the body, then to the newest. A tooltip explains the match.
