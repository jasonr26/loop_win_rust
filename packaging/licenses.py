"""Prints the licenses of all crates that end up in the program."""

import json
import pathlib
import subprocess
import sys

metadata = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", sys.argv[1]], encoding="utf-8"
    )
)
packages = {p["id"]: p for p in metadata["packages"]}
nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}

# Follows what the app needs at run time, not what only builds or tests it
waiting = [i for i, p in packages.items() if p["name"] == "loopwin"]
needed = set()
while waiting:
    i = waiting.pop()
    if i not in needed:
        needed.add(i)
        waiting += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

out = []
for p in sorted((packages[i] for i in needed), key=lambda p: (p["name"], p["version"])):
    if p["source"] is None:
        continue
    out.append("=" * 70)
    out.append(f"{p['name']} {p['version']}  ({p['license']})  {p['repository'] or ''}\n")
    for file in sorted(pathlib.Path(p["manifest_path"]).parent.iterdir()):
        if file.is_file() and file.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")):
            out.append(file.read_text(encoding="utf-8", errors="replace").strip() + "\n")
out.append("=" * 70)
out.append("Noto Sans SC and Noto Sans TC, with only some letters  (OFL-1.1)  https://github.com/notofonts/noto-cjk\n")
fonts = pathlib.Path(__file__).parent.parent / "crates/app/fonts"
out.append((fonts / "OFL.txt").read_text(encoding="utf-8").strip() + "\n")
sys.stdout.reconfigure(encoding="utf-8")
print("\n".join(out))
