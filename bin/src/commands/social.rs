use oxide_core as core;
use oxide_core::{AccessLevel, World, entities_in_room, get_name, get_pos_room};
use oxide_server::{Command, CommandHelp, Connection, ConnectionRegistry, Server};

use super::common::*;

pub fn register(server: &mut Server) {
    server.register_command(Command {
        name: "socials",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Communication",
        help: CommandHelp {
            short: "List available social emotes",
            body: Some("Usage:\n  socials"),
        },
        handler: cmd_socials,
    });

    let templates = match core::templates::get_global_templates() {
        Some(t) => t,
        None => return,
    };

    for id in templates.socials.keys() {
        let name: &'static str = Box::leak(id.clone().into_boxed_str());
        server.register_command(Command {
            name,
            aliases: &[],
            access: AccessLevel::Player,
            topic: "Socials",
            help: CommandHelp {
                short: "Perform a social emote",
                body: Some("Usage:\n  <social>\n  <social> <target>"),
            },
            handler: cmd_social,
        });
    }
}

fn cmd_socials(
    _world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    _registry: &ConnectionRegistry,
) {
    let templates = match core::templates::get_global_templates() {
        Some(t) => t,
        None => return,
    };

    let mut names: Vec<&str> = templates.socials.keys().map(|s| s.as_str()).collect();
    names.sort();

    conn.send_line("Available socials:");
    for chunk in names.chunks(6) {
        conn.send_line(&chunk.join(", "));
    }
}

fn cmd_social(
    world: &mut World,
    conn: &mut dyn Connection,
    name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let actor = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    let templates = match core::templates::get_global_templates() {
        Some(t) => t,
        None => return,
    };

    let social = match templates.resolve_social(name) {
        Some(s) => s,
        None => {
            conn.send_line("Huh? Type 'help' for a list of commands.");
            return;
        }
    };

    let actor_name = get_name(world, actor)
        .map(|n| n.0.clone())
        .unwrap_or_else(|| "Someone".to_string());
    let actor_gender = world
        .query_one::<&core::Gender>(actor)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();

    let room = match get_pos_room(world, actor) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let target_name = args.trim();
    let target_entity = if target_name.is_empty() {
        None
    } else {
        resolve_target_in_room(world, room, actor, conn.access_level(), target_name)
    };

    if target_name.is_empty() {
        let char_tpl = match &social.char_no_target {
            Some(t) => t,
            None => {
                conn.send_line(&format!("What do you want to {}?", social.name));
                return;
            }
        };
        let room_tpl = match &social.room_no_target {
            Some(t) => t,
            None => {
                conn.send_line(&format!("What do you want to {}?", social.name));
                return;
            }
        };

        let char_msg = interpolate(char_tpl, &actor_name, &actor_gender, None, None);
        let room_msg = interpolate(room_tpl, &actor_name, &actor_gender, None, None);
        send_to_conn(conn, &char_msg);
        let rendered_room = core::format::parse_tags(&room_msg).render(true, true);
        let someone_room = interpolate(room_tpl, "Someone", &actor_gender, None, None);
        let rendered_someone = core::format::parse_tags(&someone_room).render(true, true);
        registry.broadcast_to_room_perceived(
            world,
            room,
            actor,
            false,
            &format!("{rendered_room}\r\n"),
            Some(&format!("{rendered_someone}\r\n")),
        );
        return;
    }

    let target = match target_entity {
        Some(e) if e == actor => {
            let char_tpl = match &social.char_self {
                Some(t) => t,
                None => {
                    conn.send_line(&format!("You can't {} yourself.", social.name));
                    return;
                }
            };
            let room_tpl = match &social.room_self {
                Some(t) => t,
                None => {
                    conn.send_line(&format!("You can't {} yourself.", social.name));
                    return;
                }
            };

            let char_msg = interpolate(char_tpl, &actor_name, &actor_gender, None, None);
            let room_msg = interpolate(room_tpl, &actor_name, &actor_gender, None, None);
            send_to_conn(conn, &char_msg);
            let rendered_room = core::format::parse_tags(&room_msg).render(true, true);
            let someone_room = interpolate(room_tpl, "Someone", &actor_gender, None, None);
            let rendered_someone = core::format::parse_tags(&someone_room).render(true, true);
            registry.broadcast_to_room_perceived(
                world,
                room,
                actor,
                false,
                &format!("{rendered_room}\r\n"),
                Some(&format!("{rendered_someone}\r\n")),
            );
            return;
        }
        Some(e) => e,
        None => {
            conn.send_line(&format!("You don't see '{}' here.", target_name));
            return;
        }
    };

    {
        let target_name_str = get_name(world, target)
            .map(|n| n.0.clone())
            .unwrap_or_else(|| "someone".to_string());
        let target_gender = world
            .query_one::<&core::Gender>(target)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .unwrap_or_default();

        let char_tpl = match &social.char_target {
            Some(t) => t,
            None => {
                conn.send_line(&format!("You can't {} at someone.", social.name));
                return;
            }
        };
        let room_tpl = match &social.room_target {
            Some(t) => t,
            None => {
                conn.send_line(&format!("You can't {} at someone.", social.name));
                return;
            }
        };
        let target_tpl = match &social.target_char {
            Some(t) => t,
            None => {
                conn.send_line(&format!("You can't {} at someone.", social.name));
                return;
            }
        };

        let char_msg = interpolate(
            char_tpl,
            &actor_name,
            &actor_gender,
            Some(&target_name_str),
            Some(&target_gender),
        );

        send_to_conn(conn, &char_msg);

        let target_access = core::effective_access_level(world, target);
        let target_hl = super::common::has_holy_light(world, target, target_access);
        let actor_vis_to_target =
            core::evaluate_visibility(world, Some(target), target_access, target_hl, actor);

        for &other in &registry.occupants(world, room) {
            if other == actor || other == target {
                continue;
            }
            let other_access = core::effective_access_level(world, other);
            let other_hl = super::common::has_holy_light(world, other, other_access);
            let actor_vis =
                core::evaluate_visibility(world, Some(other), other_access, other_hl, actor);
            let target_vis =
                core::evaluate_visibility(world, Some(other), other_access, other_hl, target);
            if actor_vis.undetectable || target_vis.undetectable {
                continue;
            }
            let shown_actor = if actor_vis.can_see {
                actor_name.as_str()
            } else {
                "Someone"
            };
            let shown_target = if target_vis.can_see {
                target_name_str.as_str()
            } else {
                "Someone"
            };
            let per_obs_msg = interpolate(
                room_tpl,
                shown_actor,
                &actor_gender,
                Some(shown_target),
                Some(&target_gender),
            );
            let rendered = core::format::parse_tags(&per_obs_msg).render(true, true);
            if let Some(tx) = registry.sender(other) {
                let _ = tx.send(format!("{rendered}\r\n").into_bytes());
            }
        }

        if !actor_vis_to_target.undetectable {
            let shown_actor = if actor_vis_to_target.can_see {
                actor_name.as_str()
            } else {
                "Someone"
            };
            let shown_target_msg = interpolate(
                target_tpl,
                shown_actor,
                &actor_gender,
                Some(&target_name_str),
                Some(&target_gender),
            );
            send_to_online_player(registry, target, &shown_target_msg);
        }
    }
}

fn resolve_target_in_room(
    world: &World,
    room: core::Entity,
    actor: core::Entity,
    observer_access: AccessLevel,
    target_name: &str,
) -> Option<core::Entity> {
    if target_name.eq_ignore_ascii_case("self") {
        return Some(actor);
    }
    let lower_target = target_name.to_lowercase();
    let entities = entities_in_room(world, room);
    let candidates: Vec<core::Entity> = entities
        .into_iter()
        .filter(|&e| {
            let is_npc = world
                .query_one::<&core::Npc>(e)
                .ok()
                .is_some_and(|mut q| q.get().is_some());
            let is_player = world
                .query_one::<&core::Player>(e)
                .ok()
                .is_some_and(|mut q| q.get().is_some());
            if !is_npc && !is_player && e != actor {
                return false;
            }
            if e != actor
                && !super::common::can_observer_see_entity(world, actor, observer_access, e)
            {
                return false;
            }
            get_name(world, e)
                .map(|n| n.0.to_lowercase().starts_with(&lower_target))
                .unwrap_or(false)
        })
        .collect();
    if let Some(&exact) = candidates.iter().find(|&&e| {
        get_name(world, e)
            .map(|n| n.0.to_lowercase() == lower_target)
            .unwrap_or(false)
    }) {
        Some(exact)
    } else if candidates.len() == 1 {
        Some(candidates[0])
    } else {
        None
    }
}

fn interpolate(
    template: &str,
    actor_name: &str,
    actor_gender: &core::Gender,
    target_name: Option<&str>,
    target_gender: Option<&core::Gender>,
) -> String {
    core::format::social::interpolate(
        template,
        actor_name,
        actor_gender,
        target_name,
        target_gender,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_helpers::{init_test_templates, test_player, test_world};

    #[test]
    fn test_phase6_social_self_target_visibility_and_color_tags() {
        let _guard = init_test_templates();
        let mut reg = oxide_server::get_templates().unwrap().as_ref().clone();
        reg.socials.insert(
            "wave".into(),
            core::templates::SocialDef {
                id: "wave".into(),
                name: "wave".into(),
                char_no_target: Some("{yellow}You wave.{/}".into()),
                room_no_target: Some("{yellow}$n waves.{/}".into()),
                char_self: Some("You wave at yourself.".into()),
                room_self: Some("$n waves at themselves.".into()),
                char_target: Some("You wave at $N.".into()),
                room_target: Some("{cyan}$n waves at $N.{/}".into()),
                target_char: Some("$n waves at you.".into()),
            },
        );
        oxide_server::init_templates_for_test(reg);

        let (mut world, _void, room_a, _room_b) = test_world();
        let (_actor, mut actor_conn, mut registry) = test_player(&mut world, room_a);
        let bystander = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Bystander"),
            core::Player::new(2),
        ));
        let watcher = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Watcher"),
            core::Player::new(4),
        ));
        let (tx_b, mut rx_b) = oxide_server::ClientSender::channel();
        let (tx_w, mut rx_w) = oxide_server::ClientSender::channel();
        registry.register(bystander, tx_b);
        registry.register(watcher, tx_w);

        // Self-target with "self" reaches char_self / room_self
        cmd_social(&mut world, &mut actor_conn, "wave", "self", &registry);
        let lines = actor_conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You wave at yourself.")));
        let b_msg = String::from_utf8(rx_b.try_recv().unwrap()).unwrap();
        assert!(b_msg.contains("TestPlayer waves at themselves."));
        let _ = rx_w.try_recv();

        // Room target broadcast parses color tags (no raw "{cyan}" left)
        cmd_social(&mut world, &mut actor_conn, "wave", "Bystander", &registry);
        let lines = actor_conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You wave at Bystander.")));
        let b_msg = String::from_utf8(rx_b.try_recv().unwrap()).unwrap();
        assert!(b_msg.contains("waves at you."));
        let w_msg = String::from_utf8(rx_w.try_recv().unwrap()).unwrap();
        assert!(w_msg.contains("TestPlayer waves at Bystander."));
        assert!(!w_msg.contains("{cyan}"));

        // Hidden wizin player cannot be targeted
        let wizin_player = world.spawn((
            core::Position::new(room_a),
            core::Name::new("GhostAdmin"),
            core::Player::new(3),
            core::Wizin(AccessLevel::Admin as u8),
        ));
        let _ = wizin_player;
        cmd_social(&mut world, &mut actor_conn, "wave", "GhostAdmin", &registry);
        let lines = actor_conn.take_lines();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("You don't see 'GhostAdmin' here."))
        );
    }
}
