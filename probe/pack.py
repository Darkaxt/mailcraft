"""Probe only: MailCraft's Spanish-English pack, checked, with the settings file translate.rs writes."""
import hashlib, json, pathlib, re, sys, urllib.request
out = pathlib.Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
pack = next(p for p in json.load(open("apps/mailcraft/src/translation-packs.json"))["pairs"] if (p["from"], p["to"]) == ("es", "en"))
names = {}
for f in pack["files"]:
    b = urllib.request.urlopen("https://firefox-settings-attachments.cdn.mozilla.net/" + f["location"]).read()
    assert hashlib.sha256(b).hexdigest() == f["sha256"], f["name"]
    (out / f["name"]).write_bytes(b); names[f["kind"]] = f["name"]
text = re.search(r'"(relative-paths: true.*?quiet.*?)",\n', open("apps/mailcraft/src/translate.rs", encoding="utf-8").read(), re.S).group(1).replace("\\n", "\n")
for old, new in (("{}", names["model"]), ("{src}", names["vocab"]), ("{trg}", names["vocab"]), ("{}", names["lex"])): text = text.replace(old, new, 1)
(out / "config.intgemm8bitalpha.yml").write_text(text); print(text)
