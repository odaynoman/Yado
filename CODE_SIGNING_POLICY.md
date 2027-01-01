# Code signing policy

Yado Notch installers are **not code-signed yet**, so Windows may say "unknown publisher".
We plan to apply to the SignPath Foundation, which signs open-source projects. Once a release
is signed, this page will name it, and this will apply:

> Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
> [SignPath Foundation](https://signpath.org)

## What can be signed

Only installers built from a version tag of this repository by
[its release workflow](.github/workflows/release.yml), on GitHub-hosted machines. Builds from
anyone's own computer are never signed.

## Who does what

| Role | Who |
|---|---|
| Committer and reviewer | [@odaynoman](https://github.com/odaynoman) |
| Approves each signing | [@odaynoman](https://github.com/odaynoman) |

Changes from other people are reviewed before they are merged.

## Privacy

This program will not transfer any information to other networked systems unless specifically
requested by the user or the person installing or operating it. See the
[privacy policy](PRIVACY.md).

## What it changes on your PC

- Starts with Windows. Switch it off in Settings.
- **Connect Claude Code**, off by default, adds a hook and a status line to
  `~/.claude/settings.json`. Switching it off, or uninstalling, removes them.

Uninstall from Windows **Settings > Apps**.
