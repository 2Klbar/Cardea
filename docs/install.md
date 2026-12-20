# Installation

## Package

Cardea ships as two packages, for amd64 (x86_64):

| Package | For | Install with |
|---|---|---|
| `cardea_1.2.0_amd64.deb` | Debian 13 (trixie) and later | `sudo apt install ./cardea_1.2.0_amd64.deb` |
| `cardea-1.2.0-1.x86_64.rpm` | Fedora 41 and later | `sudo dnf install ./cardea-1.2.0-1.x86_64.rpm` |

The package manager installs what Cardea needs (Podman, `passt`, `catatonit`, the sub-UID tools). The package
then enables, for every user, Podman's API socket (`podman.socket`) and the Cardea daemon (`cardea.service`); both start with the next
desktop login. To start them in a session that is already open:

```bash
systemctl --user daemon-reload
```

```bash
systemctl --user start podman.socket cardea
```

Then check the computer:

```bash
cardea doctor
```

| Installed | Where |
|---|---|
| `cardea`, `cardea-gui`, `cardea-tray` | `/usr/bin` |
| Daemon unit | `/usr/lib/systemd/user/cardea.service` |
| Menu entry and icon | `/usr/share/applications/cardea.desktop`, `/usr/share/icons/hicolor/scalable/apps/cardea.svg` |

Your user needs sub-UID and sub-GID ranges (`/etc/subuid`, `/etc/subgid`); Debian and Fedora create them for new
users. `cardea doctor` shows the command to add them when they are missing.

## First steps

1. Open **Cardea** from the menu (or run `cardea-gui`).
2. Create a sandbox from a profile (Ctrl+N), or on the command line: `cardea create --profile empty --name Test`.
3. Turn on the tray icon at login in **Settings** if you want it (`cardea tray-autostart on`).

## Checking an installation

`/usr/share/cardea/selftest.sh` checks that sandboxes work on this computer. It creates throw-away sandboxes and
profiles, all named `selftest-…-<run>` (`<run>` is a random id of this run), and checks configuration files and
profiles, isolation, private files, the home, shared folders, configuration changes, the firewall, resource limits,
failure handling, a daemon restart and start at login, apps and menu entries, packages, services, the keyring, the
GPU, isolated X11 apps, an Untrusted sandbox, the tray and the manager window, links, and updates from a profile.
Then it deletes what it made (only that: your own sandboxes, profiles and containers are never touched, whatever
their names) and writes a report (`cardea-selftest-<date>.md`, your home path shown as `~`). The report is rewritten
after each check, so a run that crashes or is stopped still leaves one, marked incomplete.

It takes 20 to 40 minutes; `--claude` adds 15 to 30 minutes and a large download. It needs `podman`, `python3`,
`iproute2` and `util-linux`, and a session opened after Cardea was installed (log out and back in once). While it
runs, the link checks open one tab of `https://example.com/?cardea-selftest` in your default browser and show the
link window a few seconds, and the manager window opens and closes.

| Option | Effect |
|---|---|
| `--quick` | Skips the image rebuilds (steps 12 and 13) |
| `--claude` | Also builds a full Claude sandbox (step 16, much longer) |
| `--claude-profile <file>` | The Claude profile to test (implies `--claude`); by default the repository's copy in a checkout, else the one installed in `/usr/share/cardea/profiles/` |
| `--keep` | Keeps what the run made, to look at it |
| `-o FILE` | Writes the report to `FILE` |
| `--list` | Lists the numbered steps and what each needs, then exits |
| `--only STEPS` | Runs only these steps: numbers, commas and ranges (`11`, `3,7-9`) |
| `-h`, `--help` | Shows the options |

With `--only`, the steps a chosen step needs run first: step 0 (installation) always, step 2 (the Work sandbox)
for steps 3 to 13, 15 and 18, step 14 (the Untrusted sandbox) for step 18; `--only 16` implies `--claude`. An
unknown or malformed selection is refused before anything is created. The report starts with the steps that ran,
for example "Partial run: steps 0, 2, 11"; steps not selected are not counted as passed or skipped. Cleanup always
runs.

## Upgrading

Install the new package the same way. Running sandboxes and their windows keep running.

| What still runs the old version | What happens |
|---|---|
| The daemon | The first `cardea` command, the manager or the tray of the new version restarts it (`systemctl --user restart cardea` does the same) |
| The tray, an open manager window | Each starts its new version by itself when it meets the new daemon (from 1.2 on); after an upgrade from 1.1, quit and reopen them once |

## Removing

```bash
sudo apt remove cardea
```

On Fedora: `sudo dnf remove cardea`.

The daemon's unit is disabled; `podman.socket` stays enabled, as other tools may use it. Sandboxes, their homes
(`~/Sandboxes`), settings (`~/.config/cardea`), logs (`~/.local/share/cardea`), menu entries of sandbox apps
(`~/.local/share/applications/cardea-*.desktop`) and images are kept: delete the sandboxes first
(`cardea delete <id>`) to remove them.

## From a source checkout

Requires a Rust toolchain (1.85 or newer). No root is needed:

```bash
scripts/install-dev.sh
```

It builds the release binaries, installs them in `~/.local/bin` with the daemon's unit in
`~/.config/systemd/user` and the menu entry, then enables `podman.socket` and the daemon. A unit in
`~/.config/systemd/user` takes precedence over the package's: remove it before installing the package.

To build the packages: `scripts/build-deb.sh` (needs `dpkg-deb`) writes `dist/cardea_<version>_<arch>.deb`;
`scripts/build-rpm.sh` (needs `cargo-generate-rpm`) writes `dist/cardea-<version>-1.<arch>.rpm`.
