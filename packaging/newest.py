"""Describes a release for LoopWin's own look for updates, in the words that GitHub uses in its answers.

This file is part of every release. Unlike questions to GitHub's API, downloads have no limit per hour.

python3 packaging/newest.py version notes.md setup.exe portable.zip > latest.json
"""

import hashlib
import json
import sys
from pathlib import Path

version, notes, *files = sys.argv[1:]


def describe(path):
    content = Path(path).read_bytes()
    return {"name": Path(path).name, "size": len(content), "digest": "sha256:" + hashlib.sha256(content).hexdigest()}


release = {
    "tag_name": f"v{version}",
    "body": Path(notes).read_text(encoding="utf-8"),
    "assets": [describe(path) for path in files],
}
print(json.dumps(release, indent=2))
