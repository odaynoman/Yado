"""Writes the winget manifest for a published release.

    python scripts/winget-manifest.py 0.3.0

The files go to `winget/` (not committed), ready for
`winget validate winget/<version>` and a pull request to microsoft/winget-pkgs.
"""

import hashlib
import json
import pathlib
import sys
import urllib.request

ID = "odaynoman.YadoNotch"
SCHEMA = "1.28.0"
version = sys.argv[1]
url = (
    f"https://github.com/odaynoman/Yado/releases/download/v{version}"
    f"/Yado.Notch_{version}_x64-setup.exe"
)
with urllib.request.urlopen(url) as reply:
    sha = hashlib.sha256(reply.read()).hexdigest().upper()
api = f"https://api.github.com/repos/odaynoman/Yado/releases/tags/v{version}"
with urllib.request.urlopen(api) as reply:
    date = json.load(reply)["published_at"][:10]

head = f"PackageIdentifier: {ID}\nPackageVersion: {version}\n"


def tail(kind: str) -> str:
    return f"ManifestType: {kind}\nManifestVersion: {SCHEMA}\n"


files = {
    f"{ID}.yaml": head + "DefaultLocale: en-US\n" + tail("version"),
    f"{ID}.installer.yaml": head
    + "Platform:\n- Windows.Desktop\nMinimumOSVersion: 10.0.17763.0\n"
    + "InstallerType: nullsoft\nScope: user\nUpgradeBehavior: install\n"
    + f"ReleaseDate: {date}\n"
    + f"Installers:\n- Architecture: x64\n  InstallerUrl: {url}\n  InstallerSha256: {sha}\n"
    + tail("installer"),
    f"{ID}.locale.en-US.yaml": head
    + "PackageLocale: en-US\nPublisher: Yado\nPublisherUrl: https://github.com/odaynoman\n"
    + "PackageName: Yado Notch\nPackageUrl: https://github.com/odaynoman/Yado\n"
    + "License: MIT\nLicenseUrl: https://github.com/odaynoman/Yado/blob/main/LICENSE\n"
    + "PrivacyUrl: https://github.com/odaynoman/Yado/blob/main/PRIVACY.md\n"
    + "ShortDescription: A notch for Windows with a file shelf, clipboard history, tasks,"
    + " a focus timer, notes, music and coding-agent status.\n"
    + "Tags:\n- clipboard\n- dynamic-island\n- file-shelf\n- focus-timer\n- notch\n- notes\n"
    + "- productivity\n- tasks\n"
    + f"ReleaseNotesUrl: https://github.com/odaynoman/Yado/releases/tag/v{version}\n"
    + tail("defaultLocale"),
}
out = pathlib.Path("winget") / version
out.mkdir(parents=True, exist_ok=True)
for name, text in files.items():
    kind = text.rsplit("ManifestType: ", 1)[1].split("\n")[0]
    schema = f"# yaml-language-server: $schema=https://aka.ms/winget-manifest.{kind}.{SCHEMA}.schema.json\n\n"
    (out / name).write_text(schema + text, encoding="utf-8", newline="\n")
print(f"{out}: sha256 {sha}")
