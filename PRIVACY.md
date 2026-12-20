# Phosphor Rewind: Privacy

- **Telemetry:** none. No analytics, no crash reporter, no update pings.
- **Network:** Only to the backup target the user sets up (SFTP to the NAS over Tailscale or the LAN). Nothing else.
- **AI:** off by default. When on, it talks only to a model on this machine (loopback llama-server or a running Phosphor). Its output is labelled as AI.
- **Proof:** CI runs `phosphor-rewind --selftest` and the main flows inside `unshare -rn` (no network at all), so the offline claim is tested, not just stated.
- **Your data:** stays in the paths listed in [ARCHITECTURE.md](ARCHITECTURE.md). Deleting those folders removes everything the app stored.
