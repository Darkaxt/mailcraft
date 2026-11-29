# SPDX-FileCopyrightText: MailCraft contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Write apps/mailcraft/src/translation-packs.json from Mozilla's Remote Settings list of
Firefox Translations models: for every pair, the newest released version (no alpha, no channel
filter), each file with its size, SHA-256 and CDN location. Run by hand to take in new packs."""
import json, re, sys, urllib.request
from pathlib import Path

LIST = "https://firefox.settings.services.mozilla.com/v1/buckets/main/collections/translations-models/records"
OUT = Path(__file__).resolve().parents[2] / "apps" / "mailcraft" / "src" / "translation-packs.json"

def key(v):
    return tuple(int(x) for x in v.split("."))

def main():
    records = json.load(urllib.request.urlopen(LIST, timeout=60))["data"]
    by = {}
    for r in records:
        # What Firefox on a desktop's release channel takes: no filter, or one that keeps a pack
        # off Android's release alone.
        f = (r.get("filter_expression") or "").strip()
        if (f and f != "env.appinfo.OS != 'Android' || env.channel != 'release'") or not re.fullmatch(r"\d+(\.\d+)*", r["version"]):
            continue
        by.setdefault((r["fromLang"], r["toLang"], r["version"]), {})[r["fileType"]] = r["attachment"]
    best = {}
    for (src, trg, ver), files in by.items():
        if "model" not in files or "lex" not in files or not ("vocab" in files or ("srcvocab" in files and "trgvocab" in files)):
            continue
        if (src, trg) not in best or key(ver) > key(best[(src, trg)][0]):
            best[(src, trg)] = (ver, files)
    pairs = []
    for (src, trg), (ver, files) in sorted(best.items()):
        pairs.append({"from": src, "to": trg, "version": ver, "files": [
            {"kind": kind, "name": a["filename"], "size": a["size"], "sha256": a["hash"], "location": a["location"]}
            for kind, a in sorted(files.items())]})
    OUT.write_text(json.dumps({"source": LIST, "pairs": pairs}, indent=0, ensure_ascii=True) + "\n", encoding="utf-8", newline="\n")
    print(len(pairs), "pairs ->", OUT, file=sys.stderr)

if __name__ == "__main__":
    main()
