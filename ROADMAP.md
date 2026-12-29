# Phosphor Rewind: Roadmap

## End goal

Any update or change on the PC can be undone, and your files are backed up encrypted to a drive or the NAS with proof that they restore, without needing btrfs or knowing what restic is.

## Milestones

| Version | Meaning |
|---|---|
| 0.1 (now) | First release: undo updates, saved settings, file backups with proof. RPM for Rocky/RHEL 10. |
| 0.2+ | The "Later" list, one item at a time, each with its own decision entry. |
| 1.0 | Feature-complete for the end goal, tested on Petra and clean installs, docs current. |

## Later

- Keep replaced packages, so an undo also works after a new point release.
- Full system copies (rsync) with instructions for starting from other media.
- Native btrfs and thin-LVM snapshots, with entries in the start menu.
- Search for a file through all backups.
- Doctor asks Rewind "what changed since it last worked?"; Disk offers "back this up now".
- Phosphor Vault shares `restic.rs`.
- REST server as a target for the NAS, if SFTP proves limiting.
- Fedora. It uses dnf5, which keeps its history somewhere else.
