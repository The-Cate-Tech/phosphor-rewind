# Phosphor Rewind: Testing

All tests below were run by Claude (Anthropic) in containers and a virtual machine, not on a real PC.

## Automatic, on every push

`cargo fmt`, `cargo clippy -D warnings`, the unit tests, then the self-test with networking removed (`unshare -rn`), on Rocky 10. The self-test makes, damages and restores real files and a real encrypted backup in a temporary folder. CI also makes sure the terminal program links no GTK.

## Done for 0.1.0 (2026-12-29)

**Rocky 10.3 virtual machine**, SELinux enforcing, polkit with real passwords:

| What | Result |
|---|---|
| Update through PackageKit (what GNOME Software uses) | In the timeline, settings saved before and after |
| Undo as an ordinary user: wrong password, then the right one | Refused with nothing changed; undone |
| Put a settings file back | Back, with its SELinux label |
| SELinux denials caused by Rewind | None |
| Backup to a second drive, started by systemd's timer unit | Backed up, and the first restore test ran after it |
| The drive taken away | Says so, writes nothing in its place |

**Rocky 10.3 containers:**

| What | Result |
|---|---|
| Install on a bare Rocky with only its own sources, no GTK | Works; the terminal program too |
| A failing trigger during an update | The update goes on |
| Undo an upgrade, a 14-package install, a removal | Undone |
| Undo a new kernel, also when dnf dropped the oldest in the same update | New one gone, oldest back |
| Undo an older update first; one that something else needs; one whose old version is gone | Refused with the reason, nothing changed |
| Put back, remove, take that back; `shadow` | Works; refused |
| Backup over SSH: no key yet, key, wrong code, server gone | Right message each time |
| Files with `[ ] * $` and spaces in the name | Backed up and brought back |
| A backup damaged on purpose | The restore test finds it, and the first page keeps saying so |
| Phosphor Link: off, on, every tool, an unknown tool, a suggestion into an open and a closed window | Works; nothing personal in the answers |
| The window, on a real history: undo, setup, backup, restore test, looking inside; 420 px wide | Works. A stand-in gave permission instead of polkit's window |

## Not yet tested

- [ ] On a real PC, with GNOME's own password window
- [ ] A real NAS, and Tailscale
- [ ] Hundreds of GB, and stopping halfway
- [ ] Undoing an NVIDIA driver update
- [ ] The "Choose a folder" windows (they need a desktop's file window)
- [ ] The reminder when backups are overdue
- [ ] KDE's wallet in place of GNOME's keyring
- [ ] After a new Rocky point release

## Try the window without touching anything

`PHOSPHOR_REWIND_DEMO=1 phosphor-rewind` shows a made-up PC.
