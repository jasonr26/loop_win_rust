#!/usr/bin/env bash
# Makes both downloads from a finished loopwin.exe: a zip that runs without installing, and a setup file.
# Needs cargo, python3, zip and makensis (Ubuntu: apt install nsis).
#
# packaging/package.sh path/to/loopwin.exe [target] [folder]
#
# The folder is dist, unless it is given. Only another folder can get a program that was built to test updating.
set -euo pipefail

exe=$(realpath "$1")
target=${2:-x86_64-pc-windows-msvc}
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
out=$(realpath -m "${3:-dist}")
files=$out/LoopWin

if grep -qa 'VCRUNTIME140' "$exe"; then
    echo "This loopwin.exe needs the Visual C++ runtime, so it wouldn't start on every PC." >&2
    exit 1
fi

if [ -z "${3:-}" ] && grep -qa '127.0.0.1:47123' "$exe"; then
    echo "This loopwin.exe is for testing updates. It wouldn't find the real ones." >&2
    exit 1
fi

mkdir -p "$files"
cp "$exe" "$files/loopwin.exe"
cp LICENSE "$files/"
# The pictures and the other files aren't in the packages, so links to those go to GitHub
repository=https://github.com/jasonr26/loop_win_rust/blob/v$version
sed -E -e '/^(!\[|<img )/d' -e "s~\]\(((docs|languages)/|README\.)~]($repository/\1~g" README.md | cat -s > "$files/README.md"
python3 packaging/licenses.py "$target" > "$files/THIRD-PARTY-LICENSES.txt"

rm -f "$out/LoopWin-$version-portable.zip"
(cd "$out" && zip -qr "LoopWin-$version-portable.zip" LoopWin)
(cd packaging && makensis -V2 "-DVERSION=$version" "-DFILES=$files" "-DOUT=$out/LoopWin-$version-setup.exe" setup.nsi)
ls -l "$out/LoopWin-$version-portable.zip" "$out/LoopWin-$version-setup.exe"
