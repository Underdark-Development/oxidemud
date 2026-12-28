# Getting Started Guide

Welcome to Oxide MUD! This guide will walk you through installing the server, configuring it, starting the engine, and connecting your first client.

---

## 1. Quick Start with Docker (Recommended)

Oxide MUD distribution packages include a preconfigured `Dockerfile` and `docker-compose.yml`, making Docker the fastest and most portable way to get up and running on Linux, macOS, or Windows.

### Step 1: Extract the Release Package

Unpack the release tarball and enter the directory:

```bash
tar -xzf oxide-v*.tar.gz
cd oxide-v*
```

### Step 2: Start the Server

Run Docker Compose from within the extracted folder:

```bash
docker compose up -d --build
```

This builds a lightweight runtime image using the bundled precompiled server binary (running as the non-root `oxide` user inside the container) and mounts your local directory for persistent data:

- `server.toml` → `/app/server.toml` (Server configuration)
- `content/` → `/app/content/` (Game realm templates, zones, and rooms)
- `data/` → `/app/data/` (SQLite game database and backups)
- `logs/` → `/app/logs/` (Server logs)

The container exposes port **4000** on all interfaces (`4000:4000`) for direct MUD Telnet traffic, and binds port **8080** strictly to host loopback (`127.0.0.1:8080:8080`) for the REST API and WebSocket connections.

### Useful Docker Commands

- **View Live Logs:**
  ```bash
  docker compose logs -f oxide-server
  ```
- **Attach to Interactive Game Console:**
  ```bash
  docker attach oxide-server
  ```
  _(To detach without stopping the server, press `Ctrl-P` followed by `Ctrl-Q`.)_
- **Restart After Config Changes:**
  ```bash
  docker compose restart oxide-server
  ```
- **Stop Server:**
  ```bash
  docker compose down
  ```

---

## 2. Alternative: Native Host Installation

For Linux hosts where you prefer running directly on bare metal or managing services via systemd, use the bundled installer script.

### Step 1: Run the Interactive Installer

From the unpacked archive folder, run:

```bash
./install.sh
```

By default, the installer places files into `~/.oxidemud` (resolving to the invoking user's home directory under `sudo`, or `/root/.oxidemud` when run directly as root). Pass `--install-dir /opt/oxide` to choose a custom path. The installer handles path setup, binary symlinks, and optional systemd service creation.

### Step 2: Launching the Native Binary

Start the game server directly from the command line (using your chosen install directory):

```bash
~/.oxidemud/bin/oxide-server --base-dir ~/.oxidemud
```

Or if you installed systemd services:

```bash
sudo systemctl start oxide
sudo systemctl status oxide
```

---

## 3. Server Configuration

> See the [Server Administration Guide](server_admin.md) for detailed configuration documentation.

The server configuration resides in `server.toml` (in your unpacked directory for Docker, or in `<install-dir>/server.toml` for native host installs). You can configure your realm name/version, client limits, logging, API/WebSocket settings, shutdown delay cap, and game time:

```toml
# server.toml configuration example
config_version = 1
realm_name = "OxideMUD"
# realm_version = "0.1.0"
max_clients = 256

[logging]
retention_days = 5
rotation = "daily"    # "daily", "hourly", or "never"
log_level = "info"
```

When running with Docker, edits to `server.toml` take effect after a container restart:

```bash
docker compose restart oxide-server
```

---

## 4. Connecting a Client

OxideMUD supports Telnet for player sessions and authenticated WebSockets (`/ws/spade`, `/ws/rpc`) for tooling:

- **TinTin++ (Telnet — Recommended for Gameplay):**
  ```bash
  tt++ -r /dev/null localhost 4000
  ```
- **Telnet Fallback:**
  ```bash
  telnet localhost 4000
  ```
- **Spade TUI Realm Builder & Live Dashboard:**
  Online Builder mode requires a `spade`-scoped API key for an `Immortal+` account (generate one from the server console with `apikey generate <username> --scope spade`):
  ```bash
  ./bin/spade connect ws://localhost:8080/ws/spade --api-key <API_KEY>
  ```
  _(Or save the key in `~/.config/spade/config.toml`; see the [Spade Manual](spade_manual.md).)_
- **WebSocket Game Client (`/ws/play` — Planned):**
  Browser-based `/ws/play` game session wiring is not yet mounted on the server; use Telnet to play.

### Accounts, Character Selection & Character Creation

- **Accounts:** Account usernames (3–20 characters: letters, digits, `_`, `-`) and character names are matched case-insensitively while preserving your chosen capitalization. Passwords must be at least 8 characters. Creating a new account signs you directly into Character Selection. Press Enter on a blank password prompt to back out or cancel cleanly.
- **Limits & Takeover:** Non-staff accounts are capped at 10 characters by default (configurable in `content/rules.toml`), and reserved names in `content/reserved_names.toml` are blocked. Logging into a regular account from a second client disconnects the previous session (Immortal+ staff may log into multiple different characters concurrently).
- **Character Selection:** Shows each character's display name, level, current location, and online/linkdead status. Available commands include `<num>` / `play <num>`, `create`, `delete <num>` (requires typing the character's name to confirm), `password`, `motd`, `who`, `logout`, `delaccount`, `help`, and `quit`.
- **Character Creation:** Supports `back` and `cancel` across steps, picking options by number or name, qualitative `info <race|class|skill>` details, live character attribute preview during allocation (using the methods enabled in `content/rules.toml`; race offsets relative to 10 plus class modifiers and your chosen base values), an Appearance menu (`Customize`, `Accept`, or `Randomize`), a multi-line description editor (`/l`, `/r`, `/d [n]`, `/c`, `/h`, `.`), and section editing (`e <section>`) directly from the final summary.

---

## 5. Connecting AI Agents (MCP)

For a running server, AI agents connect **directly** to `oxide-server`'s embedded Streamable HTTP endpoint at `/mcp` — no local `oxide-mcp` binary required. Generate an `mcp`-scoped API key from the server console (`apikey generate myagent --scope mcp`) and configure your MCP client with:

```json
{
  "mcpServers": {
    "oxide-builder": {
      "type": "http",
      "url": "http://localhost:8080/mcp",
      "headers": {
        "Authorization": "Bearer <API_KEY>"
      }
    }
  }
}
```

- **Offline Mode (Direct Local Filesystem, no server required):**
  ```bash
  ./bin/oxide-mcp ./content
  ```

---

## Next Steps

- **Server Administrators:** Read the [Server Administration Guide](server_admin.md) for deployment, TLS proxy setup, backups, API keys, and console commands, and the [Immortal Guide](immortal_guide.md) for staff permissions and moderation.
- **Realm Builders:** Read the [Builder Manual](builder_manual.md) for content templates and OLC commands, the [Game Mechanics](game_mechanics.md) reference for how rules behave in play, the [Spade Manual](spade_manual.md) for the visual studio, and the [Scripting Guide](scripting_guide.md) for Rhai behaviors.
