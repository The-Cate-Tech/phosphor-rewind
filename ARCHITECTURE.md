# Phosphor Rewind: Architecture

Planned design. Nothing here is built yet; update this file as code lands.

## Stack

Rust + GTK4/libadwaita, plus a polkit helper.

## Parts

- **Window** (`phosphor-rewind`): GTK4/libadwaita in the Phosphor Modern look.
- **CLI** (`phosphor-rewind <command>`): plain text on the same engine. `--selftest`, `--tool-schema`, `--version` always exist.
- **Engine**: the deterministic core. Everything the app knows comes from here, never from a model.
- **Helper** (`phosphor-rewind-helper`): the only part that runs as root, started by polkit for one narrow job at a time. Each job is journaled.
- **Bus** (off by default): JSON lines over `$XDG_RUNTIME_DIR/phosphor-rewind.sock`. `phosphor-rewind --tool-schema` prints OpenAI-style function definitions so Phosphor or any local model runner can find the tools.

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

## Phosphor and local models

- The model summarises an update in human words ("this update changed your graphics driver and 3 security fixes") from the dnf data, and explains a config diff.
- Bus tools: `timeline`, `snapshot_now`, `propose_restore`, `backup_status`. Doctor can ask Rewind for "what changed since it last worked".
- Fence: restores are always proposed and previewed. The backup encryption password is never sent over the bus.

Planned bus tools: `timeline`, `snapshot_now`, `propose_restore`, `backup_status`.

**Fence:** restores are always proposed and previewed. The backup encryption password is never sent over the bus.

The model transport is a loopback llama-server or a running Phosphor, both off by default. Models are user-loaded GGUFs and never bundled.

## Suite connections

- Vault (shares the restic engine; the NAS is the default target)
- Doctor (asks Rewind what changed)
- Disk ("back this up now")
- petra-setup (newcomer profile)
