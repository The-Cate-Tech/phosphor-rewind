# Changelog

## 0.2.1 — 2027-01-01

- **Check for updates gives a real answer.** It could say "the newest" when nobody had been able to look: `dnf`, run by an ordinary account, leaves the signed Phosphor repository out and still ends as if all were well. It now asks the system's package service first (PackageKit, the one behind GNOME Software and KDE Discover) and `dnf` only where that can't be asked. It reads what they say, not only how they end, and says "couldn't check" when a software source couldn't be read. With an update waiting it opens Discover on KDE and GNOME Software elsewhere.
- **Works on systems built from Rocky 10.** Rewind looked only for the name "rocky", so on a Rocky-based system with its own name, such as the planned Phosphor OS, it didn't look in Rocky's archive for older packages. It now also accepts a system whose `ID_LIKE` names Rocky. That system's release package is never undone, as with Rocky's.

## 0.2.0 — 2026-12-29

- Undo survives a new point release. The packages an update replaces are kept on this PC: those of the last six updates, up to 6 GB. They're fetched quietly after each update, not on a metered connection, and always leave 5 GB free.
- What isn't kept is looked for in Rocky's own archive, so an update from 10.2 to 10.3 can be undone even if nothing was kept.
- With the packages kept, undoing works without the internet.
- Settings has "Older packages": on or off, and how many GB. In the terminal: `phosphor-rewind keep`.

## 0.1.0 — 2026-12-29

First release.

- A timeline of every update, from dnf and from GNOME Software, with the packages, the kernel and the graphics driver in it.
- Undo a whole update. The plan is shown first, the software sources are asked whether the older versions are still there, and nothing outside the plan is changed.
- The system's settings (/etc) are saved before and after every update, and by hand. See what changed in a file, and put that one file back.
- Encrypted backups of your files with restic, to another drive or to a NAS over SSH: every hour, day or week by itself.
- A recovery code that has to be copied before the first backup, and a printable recovery sheet.
- A monthly restore test that really brings files back and compares them.
- Bring single files or folders back into a new folder.
- Everything in the terminal too, without GTK, for when the desktop doesn't start.
- Phosphor Link for Phosphor Local AI and other local models: read and suggest only, off by default.
