## What the root helper can and can't do

`/usr/libexec/phosphor-rewind-helper` is the only part that runs as root.

- It knows five jobs: save the settings, put one file in /etc back, undo one update, change how many older packages are kept, and fetch those (started by systemd, not by you). It takes numbers and a file name, never a command. rpm calls it as well, before and after every update, only to save the settings.
- Each job needs an administrator's password through polkit. Only saving keeps the permission for a few minutes.
- It works out an undo by itself and compares it with the one that was shown. If they differ, it stops.
- It gives dnf one "yes". If dnf also asks whether to trust a new signing key, that gets no answer, which means no.
- Kept packages and those from Rocky's archive are checked against the signing keys your PC already trusts, both when they're fetched and when they're installed.
- A file is only put back inside /etc, through real folders (a link on the way is refused), with contents that still match their checksum.
- It drops the caller's environment, uses a fixed search path, and starts tools without a shell.

The window refuses to run as root.

## Backups

- restic encrypts and authenticates everything (AES-256, Poly1305). Rewind makes the code: 148 random bits.
- The code goes to restic through its environment, which only your own programs and root can read, never on the command line.
- Whoever controls the NAS can't read a backup, but can delete it. Ransomware on the PC can delete one too, because Rewind can. Keep a second copy that isn't always connected.
- A NAS is remembered the first time it's used. If its identity changes later, Rewind refuses.

## How this is checked

Unit tests cover what the helper refuses. A weekly scan looks for leaked secrets (gitleaks) and dependencies with known vulnerabilities (OSV-Scanner). This app has had no outside security review.

## Supported versions

Only the newest release gets fixes.
