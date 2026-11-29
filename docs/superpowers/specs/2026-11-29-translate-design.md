# Translate mail on this PC (fork, 0.12.50)

Owner's request (2026-11-28/29): a translate button. Translation happens on this PC only. The language support is dynamic:
- Detect each mail's language.
- When it is neither English nor Spanish, show a floating translate icon.
- On click, download whatever pack is missing and translate into the destination language.
- A settings page picks the destination. Everything else is automatic.

## Approaches
- **translateLocally (Bergamot/Marian) as a helper process, Mozilla Firefox Translations packs** — chosen. MIT engine, prebuilt for Windows. Packs cover 59 languages to and from English. Any pair goes through English automatically. HTML is kept.
- Rust inference with candle and OPUS-MT models — rejected. Each model is about 300 MB, it is slower on a CPU, and it would add a large compile to the workspace.
- A cloud service — rejected by the owner (on-PC only).

## Design
- **Detection (UI, pure Rust):** `whatlang` (MIT) runs on the body text (`text_of`, first 4 KB). The result is used only when whatlang says it is reliable. It is cached per message id and mapped to Mozilla's codes; Mandarin is taken as `zh-Hans`.
- **Offer:** the icon appears in the reading pane's corner tool bar when all of these hold:
  - the detected language is not the destination;
  - it is not in "Languages I read" (default English and Spanish);
  - a pack chain exists;
  - the host offers translation (absent on the web).
- **Click / `ui.translate`:**
  - The host downloads what is missing, then translates the message's HTML (HTML mode) or its text.
  - A bar under the header says "Translated from Russian to English · Show original".
  - While it works, the bar shows progress (the download's MB).
  - On error, it shows why and offers Try again; nothing is retried on its own.
- **The translated copy** is a clone of the message with only its body replaced. It is rendered by the ordinary reading view, so nothing in it runs and pictures follow the same rules. Reply, forward and the mailbox keep the original.
- **Host (apps/mailcraft):**
  - **Pinned list:** the pack list is in `translation-packs.json`, generated from Mozilla Remote Settings: per pair, the newest released version with filename, size, sha256 and CDN location.
  - **Downloads:**
    - Files come only from `firefox-settings-attachments.cdn.mozilla.net`.
    - The engine comes only from GitHub, from this fork's release `translate-engine-0.0.2`, with a pinned sha256.
    - Everything goes through `mailcraft_net::update_download::download_pinned`: HTTPS only, allowed hosts only, size cap, carry-on.
    - A file is put in place only when its hash matches.
  - **Storage:** `<mailbox>.translation/` next to the mailbox (`engine/` plus one folder per pack with `config.intgemm8bitalpha.yml` and `model_info.json`).
  - **Process:** one fresh engine process per translation, `-p` (4-byte length-prefixed JSON), working directory set to the packs folder, no window. A request has a 120 s limit, and a fresh process avoids the engine's crash when it switches pairs.
- **Settings › Translation (File › Options):**
  - destination language (default English);
  - "Languages I read" checklist (default English and Spanish);
  - the packs downloaded and their size, with "Remove downloaded packs".
- **Privacy:** no mail text leaves the PC. Downloads name only the pack's file. Working offline: only packs already there are used.

## Left to the builder
The exact icon drawing, the wording of errors and the threads cap of the engine (its default).
