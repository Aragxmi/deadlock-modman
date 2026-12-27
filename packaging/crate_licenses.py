"""Print the licenses of all Rust crates that are in the app."""

import json
import re
import subprocess
from pathlib import Path

meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--format-version=1", "--filter-platform=x86_64-unknown-linux-gnu"]))
tree = subprocess.check_output(
    ["cargo", "tree", "-e", "normal", "--prefix", "none", "--target", "x86_64-unknown-linux-gnu", "-f", "{p}"], text=True)
used = {tuple(line.split()[:2]) for line in tree.splitlines()}
texts: dict[str, tuple[str, list[str]]] = {}
print("The app contains these Rust crates:\n")
for p in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
    if (p["name"], "v" + p["version"]) not in used or not p["source"]:
        continue
    print(f"{p['name']} {p['version']}: {p['license'] or 'see below'}. {p['repository'] or ''}")
    for f in sorted(Path(p["manifest_path"]).parent.iterdir()):
        if f.is_file() and re.match(r"(?i)(licen[cs]e|copying|notice|copyright|unlicense)", f.name):
            body = f.read_text("utf-8", "replace").strip()
            texts.setdefault(re.sub(r"\s+", " ", body), (body, []))[1].append(p["name"])
for body, names in texts.values():
    print("\n" + "=" * 78 + f"\n{', '.join(names)}\n" + "=" * 78 + f"\n\n{body}")
