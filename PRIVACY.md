# Phosphor Rewind: Privacy

- **Telemetry:** none. No analytics, no crash reporter.
- **Network by itself, once after each update and once a day at most:** dnf fetches the packages that the last updates replaced, from your own software sources and from Rocky's archive (dl.rockylinux.org). These servers see what any update shows them: your address and which packages. Not on a metered connection. To switch it off: Settings, or `phosphor-rewind keep off`.
- **Network, only when you ask for it:**
  - A backup to a NAS goes to that NAS, over SSH. Everything is encrypted before it leaves the PC.
  - "Undo this update" lets dnf look in your own software sources and Rocky's archive for the older versions, if they aren't kept.
  - "Check for updates" (the version at the bottom left) lets dnf ask the Phosphor repository.
- **AI:** none inside. Phosphor Link is off by default, stays on this PC, and gives out which packages were updated, the names of settings files that changed, and how the backup stands. Never what you typed, your folders, where the backup is, the contents of files or the recovery code. If your model runs on another PC, that PC gets these answers.
- **Proof:** CI runs `phosphor-rewind --selftest` with networking removed (`unshare -rn`).

## What is kept, and where

| What | Where | Who can read it |
|---|---|---|
| Copies of /etc | `/var/lib/phosphor-rewind` | Everyone what they may read in /etc anyway; the rest only root |
| Kept packages | `/var/lib/phosphor-rewind/packages` | Everyone. They're the same files anyone can download |
| What Rewind changed | `/var/lib/phosphor-rewind/journal.jsonl` | Everyone |
| Settings | `~/.config/phosphor-rewind/` | You |
| Log of backups, with names of files that couldn't be read | `~/.local/share/phosphor-rewind/` | You |
| restic's cache | `~/.cache/phosphor-rewind/` | You |
| The recovery code | Your desktop's keyring | Programs you run, while you're signed in |

The copies of /etc hold older versions of private files too, password hashes among them, exactly as private as the originals. They stay after Rewind is removed; kept packages don't. To delete them: `sudo rm -r /var/lib/phosphor-rewind`.

Removing Rewind doesn't remove your backups.
