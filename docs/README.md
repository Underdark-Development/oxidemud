# OxideMUD Game Engine Documentation

Welcome to the documentation for the OxideMUD Engine. These manuals and reference guides are organized by role for server administrators and realm builders running, configuring, and expanding an OxideMUD realm.

## Where to Start

- **Server Administrators:** [Getting Started Guide](getting_started.md) → [Server Administration Guide](server_admin.md) → [Immortal Guide](immortal_guide.md) → [MCP Integration Guide](mcp_integration.md)
- **Realm Builders:** [Builder Manual](builder_manual.md) → [Game Mechanics](game_mechanics.md) → [Spade Manual](spade_manual.md) → [Scripting Guide](scripting_guide.md)

## Documentation Directory Map

| Role / Responsibility               | Guide                                          | Description                                                                                                                                        |
| :---------------------------------- | :--------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------- |
| **New Operators & Admins**          | [Getting Started Guide](getting_started.md)    | Quick start with Docker, installation options, server configuration, and connecting clients.                                                       |
| **Server Administrators**           | [Server Administration Guide](server_admin.md) | Configuring, deploying, securing, monitoring, and backing up the MUD server (Docker, TLS proxy, OOM/rate limits, API, `/mcp`).                     |
| **Immortal & Admin Staff**          | [Immortal Guide](immortal_guide.md)            | Access tiers, implemented & planned staff commands, visibility rules (`wizin`/`holylight`), and activity logs.                                     |
| **Realm Builders & Designers**      | [Builder Manual](builder_manual.md)            | Content layout, `content/rules.toml`, TOML template schemas, in-game OLC commands, `@preview` staging, and validation rules.                       |
| **Offline/Online Builders & Staff** | [Spade Manual](spade_manual.md)                | Using the `spade` builder TUI — offline & online `/ws/rpc` editor, 3D realm map, validation, live dashboard, and script console (Client planned).  |
| **AI Agents & Integrators**         | [MCP Integration Guide](mcp_integration.md)    | Connecting AI agents to `/mcp` or running offline `oxide-mcp` for realm building and live simulations.                                             |
| **Gameplay Scriptwriters**          | [Scripting Guide](scripting_guide.md)          | Rhai scripting API, sandbox limits, hooks, hot-reload, and co-located `test_*` script simulation tests.                                            |
| **Game Mechanics Reference**        | [Game Mechanics](game_mechanics.md)            | Combat, death & recovery, rest & regen, progression, skills, stances, groups, quests, factions, crafting, economy, visibility, comms, and weather. |
