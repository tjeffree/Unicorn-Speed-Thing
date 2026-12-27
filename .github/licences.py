"""Writes the credits, and the licence of every library built into the exe, to one file that goes with it."""

import json
import subprocess
import sys
from pathlib import Path

command = "cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-gnu"
data = json.loads(subprocess.run(command.split(), capture_output=True, check=True).stdout)
packages = {p["id"]: p for p in data["packages"]}
nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
game = data["resolve"]["root"]

# What the game needs to run, and not what only helps to build it.
used, waiting = set(), [game]
while waiting:
    node = waiting.pop()
    if node not in used:
        used.add(node)
        waiting += [d["pkg"] for d in nodes[node]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

# Many libraries share a text word for word, so each text is written once, under all their names.
NAMES = ("LICEN", "COPYING", "NOTICE", "UNLICENSE")
texts = {}
for p in (packages[i] for i in used - {game}):
    name = f"{p['name']} {p['version']}"
    folder = Path(p["manifest_path"]).parent
    files = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.upper().startswith(NAMES)]
    for f in files:
        texts.setdefault(f.read_text("utf-8", "replace").strip(), []).append(name)
    if not files:
        texts.setdefault(f"{p['license']}. See {p['repository']}", []).append(name)

parts = [Path(f).read_text("utf-8").strip() for f in ("docs/CREDITS.md", "assets/fonts/OFL-Rajdhani.txt")]
parts += [f"{', '.join(sorted(names))}\n\n{text}" for text, names in sorted(texts.items(), key=lambda t: sorted(t[1]))]
Path(sys.argv[1]).write_text(f"\n\n{'=' * 100}\n\n".join(parts) + "\n", "utf-8")
