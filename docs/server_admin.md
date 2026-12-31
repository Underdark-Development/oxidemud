# Server Administration Guide

This guide is for server administrators, systems engineers, and game owners responsible for configuring, deploying, securing, maintaining, and backing up the OxideMUD server.

---

## Starting the Server

The server is distributed as a precompiled executable (`oxide-server`).

### 1. Direct Execution

```bash
./bin/oxide-server [options]
```

### 2. Docker Compose Deployment (Recommended)

OxideMUD includes a `Dockerfile` and `docker-compose.yml` configured for containerized deployment. The image runs `oxide-server` as the non-root `oxide` user and automatically adjusts ownership on bind-mounted directories.

#### File Layout & Volumes

- `./server.toml` (mapped to `/app/server.toml`) — Master server configuration file.
- `./content/` (mapped to `/app/content`) — Realm templates, scripts, banners, and data files.
- `./data/` (mapped to `/app/data`) — SQLite database (`mud.db`) and hourly backups (`data/backups/`).
- `./logs/` (mapped to `/app/logs`) — Rotating log files (`oxide_server_log_*.log`).

The compose file supports `OXIDE_DIR` to point the mounts at a custom host directory, binds Telnet on `4000:4000`, and binds the API/WebSocket port strictly to host loopback (`127.0.0.1:8080:8080`).

#### Build, Launch & Stop

```bash
docker compose up -d --build    # Build and launch in background
docker compose logs -f oxide-server
docker compose restart oxide-server
docker compose down             # Sends SIGTERM for graceful shutdown
```

#### Interactive Server Console

Because `docker-compose.yml` keeps stdin open with a TTY, you can attach to the live console:

```bash
docker attach oxide-server
```

> [!CAUTION]
> **Detaching Safely:** Press `Ctrl + P` followed by `Ctrl + Q` to detach without stopping the server. Pressing `Ctrl + C` sends `SIGINT` — pressing it **twice within 5 seconds** triggers an immediate graceful shutdown.

### 3. Native Host Installer & Deploy Scripts

For bare-metal or systemd hosts, use `scripts/install.sh`:

- `--install-dir <path>` — Target directory (defaults to `~/.oxidemud`, or the invoking user's home under `sudo`).
- `--merge` / `--overwrite` — Mutually exclusive content upgrade modes. By default upgrades preserve existing `content/` and write baseline templates to `content.default/`. `--merge` copies non-conflicting new files; `--overwrite` backs up and replaces `content/`.
- `--install-service` — Installs the systemd service unit (`oxide.service`).
- `--create-symlinks` / `--no-symlinks`, `--non-interactive`.
- Upgrades create a WAL-safe pre-upgrade database backup (`mud.db.pre-upgrade-*`, mode `0600`).

Remote VPS helper: `scripts/deploy.sh <host> [port]` supports `--native`, `-t/--target`, `--merge`, and `--overwrite`.

### 4. Ansible Automation Deployment

The distribution includes [deploy.yml](../ansible/deploy.yml) for pushing precompiled releases from a local admin machine to a remote VPS (Docker or systemd). Copy `ansible/.env.example` to `.env`, set `VPS_HOST`, `VPS_USER`, `VPS_PORT`, `VPS_KEY_PATH`, and `INSTALL_DIR` / `RUN_AS_USER`, then run `ansible-playbook ansible/deploy.yml`.

### 5. Automated VPS Deployment & Restart

For automated remote operations, the repository includes two operator-facing workflows under `.github/workflows/`:

- **`deploy.yml`** — Downloads the release tarball, uploads it over SSH, and runs the installer to **stage** files on the VPS (never restarts the running server). Supports `content_mode` (`preserve`, `merge`, `overwrite`). Skipped unless `VPS_DEPLOY_ENABLED` is `true`.
- **`restart.yml`** — Companion to `deploy.yml` for `docker` mode. Rebuilds the image cleanly, disables auto-respawn on the old container, and sends `SIGUSR1` to trigger an internal 5-minute announced restart countdown before starting the new container.

Docker deployments stage through a temporary installer container because the running container owns its data and content. The VPS SSH user needs Docker access, which is effectively root-equivalent. The installer preserves live data ownership and restores the content owner when replacing templates. The VPS needs network access to build the installer image, including its SQLite backup tool. Deploy a release that includes Docker staging support; older release archives do not recognize the installer option. Systemd deployments require unattended sudo access.

| Kind     | Name                 | Value                                                    |
| :------- | :------------------- | :------------------------------------------------------- |
| Secret   | `VPS_HOST`           | VPS IP or hostname                                       |
| Secret   | `VPS_USER`           | SSH user on the VPS                                      |
| Secret   | `VPS_PORT`           | SSH port (default `22`)                                  |
| Secret   | `VPS_SSH_KEY`        | Private key contents                                     |
| Secret   | `TUNNEL_TOKEN`       | (Docker mode) Cloudflare Tunnel token                    |
| Variable | `VPS_DEPLOY_ENABLED` | `true` to enable deploys                                 |
| Variable | `VPS_DEPLOY_MODE`    | `docker` (default) or `systemd`                          |
| Variable | `VPS_INSTALL_DIR`    | (Optional) Remote install dir, default `$HOME/.oxidemud` |
| Variable | `VPS_RUN_AS_USER`    | (Optional) Service owner on the VPS, default `oxide`     |

### 6. CLI Options & Path Layout

| Flag                 | Short | Default         | Description                                                                |
| :------------------- | :---- | :-------------- | :------------------------------------------------------------------------- |
| `--help`             | `-h`  | —               | Print usage information and exit.                                          |
| `--version`          | `-V`  | —               | Print version and exit.                                                    |
| `--base-dir <dir>`   | `-B`  | `<current dir>` | Base directory; all paths below resolve relative to it.                    |
| `--host <IP>`        | `-H`  | `127.0.0.1`     | Bind IP for the Telnet listener.                                           |
| `--port <port>`      | `-p`  | `4000`          | Bind TCP port for the Telnet listener.                                     |
| `--validate-content` | —     | —               | Strictly validate `server.toml` + content tree, print report, and exit.    |
| `--migrate-content`  | —     | —               | Upgrade `server.toml` + content templates (dry-run by default), then exit. |
| `--write`            | —     | —               | Apply upgrades in place when paired with `--migrate-content`.              |

Derived paths: `<base>/server.toml`, `<base>/content`, `<base>/content/motd.txt`, `<base>/content/banner.txt`, `<base>/data/mud.db`, `<base>/data/backups`, `<base>/logs`.

### 7. Firewall & Storage Requirements

- Allow inbound TCP `4000` for Telnet (`sudo ufw allow 4000/tcp` or `firewall-cmd --add-port=4000/tcp --permanent`).
- Keep `./data` on local storage (`ext4`, `xfs`, `APFS`, `NTFS`) — **do not** mount SQLite WAL databases over network filesystems (NFS, EFS, CIFS, VM shared folders).

---

## Server Configuration (`server.toml`)

```toml
config_version = 1
realm_name = "OxideMUD"
# realm_url = "https://my-awesome-mud.org"
# realm_version = "0.1.0"
max_clients = 256                 # 0 falls back to 256 with a warning
default_prompt = "<%h/%Hhp %m/%Mmp> "

[logging]
retention_days = 5
rotation = "daily"                # "daily", "hourly", or "never"
log_level = "info"                # "error", "warn", "info", "debug", "trace" (RUST_LOG overrides)

[shutdown]
max_delay_mins = 300              # Cap for delayed shutdown requests (minutes)
login_lockout_mins = 5            # Block non-Immortal logins inside final window (0 = disabled)

[api]
enabled = true
bind_addr = "0.0.0.0:8080"        # Default if omitted is "127.0.0.1:8080"
trusted_proxies = []              # Trusted proxy IPs/CIDRs for forwarded client IPs

[api.tls]
# Native TLS serving is not yet enabled on the HTTP/WS listener.
# Terminate TLS at a reverse proxy (Cloudflare Tunnel, Caddy, Nginx) for public deployments.
allow_insecure_http = true

[api.mcp]
enabled = true
# Loopback hosts, realm_url's host, and api.tls.acme_domain are allowed automatically.
# Add extra hostnames when serving behind a proxy or tunnel on another public domain.
# allowed_hosts = ["mud.example.com"]
max_body_bytes = 2097152          # 2 MiB default request body limit

[websocket]
enabled = true
ping_interval_secs = 30
max_message_size_bytes = 65536

[time]
real_minutes_per_game_hour = 24
days_per_season = 30
start_season = "spring"
start_hour = 6
```

- **Legacy aliases:** `server_name`, `server_url`, and `server_version` still parse with deprecation warnings; run `oxide-server --migrate-content --write` (with `--base-dir <dir>` if non-default) to upgrade.
- **Fallback defaults:** If `server.toml` is missing or omits fields, `default_prompt` falls back to `"<%hhp %hmhp> "` and `api.bind_addr` falls back to `"127.0.0.1:8080"`.
- **Reserved names:** Edit `content/reserved_names.toml` to customize blocked character names and staff prefixes.
- **Shutdown/restart login lockout:** When a scheduled shutdown or restart is within `[shutdown] login_lockout_mins` (default `5`; set `0` to disable), new player logins, account signups, and world entry are blocked while `Immortal`+ accounts remain allowed with a notice. In-progress character creation still saves the character before disconnecting. A pending countdown warning (and the Immortal-only restriction line during the lockout window) is shown after the MOTD before the login prompt and appended to `motd`.
- Changes to `server.toml` require a server restart to take effect. Run `oxide-server --validate-content` before restarting.

> [!IMPORTANT]
> **TLS Termination:** The built-in HTTP/WS server currently binds plain TCP even if `cert_path`, `acme_domain`, or `auto_dev_cert` are set. Binding to a non-loopback address without `allow_insecure_http = true` refuses to start. Always place public deployments behind **Cloudflare Tunnel**, **Caddy**, or **Nginx**.

### Reverse Proxy Client IPs (`[api] trusted_proxies`)

By default (`trusted_proxies = []`), API auth rate limiting ignores `CF-Connecting-IP` and `X-Forwarded-For` headers so direct clients cannot spoof their IP. When running behind a reverse proxy or tunnel, list the proxy's peer IP(s) or CIDR range(s):

- **Local Caddy / Nginx on the same host:** `trusted_proxies = ["127.0.0.1", "::1"]`
- **Docker Compose / Cloudflare Tunnel (`cloudflared`):** `trusted_proxies = ["127.0.0.1", "172.18.0.0/16"]` (adjust to your Docker bridge subnet)

When a request arrives from a matching peer, OxideMUD reads `CF-Connecting-IP` first, otherwise walks `X-Forwarded-For` from right to left and uses the first address that is not itself a trusted proxy. Non-loopback IPv6 addresses are bucketed by `/64` prefix. Never add `0.0.0.0/0` or `::/0` to `trusted_proxies`, as that would allow any client to spoof forwarded headers.

### Production Reverse Proxy: Cloudflare Tunnel (Recommended)

1. Create a Tunnel in the Cloudflare Zero Trust Dashboard and set `TUNNEL_TOKEN=...` and `COMPOSE_PROFILES=tunnel` in `.env`.
2. Route your public hostname (e.g. `mud.example.com`) to `HTTP` → `oxide-server:8080` and confirm DNS has a proxied `CNAME` (no conflicting `A`/`AAAA` record).
3. Keep `bind_addr = "0.0.0.0:8080"` inside `server.toml` (host stays protected via `127.0.0.1:8080:8080` in `docker-compose.yml`).
4. Telnet (port `4000`) is raw TCP and is **not** tunneled through Cloudflare; use a DNS-only (grey cloud) hostname or direct IP for Telnet clients.

### Alternate Reverse Proxy: Caddy

Run Caddy exposing ports `80`/`443` with `reverse_proxy 127.0.0.1:8080` alongside `oxide-server` mapped to `4000:4000` and `127.0.0.1:8080:8080`.

---

## Security, OOM Protection & Rate Limits

### RAM-Aware Memory Guard

The server samples host and cgroup memory every second, reserving `max(15%, 128 MiB)` (capped at 50% of total RAM) as an OS buffer. When usable headroom drops below 20 MiB, it sheds load gracefully — pausing new TCP accepts, password hashing, `simulate.*`, and `content.write` — without dropping connected players or blocking `content.discard`, `imm.shutdown`, or `imm.kick`. Concurrent password hashing permits scale automatically with available RAM and CPUs (`1`–`16`).

### Rate Limiting, Input Bounds & Sanitization

- **Active TCP connections per IP:** `16` public (`64` loopback).
- **New TCP connections per IP:** `20/min` public.
- **Account creations per IP:** `5/hour` public.
- **Failed logins per IP:** `10` in 5 minutes triggers a `60s` cooldown (public).
- **Per-connection login bounds:** Pre-auth `60s` read timeout, `256`-byte line cap, `3` strikes before disconnect. Post-auth creation/menu `600s` timeout, `1024`-byte line cap. In-game `4096`-byte line cap.
- **Failed API auth per IP:** `20/min` triggers a `60s` HTTP `429 Too Many Requests` cooldown (public).
- **Command rate limit:** Token bucket of `20` burst / `10/s` refill for players (`100` burst / `50/s` for Builder+ or active multi-line editor); `50` consecutive throttled commands disconnects.
- **Bounded outbound queue:** `256` messages per client; slow consumers are disconnected rather than exhausting server memory.
- **Ingress & chat sanitization:** C0/C1 control bytes and ANSI escapes are stripped on ingress. Player chat allows foreground colors (`black` remaps to `bright-black`) and mild modifiers (`bold`, `dim`, `italic`, `underline`, `strike`); background colors, `blink`, `hidden`, and `reverse` are stripped.

---

## REST, WebSocket & MCP API Reference

The API listener mounts:

- **REST (64 KiB body cap):** `GET /api/players`, `GET /api/character/:name`, and 18 `POST /api/imm/*` routes (`put_item`, `teleport`, `force_command`, `kick`, `set_stat`, `load_mob`, `load_item`, `gecho`, `advance`, `stat`, `heal`, `damage`, `kill`, `revive`, `set_alignment`, `set_faction`, `purge_room`, `shutdown`).
- **Streamable HTTP MCP:** `/mcp` — Embedded stateless MCP endpoint for AI agents (configurable via `[api.mcp]`; `2 MiB` default body cap). See [MCP Integration Guide](mcp_integration.md).
- **WebSockets:** `GET /ws/spade` (telemetry + live logs) and `GET /ws/rpc` (JSON-RPC 2.0 for Spade, MCP, and automation).
- **Authentication & Scopes:** Bearer UUID API keys. `/ws/spade` requires the `spade` scope and `Immortal+` access. REST, `/mcp`, and `/ws/rpc` accept either `mcp` or `spade` scope with per-method role checks (`Builder+` for `simulate.*`, `Immortal+` for `content.*` and most `imm.*`, `Admin` for `imm.shutdown`, `imm.cancel_shutdown`, and restart-required `content.commit`).
- **Safety & Limits:** Destructive endpoints (`force_command`, `kick`, `kill`, `purge_room`, `shutdown`, `cancel_shutdown`, `content.delete`, `content.delete_batch`, `content.rename_area`, `content.commit`, `content.discard`) require `confirm: true`. `content.rename_area` (`from`, `to`, optional replacement `area.toml` as `content`) stages an area move and rewrites references to it in content files and scripts; saved player locations are not migrated. Content writes are capped at `1 MiB`, `/ws/rpc` allows `16` concurrent calls per connection, and online simulations cap at `2` concurrent runs with a `10s` timeout.

---

## Persistence and SQLite WAL Mode

The engine stores live game state in memory and persists accounts, characters, and realm state to SQLite (`data/mud.db`) with Unix `0600` file permissions enforced on open:

- **Write-Ahead Logging (WAL):** Allows concurrent reads alongside writes.
- **Foreign-Key Integrity:** Enforces relational constraints across saved records.
- **Lock Wait Timeout:** Waits up to 5 seconds on brief database lock contention.

Every **5 seconds** during maintenance, modified player records flush to SQLite. Every **hour**, an online hot backup writes to `data/backups/`, keeping **7 daily** and **4 weekly** backups automatically.

---

## Server Lifecycle

### Startup Sequence

1. Parse CLI options.
2. Load `server.toml`.
3. Initialize stdout, live-broadcast, and rotating file logging (and prune expired logs).
4. Load content templates under `content/` (areas, rooms, mobs, items, races, classes, deities, skills, skill groups, recipes, quests, factions, shops, affixes, sets, passives, stances, scripts, `rules.toml`, `reserved_names.toml`, `socials.toml`, `weather.toml`, `motd.txt`, `banner.txt`).
5. Validate templates (zero spawns emits a warning and falls back to the Void).
6. Open SQLite database (applying migrations and `0600` permissions).
7. Seed the initial realm (including the permanent Void room).
8. Initialize the Rhai scripting runtime (lazy per-script compilation).
9. Bind Telnet and API/WebSocket listeners and start the game loop.

### Game Loop Ticks

Intervals marked _(configurable)_ default to the values shown and can be tuned in `content/rules.toml`:

- **Player State (250 ms):** Stun timers and spellcast completion.
- **Skill Decay (1 s):** Cooldowns and timed effect expirations.
- **Room Pulse (2 s):** Room-attached Rhai ambient pulse scripts (per-room intervals bounded by `content/rules.toml`).
- **Combat Pulse (2 s, _configurable_):** Combat attacks, weapon timers, AI pulses, stances, and group formation effects.
- **Maintenance (5 s):** Corpse decay, skill-gate checks, group disconnect-grace cleanup (60s), linkdead combat expiry (15s post-combat / 180s cap), shop restocks, area resets, dirty DB flush, hourly log pruning, and hourly backups.
- **Set Bonus (10 s):** Equipment set bonus re-evaluation.
- **Time (default 24 s):** Advances 1 in-game minute per `real_minutes_per_game_hour` real seconds.
- **Weather (300 s, _configurable_):** Rolls per-area weather updates.
- **Big Tick (30–90 s random, _configurable_):** HP/resource regeneration, unconscious bleed-out, and prompt refresh.

### Hot-Reload, Staging & Live Commits

- **Local `.toml` template hot-reload is disabled.** Local edits to TOML templates require a server restart. Rhai scripts (`content/scripts/`), `content/motd.txt`, and `content/banner.txt` hot-reload automatically on changes; reading these files does not trigger a reload.
- **Staging overlay (`content/.staging/`):** Live edits via MCP online mode or `@preview` OLC stage into `content/.staging/` (deletions tracked in `tombstones.json`), isolated from live players and ignored by the file watcher.
- **Publishing (`content.commit`):** Validates the merged tree and checks database referential integrity before promoting files. Hot-safe edits commit live for `Immortal+` with `confirm: true`. Deletions and structural edits (`rules.toml`, races, classes, skills, skill groups, passives, sets, affixes, stances) require `Admin` + `confirm: true`, promote to disk, flag the server as pending restart, and optionally schedule shutdown via `delay_mins`. Use `content.status`, `content.diff`, and `content.discard` to inspect or revert staged changes.

### Signals & Graceful Shutdown

- **`SIGINT` (Ctrl+C):** Press twice within 5 seconds on Unix for immediate graceful shutdown (first press warns and resets after 5s).
- **`SIGTERM` / `SIGQUIT`:** Immediate graceful shutdown.
- **`SIGUSR1`:** Schedules a 5-minute announced restart countdown.
- **Console / In-Game / API:** `shutdown now` (console bare `shutdown` prompts `y/N`; in-game bare `shutdown` only prints usage), `shutdown <minutes>` (capped at `[shutdown] max_delay_mins`, default `300`), `shutdown cancel`.

During shutdown, the server stops accepting new connections, notifies connected players, waits up to **5 seconds** for the game loop and active connections to drain, saves and despawns remaining linkdead combat entities, saves online players, realm time, and weather states, and exits cleanly.

---

## Welcome Banner, MOTD & Markup

`content/banner.txt` displays before login; `content/motd.txt` displays after login and via `motd`. Both hot-reload on save and support inline markup tags:

- **Colors:** `{red}`, `{green}`, `{yellow}`, `{blue}`, `{magenta}`, `{cyan}`, `{white}`, `{black}`, `{default}`, `{grey}` / `{gray}`.
- **Bright colors:** `{bright-red}`, `{bright-green}`, `{bright-yellow}`, `{bright-blue}`, `{bright-magenta}`, `{bright-cyan}`, `{bright-white}`, `{bright-black}` (camelCase variants like `{brightRed}` also work).
- **Backgrounds:** `{bg:red}`, `{bg:green}`, `{bg:blue}`, etc.
- **Modifiers:** `{bold}`, `{dim}`, `{italic}`, `{underline}`, `{blink}`, `{reverse}`, `{hidden}`, `{strike}`.
- **Closing & escaping:** Close with `{/}` or `{/bold}`. Escape literal braces as `{{` and `}}`.

---

## Console and Logging

### Server Logs

Logs write to stdout, the live Spade broadcast stream, and rotating files in `<base>/logs` named `oxide_server_log_YYYYMMDD_HHMMSS.log`.

- **Rotation:** Controlled by `logging.rotation` (`daily`, `hourly`, or `never`; defaults to `daily`).
- **Pruning:** Files older than `logging.retention_days` are pruned on startup and hourly thereafter.
- **Verbosity:** Controlled by `logging.log_level` (`error`, `warn`, `info`, `debug`, or `trace`; defaults to `info`). `RUST_LOG` overrides the config when set.
  - `error` — Failures in core infrastructure such as database I/O, migrations/backups, password hashing, file watching, or background task crashes.
  - `warn` — Security alerts (failed logins, brute-force IP cooldowns, rate-limit/flood disconnects, unauthorized API/RPC calls, path traversal blocks), memory-pressure load shedding, timeouts, script load/runtime errors, recoverable data issues, and destructive or high-privilege staff/console audit events.
  - `info` — Server lifecycle milestones (startup, shutdown, migrations, hot-reloads, backups), connections opening/closing, account and character lifecycle events, session takeovers, content staging/commits, and non-destructive state-changing staff API actions.
  - `debug` — Verbose diagnostics and routine gameplay details (realm time/season changes, partial set-bonus checks, skill-gate auto-unequips, per-tick shutdown countdown broadcasts, read-only API calls, socket read/write errors, and prompt updates).

### Console Commands

- **General:**
  - `help [command|topic]` — Show available console commands or topic help.
  - `save` — Queue dirty entities to flush on the next persistence tick.
  - `broadcast <message>` — Send an administrative broadcast to all connected players.
  - `online` (or `who`) — List connected players with entity ID, username, character, access level, and location.
  - `kick <username_or_character>` — Disconnect an active player.
  - `shutdown [now|<minutes>|cancel]` — Bare `shutdown` prompts `y/N` to stop immediately; `<minutes>` schedules an announced countdown; `cancel` aborts a pending schedule.
  - `wipe world [--keep <categories>]` — Permanently deletes world content and characters while preserving accounts, API keys, and root configuration, printing step-by-step progress as it runs. Console-only (never available in-game, via REST, WebSocket RPC, or MCP).

> [!CAUTION]
> **Using `wipe world`:**
>
> - **Deleted:** All characters, persisted entities (rooms, items, inventories, equipment, nested containers, skills, quests), reports and replies, weather states, the world clock, `.staging/`, and every file inside the 17 content subdirectories (`affixes`, `areas`, `classes`, `deities`, `factions`, `items`, `mobs`, `passives`, `quests`, `races`, `recipes`, `scripts`, `sets`, `shops`, `skills`, `skill_groups`, `stances`) except those listed in `--keep`.
> - **Preserved:** Registered accounts, API keys and scopes, `server.toml`, root files inside `content/` (`rules.toml`, `socials.toml`, `weather.toml`, `reserved_names.toml`, `motd.txt`, `banner.txt`, `README.md`), existing scheduled backups under `data/backups/`, and any categories passed via `--keep` (comma-separated, no spaces; e.g., `wipe world --keep races,classes,skills,skill_groups,items,scripts`).
> - **No automatic backup & strict confirmation:** No pre-wipe backup is created. Unrecognized `--keep` values and unsafe symlinked content directories are rejected immediately before confirmation. If kept categories reference deleted templates or scripts (or preserved root/kept files have parse errors), warnings list the exact issues before prompting. You must type exact, case-sensitive `WIPE WORLD` to proceed; any other input cancels with no changes.
> - **Shutdown-then-wipe:** After confirmation, connected players are disconnected without saving, the server drains cleanly, prints live `[1/4]`–`[4/4]` wipe progress (including per-directory results), and exits cleanly. Docker (`restart: unless-stopped`) and systemd (`Restart=always`) automatically boot back up into the fresh world; manual runs simply start `oxide-server` again.

- **Account Management:**
  - `account list` — List registered accounts.
  - `account create <username> <password> [access_level]` — Create an account (password ≥ 8 chars; supports `play`, `build`, `imm`, `god`, `adm` aliases).
  - `account info <username>` — Show account details and timestamps.
  - `account set-access <username> <level>` — Change access level (prompts `y/N`; updates live session if online).
  - `account set-password <username>` — Reset account password (prompts `y/N`; ≥ 8 chars).
- **Character & API Key Management:**
  - `character set <character_name> <field> <value>` — Update `level`, `xp` (alias `experience`), `name`, `race`, or `class` **in the SQLite database only** (prompts `y/N`; does not modify an active in-memory session).
  - `apikey generate <username> [-d|--description <text>] [-s|--scope <mcp,spade>] [-e|--expires <duration>]` — Generate an API key (default scope `mcp`; comma-separated scopes; durations like `30d`, `2w`, `6m`, `1y`).
  - `apikey list` — List active API keys with scopes, expiry, and descriptions.
  - `apikey revoke <key>` — Revoke and delete an API key.
  - `apikey scope <key> add|remove <scope>` — Add or remove `mcp` / `spade` scope on an existing key.
