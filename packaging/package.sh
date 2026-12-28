#!/usr/bin/env bash
# Makes both downloads from a finished loopwin.exe: a zip that runs without installing, and a setup file.
# Needs cargo, python3, zip and makensis (Ubuntu: apt install nsis).
#
# packaging/package.sh path/to/loopwin.exe [target]
set -euo pipefail

exe=$(realpath "$1")
target=${2:-x86_64-pc-windows-msvc}
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
out=$PWD/dist
files=$out/LoopWin

if grep -qa 'VCRUNTIME140' "$exe"; then
    echo "This loopwin.exe needs the Visual C++ runtime, so it wouldn't start on every PC." >&2
    exit 1
fi

mkdir -p "$files"
cp "$exe" "$files/loopwin.exe"
cp LICENSE "$files/"
# The pictures aren't in the packages
sed -E '/^(!\[|<img )/d' README.md | cat -s > "$files/README.md"
python3 packaging/licenses.py "$target" > "$files/THIRD-PARTY-LICENSES.txt"

rm -f "$out/LoopWin-$version-portable.zip"
(cd "$out" && zip -qr "LoopWin-$version-portable.zip" LoopWin)
(cd packaging && makensis -V2 "-DVERSION=$version" "-DFILES=$files" "-DOUT=$out/LoopWin-$version-setup.exe" setup.nsi)
ls -l "$out/LoopWin-$version-portable.zip" "$out/LoopWin-$version-setup.exe"
