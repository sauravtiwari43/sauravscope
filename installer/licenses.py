"""Collects the licence texts of every library inside the app.

Pass the target to look at and, if needed, another output file.
"""
import json
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parent.parent
target = sys.argv[1] if len(sys.argv) > 1 else "x86_64-pc-windows-gnu"
output = Path(sys.argv[2]) if len(sys.argv) > 2 else root / "THIRD-PARTY-LICENSES.txt"
meta = json.loads(subprocess.run(
    ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target],
    cwd=root, capture_output=True, check=True, encoding="utf-8").stdout)
tree = subprocess.run(
    ["cargo", "tree", "--locked", "-e", "normal", "--target", target, "--prefix", "none", "-f", "{p}"],
    cwd=root, capture_output=True, check=True, encoding="utf-8").stdout
used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
texts: dict[str, list[str]] = {}
missing = []
for p in sorted(meta["packages"], key=lambda p: p["name"]):
    if p["name"] == "sauravscope" or (p["name"], "v" + p["version"]) not in used:
        continue
    label = f'{p["name"]} {p["version"]} ({p["license"]})'
    folder = Path(p["manifest_path"]).parent
    found = [f for f in sorted(folder.iterdir()) if f.is_file()
             and f.name.lower().startswith(("license", "licence", "copying", "notice", "unlicense"))]
    if not found:
        missing.append(f'{label}  {p.get("repository") or ""}')
    for f in found:
        texts.setdefault(f.read_text("utf-8", "replace").strip(), []).append(f"{label}: {f.name}")
for f in sorted((root / "assets/fonts").glob("*-OFL.txt")):
    texts.setdefault(f.read_text("utf-8").strip(), []).append(f"{f.stem.removesuffix('-OFL')} font (OFL-1.1)")
out = ["SauravScope includes the following open-source libraries and fonts.\n"]
for text, users in texts.items():
    out += ["=" * 78, *users, "-" * 78, text, ""]
if missing:
    out += ["=" * 78, "These packages state their licence but ship no licence file:", *missing, ""]
output.write_text("\n".join(out), "utf-8")
print(len(texts), "licence texts;", len(missing), "packages without a file")
