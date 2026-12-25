# OxideMUD Game Engine Documentation

Welcome to the documentation for the OxideMUD Engine. This directory contains comprehensive manuals and reference guides tailored to the different roles and responsibilities involved in running, building, and customizing the MUD world.

## Documentation Directory Map

Select the guide below that corresponds to your area of responsibility:

| Role / Responsibility                 | Guide                                          | Description                                                                                                                                          |
| :------------------------------------ | :--------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------- |
| **New Operators & Admins**            | [Getting Started Guide](getting_started.md)    | Quick start with Docker, installation options, server configuration, and connecting clients.                                                         |
| **Server Administrators**             | [Server Administration Guide](server_admin.md) | Configuring, deploying, securing, monitoring, and backing up the MUD server (Docker, TLS proxy, OOM/rate limits, API).                               |
| **Immortal & Admin Staff**            | [Immortal Guide](immortal_guide.md)            | Access tiers, implemented & planned staff commands, visibility rules (`wizin`/`holylight`), and auditing.                                            |
| **World Builders & Designers**        | [Builder Manual](builder_manual.md)            | World-building layout, TOML template schemas, OLC commands, `@preview` staging, and validation rules.                                                |
| **Offline/Online Builders & Players** | [Spade Manual](spade_manual.md)                | Using the `spade` builder TUI — offline & online `/ws/rpc` editor, map view, validation, live dashboard, and script console (Client Mode planned).   |
| **AI Agents & Integrators**           | [MCP Integration Guide](mcp_integration.md)    | Setting up and utilizing the Model Context Protocol (MCP) server for automated world-building and real-engine simulations.                           |
| **Gameplay Scriptwriters**            | [Scripting Guide](scripting_guide.md)          | Rhai scripting API, sandbox limits, hooks, hot-reload, and co-located `test_*` script simulation tests.                                              |
| **Game Mechanics Reference**          | [Game Mechanics](game_mechanics.md)            | Combat, death & ghost, rest & regen, progression, skills, stances, groups, quests, factions, crafting, economy, visibility, comms, and time/weather. |
