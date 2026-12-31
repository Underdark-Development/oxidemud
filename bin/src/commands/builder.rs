use oxide_core as core;
use oxide_core::{AccessLevel, World};
use oxide_server::{Command, CommandHelp, Connection, ConnectionRegistry, Server};

use super::movement::cmd_look;

/// Message returned for any builder action that would modify or connect the
/// Void, which is intentionally disconnected from the rest of the world.
fn void_guard_message() -> &'static str {
    "That action is not allowed here: the Void is disconnected from the world."
}

#[cfg(test)]
thread_local! {
    static TEST_CONTENT_DIR: std::cell::RefCell<Option<std::path::PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

fn active_content_dir() -> Option<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(dir) = TEST_CONTENT_DIR.with(|c| c.borrow().clone()) {
        return Some(dir);
    }
    oxide_server::get_content_path()
}

fn area_rel_dir(area_id: &str) -> String {
    let joined = area_id.split('.').collect::<Vec<_>>().join("/areas/");
    format!("areas/{joined}")
}

fn require_preview_for_olc(conn: &mut dyn Connection) -> bool {
    if active_content_dir().is_some() && !conn.is_in_preview() {
        conn.send_line(
            "OLC content edits are disabled in the live world. Run '@preview enter' first to edit in the Builder Preview World (changes stage to .staging/ until committed).",
        );
        return false;
    }
    true
}

fn stage_toml_write(conn: &mut dyn Connection, rel: &str, toml_str: &str) -> bool {
    if !conn.is_in_preview() {
        return true;
    }
    let Some(dir) = active_content_dir() else {
        return true;
    };
    match oxide_server::api::staging::stage_write_public(&dir, rel, toml_str) {
        Ok(rev) => {
            conn.send_line(&format!("Staged '{rel}' (rev {rev})."));
            true
        }
        Err(e) => {
            conn.send_line(&format!("Warning: failed to stage '{rel}': {e}"));
            false
        }
    }
}

fn stage_room_by_key(conn: &mut dyn Connection, room_key: &str) {
    if !conn.is_in_preview() || active_content_dir().is_none() {
        return;
    }
    let Some((area_id, room_id)) = room_key.split_once(':') else {
        return;
    };
    let Some(templates) = oxide_server::preview::active_templates(conn) else {
        return;
    };
    let Some(room_tpl) = templates
        .areas
        .get(area_id)
        .and_then(|a| a.rooms.get(room_id))
    else {
        return;
    };
    match toml::to_string_pretty(room_tpl) {
        Ok(s) => {
            let rel = format!("{}/rooms/{room_id}.toml", area_rel_dir(area_id));
            let _ = stage_toml_write(conn, &rel, &s);
        }
        Err(e) => conn.send_line(&format!("Error serializing room '{room_key}': {e}")),
    }
}

fn stage_area_meta(conn: &mut dyn Connection, area_id: &str) {
    if !conn.is_in_preview() || active_content_dir().is_none() {
        return;
    }
    let Some(templates) = oxide_server::preview::active_templates(conn) else {
        return;
    };
    let Some(area) = templates.areas.get(area_id) else {
        return;
    };
    let mut area_meta = area.clone();
    area_meta.rooms.clear();
    match toml::to_string_pretty(&area_meta) {
        Ok(s) => {
            let rel = format!("{}/area.toml", area_rel_dir(area_id));
            let _ = stage_toml_write(conn, &rel, &s);
        }
        Err(e) => conn.send_line(&format!("Error serializing area '{area_id}': {e}")),
    }
}

fn stage_item_tpl(conn: &mut dyn Connection, item_id: &str) {
    if !conn.is_in_preview() || active_content_dir().is_none() {
        return;
    }
    let Some(templates) = oxide_server::preview::active_templates(conn) else {
        return;
    };
    let Some(item) = templates.items.get(item_id) else {
        return;
    };
    match toml::to_string_pretty(item) {
        Ok(s) => {
            let rel = format!("items/{item_id}.toml");
            let _ = stage_toml_write(conn, &rel, &s);
        }
        Err(e) => conn.send_line(&format!("Error serializing item '{item_id}': {e}")),
    }
}

fn stage_mob_tpl(conn: &mut dyn Connection, mob_id: &str) {
    if !conn.is_in_preview() || active_content_dir().is_none() {
        return;
    }
    let Some(templates) = oxide_server::preview::active_templates(conn) else {
        return;
    };
    let Some(mob) = templates.mobs.get(mob_id) else {
        return;
    };
    match toml::to_string_pretty(mob) {
        Ok(s) => {
            let rel = format!("mobs/{mob_id}.toml");
            let _ = stage_toml_write(conn, &rel, &s);
        }
        Err(e) => conn.send_line(&format!("Error serializing mob '{mob_id}': {e}")),
    }
}

pub fn register(server: &mut Server) {
    server.register_command(Command {
        name: "@award",
        aliases: &[],
        access: AccessLevel::Admin,
        topic: "Admin",
        help: CommandHelp {
            short: "Award experience points to yourself",
            body: Some("Usage:\n  @award <xp>\n  @award 500"),
        },
        handler: cmd_award,
    });
    server.register_command(Command {
        name: "@area",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Manage area templates",
            body: Some("Usage:\n  @area list\n  @area show [area_id]\n  @area desc show|raw|edit [area_id]\n  @area create <area_id> <name>\n  @area set <area_id> <field> <value>\n  @area delete <area_id>"),
        },
        handler: cmd_area,
    });
    server.register_command(Command {
        name: "@dig",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Dig a new room and exit in a specified direction",
            body: Some("Usage:\n  @dig <direction> <room_id> [room_name]\n  @dig north crypt_entry Crypt Entrance"),
        },
        handler: cmd_dig,
    });
    server.register_command(Command {
        name: "@link",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Link an exit direction to an existing room key",
            body: Some("Usage:\n  @link <direction> <area:room_id>\n  @link north starting_vale:town_square"),
        },
        handler: cmd_link,
    });
    server.register_command(Command {
        name: "@unlink",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Remove an exit link in a specified direction",
            body: Some("Usage:\n  @unlink <direction>\n  @unlink north"),
        },
        handler: cmd_unlink,
    });
    server.register_command(Command {
        name: "@set",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Set entity or room properties",
            body: Some("Usage:\n  @set room name <name>\n  @set room desc <text>\n  @set room flags <flag1,flag2>\n  @set <target> <field> <value>"),
        },
        handler: cmd_set,
    });
    server.register_command(Command {
        name: "@desc",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "View or edit the description of the current room",
            body: Some("Usage:\n  @desc show\n  @desc raw\n  @desc edit\n  @desc set <text>\n  @desc <text>"),
        },
        handler: cmd_desc,
    });
    server.register_command(Command {
        name: "@room",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Manage room instances",
            body: Some("Usage:\n  @room list [area_id]\n  @room show [area:room_id]\n  @room create <room_id> <name>\n  @room delete <area:room_id>"),
        },
        handler: cmd_room,
    });
    server.register_command(Command {
        name: "@portal",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Manage room portals",
            body: Some("Usage:\n  @portal list\n  @portal show <keyword>\n  @portal create <keyword> <area:room_id>\n  @portal room_desc <keyword> show|raw|edit|<text>\n  @portal desc <keyword> show|raw|edit|<text>\n  @portal delete <keyword>"),
        },
        handler: cmd_portal,
    });
    server.register_command(Command {
        name: "@mob",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Manage mob templates and spawn/despawn",
            body: Some("Usage:\n  @mob list\n  @mob show <mob_id>\n  @mob desc <mob_id> show|raw|edit|<text>\n  @mob create <mob_id> <name>\n  @mob set <mob_id> <field> <value>\n  @mob spawn <mob_id>\n  @mob delete <mob_id>"),
        },
        handler: cmd_mob,
    });
    server.register_command(Command {
        name: "@item",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Manage item templates",
            body: Some("Usage:\n  @item list\n  @item show <item_id>\n  @item desc <item_id> show|raw|edit|<text>\n  @item create <item_id> <name>\n  @item set <item_id> <field> <value>\n  @item delete <item_id>"),
        },
        handler: cmd_item,
    });
    server.register_command(Command {
        name: "@load",
        aliases: &["@spawn"],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Load an item or mob template into the game",
            body: Some("Usage:\n  @load <item_or_mob_id> [count] [player]\n  @spawn iron_sword\n  @load healing_potion 3\n  @load healing_potion 1 Alice"),
        },
        handler: cmd_load,
    });
    server.register_command(Command {
        name: "@validate",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Validate content templates for integrity errors",
            body: Some("Usage:\n  @validate"),
        },
        handler: cmd_validate,
    });
    server.register_command(Command {
        name: "@preview",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Enter, exit, reload, or inspect Builder Preview mode",
            body: Some(
                "Usage:\n  @preview enter\n  @preview exit\n  @preview reload\n  @preview status",
            ),
        },
        handler: cmd_preview,
    });
    server.register_command(Command {
        name: "goto",
        aliases: &[],
        access: AccessLevel::Immortal,
        topic: "Immortal",
        help: CommandHelp {
            short: "Teleport directly to a room key or player",
            body: Some("Usage:\n  goto <area:room_id|player>\n  goto starting_vale:town_square\n  goto Alice"),
        },
        handler: cmd_goto,
    });
    server.register_command(Command {
        name: "at",
        aliases: &[],
        access: AccessLevel::Immortal,
        topic: "Immortal",
        help: CommandHelp {
            short: "Execute a command at a distant room or player",
            body: Some("Usage:\n  at <area:room_id|player> <command>\n  at Alice look\n  at starting_vale:town_square @load goblin"),
        },
        handler: cmd_at,
    });
    server.register_command(Command {
        name: "force",
        aliases: &[],
        access: AccessLevel::Immortal,
        topic: "Immortal",
        help: CommandHelp {
            short: "Force a target player or mob to execute a command",
            body: Some("Usage:\n  force <target> <command>\n  force guard say Halt!"),
        },
        handler: cmd_force,
    });
    server.register_command(Command {
        name: "stat",
        aliases: &[],
        access: AccessLevel::Immortal,
        topic: "Immortal",
        help: CommandHelp {
            short: "Display detailed entity stats and ECS components",
            body: Some("Usage:\n  stat <target>\n  stat self\n  stat goblin"),
        },
        handler: cmd_stat,
    });
    server.register_command(Command {
        name: "@locate",
        aliases: &[],
        access: AccessLevel::Immortal,
        topic: "Immortal",
        help: CommandHelp {
            short: "Locate items, mobs, players, or rooms in the world",
            body: Some(
                "Usage:\n  @locate <query>\n  @locate item <name_or_template_id>\n  @locate mob <name_or_template_id>\n  @locate player <name>\n  @locate room <name_or_key>",
            ),
        },
        handler: cmd_locate,
    });
    server.register_command(Command {
        name: "@starter",
        aliases: &[],
        access: AccessLevel::Immortal,
        topic: "Immortal",
        help: CommandHelp {
            short: "Grant a player their class starter equipment",
            body: Some("Usage:\n  @starter self\n  @starter <player> [class_id]"),
        },
        handler: cmd_starter,
    });
    server.register_command(Command {
        name: "slay",
        aliases: &[],
        access: AccessLevel::Immortal,
        topic: "Immortal",
        help: CommandHelp {
            short: "Instantly kill a mob or player in the current room",
            body: Some("Usage:\n  slay <mob_or_player>"),
        },
        handler: cmd_slay,
    });
    server.register_command(Command {
        name: "purge",
        aliases: &[],
        access: AccessLevel::Immortal,
        topic: "Immortal",
        help: CommandHelp {
            short: "Despawn mobs and floor items in the current room",
            body: Some("Usage:\n  purge\n  purge all\n  purge all.goblin\n  purge <mob_or_item>"),
        },
        handler: cmd_purge,
    });
    server.register_command(Command {
        name: "gecho",
        aliases: &[],
        access: AccessLevel::Immortal,
        topic: "Immortal",
        help: CommandHelp {
            short: "Broadcast a message to all connected players",
            body: Some("Usage:\n  gecho <message>\n  gecho Server restart in 5 minutes."),
        },
        handler: cmd_gecho,
    });
    server.register_command(Command {
        name: "immtalk",
        aliases: &["imm"],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Send a message to the staff channel",
            body: Some("Usage:\n  immtalk <message>\n  imm Checking the ruined watchtower."),
        },
        handler: cmd_immtalk,
    });
    server.register_command(Command {
        name: "wizwho",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "List all online staff members and their ranks",
            body: Some("Usage:\n  wizwho"),
        },
        handler: cmd_wizwho,
    });
    server.register_command(Command {
        name: "wizin",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Toggle staff invisibility",
            body: Some(
                "Usage:\n  wizin [status|off|0-4|rank]\n  wizin 2\n  wizin immortal\n  wizin off",
            ),
        },
        handler: cmd_wizin,
    });
    server.register_command(Command {
        name: "holylight",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Toggle holy light to see all dark/hidden areas",
            body: Some("Usage:\n  holylight"),
        },
        handler: cmd_holylight,
    });
    server.register_command(Command {
        name: "@teleport",
        aliases: &[],
        access: AccessLevel::Immortal,
        topic: "Immortal",
        help: CommandHelp {
            short: "Teleport another player to a room key or player",
            body: Some("Usage:\n  @teleport <player> <area:room_id|target_player>\n  @teleport Alice starting_vale:town_square"),
        },
        handler: cmd_teleport,
    });
    server.register_command(Command {
        name: "switch",
        aliases: &[],
        access: AccessLevel::God,
        topic: "God",
        help: CommandHelp {
            short: "Possess and control an NPC mob body",
            body: Some("Usage:\n  switch <mob>\n  switch guard"),
        },
        handler: cmd_switch,
    });
    server.register_command(Command {
        name: "return",
        aliases: &[],
        access: AccessLevel::God,
        topic: "God",
        help: CommandHelp {
            short: "Return to your original body after possessing a mob",
            body: Some("Usage:\n  return"),
        },
        handler: cmd_return,
    });
    server.register_command(Command {
        name: "@report",
        aliases: &[],
        access: AccessLevel::Builder,
        topic: "Builder",
        help: CommandHelp {
            short: "Manage player reports",
            body: Some(
                "Usage:\n  @report list [open|closed]\n  @report view <id>\n  @report close <id> [notes]\n  @report reply <id> <message>",
            ),
        },
        handler: cmd_report,
    });
}

fn find_player_by_name(world: &World, name: &str) -> Option<core::Entity> {
    let name_lower = name.to_lowercase();
    let mut q = world.query::<(core::Entity, (&core::Name, &core::Player))>();
    for (entity, (n, _)) in q.iter() {
        if n.0.to_lowercase() == name_lower {
            return Some(entity);
        }
    }
    None
}

fn find_mob_in_room(
    world: &World,
    room_entity: core::Entity,
    target_name: &str,
) -> Option<core::Entity> {
    let target_lower = target_name.to_lowercase();
    let occupants = core::util::entities_in_room(world, room_entity);
    for entity in occupants {
        let is_player = world
            .query_one::<&core::Player>(entity)
            .ok()
            .map(|mut q| q.get().is_some())
            .unwrap_or(false);
        if is_player {
            continue;
        }
        if let Ok(mut q) = world.query_one::<&core::Name>(entity)
            && let Some(n) = q.get()
            && n.0.to_lowercase().contains(&target_lower)
        {
            return Some(entity);
        }
    }
    None
}

pub fn cmd_award(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    let amount: u64 = match args.trim().parse() {
        Ok(n) => n,
        Err(_) => {
            conn.send_line("Usage: @award <xp_amount>");
            return;
        }
    };

    let new_xp = {
        let mut q = match world.query_one::<&mut core::Experience>(entity) {
            Ok(q) => q,
            Err(_) => {
                conn.send_line("You have no experience component.");
                return;
            }
        };
        match q.get() {
            Some(xp) => {
                xp.0 = xp.0.saturating_add(amount);
                xp.0
            }
            None => {
                conn.send_line("You have no experience component.");
                return;
            }
        }
    };

    conn.send_line(&format!(
        "You gain {amount} experience points! (Total: {new_xp})"
    ));

    tracing::warn!(
        target: "audit",
        executor = ?entity,
        amount,
        "Admin XP award executed"
    );

    oxide_server::award_xp(world, entity);

    let level = world
        .query_one::<&core::Level>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or(core::Level(1));
    let xp = world
        .query_one::<&core::Experience>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or(core::Experience(0));
    conn.send_line(&format!("You are now level {} with {} XP.", level.0, xp.0));
}

pub fn cmd_goto(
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
    let arg = args.trim();
    if arg.is_empty() {
        conn.send_line("Usage: goto <room_key_or_player_name>");
        return;
    }
    let target_room = if let Some(target_player) = find_player_by_name(world, arg) {
        if !super::common::can_observer_see_entity(
            world,
            entity,
            conn.access_level(),
            target_player,
        ) {
            None
        } else {
            world
                .query_one::<&core::Position>(target_player)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
        }
    } else {
        oxide_server::preview::active_templates(conn).and_then(|t| t.find_room_by_key(world, arg))
    };

    let Some(dest_room) = target_room else {
        conn.send_line("No such room or player found.");
        return;
    };

    if let Ok(mut q) = world.query_one::<&mut core::Position>(entity)
        && let Some(pos) = q.get()
    {
        pos.room = dest_room;
    }
    conn.send_line("You teleport through space.");
    cmd_look(world, conn, "look", "", _registry);
}

pub fn cmd_at(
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
    let args = args.trim();
    let Some((target, cmd_to_run)) = args.split_once(' ') else {
        conn.send_line("Usage: at <target_room_or_player> <command>");
        return;
    };

    let target_room = if let Some(target_player) = find_player_by_name(world, target) {
        if !super::common::can_observer_see_entity(
            world,
            entity,
            conn.access_level(),
            target_player,
        ) {
            None
        } else {
            world
                .query_one::<&core::Position>(target_player)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
        }
    } else {
        oxide_server::preview::active_templates(conn)
            .and_then(|t| t.find_room_by_key(world, target))
    };

    let Some(dest_room) = target_room else {
        conn.send_line("No such destination found.");
        return;
    };

    let orig_room = {
        let mut q = world.query_one::<&core::Position>(entity).ok();
        q.as_mut().and_then(|q| q.get().map(|p| p.room))
    };

    if let Some(orig) = orig_room {
        if let Ok(mut q) = world.query_one::<&mut core::Position>(entity)
            && let Some(pos) = q.get()
        {
            pos.room = dest_room;
        }
        let Some(dispatch) = oxide_server::get_commands() else {
            conn.send_line("Command dispatch is unavailable.");
            return;
        };
        dispatch.execute(world, conn, cmd_to_run, registry);

        if let Ok(mut q) = world.query_one::<&mut core::Position>(entity)
            && let Some(pos) = q.get()
        {
            pos.room = orig;
        }
    }
}

pub fn cmd_force(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let args = args.trim();
    let Some((target_name, cmd_to_run)) = args.split_once(' ') else {
        conn.send_line("Usage: force <player_or_mob> <command>");
        return;
    };

    let self_access = conn.access_level();
    let executor_entity = conn.entity();

    let target_entity = if let Some(player_ent) = find_player_by_name(world, target_name) {
        Some(player_ent)
    } else {
        let room_entity = executor_entity.and_then(|e| {
            world
                .query_one::<&core::Position>(e)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
        });
        room_entity.and_then(|room| find_mob_in_room(world, room, target_name))
    };

    let Some(target) = target_entity else {
        conn.send_line("No such target found.");
        return;
    };

    // Enforce rank check after resolving target (covers both players AND &Switched mobs).
    if let Err(reason) = executor_entity.map_or_else(
        || {
            core::check_targetable(
                world,
                None,
                self_access,
                false,
                target,
                core::TargetAction::StaffAction,
            )
        },
        |exec| {
            super::common::is_targetable_by(
                world,
                exec,
                self_access,
                target,
                core::TargetAction::StaffAction,
            )
        },
    ) {
        match reason {
            core::TargetDenyReason::NotVisible => conn.send_line("No such target found."),
            _ => conn.send_line("You cannot force someone of equal or higher rank."),
        }
        return;
    }

    struct MockConnection {
        entity: Option<core::Entity>,
        output: Vec<String>,
        access: core::AccessLevel,
    }
    impl Connection for MockConnection {
        fn send(&mut self, text: &str) {
            self.output.push(text.to_string());
        }
        fn send_line(&mut self, text: &str) {
            self.output.push(text.to_string());
        }
        fn send_raw(&mut self, _bytes: &[u8]) {}
        fn id(&self) -> &str {
            "0"
        }
        fn entity(&self) -> Option<core::Entity> {
            self.entity
        }
        fn set_entity(&mut self, entity: core::Entity) {
            self.entity = Some(entity);
        }
        fn disconnect(&mut self) {}
        fn is_disconnected(&self) -> bool {
            false
        }
        fn flags(&self) -> oxide_server::ConnectionFlags {
            oxide_server::ConnectionFlags::new()
        }
        fn set_flags(&mut self, _flags: oxide_server::ConnectionFlags) {}
        fn access_level(&self) -> core::AccessLevel {
            self.access
        }
        fn set_access_level(&mut self, level: core::AccessLevel) {
            self.access = level;
        }
        fn output_sender(&self) -> Option<oxide_server::ClientSender> {
            None
        }
    }

    let target_access = core::effective_access_level(world, target);

    let mut mock_conn = MockConnection {
        entity: Some(target),
        output: Vec::new(),
        access: target_access,
    };

    let Some(dispatch) = oxide_server::get_commands() else {
        conn.send_line("Command dispatch is unavailable.");
        return;
    };
    dispatch.execute(world, &mut mock_conn, cmd_to_run, registry);

    tracing::warn!(
        target: "audit",
        executor = ?executor_entity,
        target = %target_name,
        command = %cmd_to_run,
        "Immortal force executed"
    );

    conn.send_line(&format!("You force {target_name} to: {cmd_to_run}"));
    for line in mock_conn.output {
        conn.send_line(&format!("  [Output] {line}"));
    }
}

pub fn cmd_stat(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let arg = args.trim();
    let entity = if arg.eq_ignore_ascii_case("self") || arg.eq_ignore_ascii_case("me") {
        conn.entity()
    } else if arg.is_empty() || arg.eq_ignore_ascii_case("room") {
        conn.entity().and_then(|e| {
            world
                .query_one::<&core::Position>(e)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
        })
    } else if let Some(player_ent) = find_player_by_name(world, arg) {
        let visible = conn.entity().is_some_and(|obs| {
            super::common::can_observer_see_entity(world, obs, conn.access_level(), player_ent)
        });
        visible.then_some(player_ent)
    } else {
        conn.entity()
            .and_then(|e| {
                world
                    .query_one::<&core::Position>(e)
                    .ok()
                    .and_then(|mut q| q.get().map(|p| p.room))
            })
            .and_then(|room| find_mob_in_room(world, room, arg))
            .filter(|&mob| {
                conn.entity().is_some_and(|obs| {
                    super::common::can_observer_see_entity(world, obs, conn.access_level(), mob)
                })
            })
    };

    let Some(ent) = entity else {
        conn.send_line("Target not found.");
        return;
    };

    conn.send_line(&format!("Entity: {}", ent.id()));

    if let Ok(mut q) = world.query_one::<&core::Name>(ent)
        && let Some(n) = q.get()
    {
        conn.send_line(&format!("  Name: {}", n.0));
    }
    if let Ok(mut q) = world.query_one::<&core::Attributes>(ent)
        && let Some(a) = q.get()
    {
        conn.send_line(&format!(
            "  Attributes: STR:{} DEX:{} INT:{} WIS:{} CON:{} CHA:{}",
            a.strength, a.dexterity, a.intelligence, a.wisdom, a.constitution, a.charisma
        ));
    }
    if let Ok(mut q) = world.query_one::<&core::Health>(ent)
        && let Some(h) = q.get()
    {
        conn.send_line(&format!("  Health: {} / {}", h.current, h.max));
    }
    if let Ok(mut q) = world.query_one::<&core::Level>(ent)
        && let Some(l) = q.get()
    {
        conn.send_line(&format!("  Level: {}", l.0));
    }
    if let Ok(mut q) = world.query_one::<&core::RoomKey>(ent)
        && let Some(rk) = q.get()
    {
        conn.send_line(&format!("  RoomKey: {}", rk.0));
    }
    if let Ok(mut q) = world.query_one::<&core::Position>(ent)
        && let Some(p) = q.get()
    {
        conn.send_line(&format!("  Position Room ID: {}", p.room.id()));
    }
}

pub fn cmd_locate(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let raw = args.trim();
    if raw.is_empty() {
        conn.send_line("Usage: @locate [item|mob|player|room] <query>");
        return;
    }

    let (filter, query) = match raw.split_once(char::is_whitespace) {
        Some((head, rest)) => match head.to_lowercase().as_str() {
            "item" | "items" => ("item", rest.trim().to_lowercase()),
            "mob" | "mobs" | "npc" => ("mob", rest.trim().to_lowercase()),
            "player" | "players" => ("player", rest.trim().to_lowercase()),
            "room" | "rooms" => ("room", rest.trim().to_lowercase()),
            _ => ("all", raw.to_lowercase()),
        },
        None => ("all", raw.to_lowercase()),
    };

    if query.is_empty() {
        conn.send_line("Usage: @locate [item|mob|player|room] <query>");
        return;
    }

    conn.send_line(&format!("Locating ({filter}) matching '{query}':"));
    let mut found = false;

    if filter == "all" || filter == "item" {
        let mut q = world.query::<(core::Entity, (&core::Item, &core::Name))>();
        for (entity, (item, name)) in q.iter() {
            if item.template_id.to_lowercase() == query || name.0.to_lowercase().contains(&query) {
                found = true;
                let mut holder_info = "Unknown location".to_string();

                for (inv, owner_name) in world.query::<(&core::Inventory, &core::Name)>().iter() {
                    if inv.0.contains(&entity) {
                        holder_info = format!("In inventory of {}", owner_name.0);
                    }
                }
                for (eq, owner_name) in world.query::<(&core::Equipment, &core::Name)>().iter() {
                    if eq.slots.iter().any(|(_, item_ent)| *item_ent == entity) {
                        holder_info = format!("Equipped on {}", owner_name.0);
                    }
                }
                for (floor, room, room_key) in world
                    .query::<(&core::FloorItems, &core::Room, &core::RoomKey)>()
                    .iter()
                {
                    if floor.0.contains(&entity) {
                        holder_info = format!("On floor of '{}' ({})", room.name, room_key.0);
                    }
                }
                for (cont, cont_name) in world
                    .query::<(&core::components::ItemContainer, &core::Name)>()
                    .iter()
                {
                    if cont.contents.contains(&entity) {
                        holder_info = format!("Inside container '{}'", cont_name.0);
                    }
                }

                conn.send_line(&format!(
                    "  [Item] {} ({}, ID: {}) — {}",
                    name.0,
                    item.template_id,
                    entity.id(),
                    holder_info
                ));
            }
        }
    }

    if filter == "all" || filter == "mob" {
        for (entity, (npc, name, pos)) in world
            .query::<(core::Entity, (&core::Npc, &core::Name, &core::Position))>()
            .iter()
        {
            if npc.template_id.to_lowercase() == query || name.0.to_lowercase().contains(&query) {
                found = true;
                let room_info = world
                    .query_one::<(&core::Room, &core::RoomKey)>(pos.room)
                    .ok()
                    .and_then(|mut q| q.get().map(|(r, rk)| format!("'{}' ({})", r.name, rk.0)))
                    .unwrap_or_else(|| "Unknown room".to_string());
                conn.send_line(&format!(
                    "  [Mob] {} ({}, ID: {}) — in {room_info}",
                    name.0,
                    npc.template_id,
                    entity.id()
                ));
            }
        }
    }

    if filter == "all" || filter == "player" {
        let observer = conn.entity();
        let observer_access = conn.access_level();
        for (entity, (_, name, pos)) in world
            .query::<(core::Entity, (&core::Player, &core::Name, &core::Position))>()
            .iter()
        {
            if name.0.to_lowercase().contains(&query) {
                if let Some(obs) = observer
                    && !super::common::can_observer_see_entity(world, obs, observer_access, entity)
                {
                    continue;
                }
                found = true;
                let room_info = world
                    .query_one::<(&core::Room, &core::RoomKey)>(pos.room)
                    .ok()
                    .and_then(|mut q| q.get().map(|(r, rk)| format!("'{}' ({})", r.name, rk.0)))
                    .unwrap_or_else(|| "Unknown room".to_string());
                conn.send_line(&format!(
                    "  [Player] {} (ID: {}) — in {room_info}",
                    name.0,
                    entity.id()
                ));
            }
        }
    }

    if filter == "all" || filter == "room" {
        for (entity, (room, room_key)) in world
            .query::<(core::Entity, (&core::Room, &core::RoomKey))>()
            .iter()
        {
            if room_key.0.to_lowercase().contains(&query)
                || room.name.to_lowercase().contains(&query)
            {
                found = true;
                conn.send_line(&format!(
                    "  [Room] {} ({}, ID: {})",
                    room.name,
                    room_key.0,
                    entity.id()
                ));
            }
        }
    }

    if !found {
        conn.send_line("  No matches found.");
    }
}

pub fn cmd_starter(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.is_empty() {
        conn.send_line("Usage: @starter <player|self> [class_id]");
        return;
    }
    let Some(executor) = conn.entity() else {
        return;
    };
    let target = if parts[0].eq_ignore_ascii_case("self") {
        executor
    } else {
        match find_player_by_name(world, parts[0]) {
            Some(p) => p,
            None => {
                conn.send_line(&format!("Player '{}' not found online.", parts[0]));
                return;
            }
        }
    };
    let class_id = match parts.get(1) {
        Some(c) => (*c).to_string(),
        None => match world
            .query_one::<&core::Class>(target)
            .ok()
            .and_then(|mut q| q.get().map(|c| c.0.clone()))
        {
            Some(c) => c,
            None => {
                conn.send_line("Target has no class component. Specify a class_id.");
                return;
            }
        },
    };
    let Some(templates) = oxide_server::preview::active_templates(conn) else {
        conn.send_line("Templates unavailable.");
        return;
    };
    match core::spawn_class_starting_items(world, target, &class_id, &templates) {
        Ok(items) => {
            tracing::warn!(
                target: "audit",
                executor = ?executor,
                target = ?target,
                class_id = %class_id,
                count = items.len(),
                "Granted starter equipment"
            );
            let target_name = core::get_name(world, target)
                .map(|n| n.0)
                .unwrap_or_else(|| "player".to_string());
            if items.is_empty() {
                conn.send_line(&format!(
                    "Class '{class_id}' has no starter items to grant."
                ));
            } else {
                let list = items.join(", ");
                if target == executor {
                    conn.send_line(&format!("Granted starter equipment ({class_id}): {list}."));
                } else {
                    conn.send_line(&format!(
                        "Granted starter equipment ({class_id}) to {target_name}: {list}."
                    ));
                    super::common::send_to_online_player(
                        registry,
                        target,
                        &format!("You have been granted starter equipment: {list}."),
                    );
                }
            }
        }
        Err(e) => conn.send_line(&format!("Error: {e}")),
    }
}

pub fn cmd_slay(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let query = args.trim();
    if query.is_empty() {
        conn.send_line("Usage: slay <mob_or_player>");
        return;
    }
    let Some(executor) = conn.entity() else {
        return;
    };
    let Some(room) = core::get_pos_room(world, executor) else {
        conn.send_line("You are nowhere.");
        return;
    };

    let observer_access = conn.access_level();
    let candidates: Vec<(String, core::Entity)> = world
        .query::<(core::Entity, (&core::Name, &core::Position, &core::Health))>()
        .iter()
        .filter(|(e, (_, pos, _))| {
            pos.room == room
                && *e != executor
                && super::common::can_observer_see_entity(world, executor, observer_access, *e)
        })
        .map(|(e, (n, _, _))| (n.0.to_lowercase(), e))
        .collect();
    let target = match core::trie::trie_match(query, candidates) {
        core::trie::TrieMatch::One(e) => Some(e),
        core::trie::TrieMatch::Many(es) => es.into_iter().next(),
        core::trie::TrieMatch::None => None,
    };
    let Some(target) = target else {
        conn.send_line("They aren't here.");
        return;
    };

    if world
        .query_one::<&core::Switched>(target)
        .is_ok_and(|mut q| q.get().is_some())
    {
        conn.send_line("That creature is currently possessed by staff. Use 'return' first.");
        return;
    }

    let is_player = world
        .query_one::<&core::Player>(target)
        .is_ok_and(|mut q| q.get().is_some());
    if is_player {
        let target_access = core::effective_access_level(world, target);
        if target_access >= conn.access_level() {
            conn.send_line("You cannot slay staff of equal or higher rank.");
            return;
        }
    }

    let target_name = core::get_name(world, target)
        .map(|n| n.0)
        .unwrap_or_else(|| "them".to_string());
    let cur_hp = world
        .query_one::<&core::Health>(target)
        .ok()
        .and_then(|mut q| q.get().map(|h| h.current))
        .unwrap_or(1);
    let lethal = cur_hp.max(1).saturating_add(100);
    let _ = core::systems::combat::apply_damage(
        world,
        executor,
        target,
        lethal,
        core::DamageType::True,
    );
    tracing::warn!(
        target: "audit",
        executor = ?executor,
        slain = %target_name,
        "Immortal slay executed"
    );
    conn.send_line(&format!("You slay {target_name} in cold blood!"));
    if is_player {
        super::common::send_to_online_player(
            registry,
            target,
            "A bolt of divine wrath strikes you down!",
        );
    }
    registry.broadcast_to_room_except(
        world,
        room,
        &format!("{target_name} collapses, struck down by divine wrath!\r\n"),
        &[executor, target],
    );
}

fn despawn_item_recursive(world: &mut World, item: core::Entity, depth: usize) {
    if depth > 16 {
        let _ = world.despawn(item);
        return;
    }
    let contents: Vec<core::Entity> = world
        .query_one::<&core::components::ItemContainer>(item)
        .ok()
        .and_then(|mut q| q.get().map(|c| c.contents.clone()))
        .unwrap_or_default();
    for child in contents {
        despawn_item_recursive(world, child, depth + 1);
    }
    let _ = world.despawn(item);
}

fn despawn_npc_safely(world: &mut World, npc: core::Entity) -> bool {
    if world.has::<core::Switched>(npc) {
        return false;
    }
    core::systems::combat::handle_combatant_down(world, npc);
    let carried: Vec<core::Entity> = world
        .query_one::<&core::Inventory>(npc)
        .ok()
        .and_then(|mut q| q.get().map(|inv| inv.0.clone()))
        .unwrap_or_default();
    let equipped: Vec<core::Entity> = world
        .query_one::<&core::Equipment>(npc)
        .ok()
        .and_then(|mut q| q.get().map(|eq| eq.slots.iter().map(|(_, e)| *e).collect()))
        .unwrap_or_default();
    for item_e in carried.into_iter().chain(equipped) {
        despawn_item_recursive(world, item_e, 0);
    }
    world.despawn(npc).is_ok()
}

pub fn cmd_purge(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let Some(executor) = conn.entity() else {
        return;
    };
    let Some(room) = core::get_pos_room(world, executor) else {
        conn.send_line("You are nowhere.");
        return;
    };
    let query = args.trim();
    let purge_all = query.is_empty() || query.eq_ignore_ascii_case("all");

    let mut mob_count = 0usize;
    let mut item_count = 0usize;
    let mut corpse_count = 0usize;
    let mut skipped_possessed = 0usize;
    let mut skipped_scenery = 0usize;

    if purge_all {
        let mobs: Vec<core::Entity> = world
            .query::<(core::Entity, (&core::Npc, &core::Position))>()
            .iter()
            .filter(|(_, (_, pos))| pos.room == room)
            .map(|(e, _)| e)
            .collect();
        for m in mobs {
            if world
                .query_one::<&core::Switched>(m)
                .is_ok_and(|mut q| q.get().is_some())
            {
                skipped_possessed += 1;
                continue;
            }
            if despawn_npc_safely(world, m) {
                mob_count += 1;
            } else {
                skipped_possessed += 1;
            }
        }
        let corpses: Vec<core::Entity> = world
            .query::<(core::Entity, (&core::Corpse, &core::Position))>()
            .iter()
            .filter(|(_, (_, pos))| pos.room == room)
            .map(|(e, _)| e)
            .collect();
        for c in corpses {
            if world.despawn(c).is_ok() {
                corpse_count += 1;
            }
        }
        let floor_items: Vec<core::Entity> = world
            .query_one::<&core::FloorItems>(room)
            .ok()
            .and_then(|mut q| q.get().map(|f| f.0.clone()))
            .unwrap_or_default();
        let mut kept_items = Vec::new();
        for it in floor_items {
            let is_scenery = world
                .query_one::<&core::components::ItemFlags>(it)
                .ok()
                .and_then(|mut q| q.get().map(|f| f.fixed || f.is_unlisted()))
                .unwrap_or(false);
            if is_scenery {
                skipped_scenery += 1;
                kept_items.push(it);
                continue;
            }
            if world.despawn(it).is_ok() {
                item_count += 1;
            }
        }
        if let Ok(mut q) = world.query_one::<&mut core::FloorItems>(room)
            && let Some(floor) = q.get()
        {
            floor.0 = kept_items;
        }
    } else {
        let mut mob_candidates = Vec::new();
        for (e, (_, name, pos)) in world
            .query::<(core::Entity, (&core::Npc, &core::Name, &core::Position))>()
            .iter()
        {
            if pos.room == room {
                mob_candidates.push((name.0.to_lowercase(), e));
            }
        }
        let matched_mobs: Vec<core::Entity> = match core::trie::trie_match(query, mob_candidates) {
            core::trie::TrieMatch::One(e) => vec![e],
            core::trie::TrieMatch::Many(es) => es,
            core::trie::TrieMatch::None => Vec::new(),
        };
        for m in matched_mobs {
            if world.has::<core::Switched>(m) {
                skipped_possessed += 1;
                continue;
            }
            if despawn_npc_safely(world, m) {
                mob_count += 1;
            }
        }

        let corpse_candidates: Vec<(String, core::Entity)> = world
            .query::<(core::Entity, (&core::Corpse, &core::Name, &core::Position))>()
            .iter()
            .filter(|(_, (_, _, pos))| pos.room == room)
            .map(|(e, (_, name, _))| (name.0.to_lowercase(), e))
            .collect();
        let matched_corpses: Vec<core::Entity> =
            match core::trie::trie_match(query, corpse_candidates) {
                core::trie::TrieMatch::One(e) => vec![e],
                core::trie::TrieMatch::Many(es) => es,
                core::trie::TrieMatch::None => Vec::new(),
            };
        for c in matched_corpses {
            if world.despawn(c).is_ok() {
                corpse_count += 1;
            }
        }

        let item_candidates: Vec<(String, core::Entity)> = world
            .query_one::<&core::FloorItems>(room)
            .ok()
            .and_then(|mut q| {
                q.get().map(|f| {
                    f.0.iter()
                        .filter_map(|&e| core::get_entity_name(world, e).map(|n| (n, e)))
                        .collect()
                })
            })
            .unwrap_or_default();
        let matched_items: Vec<core::Entity> = match core::trie::trie_match(query, item_candidates)
        {
            core::trie::TrieMatch::One(e) => vec![e],
            core::trie::TrieMatch::Many(es) => es,
            core::trie::TrieMatch::None => Vec::new(),
        };
        if !matched_items.is_empty() {
            if let Ok(mut q) = world.query_one::<&mut core::FloorItems>(room)
                && let Some(floor) = q.get()
            {
                floor.0.retain(|e| !matched_items.contains(e));
            }
            for it in matched_items {
                if world.despawn(it).is_ok() {
                    item_count += 1;
                }
            }
        }
    }

    if mob_count == 0
        && item_count == 0
        && corpse_count == 0
        && skipped_possessed == 0
        && skipped_scenery == 0
    {
        conn.send_line("Nothing matched to purge.");
        return;
    }
    tracing::warn!(
        target: "audit",
        executor = ?executor,
        mobs = mob_count,
        corpses = corpse_count,
        items = item_count,
        "Immortal purge executed"
    );
    let mut msg = format!(
        "Purged {mob_count} mob(s), {corpse_count} corpse(s), and {item_count} floor item(s)."
    );
    if skipped_possessed > 0 {
        msg.push_str(&format!(" ({skipped_possessed} possessed mob(s) skipped.)"));
    }
    if skipped_scenery > 0 {
        msg.push_str(&format!(" ({skipped_scenery} scenery item(s) preserved.)"));
    }
    conn.send_line(&msg);
}

pub fn cmd_gecho(
    _world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let msg = args.trim();
    if msg.is_empty() {
        conn.send_line("Usage: gecho <message>");
        return;
    }
    tracing::warn!(target: "audit", executor = ?conn.entity(), "gecho run: {msg}");
    let bytes = format!("{msg}\r\n").into_bytes();
    for entity in registry.connected_entities() {
        if let Some(tx) = registry.sender(entity) {
            let _ = tx.send(bytes.clone());
        }
    }
}

pub fn cmd_immtalk(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let msg = args.trim();
    if msg.is_empty() {
        conn.send_line("Usage: immtalk <message>");
        return;
    }

    let sender_name = conn
        .entity()
        .map(|e| core::resolve_original_entity(world, e))
        .and_then(|e| {
            world
                .query_one::<&core::Name>(e)
                .ok()
                .and_then(|mut q| q.get().map(|n| n.0.clone()))
        })
        .unwrap_or_else(|| "Someone".to_string());

    let formatted = format!("[Staff Channel] {sender_name}: {msg}\r\n").into_bytes();

    for entity in registry.connected_entities() {
        let has_staff_access =
            core::effective_access_level(world, entity) >= core::AccessLevel::Builder;
        if has_staff_access && let Some(tx) = registry.sender(entity) {
            let _ = tx.send(formatted.clone());
        }
    }
}

pub fn cmd_wizwho(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    registry: &ConnectionRegistry,
) {
    conn.send_line("Staff Online:");
    let observer = conn.entity();
    let observer_access = conn.access_level();
    let mut staff = Vec::new();
    for entity in registry.connected_entities() {
        let access = core::effective_access_level(world, entity);
        if access >= core::AccessLevel::Builder {
            let orig = core::resolve_original_entity(world, entity);
            if let Some(obs) = observer
                && obs != orig
                && !super::common::can_observer_see_entity(world, obs, observer_access, orig)
            {
                continue;
            }
            let name = world
                .query_one::<&core::Name>(orig)
                .ok()
                .and_then(|mut q| q.get().map(|n| n.0.clone()))
                .unwrap_or_else(|| format!("Entity {}", orig.id()));
            staff.push((name, access));
        }
    }
    staff.sort_by_key(|s| s.1);
    staff.reverse();

    for (name, access) in staff {
        conn.send_line(&format!("  [{:?}] {}", access, name));
    }
}

fn wizin_rank_label(level: u8) -> (&'static str, &'static str) {
    match level {
        0 => ("Visible", "visible to everyone"),
        1 => ("Builder", "hidden from players"),
        2 => ("Immortal", "hidden from players and Builders"),
        3 => ("God", "hidden from players and staff below God"),
        _ => (
            "Admin",
            "hidden from everyone except Admins with holylight enabled",
        ),
    }
}

pub fn cmd_wizin(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => core::resolve_original_entity(world, e),
        None => return,
    };
    let self_access = conn.access_level();
    let current_level = world
        .query_one::<&core::Wizin>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|w| w.0))
        .unwrap_or(0);

    let arg = args.trim().to_lowercase();
    if arg == "status" {
        let (rank, desc) = wizin_rank_label(current_level);
        conn.send_line(&format!("Wizin level: {current_level} ({rank}) — {desc}."));
        conn.send_line(&format!(
            "Levels: 0=visible, 1=Builder, 2=Immortal, 3=God, 4=Admin (max: {}).",
            self_access as u8
        ));
        return;
    }

    let target_wizin = if arg.is_empty() {
        if current_level > 0 {
            0
        } else {
            self_access as u8
        }
    } else {
        let parsed = match arg.as_str() {
            "off" | "visible" | "player" | "0" => Some(0u8),
            "builder" | "1" => Some(1u8),
            "immortal" | "imm" | "2" => Some(2u8),
            "god" | "3" => Some(3u8),
            "admin" | "4" => Some(4u8),
            _ => arg.parse::<u8>().ok(),
        };
        match parsed {
            Some(n) if n <= self_access as u8 => n,
            Some(_) => {
                conn.send_line(&format!(
                    "You cannot wizin higher than your rank level ({}).",
                    self_access as u8
                ));
                return;
            }
            None => {
                conn.send_line("Usage: wizin [0-4|off|builder|immortal|god|admin|status]");
                return;
            }
        }
    };

    if target_wizin == 0 {
        let _ = world.remove_one::<core::Wizin>(entity);
        conn.send_line("You are now visible to all.");
    } else {
        let _ = world.insert(entity, (core::Wizin(target_wizin),));
        let (rank, desc) = wizin_rank_label(target_wizin);
        conn.send_line(&format!(
            "You are now wizin at level {target_wizin} ({rank}) — {desc}."
        ));
    }
}

pub fn cmd_holylight(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => core::resolve_original_entity(world, e),
        None => return,
    };

    let has_holy = world
        .query_one::<&core::HolyLight>(entity)
        .is_ok_and(|mut q| q.get().is_some());
    if has_holy {
        let _ = world.remove_one::<core::HolyLight>(entity);
        conn.send_line("Holy light disabled.");
    } else {
        let _ = world.insert(entity, (core::HolyLight,));
        conn.send_line("Holy light enabled.");
    }
}

pub fn cmd_teleport(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let args = args.trim();
    let Some((target_name, dest_name)) = args.split_once(' ') else {
        conn.send_line("Usage: @teleport <target_player> <dest_room_key_or_player>");
        return;
    };

    let Some(target) = find_player_by_name(world, target_name) else {
        conn.send_line("Target player not found.");
        return;
    };
    if let Some(executor) = conn.entity() {
        let has_hl = super::common::has_holy_light(world, executor, conn.access_level());
        match core::check_targetable(
            world,
            Some(executor),
            conn.access_level(),
            has_hl,
            target,
            core::TargetAction::StaffAction,
        ) {
            Ok(()) => {}
            Err(core::TargetDenyReason::NotVisible) => {
                conn.send_line("Target player not found.");
                return;
            }
            Err(_) => {
                conn.send_line("You cannot teleport staff of equal or higher rank.");
                return;
            }
        }
    }

    let dest_room = if let Some(dest_player) = find_player_by_name(world, dest_name) {
        let visible = conn.entity().is_some_and(|obs| {
            super::common::can_observer_see_entity(world, obs, conn.access_level(), dest_player)
        });
        if visible {
            world
                .query_one::<&core::Position>(dest_player)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
        } else {
            None
        }
    } else {
        oxide_server::preview::active_templates(conn)
            .and_then(|t| t.find_room_by_key(world, dest_name))
    };

    let Some(dest) = dest_room else {
        conn.send_line("Destination not found.");
        return;
    };

    core::systems::combat::handle_combatant_down(world, target);
    if let Ok(mut q) = world.query_one::<&mut core::Position>(target)
        && let Some(pos) = q.get()
    {
        pos.room = dest;
    }
    let _ = world.insert(target, (core::Dirty,));
    tracing::warn!(
        target: "audit",
        executor = ?conn.entity(),
        target = %target_name,
        dest = %dest_name,
        "Immortal teleport executed"
    );
    conn.send_line(&format!("You teleported {target_name}."));
}

pub fn cmd_switch(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    if conn.is_in_preview() {
        conn.send_line("Exit Builder Preview mode before switching into a mob.");
        return;
    }
    let player_ent = match conn.entity() {
        Some(e) => e,
        None => return,
    };
    if world
        .query_one::<&core::Switched>(player_ent)
        .is_ok_and(|mut q| q.get().is_some())
    {
        conn.send_line("You are already possessing a mob. Use 'return' first.");
        return;
    }
    let arg = args.trim();
    if arg.is_empty() {
        conn.send_line("Usage: switch <mob_name>");
        return;
    }

    let room_entity = match world
        .query_one::<&core::Position>(player_ent)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))
    {
        Some(r) => r,
        None => {
            conn.send_line("You have no room position.");
            return;
        }
    };

    let target_mob = find_mob_in_room(world, room_entity, arg);
    let Some(mob) = target_mob else {
        conn.send_line("No such mob in this room.");
        return;
    };

    if world
        .query_one::<&core::Switched>(mob)
        .is_ok_and(|mut q| q.get().is_some())
    {
        conn.send_line("That creature is already being possessed.");
        return;
    }

    if !world.has::<core::Inventory>(mob) {
        let _ = world.insert(mob, (core::Inventory::new(),));
    }

    let mob_name = core::get_name(world, mob)
        .map(|n| n.0)
        .unwrap_or_else(|| "the creature".to_string());

    let _ = world.insert(
        mob,
        (core::Switched {
            original_entity: player_ent,
        },),
    );
    conn.set_entity(mob);
    conn.request_switch_action(oxide_server::SwitchAction::TransferRegistry {
        from: player_ent,
        to: mob,
    });
    tracing::info!(
        target: "audit",
        executor = ?player_ent,
        mob = %mob_name,
        mob_entity = ?mob,
        "God switched into mob"
    );
    conn.send_line(&format!("You possess the body of {mob_name}."));
    cmd_look(world, conn, "look", "", _registry);
}

pub fn cmd_return(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    _registry: &ConnectionRegistry,
) {
    let current_ent = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    let original = world
        .query_one::<&core::Switched>(current_ent)
        .ok()
        .and_then(|mut q| q.get().map(|s| s.original_entity));

    let Some(orig) = original else {
        conn.send_line("You are not switched.");
        return;
    };

    let mob_name = core::get_name(world, current_ent)
        .map(|n| n.0)
        .unwrap_or_else(|| "the creature".to_string());

    let _ = world.remove_one::<core::Switched>(current_ent);
    conn.set_entity(orig);
    conn.request_switch_action(oxide_server::SwitchAction::TransferRegistry {
        from: current_ent,
        to: orig,
    });
    tracing::info!(
        target: "audit",
        executor = ?orig,
        mob = %mob_name,
        mob_entity = ?current_ent,
        "God returned from mob"
    );
    conn.send_line(&format!(
        "You release control of {mob_name} and return to your original form."
    ));
    cmd_look(world, conn, "look", "", _registry);
}

pub fn cmd_preview(
    _world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let sub = args.trim().to_lowercase();
    match sub.as_str() {
        "enter" => {
            if conn.is_in_preview() {
                conn.send_line("You are already in the Builder Preview World.");
                return;
            }
            if active_content_dir().is_none() {
                conn.send_line("Preview mode requires a configured content directory.");
                return;
            }
            conn.request_preview_action(oxide_server::PreviewAction::Enter);
        }
        "exit" => {
            if !conn.is_in_preview() {
                conn.send_line("You are not currently in Builder Preview mode.");
                return;
            }
            conn.request_preview_action(oxide_server::PreviewAction::Exit);
        }
        "reload" => {
            if !conn.is_in_preview() {
                conn.send_line("You must be in Builder Preview mode to reload ('@preview enter').");
                return;
            }
            conn.request_preview_action(oxide_server::PreviewAction::Reload);
        }
        "status" => {
            let mode = if conn.is_in_preview() {
                "PREVIEW (isolated from live world and players)"
            } else {
                "LIVE"
            };
            conn.send_line(&format!("Builder mode: {mode}"));
            if let Some(rev) = oxide_server::preview::preview_revision() {
                conn.send_line(&format!("PreviewWorld loaded revision: {rev}"));
            }
            if let Some(dir) = active_content_dir() {
                let st = oxide_server::api::staging::staging_status_public(&dir);
                let dirty = st["dirty"].as_bool().unwrap_or(false);
                let rev = st["revision"].as_u64().unwrap_or(0);
                let added = st["added"].as_array().map_or(0, Vec::len);
                let modified = st["modified"].as_array().map_or(0, Vec::len);
                let deleted = st["deleted"].as_array().map_or(0, Vec::len);
                let class = st["classification"].as_str().unwrap_or("none");
                let pending_restart = st["pending_restart"].as_bool().unwrap_or(false);
                conn.send_line(&format!(
                    "Staging status: rev={rev}, dirty={dirty}, classification={class} (+{added}/~{modified}/-{deleted}), pending_restart={pending_restart}"
                ));
            } else {
                conn.send_line("Staging status: unavailable (no content path configured).");
            }
        }
        _ => {
            conn.send_line("Usage: @preview <enter|exit|reload|status>");
        }
    }
}

pub fn cmd_desc(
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
    let room_entity = match world
        .query_one::<&core::Position>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))
    {
        Some(r) => r,
        None => {
            conn.send_line("You have no room position.");
            return;
        }
    };

    let raw_args = args.trim();
    let (sub, rest) = match raw_args.split_once(char::is_whitespace) {
        Some((s, r)) => (s.to_lowercase(), r.trim()),
        None => (raw_args.to_lowercase(), ""),
    };

    if raw_args.is_empty() || sub == "show" {
        let current = core::get_room_desc(world, room_entity).unwrap_or_default();
        if current.trim().is_empty() {
            conn.send_line("(This room has no description.)");
        } else {
            super::common::send_to_conn(conn, &current);
        }
        return;
    }

    if sub == "raw" {
        let current = core::get_room_desc(world, room_entity).unwrap_or_default();
        if current.is_empty() {
            conn.send_line("(This room has no description.)");
        } else {
            conn.send_line("--- Raw Room Description ---");
            for (i, line) in current.lines().enumerate() {
                conn.send_line(&format!("{:>3}: {line}", i + 1));
            }
            conn.send_line("----------------------------");
        }
        return;
    }

    if sub == "edit" {
        if !require_preview_for_olc(conn) {
            return;
        }
        let current = core::get_room_desc(world, room_entity).unwrap_or_default();
        let room_key = world
            .query_one::<&core::RoomKey>(room_entity)
            .ok()
            .and_then(|mut q| q.get().map(|k| k.0.clone()));
        let title = room_key
            .as_deref()
            .map(|k| format!("Room description ({k})"))
            .unwrap_or_else(|| "Room description".to_string());
        conn.request_editor(oxide_server::LineEditorSession::new(
            title,
            &current,
            oxide_server::EditorTarget::RoomDescription {
                room_entity,
                room_key,
            },
            conn.is_in_preview(),
        ));
        return;
    }

    let desc = if sub == "set" {
        if rest.is_empty() {
            conn.send_line("Usage: @desc set <room description>");
            return;
        }
        rest
    } else {
        raw_args
    };

    if !require_preview_for_olc(conn) {
        return;
    }

    if let Ok(mut q) = world.query_one::<&mut core::Room>(room_entity)
        && let Some(room) = q.get()
    {
        room.description = desc.to_string();
    }

    let room_key_str = world
        .query_one::<&core::RoomKey>(room_entity)
        .ok()
        .and_then(|mut q| q.get().map(|k| k.0.clone()));
    if let Some(ref key_str) = room_key_str
        && let Some((area_id, room_id)) = key_str.split_once(':')
    {
        let area_id = area_id.to_string();
        let room_id = room_id.to_string();
        let desc_clone = desc.to_string();
        let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
            if let Some(area) = reg.areas.get_mut(&area_id)
                && let Some(room) = area.rooms.get_mut(&room_id)
            {
                room.description = desc_clone;
            }
        });
        stage_room_by_key(conn, key_str);
    }

    conn.send_line("Room description updated.");
}

fn is_valid_content_slug(s: &str, allow_dots: bool) -> bool {
    if s.is_empty() || s.len() > 64 {
        return false;
    }
    if allow_dots {
        s.split('.').all(|seg| {
            !seg.is_empty()
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
    } else {
        s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }
}

pub fn cmd_dig(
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

    let args = args.trim();
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.len() < 3 {
        conn.send_line("Usage: @dig <direction> <room_id> <room_name>");
        return;
    }

    let dir_str = parts[0];
    let room_id = parts[1];
    let room_name = parts[2..].join(" ");
    if !is_valid_content_slug(room_id, false) {
        conn.send_line(
            "Invalid room ID. Use only letters, numbers, underscores, and hyphens (max 64 chars).",
        );
        return;
    }

    let direction = match core::Direction::try_from(dir_str) {
        Some(d) => d,
        None => {
            conn.send_line(&format!("Invalid direction: {dir_str}"));
            return;
        }
    };

    let current_room = match world
        .query_one::<&core::Position>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))
    {
        Some(r) => r,
        None => return,
    };

    if core::is_void_room(world, current_room) {
        conn.send_line(void_guard_message());
        return;
    }
    if !require_preview_for_olc(conn) {
        return;
    }

    let current_area_id = match world
        .query_one::<&core::RoomKey>(current_room)
        .ok()
        .and_then(|mut q| {
            q.get().map(|key| {
                key.0
                    .split_once(':')
                    .map(|(area, _)| area.to_string())
                    .unwrap_or_else(|| "starting_vale".to_string())
            })
        }) {
        Some(area) => area,
        None => {
            conn.send_line("Current room has no room key.");
            return;
        }
    };

    let new_room_key = format!("{current_area_id}:{room_id}");

    let new_room = world.spawn((
        core::Room::new(&room_name, "A newly dug room."),
        core::RoomFlags::default(),
        core::RoomKey(new_room_key.clone()),
        core::ScriptParams::default(),
        core::RoomTags::new(Vec::new()),
    ));
    let _ = world.insert(new_room, (core::Position::new(new_room),));

    let opposite_dir = direction.opposite();

    let mut current_exits = world
        .query_one::<&mut core::RoomExits>(current_room)
        .ok()
        .and_then(|mut q| q.get().map(|e| e.0.clone()))
        .unwrap_or_default();
    current_exits.retain(|e| e.direction != direction);
    current_exits.push(core::Exit::new(direction, new_room));
    current_exits.sort_by_key(|e| e.direction as u8);
    let _ = world.insert(current_room, (core::RoomExits(current_exits),));

    let new_exits = vec![core::Exit::new(opposite_dir, current_room)];
    let _ = world.insert(new_room, (core::RoomExits(new_exits),));

    let current_room_key = match world.query_one::<&core::RoomKey>(current_room) {
        Ok(mut q) => q.get().map(|k| k.0.clone()).unwrap_or_default(),
        Err(_) => String::new(),
    };

    if !current_room_key.is_empty() {
        let current_area_id_clone = current_area_id.clone();
        let current_room_id = current_room_key
            .split_once(':')
            .map(|(_, r)| r.to_string())
            .unwrap_or_default();
        let new_room_id = room_id.to_string();
        let room_name_clone = room_name.clone();
        let opposite_dir_str = opposite_dir.long_name().to_string();
        let dir_long_str = direction.long_name().to_string();
        let new_room_key_clone = new_room_key.clone();
        let current_room_key_clone = current_room_key.clone();

        let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
            if let Some(area) = reg.areas.get_mut(&current_area_id_clone) {
                let mut exits = std::collections::HashMap::new();
                exits.insert(
                    opposite_dir_str,
                    core::templates::ExitTemplate::Simple(current_room_key_clone),
                );

                let new_room_template = core::templates::RoomTemplate {
                    id: new_room_id.clone(),
                    area: current_area_id_clone.clone(),
                    name: room_name_clone,
                    description: "A newly dug room.".to_string(),
                    exits,
                    portals: Vec::new(),
                    flags: Vec::new(),
                    content: core::templates::RoomContent {
                        mobs: Vec::new(),
                        items: Vec::new(),
                    },
                    allow_revive: false,
                    no_weather: false,
                    exclude_weather: Vec::new(),
                    additional_weather: std::collections::HashMap::new(),
                    z: None,
                    sector: None,
                    script: None,
                    params: std::collections::HashMap::new(),
                };
                area.rooms.insert(new_room_id, new_room_template);

                if let Some(current_room_template) = area.rooms.get_mut(&current_room_id) {
                    current_room_template.exits.insert(
                        dir_long_str,
                        core::templates::ExitTemplate::Simple(new_room_key_clone),
                    );
                }
            }
        });
        // Stage the newly created room first so the exit reference from current_room validates.
        stage_room_by_key(conn, &new_room_key);
        stage_room_by_key(conn, &current_room_key);
    }

    conn.send_line(&format!(
        "You dig {dir_str} and create room '{}' ({})",
        room_name, new_room_key
    ));
}

pub fn cmd_link(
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
    let args = args.trim();
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.len() < 2 {
        conn.send_line("Usage: @link <direction> <target_room_key>");
        return;
    }

    let dir_str = parts[0];
    let dest_name = parts[1];

    let direction = match core::Direction::try_from(dir_str) {
        Some(d) => d,
        None => {
            conn.send_line(&format!("Invalid direction: {dir_str}"));
            return;
        }
    };

    let current_room = match world
        .query_one::<&core::Position>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))
    {
        Some(r) => r,
        None => return,
    };

    if core::is_void_room(world, current_room) || dest_name == core::VOID_ROOM_KEY {
        conn.send_line(void_guard_message());
        return;
    }
    if !require_preview_for_olc(conn) {
        return;
    }

    let target_room = oxide_server::preview::active_templates(conn)
        .and_then(|t| t.find_room_by_key(world, dest_name));
    let Some(dest) = target_room else {
        conn.send_line("Target room not found.");
        return;
    };

    let mut current_exits = world
        .query_one::<&mut core::RoomExits>(current_room)
        .ok()
        .and_then(|mut q| q.get().map(|e| e.0.clone()))
        .unwrap_or_default();
    current_exits.retain(|e| e.direction != direction);
    current_exits.push(core::Exit::new(direction, dest));
    current_exits.sort_by_key(|e| e.direction as u8);
    let _ = world.insert(current_room, (core::RoomExits(current_exits),));

    let current_room_key = match world.query_one::<&core::RoomKey>(current_room) {
        Ok(mut q) => q.get().map(|k| k.0.clone()).unwrap_or_default(),
        Err(_) => String::new(),
    };

    if !current_room_key.is_empty() {
        let (current_area_id, current_room_id) = current_room_key
            .split_once(':')
            .map(|(a, r)| (a.to_string(), r.to_string()))
            .unwrap_or_default();
        let dest_name_clone = dest_name.to_string();
        let dir_long_str = direction.long_name().to_string();

        let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
            if let Some(area) = reg.areas.get_mut(&current_area_id)
                && let Some(current_room_template) = area.rooms.get_mut(&current_room_id)
            {
                current_room_template.exits.insert(
                    dir_long_str,
                    core::templates::ExitTemplate::Simple(dest_name_clone),
                );
            }
        });
        stage_room_by_key(conn, &current_room_key);
    }

    conn.send_line(&format!(
        "Exit link in direction '{}' connected to '{}'.",
        dir_str, dest_name
    ));
}

pub fn cmd_unlink(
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
    let args = args.trim();
    if args.is_empty() {
        conn.send_line("Usage: @unlink <direction>");
        return;
    }

    let direction = match core::Direction::try_from(args) {
        Some(d) => d,
        None => {
            conn.send_line(&format!("Invalid direction: {args}"));
            return;
        }
    };

    let current_room = match world
        .query_one::<&core::Position>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))
    {
        Some(r) => r,
        None => return,
    };

    if core::is_void_room(world, current_room) {
        conn.send_line(void_guard_message());
        return;
    }
    if !require_preview_for_olc(conn) {
        return;
    }

    let mut current_exits = world
        .query_one::<&mut core::RoomExits>(current_room)
        .ok()
        .and_then(|mut q| q.get().map(|e| e.0.clone()))
        .unwrap_or_default();
    let original_len = current_exits.len();
    current_exits.retain(|e| e.direction != direction);
    if current_exits.len() == original_len {
        conn.send_line(&format!("No exit found in direction '{}'.", args));
        return;
    }
    let _ = world.insert(current_room, (core::RoomExits(current_exits),));

    let current_room_key = match world.query_one::<&core::RoomKey>(current_room) {
        Ok(mut q) => q.get().map(|k| k.0.clone()).unwrap_or_default(),
        Err(_) => String::new(),
    };

    if !current_room_key.is_empty() {
        let (current_area_id, current_room_id) = current_room_key
            .split_once(':')
            .map(|(a, r)| (a.to_string(), r.to_string()))
            .unwrap_or_default();
        let dir_long_str = direction.long_name().to_string();

        let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
            if let Some(area) = reg.areas.get_mut(&current_area_id)
                && let Some(current_room_template) = area.rooms.get_mut(&current_room_id)
            {
                current_room_template.exits.remove(&dir_long_str);
            }
        });
        stage_room_by_key(conn, &current_room_key);
    }

    conn.send_line(&format!("Exit link in direction '{}' removed.", args));
}

pub fn cmd_room(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let args = args.trim();
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.is_empty() {
        conn.send_line("Usage: @room delete [room_key]");
        return;
    }

    match parts[0] {
        "delete" => {
            if !require_preview_for_olc(conn) {
                return;
            }
            let entity = match conn.entity() {
                Some(e) => e,
                None => return,
            };
            let current_room = match world
                .query_one::<&core::Position>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
            {
                Some(r) => r,
                None => return,
            };

            let target_room = if parts.len() > 1 {
                match oxide_server::preview::active_templates(conn)
                    .and_then(|t| t.find_room_by_key(world, parts[1]))
                {
                    Some(r) => r,
                    None => {
                        conn.send_line("Specified room not found.");
                        return;
                    }
                }
            } else {
                current_room
            };

            if core::is_void_room(world, target_room) {
                conn.send_line(void_guard_message());
                return;
            }

            if target_room == current_room {
                conn.send_line("You cannot delete the room you are currently standing in. Move somewhere else first.");
                return;
            }

            let target_key = world
                .query_one::<&core::RoomKey>(target_room)
                .ok()
                .and_then(|mut q| q.get().map(|k| k.0.clone()));

            if let (Some(dir), Some(key_str)) = (active_content_dir(), target_key.as_deref())
                && conn.is_in_preview()
                && let Some((area_id, room_id)) = key_str.split_once(':')
            {
                let rel = format!("{}/rooms/{room_id}.toml", area_rel_dir(area_id));
                if let Err(e) = oxide_server::api::staging::stage_delete_public(&dir, &rel) {
                    conn.send_line(&format!("Error staging room delete: {e}"));
                    return;
                }
            }

            if let Some((area_id, room_id)) = target_key.as_deref().and_then(|k| k.split_once(':'))
            {
                let area_id = area_id.to_string();
                let room_id = room_id.to_string();
                let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
                    if let Some(area) = reg.areas.get_mut(&area_id) {
                        area.rooms.remove(&room_id);
                    }
                });
            }

            {
                let mut q_exits = world.query::<(&mut core::RoomExits,)>();
                for (exits,) in q_exits.iter() {
                    exits.0.retain(|e| e.dest != target_room);
                }
            }

            let occupants = core::util::entities_in_room(world, target_room);
            for occ in occupants {
                if world.has::<core::Player>(occ) {
                    let void_room = {
                        let mut q_void = world.query::<(core::Entity, (&core::VoidRoom,))>();
                        q_void.iter().next().map(|(e, _)| e)
                    };
                    if let Some(vr) = void_room
                        && let Ok(mut q_pos) = world.query_one::<&mut core::Position>(occ)
                        && let Some(pos) = q_pos.get()
                    {
                        pos.room = vr;
                    }
                } else {
                    let _ = world.despawn(occ);
                }
            }

            let _ = world.despawn(target_room);
            conn.send_line("Room deleted.");
        }
        _ => {
            conn.send_line("Unknown subcommand. Usage: @room delete [room_key]");
        }
    }
}

pub fn cmd_portal(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let args = args.trim();
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.is_empty() {
        conn.send_line("Usage:");
        conn.send_line("  @portal add <target_room_key> <portal_name> [hide/show]");
        conn.send_line("  @portal remove <portal_name>");
        conn.send_line("  @portal hide <portal_name>");
        return;
    }

    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    let current_room = match world
        .query_one::<&core::Position>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))
    {
        Some(r) => r,
        None => return,
    };

    match parts[0] {
        "add" => {
            if core::is_void_room(world, current_room) {
                conn.send_line(void_guard_message());
                return;
            }
            if !require_preview_for_olc(conn) {
                return;
            }
            if parts.len() < 3 {
                conn.send_line("Usage: @portal add <target_room_key> <portal_name> [hide/show]");
                return;
            }
            let target_key = parts[1];
            let portal_name = parts[2];
            let hide = parts.get(3).is_some_and(|&s| s.to_lowercase() == "hide");

            if target_key == core::VOID_ROOM_KEY {
                conn.send_line(void_guard_message());
                return;
            }

            let dest = match oxide_server::preview::active_templates(conn)
                .and_then(|t| t.find_room_by_key(world, target_key))
            {
                Some(r) => r,
                None => {
                    conn.send_line("Target room not found.");
                    return;
                }
            };

            let mut portal = core::PortalExit::new(
                portal_name,
                dest,
                format!("A shimmering portal to {target_key}."),
            );
            if hide {
                portal.flags = core::PORTAL_HIDDEN;
            }

            let mut portals = world
                .query_one::<&mut core::RoomPortals>(current_room)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.0.clone()))
                .unwrap_or_default();
            portals.retain(|p| p.keyword != portal_name);
            portals.push(portal);
            let _ = world.insert(current_room, (core::RoomPortals(portals),));

            let current_room_key = match world.query_one::<&core::RoomKey>(current_room) {
                Ok(mut q) => q.get().map(|k| k.0.clone()).unwrap_or_default(),
                Err(_) => String::new(),
            };
            if !current_room_key.is_empty() {
                let (current_area_id, current_room_id) = current_room_key
                    .split_once(':')
                    .map(|(a, r)| (a.to_string(), r.to_string()))
                    .unwrap_or_default();
                let target_key_str = target_key.to_string();
                let portal_name_str = portal_name.to_string();
                let is_hidden = hide;
                let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
                    if let Some(area) = reg.areas.get_mut(&current_area_id)
                        && let Some(room) = area.rooms.get_mut(&current_room_id)
                    {
                        room.portals.retain(|p| p.keyword != portal_name_str);
                        room.portals.push(core::templates::RoomPortalTemplate {
                            keyword: portal_name_str.clone(),
                            dest: target_key_str.clone(),
                            description: format!("A shimmering portal to {target_key_str}."),
                            room_desc: None,
                            flags: if is_hidden {
                                vec!["hidden".to_string()]
                            } else {
                                Vec::new()
                            },
                        });
                    }
                });
                stage_room_by_key(conn, &current_room_key);
            }

            conn.send_line(&format!(
                "Portal '{}' added targeting '{}'.",
                portal_name, target_key
            ));
        }
        "remove" => {
            if core::is_void_room(world, current_room) {
                conn.send_line(void_guard_message());
                return;
            }
            if !require_preview_for_olc(conn) {
                return;
            }
            if parts.len() < 2 {
                conn.send_line("Usage: @portal remove <portal_name>");
                return;
            }
            let portal_name = parts[1];
            let mut portals = world
                .query_one::<&mut core::RoomPortals>(current_room)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.0.clone()))
                .unwrap_or_default();
            let original_len = portals.len();
            portals.retain(|p| p.keyword != portal_name);
            if portals.len() == original_len {
                conn.send_line(&format!("Portal '{}' not found.", portal_name));
                return;
            }
            let _ = world.insert(current_room, (core::RoomPortals(portals),));

            let current_room_key = match world.query_one::<&core::RoomKey>(current_room) {
                Ok(mut q) => q.get().map(|k| k.0.clone()).unwrap_or_default(),
                Err(_) => String::new(),
            };
            if !current_room_key.is_empty() {
                let (current_area_id, current_room_id) = current_room_key
                    .split_once(':')
                    .map(|(a, r)| (a.to_string(), r.to_string()))
                    .unwrap_or_default();
                let portal_name_str = portal_name.to_string();
                let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
                    if let Some(area) = reg.areas.get_mut(&current_area_id)
                        && let Some(room) = area.rooms.get_mut(&current_room_id)
                    {
                        room.portals.retain(|p| p.keyword != portal_name_str);
                    }
                });
                stage_room_by_key(conn, &current_room_key);
            }

            conn.send_line(&format!("Portal '{}' removed.", portal_name));
        }
        "hide" => {
            if core::is_void_room(world, current_room) {
                conn.send_line(void_guard_message());
                return;
            }
            if !require_preview_for_olc(conn) {
                return;
            }
            if parts.len() < 2 {
                conn.send_line("Usage: @portal hide <portal_name>");
                return;
            }
            let portal_name = parts[1];
            let mut portals = world
                .query_one::<&mut core::RoomPortals>(current_room)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.0.clone()))
                .unwrap_or_default();
            let mut updated = false;
            for p in &mut portals {
                if p.keyword == portal_name {
                    p.flags |= core::PORTAL_HIDDEN;
                    updated = true;
                }
            }
            if !updated {
                conn.send_line(&format!("Portal '{}' not found.", portal_name));
                return;
            }
            let _ = world.insert(current_room, (core::RoomPortals(portals),));

            let current_room_key = match world.query_one::<&core::RoomKey>(current_room) {
                Ok(mut q) => q.get().map(|k| k.0.clone()).unwrap_or_default(),
                Err(_) => String::new(),
            };
            if !current_room_key.is_empty() {
                let (current_area_id, current_room_id) = current_room_key
                    .split_once(':')
                    .map(|(a, r)| (a.to_string(), r.to_string()))
                    .unwrap_or_default();
                let portal_name_str = portal_name.to_string();
                let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
                    if let Some(area) = reg.areas.get_mut(&current_area_id)
                        && let Some(room) = area.rooms.get_mut(&current_room_id)
                    {
                        for p in &mut room.portals {
                            if p.keyword == portal_name_str
                                && !p.flags.contains(&"hidden".to_string())
                            {
                                p.flags.push("hidden".to_string());
                            }
                        }
                    }
                });
                stage_room_by_key(conn, &current_room_key);
            }

            conn.send_line(&format!("Portal '{}' is now hidden.", portal_name));
        }
        "show" => {
            if core::is_void_room(world, current_room) {
                conn.send_line(void_guard_message());
                return;
            }
            if !require_preview_for_olc(conn) {
                return;
            }
            if parts.len() < 2 {
                conn.send_line("Usage: @portal show <portal_name>");
                return;
            }
            let portal_name = parts[1];
            let mut portals = world
                .query_one::<&mut core::RoomPortals>(current_room)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.0.clone()))
                .unwrap_or_default();
            let mut updated = false;
            for p in &mut portals {
                if p.keyword == portal_name {
                    p.flags &= !core::PORTAL_HIDDEN;
                    updated = true;
                }
            }
            if !updated {
                conn.send_line(&format!("Portal '{}' not found.", portal_name));
                return;
            }
            let _ = world.insert(current_room, (core::RoomPortals(portals),));
            let current_room_key = world
                .query_one::<&core::RoomKey>(current_room)
                .ok()
                .and_then(|mut q| q.get().map(|k| k.0.clone()))
                .unwrap_or_default();
            if !current_room_key.is_empty() {
                let (current_area_id, current_room_id) = current_room_key
                    .split_once(':')
                    .map(|(a, r)| (a.to_string(), r.to_string()))
                    .unwrap_or_default();
                let portal_name_str = portal_name.to_string();
                let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
                    if let Some(area) = reg.areas.get_mut(&current_area_id)
                        && let Some(room) = area.rooms.get_mut(&current_room_id)
                    {
                        for p in &mut room.portals {
                            if p.keyword == portal_name_str {
                                p.flags.retain(|f| f != "hidden");
                            }
                        }
                    }
                });
                stage_room_by_key(conn, &current_room_key);
            }
            conn.send_line(&format!("Portal '{}' is now visible.", portal_name));
        }
        "list" => {
            let portals = world
                .query_one::<&core::RoomPortals>(current_room)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.0.clone()))
                .unwrap_or_default();
            if portals.is_empty() {
                conn.send_line("No portals in this room.");
            } else {
                conn.send_line("Room portals:");
                for p in portals {
                    let hidden = if p.is_hidden() { " [hidden]" } else { "" };
                    let rd = p.room_desc.as_deref().unwrap_or("(none)");
                    conn.send_line(&format!(
                        "  {} {hidden} — desc: '{}' | room_desc: '{}'",
                        p.keyword, p.description, rd
                    ));
                }
            }
        }
        "desc" | "room_desc" => {
            let is_room_desc = parts[0] == "room_desc";
            if parts.len() < 2 {
                conn.send_line(&format!(
                    "Usage: @portal {} <portal_name> [show|raw|edit|<text>]",
                    parts[0]
                ));
                return;
            }
            let portal_name = parts[1];
            let current_val = world
                .query_one::<&core::RoomPortals>(current_room)
                .ok()
                .and_then(|mut q| {
                    q.get().and_then(|portals| {
                        portals
                            .0
                            .iter()
                            .find(|p| p.keyword.eq_ignore_ascii_case(portal_name))
                            .map(|p| {
                                if is_room_desc {
                                    p.room_desc.clone().unwrap_or_default()
                                } else {
                                    p.description.clone()
                                }
                            })
                    })
                });
            let Some(current_text) = current_val else {
                conn.send_line(&format!("Portal '{}' not found.", portal_name));
                return;
            };
            let mode = parts
                .get(2)
                .map(|s| s.to_lowercase())
                .unwrap_or_else(|| "show".into());
            match mode.as_str() {
                "show" => {
                    if current_text.trim().is_empty() {
                        conn.send_line("(empty)");
                    } else {
                        super::common::send_to_conn(conn, &current_text);
                    }
                }
                "raw" => {
                    for (i, line) in current_text.lines().enumerate() {
                        conn.send_line(&format!("{:>3}: {line}", i + 1));
                    }
                }
                "edit" => {
                    if core::is_void_room(world, current_room) {
                        conn.send_line(void_guard_message());
                        return;
                    }
                    if !require_preview_for_olc(conn) {
                        return;
                    }
                    let room_key = world
                        .query_one::<&core::RoomKey>(current_room)
                        .ok()
                        .and_then(|mut q| q.get().map(|k| k.0.clone()));
                    let label = if is_room_desc {
                        "room description"
                    } else {
                        "description"
                    };
                    conn.request_editor(oxide_server::LineEditorSession::new(
                        format!("Portal '{portal_name}' {label}"),
                        &current_text,
                        oxide_server::EditorTarget::PortalDescription {
                            room_entity: current_room,
                            room_key,
                            keyword: portal_name.to_string(),
                            is_room_desc,
                        },
                        conn.is_in_preview(),
                    ));
                }
                _ => {
                    if core::is_void_room(world, current_room) {
                        conn.send_line(void_guard_message());
                        return;
                    }
                    if !require_preview_for_olc(conn) {
                        return;
                    }
                    let new_text = parts[2..].join(" ");
                    let room_key = world
                        .query_one::<&core::RoomKey>(current_room)
                        .ok()
                        .and_then(|mut q| q.get().map(|k| k.0.clone()));
                    if let Ok(mut q) = world.query_one::<&mut core::RoomPortals>(current_room)
                        && let Some(portals) = q.get()
                        && let Some(p) = portals
                            .0
                            .iter_mut()
                            .find(|p| p.keyword.eq_ignore_ascii_case(portal_name))
                    {
                        if is_room_desc {
                            p.room_desc = if new_text.trim().is_empty() {
                                None
                            } else {
                                Some(new_text.clone())
                            };
                        } else {
                            p.description = new_text.clone();
                        }
                    }
                    if let Some(ref key_str) = room_key
                        && let Some((area_id, room_id)) = key_str.split_once(':')
                    {
                        let area_id = area_id.to_string();
                        let room_id = room_id.to_string();
                        let kw = portal_name.to_string();
                        let txt = new_text.clone();
                        let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
                            if let Some(area) = reg.areas.get_mut(&area_id)
                                && let Some(room) = area.rooms.get_mut(&room_id)
                                && let Some(p) = room
                                    .portals
                                    .iter_mut()
                                    .find(|p| p.keyword.eq_ignore_ascii_case(&kw))
                            {
                                if is_room_desc {
                                    p.room_desc = if txt.trim().is_empty() {
                                        None
                                    } else {
                                        Some(txt)
                                    };
                                } else {
                                    p.description = txt;
                                }
                            }
                        });
                        stage_room_by_key(conn, key_str);
                    }
                    let field = if is_room_desc {
                        "room description"
                    } else {
                        "description"
                    };
                    conn.send_line(&format!("Portal '{portal_name}' {field} updated."));
                }
            }
        }
        _ => {
            conn.send_line(
                "Unknown portal subcommand. Use: add, remove, hide, show, list, desc, room_desc",
            );
        }
    }
}

pub fn cmd_mob(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let args = args.trim();
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.is_empty() {
        conn.send_line("Usage:");
        conn.send_line("  @mob add <template_id>");
        conn.send_line("  @mob remove <mob_name>");
        conn.send_line("  @mob edit <template_id> <field> <value>");
        return;
    }

    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };
    let current_room = match world
        .query_one::<&core::Position>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))
    {
        Some(r) => r,
        None => return,
    };

    match parts[0] {
        "add" => {
            if parts.len() < 2 {
                conn.send_line("Usage: @mob add <template_id>");
                return;
            }
            let template_id = parts[1];
            let templates = match oxide_server::preview::active_templates(conn) {
                Some(t) => t,
                None => return,
            };

            let mob_tpl = match templates.get_mob(template_id) {
                Some(t) => t,
                None => {
                    conn.send_line(&format!("Mob template '{}' not found.", template_id));
                    return;
                }
            };

            let mob_ent = mob_tpl.spawn(world, current_room, &templates);
            conn.send_line(&format!(
                "You spawned a {} (Entity ID: {}).",
                mob_tpl.name,
                mob_ent.id()
            ));
        }
        "remove" => {
            if parts.len() < 2 {
                conn.send_line("Usage: @mob remove <mob_name_or_entity_id>");
                return;
            }
            let target = parts[1];
            let mob_ent = if let Ok(eid) = target.parse::<u32>() {
                let occupants = core::util::entities_in_room(world, current_room);
                occupants
                    .into_iter()
                    .find(|e| e.id() == eid && world.has::<core::Npc>(*e))
            } else {
                find_mob_in_room(world, current_room, target)
            };

            let Some(m) = mob_ent else {
                conn.send_line("No matching mob found in this room.");
                return;
            };

            let mob_name = world
                .query_one::<&core::Name>(m)
                .ok()
                .and_then(|mut q| q.get().map(|n| n.0.clone()))
                .unwrap_or_else(|| "The mob".to_string());

            if !despawn_npc_safely(world, m) {
                conn.send_line("That mob is currently possessed by staff. Use 'return' first.");
                return;
            }
            conn.send_line(&format!("Despawned {} (Entity ID: {}).", mob_name, m.id()));
        }
        "desc" => {
            if parts.len() < 2 {
                conn.send_line("Usage: @mob desc <template_id> [show|raw|edit]");
                return;
            }
            let template_id = parts[1];
            let mode = parts
                .get(2)
                .map(|s| s.to_lowercase())
                .unwrap_or_else(|| "show".into());
            let current = oxide_server::preview::active_templates(conn)
                .and_then(|t| t.get_mob(template_id).map(|m| m.description.clone()));
            let Some(current_text) = current else {
                conn.send_line(&format!("Mob template '{template_id}' not found."));
                return;
            };
            match mode.as_str() {
                "show" => super::common::send_to_conn(conn, &current_text),
                "raw" => {
                    for (i, line) in current_text.lines().enumerate() {
                        conn.send_line(&format!("{:>3}: {line}", i + 1));
                    }
                }
                "edit" => {
                    if !require_preview_for_olc(conn) {
                        return;
                    }
                    conn.request_editor(oxide_server::LineEditorSession::new(
                        format!("Mob '{template_id}' description"),
                        &current_text,
                        oxide_server::EditorTarget::MobDescription {
                            template_id: template_id.to_string(),
                        },
                        conn.is_in_preview(),
                    ));
                }
                _ => conn.send_line("Usage: @mob desc <template_id> [show|raw|edit]"),
            }
        }
        "edit" => {
            if parts.len() < 4 {
                conn.send_line("Usage: @mob edit <template_id> <field> <value>");
                return;
            }
            if !require_preview_for_olc(conn) {
                return;
            }
            let template_id = parts[1].to_string();
            let field = parts[2].to_lowercase();
            let value = parts[3..].join(" ");

            let template_id_clone = template_id.clone();
            let field_clone = field.clone();
            let value_clone = value.clone();

            let found = oxide_server::preview::update_active_templates(conn, move |reg| {
                if let Some(mob) = reg.mobs.get_mut(&template_id_clone) {
                    match field_clone.as_str() {
                        "name" => mob.name = value_clone,
                        "desc" | "description" => mob.description = value_clone,
                        "short" | "short_desc" => mob.short_desc = value_clone,
                        "level" => {
                            if let Ok(lvl) = value_clone.parse::<u8>() {
                                mob.level = lvl;
                            }
                        }
                        "armor" => {
                            if let Ok(arm) = value_clone.parse::<i32>() {
                                mob.armor = arm;
                            }
                        }
                        "size" => mob.size = value_clone,
                        "ai" | "ai_mode" => mob.ai_mode = value_clone,
                        "race" => mob.race = Some(value_clone),
                        "faction" => {
                            if !mob.factions.iter().any(|f| f.faction_id == value_clone) {
                                mob.factions.push(oxide_core::templates::MobFactionEntry {
                                    faction_id: value_clone,
                                    standing: 0,
                                });
                            }
                        }
                        "friendly" => {
                            if let Ok(f) = value_clone.parse::<bool>() {
                                mob.friendly = f;
                            }
                        }
                        _ => {}
                    }
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);

            if found {
                conn.send_line(&format!(
                    "Mob template '{}' field '{}' set to '{}'.",
                    template_id, field, value
                ));
                stage_mob_tpl(conn, &template_id);
            } else {
                conn.send_line(&format!("Mob template '{}' not found.", template_id));
            }
        }
        _ => {
            conn.send_line("Unknown mob subcommand. Use: add, remove, edit");
        }
    }
}

pub fn cmd_item(
    _world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let args = args.trim();
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.is_empty() {
        conn.send_line("Usage:");
        conn.send_line("  @item create <template_id> <name>");
        conn.send_line("  @item edit <template_id> <field> <value>");
        conn.send_line("  @item delete <template_id>");
        return;
    }

    match parts[0] {
        "create" => {
            if parts.len() < 3 {
                conn.send_line("Usage: @item create <template_id> <name>");
                return;
            }
            if !require_preview_for_olc(conn) {
                return;
            }
            let template_id = parts[1].to_string();
            if !is_valid_content_slug(&template_id, false) {
                conn.send_line(
                    "Invalid item template ID. Use only letters, numbers, underscores, and hyphens (max 64 chars).",
                );
                return;
            }
            let name = parts[2..].join(" ");
            if oxide_server::preview::active_templates(conn)
                .is_some_and(|t| t.items.contains_key(&template_id))
            {
                conn.send_line(&format!(
                    "Error: Item template '{}' already exists. Use '@item edit' instead.",
                    template_id
                ));
                return;
            }
            let template_id_clone = template_id.clone();
            let name_clone = name.clone();

            let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
                reg.items.insert(
                    template_id_clone.clone(),
                    core::templates::ItemTemplate {
                        id: template_id_clone,
                        name: name_clone,
                        description: "A newly created item.".to_string(),
                        item_type: "misc".to_string(),
                        subtype: String::new(),
                        rarity: "common".to_string(),
                        quality: "standard".to_string(),
                        level_requirement: 0,
                        weight: 1.0,
                        value: 0,
                        flags: Vec::new(),
                        allowed_classes: Vec::new(),
                        allowed_races: Vec::new(),
                        allowed_alignments: Vec::new(),
                        requires_skill: None,
                        weapon: None,
                        equipment: None,
                        set: None,
                        triggers: Vec::new(),
                        params: std::collections::HashMap::new(),
                        ..Default::default()
                    },
                );
            });
            conn.send_line(&format!(
                "Item template '{}' created in-memory.",
                template_id
            ));
            stage_item_tpl(conn, &template_id);
        }
        "desc" => {
            if parts.len() < 2 {
                conn.send_line("Usage: @item desc <template_id> [show|raw|edit]");
                return;
            }
            let template_id = parts[1];
            let mode = parts
                .get(2)
                .map(|s| s.to_lowercase())
                .unwrap_or_else(|| "show".into());
            let current = oxide_server::preview::active_templates(conn)
                .and_then(|t| t.get_item(template_id).map(|i| i.description.clone()));
            let Some(current_text) = current else {
                conn.send_line(&format!("Item template '{template_id}' not found."));
                return;
            };
            match mode.as_str() {
                "show" => super::common::send_to_conn(conn, &current_text),
                "raw" => {
                    for (i, line) in current_text.lines().enumerate() {
                        conn.send_line(&format!("{:>3}: {line}", i + 1));
                    }
                }
                "edit" => {
                    if !require_preview_for_olc(conn) {
                        return;
                    }
                    conn.request_editor(oxide_server::LineEditorSession::new(
                        format!("Item '{template_id}' description"),
                        &current_text,
                        oxide_server::EditorTarget::ItemDescription {
                            template_id: template_id.to_string(),
                        },
                        conn.is_in_preview(),
                    ));
                }
                _ => conn.send_line("Usage: @item desc <template_id> [show|raw|edit]"),
            }
        }
        "edit" => {
            if parts.len() < 4 {
                conn.send_line("Usage: @item edit <template_id> <field> <value>");
                return;
            }
            if !require_preview_for_olc(conn) {
                return;
            }
            let template_id = parts[1].to_string();
            let field = parts[2].to_lowercase();
            let value = parts[3..].join(" ");

            let template_id_clone = template_id.clone();
            let field_clone = field.clone();
            let value_clone = value.clone();

            let found = oxide_server::preview::update_active_templates(conn, move |reg| {
                if let Some(item) = reg.items.get_mut(&template_id_clone) {
                    match field_clone.as_str() {
                        "name" => item.name = value_clone,
                        "desc" | "description" => item.description = value_clone,
                        "type" | "item_type" => item.item_type = value_clone,
                        "subtype" => item.subtype = value_clone,
                        "quality" => item.quality = value_clone,
                        "level" | "level_requirement" => {
                            if let Ok(lvl) = value_clone.parse::<u8>() {
                                item.level_requirement = lvl;
                            }
                        }
                        "weight" => {
                            if let Ok(w) = value_clone.parse::<f32>() {
                                item.weight = w;
                            }
                        }
                        "value" => {
                            if let Ok(val) = value_clone.parse::<u64>() {
                                item.value = val;
                            }
                        }
                        _ => {}
                    }
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);

            if found {
                conn.send_line(&format!(
                    "Item template '{}' field '{}' set to '{}'.",
                    template_id, field, value
                ));
                stage_item_tpl(conn, &template_id);
            } else {
                conn.send_line(&format!("Item template '{}' not found.", template_id));
            }
        }
        "delete" => {
            if parts.len() < 2 {
                conn.send_line("Usage: @item delete <template_id>");
                return;
            }
            if !require_preview_for_olc(conn) {
                return;
            }
            let template_id = parts[1].to_string();
            if !is_valid_content_slug(&template_id, false) {
                conn.send_line(
                    "Invalid item template ID. Use only letters, numbers, underscores, and hyphens (max 64 chars).",
                );
                return;
            }
            let rel = format!("items/{template_id}.toml");
            if conn.is_in_preview()
                && let Some(dir) = active_content_dir()
                && let Err(e) = oxide_server::api::staging::stage_delete_public(&dir, &rel)
            {
                conn.send_line(&format!("Error staging item delete '{rel}': {e}"));
                return;
            }
            let template_id_clone = template_id.clone();
            let found = oxide_server::preview::update_active_templates(conn, move |reg| {
                reg.items.remove(&template_id_clone).is_some()
            })
            .unwrap_or(false);

            if found {
                conn.send_line(&format!("Item template '{}' deleted.", template_id));
            } else {
                conn.send_line(&format!("Item template '{}' not found.", template_id));
            }
        }
        _ => {
            conn.send_line("Unknown item subcommand. Use: create, edit, delete");
        }
    }
}

pub fn cmd_validate(
    _world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let args = args.trim();
    let templates = match oxide_server::preview::active_templates(conn) {
        Some(t) => t,
        None => {
            conn.send_line("Error: Template registry not initialized.");
            return;
        }
    };

    let errors = templates.validate();

    if args.is_empty() {
        if errors.is_empty() {
            conn.send_line("Validation complete: 0 errors found.");
        } else {
            conn.send_line(&format!(
                "Validation complete: {} errors found:",
                errors.len()
            ));
            for err in &errors {
                conn.send_line(&format!(
                    "  * [{}] {}: {} — {}",
                    err.template_type, err.template_id, err.field, err.message
                ));
            }
        }
    } else {
        let area_id = args;
        let filtered_errors: Vec<_> = errors
            .iter()
            .filter(|err| {
                err.template_id == area_id
                    || err.template_id.starts_with(&format!("{area_id}:"))
                    || err.template_id.starts_with(&format!("{area_id}."))
            })
            .collect();

        if filtered_errors.is_empty() {
            conn.send_line(&format!(
                "Validation for area '{}' complete: 0 errors found.",
                area_id
            ));
        } else {
            conn.send_line(&format!(
                "Validation for area '{}' complete: {} errors found:",
                area_id,
                filtered_errors.len()
            ));
            for err in filtered_errors {
                conn.send_line(&format!(
                    "  * [{}] {}: {} — {}",
                    err.template_type, err.template_id, err.field, err.message
                ));
            }
        }
    }
}

pub fn cmd_load(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let args = args.trim();
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.len() < 2 {
        conn.send_line("Usage: @load <item|mob> <template_id> [count] [player]");
        return;
    }

    let load_type = parts[0];
    let template_id = parts[1];
    let templates = match oxide_server::preview::active_templates(conn) {
        Some(t) => t,
        None => return,
    };

    match load_type.to_lowercase().as_str() {
        "item" => {
            let item_tpl = match templates.get_item(template_id) {
                Some(t) => t,
                None => {
                    conn.send_line(&format!("Item template '{}' not found.", template_id));
                    return;
                }
            };

            let (count, target_player_name) = match parts.get(2) {
                None => (1usize, None),
                Some(arg2) => {
                    if let Ok(n) = arg2.parse::<usize>() {
                        if n == 0 || n > 20 {
                            conn.send_line("Count must be between 1 and 20.");
                            return;
                        }
                        (n, parts.get(3).copied())
                    } else {
                        (1usize, Some(*arg2))
                    }
                }
            };

            let executor = match conn.entity() {
                Some(e) => e,
                None => return,
            };

            let target = if let Some(player_name) = target_player_name {
                if conn.access_level() < AccessLevel::Immortal {
                    conn.send_line("Only Immortal+ staff can spawn items for other players.");
                    return;
                }
                match find_player_by_name(world, player_name) {
                    Some(p) => p,
                    None => {
                        conn.send_line(&format!("Player '{}' not found online.", player_name));
                        return;
                    }
                }
            } else {
                executor
            };

            let has_inv = world
                .query_one::<&core::Inventory>(target)
                .is_ok_and(|mut q| q.get().is_some());
            if !has_inv {
                conn.send_line("Target has no inventory component to receive the item.");
                return;
            }

            let mut spawned = Vec::with_capacity(count);
            for _ in 0..count {
                spawned.push(item_tpl.spawn(world));
            }
            if let Ok(mut q) = world.query_one::<&mut core::Inventory>(target)
                && let Some(inv) = q.get()
            {
                inv.0.extend(spawned);
            }
            let _ = world.insert(target, (core::Dirty,));

            if target == executor {
                if count == 1 {
                    conn.send_line(&format!(
                        "{} has been added to your inventory.",
                        item_tpl.name
                    ));
                } else {
                    conn.send_line(&format!(
                        "{count}x {} have been added to your inventory.",
                        item_tpl.name
                    ));
                }
            } else {
                let target_name = core::get_name(world, target)
                    .map(|n| n.0)
                    .unwrap_or_else(|| "player".to_string());
                if count == 1 {
                    conn.send_line(&format!(
                        "{} has been added to {target_name}'s inventory.",
                        item_tpl.name
                    ));
                    super::common::send_to_online_player(
                        registry,
                        target,
                        &format!("{} has been added to your inventory.", item_tpl.name),
                    );
                } else {
                    conn.send_line(&format!(
                        "{count}x {} have been added to {target_name}'s inventory.",
                        item_tpl.name
                    ));
                    super::common::send_to_online_player(
                        registry,
                        target,
                        &format!(
                            "{count}x {} have been added to your inventory.",
                            item_tpl.name
                        ),
                    );
                }
            }
        }
        "mob" => {
            let mob_tpl = match templates.get_mob(template_id) {
                Some(t) => t,
                None => {
                    conn.send_line(&format!("Mob template '{}' not found.", template_id));
                    return;
                }
            };

            let count = match parts.get(2) {
                None => 1usize,
                Some(arg2) => match arg2.parse::<usize>() {
                    Ok(n) if (1..=10).contains(&n) => n,
                    _ => {
                        conn.send_line("Mob count must be between 1 and 10.");
                        return;
                    }
                },
            };

            let entity = match conn.entity() {
                Some(e) => e,
                None => return,
            };

            let current_room = match world
                .query_one::<&core::Position>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
            {
                Some(r) => r,
                None => return,
            };

            if count == 1 {
                let mob_ent = mob_tpl.spawn(world, current_room, &templates);
                conn.send_line(&format!(
                    "Loaded '{}' into the room (Entity ID: {}).",
                    mob_tpl.name,
                    mob_ent.id()
                ));
            } else {
                for _ in 0..count {
                    mob_tpl.spawn(world, current_room, &templates);
                }
                conn.send_line(&format!(
                    "Loaded {count}x '{}' into the room.",
                    mob_tpl.name
                ));
            }
        }
        _ => {
            conn.send_line(
                "Invalid load type. Use: @load item <template_id> [count] [player] or @load mob <template_id> [count]",
            );
        }
    }
}

pub fn cmd_area(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let args = args.trim();
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.is_empty() {
        conn.send_line("Usage:");
        conn.send_line("  @area create <id> <name>");
        conn.send_line("  @area list");
        conn.send_line("  @area edit <id> <field> <value>");
        conn.send_line("  @area delete <id>");
        conn.send_line("  @area reset <id>");
        conn.send_line("  @area save <id>");
        return;
    }

    match parts[0] {
        "create" => {
            if parts.len() < 3 {
                conn.send_line("Usage: @area create <id> <name>");
                return;
            }
            if !require_preview_for_olc(conn) {
                return;
            }
            let id = parts[1].to_string();
            if !is_valid_content_slug(&id, true) {
                conn.send_line(
                    "Invalid area ID. Use only letters, numbers, underscores, hyphens, and single interior dots.",
                );
                return;
            }
            let name = parts[2..].join(" ");
            if oxide_server::preview::active_templates(conn)
                .is_some_and(|t| t.areas.contains_key(&id))
            {
                conn.send_line(&format!("Error: Area '{}' already exists.", id));
                return;
            }
            let id_clone = id.clone();
            let name_clone = name.clone();

            let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
                reg.areas.insert(
                    id_clone.clone(),
                    core::templates::AreaTemplate {
                        id: id_clone,
                        name: name_clone,
                        description: "A newly created area.".to_string(),
                        level_range: None,
                        flags: Vec::new(),
                        weather_zone: None,
                        no_weather: false,
                        weather_matrix: std::collections::HashMap::new(),
                        reset_interval: None,
                        credits: None,
                        spawns: Vec::new(),
                        rooms: std::collections::HashMap::new(),
                    },
                );
            });
            conn.send_line(&format!("Area '{}' created in-memory.", id));
            stage_area_meta(conn, &id);
        }
        "list" => {
            conn.send_line("Areas in registry:");
            if let Some(templates) = oxide_server::preview::active_templates(conn) {
                for (id, area) in &templates.areas {
                    conn.send_line(&format!("  {} — {}", id, area.name));
                }
            }
        }
        "desc" => {
            if parts.len() < 2 {
                conn.send_line("Usage: @area desc <area_id> [show|raw|edit]");
                return;
            }
            let area_id = parts[1];
            let mode = parts
                .get(2)
                .map(|s| s.to_lowercase())
                .unwrap_or_else(|| "show".into());
            let current = oxide_server::preview::active_templates(conn)
                .and_then(|t| t.areas.get(area_id).map(|a| a.description.clone()));
            let Some(current_text) = current else {
                conn.send_line(&format!("Area '{area_id}' not found."));
                return;
            };
            match mode.as_str() {
                "show" => super::common::send_to_conn(conn, &current_text),
                "raw" => {
                    for (i, line) in current_text.lines().enumerate() {
                        conn.send_line(&format!("{:>3}: {line}", i + 1));
                    }
                }
                "edit" => {
                    if !require_preview_for_olc(conn) {
                        return;
                    }
                    conn.request_editor(oxide_server::LineEditorSession::new(
                        format!("Area '{area_id}' description"),
                        &current_text,
                        oxide_server::EditorTarget::AreaDescription {
                            area_id: area_id.to_string(),
                        },
                        conn.is_in_preview(),
                    ));
                }
                _ => conn.send_line("Usage: @area desc <area_id> [show|raw|edit]"),
            }
        }
        "edit" => {
            if parts.len() < 4 {
                conn.send_line("Usage: @area edit <id> <field> <value>");
                return;
            }
            if !require_preview_for_olc(conn) {
                return;
            }
            let id = parts[1].to_string();
            let field = parts[2].to_lowercase();
            let value = parts[3..].join(" ");

            let id_clone = id.clone();
            let field_clone = field.clone();
            let value_clone = value.clone();

            let found = oxide_server::preview::update_active_templates(conn, move |reg| {
                if let Some(area) = reg.areas.get_mut(&id_clone) {
                    match field_clone.as_str() {
                        "name" => area.name = value_clone,
                        "desc" | "description" => area.description = value_clone,
                        "credits" => area.credits = Some(value_clone),
                        "weather_zone" => area.weather_zone = Some(value_clone),
                        "level_range" => {
                            let range_parts: Vec<&str> =
                                value_clone.split(&['-', ' '][..]).collect();
                            if range_parts.len() == 2
                                && let (Ok(min), Ok(max)) =
                                    (range_parts[0].parse::<u8>(), range_parts[1].parse::<u8>())
                            {
                                area.level_range = Some([min, max]);
                            }
                        }
                        "flags" | "flag" => {
                            if area.flags.contains(&value_clone) {
                                area.flags.retain(|f| f != &value_clone);
                            } else {
                                area.flags.push(value_clone);
                            }
                        }
                        _ => {}
                    }
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);

            if found {
                conn.send_line(&format!(
                    "Area '{}' field '{}' updated to '{}'.",
                    id, field, value
                ));
                stage_area_meta(conn, &id);
            } else {
                conn.send_line(&format!("Area '{}' not found.", id));
            }
        }
        "delete" => {
            if parts.len() < 2 {
                conn.send_line("Usage: @area delete <id>");
                return;
            }
            if !require_preview_for_olc(conn) {
                return;
            }
            let id = parts[1].to_string();
            if !is_valid_content_slug(&id, true) {
                conn.send_line(
                    "Invalid area ID. Use only letters, numbers, underscores, hyphens, and single interior dots.",
                );
                return;
            }

            if conn.is_in_preview()
                && let Some(dir) = active_content_dir()
            {
                let base = area_rel_dir(&id);
                let mut candidates = Vec::new();
                if let Some(templates) = oxide_server::preview::active_templates(conn)
                    && let Some(area) = templates.areas.get(&id)
                {
                    for room_id in area.rooms.keys() {
                        candidates.push(format!("{base}/rooms/{room_id}.toml"));
                    }
                }
                candidates.push(format!("{base}/area.toml"));
                let existing: Vec<String> = candidates
                    .into_iter()
                    .filter(|rel| {
                        dir.join(rel).is_file() || dir.join(".staging").join(rel).is_file()
                    })
                    .collect();
                if let Err(e) =
                    oxide_server::api::staging::stage_delete_batch_public(&dir, &existing)
                {
                    conn.send_line(&format!("Error staging area delete '{id}': {e}"));
                    return;
                }
            }

            let id_clone = id.clone();
            let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
                reg.areas.remove(&id_clone);
            });

            conn.send_line(&format!("Area '{}' deleted.", id));
        }
        "reset" => {
            if parts.len() < 2 {
                conn.send_line("Usage: @area reset <id>");
                return;
            }
            let area_id = parts[1];

            let templates = match oxide_server::preview::active_templates(conn) {
                Some(t) => t,
                None => return,
            };

            let Some(area) = templates.areas.get(area_id) else {
                conn.send_line(&format!("Area '{}' not found.", area_id));
                return;
            };

            let mut room_entities = Vec::new();
            for (r, _) in world.query::<(core::Entity, &core::RoomKey)>().iter() {
                let ent = r;
                if let Ok(mut q) = world.query_one::<&core::RoomKey>(ent)
                    && let Some(key) = q.get()
                    && key.0.starts_with(&format!("{area_id}:"))
                {
                    room_entities.push(ent);
                }
            }

            let mut despawned_count = 0;
            let mut spawned_count = 0;

            for room_ent in room_entities {
                let occupants = core::util::entities_in_room(world, room_ent);
                for occ in occupants {
                    if world.has::<core::Npc>(occ) && despawn_npc_safely(world, occ) {
                        despawned_count += 1;
                    }
                }

                let room_key = match world.query_one::<&core::RoomKey>(room_ent) {
                    Ok(mut q) => q.get().map(|k| k.0.clone()).unwrap_or_default(),
                    Err(_) => continue,
                };
                let Some((_, room_id)) = room_key.split_once(':') else {
                    continue;
                };

                if let Some(room_tpl) = area.rooms.get(room_id) {
                    for mob_spawn in &room_tpl.content.mobs {
                        if let Some(mob_tpl) = templates.mobs.get(&mob_spawn.template_id) {
                            for _ in 0..mob_spawn.count {
                                mob_tpl.spawn(world, room_ent, &templates);
                                spawned_count += 1;
                            }
                        }
                    }
                }
            }

            conn.send_line(&format!(
                "Area '{}' reset triggered: despawned {} mobs, spawned {} mobs.",
                area_id, despawned_count, spawned_count
            ));
        }
        "save" => {
            if parts.len() < 2 {
                conn.send_line("Usage: @area save <id>");
                return;
            }
            if !require_preview_for_olc(conn) {
                return;
            }
            if active_content_dir().is_none() {
                conn.send_line("Error: Content path is not configured.");
                return;
            }
            let area_id = parts[1];

            let templates = match oxide_server::preview::active_templates(conn) {
                Some(t) => t,
                None => {
                    conn.send_line("Error: Template registry not initialized.");
                    return;
                }
            };

            let Some(area) = templates.areas.get(area_id) else {
                conn.send_line(&format!("Area '{}' not found.", area_id));
                return;
            };

            stage_area_meta(conn, area_id);
            for room_id in area.rooms.keys() {
                stage_room_by_key(conn, &format!("{area_id}:{room_id}"));
            }

            conn.send_line(&format!(
                "Area '{}' template and {} rooms staged in .staging/.",
                area_id,
                area.rooms.len()
            ));
        }
        _ => {
            conn.send_line("Unknown area subcommand.");
        }
    }
}

pub fn cmd_set(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let args = args.trim();
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.len() < 3 {
        conn.send_line("Usage: @set <self|target_name> <field> <value>");
        return;
    }

    let target_name = parts[0];
    let field = parts[1];
    let value_str = parts[2];

    let executor = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    let target_entity = if target_name.to_lowercase() == "self" {
        Some(executor)
    } else if target_name.to_lowercase() == "room" {
        world
            .query_one::<&core::Position>(executor)
            .ok()
            .and_then(|mut q| q.get().map(|p| p.room))
    } else if let Some(player_ent) = find_player_by_name(world, target_name) {
        Some(player_ent)
    } else {
        let room_entity = world
            .query_one::<&core::Position>(executor)
            .ok()
            .and_then(|mut q| q.get().map(|p| p.room));
        room_entity.and_then(|room| find_mob_in_room(world, room, target_name))
    };

    let Some(target) = target_entity else {
        conn.send_line("Target not found.");
        return;
    };

    let is_room = world.has::<core::Room>(target);
    let full_value = parts[2..].join(" ");

    if is_room && core::is_void_room(world, target) {
        conn.send_line(void_guard_message());
        return;
    }

    if is_room {
        if !require_preview_for_olc(conn) {
            return;
        }
        let room_key_str = world
            .query_one::<&core::RoomKey>(target)
            .ok()
            .and_then(|mut q| q.get().map(|k| k.0.clone()));
        match field.to_lowercase().as_str() {
            "name" => {
                if let Ok(mut q) = world.query_one::<&mut core::Room>(target)
                    && let Some(r) = q.get()
                {
                    r.name = full_value.clone();
                }
                if let Some(ref key_str) = room_key_str
                    && let Some((area_id, room_id)) = key_str.split_once(':')
                {
                    let area_id = area_id.to_string();
                    let room_id = room_id.to_string();
                    let name_clone = full_value.clone();
                    let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
                        if let Some(area) = reg.areas.get_mut(&area_id)
                            && let Some(room) = area.rooms.get_mut(&room_id)
                        {
                            room.name = name_clone;
                        }
                    });
                    stage_room_by_key(conn, key_str);
                }
                conn.send_line(&format!("Set room name to '{}'.", full_value));
            }
            "desc" | "description" => {
                if let Ok(mut q) = world.query_one::<&mut core::Room>(target)
                    && let Some(r) = q.get()
                {
                    r.description = full_value.clone();
                }
                if let Some(ref key_str) = room_key_str
                    && let Some((area_id, room_id)) = key_str.split_once(':')
                {
                    let area_id = area_id.to_string();
                    let room_id = room_id.to_string();
                    let desc_clone = full_value.clone();
                    let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
                        if let Some(area) = reg.areas.get_mut(&area_id)
                            && let Some(room) = area.rooms.get_mut(&room_id)
                        {
                            room.description = desc_clone;
                        }
                    });
                    stage_room_by_key(conn, key_str);
                }
                conn.send_line(&format!("Set room description to '{}'.", full_value));
            }
            "flag" | "flags" => {
                let flag_name = value_str.to_lowercase();
                let bit = match flag_name.as_str() {
                    "portal_in" => Some(core::ROOM_PORTAL_IN),
                    "portal_out" => Some(core::ROOM_PORTAL_OUT),
                    "no_teleport_in" => Some(core::ROOM_NO_TELEPORT_IN),
                    "no_teleport_out" => Some(core::ROOM_NO_TELEPORT_OUT),
                    "safe" => Some(core::ROOM_SAFE),
                    "no_recall" => Some(core::ROOM_NO_RECALL),
                    "silent" => Some(core::ROOM_SILENT),
                    _ => None,
                };
                if let Some(b) = bit {
                    let mut added = false;
                    if let Ok(mut q) = world.query_one::<&mut core::RoomFlags>(target)
                        && let Some(flags) = q.get()
                    {
                        if flags.0 & b != 0 {
                            flags.0 &= !b;
                        } else {
                            flags.0 |= b;
                            added = true;
                        }
                    }
                    if let Some(ref key_str) = room_key_str
                        && let Some((area_id, room_id)) = key_str.split_once(':')
                    {
                        let area_id = area_id.to_string();
                        let room_id = room_id.to_string();
                        let flag_clone = flag_name.clone();
                        let add = added;
                        let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
                            if let Some(area) = reg.areas.get_mut(&area_id)
                                && let Some(room) = area.rooms.get_mut(&room_id)
                            {
                                if add {
                                    if !room.flags.contains(&flag_clone) {
                                        room.flags.push(flag_clone);
                                    }
                                } else {
                                    room.flags.retain(|f| f != &flag_clone);
                                }
                            }
                        });
                        stage_room_by_key(conn, key_str);
                    }
                    if added {
                        conn.send_line(&format!("Added room flag '{}'.", flag_name));
                    } else {
                        conn.send_line(&format!("Removed room flag '{}'.", flag_name));
                    }
                } else {
                    conn.send_line("Invalid room flag. Supported: portal_in, portal_out, no_teleport_in, no_teleport_out, safe, no_recall, silent");
                }
            }
            "tag" | "tags" => {
                let tag_name = value_str.to_lowercase();
                let mut added = false;
                if let Ok(mut q) = world.query_one::<&mut core::RoomTags>(target)
                    && let Some(tags) = q.get()
                {
                    if tags.tags.contains(&tag_name) {
                        tags.tags.retain(|t| t != &tag_name);
                    } else {
                        tags.tags.push(tag_name.clone());
                        added = true;
                    }
                }
                if let Some(ref key_str) = room_key_str
                    && let Some((area_id, room_id)) = key_str.split_once(':')
                {
                    let area_id = area_id.to_string();
                    let room_id = room_id.to_string();
                    let tag_clone = tag_name.clone();
                    let add = added;
                    let _ = oxide_server::preview::update_active_templates(conn, move |reg| {
                        if let Some(area) = reg.areas.get_mut(&area_id)
                            && let Some(room) = area.rooms.get_mut(&room_id)
                        {
                            if add {
                                if !room.flags.contains(&tag_clone) {
                                    room.flags.push(tag_clone);
                                }
                            } else {
                                room.flags.retain(|f| f != &tag_clone);
                            }
                        }
                    });
                    stage_room_by_key(conn, key_str);
                }
                if added {
                    conn.send_line(&format!("Added room tag '{}'.", tag_name));
                } else {
                    conn.send_line(&format!("Removed room tag '{}'.", tag_name));
                }
            }
            _ => {
                conn.send_line("Unsupported room field. Supported: name, desc, flag, tag");
            }
        }
        return;
    }

    if conn.access_level() < core::AccessLevel::Immortal {
        conn.send_line("Only Immortals and above may modify entity stats.");
        return;
    }
    if target != executor {
        let has_hl = super::common::has_holy_light(world, executor, conn.access_level());
        match core::check_targetable(
            world,
            Some(executor),
            conn.access_level(),
            has_hl,
            target,
            core::TargetAction::StaffAction,
        ) {
            Ok(()) => {}
            Err(core::TargetDenyReason::NotVisible) => {
                conn.send_line("Target not found.");
                return;
            }
            Err(_) => {
                conn.send_line("You cannot modify staff of equal or higher rank.");
                return;
            }
        }
    }

    let mut modified = false;
    match field.to_lowercase().as_str() {
        "hp" | "health" => {
            if let Ok(val) = value_str.parse::<i32>() {
                if let Ok(mut q) = world.query_one::<&mut core::Health>(target)
                    && let Some(h) = q.get()
                {
                    h.current = val;
                    modified = true;
                    conn.send_line(&format!("Set Health to {val}."));
                }
            } else {
                conn.send_line("Value must be an integer.");
            }
        }
        "max_hp" | "max_health" => {
            if let Ok(val) = value_str.parse::<i32>() {
                let clamped = val.max(1);
                if let Ok(mut q) = world.query_one::<&mut core::Health>(target)
                    && let Some(h) = q.get()
                {
                    h.max = clamped;
                    h.current = h.current.min(clamped);
                    modified = true;
                    conn.send_line(&format!("Set Max Health to {clamped}."));
                }
            } else {
                conn.send_line("Value must be an integer.");
            }
        }
        "level" => {
            if let Ok(val) = value_str.parse::<u8>() {
                if let Ok(mut q) = world.query_one::<&mut core::Level>(target)
                    && let Some(l) = q.get()
                {
                    l.0 = val;
                    modified = true;
                    conn.send_line(&format!("Set Level to {val}."));
                }
            } else {
                conn.send_line("Value must be an integer (0-255).");
            }
        }
        "strength" | "str" => {
            if let Ok(val) = value_str.parse::<u8>()
                && let Ok(mut q) = world.query_one::<&mut core::Attributes>(target)
                && let Some(a) = q.get()
            {
                a.strength = val;
                modified = true;
                conn.send_line(&format!("Set Strength to {val}."));
            }
        }
        "dexterity" | "dex" => {
            if let Ok(val) = value_str.parse::<u8>()
                && let Ok(mut q) = world.query_one::<&mut core::Attributes>(target)
                && let Some(a) = q.get()
            {
                a.dexterity = val;
                modified = true;
                conn.send_line(&format!("Set Dexterity to {val}."));
            }
        }
        "intelligence" | "int" => {
            if let Ok(val) = value_str.parse::<u8>()
                && let Ok(mut q) = world.query_one::<&mut core::Attributes>(target)
                && let Some(a) = q.get()
            {
                a.intelligence = val;
                modified = true;
                conn.send_line(&format!("Set Intelligence to {val}."));
            }
        }
        "wisdom" | "wis" => {
            if let Ok(val) = value_str.parse::<u8>()
                && let Ok(mut q) = world.query_one::<&mut core::Attributes>(target)
                && let Some(a) = q.get()
            {
                a.wisdom = val;
                modified = true;
                conn.send_line(&format!("Set Wisdom to {val}."));
            }
        }
        "constitution" | "con" => {
            if let Ok(val) = value_str.parse::<u8>()
                && let Ok(mut q) = world.query_one::<&mut core::Attributes>(target)
                && let Some(a) = q.get()
            {
                a.constitution = val;
                modified = true;
                conn.send_line(&format!("Set Constitution to {val}."));
            }
        }
        "charisma" | "cha" => {
            if let Ok(val) = value_str.parse::<u8>()
                && let Ok(mut q) = world.query_one::<&mut core::Attributes>(target)
                && let Some(a) = q.get()
            {
                a.charisma = val;
                modified = true;
                conn.send_line(&format!("Set Charisma to {val}."));
            }
        }
        _ => {
            conn.send_line(&format!(
                "Setting field '{}' is not supported via this command.",
                field
            ));
        }
    }
    if modified {
        let _ = world.insert(target, (core::Dirty,));
    }
}

// ── Player report management ─────────────────────────────

fn cmd_report(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.is_empty() {
        conn.send_line("Usage: @report list [open|closed] | @report view <id> | @report close <id> [notes] | @report reply <id> <message>");
        return;
    }

    let db = match oxide_server::get_db() {
        Some(d) => d,
        None => {
            conn.send_line("The report system is not available.");
            return;
        }
    };
    let guard = match db.try_lock() {
        Ok(g) => g,
        Err(_) => {
            conn.send_line("The report system is busy.");
            return;
        }
    };

    match parts[0] {
        "list" => cmd_report_list(&guard, conn, parts.get(1).copied()),
        "view" => cmd_report_view(&guard, conn, parts.get(1).copied()),
        "close" => {
            let id = parts.get(1).and_then(|s| s.parse::<i64>().ok());
            match id {
                Some(id) => {
                    let notes = parts.get(2..).map(|s| s.join(" ")).unwrap_or_default();
                    let staff_name = conn
                        .entity()
                        .and_then(|e| {
                            world
                                .query_one::<&core::Name>(e)
                                .ok()
                                .and_then(|mut q| q.get().map(|n| n.0.clone()))
                        })
                        .unwrap_or_else(|| "Unknown".to_string());
                    cmd_report_close(&guard, conn, id, &notes, &staff_name);
                }
                None => conn.send_line("Usage: @report close <id> [notes]"),
            }
        }
        "reply" => {
            let id = parts.get(1).and_then(|s| s.parse::<i64>().ok());
            match id {
                Some(id) => {
                    let msg = parts.get(2..).map(|s| s.join(" ")).unwrap_or_default();
                    if msg.is_empty() {
                        conn.send_line("Usage: @report reply <id> <message>");
                        return;
                    }
                    let staff_name = conn
                        .entity()
                        .and_then(|e| {
                            world
                                .query_one::<&core::Name>(e)
                                .ok()
                                .and_then(|mut q| q.get().map(|n| n.0.clone()))
                        })
                        .unwrap_or_else(|| "Unknown".to_string());
                    cmd_report_reply(&guard, conn, id, &staff_name, &msg);
                }
                None => conn.send_line("Usage: @report reply <id> <message>"),
            }
        }
        _ => conn
            .send_line("Unknown @report subcommand. Try: list, view <id>, close <id>, reply <id>"),
    }
}

fn cmd_report_list(
    guard: &tokio::sync::MutexGuard<'_, oxide_data::Database>,
    conn: &mut dyn Connection,
    filter: Option<&str>,
) {
    let status = match filter {
        Some("closed") => Some("closed"),
        Some("open") | None => Some("open"),
        Some(s) => {
            conn.send_line(&format!("Unknown filter '{s}'. Use 'open' or 'closed'."));
            return;
        }
    };

    let reports = match oxide_data::load_reports(guard.conn(), status) {
        Ok(r) => r,
        Err(e) => {
            conn.send_line(&format!("Error loading reports: {e}"));
            return;
        }
    };

    if reports.is_empty() {
        conn.send_line("No reports found.");
        return;
    }

    for report in &reports {
        let preview = if report.message.chars().count() > 50 {
            let truncated: String = report.message.chars().take(47).collect();
            format!("{truncated}...")
        } else {
            report.message.clone()
        };
        let created_date: String = report.created_at.chars().take(10).collect();
        conn.send_line(&format!(
            "#{}  {:<10}  {}  — {}  {}",
            report.id, report.report_type, preview, report.reporter_name, created_date,
        ));
    }
}

fn cmd_report_view(
    guard: &tokio::sync::MutexGuard<'_, oxide_data::Database>,
    conn: &mut dyn Connection,
    id_str: Option<&str>,
) {
    let id = match id_str.and_then(|s| s.parse::<i64>().ok()) {
        Some(i) => i,
        None => {
            conn.send_line("Usage: @report view <id>");
            return;
        }
    };

    let report = match oxide_data::load_report(guard.conn(), id) {
        Ok(Some(r)) => r,
        Ok(None) => {
            conn.send_line(&format!("Report #{} not found.", id));
            return;
        }
        Err(e) => {
            conn.send_line(&format!("Error loading report: {e}"));
            return;
        }
    };

    conn.send_line(&format!("=== Report #{} ===", report.id));
    conn.send_line(&format!("Type:     {}", report.report_type));
    conn.send_line(&format!("Reporter: {}", report.reporter_name));
    conn.send_line(&format!(
        "Room:     {}",
        report.room_key.as_deref().unwrap_or("N/A")
    ));
    conn.send_line(&format!("Status:   {}", report.status));
    conn.send_line(&format!("Created:  {}", report.created_at));
    conn.send_line(&format!("Updated:  {}", report.updated_at));
    conn.send_line("---");
    conn.send_line(&report.message);
    if !report.staff_notes.is_empty() {
        conn.send_line(&format!("---\nStaff notes: {}", report.staff_notes));
    }
    if let Some(cb) = &report.closed_by {
        conn.send_line(&format!("Closed by: {}", cb));
    }

    let replies = match oxide_data::load_replies_for_report(guard.conn(), id) {
        Ok(r) => r,
        Err(e) => {
            conn.send_line(&format!("Error loading replies: {e}"));
            return;
        }
    };
    if !replies.is_empty() {
        conn.send_line("--- Replies ---");
        for reply in &replies {
            let created_ts: String = reply.created_at.chars().take(19).collect();
            conn.send_line(&format!(
                "[{}] {}: {}",
                created_ts, reply.staff_name, reply.message
            ));
        }
    }
}

fn cmd_report_close(
    guard: &tokio::sync::MutexGuard<'_, oxide_data::Database>,
    conn: &mut dyn Connection,
    id: i64,
    notes: &str,
    staff_name: &str,
) {
    match oxide_data::update_report_status(guard.conn(), id, "closed", notes, Some(staff_name)) {
        Ok(()) => conn.send_line(&format!("Report #{} closed.", id)),
        Err(e) => {
            tracing::error!(report_id = id, error = %e, "Failed to close player report");
            conn.send_line(&format!("Error closing report: {e}"));
        }
    }
}

fn cmd_report_reply(
    guard: &tokio::sync::MutexGuard<'_, oxide_data::Database>,
    conn: &mut dyn Connection,
    id: i64,
    staff_name: &str,
    message: &str,
) {
    match oxide_data::add_report_reply(guard.conn(), id, staff_name, message) {
        Ok(()) => conn.send_line(&format!("Reply added to report #{}.", id)),
        Err(e) => {
            tracing::error!(report_id = id, error = %e, "Failed to add reply to player report");
            conn.send_line(&format!("Error adding reply: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::general::cmd_help;
    use super::super::test_helpers::*;
    use super::*;
    use oxide_core::{Position, Room};

    #[test]
    fn test_switch_command_success() {
        let _guard = init_test_templates();
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        let mob = world.spawn((
            Position::new(room_a),
            core::Name::new("Goblin Guard"),
            core::Npc::new("goblin"),
        ));

        cmd_switch(&mut world, &mut conn, "switch", "goblin", &conn_reg);

        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You possess the body of Goblin Guard."))
        );

        assert_eq!(conn.entity(), Some(mob));

        let is_switched = world
            .query_one::<&core::Switched>(mob)
            .ok()
            .and_then(|mut q| q.get().map(|s| s.original_entity))
            == Some(player);
        assert!(is_switched);
    }

    #[test]
    fn test_switch_command_not_npc() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        let _other_player = world.spawn((
            Position::new(room_a),
            core::Name::new("Bob"),
            core::Player::new(1),
        ));

        cmd_switch(&mut world, &mut conn, "switch", "bob", &conn_reg);

        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("No such mob in this room."))
        );

        assert_eq!(conn.entity(), Some(player));
    }

    #[test]
    fn test_return_command_when_switched() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        let mob = world.spawn((
            Position::new(room_a),
            core::Name::new("Goblin Guard"),
            core::Npc::new("goblin"),
            core::Switched {
                original_entity: player,
            },
        ));

        conn.set_entity(mob);

        cmd_return(&mut world, &mut conn, "return", "", &conn_reg);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| {
            l.contains("You release control of Goblin Guard and return to your original form.")
        }));

        assert_eq!(conn.entity(), Some(player));

        let still_switched = world
            .query_one::<&core::Switched>(mob)
            .is_ok_and(|mut q| q.get().is_some());
        assert!(!still_switched);
    }

    #[test]
    fn test_return_command_when_not_switched() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        cmd_return(&mut world, &mut conn, "return", "", &conn_reg);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You are not switched.")));

        assert_eq!(conn.entity(), Some(player));
    }

    #[test]
    fn test_help_topics_and_filtering() {
        let mut dispatch = oxide_server::CommandDispatch::new();
        dispatch.register(oxide_server::Command {
            name: "help",
            aliases: &[],
            access: core::AccessLevel::Player,
            topic: "General",
            help: oxide_server::CommandHelp {
                short: "Help command description",
                body: None,
            },
            handler: |w, c, n, a, r| cmd_help(w, c, n, a, r),
        });
        dispatch.register(oxide_server::Command {
            name: "look",
            aliases: &[],
            access: core::AccessLevel::Player,
            topic: "General",
            help: oxide_server::CommandHelp {
                short: "look description",
                body: None,
            },
            handler: |_, _, _, _, _| {},
        });
        dispatch.register(oxide_server::Command {
            name: "goto",
            aliases: &[],
            access: core::AccessLevel::Immortal,
            topic: "Immortal",
            help: oxide_server::CommandHelp {
                short: "goto description",
                body: None,
            },
            handler: |_, _, _, _, _| {},
        });
        dispatch.register(oxide_server::Command {
            name: "@dig",
            aliases: &[],
            access: core::AccessLevel::Builder,
            topic: "Builder",
            help: oxide_server::CommandHelp {
                short: "dig description",
                body: None,
            },
            handler: |_, _, _, _, _| {},
        });
        dispatch.register(oxide_server::Command {
            name: "shutdown",
            aliases: &[],
            access: core::AccessLevel::Admin,
            topic: "Admin",
            help: oxide_server::CommandHelp {
                short: "Shutdown description",
                body: None,
            },
            handler: |_, _, _, _, _| {},
        });
        dispatch.register(oxide_server::Command {
            name: "shout",
            aliases: &[],
            access: core::AccessLevel::Player,
            topic: "Communication",
            help: oxide_server::CommandHelp {
                short: "Shout description",
                body: None,
            },
            handler: |_, _, _, _, _| {},
        });
        dispatch.register(oxide_server::Command {
            name: "kill",
            aliases: &[],
            access: core::AccessLevel::Player,
            topic: "Combat",
            help: oxide_server::CommandHelp {
                short: "Kill description",
                body: None,
            },
            handler: |_, _, _, _, _| {},
        });
        let _ = oxide_server::set_commands(dispatch);

        let mut world = World::new();
        let mut conn = MockConnection::new();
        let conn_reg = ConnectionRegistry::new();

        conn.set_access_level(core::AccessLevel::Player);
        cmd_help(&mut world, &mut conn, "help", "", &conn_reg);
        let lines = conn.take_lines();

        assert!(lines.iter().any(|l| l.contains("Available Topics")));
        assert!(lines.iter().any(|l| l.contains("General")));
        assert!(!lines.iter().any(|l| l.contains("Builder")));
        assert!(!lines.iter().any(|l| l.contains("Immortal")));

        cmd_help(&mut world, &mut conn, "help", "goto", &conn_reg);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("No help found for 'goto'."))
        );

        conn.set_access_level(core::AccessLevel::Builder);
        cmd_help(&mut world, &mut conn, "help", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("Builder")));
        assert!(!lines.iter().any(|l| l.contains("Immortal")));

        cmd_help(&mut world, &mut conn, "help", "@dig", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("@dig")));

        conn.set_access_level(core::AccessLevel::Immortal);
        cmd_help(&mut world, &mut conn, "help", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("Builder")));
        assert!(lines.iter().any(|l| l.contains("Immortal")));

        // Partial topic match: "gen" -> "General Commands:"
        conn.set_access_level(core::AccessLevel::Player);
        cmd_help(&mut world, &mut conn, "help", "gen", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("General Commands:")));
        assert!(lines.iter().any(|l| l.contains("look")));

        // Ambiguous topic match: "co" matches "Combat" and "Communication"
        cmd_help(&mut world, &mut conn, "help", "co", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| {
            l.contains("Help topic 'co' is ambiguous. Matching topics: Combat, Communication")
        }));

        // Exact command match: "look"
        cmd_help(&mut world, &mut conn, "help", "look", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("look - look description")));

        // Partial command match: "loo" -> matches "look"
        cmd_help(&mut world, &mut conn, "help", "loo", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("look - look description")));

        // Access level filtering: normal player typing "shou" matches "shout"
        cmd_help(&mut world, &mut conn, "help", "shou", &conn_reg);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("shout - Shout description"))
        );

        // Admin typing "shut" matches "shutdown"
        conn.set_access_level(core::AccessLevel::Admin);
        cmd_help(&mut world, &mut conn, "help", "shut", &conn_reg);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("shutdown - Shutdown description"))
        );

        // Contextual room command with partial match
        let room = world.spawn(());
        let player = world.spawn((core::Position { room },));
        conn.set_entity(player);
        let mut room_cmds = core::EntityCommands::new();
        room_cmds.add("pull", "script.rhai", "Pull the lever to open door");
        world.insert(room, (room_cmds,)).unwrap();

        cmd_help(&mut world, &mut conn, "help", "pu", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("pull (Room Command)")));
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Pull the lever to open door"))
        );
    }

    #[test]
    fn test_olc_commands_integration() {
        let _guard = init_test_templates();
        let mut world = World::new();
        let mut conn = MockConnection::new();
        conn.set_access_level(core::AccessLevel::Builder);
        let conn_reg = ConnectionRegistry::new();

        let registry = core::templates::TemplateRegistry::new();
        oxide_server::init_templates_for_test(registry);

        cmd_area(
            &mut world,
            &mut conn,
            "area",
            "create test_area Test Area",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Area 'test_area' created in-memory."))
        );

        let templates = oxide_server::get_templates().unwrap();
        assert!(templates.areas.contains_key("test_area"));
        drop(templates);

        let start_room_key = "test_area:start".to_string();
        let current_room = world.spawn((
            Room::new("Start Room", "Starting point."),
            core::RoomFlags::default(),
            core::RoomKey(start_room_key.clone()),
            core::ScriptParams::default(),
            core::RoomTags::new(Vec::new()),
            core::RoomExits(Vec::new()),
        ));
        let player = world.spawn((core::Position::new(current_room),));
        conn.set_entity(player);

        let _ = oxide_server::update_templates(|reg| {
            if let Some(area) = reg.areas.get_mut("test_area") {
                area.spawns.push(core::templates::SpawnEntry {
                    room: "start".to_string(),
                    label: "Starting Point".to_string(),
                    description: "Test start room.".to_string(),
                    allowed_races: Vec::new(),
                    allowed_classes: Vec::new(),
                    allowed_alignments: Vec::new(),
                });
                area.rooms.insert(
                    "start".to_string(),
                    core::templates::RoomTemplate {
                        id: "start".to_string(),
                        area: "test_area".to_string(),
                        name: "Start Room".to_string(),
                        description: "Starting point.".to_string(),
                        exits: std::collections::HashMap::new(),
                        portals: Vec::new(),
                        flags: Vec::new(),
                        content: core::templates::RoomContent {
                            mobs: Vec::new(),
                            items: Vec::new(),
                        },
                        allow_revive: false,
                        no_weather: false,
                        exclude_weather: Vec::new(),
                        additional_weather: std::collections::HashMap::new(),
                        z: None,
                        sector: None,
                        script: None,
                        params: std::collections::HashMap::new(),
                    },
                );
            }
        });

        cmd_dig(
            &mut world,
            &mut conn,
            "dig",
            "east chamber The Chamber",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You dig east and create room 'The Chamber'"))
        );

        let templates = oxide_server::get_templates().unwrap();
        let area = templates.areas.get("test_area").unwrap();
        assert!(area.rooms.contains_key("chamber"));
        let start_room_tpl = area.rooms.get("start").unwrap();
        assert!(start_room_tpl.exits.contains_key("east"));
        let dug_room_tpl = area.rooms.get("chamber").unwrap();
        assert!(dug_room_tpl.exits.contains_key("west"));
        drop(templates);

        let dug_room_entity = world
            .query::<(core::Entity, &core::RoomKey)>()
            .iter()
            .find(|(_, key)| key.0 == "test_area:chamber")
            .map(|(r, _)| r)
            .unwrap();
        let player_ent = conn.entity().unwrap();
        let mut q_pos = world.query_one::<&mut core::Position>(player_ent).unwrap();
        q_pos.get().unwrap().room = dug_room_entity;
        drop(q_pos);

        cmd_set(
            &mut world,
            &mut conn,
            "set",
            "room name The Grand Chamber",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Set room name to 'The Grand Chamber'"))
        );

        cmd_desc(
            &mut world,
            &mut conn,
            "desc",
            "A very large grand chamber.",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Room description updated."))
        );

        let templates = oxide_server::get_templates().unwrap();
        let area = templates.areas.get("test_area").unwrap();
        let chamber_tpl = area.rooms.get("chamber").unwrap();
        assert_eq!(chamber_tpl.name, "The Grand Chamber");
        assert_eq!(chamber_tpl.description, "A very large grand chamber.");
        drop(templates);

        cmd_validate(&mut world, &mut conn, "validate", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Validation complete: 0 errors found."))
        );

        cmd_area(&mut world, &mut conn, "area", "delete test_area", &conn_reg);
        let lines = conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Area 'test_area' deleted."))
        );

        let templates = oxide_server::get_templates().unwrap();
        assert!(!templates.areas.contains_key("test_area"));
    }

    #[test]
    fn test_olc_requires_preview_and_stages_edits() {
        let _guard = init_test_templates();
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "oxide_olc_staging_{}_{}",
            std::process::id(),
            unique
        ));
        std::fs::create_dir_all(dir.join("areas/vale/rooms")).unwrap();
        std::fs::create_dir_all(dir.join("items")).unwrap();
        std::fs::write(
            dir.join("areas/vale/area.toml"),
            "id = \"vale\"\nname = \"Vale\"\ndescription = \"\"\n[[spawns]]\nroom = \"square\"\nlabel = \"Square\"\ndescription = \"Start\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("areas/vale/rooms/square.toml"),
            "id = \"square\"\narea = \"vale\"\nname = \"Town Square\"\ndescription = \"Committed desc\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("items/mug.toml"),
            "id = \"mug\"\nname = \"Wooden Mug\"\ndescription = \"A mug\"\nitem_type = \"misc\"\n",
        )
        .unwrap();

        struct TestDirCleanup(std::path::PathBuf);
        impl Drop for TestDirCleanup {
            fn drop(&mut self) {
                TEST_CONTENT_DIR.with(|c| *c.borrow_mut() = None);
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = TestDirCleanup(dir.clone());
        TEST_CONTENT_DIR.with(|c| *c.borrow_mut() = Some(dir.clone()));

        let mut live_world = World::new();
        let void_room = core::ensure_void_room(&mut live_world);
        let live_square = live_world.spawn((
            Room::new("Town Square", "Committed desc"),
            core::RoomFlags::default(),
            core::RoomKey("vale:square".into()),
            core::Position::new(void_room),
        ));
        let (reg, _) = core::content::load_registry(&dir);
        oxide_server::init_templates_for_test(reg);

        let live_player = live_world.spawn((
            core::Position::new(live_square),
            core::Name::new("BuilderOne"),
            core::Player::new(1),
            AccessLevel::Builder,
        ));
        let mut live_reg = ConnectionRegistry::new();
        let mut conn = MockConnection::new();
        conn.set_access_level(AccessLevel::Builder);
        conn.set_entity(live_player);

        // 1. Live mode refuses OLC content edits cleanly.
        cmd_desc(
            &mut live_world,
            &mut conn,
            "@desc",
            "Should not edit live",
            &live_reg,
        );
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("@preview enter")));
        assert!(
            std::fs::read_to_string(dir.join("areas/vale/rooms/square.toml"))
                .unwrap()
                .contains("Committed desc")
        );

        // 2. `@preview enter` queues action and transitions into isolated PreviewWorld.
        cmd_preview(&mut live_world, &mut conn, "@preview", "enter", &live_reg);
        assert_eq!(
            conn.take_preview_action(),
            Some(oxide_server::PreviewAction::Enter)
        );
        oxide_server::preview::enter_preview(&mut live_world, &mut live_reg, &mut conn, &dir)
            .unwrap();
        assert!(conn.is_in_preview());

        // 3. In preview mode, `@desc`, `@dig`, `@item create`, `@item delete` stage into `.staging/`.
        let mut dummy_world = World::new();
        let dummy_reg = ConnectionRegistry::new();
        // Run OLC mutations using a temporary preview world snapshot & matching `world` for `@desc` / `@dig`.
        let (prev_reg, _) = oxide_server::api::staging::load_merged_registry_sync(&dir).unwrap();
        let prev_square = prev_reg
            .find_room_by_key(&dummy_world, "vale:square")
            .unwrap_or_else(|| {
                dummy_world.spawn((
                    Room::new("Town Square", "Committed desc"),
                    core::RoomFlags::default(),
                    core::RoomKey("vale:square".into()),
                    core::ScriptParams::default(),
                    core::RoomTags::new(Vec::new()),
                    core::RoomExits(Vec::new()),
                ))
            });
        let prev_player = dummy_world.spawn((
            core::Position::new(prev_square),
            core::Name::new("BuilderOne"),
            AccessLevel::Builder,
        ));
        let saved_preview_ent = conn.entity().unwrap();
        conn.set_entity(prev_player);

        cmd_desc(
            &mut dummy_world,
            &mut conn,
            "@desc",
            "Staged preview desc",
            &dummy_reg,
        );
        assert!(
            std::fs::read_to_string(dir.join(".staging/areas/vale/rooms/square.toml"))
                .unwrap()
                .contains("Staged preview desc")
        );
        assert!(
            std::fs::read_to_string(dir.join("areas/vale/rooms/square.toml"))
                .unwrap()
                .contains("Committed desc")
        );

        cmd_dig(
            &mut dummy_world,
            &mut conn,
            "@dig",
            "north garden North Garden",
            &dummy_reg,
        );
        assert!(dir.join(".staging/areas/vale/rooms/garden.toml").is_file());
        assert!(!dir.join("areas/vale/rooms/garden.toml").exists());

        cmd_item(
            &mut dummy_world,
            &mut conn,
            "@item",
            "create lantern Brass Lantern",
            &dummy_reg,
        );
        assert!(dir.join(".staging/items/lantern.toml").is_file());
        assert!(!dir.join("items/lantern.toml").exists());

        cmd_item(
            &mut dummy_world,
            &mut conn,
            "@item",
            "delete mug",
            &dummy_reg,
        );
        assert!(dir.join("items/mug.toml").is_file());
        assert!(
            std::fs::read_to_string(dir.join(".staging/tombstones.json"))
                .unwrap()
                .contains("items/mug.toml")
        );

        // Live TEMPLATES remained untouched by preview edits.
        let live_tpls = oxide_server::get_templates().unwrap();
        assert!(!live_tpls.items.contains_key("lantern"));
        assert!(live_tpls.items.contains_key("mug"));
        drop(live_tpls);

        conn.set_entity(saved_preview_ent);
        oxide_server::preview::exit_preview(&mut live_world, &mut live_reg, &mut conn, false)
            .unwrap();
    }

    #[test]
    fn test_track2_staff_commands_wizin_desc_locate_slay_purge() {
        let mut world = World::new();
        let room = world.spawn((
            core::Room::new("Watchtower", "{red}Flickering{/} shadows."),
            core::RoomKey("starting_vale:watchtower".to_string()),
            core::FloorItems(Vec::new()),
        ));
        let staff = world.spawn((
            core::Player::new(1),
            core::Name::new("Staffer"),
            core::Position::new(room),
            AccessLevel::Immortal,
            core::Health::new(100),
            core::Inventory::new(),
        ));
        let mut conn = MockConnection::new();
        conn.set_entity(staff);
        conn.set_access_level(AccessLevel::Immortal);
        let registry = ConnectionRegistry::new();

        // wizin: set level, check status, turn off.
        cmd_wizin(&mut world, &mut conn, "wizin", "2", &registry);
        let out = conn.take_lines().join("\n");
        assert!(
            out.contains("2") || out.contains("Builder"),
            "wizin 2: {out}"
        );

        cmd_wizin(&mut world, &mut conn, "wizin", "status", &registry);
        let out = conn.take_lines().join("\n");
        assert!(
            out.contains("2") || out.contains("Builder"),
            "wizin status: {out}"
        );

        cmd_wizin(&mut world, &mut conn, "wizin", "off", &registry);
        let wizin_lvl = world
            .query_one::<&core::Wizin>(staff)
            .ok()
            .and_then(|mut q| q.get().map(|w| w.0))
            .unwrap_or(0);
        assert_eq!(wizin_lvl, 0);
        let _ = conn.take_lines();

        // @desc show & raw preserve color tag in raw mode.
        cmd_desc(&mut world, &mut conn, "@desc", "show", &registry);
        let show_out = conn.take_lines().join("\n");
        assert!(show_out.contains("shadows"), "@desc show: {show_out}");

        cmd_desc(&mut world, &mut conn, "@desc", "raw", &registry);
        let raw_out = conn.take_lines().join("\n");
        assert!(
            raw_out.contains("{red}Flickering{/}"),
            "@desc raw should preserve tags:\n{raw_out}"
        );

        // @locate finds both floor item and item inside a container.
        let floor_gem = world.spawn((core::Item::new("ruby_gem"), core::Name::new("ruby gem")));
        let bag_coin = world.spawn((core::Item::new("gold_coin"), core::Name::new("shiny coin")));
        let bag = world.spawn((
            core::Item::new("leather_bag"),
            core::Name::new("leather bag"),
            core::components::ItemContainer {
                contents: vec![bag_coin],
                capacity_weight: 50.0,
                max_items: 10,
                weight_reduction_pct: 0,
                is_closed: false,
                is_locked: false,
                key_template_id: None,
            },
        ));
        world
            .insert(room, (core::FloorItems(vec![floor_gem, bag]),))
            .unwrap();

        cmd_locate(&mut world, &mut conn, "@locate", "item ruby_gem", &registry);
        let loc_floor = conn.take_lines().join("\n");
        assert!(
            loc_floor.contains("Watchtower") && loc_floor.contains("starting_vale:watchtower"),
            "@locate floor item: {loc_floor}"
        );

        cmd_locate(
            &mut world,
            &mut conn,
            "@locate",
            "item gold_coin",
            &registry,
        );
        let loc_cont = conn.take_lines().join("\n");
        assert!(
            loc_cont.contains("leather bag"),
            "@locate container item: {loc_cont}"
        );

        // slay kills a mob in the room, and purge despawns remaining mobs/items without touching staff.
        let goblin = world.spawn((
            core::Npc::new("goblin"),
            core::Name::new("goblin"),
            core::Position::new(room),
            core::Health::new(20),
            core::Attributes::default(),
            core::CombatStats::default(),
        ));
        cmd_slay(&mut world, &mut conn, "slay", "goblin", &registry);
        let slay_out = conn.take_lines().join("\n");
        assert!(slay_out.contains("slay"), "slay output: {slay_out}");
        assert!(!world.contains(goblin), "slain mob should be despawned");

        let rat = world.spawn((
            core::Npc::new("rat"),
            core::Name::new("sewer rat"),
            core::Position::new(room),
            core::Health::new(5),
        ));
        cmd_purge(&mut world, &mut conn, "purge", "all", &registry);
        let _ = conn.take_lines();
        assert!(!world.contains(rat), "purge all should remove mob");
        assert!(world.contains(staff), "purge all must never remove players");
    }

    #[test]
    fn test_track3_force_switched_rank_guard_stat_self_and_purge_scenery_corpses() {
        let mut world = World::new();
        let room = world.spawn((
            core::Room::new("Square", "A cobbled square."),
            core::RoomKey("vale:square".to_string()),
            core::FloorItems(Vec::new()),
        ));
        let imm = world.spawn((
            core::Player::new(1),
            core::Name::new("Imm"),
            core::Position::new(room),
            AccessLevel::Immortal,
        ));
        let admin = world.spawn((
            core::Player::new(2),
            core::Name::new("BossAdmin"),
            core::Position::new(room),
            AccessLevel::Admin,
        ));
        let possessed_mob = world.spawn((
            core::Npc::new("guard"),
            core::Name::new("town guard"),
            core::Position::new(room),
            core::Switched {
                original_entity: admin,
            },
        ));
        let mut conn = MockConnection::new();
        conn.set_entity(imm);
        conn.set_access_level(AccessLevel::Immortal);
        let registry = ConnectionRegistry::new();

        // force must check rank through Switched original_entity (no privilege escalation).
        cmd_force(&mut world, &mut conn, "force", "guard look", &registry);
        let force_out = conn.take_lines().join("\n");
        assert!(
            force_out.contains("equal or higher rank"),
            "expected rank rejection on possessed admin mob: {force_out}"
        );
        assert!(world.contains(possessed_mob));

        // stat self resolves to conn.entity() without duplicate (ID: ...).
        cmd_stat(&mut world, &mut conn, "stat", "self", &registry);
        let stat_out = conn.take_lines().join("\n");
        assert!(
            stat_out.contains("Imm"),
            "stat self should show Imm: {stat_out}"
        );
        assert!(
            !stat_out.contains("(ID:"),
            "stat should not duplicate entity ID: {stat_out}"
        );

        // purge all removes corpses & regular floor items, preserves fixed/unlisted scenery.
        let corpse = world.spawn((
            core::Corpse {
                owner: None,
                owner_db_id: None,
                created_at: std::time::Instant::now(),
                decay_secs: 300,
                lootable_by: core::LootRule::Public,
                faction_id: None,
                death_xp_lost: 0,
            },
            core::Name::new("corpse of goblin"),
            core::Position::new(room),
        ));
        let junk = world.spawn((core::Item::new("pebble"), core::Name::new("pebble")));
        let scenery = world.spawn((
            core::Item::new("plaque"),
            core::Name::new("brass plaque"),
            core::components::ItemFlags {
                fixed: true,
                flags: vec!["unlisted".to_string()],
            },
        ));
        world
            .insert(room, (core::FloorItems(vec![junk, scenery]),))
            .unwrap();

        cmd_purge(&mut world, &mut conn, "purge", "all", &registry);
        let purge_out = conn.take_lines().join("\n");
        assert!(!world.contains(corpse), "purge all should remove corpses");
        assert!(
            !world.contains(junk),
            "purge all should remove normal items"
        );
        assert!(
            world.contains(scenery),
            "purge all must preserve fixed/unlisted scenery items"
        );
        assert!(
            purge_out.contains("scenery item(s) preserved"),
            "expected preserved scenery notice: {purge_out}"
        );
        assert!(
            world.contains(possessed_mob),
            "purge must skip possessed mobs"
        );
    }
}
