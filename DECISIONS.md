# Phosphor Rewind: Decisions

Numbered, never renumbered. A changed decision gets a new entry that says which one it replaces and why. D1–D9 are suite-wide and identical in every Phosphor repo.

### D1. Licence: GPL-3.0-or-later

Copyright held by Dennis Walter Godowsky personally, not the LLC. Names and icons are trademarks (see TRADEMARKS.md); forks rename. Matches every Phosphor app.

### D2. Docs before code

This repo starts as plans only, so the goals, paths and decisions are written down before development and don't get lost.

### D3. Zero telemetry, offline by default

No crash reporters, no analytics, no network code unless a feature needs it. Network features are off by default and announced first. CI proves it with `--selftest` under `unshare -rn`.

### D4. Main target: RHEL/Rocky 10+

It must work first and best there. Fedora, Debian and Arch are tested too.

### D5. Packages

AppImage, RPM (el10, `rpmbuild -ta` on clean Rocky, the reference build), .deb (Debian stable), Arch PKGBUILD, Flatpak (Flathub-shaped, not submitted yet), source tarball with vendored deps, SHA256SUMS.

### D6. Propose, preview, apply, journal, undo

Phosphor and local models only ever propose. A person approves every change in a preview. Applied changes are journaled and undoable where the job allows. There is no auto-apply switch.

### D7. Facts from code, words from the model

A deterministic engine computes, reads and checks. A model only explains, names, summarises and drafts, and its output is always labelled as AI. The app works fully with no model loaded.

### D8. Never run the GUI as root

Privileged steps go through a small helper with narrow polkit actions, one action per job.

### D9. Phosphor Modern look

Dark theme, thin white structure lines, phosphor green for meaning. Tokens copied from Phosphor Mic. Word icon per the suite design guide (https://github.com/The-Cate-Tech/phosphor-suite/blob/main/DESIGN-GUIDE.md).

### D10. Stack

Rust + GTK4/libadwaita, plus a polkit helper.

### D11. A command-line front end

`phosphor-rewind` has a plain-text CLI on the same engine as the window, for scripting, SSH and headless use.

### D12. Rewind stays multi-purpose: "undo and back up this PC", for everyone (2026-12-20)

NAS management is a separate app, Phosphor Vault, which shares Rewind's restic engine.

### D13. The NAS is the default file-backup target, over SFTP (restic's sftp backend) to the Vault host on Tailscale or the LAN (2026-12-20)

See D28 for how it is offered.

### D14. The recovery code lives in the keyring, and a copy outside the PC is required (Dennis, 2026-12-29)

Scheduled backups can't run if a password has to be typed. So Rewind makes a strong code itself (30 letters and digits, 148 bits), keeps it in the desktop's keyring, and doesn't start the backup until the last five letters were typed from a copy made elsewhere. Losing the PC must not mean losing the backup. Settles the last open question.

### D15. Settings are saved by an rpm trigger, not a dnf plugin (2026-12-29)

The plan was a dnf hook. But GNOME Software updates through PackageKit, which doesn't load dnf's Python plugins, so it would have missed the updates most people do. An rpm transaction trigger (`%transfiletriggerun` and `%transfiletriggerin`) is run by rpm itself, for every tool. Tested on Rocky 10.3: it runs before the first file changes, and a failing one doesn't stop an update. A transaction that only adds packages has no "before" trigger; the point before it is then the last one made.

### D16. /etc is stored by checksum, and what's public stays public (2026-12-29)

Each file's contents are kept once. A point takes about 0.2 seconds and a few KB when little changed. What any account may read in /etc may be read in the saved copy, so looking needs no password. Private files are kept for root only; others see their name and "it changed", through a mark made with a secret of root's so the contents can't be guessed from it. Names inside private folders aren't shown at all. The newest 80 automatic points and 40 made by hand are kept.

### D17. An undo is a fixed plan (2026-12-29)

Rewind works out which packages would change, shows them, and hands exactly that list to `dnf history replay`, which stops if anything else would change. `dnf history undo` would silently widen the change. The helper works the plan out again by itself and refuses if it isn't the one that was shown. A larger undo is left to dnf in a terminal, and Rewind gives the command.

### D18. Only from the newest to the oldest (2026-12-29)

If a package was changed again by a later update, Rewind names that update instead of guessing. It also refuses to remove the kernel that's running, or what it needs to work itself.

### D19. No undo is promised that can't be kept (2026-12-29)

Older versions have to be in the software sources still. Rewind looks before it offers the button "Undo it". After a new point release (10.3 to 10.4) many older versions are gone. Keeping replaced packages on the drive would solve that and is on the roadmap.

### D20. Accounts and passwords aren't put back (2026-12-29)

`passwd`, `shadow`, `group` and their like, the machine's identity and the SELinux policy have to fit together. One old piece can lock everyone out. Rewind shows that they changed and refuses to put them back. An old sudoers file is checked with `visudo` first.

### D21. Everything can be taken back, also taking back (2026-12-29)

Before a file is put back, the way it is now is saved. A file from a backup goes into a new folder and never replaces anything.

### D22. restic is carried, and the system's is preferred (2026-12-29)

Rocky has restic only in EPEL, and the suite's rule is that every requirement is in BaseOS or AppStream. The RPM builds restic 0.19.1 from its source, privately in `/usr/libexec/phosphor-rewind`. A restic 0.17 or newer from the system is used instead when there is one. The format is restic's own, so the files can be brought back without Rewind.

### D23. "Backed up" is proven, not assumed (2026-12-29)

Once a month: check the structure, read a twelfth of the data (all of it over a year), and bring up to 30 random files back and compare them with the originals. A failed test stays on the first page until a test passes, whatever later backups say.

### D24. The timer looks every hour and works when something is due (2026-12-29)

A daily timer would miss its moment when the drive is unplugged or the laptop sleeps. After three missed periods, and at least three days, a notification says so, once a day.

### D25. The terminal program links no GTK (2026-12-29)

Same as Doctor. An update that broke the desktop is exactly when undo is needed.

### D26. RPM only in 0.1 (2026-12-29)

Undo needs a root helper and rpm's trigger, which an AppImage or Flatpak can't install. Narrows D5; follows the suite rule that the RPM in the Phosphor repository is the release.

### D27. No model inside Rewind yet (2026-12-29)

Phosphor Link (off by default) lets Phosphor or a local model read the timeline and put an update on the screen with the suggestion to undo it. It can't undo, restore or back up, and never gets the recovery code.

### D28. The NAS and other drives are offered side by side (2026-12-29)

D13 made the NAS the default. In practice a new user has a USB drive or nothing, so connected drives are listed first and the NAS is the last choice in the same list. SFTP as planned.

### D29. Local AI uses the suite's connector (2026-12-29)

`/usr/share/phosphor/tools/phosphor-rewind.json` and `phosphor-rewind call`, as Phosphor Doctor's docs/CONNECTOR.md describes, instead of looking for a socket. The socket stays only as the way to reach a window that's already open. The model may run on another PC, so answers leave out names, addresses, folders, notes and typed commands. `link on` needs a person at a keyboard.

### D30. Replaced packages are kept, and Rocky's archive is the net below (2026-12-29)

Replaces the limit in D19. Dennis asked that an undo survives a point release. Two ways, each covering what the other can't:

- **Kept on the PC.** After every update, the packages that the last six updates replaced are fetched while the sources still have them. Works offline and for every source. rpm can't rebuild a package from installed files, and dnf deletes its downloads, so they have to be fetched again.
- **Rocky's archive.** Rocky keeps the packages of finished point releases (`vault`, `pub`). Undoing 10.2 to 10.3 works from there even if nothing was kept. The order is kept, own sources, archive.

The limit is 6 GB by default and can be changed; 5 GB always stay free, metered connections are left alone. EPEL deletes old versions the day a new one comes, so for sources outside Rocky the versions installed *now* are kept as well, before they're replaced.

### D31. The archive is only Rocky's (2026-12-29)

RHEL's older versions need a subscription, and AlmaLinux's archive wasn't tested. On those, kept packages still work.

### D32. Units, not a running program (2026-12-29)

A systemd path unit notices that rpm's database changed, a timer looks once a day. Nothing of Rewind stays running. Both are on after installing, because an undo that has to be switched on first isn't there when it's needed.

### D33. Check for updates asks PackageKit first (2026-12-30)

The suite's rule since 2026-12-30; the evidence and the options that were turned down are in SOFTWARE-MANAGERS.md in The-Cate-Tech/phosphor-packages. Found with Phosphor Mic on Rocky 10.3: `dnf check-update` run by an ordinary account skips a signed repository (the key isn't in that account's dnf cache and `--assumeno` declines it) and still exits with 0, so the button said "the newest" with an update waiting. PackageKit, the service behind GNOME Software and KDE Discover, holds the key and answers correctly for any account, whichever repository the package came from. So: `pkcon -p get-updates` first; dnf only where that can't be asked, and a repository dnf skipped is reported as "couldn't check". Never `-y`, never a key accepted, nothing installed, no forced refresh (it can ask for a password). The answer is as fresh as PackageKit's cache. To install, the button opens Discover on KDE and GNOME Software elsewhere. Known gap: Fedora Workstation 44 and later, where GNOME Software no longer uses PackageKit; nothing was tested on Fedora.

### D34. Systems built from Rocky use Rocky's archive (2027-01-01)

Adds to D31. Rewind asked for `ID=rocky` in /etc/os-release. A system made of Rocky's own packages under another name, such as the planned Phosphor OS, has the same older packages in the same archive, and wasn't shown them. Now `ID_LIKE` naming `rocky` counts too. What comes from the archive is still checked against the signing keys on the PC. `phosphor-os-release` joins the packages that an undo leaves alone, like `rocky-release`.

### D35. Check for updates reads the words, not the exit code (2027-01-01)

The suite's rule as first written believed PackageKit's exit code. Phosphor Local AI 0.21.0 measured both programs on Rocky 10.3 and Fedora 45: `pkcon` ends with 0 when its service is gone, and with 5 both for "no updates" and for a repository it couldn't read; `dnf -q` doesn't print "Ignoring repositories"; dnf 5 marks trouble with `>>>` and names no repository. So the words are read too, `-q` is gone, and anything that isn't a clear answer is "couldn't check". The recorded answers are in the tests.
