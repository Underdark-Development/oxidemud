use std::borrow::Cow;

use crate::connection::Connection;
use crate::registry::ConnectionRegistry;
use oxide_core::World;

pub type CommandFn = fn(&mut World, &mut dyn Connection, &str, &str, &ConnectionRegistry);

pub use oxide_core::AccessLevel;

/// Expands leading punctuation shortcuts into standard commands without requiring a space.
///
/// Supported prefix shortcuts:
/// - `'` or `"` → `say <rest>`
/// - `,` or `:` → `emote <rest>`
/// - `/` → `recall <rest>`
/// - `?` → `help <rest>`
/// - `;` → `gtell <rest>`
/// - `.` → `gossip <rest>`
/// - `>` → `tell <rest>`
/// - `<` → `reply <rest>`
/// - Channel shortcuts defined in `default_channel_defs()` (e.g. `=`, `[`)
pub fn apply_command_shortcuts(input: &str) -> Cow<'_, str> {
    if input.is_empty() {
        return Cow::Borrowed(input);
    }

    let first = input.chars().next().unwrap();
    let rest = input[first.len_utf8()..].trim_start();

    match first {
        '\'' | '"' => Cow::Owned(if rest.is_empty() {
            "say".into()
        } else {
            format!("say {rest}")
        }),
        ',' | ':' => Cow::Owned(if rest.is_empty() {
            "emote".into()
        } else {
            format!("emote {rest}")
        }),
        '/' => Cow::Owned(if rest.is_empty() {
            "recall".into()
        } else {
            format!("recall {rest}")
        }),
        '?' => Cow::Owned(if rest.is_empty() {
            "help".into()
        } else {
            format!("help {rest}")
        }),
        ';' => Cow::Owned(if rest.is_empty() {
            "gtell".into()
        } else {
            format!("gtell {rest}")
        }),
        '.' => Cow::Owned(if rest.is_empty() {
            "gossip".into()
        } else {
            format!("gossip {rest}")
        }),
        '>' => Cow::Owned(if rest.is_empty() {
            "tell".into()
        } else {
            format!("tell {rest}")
        }),
        '<' => Cow::Owned(if rest.is_empty() {
            "reply".into()
        } else {
            format!("reply {rest}")
        }),
        _ => {
            for ch in oxide_core::default_channel_defs() {
                if ch.shortcut.is_empty() {
                    continue;
                }
                if input.starts_with(&ch.shortcut) {
                    let rest = input[ch.shortcut.len()..].trim_start();
                    return Cow::Owned(if rest.is_empty() {
                        ch.id.clone()
                    } else {
                        format!("{} {}", ch.id, rest)
                    });
                }
            }
            Cow::Borrowed(input)
        }
    }
}

pub struct CommandHelp {
    pub short: &'static str,
    pub body: Option<&'static str>,
}

pub struct Command {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub access: AccessLevel,
    pub topic: &'static str,
    pub help: CommandHelp,
    pub handler: CommandFn,
}

pub struct CommandDispatch {
    pub commands: Vec<Command>,
    exact_only: std::collections::HashSet<&'static str>,
}

impl CommandDispatch {
    pub fn new() -> Self {
        CommandDispatch {
            commands: Vec::new(),
            exact_only: std::collections::HashSet::new(),
        }
    }

    pub fn register(&mut self, command: Command) {
        self.commands.push(command);
    }

    /// Register a command that requires an exact name/alias match (never prefix-matched).
    pub fn register_exact(&mut self, command: Command) {
        self.exact_only.insert(command.name);
        self.commands.push(command);
    }

    pub fn execute(
        &self,
        world: &mut World,
        conn: &mut dyn Connection,
        input: &str,
        registry: &ConnectionRegistry,
    ) {
        if let Some(entity) = conn.entity() {
            let eff_ent = oxide_core::resolve_original_entity(world, entity);
            if let Ok(mut q) = world.query_one::<&AccessLevel>(eff_ent) {
                if let Some(&level) = q.get() {
                    conn.set_access_level(level);
                }
            }
        }

        let input = input.trim();

        if input.is_empty() {
            return;
        }

        if let Some(entity) = conn.entity() {
            let _ = world.insert(
                entity,
                (oxide_core::LastActivity(std::time::Instant::now()),),
            );
        }
        crate::record_player_command();

        let rewritten = apply_command_shortcuts(input);
        let input = rewritten.as_ref();

        let (name, args) = match input.find(char::is_whitespace) {
            Some(pos) => (&input[..pos], input[pos..].trim()),
            None => (input, ""),
        };

        let mut is_unconscious = false;
        if let Some(entity) = conn.entity() {
            if let Ok(mut q) = world.query_one::<&oxide_core::Health>(entity) {
                if let Some(hp) = q.get() {
                    if hp.current <= 0 {
                        is_unconscious = true;
                    }
                }
            }
            if !is_unconscious {
                if let Ok(mut q) = world.query_one::<&oxide_core::PlayerState>(entity) {
                    if let Some(oxide_core::PlayerState::Resting(
                        oxide_core::RestState::Unconscious,
                    )) = q.get()
                    {
                        is_unconscious = true;
                    }
                }
            }
        }

        // Entity commands take precedence over player aliases so room/item
        // script interactions cannot be shadowed (gated when unconscious).
        if !is_unconscious {
            if let Some(entity) = conn.entity() {
                if check_entity_command(world, entity, name, args) {
                    return;
                }
            }
        }

        // Resolve player-defined aliases before consciousness checks so the
        // resolved command is what gets gated. Aliases are case-insensitive
        // and may carry fixed arguments (e.g. `alias gob get orb`).
        let resolved = conn.entity().and_then(|entity| {
            let mut q = world.query_one::<&oxide_core::Aliases>(entity).ok()?;
            q.get().and_then(|a| a.resolve(name)).map(str::to_string)
        });
        let (name, args): (String, String) = if let Some(value) = resolved {
            let (alias_cmd, alias_args) = match value.find(char::is_whitespace) {
                Some(pos) => (&value[..pos], value[pos..].trim()),
                None => (value.as_str(), ""),
            };
            let combined = match (alias_args.is_empty(), args.is_empty()) {
                (true, _) => args.to_string(),
                (false, true) => alias_args.to_string(),
                (false, false) => format!("{alias_args} {args}"),
            };
            (alias_cmd.to_string(), combined)
        } else {
            (name.to_string(), args.to_string())
        };

        if is_unconscious {
            let cmd_name = name.to_lowercase();
            if cmd_name != "quit"
                && cmd_name != "score"
                && cmd_name != "help"
                && cmd_name != "commands"
                && cmd_name != "die"
            {
                conn.send_line("You are unconscious and cannot do that.");
                return;
            }
        }

        let dynamic_skill =
            oxide_core::with_dynamic_skills(|reg| reg.find_direct_command(&name).cloned());
        if let Some(skill) = dynamic_skill {
            if let Some(entity) = conn.entity() {
                match check_command_restrictions(world, entity, None, false, &skill.restrictions) {
                    Ok(()) => {
                        if let Some(bridge) = oxide_core::get_scripting_bridge() {
                            let _ =
                                bridge.execute_script_skill(&skill.script, entity, &args, world);
                            return;
                        }
                    }
                    Err(msg) => {
                        conn.send_line(&msg);
                        return;
                    }
                }
            }
        }

        if let Some(cmd) = self.find(&name) {
            let is_switched_return = cmd.name == "return"
                && conn.entity().is_some_and(|e| {
                    world
                        .query_one::<&oxide_core::Switched>(e)
                        .is_ok_and(|mut q| q.get().is_some())
                });
            if !is_switched_return && conn.access_level() < cmd.access {
                conn.send_line("Huh? Type 'help' for a list of commands.");
                return;
            }
            (cmd.handler)(world, conn, &name, &args, registry);
        } else if let Some(entity) = conn.entity() {
            if let Some(templates) = crate::get_templates() {
                let learned_ids: Vec<String> = world
                    .query_one::<&oxide_core::LearnedSkills>(entity)
                    .ok()
                    .and_then(|mut q| {
                        q.get()
                            .map(|ls| ls.skills.keys().cloned().collect::<Vec<_>>())
                    })
                    .unwrap_or_default();
                if !learned_ids.is_empty() {
                    if let Ok(skill_id) = templates.resolve_skill(&name, Some(&learned_ids)) {
                        if let Some(skill) = templates.get_skill(&skill_id) {
                            if skill.is_spell {
                                conn.send_line("You must use 'cast' to cast that spell.");
                                return;
                            }
                            if skill.is_passive() {
                                conn.send_line(
                                    "That is a passive skill and triggers automatically.",
                                );
                                return;
                            }
                            if let Some(use_cmd) = self.find("use") {
                                let forwarded = if args.is_empty() {
                                    skill.id.clone()
                                } else {
                                    format!("{} {}", skill.id, args)
                                };
                                (use_cmd.handler)(world, conn, "use", &forwarded, registry);
                                return;
                            }
                        }
                    }
                }
            }
            conn.send_line("Huh? Type 'help' for a list of commands.");
        } else {
            conn.send_line("Huh? Type 'help' for a list of commands.");
        }
    }

    /// Returns commands grouped by topic in registration order.
    pub fn help_groups(&self) -> Vec<(&'static str, Vec<&Command>)> {
        let mut groups: Vec<(&'static str, Vec<&Command>)> = Vec::new();
        for cmd in &self.commands {
            if let Some(group) = groups.iter_mut().find(|(t, _)| *t == cmd.topic) {
                group.1.push(cmd);
            } else {
                groups.push((cmd.topic, vec![cmd]));
            }
        }
        groups
    }

    pub fn find(&self, name: &str) -> Option<&Command> {
        let name = name.to_ascii_lowercase();
        // 1. Exact alias match — short aliases always take precedence
        if let Some(cmd) = self
            .commands
            .iter()
            .find(|cmd| cmd.aliases.iter().any(|a| a.eq_ignore_ascii_case(&name)))
        {
            return Some(cmd);
        }
        // 2. Exact name match
        if let Some(cmd) = self
            .commands
            .iter()
            .find(|cmd| cmd.name.eq_ignore_ascii_case(&name))
        {
            return Some(cmd);
        }
        // 3. Prefix name match (skipped for exact_only commands)
        if let Some(cmd) = self.commands.iter().find(|cmd| {
            !self.exact_only.contains(cmd.name) && cmd.name.to_ascii_lowercase().starts_with(&name)
        }) {
            return Some(cmd);
        }
        // 4. Prefix alias match (lowest priority; skipped for exact_only commands)
        self.commands.iter().find(|cmd| {
            !self.exact_only.contains(cmd.name)
                && cmd
                    .aliases
                    .iter()
                    .any(|a| a.to_ascii_lowercase().starts_with(&name))
        })
    }

    pub fn find_accessible_exact(&self, name: &str, access: AccessLevel) -> Option<&Command> {
        let name = name.to_ascii_lowercase();
        // 1. Exact alias match
        if let Some(cmd) = self.commands.iter().find(|cmd| {
            access >= cmd.access && cmd.aliases.iter().any(|a| a.eq_ignore_ascii_case(&name))
        }) {
            return Some(cmd);
        }
        // 2. Exact name match
        self.commands
            .iter()
            .find(|cmd| access >= cmd.access && cmd.name.eq_ignore_ascii_case(&name))
    }

    pub fn find_accessible(&self, name: &str, access: AccessLevel) -> Option<&Command> {
        let name = name.to_ascii_lowercase();
        // 1. Exact alias match — short aliases always take precedence
        if let Some(cmd) = self.commands.iter().find(|cmd| {
            access >= cmd.access && cmd.aliases.iter().any(|a| a.eq_ignore_ascii_case(&name))
        }) {
            return Some(cmd);
        }
        // 2. Exact name match
        if let Some(cmd) = self
            .commands
            .iter()
            .find(|cmd| access >= cmd.access && cmd.name.eq_ignore_ascii_case(&name))
        {
            return Some(cmd);
        }
        // 3. Prefix name match (skipped for exact_only commands)
        if let Some(cmd) = self.commands.iter().find(|cmd| {
            !self.exact_only.contains(cmd.name)
                && access >= cmd.access
                && cmd.name.to_ascii_lowercase().starts_with(&name)
        }) {
            return Some(cmd);
        }
        // 4. Prefix alias match (lowest priority; skipped for exact_only commands)
        self.commands.iter().find(|cmd| {
            !self.exact_only.contains(cmd.name)
                && access >= cmd.access
                && cmd
                    .aliases
                    .iter()
                    .any(|a| a.to_ascii_lowercase().starts_with(&name))
        })
    }
}

impl Default for CommandDispatch {
    fn default() -> Self {
        Self::new()
    }
}

pub fn check_command_restrictions(
    world: &mut World,
    actor: oxide_core::Entity,
    target_entity: Option<oxide_core::Entity>,
    is_equipped: bool,
    restr: &oxide_core::CommandRestrictions,
) -> Result<(), String> {
    if restr.requires_equipped && !is_equipped {
        return Err(restr
            .rejection_message
            .clone()
            .unwrap_or_else(|| "You must equip that item to use that ability.".to_string()));
    }

    if restr.min_level > 0 {
        let level = world
            .query_one::<&oxide_core::Level>(actor)
            .ok()
            .and_then(|mut q| q.get().map(|l| l.0))
            .unwrap_or(1);
        if level < restr.min_level {
            return Err(restr.rejection_message.clone().unwrap_or_else(|| {
                "You are not experienced enough to use that ability.".to_string()
            }));
        }
    }

    if !restr.allowed_classes.is_empty() {
        let actor_class = world
            .query_one::<&oxide_core::Class>(actor)
            .ok()
            .and_then(|mut q| q.get().map(|c| c.0.clone()));
        let allowed = actor_class.as_ref().is_some_and(|ac| {
            restr
                .allowed_classes
                .iter()
                .any(|c| c.eq_ignore_ascii_case(ac))
        });
        if !allowed {
            return Err(restr.rejection_message.clone().unwrap_or_else(|| {
                let required = restr.allowed_classes.join(" or ");
                format!("Only a {required} can use that ability.")
            }));
        }
    }

    if !restr.allowed_races.is_empty() {
        let actor_race = world
            .query_one::<&oxide_core::Race>(actor)
            .ok()
            .and_then(|mut q| q.get().map(|r| r.0.clone()));
        let allowed = actor_race.as_ref().is_some_and(|ar| {
            restr
                .allowed_races
                .iter()
                .any(|r| r.eq_ignore_ascii_case(ar))
        });
        if !allowed {
            return Err(restr.rejection_message.clone().unwrap_or_else(|| {
                let required = restr.allowed_races.join(" or ");
                format!("Only {required}s possess the ability to perform that.")
            }));
        }
    }

    if let Some(ref req_deity) = restr.required_deity {
        let actor_deity = world
            .query_one::<&oxide_core::Deity>(actor)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .and_then(|d| d.0);
        let allowed = actor_deity
            .as_deref()
            .is_some_and(|ad| ad.eq_ignore_ascii_case(req_deity));
        if !allowed {
            return Err(restr.rejection_message.clone().unwrap_or_else(|| {
                format!("Only devout followers of {req_deity} can invoke that ability.")
            }));
        }
    }

    if let Some(ref pred_script) = restr.script_predicate {
        if let Some(bridge) = oxide_core::get_scripting_bridge() {
            match bridge.evaluate_script_predicate(pred_script, actor, target_entity, world) {
                Ok(true) => {}
                Ok(false) => {
                    return Err(restr
                        .rejection_message
                        .clone()
                        .unwrap_or_else(|| "You cannot use that ability right now.".to_string()));
                }
                Err(_) => {
                    return Err(restr
                        .rejection_message
                        .clone()
                        .unwrap_or_else(|| "You cannot use that ability right now.".to_string()));
                }
            }
        }
    }

    Ok(())
}

fn check_entity_command(
    world: &mut World,
    actor: oxide_core::Entity,
    name: &str,
    args: &str,
) -> bool {
    let bridge = match oxide_core::get_scripting_bridge() {
        Some(b) => b,
        None => return false,
    };

    // 1. Room command
    if let Some(room) = oxide_core::get_pos_room(world, actor) {
        let room_cmd = {
            if let Ok(mut q) = world.query_one::<&oxide_core::EntityCommands>(room) {
                q.get()
                    .and_then(|cmds| cmds.find(name))
                    .map(|c| (c.script.clone(), c.restrictions.clone()))
            } else {
                None
            }
        };
        if let Some((script, restr)) = room_cmd {
            match check_command_restrictions(world, actor, Some(room), false, &restr) {
                Ok(()) => {
                    let _ = bridge.execute_entity_command(room, &script, actor, args, world);
                }
                Err(msg) => {
                    if let Some(msg_bridge) = oxide_core::get_message_bridge() {
                        msg_bridge.send_to_entity(actor, &msg);
                    }
                }
            }
            return true;
        }

        // 2. Room objects / mobs
        let entities = oxide_core::entities_in_room(world, room);
        for target in entities {
            if target == actor {
                continue;
            }
            let target_cmd = {
                if let Ok(mut q) = world.query_one::<&oxide_core::EntityCommands>(target) {
                    q.get()
                        .and_then(|cmds| cmds.find(name))
                        .map(|c| (c.script.clone(), c.restrictions.clone()))
                } else {
                    None
                }
            };
            if let Some((script, restr)) = target_cmd {
                match check_command_restrictions(world, actor, Some(target), false, &restr) {
                    Ok(()) => {
                        let _ = bridge.execute_entity_command(target, &script, actor, args, world);
                    }
                    Err(msg) => {
                        if let Some(msg_bridge) = oxide_core::get_message_bridge() {
                            msg_bridge.send_to_entity(actor, &msg);
                        }
                    }
                }
                return true;
            }
        }
    }

    // 3. Inventory / Equipment items on actor
    let mut actor_items: Vec<(oxide_core::Entity, bool)> = Vec::new();

    if let Ok(mut q) = world.query_one::<&oxide_core::Equipment>(actor) {
        if let Some(eq) = q.get() {
            for (_, e) in &eq.slots {
                actor_items.push((*e, true));
            }
        }
    }
    if let Ok(mut q) = world.query_one::<&oxide_core::Inventory>(actor) {
        if let Some(inv) = q.get() {
            for item in &inv.0 {
                if !actor_items.iter().any(|(e, _)| e == item) {
                    actor_items.push((*item, false));
                }
            }
        }
    }

    for (item_entity, is_equipped) in actor_items {
        let item_cmd = {
            if let Ok(mut q) = world.query_one::<&oxide_core::EntityCommands>(item_entity) {
                q.get()
                    .and_then(|cmds| cmds.find(name))
                    .map(|c| (c.script.clone(), c.restrictions.clone()))
            } else {
                None
            }
        };
        if let Some((script, restr)) = item_cmd {
            match check_command_restrictions(world, actor, Some(item_entity), is_equipped, &restr) {
                Ok(()) => {
                    let _ = bridge.execute_entity_command(item_entity, &script, actor, args, world);
                }
                Err(msg) => {
                    if let Some(msg_bridge) = oxide_core::get_message_bridge() {
                        msg_bridge.send_to_entity(actor, &msg);
                    }
                }
            }
            return true;
        }
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::TelnetConnection;
    use crate::registry::ConnectionRegistry;
    use oxide_core::World;

    fn noop(
        _world: &mut World,
        _conn: &mut dyn Connection,
        _name: &str,
        _args: &str,
        _registry: &ConnectionRegistry,
    ) {
    }

    fn test_handler(
        _world: &mut World,
        conn: &mut dyn Connection,
        _name: &str,
        args: &str,
        _registry: &ConnectionRegistry,
    ) {
        conn.send_line(&format!("handled: {args}"));
    }

    fn empty_registry() -> ConnectionRegistry {
        ConnectionRegistry::new()
    }

    fn make_dispatch() -> CommandDispatch {
        let mut d = CommandDispatch::new();
        d.register(Command {
            name: "test",
            aliases: &["t"],
            access: AccessLevel::Player,
            topic: "General",
            help: CommandHelp {
                short: "test command",
                body: None,
            },
            handler: test_handler,
        });
        d.register(Command {
            name: "admin",
            aliases: &[],
            access: AccessLevel::Admin,
            topic: "Admin",
            help: CommandHelp {
                short: "admin command",
                body: None,
            },
            handler: noop,
        });
        d
    }

    #[test]
    fn test_command_dispatch_empty_input() {
        let dispatch = make_dispatch();
        let mut world = World::new();
        let (mut conn, _) = TelnetConnection::new("1".to_string());
        let registry = empty_registry();
        dispatch.execute(&mut world, &mut conn, "", &registry);
        // No crash = pass
    }

    #[test]
    fn test_command_dispatch_no_activity_on_empty_input() {
        let dispatch = make_dispatch();
        let mut world = World::new();
        let entity = world.spawn((AccessLevel::Player,));
        let (mut conn, _) = TelnetConnection::new("1".to_string());
        conn.set_entity(entity);
        let registry = empty_registry();
        dispatch.execute(&mut world, &mut conn, "   ", &registry);
        let has_activity = world
            .query_one::<&oxide_core::LastActivity>(entity)
            .ok()
            .and_then(|mut q| q.get().copied())
            .is_some();
        assert!(!has_activity);
    }

    #[test]
    fn test_command_dispatch_stamps_last_activity() {
        let dispatch = make_dispatch();
        let mut world = World::new();
        let entity = world.spawn((AccessLevel::Player,));
        let (mut conn, _rx) = TelnetConnection::new("1".to_string());
        conn.set_entity(entity);
        let registry = empty_registry();
        dispatch.execute(&mut world, &mut conn, "test hello", &registry);
        let idle = oxide_core::player_idle_secs(&world, entity);
        assert_eq!(idle, 0);
    }

    #[test]
    fn test_command_dispatch_unknown() {
        let dispatch = make_dispatch();
        let mut world = World::new();
        let (mut conn, _rx) = TelnetConnection::new("1".to_string());
        let registry = empty_registry();
        dispatch.execute(&mut world, &mut conn, "bogus", &registry);
        // No crash = pass
    }

    #[test]
    fn test_command_dispatch_find_by_name() {
        let dispatch = make_dispatch();
        assert!(dispatch.find("test").is_some());
        assert!(dispatch.find("admin").is_some());
        assert!(dispatch.find("nope").is_none());
    }

    #[test]
    fn test_command_dispatch_find_by_alias() {
        let dispatch = make_dispatch();
        assert!(dispatch.find("t").is_some());
    }

    #[test]
    fn test_command_dispatch_find_case_insensitive() {
        let dispatch = make_dispatch();
        assert!(dispatch.find("TEST").is_some());
        assert!(dispatch.find("Admin").is_some());
        assert!(dispatch.find("T").is_some());
    }

    #[test]
    fn test_command_dispatch_alias_resolution() {
        let mut dispatch = CommandDispatch::new();
        dispatch.register(Command {
            name: "test",
            aliases: &["t"],
            access: AccessLevel::Player,
            topic: "General",
            help: CommandHelp {
                short: "test command",
                body: None,
            },
            handler: test_handler,
        });
        let mut world = World::new();
        let entity = world.spawn((AccessLevel::Player, oxide_core::Aliases::default()));
        let mut aliases = world.query_one::<&mut oxide_core::Aliases>(entity).unwrap();
        aliases.get().unwrap().set("tc", "test");
        drop(aliases);

        let (mut conn, mut rx) = TelnetConnection::new("1".to_string());
        conn.set_entity(entity);
        let registry = empty_registry();

        dispatch.execute(&mut world, &mut conn, "tc hello", &registry);

        if let Ok(bytes) = rx.try_recv() {
            let msg = String::from_utf8_lossy(&bytes);
            assert!(msg.contains("handled: hello"), "got: {msg}");
        } else {
            panic!("Expected alias to dispatch to test handler");
        }
    }

    #[test]
    fn test_command_dispatch_alias_with_fixed_args() {
        let mut dispatch = CommandDispatch::new();
        dispatch.register(Command {
            name: "test",
            aliases: &[],
            access: AccessLevel::Player,
            topic: "General",
            help: CommandHelp {
                short: "test command",
                body: None,
            },
            handler: test_handler,
        });
        let mut world = World::new();
        let entity = world.spawn((AccessLevel::Player, oxide_core::Aliases::default()));
        let mut aliases = world.query_one::<&mut oxide_core::Aliases>(entity).unwrap();
        aliases.get().unwrap().set("gob", "test fixed");
        drop(aliases);

        let (mut conn, mut rx) = TelnetConnection::new("1".to_string());
        conn.set_entity(entity);
        let registry = empty_registry();

        dispatch.execute(&mut world, &mut conn, "gob extra", &registry);

        if let Ok(bytes) = rx.try_recv() {
            let msg = String::from_utf8_lossy(&bytes);
            assert!(msg.contains("handled: fixed extra"), "got: {msg}");
        } else {
            panic!("Expected alias with fixed args to dispatch");
        }
    }

    #[test]
    fn test_command_dispatch_alias_case_insensitive_match() {
        let mut dispatch = CommandDispatch::new();
        dispatch.register(Command {
            name: "test",
            aliases: &[],
            access: AccessLevel::Player,
            topic: "General",
            help: CommandHelp {
                short: "test command",
                body: None,
            },
            handler: test_handler,
        });
        let mut world = World::new();
        let entity = world.spawn((AccessLevel::Player, oxide_core::Aliases::default()));
        let mut aliases = world.query_one::<&mut oxide_core::Aliases>(entity).unwrap();
        aliases.get().unwrap().set("gc", "test");
        drop(aliases);

        let (mut conn, mut rx) = TelnetConnection::new("1".to_string());
        conn.set_entity(entity);
        let registry = empty_registry();

        dispatch.execute(&mut world, &mut conn, "GC hi", &registry);

        if let Ok(bytes) = rx.try_recv() {
            let msg = String::from_utf8_lossy(&bytes);
            assert!(msg.contains("handled: hi"), "got: {msg}");
        } else {
            panic!("Expected uppercase alias input to resolve");
        }
    }

    #[test]
    fn test_command_dispatch_unresolved_alias_huh() {
        let dispatch = make_dispatch();
        let mut world = World::new();
        let entity = world.spawn((AccessLevel::Player, oxide_core::Aliases::default()));
        let mut aliases = world.query_one::<&mut oxide_core::Aliases>(entity).unwrap();
        aliases.get().unwrap().set("zzz", "nonexistentcmd");
        drop(aliases);

        let (mut conn, mut rx) = TelnetConnection::new("1".to_string());
        conn.set_entity(entity);
        let registry = empty_registry();

        dispatch.execute(&mut world, &mut conn, "zzz", &registry);

        if let Ok(bytes) = rx.try_recv() {
            let msg = String::from_utf8_lossy(&bytes);
            assert!(msg.contains("Huh?"), "got: {msg}");
        } else {
            panic!("Expected unresolved alias to produce unknown command message");
        }
    }

    #[test]
    fn test_command_dispatch_parse_args() {
        let dispatch = make_dispatch();
        let mut world = World::new();
        let (mut conn, _rx) = TelnetConnection::new("1".to_string());
        let registry = empty_registry();
        dispatch.execute(&mut world, &mut conn, "test hello world", &registry);
        // "test hello world" -> name="test", args="hello world"
    }

    #[test]
    fn test_command_dispatch_no_args() {
        let dispatch = make_dispatch();
        let mut world = World::new();
        let (mut conn, _rx) = TelnetConnection::new("1".to_string());
        let registry = empty_registry();
        dispatch.execute(&mut world, &mut conn, "test", &registry);
    }

    #[test]
    fn test_help_groups_preserves_order() {
        let dispatch = make_dispatch();
        let groups = dispatch.help_groups();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "General");
        assert_eq!(groups[1].0, "Admin");
    }

    #[test]
    fn test_command_dispatch_partial_name_match() {
        let dispatch = make_dispatch();
        assert_eq!(dispatch.find("te").map(|c| c.name), Some("test"));
        assert_eq!(dispatch.find("ad").map(|c| c.name), Some("admin"));
        assert!(dispatch.find("xyzzy").is_none());
    }

    #[test]
    fn test_command_dispatch_alias_beats_prefix() {
        let mut d = CommandDispatch::new();
        d.register(Command {
            name: "targeting",
            aliases: &[],
            access: AccessLevel::Player,
            topic: "Test",
            help: CommandHelp {
                short: "",
                body: None,
            },
            handler: noop,
        });
        d.register(Command {
            name: "test",
            aliases: &["t"],
            access: AccessLevel::Player,
            topic: "Test",
            help: CommandHelp {
                short: "",
                body: None,
            },
            handler: noop,
        });
        // "t" should match the exact alias on "test", not the prefix of "targeting"
        assert_eq!(d.find("t").map(|c| c.name), Some("test"));
    }

    #[test]
    fn test_command_dispatch_permission_denied() {
        let dispatch = make_dispatch();
        let mut world = World::new();
        let (mut conn, mut rx) = TelnetConnection::new("1".to_string());
        let registry = empty_registry();

        dispatch.execute(&mut world, &mut conn, "admin", &registry);

        if let Ok(bytes) = rx.try_recv() {
            let msg = String::from_utf8_lossy(&bytes);
            assert!(msg.contains("Huh? Type 'help' for a list of commands."));
        } else {
            panic!("Expected output but got none");
        }
    }

    #[test]
    fn test_command_dispatch_permission_granted() {
        let dispatch = make_dispatch();
        let mut world = World::new();
        let (mut conn, mut rx) = TelnetConnection::new("1".to_string());
        let registry = empty_registry();

        conn.set_access_level(AccessLevel::Admin);

        dispatch.execute(&mut world, &mut conn, "admin", &registry);

        // Should not output "Huh? Type 'help'..."
        if let Ok(bytes) = rx.try_recv() {
            let msg = String::from_utf8_lossy(&bytes);
            assert!(!msg.contains("Huh? Type 'help' for a list of commands."));
        }
    }

    #[test]
    fn test_command_dispatch_sync_access_level_from_ecs() {
        let dispatch = make_dispatch();
        let mut world = World::new();
        let entity = world.spawn((AccessLevel::Admin,));

        let (mut conn, mut rx) = TelnetConnection::new("1".to_string());
        conn.set_entity(entity);
        conn.set_access_level(AccessLevel::Player);

        let registry = empty_registry();

        dispatch.execute(&mut world, &mut conn, "admin", &registry);

        assert_eq!(conn.access_level(), AccessLevel::Admin);

        if let Ok(bytes) = rx.try_recv() {
            let msg = String::from_utf8_lossy(&bytes);
            assert!(!msg.contains("Huh? Type 'help' for a list of commands."));
        }
    }

    #[test]
    fn test_dynamic_skill_and_entity_command_registration() {
        let skill = oxide_core::ScriptSkill {
            id: "parry_skill".to_string(),
            name: "Parry".to_string(),
            short: "Parry an incoming attack".to_string(),
            command: Some("parry".to_string()),
            is_spell: false,
            topic: "Skills".to_string(),
            help_text: "Parry an incoming attack.".to_string(),
            script: "skills/parry.rhai".to_string(),
            restrictions: oxide_core::CommandRestrictions::default(),
        };
        oxide_core::register_dynamic_skill(skill);

        let found_skill =
            oxide_core::with_dynamic_skills(|reg| reg.find_direct_command("parry").cloned());
        assert!(found_skill.is_some());
        assert_eq!(found_skill.unwrap().name, "Parry");

        let spell = oxide_core::ScriptSkill {
            id: "fireball_spell".to_string(),
            name: "Fireball".to_string(),
            short: "Hurl a ball of fire".to_string(),
            command: Some("fireball".to_string()),
            is_spell: true,
            topic: "Spells".to_string(),
            help_text: "Cast a ball of fire.".to_string(),
            script: "spells/fireball.rhai".to_string(),
            restrictions: oxide_core::CommandRestrictions::default(),
        };
        oxide_core::register_dynamic_skill(spell);

        let found_spell =
            oxide_core::with_dynamic_skills(|reg| reg.find_spell("fireball").cloned());
        assert!(found_spell.is_some());
        assert_eq!(found_spell.unwrap().name, "Fireball");

        let mut ec = oxide_core::EntityCommands::new();
        ec.add(
            "pull",
            "scripts/pull_lever.rhai",
            "Pull the mysterious lever.",
        );
        assert!(ec.find("pull").is_some());
        assert_eq!(ec.find("pull").unwrap().script, "scripts/pull_lever.rhai");
    }

    #[test]
    fn test_command_restrictions_evaluation() {
        let mut world = World::new();
        let actor = world.spawn((
            oxide_core::Level(5),
            oxide_core::Class("Mage".to_string()),
            oxide_core::Race("Elf".to_string()),
            oxide_core::Deity(Some("Elona".to_string())),
        ));

        let mut restr = oxide_core::CommandRestrictions {
            min_level: 10,
            ..Default::default()
        };
        assert_eq!(
            check_command_restrictions(&mut world, actor, None, false, &restr).unwrap_err(),
            "You are not experienced enough to use that ability."
        );

        restr.min_level = 5;
        restr.allowed_classes = vec!["Fighter".to_string()];
        assert_eq!(
            check_command_restrictions(&mut world, actor, None, false, &restr).unwrap_err(),
            "Only a Fighter can use that ability."
        );

        restr.allowed_classes = vec!["Mage".to_string()];
        restr.allowed_races = vec!["Dwarf".to_string()];
        assert_eq!(
            check_command_restrictions(&mut world, actor, None, false, &restr).unwrap_err(),
            "Only Dwarfs possess the ability to perform that."
        );

        restr.allowed_races = vec!["Elf".to_string()];
        restr.required_deity = Some("Thor".to_string());
        assert_eq!(
            check_command_restrictions(&mut world, actor, None, false, &restr).unwrap_err(),
            "Only devout followers of Thor can invoke that ability."
        );

        restr.required_deity = Some("Elona".to_string());
        restr.requires_equipped = true;
        assert_eq!(
            check_command_restrictions(&mut world, actor, None, false, &restr).unwrap_err(),
            "You must equip that item to use that ability."
        );

        assert!(check_command_restrictions(&mut world, actor, None, true, &restr).is_ok());
    }

    #[test]
    fn test_find_accessible_filtering_and_prefixes() {
        let mut dispatch = CommandDispatch::new();
        dispatch.register(Command {
            name: "shutdown",
            aliases: &[],
            access: AccessLevel::Admin,
            topic: "Admin",
            help: CommandHelp {
                short: "admin shutdown",
                body: None,
            },
            handler: |_, _, _, _, _| {},
        });
        dispatch.register(Command {
            name: "shout",
            aliases: &["sho"],
            access: AccessLevel::Player,
            topic: "Communication",
            help: CommandHelp {
                short: "player shout",
                body: None,
            },
            handler: |_, _, _, _, _| {},
        });

        // For player, shutdown is inaccessible, so prefix "sh" resolves to shout
        assert_eq!(
            dispatch
                .find_accessible("sh", AccessLevel::Player)
                .map(|c| c.name),
            Some("shout")
        );
        // For admin, shutdown was registered first and matches prefix "sh"
        assert_eq!(
            dispatch
                .find_accessible("sh", AccessLevel::Admin)
                .map(|c| c.name),
            Some("shutdown")
        );
        // Exact match works for both
        assert_eq!(
            dispatch
                .find_accessible_exact("shout", AccessLevel::Player)
                .map(|c| c.name),
            Some("shout")
        );
        assert_eq!(
            dispatch
                .find_accessible_exact("shutdown", AccessLevel::Player)
                .map(|c| c.name),
            None
        );
        assert_eq!(
            dispatch
                .find_accessible_exact("shutdown", AccessLevel::Admin)
                .map(|c| c.name),
            Some("shutdown")
        );
    }

    #[test]
    fn test_apply_command_shortcuts() {
        assert_eq!(apply_command_shortcuts("'hello world"), "say hello world");
        assert_eq!(apply_command_shortcuts("' hello"), "say hello");
        assert_eq!(apply_command_shortcuts("'"), "say");

        assert_eq!(apply_command_shortcuts("\"hi there"), "say hi there");
        assert_eq!(apply_command_shortcuts("\""), "say");

        assert_eq!(
            apply_command_shortcuts(",smiles warmly"),
            "emote smiles warmly"
        );
        assert_eq!(apply_command_shortcuts(", smiles"), "emote smiles");
        assert_eq!(apply_command_shortcuts(","), "emote");

        assert_eq!(
            apply_command_shortcuts(":waves happily"),
            "emote waves happily"
        );
        assert_eq!(apply_command_shortcuts(":"), "emote");

        assert_eq!(apply_command_shortcuts("/"), "recall");
        assert_eq!(apply_command_shortcuts("/ north"), "recall north");

        assert_eq!(apply_command_shortcuts("?"), "help");
        assert_eq!(apply_command_shortcuts("?combat"), "help combat");
        assert_eq!(apply_command_shortcuts("? combat"), "help combat");

        assert_eq!(apply_command_shortcuts(";regroup now"), "gtell regroup now");
        assert_eq!(apply_command_shortcuts(";"), "gtell");

        assert_eq!(
            apply_command_shortcuts(".hello everyone"),
            "gossip hello everyone"
        );
        assert_eq!(apply_command_shortcuts("."), "gossip");

        assert_eq!(apply_command_shortcuts(">bob hey"), "tell bob hey");
        assert_eq!(apply_command_shortcuts(">"), "tell");

        assert_eq!(apply_command_shortcuts("<thanks!"), "reply thanks!");
        assert_eq!(apply_command_shortcuts("<"), "reply");

        assert_eq!(apply_command_shortcuts("=hello"), "ooc hello");
        assert_eq!(apply_command_shortcuts("="), "ooc");
        assert_eq!(apply_command_shortcuts("[hello"), "newbie hello");
        assert_eq!(apply_command_shortcuts("["), "newbie");

        // Alphanumeric commands and @ builder commands are not modified
        assert_eq!(apply_command_shortcuts("@dig north"), "@dig north");
        assert_eq!(
            apply_command_shortcuts("@set room flag safe"),
            "@set room flag safe"
        );
        assert_eq!(apply_command_shortcuts("look"), "look");
        assert_eq!(apply_command_shortcuts("score"), "score");
        assert_eq!(apply_command_shortcuts(""), "");
    }

    #[test]
    fn test_register_exact_rejects_prefix_match() {
        let mut dispatch = CommandDispatch::new();
        dispatch.register_exact(Command {
            name: "quit",
            aliases: &[],
            access: AccessLevel::Player,
            topic: "General",
            help: CommandHelp {
                short: "Quit to menu",
                body: Some("Usage:\n  quit"),
            },
            handler: test_handler,
        });

        assert!(dispatch.find("quit").is_some());
        assert!(dispatch
            .find_accessible("quit", AccessLevel::Player)
            .is_some());
        assert!(dispatch.find("q").is_none());
        assert!(dispatch.find("qu").is_none());
        assert!(dispatch.find("qui").is_none());
        assert!(dispatch.find_accessible("q", AccessLevel::Player).is_none());
        assert!(dispatch
            .find_accessible("qu", AccessLevel::Player)
            .is_none());
        assert!(dispatch
            .find_accessible("qui", AccessLevel::Player)
            .is_none());
    }

    #[test]
    fn test_direct_skill_command_dispatch_separates_skills_spells_and_passives() {
        struct CaptureConn {
            entity: Option<oxide_core::Entity>,
            lines: Vec<String>,
            flags: crate::connection::ConnectionFlags,
            access: AccessLevel,
        }
        impl Connection for CaptureConn {
            fn send_line(&mut self, text: &str) {
                self.lines.push(text.to_string());
            }
            fn send(&mut self, text: &str) {
                self.lines.push(text.to_string());
            }
            fn send_raw(&mut self, _bytes: &[u8]) {}
            fn id(&self) -> &str {
                "capture"
            }
            fn entity(&self) -> Option<oxide_core::Entity> {
                self.entity
            }
            fn set_entity(&mut self, entity: oxide_core::Entity) {
                self.entity = Some(entity);
            }
            fn disconnect(&mut self) {}
            fn is_disconnected(&self) -> bool {
                false
            }
            fn flags(&self) -> crate::connection::ConnectionFlags {
                self.flags
            }
            fn set_flags(&mut self, flags: crate::connection::ConnectionFlags) {
                self.flags = flags;
            }
            fn screen_width(&self) -> u16 {
                80
            }
            fn set_screen_width(&mut self, _width: u16) {}
            fn access_level(&self) -> AccessLevel {
                self.access
            }
            fn set_access_level(&mut self, level: AccessLevel) {
                self.access = level;
            }
            fn output_sender(&self) -> Option<crate::connection::ClientSender> {
                None
            }
            fn is_in_preview(&self) -> bool {
                false
            }
            fn set_in_preview(&mut self, _in_preview: bool) {}
            fn request_preview_action(&mut self, _action: crate::connection::PreviewAction) {}
            fn take_preview_action(&mut self) -> Option<crate::connection::PreviewAction> {
                None
            }
            fn has_pending_preview_action(&self) -> bool {
                false
            }
        }

        fn mock_use(
            _world: &mut World,
            conn: &mut dyn Connection,
            _name: &str,
            args: &str,
            _registry: &ConnectionRegistry,
        ) {
            conn.send_line(&format!("USED:{args}"));
        }

        let _guard = crate::server::TEMPLATE_TEST_LOCK.blocking_lock();
        let mut reg = oxide_core::templates::TemplateRegistry::new();

        let mut bash = oxide_core::SkillDef::new(
            "bash",
            "Bash",
            "Slam target.",
            oxide_core::SkillType::Combat,
        );
        bash.cost = oxide_core::ResourceCost::Stamina(5);
        reg.skills.insert("bash".into(), bash);

        let mut fireball = oxide_core::SkillDef::new(
            "fireball",
            "Fireball",
            "Hurl flame.",
            oxide_core::SkillType::Magic,
        );
        fireball.is_spell = true;
        fireball.cost = oxide_core::ResourceCost::Mana(10);
        reg.skills.insert("fireball".into(), fireball);

        let parry = oxide_core::SkillDef::new(
            "parry",
            "Parry",
            "Deflect attacks.",
            oxide_core::SkillType::Combat,
        );
        reg.skills.insert("parry".into(), parry);

        let arc_reg = std::sync::Arc::new(reg);
        if let Some(lock) = crate::server::TEMPLATES.get() {
            let mut w = lock.write().unwrap_or_else(|e| e.into_inner());
            *w = arc_reg;
        } else {
            let _ = crate::server::TEMPLATES.set(std::sync::RwLock::new(arc_reg));
        }

        let mut dispatch = CommandDispatch::new();
        dispatch.register(Command {
            name: "use",
            aliases: &[],
            access: AccessLevel::Player,
            topic: "Abilities",
            help: CommandHelp {
                short: "Use a skill",
                body: None,
            },
            handler: mock_use,
        });

        let mut world = World::new();
        let mut ls = oxide_core::LearnedSkills::new();
        ls.set_rank("bash", 50);
        ls.set_rank("fireball", 50);
        ls.set_rank("parry", 50);
        let player = world.spawn((ls,));

        let conn_reg = ConnectionRegistry::new();
        let mut conn = CaptureConn {
            entity: Some(player),
            lines: Vec::new(),
            flags: crate::connection::ConnectionFlags::new(),
            access: AccessLevel::Player,
        };

        dispatch.execute(&mut world, &mut conn, "bash goblin", &conn_reg);
        assert_eq!(conn.lines.pop().as_deref(), Some("USED:bash goblin"));

        dispatch.execute(&mut world, &mut conn, "fireball goblin", &conn_reg);
        assert_eq!(
            conn.lines.pop().as_deref(),
            Some("You must use 'cast' to cast that spell.")
        );

        dispatch.execute(&mut world, &mut conn, "parry", &conn_reg);
        assert_eq!(
            conn.lines.pop().as_deref(),
            Some("That is a passive skill and triggers automatically.")
        );
    }
}
