use oxide_core as core;
use oxide_core::{AccessLevel, Name, World, get_name, get_pos_room};
use oxide_server::{Command, CommandHelp, Connection, ConnectionRegistry, Server};

use super::common::*;

pub fn register(server: &mut Server) {
    server.register_command(Command {
        name: "say",
        aliases: &["'", "\""],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "Speak aloud in the room",
            body: Some("Usage:\n  say <message>\n  ' Hello, everyone!"),
        },
        handler: cmd_say,
    });
    server.register_command(Command {
        name: "tell",
        aliases: &[">"],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "Send a private message to another player",
            body: Some("Usage:\n  tell <player> <message>\n  > Alice Meet me at the square."),
        },
        handler: cmd_tell,
    });
    server.register_command(Command {
        name: "reply",
        aliases: &["r", "<"],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "Reply to the last player who messaged you",
            body: Some("Usage:\n  reply <message>\n  r On my way!"),
        },
        handler: cmd_reply,
    });
    server.register_command(Command {
        name: "shout",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "Shout a message to the entire zone",
            body: Some("Usage:\n  shout <message>\n  shout Watch out for the ogre!"),
        },
        handler: cmd_shout,
    });
    server.register_command(Command {
        name: "whisper",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "Whisper a message to someone in the same room",
            body: Some("Usage:\n  whisper <target> <message>\n  whisper Bob Check the north wall."),
        },
        handler: cmd_whisper,
    });
    server.register_command(Command {
        name: "channel",
        aliases: &["channels"],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "List or toggle chat channel preferences",
            body: Some("Usage: channel [<name> [on|off]]"),
        },
        handler: cmd_channel,
    });
    server.register_command(Command {
        name: "ooc",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "Send a message on the OOC channel",
            body: Some("Usage:\n  ooc <message>\n  ooc Anyone running the crypt tonight?"),
        },
        handler: cmd_ooc,
    });
    server.register_command(Command {
        name: "gossip",
        aliases: &["goss", "."],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "Send a message on the Gossip channel",
            body: Some("Usage:\n  gossip <message>\n  . Heard a rumor about the watchtower."),
        },
        handler: cmd_gossip,
    });
    server.register_command(Command {
        name: "newbie",
        aliases: &["newb"],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "Send a message on the Newbie channel (level 1-5)",
            body: Some("Usage:\n  newbie <message>\n  newbie Where is the weapon shop?"),
        },
        handler: cmd_newbie,
    });
    server.register_command(Command {
        name: "auction",
        aliases: &["auc"],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "Send a message on the Auction channel",
            body: Some("Usage:\n  auction <message>\n  auc Selling iron sword, 20g."),
        },
        handler: cmd_auction,
    });
    server.register_command(Command {
        name: "emote",
        aliases: &[",", ":"],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "Perform an emote visible in the room",
            body: Some("Usage: emote <message>\nExample: emote waves happily."),
        },
        handler: cmd_emote,
    });
    server.register_command(Command {
        name: "gsay",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "Speak to group members in the same room",
            body: Some(
                "Usage: gsay <message>\nOnly group members in your current room will hear it.",
            ),
        },
        handler: cmd_gsay,
    });
    server.register_command(Command {
        name: "gtell",
        aliases: &[";"],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "Send a message to all group members anywhere",
            body: Some("Usage: gtell <message>\nAll online group members will receive it regardless of location."),
        },
        handler: cmd_gtell,
    });
}

fn format_speech(color_tag: &str, text: &str, is_ghost: bool) -> String {
    let safe = core::format::sanitize_player_markup(text);
    if is_ghost {
        let ghost_text = format_ghost_text(&safe);
        format!("{{{color_tag}}}\"{{/}}{ghost_text}{{{color_tag}}}\"{{/}}")
    } else {
        format!("{{{color_tag}}}\"{safe}\"{{/}}")
    }
}

pub fn cmd_say(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    if args.is_empty() {
        conn.send_line("Say what?");
        return;
    }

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

    let name = get_name(world, entity).unwrap_or(Name::new("Someone"));

    let is_ghost = world
        .query_one::<&core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| matches!(s, core::PlayerState::Dead)))
        .unwrap_or(false);

    let speech = format_speech("green", args, is_ghost);
    let garble_ghost_say = is_ghost && core::game_rules().death.ghost_speech_garble;
    let garbled_speech = if garble_ghost_say {
        let garbled: String = args
            .chars()
            .enumerate()
            .map(|(i, ch)| {
                if ch.is_ascii_alphabetic() {
                    if i % 3 == 0 { 'O' } else { 'o' }
                } else {
                    ch
                }
            })
            .collect();
        format_speech("green", &garbled, true)
    } else {
        speech.clone()
    };

    // Speaker message
    let speaker_msg = format!("You say, {speech}");
    send_to_conn(conn, &speaker_msg);

    // Room broadcast respecting Diku/Merc visibility (Wizin silent, Invisible -> "Someone says, ...")
    let room_msg = format!("{name} says, {speech}");
    let room_parsed = core::format::parse_tags(&room_msg);
    let rendered = room_parsed.render(true, true);
    let bytes = format!("{}\r\n", rendered).into_bytes();

    let garbled_room_bytes = format!(
        "{}\r\n",
        core::format::parse_tags(&format!("{name} says, {garbled_speech}")).render(true, true)
    )
    .into_bytes();
    let garbled_someone_bytes = format!(
        "{}\r\n",
        core::format::parse_tags(&format!("Someone says, {garbled_speech}")).render(true, true)
    )
    .into_bytes();

    let someone_msg = format!("Someone says, {speech}");
    let someone_parsed = core::format::parse_tags(&someone_msg);
    let someone_bytes = format!("{}\r\n", someone_parsed.render(true, true)).into_bytes();

    let occupants = registry.occupants(world, room);
    for &other in &occupants {
        if other == entity {
            continue;
        }
        let obs_orig = core::resolve_original_entity(world, other);
        let obs_access = core::effective_access_level(world, other);
        let obs_holylight = world
            .query_one::<&core::HolyLight>(obs_orig)
            .is_ok_and(|mut q| q.get().is_some());
        let obs_is_ghost = super::common::is_player_ghost(world, other);
        let hears_clear = !garble_ghost_say
            || obs_is_ghost
            || obs_holylight
            || obs_access >= core::AccessLevel::Immortal;
        let vis = core::evaluate_visibility(world, Some(other), obs_access, obs_holylight, entity);
        match vis.action_broadcast {
            core::BroadcastVisibility::Named => {
                if let Some(tx) = registry.sender(other) {
                    let out = if hears_clear {
                        bytes.clone()
                    } else {
                        garbled_room_bytes.clone()
                    };
                    let _ = tx.send(out);
                }
            }
            core::BroadcastVisibility::AsSomeone => {
                if let Some(tx) = registry.sender(other) {
                    let out = if hears_clear {
                        someone_bytes.clone()
                    } else {
                        garbled_someone_bytes.clone()
                    };
                    let _ = tx.send(out);
                }
            }
            core::BroadcastVisibility::Silent => {}
        }
    }

    if let Some(bridge) = core::scripting::get_scripting_bridge() {
        let mut targets = Vec::new();
        targets.push(room);
        targets.extend(occupants.clone());

        if let Ok(mut q) = world.query_one::<&core::FloorItems>(room)
            && let Some(floor) = q.get()
        {
            targets.extend(floor.0.iter().copied());
        }

        if let Ok(mut q) = world.query_one::<&core::Inventory>(entity)
            && let Some(inv) = q.get()
        {
            targets.extend(inv.0.clone());
        }

        if let Ok(mut q) = world.query_one::<&core::Equipment>(entity)
            && let Some(eq) = q.get()
        {
            for &(_slot, item_eid) in &eq.slots {
                targets.push(item_eid);
            }
        }

        let mut unique_targets = Vec::new();
        for t in targets {
            if !unique_targets.contains(&t) {
                unique_targets.push(t);
            }
        }

        for target_eid in unique_targets {
            let _ = bridge.execute_say_hook(target_eid, entity, args, world);
        }
    }
}

pub fn cmd_tell(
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

    let is_ghost = world
        .query_one::<&core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| matches!(s, core::PlayerState::Dead)))
        .unwrap_or(false);

    let (target_name, message) = match args.split_once(' ') {
        Some((t, m)) if !t.is_empty() && !m.is_empty() => (t, m),
        _ => {
            conn.send_line("Tell whom what?");
            return;
        }
    };

    let target_entity = match find_visible_online_player(
        world,
        registry,
        entity,
        conn.access_level(),
        target_name,
        core::TargetAction::Communicate,
    ) {
        Some(te) => te,
        None => {
            conn.send_line("No one by that name is here.");
            return;
        }
    };

    if target_entity == entity {
        conn.send_line("You talk to yourself.");
        return;
    }

    // Void isolation: occupants cannot send world-facing comms, and a normal
    // sender cannot reach an isolated occupant (staff bypass both).
    if void_gags_sending(world, entity) {
        conn.send_line("You cannot do that right now");
        return;
    }
    if void_blocks_delivery(world, entity, target_entity) {
        conn.send_line("They cannot be reached.");
        return;
    }

    let sender_name = get_name(world, entity).unwrap_or(Name::new("Someone")).0;
    let target_name_real = get_name(world, target_entity)
        .unwrap_or(Name::new("Someone"))
        .0;

    let speech = format_speech("magenta", message, is_ghost);

    let orig_sender = core::resolve_original_entity(world, entity);
    let orig_target = core::resolve_original_entity(world, target_entity);
    let _ = world.insert(orig_target, (core::LastMessenger(orig_sender), core::Dirty));

    send_to_online_player(
        registry,
        target_entity,
        &format!("{} tells you, {}", sender_name, speech),
    );

    send_to_conn(conn, &format!("You tell {}, {}", target_name_real, speech));
}

pub fn cmd_reply(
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

    if args.is_empty() {
        conn.send_line("Reply what?");
        return;
    }

    let is_ghost = world
        .query_one::<&core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| matches!(s, core::PlayerState::Dead)))
        .unwrap_or(false);

    let orig_entity = core::resolve_original_entity(world, entity);
    let target_entity = match world.query_one::<&core::LastMessenger>(orig_entity) {
        Ok(mut q) => q.get().map(|lm| lm.0),
        Err(_) => None,
    };

    let target_entity = match target_entity {
        Some(te) => {
            if registry.sender(te).is_some() {
                te
            } else {
                // If target switched into a mob, route to their active entity
                registry
                    .connected_entities()
                    .into_iter()
                    .find(|&ce| core::resolve_original_entity(world, ce) == te)
                    .unwrap_or(te)
            }
        }
        None => {
            conn.send_line("No one to reply to.");
            return;
        }
    };

    if !registry.is_connected(target_entity) {
        conn.send_line("They are no longer online.");
        return;
    }

    // Void isolation applies to replies just like tells.
    if void_gags_sending(world, entity) {
        conn.send_line("You cannot do that right now");
        return;
    }
    if void_blocks_delivery(world, entity, target_entity) {
        conn.send_line("They cannot be reached.");
        return;
    }

    let sender_name = get_name(world, entity).unwrap_or(Name::new("Someone")).0;
    let target_name_real = get_name(world, target_entity)
        .unwrap_or(Name::new("Someone"))
        .0;

    let speech = format_speech("magenta", args, is_ghost);

    let orig_sender = core::resolve_original_entity(world, entity);
    let orig_target = core::resolve_original_entity(world, target_entity);
    let _ = world.insert(orig_target, (core::LastMessenger(orig_sender), core::Dirty));

    send_to_online_player(
        registry,
        target_entity,
        &format!("{} tells you, {}", sender_name, speech),
    );

    send_to_conn(conn, &format!("You tell {}, {}", target_name_real, speech));
}

pub fn cmd_shout(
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

    if args.is_empty() {
        conn.send_line("Shout what?");
        return;
    }

    let is_ghost = world
        .query_one::<&core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| matches!(s, core::PlayerState::Dead)))
        .unwrap_or(false);

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    if void_gags_sending(world, entity) {
        conn.send_line("You cannot do that right now");
        return;
    }

    let area_id = match world.query_one::<&core::RoomKey>(room) {
        Ok(mut q) => q.get().map(|sk| {
            sk.0.split_once(':')
                .map(|(area, _)| area)
                .unwrap_or(&sk.0)
                .to_string()
        }),
        Err(_) => None,
    };

    let area_id = match area_id {
        Some(a) => a,
        None => {
            conn.send_line("You cannot shout here.");
            return;
        }
    };

    let sender_name = get_name(world, entity).unwrap_or(Name::new("Someone")).0;
    let speech = format_speech("brightyellow", args, is_ghost);

    let target_msg = format!("{} shouts, {}", sender_name, speech);
    let target_msg_parsed = core::format::parse_tags(&target_msg);
    let target_msg_rendered = target_msg_parsed.render(true, true);
    let target_msg_bytes = format!("{}\r\n", target_msg_rendered).into_bytes();

    let sender_silent = world
        .query_one::<&core::RoomFlags>(room)
        .ok()
        .and_then(|mut q| q.get().map(|f| f.is_silent()))
        .unwrap_or(false);

    for &other in &registry.connected_entities() {
        if other == entity {
            continue;
        }
        // Void-isolated occupants do not hear shouts from non-staff.
        if void_blocks_delivery(world, entity, other) {
            continue;
        }
        if let Some(other_room) = get_pos_room(world, other) {
            if sender_silent && other_room != room {
                continue;
            }
            if other_room != room
                && world
                    .query_one::<&core::RoomFlags>(other_room)
                    .ok()
                    .and_then(|mut q| q.get().map(|f| f.is_silent()))
                    .unwrap_or(false)
            {
                continue;
            }
            if let Ok(mut q) = world.query_one::<&core::RoomKey>(other_room)
                && let Some(sk) = q.get()
            {
                let other_area = sk.0.split_once(':').map(|(a, _)| a).unwrap_or(&sk.0);
                if other_area == area_id
                    && let Some(tx) = registry.sender(other)
                {
                    let _ = tx.send(target_msg_bytes.clone());
                }
            }
        }
    }

    send_to_conn(conn, &format!("You shout, {}", speech));
}

pub fn cmd_whisper(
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

    let is_ghost = world
        .query_one::<&core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| matches!(s, core::PlayerState::Dead)))
        .unwrap_or(false);

    let (target_name, message) = match args.split_once(' ') {
        Some((t, m)) if !t.is_empty() && !m.is_empty() => (t, m),
        _ => {
            conn.send_line("Whisper to whom what?");
            return;
        }
    };

    // Void isolation: occupants cannot whisper out of the Void.
    if void_gags_sending(world, entity) {
        conn.send_line("You cannot do that right now");
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let target_entity = {
        let occupants = registry.occupants(world, room);
        let lower_target = target_name.to_lowercase();
        let candidates: Vec<core::Entity> = occupants
            .into_iter()
            .filter(|&e| {
                if is_targetable_by(
                    world,
                    entity,
                    conn.access_level(),
                    e,
                    core::TargetAction::Communicate,
                )
                .is_err()
                {
                    return false;
                }
                if let Some(n) = get_name(world, e) {
                    n.0.to_lowercase().starts_with(&lower_target)
                } else {
                    false
                }
            })
            .collect();

        if let Some(&exact) = candidates.iter().find(|&&e| {
            if let Some(n) = get_name(world, e) {
                n.0.to_lowercase() == lower_target
            } else {
                false
            }
        }) {
            Some(exact)
        } else if candidates.len() == 1 {
            Some(candidates[0])
        } else {
            None
        }
    };

    let target_entity = match target_entity {
        Some(te) => te,
        None => {
            conn.send_line("No one by that name is here.");
            return;
        }
    };

    if target_entity == entity {
        conn.send_line("You whisper to yourself.");
        return;
    }

    if void_blocks_delivery(world, entity, target_entity) {
        conn.send_line("They cannot be reached.");
        return;
    }

    let sender_name = get_name(world, entity).unwrap_or(Name::new("Someone")).0;
    let target_name_real = get_name(world, target_entity)
        .unwrap_or(Name::new("Someone"))
        .0;

    let speech = format_speech("cyan", message, is_ghost);

    send_to_online_player(
        registry,
        target_entity,
        &format!("{} whispers to you, {}", sender_name, speech),
    );

    send_to_conn(
        conn,
        &format!("You whisper to {}, {}", target_name_real, speech),
    );
}

// ---------------------------------------------------------------------------
// Channel system — helpers
// ---------------------------------------------------------------------------

/// Find a channel def by id or alias.
fn resolve_channel(query: &str) -> Option<core::ChannelDef> {
    let defs = core::default_channel_defs();
    let lower = query.to_lowercase();
    defs.into_iter()
        .find(|c| c.id == lower || c.aliases.contains(&lower))
}

/// Broadcast a message to all players who have the given channel enabled.
/// Returns an error message string if the channel cannot be sent on.
fn send_to_channel(
    world: &World,
    registry: &ConnectionRegistry,
    entity: core::Entity,
    channel_id: &str,
    message: &str,
) -> Result<(), String> {
    // Void isolation: occupants cannot broadcast to channels.
    if void_gags_sending(world, entity) {
        return Err("You cannot do that right now".to_string());
    }

    let ch =
        resolve_channel(channel_id).ok_or_else(|| format!("Unknown channel '{channel_id}'."))?;

    // Level gate
    let level = world
        .query_one::<&core::Level>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or(core::Level(1));
    if level.0 < ch.min_level_send {
        return Err(format!(
            "You must be at least level {} to send on {}.",
            ch.min_level_send, ch.name
        ));
    }
    if ch.max_level_send > 0 && level.0 > ch.max_level_send {
        return Err(format!(
            "Characters above level {} cannot send on {}.",
            ch.max_level_send, ch.name
        ));
    }

    let player_name = get_name(world, entity)
        .map(|n| n.0.clone())
        .unwrap_or_else(|| "Someone".to_string());

    let is_ghost = world
        .query_one::<&core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| matches!(s, core::PlayerState::Dead)))
        .unwrap_or(false);

    let safe_message = core::format::sanitize_player_markup(message);
    let msg_fmt = if !ch.is_ooc && is_ghost {
        format_ghost_text(&safe_message)
    } else {
        safe_message
    };

    // Sender message — "You" instead of player name
    let sender_msg = ch.render(&player_name, &msg_fmt, true);
    let sender_parsed = core::format::parse_tags(&sender_msg);
    send_to_conn_simple(world, registry, entity, &sender_parsed.render(true, true));

    // Recipient message — actual player name
    let recipient_msg = ch.render(&player_name, &msg_fmt, false);
    let recipient_parsed = core::format::parse_tags(&recipient_msg);
    let recipient_rendered = recipient_parsed.render(true, true);
    let bytes = format!("{}\r\n", recipient_rendered).into_bytes();

    // Determine recipients based on channel scope
    let targets: Vec<core::Entity> = match ch.scope {
        core::ChannelScope::Global => registry.connected_entities().to_vec(),
        _ => {
            let room = match core::get_pos_room(world, entity) {
                Some(r) => r,
                None => return Ok(()),
            };
            let rooms = core::collect_rooms_by_scope(world, room, &ch.scope);
            let mut seen = std::collections::HashSet::new();
            seen.insert(entity);
            let mut targets = Vec::new();
            for r in rooms {
                for occ in registry.occupants(world, r) {
                    if seen.insert(occ) {
                        targets.push(occ);
                    }
                }
            }
            targets
        }
    };

    for &other in &targets {
        if other == entity {
            continue;
        }
        // Void-isolated occupants do not receive channel broadcasts from
        // non-staff senders.
        if void_blocks_delivery(world, entity, other) {
            continue;
        }
        // Check that recipient has this channel enabled
        let is_enabled = match world.query_one::<&core::ChannelPrefs>(other) {
            Ok(mut q) => q.get().map(|p| p.is_enabled(&ch.id)).unwrap_or(true),
            _ => true,
        };
        if !is_enabled {
            continue;
        }
        if let Some(tx) = registry.sender(other) {
            let _ = tx.send(bytes.clone());
        }
    }

    Ok(())
}

/// Send a simple message to a single player via their connection.
fn send_to_conn_simple(
    _world: &World,
    registry: &ConnectionRegistry,
    entity: core::Entity,
    message: &str,
) {
    if let Some(tx) = registry.sender(entity) {
        let _ = tx.send(format!("{}\r\n", message).into_bytes());
    }
}

/// Broadcast a message to all online group members.
/// If `room_only`, only members in the same room as the sender receive it.
pub(super) fn broadcast_to_group(
    world: &World,
    registry: &ConnectionRegistry,
    entity: core::Entity,
    message: &str,
    room_only: bool,
) -> Result<(), String> {
    let gm = world
        .query_one::<&core::GroupMember>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .ok_or_else(|| "You are not in a group.".to_string())?;

    // Void isolation: occupants cannot broadcast to their group.
    if void_gags_sending(world, entity) {
        return Err("You cannot do that right now".to_string());
    }

    let name = get_name(world, entity)
        .map(|n| n.0.clone())
        .unwrap_or_else(|| "Someone".to_string());

    let sender_room = if room_only {
        get_pos_room(world, entity)
    } else {
        None
    };

    let is_ghost = world
        .query_one::<&core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| matches!(s, core::PlayerState::Dead)))
        .unwrap_or(false);

    let speech = format_speech("brightcyan", message, is_ghost);

    let sender_msg = format!("{{brightcyan}}[Group]{{/}} You: {speech}");
    let sender_parsed = core::format::parse_tags(&sender_msg);
    let sender_bytes = format!("{}\r\n", sender_parsed.render(true, true)).into_bytes();

    let other_msg = format!("{{brightcyan}}[Group]{{/}} {name}: {speech}");
    let other_parsed = core::format::parse_tags(&other_msg);
    let other_bytes = format!("{}\r\n", other_parsed.render(true, true)).into_bytes();

    if let Ok(mut q) = world.query_one::<&core::Group>(gm.group_id)
        && let Some(group) = q.get()
    {
        for m in &group.members {
            let m_ent = match m.entity {
                Some(e) => e,
                None => continue,
            };
            if room_only {
                let in_same_room = sender_room
                    .and_then(|sr| {
                        world
                            .query_one::<&core::Position>(m_ent)
                            .ok()
                            .and_then(|mut q| q.get().map(|p| p.room == sr))
                    })
                    .unwrap_or(false);
                if !in_same_room {
                    continue;
                }
            }
            // Void-isolated members do not receive group chat from
            // non-staff senders.
            if void_blocks_delivery(world, entity, m_ent) {
                continue;
            }
            let bytes = if m_ent == entity {
                &sender_bytes
            } else {
                &other_bytes
            };
            if let Some(tx) = registry.sender(m_ent) {
                let _ = tx.send(bytes.clone());
            }
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Channel command: channel [<name> [on|off]]
// ---------------------------------------------------------------------------

pub fn cmd_channel(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    let defs = core::default_channel_defs();

    let parts: Vec<&str> = args.split_whitespace().collect();
    match parts.len() {
        0 => {
            let prefs = world
                .query_one::<&core::ChannelPrefs>(entity)
                .ok()
                .and_then(|mut q| q.get().cloned())
                .unwrap_or_default();
            conn.send_line("Available channels:");
            for ch in &defs {
                let status = if prefs.is_enabled(&ch.id) {
                    "ON"
                } else {
                    "OFF"
                };
                let shortcut = if ch.shortcut.is_empty() {
                    String::new()
                } else {
                    format!(" (shortcut: {})", ch.shortcut)
                };
                conn.send_line(&format!("  {:10}  {}{shortcut}", ch.name, status));
            }
            conn.send_line("Usage: channel <name> [on|off] — toggle or set a channel.");
        }
        1 => {
            // Toggle channel
            let ch_name = parts[0];
            let ch = match resolve_channel(ch_name) {
                Some(c) => c,
                None => {
                    conn.send_line(&format!(
                        "Unknown channel '{ch_name}'. Type 'channel' for a list."
                    ));
                    return;
                }
            };
            let mut prefs = world
                .query_one::<&core::ChannelPrefs>(entity)
                .ok()
                .and_then(|mut q| q.get().cloned())
                .unwrap_or_default();
            let new_state = prefs.toggle(&ch.id);
            let _ = world.insert(entity, (prefs, core::Dirty));
            let state_str = if new_state { "enabled" } else { "disabled" };
            conn.send_line(&format!("{} channel {state_str}.", ch.name));
        }
        2 => {
            // Set channel on/off
            let ch_name = parts[0];
            let setting = parts[1].to_lowercase();
            let ch = match resolve_channel(ch_name) {
                Some(c) => c,
                None => {
                    conn.send_line(&format!(
                        "Unknown channel '{ch_name}'. Type 'channel' for a list."
                    ));
                    return;
                }
            };
            let enabled = match setting.as_str() {
                "on" => true,
                "off" => false,
                _ => {
                    conn.send_line("Usage: channel <name> [on|off]");
                    return;
                }
            };
            let mut prefs = world
                .query_one::<&core::ChannelPrefs>(entity)
                .ok()
                .and_then(|mut q| q.get().cloned())
                .unwrap_or_default();
            prefs.set_enabled(ch.id.clone(), enabled);
            let _ = world.insert(entity, (prefs, core::Dirty));
            let state_str = if enabled { "enabled" } else { "disabled" };
            conn.send_line(&format!("{} channel {state_str}.", ch.name));
        }
        _ => {
            conn.send_line("Usage: channel [<name> [on|off]]");
        }
    }
}

// ---------------------------------------------------------------------------
// Channel send commands: ooc, gossip, newbie, auction
// ---------------------------------------------------------------------------

fn handle_channel_send(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
    channel_id: &'static str,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    if args.is_empty() {
        let ch = resolve_channel(channel_id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| channel_id.to_string());
        conn.send_line(&format!("Send what on {ch}?"));
        return;
    }

    match send_to_channel(world, registry, entity, channel_id, args) {
        Ok(()) => {}
        Err(msg) => {
            conn.send_line(&msg);
        }
    }
}

pub fn cmd_ooc(
    world: &mut World,
    conn: &mut dyn Connection,
    name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    handle_channel_send(world, conn, name, args, registry, "ooc");
}

pub fn cmd_gossip(
    world: &mut World,
    conn: &mut dyn Connection,
    name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    handle_channel_send(world, conn, name, args, registry, "gossip");
}

pub fn cmd_newbie(
    world: &mut World,
    conn: &mut dyn Connection,
    name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    handle_channel_send(world, conn, name, args, registry, "newbie");
}

pub fn cmd_auction(
    world: &mut World,
    conn: &mut dyn Connection,
    name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    handle_channel_send(world, conn, name, args, registry, "auction");
}

// ---------------------------------------------------------------------------
// Emote command
// ---------------------------------------------------------------------------

pub fn cmd_emote(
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

    if args.is_empty() {
        conn.send_line("Emote what?");
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let name = get_name(world, entity).unwrap_or(Name::new("Someone"));
    let safe_args = core::format::sanitize_player_markup(args);

    // Sender sees: "You wave happily."
    let sender_msg = format!("You {}", safe_args);
    send_to_conn(conn, &sender_msg);

    // Room sees: "PlayerName waves happily." respecting Wizin/visibility.
    let room_msg = format!("{} {}", name, safe_args);
    let room_rendered = core::format::parse_tags(&room_msg).render(true, true);
    let anon_rendered =
        core::format::parse_tags(&format!("Someone {}", safe_args)).render(true, true);
    registry.broadcast_to_room_perceived(
        world,
        room,
        entity,
        true,
        &format!("{room_rendered}\r\n"),
        Some(&format!("{anon_rendered}\r\n")),
    );
}

// ---------------------------------------------------------------------------
// Group chat commands: gsay, gtell
// ---------------------------------------------------------------------------

pub fn cmd_gsay(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    if args.is_empty() {
        conn.send_line("Say what to your group?");
        return;
    }

    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    match broadcast_to_group(world, registry, entity, args, true) {
        Ok(()) => {}
        Err(msg) => conn.send_line(&msg),
    }
}

pub fn cmd_gtell(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    if args.is_empty() {
        conn.send_line("Tell what to your group?");
        return;
    }

    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    match broadcast_to_group(world, registry, entity, args, false) {
        Ok(()) => {}
        Err(msg) => conn.send_line(&msg),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::super::test_helpers::*;
    use super::*;
    use oxide_core::Position;

    #[test]
    fn test_say_empty_args() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (_player, mut conn, registry) = test_player(&mut world, room_a);

        cmd_say(&mut world, &mut conn, "", "", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("Say what")));
    }

    #[test]
    fn test_say_void_allowed() {
        let (mut world, void_room, _room_a, _room_b) = test_world();
        let (_player, mut conn, registry) = test_player(&mut world, void_room);

        cmd_say(&mut world, &mut conn, "", "hello", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You say")));
        assert!(lines.iter().any(|l| l.contains("hello")));
    }

    #[test]
    fn test_emote_void_allowed() {
        let (mut world, void_room, _room_a, _room_b) = test_world();
        let (_player, mut conn, registry) = test_player(&mut world, void_room);

        cmd_emote(&mut world, &mut conn, "", "waves happily", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You waves happily")));
    }

    #[test]
    fn test_tell_gagged_from_void() {
        let (mut world, void_room, room_a, _room_b) = test_world();
        let (player, mut conn, mut registry) = test_player(&mut world, void_room);

        let target = world.spawn((Position::new(room_a), Name::new("Target")));
        let (tx, _rx) = oxide_server::ClientSender::channel();
        registry.register(target, tx);

        cmd_tell(&mut world, &mut conn, "", "Target hello", &registry);

        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You cannot do that right now"))
        );
        assert!(player != target);
    }

    #[test]
    fn test_tell_blocked_to_void() {
        let (mut world, void_room, room_a, _room_b) = test_world();
        let (_player, mut conn, mut registry) = test_player(&mut world, room_a);

        let target = world.spawn((Position::new(void_room), Name::new("Target")));
        let (tx_target, mut rx_target) = oxide_server::ClientSender::channel();
        registry.register(target, tx_target);

        cmd_tell(&mut world, &mut conn, "", "Target hello", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("They cannot be reached.")));
        assert!(
            rx_target.try_recv().is_err(),
            "void occupant must not receive"
        );
    }

    #[test]
    fn test_tell_staff_bypasses_void() {
        let (mut world, void_room, room_a, _room_b) = test_world();
        let (player, mut conn, mut registry) = test_player(&mut world, room_a);
        let _ = world.insert(player, (core::AccessLevel::Immortal,));

        let target = world.spawn((Position::new(void_room), Name::new("Target")));
        let (tx_target, mut rx_target) = oxide_server::ClientSender::channel();
        registry.register(target, tx_target);

        cmd_tell(&mut world, &mut conn, "", "Target hello", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You tell")));
        let received = rx_target.try_recv().ok();
        assert!(
            received.is_some(),
            "staff tells should reach void occupants"
        );
    }

    #[test]
    fn test_channel_gagged_from_void() {
        let (mut world, void_room, _room_a, _room_b) = test_world();
        let (_player, mut conn, registry) = test_player(&mut world, void_room);

        cmd_ooc(&mut world, &mut conn, "", "is anyone out there?", &registry);

        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You cannot do that right now"))
        );
    }

    #[test]
    fn test_shout_gagged_from_void() {
        let (mut world, void_room, _room_a, _room_b) = test_world();
        let (_player, mut conn, registry) = test_player(&mut world, void_room);

        cmd_shout(
            &mut world,
            &mut conn,
            "",
            "can anyone hear this?",
            &registry,
        );

        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You cannot do that right now"))
        );
    }

    #[test]
    fn test_whisper_gagged_from_void() {
        let (mut world, void_room, _room_a, _room_b) = test_world();
        let (_player, mut conn, registry) = test_player(&mut world, void_room);

        cmd_whisper(&mut world, &mut conn, "", "TestPlayer pst", &registry);

        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You cannot do that right now"))
        );
    }

    #[test]
    fn test_gsay_gagged_from_void() {
        let (mut world, void_room, _room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, void_room);

        let group = world.spawn((core::Group {
            leader: player,
            members: vec![core::GroupMemberInfo {
                entity: Some(player),
                db_id: 1,
                name: "TestPlayer".into(),
                joined_at: std::time::Instant::now(),
                disconnected_at: None,
            }],
            loot_mode: core::LootMode::FreeForAll,
            formation: core::Formation::Default,
        },));
        let _ = world.insert(
            player,
            (core::GroupMember {
                group_id: group,
                role: core::GroupRole::Leader,
            },),
        );

        cmd_gsay(&mut world, &mut conn, "", "save me", &registry);

        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You cannot do that right now"))
        );
    }

    #[test]
    fn test_say_broadcasts_to_room() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (_player, mut conn, registry) = test_player(&mut world, room_a);

        cmd_say(&mut world, &mut conn, "", "Hi there!", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You say")));
        assert!(lines.iter().any(|l| l.contains("Hi there")));
    }

    #[test]
    fn test_say_echoes_to_other_occupants() {
        let (mut world, _void, room_a, _room_b) = test_world();

        let speaker = world.spawn((Position::new(room_a), Name::new("Speaker")));
        let mut conn_speaker = MockConnection::new();
        conn_speaker.set_entity(speaker);

        let listener = world.spawn((Position::new(room_a), Name::new("Listener")));
        let (tx_speaker, _rx_speaker) = oxide_server::ClientSender::channel();
        let (tx_listener, mut rx_listener) = oxide_server::ClientSender::channel();

        let mut registry = ConnectionRegistry::new();
        registry.register(speaker, tx_speaker);
        registry.register(listener, tx_listener);

        cmd_say(&mut world, &mut conn_speaker, "", "Hello room!", &registry);

        let received = rx_listener.try_recv().ok();
        assert!(received.is_some(), "listener should receive broadcast");
        if let Some(bytes) = received {
            let msg = String::from_utf8_lossy(&bytes);
            assert!(msg.contains("Speaker"));
            assert!(msg.contains("Hello room"));
        }
    }

    #[test]
    fn test_say_color_formatting() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let speaker = world.spawn((Position::new(room_a), Name::new("Speaker")));
        let mut conn_speaker = MockConnection::new();
        conn_speaker
            .flags
            .borrow_mut()
            .set(oxide_server::ConnectionFlag::Ansi, true);
        conn_speaker.set_entity(speaker);

        let listener = world.spawn((Position::new(room_a), Name::new("Listener")));
        let (tx_speaker, _rx_speaker) = oxide_server::ClientSender::channel();
        let (tx_listener, mut rx_listener) = oxide_server::ClientSender::channel();

        let mut registry = ConnectionRegistry::new();
        registry.register(speaker, tx_speaker);
        registry.register(listener, tx_listener);

        cmd_say(&mut world, &mut conn_speaker, "", "Hello room!", &registry);

        let lines = conn_speaker.take_lines();
        let speaker_line = lines
            .into_iter()
            .find(|l| l.contains("You say"))
            .expect("speaker message");
        // Dark green ANSI code is 32. Quoted text should be green.
        assert!(
            speaker_line.contains("\x1b[0;32;49m\"Hello room!\"\x1b[0m"),
            "speaker line: {speaker_line}"
        );

        let received = rx_listener.try_recv().expect("listener message");
        let listener_line = String::from_utf8_lossy(&received);
        // Listener sees "Speaker says, " without yellow bold on Speaker, and green quotes.
        assert!(
            listener_line.contains("Speaker says, \x1b[0;32;49m\"Hello room!\"\x1b[0m"),
            "listener line: {listener_line}"
        );
        assert!(
            !listener_line.contains("\x1b[0;1;33"),
            "Speaker name must not be yellow bold"
        );
    }

    #[test]
    fn test_tell_color_formatting() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (_player, mut conn, mut registry) = test_player(&mut world, room_a);
        conn.flags
            .borrow_mut()
            .set(oxide_server::ConnectionFlag::Ansi, true);

        let target = world.spawn((Position::new(room_a), Name::new("Target")));
        let (tx_target, mut rx_target) = oxide_server::ClientSender::channel();
        registry.register(target, tx_target);

        cmd_tell(&mut world, &mut conn, "", "Target secret info", &registry);

        let lines = conn.take_lines();
        let sender_line = lines
            .into_iter()
            .find(|l| l.contains("You tell"))
            .expect("sender message");
        // Magenta ANSI code is 35.
        assert!(
            sender_line.contains("\x1b[0;35;49m\"secret info\"\x1b[0m"),
            "sender line: {sender_line}"
        );

        let received = rx_target.try_recv().expect("target message");
        let target_line = String::from_utf8_lossy(&received);
        assert!(
            target_line.contains("\x1b[0;35;49m\"secret info\"\x1b[0m"),
            "target line: {target_line}"
        );
        assert!(target_line.contains("TestPlayer tells you, "));
    }

    #[test]
    fn test_whisper_color_formatting() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (_player, mut conn, mut registry) = test_player(&mut world, room_a);
        conn.flags
            .borrow_mut()
            .set(oxide_server::ConnectionFlag::Ansi, true);

        let target = world.spawn((Position::new(room_a), Name::new("Target")));
        let (tx_target, mut rx_target) = oxide_server::ClientSender::channel();
        registry.register(target, tx_target);

        cmd_whisper(&mut world, &mut conn, "", "Target psst", &registry);

        let lines = conn.take_lines();
        let sender_line = lines
            .into_iter()
            .find(|l| l.contains("You whisper"))
            .expect("sender message");
        // Cyan ANSI code is 36.
        assert!(
            sender_line.contains("\x1b[0;36;49m\"psst\"\x1b[0m"),
            "sender line: {sender_line}"
        );

        let received = rx_target.try_recv().expect("target message");
        let target_line = String::from_utf8_lossy(&received);
        assert!(
            target_line.contains("\x1b[0;36;49m\"psst\"\x1b[0m"),
            "target line: {target_line}"
        );
        assert!(target_line.contains("TestPlayer whispers to you, "));
    }

    #[test]
    fn test_shout_color_formatting() {
        let (mut world, _void, room_a, room_b) = test_world();
        let _ = world.insert(room_a, (core::RoomKey("area_a:room_1".into()),));
        let _ = world.insert(room_b, (core::RoomKey("area_a:room_2".into()),));
        let (_player, mut conn, mut registry) = test_player(&mut world, room_a);
        conn.flags
            .borrow_mut()
            .set(oxide_server::ConnectionFlag::Ansi, true);

        let listener = world.spawn((Position::new(room_b), Name::new("Listener")));
        let (tx_listener, mut rx_listener) = oxide_server::ClientSender::channel();
        registry.register(listener, tx_listener);

        cmd_shout(&mut world, &mut conn, "", "look out!", &registry);

        let lines = conn.take_lines();
        let sender_line = lines
            .into_iter()
            .find(|l| l.contains("You shout"))
            .expect("sender message");
        // Bright Yellow ANSI code is 93.
        assert!(
            sender_line.contains("\x1b[0;93;49m\"look out!\"\x1b[0m"),
            "sender line: {sender_line}"
        );

        let received = rx_listener.try_recv().expect("listener message");
        let listener_line = String::from_utf8_lossy(&received);
        assert!(
            listener_line.contains("\x1b[0;93;49m\"look out!\"\x1b[0m"),
            "listener line: {listener_line}"
        );
        assert!(listener_line.contains("TestPlayer shouts, "));
    }

    #[test]
    fn test_group_color_formatting() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (leader, mut conn_leader, mut registry) = test_player(&mut world, room_a);
        conn_leader
            .flags
            .borrow_mut()
            .set(oxide_server::ConnectionFlag::Ansi, true);

        let member = world.spawn((Position::new(room_a), Name::new("Member")));
        let (tx_leader, mut rx_leader) = oxide_server::ClientSender::channel();
        let (tx_member, mut rx_member) = oxide_server::ClientSender::channel();
        registry.register(leader, tx_leader);
        registry.register(member, tx_member);

        let group = world.spawn((core::Group {
            leader,
            members: vec![
                core::GroupMemberInfo {
                    entity: Some(leader),
                    db_id: 1,
                    name: "TestPlayer".into(),
                    joined_at: std::time::Instant::now(),
                    disconnected_at: None,
                },
                core::GroupMemberInfo {
                    entity: Some(member),
                    db_id: 2,
                    name: "Member".into(),
                    joined_at: std::time::Instant::now(),
                    disconnected_at: None,
                },
            ],
            loot_mode: core::LootMode::FreeForAll,
            formation: core::Formation::Default,
        },));
        let _ = world.insert(
            leader,
            (core::GroupMember {
                group_id: group,
                role: core::GroupRole::Leader,
            },),
        );
        let _ = world.insert(
            member,
            (core::GroupMember {
                group_id: group,
                role: core::GroupRole::Member,
            },),
        );

        cmd_gtell(&mut world, &mut conn_leader, "", "regroup now", &registry);

        let received_leader = rx_leader.try_recv().expect("leader message");
        let leader_line = String::from_utf8_lossy(&received_leader);
        // Bright cyan is 96. Leader sees "You: ".
        assert!(
            leader_line.contains("\x1b[0;96;49m[Group]"),
            "leader line missing group tag: {leader_line}"
        );
        assert!(
            leader_line.contains("You: "),
            "leader line missing sender: {leader_line}"
        );
        assert!(
            leader_line.contains("\x1b[0;96;49m\"regroup now\"\x1b[0m"),
            "leader line missing quoted message: {leader_line}"
        );

        let received_member = rx_member.try_recv().expect("member message");
        let member_line = String::from_utf8_lossy(&received_member);
        // Member sees leader name: "TestPlayer: ".
        assert!(
            member_line.contains("\x1b[0;96;49m[Group]"),
            "member line missing group tag: {member_line}"
        );
        assert!(
            member_line.contains("TestPlayer: "),
            "member line missing sender: {member_line}"
        );
        assert!(
            member_line.contains("\x1b[0;96;49m\"regroup now\"\x1b[0m"),
            "member line missing quoted message: {member_line}"
        );
    }

    #[test]
    fn test_communication_shortcuts_via_dispatch() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (_player, mut conn, registry) = test_player(&mut world, room_a);

        let mut dispatch = oxide_server::CommandDispatch::new();
        dispatch.register(oxide_server::Command {
            name: "say",
            aliases: &["'", "\""],
            access: core::AccessLevel::Player,
            topic: "Communication",
            help: oxide_server::CommandHelp {
                short: "Speak aloud",
                body: None,
            },
            handler: cmd_say,
        });
        dispatch.register(oxide_server::Command {
            name: "emote",
            aliases: &[",", ":"],
            access: core::AccessLevel::Player,
            topic: "Communication",
            help: oxide_server::CommandHelp {
                short: "Emote",
                body: None,
            },
            handler: cmd_emote,
        });

        dispatch.execute(&mut world, &mut conn, "'hello world", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You say") && l.contains("hello world"))
        );

        dispatch.execute(&mut world, &mut conn, "\"greetings", &registry);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You say") && l.contains("greetings"))
        );

        dispatch.execute(&mut world, &mut conn, ",smiles warmly", &registry);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You smiles warmly")));

        dispatch.execute(&mut world, &mut conn, ":waves happily", &registry);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You waves happily")));
    }

    #[test]
    fn test_cmd_shout_without_colon_in_room_key_does_not_panic() {
        let mut world = World::new();
        let room = world.spawn((
            core::Room::new("Limbo", "No colon room key"),
            core::RoomKey("limbo_plain".to_string()),
        ));
        let (player, mut conn, conn_reg) = test_player(&mut world, room);
        let _ = player;

        cmd_shout(&mut world, &mut conn, "shout", "Hello!", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You shout")));
    }

    #[test]
    fn test_phase5_channel_living_not_garbled_and_shout_area_and_silent_room() {
        let mut world = World::new();
        let room_vale = world.spawn((
            core::Room::new("Square", "Town square"),
            core::RoomKey("vale:square".to_string()),
            core::RoomFlags(0),
        ));
        let room_vale_silent = world.spawn((
            core::Room::new("Library", "A silent room"),
            core::RoomKey("vale:library".to_string()),
            core::RoomFlags(core::ROOM_SILENT),
        ));
        let room_vale_east = world.spawn((
            core::Room::new("Outpost", "Vale East outpost"),
            core::RoomKey("vale_east:outpost".to_string()),
            core::RoomFlags(0),
        ));

        let (sender, mut sender_conn, mut registry) = test_player(&mut world, room_vale);
        world
            .insert(
                sender,
                (
                    core::PlayerState::default(),
                    core::Level(5),
                    core::ChannelPrefs::default(),
                ),
            )
            .unwrap();

        let silent_listener = world.spawn((
            core::Position::new(room_vale_silent),
            core::Name::new("Librarian"),
            core::Player::new(2),
            core::ChannelPrefs::default(),
        ));
        let (tx_silent, mut rx_silent) = oxide_server::ClientSender::channel();
        registry.register(silent_listener, tx_silent);

        let east_listener = world.spawn((
            core::Position::new(room_vale_east),
            core::Name::new("EastGuard"),
            core::Player::new(3),
            core::ChannelPrefs::default(),
        ));
        let (tx_east, mut rx_east) = oxide_server::ClientSender::channel();
        registry.register(east_listener, tx_east);

        // Non-OOC IC channel must NOT garble a living player
        send_to_channel(&world, &registry, sender, "gossip", "clear message").unwrap();
        let east_msg = String::from_utf8_lossy(&rx_east.try_recv().unwrap()).to_string();
        assert!(east_msg.contains("clear message"), "got: {east_msg}");
        while rx_silent.try_recv().is_ok() {}

        // Shout from `vale:square` must NOT cross to `vale_east:outpost` OR enter `ROOM_SILENT`
        cmd_shout(&mut world, &mut sender_conn, "shout", "Hear ye!", &registry);
        assert!(rx_east.try_recv().is_err());
        assert!(rx_silent.try_recv().is_err());
    }
}
