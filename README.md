# Phosphor Rewind

<img src="data/icons/hicolor/256x256/apps/io.github.the_cate_tech.PhosphorRewind.png" width="112" align="right" alt="">

Undo updates, bring back settings, and back up your files, encrypted. For Rocky, RHEL and AlmaLinux 10. Part of the [Phosphor suite](https://github.com/The-Cate-Tech/phosphor-suite) by Cate-Tech.

![Every update as a line in time](docs/screenshots/timeline.png)

## What it does

**Your system**
- Shows every update as a line in time, from GNOME Software and from dnf, and takes a whole one back.
- Works on Rocky's ordinary installation. No btrfs, no special drive layout.
- Still works after a new point release: the packages an update replaces are kept on the PC, up to a size you choose, and what isn't there comes from Rocky's own archive.
- Saves the system's settings (/etc) before and after every update. You can read what changed in a file and put that one file back.

**Your files**
- Backs them up, encrypted, to another drive or to a NAS over SSH, by itself.
- Once a month it really brings some files back and compares them, to prove that the backup works.
- The format is [restic](https://restic.net)'s, so you can get your files back without Rewind too.

**Always**
- Shows what will change, and asks. What it changes can be taken back.
- Has a terminal mode without GTK, for when an update broke the desktop: `phosphor-rewind undo last`.
- No telemetry, no account.

## What it can't do

- Bring back a version that nobody has any more. Packages from EPEL and other sources are only there if they were kept, and Rocky's archive covers Rocky, not RHEL or AlmaLinux. Rewind looks before it starts and says so.
- It isn't a copy of your whole system. If the drive dies, you install Rocky again and bring your files back.
- Undoing an update doesn't touch settings files. You put those back one by one.
- Accounts and passwords are shown as changed, but not put back: an old piece could lock you out.
- Updates from before Rewind was installed can be undone, but their settings weren't saved.

## Install

```bash
sudo dnf install https://the-cate-tech.github.io/phosphor-packages/phosphor-repo.rpm
sudo dnf install phosphor-rewind
```

## In the terminal

```
phosphor-rewind timeline            what changed on this PC
phosphor-rewind show last           one update in full
phosphor-rewind undo last           undo it: shows the plan, then asks
phosphor-rewind keep                what's kept for undoing
phosphor-rewind save "before X"     save the settings now
phosphor-rewind changes 12          files that differ since point 12
phosphor-rewind put-back 12 fstab   put one back
phosphor-rewind backup setup        choose where, get a recovery code
phosphor-rewind backup              back up now
phosphor-rewind backup prove        test that it comes back
```

`phosphor-rewind --help` has the rest.

## Build

```bash
make && make restic && make test
sudo make install
```

Needs Rust 1.92, Go 1.25, and the development packages of GTK 4.14, libadwaita 1.5 and SQLite. Settings are saved around updates only with the RPM, because rpm's own trigger does it.

`PHOSPHOR_REWIND_DEMO=1 phosphor-rewind` shows a made-up PC and changes nothing.

## With Phosphor Local AI

Off until you allow it: `phosphor-rewind link on`. Then Local AI, or another program that runs local models, can read what updates changed and how the backup stands, and put an update on your screen with the suggestion to undo it. It can't undo, restore or back up, and never sees your files, folder names or the recovery code.

## AI assistance

The code, documents and icon were written with Claude Opus 5.6 (Anthropic), to Dennis Godowsky's design and decisions. The tests in [TESTING.md](TESTING.md) were run by Claude in containers and a virtual machine. The app itself contains no AI.

The policy for the whole suite: [AI-POLICY.md](AI-POLICY.md).

## Docs

[Changelog](CHANGELOG.md), [Decisions](DECISIONS.md), [Architecture](ARCHITECTURE.md), [Privacy](PRIVACY.md), [Security](SECURITY.md), [Testing](TESTING.md), [Licensing](LICENSING.md), [Roadmap](ROADMAP.md), [Open questions](OPEN-QUESTIONS.md)

## Licence

GPL-3.0-or-later. Copyright (C) 2026 Dennis Walter Godowsky. See [LICENSE](LICENSE) and [TRADEMARKS.md](TRADEMARKS.md).
