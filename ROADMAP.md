# Phosphor Rewind: Roadmap

## End goal

Any update or change on the PC can be undone, and your files are backed up encrypted to a drive or the NAS with proof that they restore, without needing btrfs or knowing what restic is.

## Milestones

| Version | Meaning |
|---|---|
| 0.0 (now) | Planning repo. Docs only. Open questions answered here first. |
| 0.1 | First usable release: the scope below, all packages, tested on Rocky 10 first. |
| 0.2+ | The "Later" list, one item at a time, each with its own decision entry. |
| 1.0 | Feature-complete for the end goal, tested on Petra and clean installs, docs current. |

## v0.1 scope

- Package timeline plus undo of a whole transaction.
- /etc snapshots before updates, with a diff and restore of single files.
- restic file backups to a chosen drive or the NAS, with a schedule (systemd user timer) and a restore browser.

## Later

- Full system rsync copies with boot-media restore instructions.
- Native btrfs/thin-LVM snapshots plus boot entries.
- REST server target for the NAS, if SFTP proves limiting.

## Before code starts

1. Answer [OPEN-QUESTIONS.md](OPEN-QUESTIONS.md) and move each answer into [DECISIONS.md](DECISIONS.md).
2. Verify and record every licence listed in [LICENSING.md](LICENSING.md).
3. Make the icon with `tools/make-icon.py` per [docs/ICON.md](docs/ICON.md).
4. Copy the design tokens from Phosphor Mic.
