# Phosphor Rewind: Architecture

## Parts

| Part | What |
|---|---|
| `crates/rewind-core` | The engine. `history.rs` reads dnf's database, `undo.rs` makes the plan, `keep.rs` keeps replaced packages and finds the ones for a plan, `etc.rs` keeps the copies of /etc, `diff.rs` compares files, `journal.rs` is root's log |
| `crates/phosphor-rewind-helper` | The only part that runs as root: `snapshot`, `restore-file`, `undo-update`, `keep-rules`, `trigger before/after` for rpm, and `keep` for systemd |
| `crates/phosphor-rewind` | The terminal program (`main.rs`, no GTK), the window (`gui/`), and what they share: `backup.rs`, `restic.rs`, `secret.rs`, `schedule.rs`, `runner.rs`, `bus.rs` |
| `packaging/rpm` | The spec, with the two rpm triggers |

## How an update is recorded

1. rpm runs `phosphor-rewind-helper trigger before`. /etc is saved.
2. The update happens. dnf or PackageKit writes it in `/var/lib/dnf/history.sqlite`.
3. rpm runs `trigger after`. /etc is saved again; the same contents are stored once.
4. The timeline puts the update and its two points together by time.

## How older packages are kept

1. rpm's database changes, so `phosphor-rewind-keep.path` starts `phosphor-rewind-keep.service`. A timer does the same once a day.
2. It waits until the update is over, then lists what the last six updates replaced, and what is installed now from sources that don't keep old versions (such as EPEL).
3. `dnf download` fetches what's missing, newest update first, until the limit. Nothing older than the limit allows stays.
4. `createrepo_c` makes the folder a package source that only Rewind uses.

## How an update is undone

1. Your account reads the history and `rpm -qa`, and makes a plan.
2. It looks for the older versions in this order: kept on this PC, your software sources, Rocky's archive.
3. You say yes, polkit asks for a password, and the helper makes the same plan again. Not the same: it stops.
4. `dnf history replay` carries out exactly that plan.

## The store in `/var/lib/phosphor-rewind`

| Name | What |
|---|---|
| `index.jsonl` | One line per point |
| `objects/ab/cdef...` | File contents by SHA-256. 0644 for public files, 0600 for private ones |
| `public/<state>.json` | The list of files, as everyone may see it |
| `private/<state>.json` | The full list, with owners, permissions and SELinux labels |
| `salt` | Root's secret for the marks of private files |
| `packages/`, `kept.json`, `keep.json` | Kept packages, how it went last time, and the rules |
| `journal.jsonl` | What Rewind changed |

## Phosphor Link

`/usr/share/phosphor/tools/phosphor-rewind.json` tells Local AI that Rewind is here; `phosphor-rewind call TOOL JSON` answers (`connector.rs`). Off until `phosphor-rewind link on`. A window that's open listens on `$XDG_RUNTIME_DIR/phosphor-rewind.sock` (0600), so `call propose_undo` can use it. Tools: `timeline`, `update_details`, `propose_undo`, `backup_status`. `phosphor-rewind --tool-schema` prints their definitions.
