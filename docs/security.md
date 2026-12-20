# Security model

## What a sandbox protects

| Threat | Protection |
|---|---|
| A program reads or damages your personal files | It only sees its own home and the folders you share; sensitive paths inside shared folders (`.git/hooks`, `.git/config`, `.vscode`, `.envrc`…) are mounted read-only; your home, settings, keys, runtime sockets and system folders can never be shared, even through a link ([Folders never shared](commands.md#shared-folders)) |
| A program reaches services of your computer or devices of your network | Per-sandbox firewall, on by default: no access to your computer nor to your local network, not even the gateway ([Network firewall](network.md)) |
| A program gains privileges | Rootless Podman, all capabilities dropped except a minimal set, `no-new-privileges`, seccomp filter on by default |
| A program attacks the kernel from an Untrusted sandbox | No nested user namespaces, io_uring, `userfaultfd`, kernel keyring, `bpf` or `perf_event_open` ([Nested namespaces](concepts.md#capabilities)) |
| A program in one sandbox reaches another sandbox's data | Each sandbox has its own home; a home can belong to one sandbox only, and no home or shared folder may be, contain or be inside another sandbox's home, even through a symbolic link |
| A runaway or hostile program takes the whole computer | Untrusted sandboxes are limited to 4 GB of RAM, half of the CPU and 1024 processes by default; every sandbox can have its own limits ([Resource limits](#resource-limits)) |
| Another user of your computer reads or changes a sandbox | Sandbox folders and Cardea's own folders are yours alone (`0700`), its files too (`0600`), whatever your umask; files are written whole, never through a link; sandboxes are never placed in a folder other users can change |
| A program controls Cardea or Podman | Neither Cardea's control socket nor Podman's socket is ever visible in a sandbox |
| A shared profile does something hidden | Profiles are declarative data, validated, never executed on your computer; risky items are highlighted before import and scripts are shown in full |
| A firewall failure leaves the network open | The sandbox does not start unless its rules are applied |
| A link carries an attack into or out of a sandbox | Incoming links reach only the app that declares their scheme, checked and passed as one argument; outgoing links are off by default, http and https only, checked outside the sandbox, rate-limited, and asked by default in a window that no key can confirm ([Links](links.md)) |

## What it does not protect

- **Shared kernel**: sandboxes are containers, not virtual machines. A kernel vulnerability can break out of any
  container. KVM and turning seccomp off widen this surface; both are risky settings.
- **Wayland display**: a sandbox with the Wayland capability can draw windows on your desktop, including a window
  that imitates a password prompt, and may use the clipboard.
- **Secrets inside a sandbox**: everything inside a sandbox can read what the sandbox stores, including its
  keyring when it is unlocked automatically. Keep unrelated credentials in separate sandboxes.
- **Programs without their own sandbox**: Chromium-based browsers and Electron apps run with their internal
  sandbox disabled inside the container; the container remains the boundary.
- **Allowed network traffic**: the firewall decides where a sandbox can connect, not what it sends there.
- **Opened links**: a link you open, or one of an allowed host, can carry data from the sandbox to that site in
  its address; your browser opens it with your own network address and session.
- **Paths and machine details**: programs can read the real paths of their home and shared folders on your
  computer (in `/proc/self/mountinfo`: your user name and how your folders are laid out), the make, model and serial
  number of your monitors (through Wayland), and your timezone.
- **DNS**: name lookups go through even when the Internet zone is fully blocked; a program can send small amounts of
  data out inside them.
- **Disk space**: there is no disk limit; a sandbox, including its disposable home, can fill your disk.
- **GPU**: with the GPU capability, programs reach your graphics drivers in the kernel, and keep your `video` and
  `render` groups; in an Untrusted sandbox it is a risky setting.

## Resource limits

| Limit | Untrusted default | Work default | Range |
|---|---|---|---|
| RAM | 4 GB | none | 1 to 1024 GB |
| CPU | 50 % of the computer (all cores together) | none | 1 to 100 % |
| Processes and threads at once | 1024 | Podman's default | 64 or more |

Choosing a trust level sets its limits; each stays editable per sandbox, on the Security page of the manager or in
`sandbox.json` (`security.ram_limit_gb`, `security.cpu_limit_percent`, `security.pids_limit`). A running sandbox
takes new limits at once when it can; otherwise, and to take the process limit off, at its next start. Above its
RAM limit, the system takes memory back from the sandbox, then stops processes inside it.

## Private files

| Path | Mode |
|---|---|
| Sandbox folder, its `home/` and `state/` | `0700` |
| `sandbox.json`, `~/.config/cardea/settings.json`, profiles, `~/.local/share/cardea/registry.json`, logs | `0600` |
| `~/.config/cardea`, `~/.local/share/cardea` | `0700` |
| Menu entries and icons | `0644`, like other menu entries |

A sandbox folder opened up by hand is set back to `0700` when Cardea starts and before each start of the sandbox;
a sandbox folder owned by another user is refused. A folder for new sandboxes is refused when it, or a folder
above it, belongs to another user or can be changed by other users (a shared folder with the sticky bit, like
`/tmp`, is accepted).

## Risky settings

These settings ask for an explicit confirmation that names the consequence, and stay flagged with a warning:

- firewall off, or the Host or LAN zone in blocklist mode;
- KVM, seccomp off;
- X11 through your desktop's X server;
- for an Untrusted sandbox: any setting loosened from its preset, including nested namespaces, the GPU, a
  read-write shared folder and no RAM or CPU limit.

## Reporting a vulnerability

Please report security issues privately to the maintainers rather than in a public issue. Contact details will be
given in the repository once it is published.
