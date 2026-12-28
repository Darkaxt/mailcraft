"""Probe only: one document engine's sources, prepared as prepare-workers.py does it, for a Linux builder."""
import hashlib, importlib.util, json, pathlib, sys, tomllib, urllib.request
engine, scratch = sys.argv[1], pathlib.Path(sys.argv[2]).resolve()
here = pathlib.Path("native/craft-content").resolve()
spec = importlib.util.spec_from_file_location("pw", here / "prepare-workers.py")
pw = importlib.util.module_from_spec(spec); spec.loader.exec_module(pw)
app = next(a for a in json.loads((here / "sources.json").read_text("utf-8"))["apps"] if a["engine"] == engine)
def get(url, name):
    to = scratch / "archives" / name; to.parent.mkdir(parents=True, exist_ok=True)
    urllib.request.urlretrieve(url, to); return to
shared = scratch / "contract"; pw.contract(shared)
source = scratch / "sources" / engine
pw.extract(get(app["donor"]["sourceUrl"], app["donor"]["sourceArchive"]), app["donor"]["sourceSha256"], source)
workspace = tomllib.loads((source / "Cargo.toml").read_text("utf-8"))
bridge = source / "apps/mailcraft-content"
pw.write(bridge / "Cargo.toml", pw.bridge_manifest(app, workspace, shared))
for original, name in ((here / "worker.rs", "main.rs"), (here / "extraction.rs", "extraction.rs"), (here / app["adapter"]["path"], "engine.rs")):
    pw.write(bridge / "src" / name, original.read_bytes())
if engine == "figcraft":
    f = source / "crates/pathops/src/budget.rs"; b = f.read_bytes()
    assert b.count(b"i.isolate_lowest_one()") == 2
    f.write_bytes(b.replace(b"i.isolate_lowest_one()", b"(i & i.wrapping_neg())"))
if app.get("fonts"):
    pw.extract(get(app["fonts"]["archiveUrl"], app["fonts"]["archive"]), app["fonts"]["archiveSha256"], scratch / "fonts" / engine)
    size = sum(p.stat().st_size for p in (scratch / "fonts" / engine).rglob("*") if p.is_file())
    print(f"fonts: {size/1e6:.1f} MB unpacked")
print("prepared", engine)
