#!/usr/bin/env python3
"""Prints the licences of the libraries built into `hub` for a target."""
import json
import pathlib
import re
import subprocess
import sys

meta = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version=1", "--filter-platform", sys.argv[1]]))
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
used, todo = set(), [meta["resolve"]["root"]]
while todo:
    i = todo.pop()
    if i not in used:
        used.add(i)
        # (what only tests need is not in the program)
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] != "dev" for k in d["dep_kinds"])]

print("hub is built with these libraries:\n")
packages = sorted((p for p in meta["packages"] if p["id"] in used and p["name"] != "underhub"), key=lambda p: p["name"])
texts = {}
for p in packages:
    print(f"  {p['name']} {p['version']}  {p['license'] or 'see below'}  {p['repository'] or ''}")
    for f in sorted(pathlib.Path(p["manifest_path"]).parent.iterdir()):
        if f.is_file() and re.match(r"(?i)(licen[cs]e|copying|copyright|notice|unlicense)", f.name):
            texts.setdefault(f.read_text(errors="replace").strip(), []).append(f"{p['name']} {p['version']}")
for text, names in texts.items():
    print("\n" + "=" * 78 + "\n" + ", ".join(names) + "\n" + "=" * 78 + "\n\n" + text)
