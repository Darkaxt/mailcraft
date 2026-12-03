# ControlD classification of links and mail (fork)

Owner requests: 2026-11-11 (link icons), refined 2026-12-03 (row label; "Both" sources; "Worst of sender +
links, but lets be smart about it. If there are other links, just because there is a facebook or twitter link
close to the signature don't flag it as Social"). Wanted by Christmas 2026.

## Intent

He uses ControlD as his DNS filter (this PC resolves through 76.76.2.22). He wants to see in MailCraft how
ControlD sees what a mail points to: a small icon beside each link in the reading pane, and a classification
label on each row of the mail list, so dangerous or unwanted mail stands out before he opens or clicks.

## Sources (both, owner's choice)

1. **ControlD free resolvers** (documented, no account; docs.controld.com/docs/free-dns). DoH
   `https://freedns.controld.com/{p1,p2,p3,family}` (RFC 8484 wire format). A blocked domain answers A
   `0.0.0.0` (probed 2026-12-03: doubleclick.net blocked from p2 on, resolved on p0/p1). Cumulative
   resolvers, so the first resolver that blocks names the security category:
   p1 → Malware, p2 → Ads & Tracking, p3 → Social, family → Adult. None blocks → no security category.
2. **Dragonfly** (ControlD's beta classifier; undocumented endpoint used by its own web tool,
   controld.com/tools/dragonfly-url-filtering; owner accepted the risk). No auth.
   - `GET https://api.dragonfly.controld.com/api/v1/domains/{domain}` →
     `{"body":{"status":"complete"|"in_progress"|"error","features":{"classification":{"categories":[{id,name,
     confidence,confidenceLabel,dangerous,sensitive,reasoning}]}}},"success":true}`. `in_progress`: ask again
     later (no SSE stream needed).
   - `GET /api/v1/categories` (id → name, dangerous, sensitive) and `/api/v1/category-groupings` (groups such as
     media, commerce, info with categoryIds) for the icon of a category.
   - HTTP 429 with `resetAt`: stop asking Dragonfly until then (whole app, not per domain).
   - It can disappear or refuse at any time: the feature must keep working on the resolvers alone, quietly.

## What is asked, and when

- The registrable domain (eTLD+1, the existing public-suffix logic in model folder_sites/sender code), never the
  full URL, path or query. The sender's domain is From's (the SimpleLogin original sender when there is one).
- Link domains: the links the reader already finds in a message (HTML anchors and plain-text URLs); a tracking
  redirector is classified as itself (its domain), not followed.
- Cache per domain in the app's own storage (not a request per view): resolver answers for 24 h, Dragonfly
  `complete` answers for 30 days, `in_progress` retried after a few minutes, failures backed off. Requests are
  rate-limited and run in the background; the UI never waits on them.
- Rows: domains of the rows on screen (and new mail on arrival) are queued. Reader: the open message's link and
  sender domains first.
- Feature switch: Options (Privacy/Mail) "Classify links with ControlD", engine default OFF (fork rule: features
  default OFF); the agent turns it on for the owner after install. The option text says that link and sender
  domains (not addresses or full links) are sent to ControlD. Off → no requests at all, nothing shown.
- No request for mail that the sender-image privacy rules exclude (follow crates/net/src/pictures.rs and the
  sender image code's rules on which mail may cause network requests).

## What is shown

- **Link icon** (reading pane): a small icon right after each link, by category: security categories first
  (Malware/Phishing or Dragonfly `dangerous`: red shield; Adult/`sensitive`: 18+ mark; Ads & Tracking: eye;
  Social: people), otherwise the Dragonfly grouping's icon (media, commerce, info, …). Tooltip:
  "ControlD: <category> (<confidence label>)", the Dragonfly reasoning on a second line, and "Blocked by ControlD
  <resolver>" when a resolver blocks it. Unknown/pending: no icon.
- **Row label** (mail list): one small pill beside the existing match-label pills, the label text the category
  name, coloured by severity (danger red, sensitive amber, neutral grey). Clean, unknown or pending: none.

## Row label rule ("be smart")

Label = the sender domain's category (security category if a resolver blocks it, else Dragonfly's top category
with confidence high/medium), raised by a link only when that link is worse in a way that matters:
- a link raises it only for Malware/Phishing/`dangerous` or Adult/`sensitive`;
- Social and Ads & Tracking links never raise it (signature social buttons, newsletter tracking redirectors);
  they still get their link icon in the reader;
- severity order: dangerous > sensitive/Adult > Ads & Tracking > Social > neutral Dragonfly category.
So a shop newsletter with a Facebook button shows "Shopping"; a mail from facebook.com shows "Social"; any mail
with a phishing link shows "Phishing".

## Not in scope

Blocking or rewriting links, reporting misclassifications to ControlD, using his ControlD account/API key,
MCP tools for it.

## Left to the builder

Storage of the cache (mirror the sender-image cache), the DoH client (reuse crates/net dns/https code), icon
drawing (theme tokens, egui painter like the existing pills), batching sizes, exact back-off numbers, tests.
