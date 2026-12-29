#!/usr/bin/env bash
# Puts both downloads from dist/, and a file that tells LoopWin about them, into a draft release on GitHub, with notes from the changelog.
# Only the owners see a draft. Publishing it is done by hand, on the page of the release.
#
# Runs on GitHub after every change, so a draft always has the latest build. Needs gh, GH_TOKEN and GITHUB_SHA.
set -euo pipefail

cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
tag=v$version
files=("dist/LoopWin-$version-setup.exe" "dist/LoopWin-$version-portable.zip")
ls -l "${files[@]}"

changes=$(awk -v title="## $version" '/^## /{ here = $0 == title; next } here' CHANGELOG.md)
if [ -z "${changes//[[:space:]]/}" ]; then
    echo "CHANGELOG.md says nothing about $version." >&2
    exit 1
fi
# GitHub shows every line break in the notes
notes=$(mktemp)
cat > "$notes" <<END
$changes

## Download

- **LoopWin-$version-setup.exe** installs LoopWin for your account, without administrator rights. If you have an earlier version, this updates it and keeps your settings.
- **LoopWin-$version-portable.zip** runs without installing. Extract it and start \`loopwin.exe\`.

You need 64-bit Windows 10 or 11. Windows may warn about an unknown publisher, because LoopWin isn't signed.
END

# LoopWin reads this to find out about the release
python3 packaging/newest.py "$version" "$notes" "${files[@]}" > dist/latest.json
files+=(dist/latest.json)

state=$(gh release list --limit 100 --json tagName,isDraft --jq ".[] | select(.tagName == \"$tag\") | .isDraft")
about=(--title "LoopWin $version" --notes-file "$notes" --target "$GITHUB_SHA")
case $state in
    false)
        echo "$version is published already. To prepare the next release, change the version in Cargo.toml."
        ;;
    true)
        gh release upload "$tag" "${files[@]}" --clobber
        gh release edit "$tag" --draft "${about[@]}"
        ;;
    *)
        gh release create "$tag" "${files[@]}" --draft "${about[@]}"
        ;;
esac
