# Phosphor Rewind: Testing

All tests below were run by Claude (Anthropic) in containers and a virtual machine, not on a real PC.

## Automatic, on every push

`cargo fmt`, `cargo clippy -D warnings`, the unit tests, then the self-test with networking removed (`unshare -rn`), on Rocky 10. The self-test makes, damages and restores real files and a real encrypted backup in a temporary folder. CI also makes sure the terminal program links no GTK.

## Done for 0.2.0 (2026-12-29)

**Rocky 10.2 virtual machine**, SELinux enforcing, updated to 10.3 (252 packages). It lost its power in the middle of that update's last step, which wasn't planned:

| What | Result |
|---|---|
| Started again on 10.3 | The update is in the timeline, marked as having reported an error |
| Keeping older packages, by itself through systemd | 253 packages, 164 MB |
| Undo while running the kernel that the update brought | Refused, with what to do |
| Undo from the older kernel, with the kept packages | Undone, without needing the internet. The package list is the one from before the update. After the restart: Rocky 10.2, no failed units, no SELinux denials from Rewind |

**Containers:**

| What | Result |
|---|---|
| 10.2 with GNOME's packages (741) updated to 10.3, nothing kept, undone from Rocky's archive | Exactly the packages from before |
| The same with 311 kept packages (749 MB) and no network at all | Exactly the packages from before |
| Upgrade from the published 0.1.0, with systemd running | The new units are switched on |
| `keep` on, off, a limit, a wrong limit | Works; off deletes what was kept |
| Removing Rewind | Kept packages are deleted, saved settings stay |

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
- [ ] After a new Rocky point release, on a real PC
- [ ] Keeping packages on a metered connection

## Try the window without touching anything

`PHOSPHOR_REWIND_DEMO=1 phosphor-rewind` shows a made-up PC.

## 0.2.1: the update check (2027-01-01)

By Claude, in a Rocky 10.3 container. Dennis has not tested this version.

- Tested: all 33 unit tests and the lint on Rocky 10.3.
- The check is tested against what PackageKit and dnf really said on Rocky 10.3 and Fedora 45, recorded with Phosphor Local AI 0.21.0: an update waiting, nothing waiting, the service gone, the signing key missing, the repository out of reach.
- The RPM was built without internet, then tested on a clean Rocky 10.3 (2027-01-02): the public version installed from the live repository, updated to this one through PackageKit, started, and removed. The same check code, run there as an ordinary account, said newest, then named this version when it was offered, then newest again. With PackageKit missing it said it couldn't check.
- Not tested: the button clicked in Phosphor Rewind's window, on GNOME or on KDE.

## Systems built from Rocky, after the change of 2027-01-01 (not released)

By Claude, in a Rocky 10.3 container. Dennis has not tested it.

- Tested: formatting, lint and all unit tests pass, with new ones for a system that calls itself `phosphor-os` with `ID_LIKE="rocky rhel centos fedora"`, and for AlmaLinux, which is still not taken for Rocky.
- Not tested: undoing a real update on such a system, AlmaLinux, Bazzite. No RPM was built from this change.
