"""Writes the files that describe LoopWin to winget, the package manager of Windows.

packaging/winget.py path/to/LoopWin-<version>-setup.exe folder

The setup has to be the exact file of the published release. Then `wingetcreate submit folder` sends the files to
https://github.com/microsoft/winget-pkgs, where Microsoft reviews them.
"""

import hashlib
import pathlib
import re
import sys

REPOSITORY = "https://github.com/jasonr26/loop_win_rust"
PACKAGE = "LoopWin.LoopWin"
SCHEMA = "1.28.0"

VERSION = """\
DefaultLocale: en-US
"""

INSTALLER = """\
Platform:
- Windows.Desktop
MinimumOSVersion: 10.0.0.0
InstallerType: nullsoft
Scope: user
InstallModes:
- interactive
- silent
UpgradeBehavior: install
ProductCode: LoopWin
Installers:
- Architecture: x64
  InstallerUrl: {repository}/releases/download/v{version}/{name}
  InstallerSha256: {digest}
"""

DEFAULT_LOCALE = """\
PackageLocale: en-US
Publisher: LoopWin
PublisherUrl: {repository}
PublisherSupportUrl: {repository}/issues
PackageName: LoopWin
PackageUrl: {repository}
License: GPL-3.0-only
LicenseUrl: {repository}/blob/v{version}/LICENSE
ShortDescription: Window snapping, one flick away. Built in Rust.
Description: >-
  LoopWin makes window management on Windows simple and elegant. Open a radial menu with any mouse button or key, flick
  toward a side, and your window snaps into place. Inspired by Loop for macOS.
Moniker: loopwin
Tags:
- mouse
- radial-menu
- rust
- window-management
- window-manager
- window-snapping
ReleaseNotesUrl: {repository}/releases/tag/v{version}
InstallationNotes: Open LoopWin from the Start menu to pick the mouse button or key that opens its menu.
"""


def main():
    setup, folder = map(pathlib.Path, sys.argv[1:])
    version = re.fullmatch(r"LoopWin-(\d+\.\d+\.\d+)-setup\.exe", setup.name)[1]
    values = {
        "repository": REPOSITORY,
        "version": version,
        "name": setup.name,
        "digest": hashlib.sha256(setup.read_bytes()).hexdigest().upper(),
    }
    folder.mkdir(parents=True, exist_ok=True)
    kinds = {
        "version": (".yaml", VERSION),
        "installer": (".installer.yaml", INSTALLER),
        "defaultLocale": (".locale.en-US.yaml", DEFAULT_LOCALE),
    }
    for kind, (ending, text) in kinds.items():
        head = (
            f"# yaml-language-server: $schema=https://aka.ms/winget-manifest.{kind}.{SCHEMA}.schema.json\n\n"
            f"PackageIdentifier: {PACKAGE}\nPackageVersion: {version}\n"
        )
        end = f"ManifestType: {kind}\nManifestVersion: {SCHEMA}\n"
        (folder / f"{PACKAGE}{ending}").write_text(head + text.format(**values) + end, encoding="utf-8", newline="\n")


main()
