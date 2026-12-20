# Phosphor Rewind

Rollback before updates go wrong, plus encrypted backups of your files to a drive or NAS.

> **Status: planning.** No code yet. This repo holds the goals, decisions and plans so the idea is fully written down before development starts. Part of the [Phosphor suite](https://github.com/The-Cate-Tech/phosphor-suite) by Cate-Tech.

## End goal

Any update or change on the PC can be undone, and your files are backed up encrypted to a drive or the NAS with proof that they restore, without needing btrfs or knowing what restic is.

## What it will do

- Works on Rocky's default layout. Rocky installs XFS on plain LVM, where btrfs-style snapshots don't exist, so Rewind uses tiers:
  1. Package rewind: dnf history, shown as a timeline ("Tuesday: 14 packages updated, kernel 6.x"). Undo whole updates in one click.
  2. Config snapshots of /etc before every update, with a plain-English diff of what changed.
  3. Full system copies: rsync with hard links to another drive (Timeshift-style). Works on any filesystem.
  4. Native snapshots: only when btrfs or thin LVM is detected.
- Automatic pre-update snapshot, by hooking dnf so every update gets a rewind point with no thought. Check which dnf the target ships before writing the hook.
- File backups with restic (encrypted, deduplicated) to a second drive or the NAS. The UI says "your files" vs "your system" so newcomers understand the difference.
- Restore test: a monthly "prove the backup restores" check, not just "backup succeeded".

## First release (v0.1)

- Package timeline plus undo of a whole transaction.
- /etc snapshots before updates, with a diff and restore of single files.
- restic file backups to a chosen drive or the NAS, with a schedule (systemd user timer) and a restore browser.

See [ROADMAP.md](ROADMAP.md) for what comes after.

## How it fits the suite

Group: **Newcomer rescue**.

- Vault (shares the restic engine; the NAS is the default target)
- Doctor (asks Rewind what changed)
- Disk ("back this up now")
- petra-setup (newcomer profile)

Every Phosphor app follows the same rules: zero telemetry, works fully without AI, a local model may only propose and a person approves, GPL-3.0-or-later, RHEL/Rocky 10+ first.

## Where things will live

| What | Where |
|---|---|
| Settings | `~/.config/phosphor-rewind/` |
| App data and the change journal | `~/.local/share/phosphor-rewind/journal.jsonl` |
| Cache (safe to delete) | `~/.cache/phosphor-rewind/` |
| Phosphor bus socket (off by default) | `$XDG_RUNTIME_DIR/phosphor-rewind.sock` (mode 0600) |
| polkit actions | `io.github.the_cate_tech.PhosphorRewind.<job>`, one per job, in `/usr/share/polkit-1/actions/io.github.the_cate_tech.PhosphorRewind.policy` |
| /etc snapshots | `/var/lib/phosphor-rewind/etc-snapshots/` |
| dnf hook | installed by the package; exact location depends on the dnf version (see DECISIONS) |
| Backup schedule | `~/.config/systemd/user/phosphor-rewind-backup.timer` |

## Identity

- Command: `phosphor-rewind`
- App ID: `io.github.the_cate_tech.PhosphorRewind`
- Repo: `The-Cate-Tech/phosphor-rewind`

## Docs

| File | What's in it |
|---|---|
| [ROADMAP.md](ROADMAP.md) | v0.1 scope, what comes later, milestones |
| [DECISIONS.md](DECISIONS.md) | Every decision so far, numbered, with the reason |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Stack, parts, paths, how Phosphor connects |
| [OPEN-QUESTIONS.md](OPEN-QUESTIONS.md) | What must be decided before code |
| [LICENSING.md](LICENSING.md) | Licence, every dependency and how it's used |
| [PRIVACY.md](PRIVACY.md) | Exactly what touches the network, and what never does |
| [TESTING.md](TESTING.md) | The manual and CI test plan |
| [docs/HANDOFF.md](docs/HANDOFF.md) | The original planning brief, kept as written |
| [docs/ICON.md](docs/ICON.md) | Icon spec |
| [CHANGELOG.md](CHANGELOG.md), [TRADEMARKS.md](TRADEMARKS.md) | History, name and icon rules |

## Licence

GPL-3.0-or-later. Copyright (C) 2026 Dennis Walter Godowsky. See [LICENSE](LICENSE) and [LICENSING.md](LICENSING.md).
