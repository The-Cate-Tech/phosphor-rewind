# Phosphor Rewind: Licensing

## This project

GPL-3.0-or-later. Copyright (C) 2026 Dennis Walter Godowsky. The names "Phosphor" and "Phosphor Rewind" and the icon are trademarks; see [TRADEMARKS.md](TRADEMARKS.md).

## Rules every Phosphor app follows

- Third-party tools are called as separate programs where possible, never linked unless their licence is compatible and recorded here.
- GPL-2.0-only tools are only ever called as separate programs.
- Nothing proprietary is bundled or redistributed.
- Model weights are never bundled; users load their own.

## What's used (checked 2026-12-29)

| What | Licence | How |
|---|---|---|
| restic 0.19.1 | BSD-2-Clause | Separate program. The RPM carries a copy built from source, with its 79 Go modules (Apache-2.0, MIT, BSD, one MPL-2.0). All texts are in `RESTIC-LICENSES.txt` in the package |
| Rust crates | MIT, Apache-2.0, Unlicense, Unicode-3.0 | Compiled in; listed in [THIRD-PARTY.md](THIRD-PARTY.md) |
| GTK 4, libadwaita | LGPL-2.1-or-later | From the system, linked dynamically by the window only |
| SQLite | Public domain | From the system, linked dynamically |
| dnf, rpm, polkit, systemd, OpenSSH, sudo, util-linux, libsecret, glib2 | Their own | From the system, called as separate programs |
| Inter | OFL-1.1 | Only the outlines of six letters, in the icon |

rsync isn't used in 0.1.
