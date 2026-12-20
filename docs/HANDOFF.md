> Kept as written when the repo was created. Later changes go in DECISIONS.md, not here.

# Phosphor Rewind — Handoff

Rollback before updates go wrong, plus encrypted backups of your files to a drive or NAS.

- Repo The-Cate-Tech/phosphor-rewind. App ID io.github.the_cate_tech.PhosphorRewind. Command `phosphor-rewind`.
- Icon: a black cassette tape with white reel and window outlines, "Rewind" in green on the label strip.
- Stack: Rust + GTK4/libadwaita, plus a polkit helper.

## What sets it apart

- Works on Rocky's default layout. Rocky installs XFS on plain LVM, where btrfs-style snapshots don't exist, so Rewind uses tiers:
  1. Package rewind: dnf history, shown as a timeline ("Tuesday: 14 packages updated, kernel 6.x"). Undo whole updates in one click.
  2. Config snapshots of /etc before every update, with a plain-English diff of what changed.
  3. Full system copies: rsync with hard links to another drive (Timeshift-style). Works on any filesystem.
  4. Native snapshots: only when btrfs or thin LVM is detected.
- Automatic pre-update snapshot, by hooking dnf so every update gets a rewind point with no thought. Check which dnf the target ships before writing the hook.
- File backups with restic (encrypted, deduplicated) to a second drive or the NAS. The UI says "your files" vs "your system" so newcomers understand the difference.
- Restore test: a monthly "prove the backup restores" check, not just "backup succeeded".

## Decisions (2026-12-20)

1. Rewind stays multi-purpose: "undo and back up this PC", for everyone. NAS management is a separate app, Phosphor Vault, which shares Rewind's restic engine.
2. The NAS is the default file-backup target, over SFTP (restic's sftp backend) to the Vault host on Tailscale or the LAN.

## v0.1 scope

- Package timeline plus undo of a whole transaction.
- /etc snapshots before updates, with a diff and restore of single files.
- restic file backups to a chosen drive or the NAS, with a schedule (systemd user timer) and a restore browser.

## Later

- Full system rsync copies with boot-media restore instructions.
- Native btrfs/thin-LVM snapshots plus boot entries.
- REST server target for the NAS, if SFTP proves limiting.

## Phosphor and local models

- The model summarises an update in human words ("this update changed your graphics driver and 3 security fixes") from the dnf data, and explains a config diff.
- Bus tools: `timeline`, `snapshot_now`, `propose_restore`, `backup_status`. Doctor can ask Rewind for "what changed since it last worked".
- Fence: restores are always proposed and previewed. The backup encryption password is never sent over the bus.

## Licensing notes

- restic is BSD-2-Clause. Call it as a separate program, or use its repository format through a library with a compatible licence. Record which in LICENSING.md.
- rsync is GPL-3.0-or-later. Call it as a separate program.

## Open questions for Dennis

1. Should the backup password be stored in the GNOME keyring/KWallet, or typed each time?
