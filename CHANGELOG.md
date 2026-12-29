# Changelog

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
