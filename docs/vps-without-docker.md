# Running `tole serve` on a VPS without Docker

The same job as [container.md](container.md) (a `tole serve` that a desktop, a
phone or a script on another machine can reach, with the live event stream), on a
Linux host with **systemd and no container**. It is a deployment recipe: no route,
flag or default of tole changes. Use the container when you can: it bounds what a
command the model runs can reach. Use this page when you cannot or do not want
Docker, or when the VPS is yours alone and you want one binary and one unit file.

The layout deliberately mirrors the container's, so the two pages describe the
same state:

| Path | Holds | Container equivalent |
|---|---|---|
| `/usr/local/bin/tole` | the binary | `/usr/local/bin/tole` |
| `/etc/tole/provider.env` | `TOLE_SERVE_TOKEN`, `TOLE_API_KEY`, `TOLE_BASE_URL`, `TOLE_MODEL`, and `TOLE_SERVE_BASIC_USER` and `TOLE_SERVE_BASIC_HASH` if you use Basic (`root:root`, `0600`) | Docker secrets `tole_serve_token` and `tole_api_key`, and `.env` |
| `/var/lib/tole/codecora` (`CODECORA_HOME`) | user config, cron store, discussion logs, trust records, skills | `/data/codecora` |
| `/var/lib/tole/sessions` (`--sessions-dir`) | the session ledgers (append-only JSONL and their lock files) | `/data/sessions` |
| `/var/lib/tole/home` (`HOME`, and the passwd home of the user) | the account home (for example a `~/.gitconfig`) | `/data/home` |
| `/srv/tole/workspace` (`--workspace`) | the folder serve is jailed to and the tools work in | `/workspace` |

Status of this page: the behaviour of `tole serve` that it describes (credentials,
scopes, a non-root user, the stop) was run on a Linux host against the binary built
from `develop` (`bdb0d28`, `tole 0.12.0`); the unit file passes `systemd-analyze verify`.
**The shell steps (user, folders, secrets, rotation, firewall) were not run as written,
the unit was never started under systemd, Caddy was never run, and no model turn
completed under this configuration.** "What was and was not verified" lists what was
and was not done.

## 1. Install the binary

**Which version.** This page needs a build newer than `v0.12.0`. These are in
`develop` (CHANGELOG `[Unreleased]`) and not in the `v0.12.0` archive: the graceful
SIGTERM drain and `--shutdown-grace` (#1014), `GET /ready` (#1017), `GET /info`
(#1024), the per-device tokens (`tole serve token`, #1320), the session size report
of `tole sessions` and `tole doctor`, and `tole sessions archive` (#1020). With
`v0.12.0`, SIGTERM does not drain (the stop and upgrade steps below do not apply),
there is no `/ready`, and no device token. So, **until the next release is tagged after `v0.12.0`,
build `develop`**; use a release archive once it has these.

A build needs a C toolchain and a Rust toolchain; the repository's `Dockerfile` builds
with Rust 1.97.0, so use that (an older one may fail):

```bash
sudo apt-get install -y build-essential git curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain 1.97.0
. "$HOME/.cargo/env"
# Build a commit of develop (or a tag) on the VPS or on a machine with the same glibc.
git clone https://github.com/codecoradev/tole && cd tole
git checkout <the commit or tag you chose>        # note it: it is your "version"
cargo build --release --locked -p tole-cli        # about 5 minutes on 4 cores
sudo install -m 0755 target/release/tole /usr/local/bin/tole
tole --version
tole serve --help | grep -A1 -- 'token  '         # the `token` subcommand must be listed
```

A release archive, once one has the items above (names as in `release.yml`):

```bash
V=vX.Y.Z                                   # an exact release; read the CHANGELOG first
A=tole-x86_64-unknown-linux-gnu            # or tole-aarch64-unknown-linux-gnu
cd "$(mktemp -d)"
curl -fsSLO "https://github.com/codecoradev/tole/releases/download/$V/$A-$V.tar.gz"
curl -fsSLO "https://github.com/codecoradev/tole/releases/download/$V/checksums-sha256.txt"
sha256sum --check --ignore-missing checksums-sha256.txt     # must print "...: OK"
tar xzf "$A-$V.tar.gz"                                      # one file: tole
sudo install -m 0755 tole /usr/local/bin/tole
```

The archive holds a single `tole` binary linked against glibc; if `tole --version`
fails with `GLIBC_x.y not found` on an old distribution, build it there (as above) or
use the container. The checksum file is not signed (no signature step in
`release.yml` yet): it proves the download is intact, not who made it.

The tools the model uses need `git` and CA certificates on the host:
`sudo apt-get install -y git ca-certificates` (Debian and Ubuntu).

## 2. A service user, the folders and the two secrets

```bash
sudo useradd --system --user-group --no-create-home \
     --home-dir /var/lib/tole/home --shell /usr/sbin/nologin tole
# The home is set here on purpose: tole's `git` tool takes HOME from the passwd entry
# (paths::account_home), not from $HOME, so a ~/.gitconfig must be in THIS directory.
sudo install -d -o tole -g tole -m 0700 /srv/tole/workspace
sudo install -d -m 0755 -o root -g root /etc/tole

# The quoted heredoc writes the text literally (no $ or backtick is expanded).
sudo sh -c 'umask 077; cat > /etc/tole/provider.env' <<'EOF'
TOLE_BASE_URL=https://api.example.com/v1
TOLE_MODEL=your-model
TOLE_API_KEY=replace-me
EOF
sudoedit /etc/tole/provider.env     # put the real provider key there, not in a typed command
printf 'TOLE_SERVE_TOKEN=%s\n' "$(openssl rand -hex 32)" | sudo tee -a /etc/tole/provider.env >/dev/null
sudo chown root:root /etc/tole/provider.env && sudo chmod 0600 /etc/tole/provider.env
```

`provider.env` is root only: systemd reads it and puts the values in the service's
environment, the service never opens the file. **The serve token lives there too**
(`TOLE_SERVE_TOKEN`; run here: serve starts and answers with the token from the
environment alone, with no `--token-file`; and as a non-root user, `/proc/<pid>/environ`
and `cmdline` of the server did not show it to that same user). Unlike a token file the
service user can read, a command the model runs cannot `cat` it; tole marks itself
non-dumpable, and (read from the code, not run) removes the serve token from the
environment of the commands it spawns. Read it back
as an administrator with `sudo grep TOLE_SERVE_TOKEN /etc/tole/provider.env`.
If you prefer a separate token file (`--token-file`), make it `root:tole 0440` (the
model's commands can then read it, see section 6) **and delete the `TOLE_SERVE_TOKEN`
line**: serve takes the file first, so the old environment token no longer
authenticates, but it would stay on disk as a stale secret.

`/var/lib/tole/...` is made by systemd (`StateDirectory=` below), owned by `tole`.
tole has no built-in provider default: set all three of the base URL, the model and
the key, or leave them out and put the provider in
`/var/lib/tole/codecora/tole/config.toml` instead. serve refuses to start without a
credential, and a token file is trimmed of surrounding whitespace (an empty one stops
serve). Keep `provider.env` and the token out of version control and
out of chat.

## 3. The unit

`/etc/systemd/system/tole-serve.service`. (The repository also has a user-unit template,
[`templates/systemd/tole-serve.service`](../templates/systemd/tole-serve.service), for
a per-user daemon with a token file; this one is a system service with a dedicated
user and the secrets in a root-only file.)

```ini
[Unit]
Description=tole serve (loopback, behind a TLS proxy)
Documentation=https://github.com/codecoradev/tole/blob/develop/docs/vps-without-docker.md
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=tole
Group=tole
UMask=0077
# One state tree under /var/lib/tole, created and owned by the service user.
StateDirectory=tole tole/sessions tole/codecora tole/home
StateDirectoryMode=0700
WorkingDirectory=/srv/tole/workspace
Environment=HOME=/var/lib/tole/home
Environment=CODECORA_HOME=/var/lib/tole/codecora
# The PATH of the commands the model runs (run_command). The git tool ignores it and
# looks in /usr/local/bin, /usr/bin, /bin and /opt/homebrew/bin.
Environment=PATH=/usr/local/bin:/usr/bin:/bin
# Read by systemd as root, so the file can stay 0600 root:root. Holds
# TOLE_API_KEY, TOLE_BASE_URL, TOLE_MODEL (set all three) and TOLE_SERVE_TOKEN
# (and TOLE_SERVE_BASIC_USER and TOLE_SERVE_BASIC_HASH when you use Basic).
EnvironmentFile=/etc/tole/provider.env
ExecStart=/usr/local/bin/tole serve \
    --bind 127.0.0.1 --port 7801 \
    --workspace /srv/tole/workspace \
    --sessions-dir /var/lib/tole/sessions
Restart=on-failure
RestartSec=5
# serve drains for --shutdown-grace (20 s) after SIGTERM.
TimeoutStopSec=30

# Hardening for a host WITHOUT tole's command sandbox. It is not that sandbox, and
# several lines below (ProtectKernelTunables, PrivateDevices, NoNewPrivileges) are
# likely to stop bubblewrap: read section 6 before you turn the sandbox on.
NoNewPrivileges=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectSystem=strict
ProtectHome=yes
ReadWritePaths=/srv/tole/workspace
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictSUIDSGID=yes
LockPersonality=yes
RestrictRealtime=yes
SystemCallArchitectures=native
TasksMax=512

[Install]
WantedBy=multi-user.target
```

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now tole-serve
systemctl status tole-serve --no-pager
curl -s http://127.0.0.1:7801/health        # {"protocol":1,"status":"ok","version":"..."}
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:7801/ready                       # 200
sudo grep '^TOLE_SERVE_TOKEN=' /etc/tole/provider.env | sed 's/^TOLE_SERVE_TOKEN=/Authorization: Bearer /' \
  | curl -s -H @- http://127.0.0.1:7801/info     # the header comes from stdin, not from the command line
journalctl -u tole-serve -f
```

- **Bind stays on `127.0.0.1`.** serve speaks plain HTTP; the next section puts TLS
  in front of it. Do not bind it to a public address and do not open port 7801 in
  the firewall.
- **`ProtectHome=yes`** hides `/home`, so the workspace must not live there (it is
  under `/srv`). **`ProtectSystem=strict`** makes everything read-only except the
  state directory and `ReadWritePaths=`: a command the model runs cannot write to
  `/usr` or `/etc`. A client's `cwd` must resolve inside `--workspace`, so extra
  `ReadWritePaths=` entries are only for folders that commands reach by symlink or
  that must be written outside it.
- **If you mean to turn on tole's own command sandbox** (section 6), `RestrictNamespaces=`
  must stay unset, and `ProtectKernelTunables=`, `PrivateDevices=` and `NoNewPrivileges=`
  have to be removed or tested together with it: bubblewrap needs user namespaces and a
  fresh `/proc` and `/dev`.
- **Stopping the unit kills detached jobs.** `job_start` jobs are only detached by process
  group, and `systemctl stop` or a restart kills the whole control group (the default
  `KillMode=control-group`). A running turn is detached and resumes with the next
  prompt; a background job does not survive an upgrade.
- **`--cron`** hosts the scheduler inside serve: add it to `ExecStart`. It runs the
  jobs of the cron store unattended, as `tole` (a script job needs no approval): see
  section 6. A separate `tole cron tick` timer is described in
  [fleet-daemon.md](fleet-daemon.md); it runs script jobs only, and agent jobs that need
  Writes are parked until a `serve --cron` hosts them.
- **Do not run a second server on `/var/lib/tole/sessions`**: each session file has a
  writer lock and a second writer gets `409`.

## 4. TLS and the live stream: Caddy on the host

```bash
sudo apt-get install -y caddy               # or the package of your distribution; see the note on versions below
```

`/etc/caddy/Caddyfile` (the settings are those of
[`templates/container/Caddyfile`](../templates/container/Caddyfile) with the upstream
changed to the loopback; the reasons for each line are in
[container.md](container.md), "TLS and the live event stream"):

```caddyfile
{
	# Caddy's admin API listens on 127.0.0.1:2019 with no credential by default. On this
	# host the model's commands can reach it and could re-route traffic, with the
	# Authorization header, to a server of their choosing. Turn it off.
	admin off
}

tole.example.com {
	request_body {
		max_size 12MB
	}
	header {
		X-Content-Type-Options "nosniff"
		Strict-Transport-Security "max-age=31536000"
		-Server
	}
	reverse_proxy 127.0.0.1:7801 {
		flush_interval -1          # forward every write at once: no batching of text_delta frames
		request_buffers 12MB       # tole refuses chunked request bodies (it needs a Content-Length)
		transport http {
			versions 1.1         # tole speaks HTTP/1.1 and ends a stream by closing it
		}
	}
	# No `encode` block (a compressor holds a text/event-stream back) and no read
	# timeout: POST .../prompt answers only when the whole turn is over.
}
```

```bash
sudo systemctl restart caddy        # not `reload`: it uses the admin API, which is off now
curl https://tole.example.com/health
```

(A restart ends the live streams for a moment; clients reconnect with `after=<seq>`.
Caddy's behaviour with `admin off` and the Debian package's unit is from its
documentation, not run here.)

The `Strict-Transport-Security` header pins the name to HTTPS for a year, so send it
only once the name is final (the container Caddyfile leaves it out for `localhost`).
The name must point at the VPS and ports 80 and 443 must reach Caddy (it fetches
and renews the certificate). **Caddy version:** the proxy behaviour in container.md
was measured on Caddy 2.11.9 (the version pinned in the compose file); a distribution
package may be older, and `request_buffers` and the HTTP/2 `Content-Length` handling
were not measured on it. Run `caddy version`, and if it is older install Caddy from
its own repository, or run `stream_probe.py` below and trust only what it shows.
Create the Caddyfile so the `caddy` user can read it (`sudo tee /etc/caddy/Caddyfile`
from a shell with the default umask). With nginx use
[`templates/container/nginx.conf`](../templates/container/nginx.conf) and change
`proxy_pass` to `http://127.0.0.1:7801`.

**Firewall.** Allow 22, 80 and 443 and nothing else inbound, for example
`sudo apt-get install -y ufw && sudo ufw allow OpenSSH && sudo ufw allow 80,443/tcp && sudo ufw --force enable`
(if SSH is not on port 22, allow its port instead, before you enable the firewall). Check from
another machine that `curl http://<vps-ip>:7801/health` does not connect.

**No public proxy at all.** If only you use it, skip Caddy and reach the loopback
listener through a tunnel: `ssh -N -L 7801:127.0.0.1:7801 you@vps`, then use
`http://127.0.0.1:7801` locally (a loopback URL needs no `https://`). (A private
network such as WireGuard is a different setup that this page does not cover: serve
would have to bind to the private address over plain HTTP, and the client would have to
mark that network as trusted.) The tunnel is the safest option: nothing is exposed and
the lock-out below cannot be triggered from the internet (every local process still
shares the source address `127.0.0.1`, the model's own `curl` included).

Check streaming through the proxy with `scripts/container/stream_probe.py` (see
container.md) before you rely on it:

```bash
python3 scripts/container/stream_probe.py https://tole.example.com \
    --token-file /path/to/a-0600-copy-of-the-token --cwd /srv/tole/workspace
```

(`stream_probe.py` is in the repository, not in the release archive; run it from a
checkout on your own machine. It spends one prompt per phase on the real provider.
Delete the token copy afterwards.)

## 5. Authentication

serve requires a credential on every route except `/health`, `/ready` and the
webhook routes (which keep their own HMAC gate), and refuses to start without one.
Over the internet, only ever behind `https://`: the token or the password travels
in a header of every request.

| Credential | How | Notes |
|---|---|---|
| **Shared bearer token** | `TOLE_SERVE_TOKEN` in `/etc/tole/provider.env` (above), or `--token-file` | One secret for all clients; no scope; changing it needs a restart. |
| **Per-device token** (#1320) | `sudo -u tole env CODECORA_HOME=/var/lib/tole/codecora tole serve token add phone --scope read-only` | A named token per device, `read-only` or `full`, revoked alone (`tole serve token revoke phone`, run the same way): **no restart**. Printed once, stored only as a SHA-256. |
| **HTTP Basic** | add `--auth basic` to `ExecStart`, and `TOLE_SERVE_BASIC_USER` and `TOLE_SERVE_BASIC_HASH` to `provider.env` | One user, one password, no scope. The hash is a secret (an offline attack on it is possible), so keep it in the root-only `provider.env` like the token, not in a file the `tole` user reads. On the loopback behind the proxy it needs no extra flag. The shared token keeps working next to it, for scripts. |

```bash
# Basic: first add `--auth basic` to ExecStart (see the note below), then:
HASH=$(tole serve-hash)            # asks for the password twice on the terminal, without echo (at least 8 characters)
printf "TOLE_SERVE_BASIC_USER=owner\nTOLE_SERVE_BASIC_HASH=%s\n" "$HASH" | sudo tee -a /etc/tole/provider.env >/dev/null
sudo systemctl daemon-reload && sudo systemctl restart tole-serve

# a per-device token (add prints the token once, on stdout; it is never an argument)
T=$(sudo -u tole env CODECORA_HOME=/var/lib/tole/codecora tole serve token add laptop --scope full)
sudo -u tole env CODECORA_HOME=/var/lib/tole/codecora tole serve token list
```

**Basic and the environment.** tole removes the hash from the environment of the
commands it spawns only when `--auth basic` is on (that is when it registers the hash as
a secret); the variable's name is not recognised as a secret on its own, and
`TOLE_SERVE_BASIC_USER` is never removed. So: keep the two Basic lines in
`provider.env` **only while `--auth basic` is in `ExecStart`**, delete both lines if you
go back to token auth, and treat the user name as visible to the model's commands
(choose one that is not your login name). The hash is written without quotes: systemd
leaves `$` in an `EnvironmentFile` value alone (from its documentation; not run).

Run the `token` subcommands as the service user with the **same `CODECORA_HOME`** as
the unit (the store is `$CODECORA_HOME/tole/serve-tokens.jsonl`, and `HOME` plays no
part when it is set), or they write a store the server does not read. The directory
exists once the service has started for the first time, and tole refuses a store
directory that is writable by group or others (`StateDirectoryMode=0700` is fine). A
client reads its own scope from `GET /info` (`"scope":"read-only"` or `"full"`); a
`read-only` token reads everything but can neither start a turn nor answer an approval
(`403`).

What to know before you expose it:

- **A token is approval authority.** Whoever holds a `full` credential can read
  every transcript, start turns on your provider key and **approve the Writes the
  model asks for**, which on this host run as the `tole` user. Treat it like an SSH
  key: `openssl rand -hex 32`, kept in a root-only file, never in a URL, a chat or a
  shell history. A `read-only` token still reads the full transcripts. On a command
  line a token is visible to local users: pass it to curl from stdin, as in section 3.
- **A public name invites a lock-out.** The failed-auth limiter (10 failures a
  minute) counts per source address, and behind Caddy that address is the proxy's: tole
  does not read `X-Forwarded-For`. Anyone who sends ten wrong tokens in a minute
  makes every request, yours included (`/health` and `/ready` too), answer `429` until
  the window passes (run here: eleven bad tokens, then the right one: `429`). Prefer the
  tunnel or a private network, or restrict the proxy to your addresses.
- **Rotate the shared token** (after a lost laptop, a shared screen, or any doubt):
  ```bash
  # the new token goes in through stdin, never as an argument (sudo logs a command line)
  sudo sed -i '/^TOLE_SERVE_TOKEN=/d' /etc/tole/provider.env
  printf 'TOLE_SERVE_TOKEN=%s\n' "$(openssl rand -hex 32)" | sudo tee -a /etc/tole/provider.env >/dev/null
  sudo systemctl restart tole-serve          # the token is read once, at start
  ```
  (This is for a token kept in `provider.env`. With a `--token-file`, replace the file
  instead.)
  Then update every client and check that the old token answers `401`. If it could
  have been used, read the transcripts since the leak for commands you did not
  start, and rotate the provider key (`provider.env`, then restart; revoke the old
  one at the provider). Per-device tokens are separate: revoke the one that leaked.
- **OIDC and per-user identity are not built** (#742 stays parked): one owner, many
  devices.

## 6. What this does not add compared with the container

- **No container boundary.** The model's commands run as the `tole` user on the
  VPS itself, with open network access. The unit's `ProtectSystem=strict`,
  `ProtectHome=yes`, `NoNewPrivileges` and `PrivateTmp` limit what they can write
  and gain, not what they can read: they can read everything the `tole` user can see
  (the ledgers, the config, the workspace), and, if you chose a `--token-file` that
  is `root:tole 0440`, the token. Approve commands one by one, as on a bare host, and
  pass no broad `--allow` pattern to a serve that has a model attached.
- **The whole state directory is writable by those commands.** `StateDirectory=` makes
  `/var/lib/tole` writable for the `tole` user, and so for every command the model runs:
  `config.toml` (the allow list, `[sandbox]`, profiles, webhooks), the cron store, the
  trust records, the skills and the session ledgers (append-only by convention, not
  enforced by the file system). A command that edits them is a persistence surface that
  the next restart picks up. After a session in which you approved something you did
  not fully read, look at `config.toml`, the cron jobs (`sudo -u tole env CODECORA_HOME=/var/lib/tole/codecora tole cron list`) and the
  skills before you trust the next run.
- **The device-token store belongs to the same user as those commands.** A command the
  model runs (an approved interpreter that edits `$CODECORA_HOME/tole/serve-tokens.jsonl`)
  could append a line and mint itself a `full` token; `tole serve token add` refuses
  under a session, but a script that edits the file is not stopped. This is a residual
  recorded in [threat-model.md](threat-model.md); it is one more reason to approve
  commands one by one.
- **Other listeners, other processes and the network are shared.** The model's commands
  can connect to every loopback listener of the host (a database, an admin API: this is
  why the Caddyfile above has `admin off`), read other processes' `cmdline` in `/proc`
  and the world-readable files of `/etc` (for example `/etc/caddy/Caddyfile`), and call
  the provider's metadata endpoint (`169.254.169.254` on most clouds). The container
  recipe gives tole its own network namespace, so the host's loopback listeners and
  other processes are not reachable from it; the metadata endpoint still is, because
  the container's network is open (container.md, "The network is open"). Options, none
  of them tested here: `ProtectProc=invisible` with `ProcSubset=pid` (check it against
  bubblewrap), `IPAddressDeny=169.254.169.254` in the unit, or a firewall rule for the
  `tole` user (`ufw`/`nftables`, `meta skuid`). `ProtectHome=yes` already hides `/home`,
  `/root` and `/run/user`.
- **`--cron` runs the cron store unattended.** With `--cron` in `ExecStart`, the jobs
  in the cron store (writable by those commands, see above) run as `tole` on their
  schedule, and a script job needs no approval. Leave `--cron` out unless you use it.
- **Nothing else of yours on the same user.** Run it as its own user, on a host that
  holds nothing the model must not read; do not share the host with a second
  tenant's data.
- **The serve token and the provider key are not readable by the model's commands** when
  they live only in `provider.env` (root only): tole marks itself non-dumpable, so
  `cat /proc/<pid>/environ` of the server fails for the same user (run here, with the
  token in the environment and a non-root user), and the code removes the serve token and
  secret-shaped variables from the commands it spawns (read from the source, not run;
  `GITHUB_TOKEN` and the provider keys have their own, different rules in
  [threat-model.md](threat-model.md)).
  Whatever you put in a file the `tole` user can read is not covered: a `--token-file`
  that is `root:tole 0440` and, for Basic, a hash file.
- **tole's command sandbox is off by default.** It is opt-in (`[sandbox]` and
  `[sandbox.consumers]` in `/var/lib/tole/codecora/tole/config.toml`, see
  [sandbox-design.md](sandbox-design.md)) and needs `bwrap` (`apt-get install
  bubblewrap`) and unprivileged user namespaces. Whether those are allowed depends on
  the kernel and the distribution (some restrict them by default, and a container's
  default seccomp profile usually forbids them). In `tole serve` an `optional` sandbox
  counts as `required` (nobody can answer a prompt), so a sandbox that cannot start makes
  the consumer refuse to run instead of falling back. **The unit of section 3 is likely
  to stop bubblewrap** (`ProtectKernelTunables=` puts read-only mounts over `/proc/sys`,
  which a new user namespace cannot remount a fresh `/proc` over; `PrivateDevices=` and
  `NoNewPrivileges=` also interfere). That is reasoning from the kernel and systemd
  documentation, not a test. Remove those lines when you enable the sandbox, and check
  under the unit's own restrictions, not from a shell, because `tole doctor` run from a
  shell does not see them:
  ```bash
  sudo systemd-run --pty --wait -p User=tole -p UMask=0077 \
    -p StateDirectory="tole tole/sessions tole/codecora tole/home" -p StateDirectoryMode=0700 \
    -p EnvironmentFile=/etc/tole/provider.env \
    -p Environment=HOME=/var/lib/tole/home -p Environment=CODECORA_HOME=/var/lib/tole/codecora \
    -p NoNewPrivileges=yes -p PrivateTmp=yes -p PrivateDevices=yes -p ProtectSystem=strict \
    -p ProtectHome=yes -p ReadWritePaths=/srv/tole/workspace -p ProtectKernelTunables=yes \
    /usr/local/bin/tole doctor
  ```
  (Not run. Drop the properties you removed from the unit, so that it matches. The
  `EnvironmentFile` keeps `doctor` from printing a "provider is not configured" line
  that would not be a finding.)

## 7. Operating it

- **Logs.** `journalctl -u tole-serve`. Nothing logs a token; an error names a flag
  or a file, never a value.
- **Upgrade.** Install the new binary and restart:
  ```bash
  sudo systemctl stop tole-serve                       # drains for up to 20 s; running turns detach and stay resumable
  sudo cp /usr/local/bin/tole /usr/local/bin/tole.prev # keep the old one for a rollback
  sudo install -m 0755 <the new tole> /usr/local/bin/tole
  sudo systemctl start tole-serve && tole --version
  ```
  The ledgers are append-only and an older binary cannot be assumed to read what a
  newer one wrote: read the CHANGELOG between the versions and back up first. A turn
  that was running resumes with the next prompt (`POST /sessions {"resume": id}`); a
  background job started with `job_start` does not survive the stop (section 3). If a
  drain takes longer than the 20 s grace, tole exits non-zero and the unit may show
  `failed`; that is cosmetic.
- **Back up** `/var/lib/tole` while the service is stopped. The archive holds every
  transcript and the device-token store, so make it owner-only:
  ```bash
  sudo systemctl stop tole-serve
  sudo sh -c 'umask 077; tar czf /root/tole-data-$(date +%F).tgz -C /var/lib tole'
  sudo systemctl start tole-serve
  ```
  The workspace `/srv/tole/workspace` (your files and the session working folders) is
  deliberately not in this archive: back it up separately.
  **Restoring brings back every device token revoked since the backup**
  (`serve-tokens.jsonl` is replayed from the file): revoke or replace all of them
  after a restore. So rehearse a restore into a scratch directory, not over the live
  `/var/lib/tole`.
- **Disk growth.** Nothing in tole removes a settled session file or a spilled image:
  they only grow, and a full disk stops everything. `GET /ready` fails on a volume
  that takes no write but is not a space alarm: watch `df -h /var/lib/tole`. `tole
  sessions` and `tole doctor` print the number, size and age of the session files, and
  `tole sessions archive --to DIR --older-than DAYS` moves settled ones (a dry run
  unless `--execute`; `DIR` must be an owner-only directory the `tole` user can write,
  on another volume if you want the space back; see container.md, "Disk growth", and
  [session-retention-design.md](session-retention-design.md)). Run it as the service
  user with the same `CODECORA_HOME` and `--sessions-dir /var/lib/tole/sessions`.
- **Roll back.** Stop the unit, put `tole.prev` back, start it, after reading the
  CHANGELOG.

## 8. Checklist

- [ ] `https://<name>/health` is `200`; `.../info` is `401` without the token and
      `200` with it; `curl http://<vps-ip>:7801/health` from outside does not connect.
- [ ] `systemctl status tole-serve` is `active (running)`, as user `tole`; the
      firewall allows only SSH, 80 and 443 (or only SSH, with a tunnel).
- [ ] `/etc/tole/provider.env` is `root:root 0600` and holds the serve token (and the
      Basic user and hash, if you use Basic); it is not in git or in a chat; a copy of
      the token is in your password manager only.
- [ ] The binary is an exact commit or release you chose (and, for an archive, whose
      checksum you checked); you read the CHANGELOG step before an upgrade.
- [ ] `stream_probe.py` through Caddy exits 0 (frames spread over the turn, resume
      with `after=<seq>` equals the log).
- [ ] You know a failed-auth flood on a public name locks you out, and chose a
      tunnel, a private network or an address restriction.
- [ ] The model's commands are approved one by one; you know they run as `tole`
      with open network and can read everything that user can.
- [ ] A backup was taken (owner-only) and a restore rehearsed in a scratch directory;
      a token rotation was rehearsed.

## What was and was not verified

Run on one Linux host (2026-11-29) with the binary built from `develop`
(`bdb0d28`, `tole 0.12.0`, built by the build stage of the repository's `Dockerfile`
with two sandbox-forced differences, see container.md), in a scratch directory, with a stand-in provider URL that nothing
listens on:

- **Token auth.** `tole serve` on `127.0.0.1` with the token from `--token-file` and,
  separately, from `TOLE_SERVE_TOKEN` alone: `/health` and `/ready` `200` without a
  credential, `/info` `401` without and `200` with the token (the header also works
  through `curl -H @-` from stdin, and the token was not in the server's command
  line); serve stops at start without a credential
  (`refusing to start an unauthenticated server`); `SIGTERM` drains and exits
  (`shutting down (grace 20s)`, `drained, exiting`).
- **As a non-root user.** Started as an unprivileged `tole` user with a token file at
  `root:tole 0440`: `/info` `200`; another user cannot read the token; the same
  user cannot read `/proc/<pid>/environ` of the server.
- **Per-device tokens.** `tole serve token add` printed a `tole_dt_` token (51
  characters) once; `GET /info` with it reported `"scope":"read-only"`; a `POST
  /sessions` with it was `403` and with the shared token `200`; after
  `tole serve token revoke` the same token was `401` **without a restart**.
- **Basic.** `printf ... | tole serve-hash` (mode `0600` file); `--auth basic` on the
  loopback: right password `200`, wrong password `401`, none `401`; with
  `--bind 0.0.0.0` and no `--allow-insecure-basic` serve refuses to start.
- **The lock-out.** Eleven wrong tokens in a row, then the right one: `429`.
- **The unit** passes `systemd-analyze verify` (systemd 255); `systemd-analyze
  security --offline` scores it 6.5 (MEDIUM). This checks the syntax and the
  directive names, nothing about running.
- **Token in the environment, non-root user.** `TOLE_SERVE_TOKEN` alone, server as an
  unprivileged user: `/info` `200`; that same user cannot read `/proc/<pid>/environ`,
  and the token is not in `/proc/<pid>/cmdline`.
- **Basic through the environment.** `--auth basic` with `TOLE_SERVE_BASIC_USER` and
  `TOLE_SERVE_BASIC_HASH` (the hash has `$` characters) and no hash file: right
  password `200`, wrong password `401`.
- **The claims about the code** (the `git` tool's `HOME` from the passwd entry, the
  device-token store path, the restore hazard, `TOLE_SERVE_TOKEN` and the Basic hash as
  role secrets) were checked against the source and `docs/threat-model.md` by hand;
  they are not run.

**Not run:** the unit under a real systemd (this host has no systemd as PID 1:
`StateDirectory=`, `EnvironmentFile=`, `ProtectSystem=strict` with the workspace in
`ReadWritePaths=`, and the stop and restart behaviour are read from the systemd
documentation, not exercised); any released archive (the `v0.12.0` one lacks the
features of section 1, and the checksum and extract steps follow `release.yml` without
having been run); Caddy or nginx on the host with a public name and a certificate,
Caddy of a distribution package, Basic through Caddy, and `stream_probe.py` through it
(the proxy settings were run in the container recipe on Caddy 2.11.9, see
container.md); bubblewrap on a VPS and under this unit; a glibc older than the build
host's; `--cron` under the unit; the upgrade, backup, restore and rollback commands;
a client from another machine. Also not run: the shell steps of sections 2, 5 and 7 as
written (`useradd`, `install -d`, the heredoc and `printf | sudo tee -a` that write
`provider.env`, the `sed -i` token rotation, `sudo -u tole env ... tole serve token`,
the `grep | sed | curl -H @-` pipeline against `provider.env`, `ufw`, `apt-get`, the
`systemd-run` line, the interactive `HASH=$(tole serve-hash)` form, the `rustup` install), systemd's parsing of an unquoted value with `$` in an
`EnvironmentFile`, any model turn (the provider URL had nothing listening, so streaming
and resume were not exercised here, and no real provider key was used), and the
distribution and glibc this page targets (Debian and Ubuntu; none was named or tried).
