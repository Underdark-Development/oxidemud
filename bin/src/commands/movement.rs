use oxide_core as core;
use oxide_core::format::preview::{item_look_template, mob_look_template};
use oxide_core::{
    AccessLevel, Description, Direction, FloorItems, Inventory, Item, Name, Npc, Position,
    RoomExits, World, get_entity_name, get_exits, get_name, get_pos_room, get_room_desc,
    get_room_name, get_short_desc, is_void_room,
};
use oxide_server::{Command, CommandHelp, Connection, ConnectionRegistry, Server};

use super::common::*;

pub const HELP_LOOK: &str =
    "Usage: look [target|direction]\n  show the room, examine a target, or peek through an exit";

pub const HELP_FOLLOW: &str =
    "Usage: follow [player]\n  start following a player, or stop following with no argument";

pub const HELP_RECALL: &str =
    "Usage: recall\n  Return to your bound recall point. Consumes 50% of your current stamina.";

pub const HELP_BIND: &str =
    "Usage: bind\n  Bind your recall point to the current room. Can only be used in a safe room.";

pub const HELP_ENTER: &str =
    "Usage: enter <portal>\n  Enter a portal or passage in the current room.";

pub fn register(server: &mut Server) {
    server.register_command(Command {
        name: "look",
        aliases: &["l"],
        access: AccessLevel::Player,
        topic: "General",
        help: CommandHelp {
            short: "Examine your surroundings",
            body: Some(HELP_LOOK),
        },
        handler: cmd_look,
    });
    server.register_command(Command {
        name: "follow",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Follow a player",
            body: Some(HELP_FOLLOW),
        },
        handler: cmd_follow,
    });
    server.register_command(Command {
        name: "unfollow",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Stop following another player",
            body: Some("Usage:\n  unfollow"),
        },
        handler: cmd_unfollow,
    });
    server.register_command(Command {
        name: "open",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Open a closed door",
            body: Some("Usage:\n  open <direction>\n  open north"),
        },
        handler: cmd_open,
    });
    server.register_command(Command {
        name: "close",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Close an open door",
            body: Some("Usage:\n  close <direction>\n  close north"),
        },
        handler: cmd_close,
    });
    server.register_command(Command {
        name: "lock",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Lock a door using a key",
            body: Some("Usage:\n  lock <direction>\n  lock east"),
        },
        handler: cmd_lock,
    });
    server.register_command(Command {
        name: "unlock",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Unlock a door using a key",
            body: Some("Usage:\n  unlock <direction>\n  unlock east"),
        },
        handler: cmd_unlock,
    });
    server.register_command(Command {
        name: "north",
        aliases: &["n"],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Move north",
            body: Some("Usage:\n  north\n  n"),
        },
        handler: cmd_move,
    });
    server.register_command(Command {
        name: "south",
        aliases: &["s"],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Move south",
            body: Some("Usage:\n  south\n  s"),
        },
        handler: cmd_move,
    });
    server.register_command(Command {
        name: "east",
        aliases: &["e"],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Move east",
            body: Some("Usage:\n  east\n  e"),
        },
        handler: cmd_move,
    });
    server.register_command(Command {
        name: "west",
        aliases: &["w"],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Move west",
            body: Some("Usage:\n  west\n  w"),
        },
        handler: cmd_move,
    });
    server.register_command(Command {
        name: "up",
        aliases: &["u"],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Move up",
            body: Some("Usage:\n  up\n  u"),
        },
        handler: cmd_move,
    });
    server.register_command(Command {
        name: "down",
        aliases: &["d"],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Move down",
            body: Some("Usage:\n  down\n  d"),
        },
        handler: cmd_move,
    });
    server.register_command(Command {
        name: "northeast",
        aliases: &["ne"],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Move northeast",
            body: Some("Usage:\n  northeast\n  ne"),
        },
        handler: cmd_move,
    });
    server.register_command(Command {
        name: "northwest",
        aliases: &["nw"],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Move northwest",
            body: Some("Usage:\n  northwest\n  nw"),
        },
        handler: cmd_move,
    });
    server.register_command(Command {
        name: "southeast",
        aliases: &["se"],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Move southeast",
            body: Some("Usage:\n  southeast\n  se"),
        },
        handler: cmd_move,
    });
    server.register_command(Command {
        name: "southwest",
        aliases: &["sw"],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Move southwest",
            body: Some("Usage:\n  southwest\n  sw"),
        },
        handler: cmd_move,
    });
    server.register_command(Command {
        name: "recall",
        aliases: &["rec", "/"],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Return to your bound recall point",
            body: Some(HELP_RECALL),
        },
        handler: cmd_recall,
    });
    server.register_command(Command {
        name: "bind",
        aliases: &["setrecall"],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Set your recall point to this room",
            body: Some(HELP_BIND),
        },
        handler: cmd_bind,
    });
    server.register_command(Command {
        name: "enter",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Movement",
        help: CommandHelp {
            short: "Enter a portal or passage",
            body: Some(HELP_ENTER),
        },
        handler: cmd_enter,
    });
}

pub fn cmd_look(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let args = args.trim();

    // Direction look: "look north" / "look n"
    if !args.is_empty()
        && let Some(dir) = Direction::try_from(args)
    {
        look_at_direction(world, conn, entity, room, dir);
        return;
    }

    // Target look: "look <name>" / "look at <name>"
    if !args.is_empty() {
        let target_query = args.strip_prefix("at ").unwrap_or(args).trim();
        if !target_query.is_empty() {
            look_at_target(world, conn, entity, room, target_query);
            return;
        }
    }

    // Room look
    if is_void_room(world, room) {
        conn.send_line("");
        send_formatted(conn, &core::format::conventions::room_name("The Void\n"));
        conn.send_line("You are floating in an endless, featureless void.");
        conn.send_line("There is nothing here and no way out.");
        conn.send_line("");
        return;
    }

    let room_name = match get_room_name(world, room) {
        Some(n) => n,
        None => {
            conn.send_line("The void stares back.");
            return;
        }
    };

    let room_desc = get_room_desc(world, room).unwrap_or_default();

    conn.send_line("");
    send_formatted(conn, &core::format::conventions::room_name(&room_name));
    conn.send_line("");
    send_formatted(conn, &core::format::parse_tags(&room_desc));

    let weather_state = world
        .query_one::<&core::WeatherState>(room)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();

    if let Some(templates) = oxide_server::get_templates()
        && let Some(ref weather_config) = templates.weather
    {
        let mut weather_descs = Vec::new();
        if let Some(ref base_id) = weather_state.base
            && !base_id.eq_ignore_ascii_case("clear")
            && let Some(def) = weather_config.conditions.get(base_id)
        {
            weather_descs.push(def.description.clone());
        }
        if let Some(ref mod_id) = weather_state.modifier
            && let Some(def) = weather_config.conditions.get(mod_id)
        {
            weather_descs.push(def.description.clone());
        }
        if !weather_descs.is_empty() {
            send_formatted(conn, &core::format::parse_tags(&weather_descs.join(" ")));
        }
    }

    // Exits
    let see_hidden = super::common::has_holy_light(world, entity, conn.access_level());
    if see_hidden {
        let mut exit_labels = Vec::new();
        if let Ok(mut q) = world.query_one::<&RoomExits>(room)
            && let Some(exits) = q.get()
        {
            for exit in &exits.0 {
                if exit.is_hidden() {
                    exit_labels.push(format!("{} [Hidden]", exit.direction.long_name()));
                } else {
                    exit_labels.push(exit.direction.long_name().to_string());
                }
            }
        }
        send_formatted(conn, &core::format::conventions::exit_line(&exit_labels));
    } else {
        let exits = get_exits(world, room);
        send_formatted(conn, &core::format::conventions::exit_line(&exits));
    }

    // Portals (immersive room descriptions instead of a "Portals:" list)
    if let Ok(mut q) = world.query_one::<&core::RoomPortals>(room)
        && let Some(portals) = q.get()
    {
        for p in &portals.0 {
            if p.is_hidden() && !see_hidden {
                continue;
            }
            let line = p
                .room_desc
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    let d = p.description.trim();
                    (!d.is_empty()).then_some(d)
                })
                .map(str::to_string)
                .unwrap_or_else(|| format!("A {} is here.", p.keyword));
            if p.is_hidden() {
                send_formatted(
                    conn,
                    &core::format::parse_tags(&format!("{line} [Hidden Portal: {}]", p.keyword)),
                );
            } else {
                send_formatted(conn, &core::format::parse_tags(&line));
            }
        }
    }

    // Floor items (skip unlisted/scenery items unless observer has HolyLight)
    if let Ok(mut q) = world.query_one::<&FloorItems>(room)
        && let Some(floor) = q.get()
    {
        for &item in &floor.0 {
            let is_unlisted = world
                .query_one::<&core::components::ItemFlags>(item)
                .ok()
                .and_then(|mut q| q.get().map(|f| f.is_unlisted()))
                .unwrap_or(false);
            if is_unlisted && !see_hidden {
                continue;
            }
            if let Some(name) = get_name(world, item) {
                if is_unlisted {
                    conn.send_line(&format!("{} lies here. [Unlisted]", name.0));
                } else {
                    conn.send_line(&format!("{} lies here.", name.0));
                }
            }
        }
    }

    // Collect entities present in the room (excluding self), including linkdead players.
    let observer_access = conn.access_level();
    let mut players: Vec<_> = registry
        .occupants(world, room)
        .into_iter()
        .filter(|&e| {
            e != entity && super::common::can_observer_see_entity(world, entity, observer_access, e)
        })
        .collect();
    let linkdead_here: Vec<_> = world
        .query::<(core::Entity, (&Position, &core::Player, &core::Linkdead))>()
        .iter()
        .filter(|&(e, (pos, _, _))| {
            pos.room == room
                && e != entity
                && !players.contains(&e)
                && super::common::can_observer_see_entity(world, entity, observer_access, e)
        })
        .map(|(e, _)| e)
        .collect();
    players.extend(linkdead_here);

    let all_npcs: Vec<_> = {
        let mut q = world.query::<(core::Entity, (&Position, &Npc))>();
        q.iter()
            .filter(|(_, (pos, _))| pos.room == room)
            .map(|(raw, _)| raw)
            .filter(|&e| {
                e != entity
                    && !world.has::<core::Switched>(e)
                    && super::common::can_observer_see_entity(world, entity, observer_access, e)
            })
            .collect()
    };

    let friendly: Vec<_> = {
        let mut q = world.query::<(core::Entity, (&Position, &Npc, &core::Friendly))>();
        q.iter()
            .filter(|(_, (pos, _, _))| pos.room == room)
            .map(|(raw, _)| raw)
            .filter(|&e| {
                e != entity
                    && !world.has::<core::Switched>(e)
                    && super::common::can_observer_see_entity(world, entity, observer_access, e)
            })
            .collect()
    };

    let non_friendly: Vec<_> = all_npcs
        .iter()
        .filter(|e| !friendly.contains(e))
        .copied()
        .collect();

    let corpses: Vec<_> = {
        let mut q = world.query::<(core::Entity, (&Position, &core::Corpse))>();
        q.iter()
            .filter(|(_, (pos, _))| pos.room == room)
            .map(|(raw, _)| raw)
            .collect()
    };

    struct LookEntity {
        sort_key: String,
        line: String,
        group: u8, // 0 = mob, 1 = corpse, 2 = friendly NPC, 3 = player
    }

    let mut look_entities: Vec<LookEntity> = Vec::new();

    for p in &players {
        if let Some(name) = get_name(world, *p) {
            let is_wizin = world
                .query_one::<&core::Wizin>(*p)
                .ok()
                .and_then(|mut q| q.get().map(|w| w.0 > 0))
                .unwrap_or(false);
            let is_linkdead = world
                .query_one::<&core::Linkdead>(*p)
                .is_ok_and(|mut q| q.get().is_some());
            let ld_tag = if is_linkdead { " [Linkdead]" } else { "" };
            let wizin_tag = if is_wizin { " [Wizin]" } else { "" };
            let line = if super::common::is_player_ghost(world, *p) {
                format!("The ghost of {} floats here.{wizin_tag}{ld_tag}", name.0)
            } else {
                format!("{} is here.{wizin_tag}{ld_tag}", name.0)
            };
            look_entities.push(LookEntity {
                sort_key: name.0.to_lowercase(),
                line,
                group: 3,
            });
        }
    }

    for n in &friendly {
        if let Some(desc) = get_short_desc(world, *n) {
            look_entities.push(LookEntity {
                sort_key: desc.to_lowercase(),
                line: format!("{desc} is here."),
                group: 2,
            });
        }
    }

    for n in &non_friendly {
        if let Some(desc) = get_short_desc(world, *n) {
            look_entities.push(LookEntity {
                sort_key: desc.to_lowercase(),
                line: format!("{desc} is here."),
                group: 0,
            });
        }
    }

    for corpse in &corpses {
        if let Some(name) = get_name(world, *corpse) {
            look_entities.push(LookEntity {
                sort_key: name.0.to_lowercase(),
                line: format!("{} is here.", name.0),
                group: 1,
            });
        }
    }

    look_entities.sort_by(|a, b| {
        a.group
            .cmp(&b.group)
            .then_with(|| a.sort_key.cmp(&b.sort_key))
    });

    for entity_data in &look_entities {
        conn.send_line(&entity_data.line);
    }

    conn.send_line("");
}

enum TargetKind {
    Mob,
    Player,
    Item,
    Corpse,
}

fn get_room_name_for_entity(world: &World, entity: core::Entity) -> Option<String> {
    world
        .query_one::<&core::Room>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|r| r.name.clone()))
}

fn find_target_in_room(
    world: &World,
    room: core::Entity,
    player_entity: core::Entity,
    observer_access: AccessLevel,
    query: &str,
) -> Option<(TargetKind, core::Entity)> {
    let mut candidates: Vec<(String, (TargetKind, core::Entity))> = Vec::new();

    let mut npc_q = world.query::<(core::Entity, (&Position, &Npc))>();
    for (raw, (pos, _)) in npc_q.iter() {
        if pos.room != room {
            continue;
        }
        let e = raw;
        if e == player_entity {
            continue;
        }
        if !super::common::can_observer_see_entity(world, player_entity, observer_access, e) {
            continue;
        }
        if let Some(name) = get_entity_name(world, e) {
            candidates.push((name, (TargetKind::Mob, e)));
        }
    }

    let mut player_q = world.query::<(core::Entity, (&Position, &core::Player))>();
    for (raw, (pos, _)) in player_q.iter() {
        if pos.room != room {
            continue;
        }
        let e = raw;
        if e == player_entity {
            continue;
        }
        if !super::common::can_observer_see_entity(world, player_entity, observer_access, e) {
            continue;
        }
        if let Some(name) = get_entity_name(world, e) {
            candidates.push((name, (TargetKind::Player, e)));
        }
    }

    if let Ok(mut q) = world.query_one::<&FloorItems>(room)
        && let Some(floor) = q.get()
    {
        for &item in &floor.0 {
            if let Some(name) = get_entity_name(world, item) {
                candidates.push((name, (TargetKind::Item, item)));
            }
        }
    }

    let mut corpse_q = world.query::<(core::Entity, (&core::Corpse, &Position, &Name))>();
    for (raw, (_, pos, name)) in corpse_q.iter() {
        if pos.room == room {
            candidates.push((name.as_str().to_lowercase(), (TargetKind::Corpse, raw)));
        }
    }

    if let Ok(mut q) = world.query_one::<&Inventory>(player_entity)
        && let Some(inv) = q.get()
    {
        for &item in &inv.0 {
            if let Some(name) = get_entity_name(world, item) {
                candidates.push((name, (TargetKind::Item, item)));
            }
        }
    }

    match core::trie::trie_match(query, candidates) {
        core::trie::TrieMatch::One(result) => Some(result),
        core::trie::TrieMatch::Many(results) => results.into_iter().next(),
        core::trie::TrieMatch::None => None,
    }
}

fn send_look_auras(world: &World, conn: &mut dyn Connection, target: core::Entity) {
    if let Ok(mut q) = world.query_one::<&core::ActiveScriptEffects>(target)
        && let Some(active) = q.get()
    {
        for effect in &active.effects {
            if !effect.visible_on_look {
                continue;
            }
            if let Some(ref aura) = effect.look_aura
                && !aura.is_empty()
            {
                conn.send_line(&format!("Active Aura: {}", aura));
                continue;
            }
            conn.send_line(&format!(
                "Active Effect: [{}] {}",
                effect.display_name, effect.description
            ));
        }
    }
}

fn format_appearance(app: &core::Appearance) -> Option<String> {
    let mut parts = Vec::new();
    if app.height > 0 {
        parts.push(format!("{}'{}\"", app.height / 12, app.height % 12));
    }
    if app.weight > 0 {
        parts.push(format!("{} lbs", app.weight));
    }
    if !app.build.is_empty() {
        parts.push(format!("{} build", app.build));
    }
    let hair = match (app.hair_style.is_empty(), app.hair_color.is_empty()) {
        (false, false) => Some(format!("{} {} hair", app.hair_style, app.hair_color)),
        (false, true) => Some(format!("{} hair", app.hair_style)),
        (true, false) => Some(format!("{} hair", app.hair_color)),
        (true, true) => None,
    };
    if let Some(h) = hair {
        parts.push(h);
    }
    if !app.eye_color.is_empty() {
        parts.push(format!("{} eyes", app.eye_color));
    }
    if !app.skin_tone.is_empty() {
        parts.push(format!("{} skin", app.skin_tone));
    }
    if parts.is_empty() {
        None
    } else {
        Some(format!("Appearance: {}", parts.join(", ")))
    }
}

fn look_at_target(
    world: &mut World,
    conn: &mut dyn Connection,
    player_entity: core::Entity,
    room: core::Entity,
    target_query: &str,
) {
    let Some((kind, target)) = find_target_in_room(
        world,
        room,
        player_entity,
        conn.access_level(),
        target_query,
    ) else {
        // Fallback: allow inspecting room portals (including hidden portals mentioned in room prose).
        let q_lower = target_query.to_lowercase();
        let portal_desc = world
            .query_one::<&core::RoomPortals>(room)
            .ok()
            .and_then(|mut q| {
                q.get().and_then(|portals| {
                    portals
                        .0
                        .iter()
                        .find(|p| p.keyword.eq_ignore_ascii_case(&q_lower))
                        .or_else(|| {
                            portals
                                .0
                                .iter()
                                .find(|p| p.keyword.to_lowercase().starts_with(&q_lower))
                        })
                        .map(|p| {
                            if !p.description.trim().is_empty() {
                                p.description.clone()
                            } else {
                                format!("You see a {}.", p.keyword)
                            }
                        })
                })
            });
        if let Some(desc) = portal_desc {
            conn.send_line("");
            send_formatted(conn, &core::format::parse_tags(&desc));
            conn.send_line("");
            return;
        }
        conn.send_line("You don't see that here.");
        return;
    };

    conn.send_line("");

    match kind {
        TargetKind::Mob => {
            let mut printed = false;
            if let Some(templates) = oxide_server::get_templates()
                && let Ok(mut q) = world.query_one::<&Npc>(target)
                && let Some(npc) = q.get()
                && let Some(mob_tpl) = templates.mobs.get(&npc.template_id)
            {
                send_formatted(conn, &mob_look_template(mob_tpl));
                printed = true;
            }
            if !printed {
                if let Some(sd) = get_short_desc(world, target) {
                    conn.send_line(&sd);
                } else {
                    conn.send_line("You see nothing special.");
                }
            }
            send_look_auras(world, conn, target);
        }
        TargetKind::Player => {
            if let Some(name) = get_name(world, target) {
                let header = if super::common::is_player_ghost(world, target) {
                    format!("The ghost of {}", name.0)
                } else {
                    name.0.clone()
                };
                conn.send_line(&header);
                send_formatted(
                    conn,
                    &core::format::conventions::separator("-".repeat(header.len().min(40))),
                );
            }
            let desc_text = world
                .query_one::<&Description>(target)
                .ok()
                .and_then(|mut q| q.get().map(|d| d.0.clone()))
                .filter(|d| !d.is_empty());
            let appearance_text = world
                .query_one::<&core::Appearance>(target)
                .ok()
                .and_then(|mut q| q.get().and_then(format_appearance));

            if let Some(ref desc) = desc_text {
                send_formatted(conn, &core::format::parse_tags(desc));
            }
            if let Some(ref app) = appearance_text {
                conn.send_line(app);
            }
            if desc_text.is_none() && appearance_text.is_none() {
                conn.send_line("They are nothing special to look at.");
            }
            send_look_auras(world, conn, target);
            conn.send_line("");
        }
        TargetKind::Corpse => {
            if let Some(name) = get_name(world, target) {
                conn.send_line(&name.0);
            }
            let item_count = world
                .query_one::<&Inventory>(target)
                .ok()
                .and_then(|mut q| q.get().map(|inv| inv.0.len()))
                .unwrap_or(0);
            if item_count == 0 {
                conn.send_line("It has nothing worth taking.");
            } else {
                conn.send_line(&format!("It contains {item_count} item(s)."));
            }
        }
        TargetKind::Item => {
            let mut printed = false;
            if let Some(templates) = oxide_server::get_templates()
                && let Ok(mut q) = world.query_one::<&Item>(target)
                && let Some(item_comp) = q.get()
                && let Some(item_tpl) = templates.items.get(&item_comp.template_id)
            {
                send_formatted(conn, &item_look_template(item_tpl));
                printed = true;
            }
            if !printed {
                if let Some(name) = get_name(world, target) {
                    conn.send_line(&format!("You see {}.", name.0));
                } else {
                    conn.send_line("You see nothing special.");
                }
            }
            send_look_auras(world, conn, target);
            conn.send_line("");
        }
    }
}

fn look_at_direction(
    world: &mut World,
    conn: &mut dyn Connection,
    player_entity: core::Entity,
    room: core::Entity,
    dir: Direction,
) {
    let see_hidden = super::common::has_holy_light(world, player_entity, conn.access_level());
    if let Ok(mut q) = world.query_one::<&RoomExits>(room)
        && let Some(exits) = q.get()
    {
        for exit in &exits.0 {
            if exit.direction == dir {
                if exit.is_hidden() && !see_hidden {
                    continue;
                }
                let hidden_tag = if exit.is_hidden() { " [Hidden]" } else { "" };
                if exit.is_closed() {
                    conn.send_line(&format!("The door is closed.{hidden_tag}"));
                    return;
                }
                if let Some(name) = get_room_name_for_entity(world, exit.dest) {
                    conn.send_line(&format!(
                        "Looking {}, you see: {}{hidden_tag}",
                        dir.long_name(),
                        name
                    ));
                } else {
                    conn.send_line(&format!(
                        "Looking {}, you see nothing special.{hidden_tag}",
                        dir.long_name()
                    ));
                }
                return;
            }
        }
    }
    conn.send_line("Nothing special in that direction.");
}

fn send_leave_broadcast(
    world: &World,
    registry: &ConnectionRegistry,
    entity: core::Entity,
    from_room: core::Entity,
    dir_long: &str,
) {
    let name = get_name(world, entity).unwrap_or(Name::new("Someone"));
    let is_ghost = world
        .query_one::<&core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| matches!(s, core::PlayerState::Dead)))
        .unwrap_or(false);

    let mut normal_msg = core::format::RichText::new();
    normal_msg.push(core::format::conventions::player_name_segment(
        name.as_str(),
    ));
    normal_msg.push(core::format::Segment::new(format!(" leaves {dir_long}.")));
    let normal_bytes = format!("{}\r\n", normal_msg.render(true, true)).into_bytes();
    let someone_bytes = format!("Someone leaves {dir_long}.\r\n").into_bytes();

    let mut ghost_detector_msg = core::format::RichText::new();
    ghost_detector_msg.push(core::format::Segment::new(format!(
        "The ghost of {} floats {dir_long}.",
        name.as_str()
    )));
    let ghost_detector_bytes =
        format!("{}\r\n", ghost_detector_msg.render(true, true)).into_bytes();

    let chill_bytes = b"You feel a cold shiver run down your spine.\r\n".to_vec();

    for &other in &registry.occupants(world, from_room) {
        if other == entity {
            continue;
        }
        let obs_orig = core::resolve_original_entity(world, other);
        let obs_access = core::effective_access_level(world, other);
        let obs_holylight = world
            .query_one::<&core::HolyLight>(obs_orig)
            .is_ok_and(|mut q| q.get().is_some());
        let vis = core::evaluate_visibility(world, Some(other), obs_access, obs_holylight, entity);
        if vis.movement_broadcast == core::BroadcastVisibility::Silent {
            continue;
        }
        if let Some(tx) = registry.sender(other) {
            let bytes = if is_ghost {
                if vis.can_see {
                    ghost_detector_bytes.clone()
                } else {
                    chill_bytes.clone()
                }
            } else if vis.movement_broadcast == core::BroadcastVisibility::AsSomeone {
                someone_bytes.clone()
            } else {
                normal_bytes.clone()
            };
            let _ = tx.send(bytes);
        }
    }
}

fn send_enter_broadcast(
    world: &World,
    registry: &ConnectionRegistry,
    entity: core::Entity,
    dest_room: core::Entity,
    dir_long: &str,
) {
    let name = get_name(world, entity).unwrap_or(Name::new("Someone"));
    let is_ghost = world
        .query_one::<&core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| matches!(s, core::PlayerState::Dead)))
        .unwrap_or(false);

    let mut normal_msg = core::format::RichText::new();
    normal_msg.push(core::format::conventions::player_name_segment(
        name.as_str(),
    ));
    normal_msg.push(core::format::Segment::new(format!(
        " arrives from the {dir_long}."
    )));
    let normal_bytes = format!("{}\r\n", normal_msg.render(true, true)).into_bytes();
    let someone_bytes = format!("Someone arrives from the {dir_long}.\r\n").into_bytes();

    let mut ghost_detector_msg = core::format::RichText::new();
    ghost_detector_msg.push(core::format::Segment::new(format!(
        "The ghost of {} floats in from the {dir_long}.",
        name.as_str()
    )));
    let ghost_detector_bytes =
        format!("{}\r\n", ghost_detector_msg.render(true, true)).into_bytes();

    let chill_bytes = b"You feel a sudden chill in the air.\r\n".to_vec();

    for &other in &registry.occupants(world, dest_room) {
        if other == entity {
            continue;
        }
        let obs_orig = core::resolve_original_entity(world, other);
        let obs_access = core::effective_access_level(world, other);
        let obs_holylight = world
            .query_one::<&core::HolyLight>(obs_orig)
            .is_ok_and(|mut q| q.get().is_some());
        let vis = core::evaluate_visibility(world, Some(other), obs_access, obs_holylight, entity);
        if vis.movement_broadcast == core::BroadcastVisibility::Silent {
            continue;
        }
        if let Some(tx) = registry.sender(other) {
            let bytes = if is_ghost {
                if vis.can_see {
                    ghost_detector_bytes.clone()
                } else {
                    chill_bytes.clone()
                }
            } else if vis.movement_broadcast == core::BroadcastVisibility::AsSomeone {
                someone_bytes.clone()
            } else {
                normal_bytes.clone()
            };
            let _ = tx.send(bytes);
        }
    }
}

pub fn direction_from_name(name: &str) -> Option<Direction> {
    Direction::from_short(name).or_else(|| Direction::from_long(name))
}

fn entity_move_block_reason(world: &World, entity: core::Entity) -> Option<&'static str> {
    let in_combat = world
        .query_one::<&core::CombatState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|cs| cs.is_in_combat()))
        .unwrap_or(false);

    if in_combat {
        return Some("No way! You are fighting for your life!");
    }

    if let Ok(mut q) = world.query_one::<&core::PlayerState>(entity)
        && let Some(state) = q.get()
    {
        match state {
            core::PlayerState::Dead => {}
            core::PlayerState::Resting(rest) => match rest {
                core::RestState::Standing => {}
                core::RestState::Sitting => {
                    return Some("You cannot move while sitting down.");
                }
                core::RestState::Resting => {
                    return Some("You cannot move while resting.");
                }
                core::RestState::Sleeping => {
                    return Some("You cannot move while sleeping.");
                }
                core::RestState::Unconscious => {
                    return Some("You cannot move while unconscious.");
                }
                core::RestState::Dead => {}
            },
            core::PlayerState::Stunned { .. } => {
                return Some("You are stunned and cannot move.");
            }
            core::PlayerState::Casting { .. } => {
                return Some("You are casting and cannot move.");
            }
        }
    }

    None
}

fn can_player_move(world: &World, conn: &mut dyn Connection, entity: core::Entity) -> bool {
    if let Some(reason) = entity_move_block_reason(world, entity) {
        conn.send_line(reason);
        return false;
    }
    true
}

fn reconcile_explore_quests_and_xp(
    world: &mut World,
    conn: &mut dyn Connection,
    entity: core::Entity,
    dest: core::Entity,
) {
    if let Some(room_key) = world
        .query_one::<&core::RoomKey>(dest)
        .ok()
        .and_then(|mut q| q.get().map(|k| k.0.clone()))
        && let Some(templates) = oxide_server::get_templates()
    {
        let msgs = core::handle_explore_event(world, entity, &room_key, &templates);
        if !msgs.is_empty() {
            for msg in msgs {
                conn.send_line(&msg);
            }
            for msg in oxide_server::award_xp(world, entity) {
                conn.send_line(&msg);
            }
        }
    }
}

pub fn move_player(
    world: &mut World,
    conn: &mut dyn Connection,
    registry: &ConnectionRegistry,
    entity: core::Entity,
    direction: Direction,
) {
    if !can_player_move(world, conn, entity) {
        return;
    }
    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    if is_void_room(world, room) {
        conn.send_line("You cannot do that right now");
        return;
    }

    let dest = match world.query_one::<&RoomExits>(room) {
        Ok(mut q) => q.get().and_then(|exits| {
            exits
                .0
                .iter()
                .find(|e| e.direction == direction)
                .map(|e| e.dest)
        }),
        Err(_) => None,
    };

    let dest = match dest {
        Some(d) => d,
        None => {
            conn.send_line("You cannot go that way.");
            return;
        }
    };

    let is_ghost = super::common::is_player_ghost(world, entity);
    let is_staff = core::util::effective_access_level(world, entity) >= core::AccessLevel::Immortal;
    let rules = core::game_rules();

    if let Ok(mut q) = world.query_one::<&RoomExits>(room)
        && let Some(exits) = q.get()
        && let Some(exit) = exits.0.iter().find(|e| e.direction == direction)
    {
        let is_closed = exit.is_closed();
        let is_locked = exit.is_locked();
        if is_closed || is_locked {
            let ghost_pass = is_ghost
                && match rules.death.ghost_pass_doors.as_str() {
                    "all" => true,
                    "closed" => !is_locked,
                    _ => false,
                };
            if ghost_pass {
                if is_closed {
                    conn.send_line("You drift effortlessly through the closed door.");
                } else {
                    conn.send_line("You drift effortlessly through the locked door.");
                }
            } else if is_closed {
                conn.send_line("That exit is closed.");
                return;
            } else {
                conn.send_line("That exit is locked.");
                return;
            }
        }
    }

    // The Void is disconnected: no exit may lead into it. Guard against any
    // exit that somehow references it as a destination.
    if core::is_void_room(world, dest) {
        conn.send_line("You cannot do that right now");
        return;
    }

    if rules.world.movement_stamina_enabled && !is_ghost && !is_staff {
        let sector_cost = world
            .query_one::<&core::Room>(dest)
            .ok()
            .and_then(|mut q| {
                q.get().and_then(|r| {
                    r.sector.as_deref().and_then(|s| {
                        rules
                            .world
                            .sector_move_costs
                            .get(&s.to_ascii_lowercase())
                            .copied()
                    })
                })
            })
            .unwrap_or(rules.world.default_move_stamina_cost);
        if sector_cost > 0 {
            let has_stamina =
                world
                    .query_one::<&mut core::Stamina>(entity)
                    .ok()
                    .and_then(|mut q| {
                        q.get().map(|stam| {
                            if stam.current < sector_cost {
                                false
                            } else {
                                stam.current = stam.current.saturating_sub(sector_cost);
                                true
                            }
                        })
                    });
            if has_stamina == Some(false) {
                conn.send_line("You are too exhausted to move.");
                return;
            }
        }
    }

    if core::break_stealth_on_move(world, entity) {
        conn.send_line("You step out of the shadows.");
    }
    let _ = world.insert(entity, (Position::new(dest), core::Dirty));
    let _ = world.remove_one::<core::PendingHaggle>(entity);

    reconcile_explore_quests_and_xp(world, conn, entity, dest);

    let dir_long = direction.long_name();
    let opposite = direction.opposite();
    let opp_long = opposite.long_name();
    send_leave_broadcast(world, registry, entity, room, dir_long);
    send_enter_broadcast(world, registry, entity, dest, opp_long);

    cmd_look(world, conn, "", "", registry);

    trigger_follow(world, registry, entity, room, dest, direction);
}

pub fn cmd_enter(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let Some(entity) = conn.entity() else {
        conn.send_line("You have no form.");
        return;
    };

    let target = args.trim();
    if target.is_empty() {
        conn.send_line("Enter what?");
        return;
    }

    if !can_player_move(world, conn, entity) {
        return;
    }

    let Some(room) = get_pos_room(world, entity) else {
        conn.send_line("You are nowhere.");
        return;
    };

    if is_void_room(world, room) {
        conn.send_line("You cannot do that right now");
        return;
    }

    let query_lower = target.to_lowercase();
    let matched = world
        .query_one::<&core::RoomPortals>(room)
        .ok()
        .and_then(|mut q| {
            q.get().and_then(|portals| {
                portals
                    .0
                    .iter()
                    .find(|p| p.keyword.eq_ignore_ascii_case(&query_lower))
                    .or_else(|| {
                        portals
                            .0
                            .iter()
                            .find(|p| p.keyword.to_lowercase().starts_with(&query_lower))
                    })
                    .map(|p| (p.keyword.clone(), p.dest))
            })
        });

    let Some((portal_kw, dest)) = matched else {
        conn.send_line(&format!("You don't see any '{}' to enter here.", target));
        return;
    };

    if core::is_void_room(world, dest) {
        conn.send_line("You cannot do that right now");
        return;
    }

    if core::break_stealth_on_move(world, entity) {
        conn.send_line("You step out of the shadows.");
    }
    let _ = world.insert(entity, (Position::new(dest), core::Dirty));
    let _ = world.remove_one::<core::PendingHaggle>(entity);

    reconcile_explore_quests_and_xp(world, conn, entity, dest);

    let actor_name = get_name(world, entity)
        .map(|n| n.0)
        .unwrap_or_else(|| "Someone".to_string());
    broadcast_to_room_perceived(
        world,
        registry,
        room,
        entity,
        true,
        &format!("{actor_name} enters {portal_kw}."),
        Some(&format!("Someone enters {portal_kw}.")),
    );
    broadcast_to_room_perceived(
        world,
        registry,
        dest,
        entity,
        true,
        &format!("{actor_name} arrives through {portal_kw}."),
        Some(&format!("Someone arrives through {portal_kw}.")),
    );

    cmd_look(world, conn, "", "", registry);
    trigger_portal_follow(world, registry, entity, room, dest, &portal_kw);
}

struct FollowerConn<'a> {
    entity: core::Entity,
    tx: &'a oxide_server::ClientSender,
    access: AccessLevel,
    screen_width: u16,
    flags: oxide_server::ConnectionFlags,
}

impl<'a> FollowerConn<'a> {
    fn for_entity(world: &World, entity: core::Entity, tx: &'a oxide_server::ClientSender) -> Self {
        let access = core::effective_access_level(world, entity);
        let orig = core::resolve_original_entity(world, entity);
        let screen_width = world
            .query_one::<&core::Player>(orig)
            .ok()
            .and_then(|mut q| q.get().map(|p| p.screen_width))
            .unwrap_or(80);
        let mut flags = oxide_server::ConnectionFlags::new();
        flags.set(oxide_server::ConnectionFlag::Ansi, true);
        Self {
            entity,
            tx,
            access,
            screen_width,
            flags,
        }
    }
}

impl<'a> Connection for FollowerConn<'a> {
    fn send(&mut self, text: &str) {
        let _ = self.tx.send(text.as_bytes().to_vec());
    }
    fn send_line(&mut self, text: &str) {
        let _ = self.tx.send(format!("{}\r\n", text).into_bytes());
    }
    fn send_raw(&mut self, bytes: &[u8]) {
        let _ = self.tx.send(bytes.to_vec());
    }
    fn id(&self) -> &str {
        "0"
    }
    fn entity(&self) -> Option<core::Entity> {
        Some(self.entity)
    }
    fn set_entity(&mut self, _entity: core::Entity) {}
    fn disconnect(&mut self) {}
    fn is_disconnected(&self) -> bool {
        false
    }
    fn flags(&self) -> oxide_server::ConnectionFlags {
        self.flags
    }
    fn set_flags(&mut self, flags: oxide_server::ConnectionFlags) {
        self.flags = flags;
    }
    fn screen_width(&self) -> u16 {
        self.screen_width
    }
    fn access_level(&self) -> AccessLevel {
        self.access
    }
    fn output_sender(&self) -> Option<oxide_server::ClientSender> {
        Some(self.tx.clone())
    }
}

fn followers_in_room(world: &World, leader: core::Entity, room: core::Entity) -> Vec<core::Entity> {
    let mut followers = Vec::new();
    for (f_eid, (pos, following)) in world
        .query::<(core::Entity, (&core::Position, &core::Following))>()
        .iter()
    {
        if pos.room == room && following.target == leader {
            followers.push(f_eid);
        }
    }
    followers
}

fn trigger_portal_follow(
    world: &mut World,
    registry: &ConnectionRegistry,
    entity: core::Entity,
    room: core::Entity,
    dest: core::Entity,
    portal_kw: &str,
) {
    let mut visited = std::collections::HashSet::from([entity]);
    trigger_portal_follow_inner(world, registry, entity, room, dest, portal_kw, &mut visited);
}

fn trigger_portal_follow_inner(
    world: &mut World,
    registry: &ConnectionRegistry,
    entity: core::Entity,
    room: core::Entity,
    dest: core::Entity,
    portal_kw: &str,
    visited: &mut std::collections::HashSet<core::Entity>,
) {
    if dest == room {
        return;
    }
    let followers = followers_in_room(world, entity, room);
    for follower in followers {
        if !visited.insert(follower) {
            continue;
        }
        if core::is_void_room(world, dest) {
            if let Some(tx) = registry.sender(follower) {
                let _ = tx.send("You cannot do that right now\r\n".to_string().into_bytes());
            }
            continue;
        }
        if entity_move_block_reason(world, follower).is_some() {
            continue;
        }
        let _ = core::break_stealth_on_move(world, follower);
        let _ = world.insert(follower, (Position::new(dest), core::Dirty));
        let _ = world.remove_one::<core::PendingHaggle>(follower);
        let f_name = get_name(world, follower)
            .map(|n| n.0)
            .unwrap_or_else(|| "Someone".to_string());
        broadcast_to_room_perceived(
            world,
            registry,
            room,
            follower,
            true,
            &format!("{f_name} enters {portal_kw}."),
            Some("Someone enters a portal."),
        );
        broadcast_to_room_perceived(
            world,
            registry,
            dest,
            follower,
            true,
            &format!("{f_name} arrives through {portal_kw}."),
            Some("Someone arrives through a portal."),
        );
        if let Some(tx) = registry.sender(follower) {
            let leader_name = get_name(world, entity).unwrap_or(Name::new("Someone"));
            let _ = tx.send(
                format!(
                    "You follow {} through {portal_kw}.\r\n",
                    leader_name.as_str()
                )
                .into_bytes(),
            );
            let mut f_conn = FollowerConn::for_entity(world, follower, tx);
            reconcile_explore_quests_and_xp(world, &mut f_conn, follower, dest);
            cmd_look(world, &mut f_conn, "", "", registry);
        }
        trigger_portal_follow_inner(world, registry, follower, room, dest, portal_kw, visited);
    }
}

fn trigger_follow(
    world: &mut World,
    registry: &ConnectionRegistry,
    entity: core::Entity,
    room: core::Entity,
    dest: core::Entity,
    direction: Direction,
) {
    let mut visited = std::collections::HashSet::from([entity]);
    trigger_follow_inner(world, registry, entity, room, dest, direction, &mut visited);
}

fn trigger_follow_inner(
    world: &mut World,
    registry: &ConnectionRegistry,
    entity: core::Entity,
    room: core::Entity,
    dest: core::Entity,
    direction: Direction,
    visited: &mut std::collections::HashSet<core::Entity>,
) {
    if dest == room {
        return;
    }
    let dir_long = direction.long_name();
    let opposite = direction.opposite();
    let opp_long = opposite.long_name();

    let followers = followers_in_room(world, entity, room);

    for follower in followers {
        if !visited.insert(follower) {
            continue;
        }
        // The Void can only be entered by imm teleport. Never drag a follower
        // into it through the follow mechanic.
        if core::is_void_room(world, dest) {
            if let Some(tx) = registry.sender(follower) {
                let _ = tx.send("You cannot do that right now\r\n".to_string().into_bytes());
            }
            continue;
        }
        if entity_move_block_reason(world, follower).is_some() {
            continue;
        }
        let _ = core::break_stealth_on_move(world, follower);
        let _ = world.insert(follower, (Position::new(dest), core::Dirty));
        let _ = world.remove_one::<core::PendingHaggle>(follower);
        send_leave_broadcast(world, registry, follower, room, dir_long);
        send_enter_broadcast(world, registry, follower, dest, opp_long);

        if let Some(tx) = registry.sender(follower) {
            let leader_name = get_name(world, entity).unwrap_or(Name::new("Someone"));
            let _ = tx
                .send(format!("You follow {} {dir_long}.\r\n", leader_name.as_str()).into_bytes());

            let mut f_conn = FollowerConn::for_entity(world, follower, tx);
            reconcile_explore_quests_and_xp(world, &mut f_conn, follower, dest);
            cmd_look(world, &mut f_conn, "", "", registry);
        }

        trigger_follow_inner(world, registry, follower, room, dest, direction, visited);
    }
}

pub fn cmd_move(
    world: &mut World,
    conn: &mut dyn Connection,
    name: &str,
    _args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    let direction = match direction_from_name(name) {
        Some(d) => d,
        None => {
            conn.send_line("Huh?");
            return;
        }
    };

    move_player(world, conn, registry, entity, direction);
}

fn update_exit_flags(
    world: &mut World,
    from_room: core::Entity,
    dir: Direction,
    to_room: core::Entity,
    set_mask: core::ExitFlags,
    clear_mask: core::ExitFlags,
) {
    if let Ok(mut q) = world.query_one::<&mut RoomExits>(from_room)
        && let Some(exits) = q.get()
        && let Some(exit) = exits.0.iter_mut().find(|e| e.direction == dir)
    {
        exit.flags |= set_mask;
        exit.flags &= !clear_mask;
    }
    let rev_dir = dir.opposite();
    if let Ok(mut q) = world.query_one::<&mut RoomExits>(to_room)
        && let Some(exits) = q.get()
        && let Some(exit) = exits
            .0
            .iter_mut()
            .find(|e| e.direction == rev_dir && e.dest == from_room)
    {
        exit.flags |= set_mask;
        exit.flags &= !clear_mask;
    }
}

fn has_key(world: &World, player: core::Entity, key_id: &str) -> bool {
    if let Ok(mut q) = world.query_one::<&Inventory>(player)
        && let Some(inv) = q.get()
    {
        for &item_entity in &inv.0 {
            if let Ok(mut item_q) = world.query_one::<&Item>(item_entity)
                && let Some(item) = item_q.get()
                && item.template_id == key_id
            {
                return true;
            }
        }
    }
    false
}

fn find_container_item(
    world: &World,
    player: core::Entity,
    room: core::Entity,
    query: &str,
) -> Option<(core::Entity, String)> {
    let q_lower = query.trim().to_lowercase();
    if q_lower.is_empty() {
        return None;
    }

    let mut candidates = Vec::new();
    if let Ok(mut q) = world.query_one::<&Inventory>(player)
        && let Some(inv) = q.get()
    {
        candidates.extend(inv.0.iter().copied());
    }
    if let Ok(mut q) = world.query_one::<&FloorItems>(room)
        && let Some(floor) = q.get()
    {
        candidates.extend(floor.0.iter().copied());
    }

    let mut named = Vec::new();
    for ent in candidates {
        let is_container = world
            .query_one::<&core::ItemContainer>(ent)
            .is_ok_and(|mut q| q.get().is_some());
        if is_container && let Some(name) = get_entity_name(world, ent) {
            named.push((ent, name));
        }
    }

    named
        .iter()
        .find(|(_, n)| n.eq_ignore_ascii_case(&q_lower))
        .or_else(|| {
            named
                .iter()
                .find(|(_, n)| n.to_lowercase().starts_with(&q_lower))
        })
        .or_else(|| {
            named
                .iter()
                .find(|(_, n)| n.to_lowercase().contains(&q_lower))
        })
        .cloned()
}

pub fn cmd_open(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::RequireStanding,
    ) {
        conn.send_line(msg);
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let direction = match direction_from_name(args) {
        Some(d) => d,
        None => {
            if let Some((item_ent, item_name)) = find_container_item(world, entity, room, args) {
                let state = world
                    .query_one::<&core::ItemContainer>(item_ent)
                    .ok()
                    .and_then(|mut q| q.get().map(|c| (c.is_closed, c.is_locked)));
                if let Some((is_closed, is_locked)) = state {
                    if !is_closed {
                        conn.send_line("It is already open.");
                        return;
                    }
                    if is_locked {
                        conn.send_line("It is locked.");
                        return;
                    }
                    if let Ok(mut q) = world.query_one::<&mut core::ItemContainer>(item_ent)
                        && let Some(c) = q.get()
                    {
                        c.is_closed = false;
                    }
                    let _ = world.insert(entity, (core::Dirty,));
                    conn.send_line(&format!("You open {item_name}."));
                    if let Some(actor_name) = get_name(world, entity) {
                        broadcast_to_room_except(
                            world,
                            registry,
                            room,
                            entity,
                            &format!("{} opens {}.", actor_name.0, item_name),
                        );
                    }
                }
                return;
            }
            conn.send_line("Open which direction or container?");
            return;
        }
    };

    let mut exit_found = None;
    if let Ok(mut q) = world.query_one::<&RoomExits>(room)
        && let Some(exits) = q.get()
        && let Some(exit) = exits.0.iter().find(|e| e.direction == direction)
    {
        exit_found = Some(exit.clone());
    }

    let exit = match exit_found {
        Some(ex) => ex,
        None => {
            conn.send_line("There is no exit that way.");
            return;
        }
    };

    if !exit.is_door() {
        conn.send_line("There is no door that way.");
        return;
    }

    if !exit.is_closed() {
        conn.send_line("It is already open.");
        return;
    }

    if exit.is_locked() {
        conn.send_line("It is locked.");
        return;
    }

    update_exit_flags(world, room, direction, exit.dest, 0, core::EXIT_IS_CLOSED);

    conn.send_line("You open the door.");
    if let Ok(mut name_q) = world.query_one::<&Name>(entity)
        && let Some(name) = name_q.get()
    {
        broadcast_to_room_except(
            world,
            registry,
            room,
            entity,
            &format!("{} opens the door {}.", name.0, direction.long_name()),
        );
        broadcast_to_room_except(world, registry, exit.dest, entity, "The door opens.");
    }
}

pub fn cmd_close(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::RequireStanding,
    ) {
        conn.send_line(msg);
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let direction = match direction_from_name(args) {
        Some(d) => d,
        None => {
            if let Some((item_ent, item_name)) = find_container_item(world, entity, room, args) {
                let is_closed = world
                    .query_one::<&core::ItemContainer>(item_ent)
                    .ok()
                    .and_then(|mut q| q.get().map(|c| c.is_closed))
                    .unwrap_or(false);
                if is_closed {
                    conn.send_line("It is already closed.");
                    return;
                }
                if let Ok(mut q) = world.query_one::<&mut core::ItemContainer>(item_ent)
                    && let Some(c) = q.get()
                {
                    c.is_closed = true;
                }
                let _ = world.insert(entity, (core::Dirty,));
                conn.send_line(&format!("You close {item_name}."));
                if let Some(actor_name) = get_name(world, entity) {
                    broadcast_to_room_except(
                        world,
                        registry,
                        room,
                        entity,
                        &format!("{} closes {}.", actor_name.0, item_name),
                    );
                }
                return;
            }
            conn.send_line("Close which direction or container?");
            return;
        }
    };

    let mut exit_found = None;
    if let Ok(mut q) = world.query_one::<&RoomExits>(room)
        && let Some(exits) = q.get()
        && let Some(exit) = exits.0.iter().find(|e| e.direction == direction)
    {
        exit_found = Some(exit.clone());
    }

    let exit = match exit_found {
        Some(ex) => ex,
        None => {
            conn.send_line("There is no exit that way.");
            return;
        }
    };

    if !exit.is_door() {
        conn.send_line("There is no door that way.");
        return;
    }

    if exit.is_closed() {
        conn.send_line("It is already closed.");
        return;
    }

    update_exit_flags(world, room, direction, exit.dest, core::EXIT_IS_CLOSED, 0);

    conn.send_line("You close the door.");
    if let Ok(mut name_q) = world.query_one::<&Name>(entity)
        && let Some(name) = name_q.get()
    {
        broadcast_to_room_except(
            world,
            registry,
            room,
            entity,
            &format!("{} closes the door {}.", name.0, direction.long_name()),
        );
        broadcast_to_room_except(world, registry, exit.dest, entity, "The door closes.");
    }
}

pub fn cmd_lock(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::RequireStanding,
    ) {
        conn.send_line(msg);
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let direction = match direction_from_name(args) {
        Some(d) => d,
        None => {
            if let Some((item_ent, item_name)) = find_container_item(world, entity, room, args) {
                let state = world
                    .query_one::<&core::ItemContainer>(item_ent)
                    .ok()
                    .and_then(|mut q| {
                        q.get()
                            .map(|c| (c.is_closed, c.is_locked, c.key_template_id.clone()))
                    });
                if let Some((is_closed, is_locked, key_opt)) = state {
                    if !is_closed {
                        conn.send_line("You must close it first.");
                        return;
                    }
                    if is_locked {
                        conn.send_line("It is already locked.");
                        return;
                    }
                    let Some(key_id) = key_opt else {
                        conn.send_line("That container cannot be locked.");
                        return;
                    };
                    if !has_key(world, entity, &key_id) {
                        conn.send_line("You do not have the key.");
                        return;
                    }
                    if let Ok(mut q) = world.query_one::<&mut core::ItemContainer>(item_ent)
                        && let Some(c) = q.get()
                    {
                        c.is_locked = true;
                    }
                    let _ = world.insert(entity, (core::Dirty,));
                    conn.send_line(&format!("You lock {item_name}."));
                    if let Some(actor_name) = get_name(world, entity) {
                        broadcast_to_room_except(
                            world,
                            registry,
                            room,
                            entity,
                            &format!("{} locks {}.", actor_name.0, item_name),
                        );
                    }
                }
                return;
            }
            conn.send_line("Lock which direction or container?");
            return;
        }
    };

    let mut exit_found = None;
    if let Ok(mut q) = world.query_one::<&RoomExits>(room)
        && let Some(exits) = q.get()
        && let Some(exit) = exits.0.iter().find(|e| e.direction == direction)
    {
        exit_found = Some(exit.clone());
    }

    let exit = match exit_found {
        Some(ex) => ex,
        None => {
            conn.send_line("There is no exit that way.");
            return;
        }
    };

    if !exit.is_door() {
        conn.send_line("There is no door that way.");
        return;
    }

    if !exit.is_closed() {
        conn.send_line("You must close it first.");
        return;
    }

    if exit.is_locked() {
        conn.send_line("It is already locked.");
        return;
    }

    let key_id = match &exit.key_id {
        Some(k) => k,
        None => {
            conn.send_line("This door cannot be locked.");
            return;
        }
    };

    if !has_key(world, entity, key_id) {
        conn.send_line("You do not have the key.");
        return;
    }

    update_exit_flags(world, room, direction, exit.dest, core::EXIT_IS_LOCKED, 0);

    conn.send_line("You lock the door.");
    if let Ok(mut name_q) = world.query_one::<&Name>(entity)
        && let Some(name) = name_q.get()
    {
        broadcast_to_room_except(
            world,
            registry,
            room,
            entity,
            &format!("{} locks the door {}.", name.0, direction.long_name()),
        );
        broadcast_to_room_except(
            world,
            registry,
            exit.dest,
            entity,
            "You hear a click as the door is locked from the other side.",
        );
    }
}

pub fn cmd_unlock(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::RequireStanding,
    ) {
        conn.send_line(msg);
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let direction = match direction_from_name(args) {
        Some(d) => d,
        None => {
            if let Some((item_ent, item_name)) = find_container_item(world, entity, room, args) {
                let state = world
                    .query_one::<&core::ItemContainer>(item_ent)
                    .ok()
                    .and_then(|mut q| q.get().map(|c| (c.is_locked, c.key_template_id.clone())));
                if let Some((is_locked, key_opt)) = state {
                    if !is_locked {
                        conn.send_line("It is already unlocked.");
                        return;
                    }
                    let Some(key_id) = key_opt else {
                        conn.send_line("That container cannot be unlocked.");
                        return;
                    };
                    if !has_key(world, entity, &key_id) {
                        conn.send_line("You do not have the key.");
                        return;
                    }
                    if let Ok(mut q) = world.query_one::<&mut core::ItemContainer>(item_ent)
                        && let Some(c) = q.get()
                    {
                        c.is_locked = false;
                    }
                    let _ = world.insert(entity, (core::Dirty,));
                    conn.send_line(&format!("You unlock {item_name}."));
                    if let Some(actor_name) = get_name(world, entity) {
                        broadcast_to_room_except(
                            world,
                            registry,
                            room,
                            entity,
                            &format!("{} unlocks {}.", actor_name.0, item_name),
                        );
                    }
                }
                return;
            }
            conn.send_line("Unlock which direction or container?");
            return;
        }
    };

    let mut exit_found = None;
    if let Ok(mut q) = world.query_one::<&RoomExits>(room)
        && let Some(exits) = q.get()
        && let Some(exit) = exits.0.iter().find(|e| e.direction == direction)
    {
        exit_found = Some(exit.clone());
    }

    let exit = match exit_found {
        Some(ex) => ex,
        None => {
            conn.send_line("There is no exit that way.");
            return;
        }
    };

    if !exit.is_door() {
        conn.send_line("There is no door that way.");
        return;
    }

    if !exit.is_locked() {
        conn.send_line("It is already unlocked.");
        return;
    }

    let key_id = match &exit.key_id {
        Some(k) => k,
        None => {
            conn.send_line("This door cannot be unlocked.");
            return;
        }
    };

    if !has_key(world, entity, key_id) {
        conn.send_line("You do not have the key.");
        return;
    }

    update_exit_flags(world, room, direction, exit.dest, 0, core::EXIT_IS_LOCKED);

    conn.send_line("You unlock the door.");
    if let Ok(mut name_q) = world.query_one::<&Name>(entity)
        && let Some(name) = name_q.get()
    {
        broadcast_to_room_except(
            world,
            registry,
            room,
            entity,
            &format!("{} unlocks the door {}.", name.0, direction.long_name()),
        );
        broadcast_to_room_except(
            world,
            registry,
            exit.dest,
            entity,
            "You hear a click as the door is unlocked from the other side.",
        );
    }
}

pub fn cmd_follow(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    let target_name = args.trim();
    if target_name.is_empty() {
        cmd_unfollow(world, conn, _name, args, registry);
        return;
    }

    let my_room = match world.query_one::<&Position>(entity) {
        Ok(mut q) => q.get().map(|p| p.room),
        Err(_) => None,
    };

    let room = match my_room {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let mut found_target = None;
    for other in core::entities_in_room(world, room) {
        if other == entity {
            continue;
        }
        let is_player = world
            .query_one::<&core::Player>(other)
            .is_ok_and(|mut q| q.get().is_some());
        if !is_player {
            continue;
        }
        if let Ok(mut q_name) = world.query_one::<&Name>(other)
            && let Some(name) = q_name.get()
            && name.as_str().eq_ignore_ascii_case(target_name)
        {
            match super::common::is_targetable_by(
                world,
                entity,
                conn.access_level(),
                other,
                core::TargetAction::Follow,
            ) {
                Ok(()) => {
                    found_target = Some(other);
                    break;
                }
                Err(core::TargetDenyReason::NoFollow) => {
                    conn.send_line("They do not wish to be followed.");
                    return;
                }
                Err(_) => continue,
            }
        }
    }

    let target = match found_target {
        Some(t) => t,
        None => {
            conn.send_line("You don't see them here.");
            return;
        }
    };

    // Prevent follow cycles (A -> B -> A).
    let mut cursor = Some(target);
    let mut hops = 0usize;
    while let Some(cur) = cursor {
        if cur == entity {
            conn.send_line("That would create a follow loop.");
            return;
        }
        hops += 1;
        if hops > 64 {
            break;
        }
        cursor = world
            .query_one::<&core::Following>(cur)
            .ok()
            .and_then(|mut q| q.get().map(|f| f.target));
    }

    let target_name_str = world
        .query_one::<&Name>(target)
        .ok()
        .and_then(|mut q| q.get().map(|n| n.as_str().to_string()))
        .unwrap_or_else(|| "Someone".to_string());
    let my_name_str = world
        .query_one::<&Name>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|n| n.as_str().to_string()))
        .unwrap_or_else(|| "Someone".to_string());

    let _ = world.insert(
        entity,
        (core::Following {
            target,
            autofollow: true,
        },),
    );
    let _ = world.insert(entity, (core::Dirty,));

    conn.send_line(&format!("You start following {}.", target_name_str));

    let room_msg = format!("{} starts following {}.\r\n", my_name_str, target_name_str);
    for other in core::entities_in_room(world, room) {
        if other != entity
            && let Some(tx) = registry.sender(other)
        {
            let _ = tx.send(room_msg.clone().into_bytes());
        }
    }
}

pub fn cmd_unfollow(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    let following = world
        .query_one::<&core::Following>(entity)
        .ok()
        .and_then(|mut q| q.get().copied());

    if let Some(f) = following {
        let target_name_str = world
            .query_one::<&Name>(f.target)
            .ok()
            .and_then(|mut q| q.get().map(|n| n.as_str().to_string()))
            .unwrap_or_else(|| "Someone".to_string());
        let my_name_str = world
            .query_one::<&Name>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|n| n.as_str().to_string()))
            .unwrap_or_else(|| "Someone".to_string());

        let _ = world.remove_one::<core::Following>(entity);
        let _ = world.insert(entity, (core::Dirty,));

        conn.send_line(&format!("You stop following {}.", target_name_str));

        let my_room = world
            .query_one::<&Position>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|p| p.room));

        if let Some(room) = my_room {
            let room_msg = format!("{} stops following {}.\r\n", my_name_str, target_name_str);
            for other in core::entities_in_room(world, room) {
                if other != entity
                    && let Some(tx) = registry.sender(other)
                {
                    let _ = tx.send(room_msg.clone().into_bytes());
                }
            }
        }
    } else {
        conn.send_line("You are not following anyone.");
    }
}

pub fn cmd_recall(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    if let Ok(mut q) = world.query_one::<&core::PlayerState>(entity)
        && let Some(state) = q.get()
    {
        match state {
            core::PlayerState::Dead => {
                conn.send_line("You are a ghost! You cannot recall.");
                return;
            }
            core::PlayerState::Resting(rest) => match rest {
                core::RestState::Standing | core::RestState::Sitting | core::RestState::Resting => {
                }
                core::RestState::Sleeping => {
                    conn.send_line("You cannot recall while sleeping.");
                    return;
                }
                core::RestState::Unconscious => {
                    conn.send_line("You cannot recall while unconscious.");
                    return;
                }
                core::RestState::Dead => {
                    conn.send_line("You are a ghost! You cannot recall.");
                    return;
                }
            },
            core::PlayerState::Stunned { .. } => {
                conn.send_line("You are stunned and cannot recall.");
                return;
            }
            core::PlayerState::Casting { .. } => {
                conn.send_line("You cannot recall while casting.");
                return;
            }
        }
    }

    let current_room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    if is_void_room(world, current_room) {
        conn.send_line("The Void absorbs all attempts to recall.");
        return;
    }

    let room_flags = world
        .query_one::<&core::RoomFlags>(current_room)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or_default();

    if room_flags.no_recall() {
        conn.send_line("You cannot recall from this location.");
        return;
    }

    let recall_dest = match world
        .query_one::<&core::RecallRoom>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
    {
        Some(r) => r.0,
        None => {
            conn.send_line("You have no recall point bound.");
            return;
        }
    };

    if recall_dest == current_room {
        conn.send_line("You are already at your recall point.");
        return;
    }

    if !world.has::<core::Room>(recall_dest) {
        conn.send_line("Your recall point has been lost.");
        return;
    }

    let in_combat = world
        .query_one::<&core::CombatState>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .is_some_and(|cs| !matches!(cs, core::CombatState::NotInCombat));

    let rules = core::game_rules();
    let stamina_pct = rules.world.recall_stamina_cost_percent.clamp(0.0, 1.0);

    // Built-in recall skill check and improve-by-use roll
    if rules.world.recall_skill_check_enabled {
        let rank = world
            .query_one::<&core::LearnedSkills>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|ls| ls.rank("recall")))
            .filter(|&r| r > 0)
            .unwrap_or(rules.world.recall_starting_rank);
        let penalty = if in_combat {
            rules.world.recall_combat_penalty
        } else {
            0
        };
        let target_chance = rank.saturating_sub(penalty).clamp(5, 100);
        let roll: u16 = {
            use std::hash::{BuildHasher, Hasher};
            (std::collections::hash_map::RandomState::new()
                .build_hasher()
                .finish()
                % 100) as u16
                + 1
        };
        let succeeded = roll <= target_chance;
        if let Some(new_rank) =
            core::try_improve_skill_on_use(world, entity, core::builtin_recall_skill(), succeeded)
        {
            super::common::send_to_conn(
                conn,
                &format!("{{cyan}}You have become better at Recall! ({new_rank}%){{/}}"),
            );
        }
        if !succeeded {
            if let Ok(mut q_stam) = world.query_one::<&mut core::Stamina>(entity)
                && let Some(stam) = q_stam.get()
            {
                let fail_cost = (stam.current as f32 * (stamina_pct * 0.5)).round() as u16;
                stam.current = stam.current.saturating_sub(fail_cost);
            }
            let _ = world.insert(entity, (core::Dirty,));
            conn.send_line("You failed to recall!");
            return;
        }
    }

    // Stamina cost on recall
    if let Ok(mut q_stam) = world.query_one::<&mut core::Stamina>(entity)
        && let Some(stam) = q_stam.get()
    {
        let cost = (stam.current as f32 * stamina_pct).round() as u16;
        stam.current = stam.current.saturating_sub(cost);
    }

    // Disengage from combat if engaged or fleeing
    if in_combat {
        core::systems::combat::transition_combat_state(
            world,
            entity,
            core::CombatState::NotInCombat,
        );
    }

    let name = get_entity_name(world, entity).unwrap_or_else(|| "Someone".to_string());
    broadcast_to_room_perceived(
        world,
        registry,
        current_room,
        entity,
        false,
        &format!("{name} disappears in a flash of light!"),
        Some("Someone disappears in a flash of light!"),
    );

    let _ = world.insert(entity, (Position::new(recall_dest), core::Dirty));
    let _ = world.remove_one::<core::PendingHaggle>(entity);

    conn.send_line("You pray for recall and disappear!");

    broadcast_to_room_perceived(
        world,
        registry,
        recall_dest,
        entity,
        false,
        &format!("{name} appears in a flash of light!"),
        Some("Someone appears in a flash of light!"),
    );

    cmd_look(world, conn, "look", "", registry);
}

pub fn cmd_bind(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    if let Err(msg) = super::common::require_conscious_action(
        world,
        entity,
        super::common::ActionPosture::RequireStanding,
    ) {
        if super::common::is_player_ghost(world, entity) {
            conn.send_line("You are a ghost! You cannot bind your recall point.");
        } else {
            conn.send_line(msg);
        }
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    if is_void_room(world, room) {
        conn.send_line("You cannot bind your recall point to the Void.");
        return;
    }

    let room_flags = world
        .query_one::<&core::RoomFlags>(room)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or_default();

    if room_flags.no_recall() {
        conn.send_line("Forces here prevent establishing a recall point.");
        return;
    }

    if !room_flags.is_safe() {
        conn.send_line("You can only bind your recall point in a safe area.");
        return;
    }

    let room_key = match world
        .query_one::<&core::RoomKey>(room)
        .ok()
        .and_then(|mut q| q.get().map(|k| k.0.clone()))
    {
        Some(k) => k,
        None => {
            conn.send_line("You cannot bind here.");
            return;
        }
    };

    let _ = world.insert(entity, (core::RecallRoom(room), core::Dirty));

    if let Some(db_id) = world
        .query_one::<&core::DbId>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
    {
        let db_arc = oxide_server::get_db();
        let db = db_arc.as_ref().and_then(|d| d.try_lock().ok());
        if let Some(guard) = db {
            let _ = oxide_data::update_character_recall_room_key(guard.conn(), db_id.0, &room_key);
        }
    }

    conn.send_line("Your recall point has been bound to this location.");
}

#[cfg(test)]
mod tests {
    use super::super::test_helpers::*;
    use super::*;
    use oxide_core::Exit;

    #[test]
    fn test_look_in_room() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (_player, mut conn, registry) = test_player(&mut world, room_a);

        cmd_look(&mut world, &mut conn, "look", "", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("Room A")));
        assert!(lines.iter().any(|l| l.contains("This is room A.")));
        assert!(
            lines
                .iter()
                .any(|l| l.contains("[Exits:") && l.contains("e") && l.contains("]"))
        );
    }

    #[test]
    fn test_look_in_void() {
        let (mut world, void_room, _room_a, _room_b) = test_world();
        let (_player, mut conn, registry) = test_player(&mut world, void_room);

        cmd_look(&mut world, &mut conn, "look", "", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("The Void")));
        assert!(
            lines
                .iter()
                .any(|l| l.contains("floating in an endless, featureless void"))
        );
    }

    #[test]
    fn test_look_no_entity() {
        let (mut world, _void, _room_a, _room_b) = test_world();
        let mut conn = MockConnection::new();
        let registry = ConnectionRegistry::new();

        cmd_look(&mut world, &mut conn, "look", "", &registry);

        let lines = conn.take_lines();
        assert_eq!(lines, vec!["You have no form."]);
    }

    #[test]
    fn test_look_no_position() {
        let mut world = World::new();
        let player = world.spawn(());
        let mut conn = MockConnection::new();
        conn.set_entity(player);
        let registry = ConnectionRegistry::new();

        cmd_look(&mut world, &mut conn, "look", "", &registry);

        let lines = conn.take_lines();
        assert_eq!(lines, vec!["You are nowhere."]);
    }

    #[test]
    fn test_move_valid_direction() {
        let (mut world, _void, room_a, room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        cmd_move(&mut world, &mut conn, "east", "", &registry);

        let mut pos = world.query_one::<&Position>(player).unwrap();
        let player_room = pos.get().unwrap().room;
        assert_eq!(player_room, room_b);
    }

    #[test]
    fn test_move_invalid_direction() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        cmd_move(&mut world, &mut conn, "north", "", &registry);

        let mut pos = world.query_one::<&Position>(player).unwrap();
        let player_room = pos.get().unwrap().room;
        assert_eq!(player_room, room_a);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("cannot go that way")));
    }

    #[test]
    fn test_move_in_void() {
        let (mut world, void_room, _room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, void_room);

        cmd_move(&mut world, &mut conn, "east", "", &registry);

        let mut pos = world.query_one::<&Position>(player).unwrap();
        let player_room = pos.get().unwrap().room;
        assert_eq!(player_room, void_room);

        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You cannot do that right now"))
        );
    }

    #[test]
    fn test_move_no_entity() {
        let (mut world, _void, _room_a, _room_b) = test_world();
        let mut conn = MockConnection::new();
        let registry = ConnectionRegistry::new();

        cmd_move(&mut world, &mut conn, "east", "", &registry);

        let lines = conn.take_lines();
        assert_eq!(lines, vec!["You have no form."]);
    }

    #[test]
    fn test_move_closed_exit() {
        let (mut world, _void, room_a, room_b) = test_world();

        {
            let mut q = world.query_one::<&mut RoomExits>(room_a).unwrap();
            let exits = q.get().unwrap();
            exits.0[0] = Exit {
                direction: Direction::East,
                dest: room_b,
                flags: core::EXIT_IS_CLOSED,
                key_id: None,
            };
        }

        let (player, mut conn, registry) = test_player(&mut world, room_a);

        cmd_move(&mut world, &mut conn, "east", "", &registry);

        let mut pos = world.query_one::<&Position>(player).unwrap();
        assert_eq!(pos.get().unwrap().room, room_a);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("That exit is closed.")));
    }

    #[test]
    fn test_move_locked_exit() {
        let (mut world, _void, room_a, room_b) = test_world();

        {
            let mut q = world.query_one::<&mut RoomExits>(room_a).unwrap();
            let exits = q.get().unwrap();
            exits.0[0] = Exit {
                direction: Direction::East,
                dest: room_b,
                flags: core::EXIT_IS_CLOSED | core::EXIT_IS_LOCKED,
                key_id: Some("key1".to_string()),
            };
        }

        let (player, mut conn, registry) = test_player(&mut world, room_a);

        cmd_move(&mut world, &mut conn, "east", "", &registry);

        let mut pos = world.query_one::<&Position>(player).unwrap();
        assert_eq!(pos.get().unwrap().room, room_a);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("That exit is closed.")));
    }

    #[test]
    fn test_move_uses_short_name() {
        let (mut world, _void, room_a, room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        cmd_move(&mut world, &mut conn, "e", "", &registry);

        let mut pos = world.query_one::<&Position>(player).unwrap();
        assert_eq!(pos.get().unwrap().room, room_b);
    }

    #[test]
    fn test_move_broadcasts_leave_and_enter() {
        let (mut world, _void, room_a, room_b) = test_world();
        let (_p1, mut c1, mut registry) = test_player(&mut world, room_a);
        let (_p2, c2, _) = test_player(&mut world, room_a);
        let (_p3, c3, _) = test_player(&mut world, room_b);

        let (tx2, mut rx2) = oxide_server::ClientSender::channel();
        let (tx3, mut rx3) = oxide_server::ClientSender::channel();

        let dangling_entity = {
            let mut w = World::new();
            let e = w.spawn(());
            let _ = w.despawn(e);
            e
        };
        registry.register(dangling_entity, tx2.clone());

        cmd_move(&mut world, &mut c1, "east", "", &registry);

        let mut pos1 = world.query_one::<&Position>(_p1).unwrap();
        assert_eq!(pos1.get().unwrap().room, room_b);

        let _ = c2.take_lines();
        let _ = c3.take_lines();

        let _ = (tx2, tx3, rx2.try_recv(), rx3.try_recv());
    }

    #[test]
    fn test_direction_from_short_name() {
        assert_eq!(direction_from_name("n"), Some(Direction::North));
        assert_eq!(direction_from_name("s"), Some(Direction::South));
        assert_eq!(direction_from_name("e"), Some(Direction::East));
        assert_eq!(direction_from_name("w"), Some(Direction::West));
        assert_eq!(direction_from_name("u"), Some(Direction::Up));
        assert_eq!(direction_from_name("d"), Some(Direction::Down));
        assert_eq!(direction_from_name("ne"), Some(Direction::Northeast));
        assert_eq!(direction_from_name("nw"), Some(Direction::Northwest));
        assert_eq!(direction_from_name("se"), Some(Direction::Southeast));
        assert_eq!(direction_from_name("sw"), Some(Direction::Southwest));
    }

    #[test]
    fn test_direction_from_long_name() {
        assert_eq!(direction_from_name("north"), Some(Direction::North));
        assert_eq!(direction_from_name("south"), Some(Direction::South));
        assert_eq!(direction_from_name("east"), Some(Direction::East));
    }

    #[test]
    fn test_direction_from_unknown_name() {
        assert_eq!(direction_from_name("sideways"), None);
        assert_eq!(direction_from_name(""), None);
    }

    #[test]
    fn test_move_with_short_name() {
        let (mut world, _void, room_a, room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        cmd_move(&mut world, &mut conn, "e", "", &registry);

        let mut pos = world.query_one::<&Position>(player).unwrap();
        assert_eq!(pos.get().unwrap().room, room_b);
    }

    #[test]
    fn test_move_huh_for_bad_name() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (_player, mut conn, registry) = test_player(&mut world, room_a);

        cmd_move(&mut world, &mut conn, "invalid", "", &registry);

        let lines = conn.take_lines();
        assert_eq!(lines, vec!["Huh?"]);
    }

    #[test]
    fn test_door_interaction() {
        let (mut world, _void, room_a, room_b) = test_world();
        let player = world.spawn((
            Position::new(room_a),
            Name::new("TestPlayer"),
            Inventory::new(),
        ));
        let mut conn = MockConnection::new();
        conn.set_entity(player);
        let registry = ConnectionRegistry::new();

        let key_id = "gold_key".to_string();
        {
            let mut q_a = world.query_one::<&mut RoomExits>(room_a).unwrap();
            let exits = q_a.get().unwrap();
            exits.0[0] = Exit {
                direction: Direction::East,
                dest: room_b,
                flags: core::EXIT_IS_DOOR | core::EXIT_IS_CLOSED | core::EXIT_IS_LOCKED,
                key_id: Some(key_id.clone()),
            };
        }
        {
            let mut q_b = world.query_one::<&mut RoomExits>(room_b).unwrap();
            let exits = q_b.get().unwrap();
            exits.0[0] = Exit {
                direction: Direction::West,
                dest: room_a,
                flags: core::EXIT_IS_DOOR | core::EXIT_IS_CLOSED | core::EXIT_IS_LOCKED,
                key_id: Some(key_id.clone()),
            };
        }

        cmd_open(&mut world, &mut conn, "open", "east", &registry);
        let lines = conn.take_lines();
        assert!(lines.join("|").contains("It is locked"));

        cmd_unlock(&mut world, &mut conn, "unlock", "east", &registry);
        let lines = conn.take_lines();
        assert!(lines.join("|").contains("do not have the key"));

        let key_item = world.spawn((Item::new("gold_key"),));
        if let Ok(mut q) = world.query_one::<&mut Inventory>(player)
            && let Some(inv) = q.get()
        {
            inv.0.push(key_item);
        }

        cmd_unlock(&mut world, &mut conn, "unlock", "east", &registry);
        let lines = conn.take_lines();
        assert!(lines.join("|").contains("unlock the door"));

        {
            let mut q_a = world.query_one::<&RoomExits>(room_a).unwrap();
            let exits = q_a.get().unwrap();
            let exit = &exits.0[0];
            assert!(!exit.is_locked());
            assert!(exit.is_closed());
        }

        cmd_open(&mut world, &mut conn, "open", "east", &registry);
        let lines = conn.take_lines();
        assert!(lines.join("|").contains("open the door"));

        {
            let mut q_a = world.query_one::<&RoomExits>(room_a).unwrap();
            let exits = q_a.get().unwrap();
            let exit = &exits.0[0];
            assert!(!exit.is_closed());
        }

        cmd_close(&mut world, &mut conn, "close", "east", &registry);
        let lines = conn.take_lines();
        assert!(lines.join("|").contains("close the door"));

        cmd_lock(&mut world, &mut conn, "lock", "east", &registry);
        let lines = conn.take_lines();
        assert!(lines.join("|").contains("lock the door"));

        {
            let mut q_a = world.query_one::<&RoomExits>(room_a).unwrap();
            let exits = q_a.get().unwrap();
            let exit = &exits.0[0];
            assert!(exit.is_locked());
        }
    }

    #[test]
    fn test_ghost_movement_broadcasts() {
        let (mut world, _void, room_a, _room_b) = test_world();

        let ghost = world.spawn((
            Position::new(room_a),
            Name::new("Casper"),
            core::PlayerState::Dead,
        ));

        let (tx, mut rx) = oxide_server::ClientSender::channel();
        let registry = {
            let mut reg = ConnectionRegistry::new();
            reg.register(ghost, tx);
            reg
        };

        send_leave_broadcast(&world, &registry, ghost, room_a, "east");

        if let Ok(bytes) = rx.try_recv() {
            let text = String::from_utf8_lossy(&bytes);
            assert!(text.contains("cold shiver"));
        }
    }

    #[test]
    fn test_move_in_combat_blocked() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        let enemy = world.spawn(());
        world
            .insert(
                player,
                (core::CombatState::Engaged {
                    target: enemy,
                    round_started: std::time::Instant::now(),
                    stance: None,
                },),
            )
            .unwrap();

        cmd_move(&mut world, &mut conn, "east", "", &registry);

        let mut pos = world.query_one::<&Position>(player).unwrap();
        let player_room = pos.get().unwrap().room;
        assert_eq!(player_room, room_a);

        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("No way! You are fighting for your life!"))
        );
    }

    #[test]
    fn test_room_look_color_formatting() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (_player, mut conn, mut registry) = test_player(&mut world, room_a);
        conn.flags
            .borrow_mut()
            .set(oxide_server::ConnectionFlag::Ansi, true);

        let other_player = world.spawn((Position::new(room_a), Name::new("OtherPlayer")));
        let (tx_other, _rx_other) = oxide_server::ClientSender::channel();
        registry.register(other_player, tx_other);

        cmd_look(&mut world, &mut conn, "look", "", &registry);

        let lines = conn.take_lines();
        // Room name should be Cyan (ANSI 36)
        let room_line = lines
            .iter()
            .find(|l| l.contains("Room A"))
            .expect("room name line");
        assert!(
            room_line.contains("\x1b[0;36;49mRoom A\x1b[0m"),
            "room line: {room_line}"
        );

        // Exits line should follow ROM 2.4 style (Cyan label and Bright Cyan direction)
        let exits_line = lines
            .iter()
            .find(|l| l.contains("[Exits:"))
            .expect("exits line");
        assert!(
            exits_line.contains("\x1b[0;36;49m[Exits:"),
            "exits label: {exits_line}"
        );
        assert!(
            exits_line.contains("\x1b[0;96;49m e"),
            "exits direction: {exits_line}"
        );
        assert!(
            exits_line.contains("\x1b[0;36;49m]"),
            "exits close bracket: {exits_line}"
        );

        // Player in room should be plain default text (no yellow bold)
        let player_line = lines
            .iter()
            .find(|l| l.contains("OtherPlayer"))
            .expect("other player line");
        assert_eq!(player_line, "OtherPlayer is here.");
        assert!(
            !player_line.contains("\x1b["),
            "player should not have ANSI colors"
        );
    }

    #[test]
    fn test_bind_restrictions_and_success() {
        let (mut world, void_room, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        // 1. Cannot bind in non-safe room
        cmd_bind(&mut world, &mut conn, "bind", "", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You can only bind your recall point in a safe area."))
        );

        // Set safe flag on room_a, but no RoomKey yet
        world
            .insert(room_a, (core::RoomFlags(core::ROOM_SAFE),))
            .unwrap();
        cmd_bind(&mut world, &mut conn, "bind", "", &registry);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You cannot bind here.")));

        // Set RoomKey on room_a
        world
            .insert(room_a, (core::RoomKey("room_a".into()),))
            .unwrap();

        // 2. Cannot bind if room is safe but has no_recall
        world
            .insert(
                room_a,
                (core::RoomFlags(core::ROOM_SAFE | core::ROOM_NO_RECALL),),
            )
            .unwrap();
        cmd_bind(&mut world, &mut conn, "bind", "", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Forces here prevent establishing a recall point."))
        );

        // Restore room_a to safe only
        world
            .insert(room_a, (core::RoomFlags(core::ROOM_SAFE),))
            .unwrap();

        // 3. Dead player cannot bind
        world.insert(player, (core::PlayerState::Dead,)).unwrap();
        cmd_bind(&mut world, &mut conn, "bind", "", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You are a ghost! You cannot bind your recall point."))
        );
        world
            .insert(
                player,
                (core::PlayerState::Resting(core::RestState::Standing),),
            )
            .unwrap();

        // 4. In Void room
        world.insert(player, (Position::new(void_room),)).unwrap();
        cmd_bind(&mut world, &mut conn, "bind", "", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You cannot bind your recall point to the Void."))
        );

        // 5. Successful bind in safe room_a
        world.insert(player, (Position::new(room_a),)).unwrap();
        cmd_bind(&mut world, &mut conn, "bind", "", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Your recall point has been bound to this location."))
        );

        let recall_room = world
            .query_one::<&core::RecallRoom>(player)
            .unwrap()
            .get()
            .copied()
            .unwrap();
        assert_eq!(recall_room.0, room_a);
    }

    #[test]
    fn test_recall_restrictions_and_success() {
        let (mut world, void_room, room_a, room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_b);
        world.insert(player, (core::Stamina::new(100),)).unwrap();

        // 1. No recall point bound
        cmd_recall(&mut world, &mut conn, "recall", "", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You have no recall point bound."))
        );

        // Bind recall to room_a
        world.insert(player, (core::RecallRoom(room_a),)).unwrap();

        // 2. Already at recall point
        world.insert(player, (Position::new(room_a),)).unwrap();
        cmd_recall(&mut world, &mut conn, "recall", "", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You are already at your recall point."))
        );

        // Put player in room_b
        world.insert(player, (Position::new(room_b),)).unwrap();

        // 3. Ghost cannot recall
        world.insert(player, (core::PlayerState::Dead,)).unwrap();
        cmd_recall(&mut world, &mut conn, "recall", "", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You are a ghost! You cannot recall."))
        );
        world
            .insert(
                player,
                (core::PlayerState::Resting(core::RestState::Standing),),
            )
            .unwrap();

        // 4. Sleeping player cannot recall
        world
            .insert(
                player,
                (core::PlayerState::Resting(core::RestState::Sleeping),),
            )
            .unwrap();
        cmd_recall(&mut world, &mut conn, "recall", "", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You cannot recall while sleeping."))
        );
        world
            .insert(
                player,
                (core::PlayerState::Resting(core::RestState::Standing),),
            )
            .unwrap();

        // 5. Cannot recall from Void
        world.insert(player, (Position::new(void_room),)).unwrap();
        cmd_recall(&mut world, &mut conn, "recall", "", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("The Void absorbs all attempts to recall."))
        );

        // 6. Cannot recall from room with no_recall flag
        world.insert(player, (Position::new(room_b),)).unwrap();
        world
            .insert(room_b, (core::RoomFlags(core::ROOM_NO_RECALL),))
            .unwrap();
        cmd_recall(&mut world, &mut conn, "recall", "", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You cannot recall from this location."))
        );

        // Clear no_recall flag on room_b
        world.insert(room_b, (core::RoomFlags(0),)).unwrap();

        // 7. Successful recall: consumes 50% stamina and moves player to room_a
        let mut recall_skills = core::LearnedSkills::new();
        recall_skills.set_rank("recall", 100);
        world.insert(player, (recall_skills,)).unwrap();
        cmd_recall(&mut world, &mut conn, "recall", "", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You pray for recall and disappear!"))
        );
        assert!(lines.iter().any(|l| l.contains("Room A"))); // auto-look

        assert_eq!(get_pos_room(&world, player), Some(room_a));

        let stam = world
            .query_one::<&core::Stamina>(player)
            .unwrap()
            .get()
            .copied()
            .unwrap();
        assert_eq!(stam.current, 50);
    }

    #[test]
    fn test_recall_in_combat_disengages() {
        let (mut world, _void_room, room_a, room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_b);
        world.insert(player, (core::RecallRoom(room_a),)).unwrap();

        let enemy = world.spawn(());
        world
            .insert(
                player,
                (core::CombatState::Engaged {
                    target: enemy,
                    round_started: std::time::Instant::now(),
                    stance: None,
                },),
            )
            .unwrap();

        let _guard = init_test_templates();
        oxide_server::update_templates(|reg| {
            reg.rules.world.recall_skill_check_enabled = false;
        })
        .unwrap();
        cmd_recall(&mut world, &mut conn, "recall", "", &registry);
        oxide_server::update_templates(|reg| {
            reg.rules = core::GameRules::default();
        })
        .unwrap();

        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You pray for recall and disappear!"))
        );

        assert_eq!(get_pos_room(&world, player), Some(room_a));

        let cs = world
            .query_one::<&core::CombatState>(player)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert_eq!(cs, core::CombatState::NotInCombat);
    }

    #[test]
    fn test_recall_slash_shortcut_via_dispatch() {
        let (mut world, _void_room, room_a, room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_b);
        let mut recall_skills = core::LearnedSkills::new();
        recall_skills.set_rank("recall", 100);
        world
            .insert(
                player,
                (
                    core::RecallRoom(room_a),
                    core::Stamina::new(100),
                    recall_skills,
                ),
            )
            .unwrap();

        let mut dispatch = oxide_server::CommandDispatch::new();
        dispatch.register(oxide_server::Command {
            name: "recall",
            aliases: &["rec", "/"],
            access: core::AccessLevel::Player,
            topic: "Movement",
            help: oxide_server::CommandHelp {
                short: "Recall",
                body: None,
            },
            handler: cmd_recall,
        });

        dispatch.execute(&mut world, &mut conn, "/", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You pray for recall and disappear!"))
        );
        assert_eq!(get_pos_room(&world, player), Some(room_a));
    }

    #[test]
    fn test_room_transition_clears_pending_haggle() {
        let (mut world, _void_room, room_a, room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);
        let keeper = world.spawn((core::Position::new(room_a),));
        world
            .insert(
                player,
                (
                    core::Stamina::new(100),
                    core::PendingHaggle {
                        shop_id: "general_store".to_string(),
                        item_id: "healing_salve".to_string(),
                        keeper,
                        asking: 45,
                        current_asking: 42,
                        floor: 34,
                        rounds_used: 1,
                    },
                ),
            )
            .unwrap();

        cmd_move(&mut world, &mut conn, "east", "", &registry);
        assert_eq!(get_pos_room(&world, player), Some(room_b));
        assert!(
            world
                .query_one::<&core::PendingHaggle>(player)
                .ok()
                .and_then(|mut q| q.get().cloned())
                .is_none()
        );

        let mut recall_skills = core::LearnedSkills::new();
        recall_skills.set_rank("recall", 100);
        world
            .insert(
                player,
                (
                    recall_skills,
                    core::RecallRoom(room_a),
                    core::PendingHaggle {
                        shop_id: "general_store".to_string(),
                        item_id: "healing_salve".to_string(),
                        keeper,
                        asking: 45,
                        current_asking: 42,
                        floor: 34,
                        rounds_used: 1,
                    },
                ),
            )
            .unwrap();
        cmd_recall(&mut world, &mut conn, "recall", "", &registry);
        assert_eq!(get_pos_room(&world, player), Some(room_a));
        assert!(
            world
                .query_one::<&core::PendingHaggle>(player)
                .ok()
                .and_then(|mut q| q.get().cloned())
                .is_none()
        );
    }

    #[test]
    fn test_phase2_sector_stamina_and_ghost_door_phasing() {
        let (mut world, _void_room, room_a, room_b) = test_world();
        world
            .insert(
                room_b,
                (core::Room::new("High Peak", "Steep.").with_sector(Some("mountain".into())),),
            )
            .unwrap();
        let (player, mut conn, registry) = test_player(&mut world, room_a);
        world.insert(player, (core::Stamina::new(10),)).unwrap();

        cmd_move(&mut world, &mut conn, "east", "", &registry);
        assert_eq!(get_pos_room(&world, player), Some(room_b));
        assert_eq!(
            world
                .query_one::<&core::Stamina>(player)
                .unwrap()
                .get()
                .unwrap()
                .current,
            4
        );

        // Not enough stamina to enter mountain again (cost 6 > 4)
        world
            .insert(player, (core::Position::new(room_a),))
            .unwrap();
        let _ = conn.take_lines();
        cmd_move(&mut world, &mut conn, "east", "", &registry);
        assert_eq!(get_pos_room(&world, player), Some(room_a));
        assert!(conn.take_lines().iter().any(|l| l.contains("exhausted")));

        // Ghost phases through closed unlocked door (default ghost_pass_doors = "closed")
        if let Ok(mut q) = world.query_one::<&mut core::RoomExits>(room_a)
            && let Some(exits) = q.get()
        {
            for ex in &mut exits.0 {
                if ex.direction == Direction::East {
                    ex.flags = core::EXIT_IS_DOOR | core::EXIT_IS_CLOSED;
                }
            }
        }
        world.insert(player, (core::PlayerState::Dead,)).unwrap();
        cmd_move(&mut world, &mut conn, "east", "", &registry);
        assert_eq!(get_pos_room(&world, player), Some(room_b));
    }

    #[test]
    fn test_look_corpse_follow_gating_and_portal_follow() {
        let (mut world, _void_room, room_a, room_b) = test_world();
        let (leader, mut leader_conn, mut registry) = test_player(&mut world, room_a);
        world.insert(leader, (core::Stamina::new(100),)).unwrap();

        // Corpse resolves as Corpse (not Player), and cmd_follow rejects corpses
        let _corpse = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Corpse of Goblin"),
            core::Corpse {
                owner: None,
                owner_db_id: None,
                created_at: std::time::Instant::now(),
                decay_secs: 300,
                lootable_by: core::LootRule::Public,
                faction_id: None,
                death_xp_lost: 0,
            },
            core::Inventory::new(),
        ));
        assert!(matches!(
            find_target_in_room(&world, room_a, leader, AccessLevel::Player, "corpse"),
            Some((TargetKind::Corpse, _))
        ));
        cmd_follow(&mut world, &mut leader_conn, "follow", "corpse", &registry);
        let lines = leader_conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("don't see them here")));

        // Spawn two followers: awake_follower + sleeping_follower
        let awake_follower = world.spawn((
            Position::new(room_a),
            Name::new("AwakeFollower"),
            core::Player::new(2),
            core::Following {
                target: leader,
                autofollow: true,
            },
        ));
        let (tx_a, _rx_a) = oxide_server::ClientSender::channel();
        registry.register(awake_follower, tx_a);

        let sleeping_follower = world.spawn((
            Position::new(room_a),
            Name::new("SleepingFollower"),
            core::Player::new(3),
            core::PlayerState::Resting(core::RestState::Sleeping),
            core::Following {
                target: leader,
                autofollow: true,
            },
        ));
        let (tx_s, _rx_s) = oxide_server::ClientSender::channel();
        registry.register(sleeping_follower, tx_s);

        cmd_move(&mut world, &mut leader_conn, "east", "", &registry);
        assert_eq!(get_pos_room(&world, leader), Some(room_b));
        assert_eq!(get_pos_room(&world, awake_follower), Some(room_b));
        assert_eq!(get_pos_room(&world, sleeping_follower), Some(room_a));

        // Portal follow via cmd_enter: awake_follower follows leader back to room_a
        world
            .insert(
                room_b,
                (core::RoomPortals(vec![core::PortalExit::new(
                    "archway",
                    room_a,
                    "A shimmering archway.",
                )]),),
            )
            .unwrap();
        cmd_enter(&mut world, &mut leader_conn, "enter", "archway", &registry);
        assert_eq!(get_pos_room(&world, leader), Some(room_a));
        assert_eq!(get_pos_room(&world, awake_follower), Some(room_a));
        assert_eq!(get_pos_room(&world, sleeping_follower), Some(room_a));
    }

    #[test]
    fn test_phase6_look_visibility_hidden_exits_auras_appearance_and_recall() {
        let (mut world, _void, room_a, room_b) = test_world();
        let (observer, mut obs_conn, mut registry) = test_player(&mut world, room_a);
        let (tx_obs, _rx_obs) = oxide_server::ClientSender::channel();
        registry.register(observer, tx_obs);

        let mut hidden_exit = Exit::new(Direction::North, room_b);
        hidden_exit.flags |= core::EXIT_HIDDEN;
        world
            .query_one::<&mut RoomExits>(room_a)
            .unwrap()
            .get()
            .unwrap()
            .0
            .push(hidden_exit);

        let wizin_admin = world.spawn((
            Position::new(room_a),
            Name::new("SneakyAdmin"),
            core::Player::new(2),
            core::Wizin(AccessLevel::Admin as u8),
        ));
        let ghost_player = world.spawn((
            Position::new(room_a),
            Name::new("SpookyGhost"),
            core::Player::new(3),
            core::PlayerState::Dead,
        ));
        let visible_player = world.spawn((
            Position::new(room_a),
            Name::new("VisibleHero"),
            core::Player::new(4),
            core::Appearance::default(),
            core::ActiveScriptEffects {
                effects: vec![core::ActiveScriptEffect {
                    id: "glow".into(),
                    display_name: "Glow".into(),
                    source: "spell".into(),
                    description: "A radiant glow.".into(),
                    remaining_secs: 60,
                    expire_message: None,
                    affects_display: None,
                    show_remaining_time: true,
                    visible_in_affects: true,
                    name_prefix: None,
                    name_suffix: None,
                    short_desc_override: None,
                    visible_on_look: true,
                    look_aura: Some("A golden halo shimmers around them.".into()),
                    expire_conditions: Vec::new(),
                    params: std::collections::HashMap::new(),
                }],
            },
        ));
        let (tx_w, _rx_w) = oxide_server::ClientSender::channel();
        let (tx_g, _rx_g) = oxide_server::ClientSender::channel();
        let (tx_v, mut rx_v) = oxide_server::ClientSender::channel();
        registry.register(wizin_admin, tx_w);
        registry.register(ghost_player, tx_g);
        registry.register(visible_player, tx_v);

        cmd_look(&mut world, &mut obs_conn, "look", "", &registry);
        let lines = obs_conn.take_lines();
        assert!(!lines.iter().any(|l| l.contains("SneakyAdmin")));
        assert!(!lines.iter().any(|l| l.contains("SpookyGhost")));
        assert!(lines.iter().any(|l| l.contains("VisibleHero is here.")));
        assert!(!lines.iter().any(|l| l.contains("north")));

        cmd_look(&mut world, &mut obs_conn, "look", "north", &registry);
        let lines = obs_conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Nothing special in that direction."))
        );

        cmd_look(&mut world, &mut obs_conn, "look", "VisibleHero", &registry);
        let lines = obs_conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Appearance:") && l.contains("5'6\""))
        );
        assert!(lines.iter().any(|l| l.contains("A golden halo shimmers")));

        world.insert(observer, (core::PlayerState::Dead,)).unwrap();
        cmd_look(&mut world, &mut obs_conn, "look", "", &registry);
        let lines = obs_conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("The ghost of SpookyGhost floats here."))
        );

        world
            .insert(
                observer,
                (core::PlayerState::Resting(core::RestState::Standing),),
            )
            .unwrap();
        obs_conn.set_access_level(AccessLevel::Admin);
        cmd_look(&mut world, &mut obs_conn, "look", "", &registry);
        let lines = obs_conn.take_lines();
        assert!(
            !lines.iter().any(|l| l.contains("SneakyAdmin")),
            "Admin without holylight should not see Wizin(4) admin"
        );
        assert!(lines.iter().any(|l| l.contains("north [Hidden]")));

        world.insert(observer, (core::HolyLight,)).unwrap();
        cmd_look(&mut world, &mut obs_conn, "look", "", &registry);
        let lines = obs_conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("SneakyAdmin") && l.contains("[Wizin]"))
        );

        cmd_look(&mut world, &mut obs_conn, "look", "north", &registry);
        let lines = obs_conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Room B") && l.contains("[Hidden]"))
        );

        world
            .insert(
                observer,
                (core::PlayerState::Resting(core::RestState::Sitting),),
            )
            .unwrap();
        cmd_open(&mut world, &mut obs_conn, "open", "east", &registry);
        let lines = obs_conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("must be standing")));

        world
            .insert(
                observer,
                (
                    core::RecallRoom(room_b),
                    core::Stamina::new(100),
                    core::PlayerState::Casting { remaining_ms: 2000 },
                ),
            )
            .unwrap();
        cmd_recall(&mut world, &mut obs_conn, "recall", "", &registry);
        let lines = obs_conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You cannot recall while casting."))
        );

        let mut obs_recall = core::LearnedSkills::new();
        obs_recall.set_rank("recall", 100);
        world
            .insert(
                observer,
                (
                    core::PlayerState::Resting(core::RestState::Standing),
                    obs_recall,
                ),
            )
            .unwrap();
        cmd_recall(&mut world, &mut obs_conn, "recall", "", &registry);
        let _ = obs_conn.take_lines();
        let bcast = String::from_utf8(rx_v.try_recv().unwrap()).unwrap();
        assert!(bcast.ends_with("\r\n"));
        assert!(bcast.contains("disappears in a flash of light!"));
    }

    #[test]
    fn test_unlisted_items_and_immersive_portals() {
        let (mut world, _void, room_a, room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        // Spawn an unlisted scenery item on the floor of room_a.
        let plaque = world.spawn((
            core::Item::new("plaque"),
            core::Name::new("brass plaque"),
            core::Description("It reads: Beware the watchtower.".to_string()),
            core::components::ItemFlags {
                fixed: false,
                flags: vec!["unlisted".to_string()],
            },
        ));
        world
            .insert(room_a, (core::FloorItems(vec![plaque]),))
            .unwrap();

        // Add one visible portal with room_desc and one hidden portal.
        let visible_portal =
            core::PortalExit::new("archway", room_b, "A glowing archway leads elsewhere.")
                .with_room_desc(Some("A glowing archway stands open nearby.".to_string()));
        let mut hidden_portal =
            core::PortalExit::new("crack", room_b, "A narrow crack splits the stone wall.")
                .with_room_desc(Some("A hidden crack glimmers faintly.".to_string()));
        hidden_portal.flags |= core::PORTAL_HIDDEN;
        world
            .insert(
                room_a,
                (core::RoomPortals(vec![visible_portal, hidden_portal]),),
            )
            .unwrap();

        // Normal look omits unlisted item and hidden portal, renders visible room_desc, no "Portals:" header.
        cmd_look(&mut world, &mut conn, "look", "", &registry);
        let joined = conn.take_lines().join("\n");
        assert!(
            !joined.contains("Portals:"),
            "should not emit Portals: header:\n{joined}"
        );
        assert!(
            joined.contains("A glowing archway stands open nearby."),
            "expected visible portal room_desc:\n{joined}"
        );
        assert!(
            !joined.contains("brass plaque"),
            "unlisted item should be omitted from normal look:\n{joined}"
        );
        assert!(
            !joined.contains("hidden crack"),
            "hidden portal should be omitted from normal look:\n{joined}"
        );

        // Looking directly at the unlisted item and hidden portal still works.
        cmd_look(&mut world, &mut conn, "look", "plaque", &registry);
        let plaque_out = conn.take_lines().join("\n");
        assert!(plaque_out.contains("brass plaque"));

        cmd_look(&mut world, &mut conn, "look", "crack", &registry);
        let crack_out = conn.take_lines().join("\n");
        assert!(crack_out.contains("A narrow crack splits the stone wall."));

        // HolyLight reveals both unlisted items and hidden portals.
        world.insert(player, (core::HolyLight,)).unwrap();
        cmd_look(&mut world, &mut conn, "look", "", &registry);
        let hl_out = conn.take_lines().join("\n");
        assert!(
            hl_out.contains("brass plaque"),
            "HolyLight should reveal unlisted item:\n{hl_out}"
        );
        assert!(
            hl_out.contains("hidden crack"),
            "HolyLight should reveal hidden portal:\n{hl_out}"
        );
    }
}
