use crate::context::{current_script_context, get_test_var, with_current_world};
use oxide_core::{DamageType, Entity};
use rhai::Engine;
use std::str::FromStr;

pub fn register(engine: &mut Engine) {
    // Spawning / Despawning
    engine.register_fn("despawn", |entity: Entity| {
        with_current_world(|w| {
            // Never allow scripts to despawn players or rooms.
            let protected = w
                .query_one::<&oxide_core::Player>(entity)
                .is_ok_and(|mut q| q.get().is_some())
                || w.query_one::<&oxide_core::Room>(entity)
                    .is_ok_and(|mut q| q.get().is_some());
            if protected {
                return;
            }
            let _ = w.despawn(entity);
        });
    });

    // Querying components
    engine.register_fn("get_hp", |entity: Entity| -> i64 {
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::Health>(entity) {
                q.get().map(|h| h.current as i64).unwrap_or(0)
            } else {
                0
            }
        })
        .unwrap_or(0)
    });
    engine.register_fn("set_hp", |entity: Entity, hp: i64| {
        with_current_world(|w| {
            let mut updated = false;
            if let Ok(mut q) = w.query_one::<&mut oxide_core::Health>(entity) {
                if let Some(h) = q.get() {
                    h.current = hp.clamp(0, h.max as i64) as i32;
                    updated = true;
                }
            }
            if updated {
                let _ = w.insert(entity, (oxide_core::Dirty,));
            }
        });
    });
    engine.register_fn("get_max_hp", |entity: Entity| -> i64 {
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::Health>(entity) {
                q.get().map(|h| h.max as i64).unwrap_or(0)
            } else {
                0
            }
        })
        .unwrap_or(0)
    });
    engine.register_fn("get_level", |entity: Entity| -> i64 {
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::Level>(entity) {
                q.get().map(|l| l.0 as i64).unwrap_or(1)
            } else {
                1
            }
        })
        .unwrap_or(1)
    });
    engine.register_fn(
        "get_skill_rank",
        |entity: Entity, skill_id: String| -> i64 {
            with_current_world(|w| {
                if let Ok(mut q) = w.query_one::<&oxide_core::LearnedSkills>(entity) {
                    if let Some(skills) = q.get() {
                        if let Some(&rank) = skills.skills.get(&skill_id) {
                            return rank as i64;
                        }
                    }
                }
                // Only active inside the isolated script test runner (`run_tests_on_engine`).
                if let Some(default_rank) = get_test_var("__test_default_skill_rank") {
                    if let Some(rank) = default_rank.try_cast::<i64>() {
                        return rank;
                    }
                }
                0
            })
            .unwrap_or(0)
        },
    );
    engine.register_fn(
        "set_skill_rank",
        |entity: Entity, skill_id: String, rank: i64| {
            with_current_world(|w| {
                let new_rank = rank.clamp(0, 1000) as u16;
                let mut updated = false;
                if let Ok(mut q) = w.query_one::<&mut oxide_core::LearnedSkills>(entity) {
                    if let Some(skills) = q.get() {
                        skills.set_rank(&skill_id, new_rank);
                        updated = true;
                    }
                }
                if updated {
                    let _ = w.insert(entity, (oxide_core::Dirty,));
                    return;
                }
                let mut skills = oxide_core::LearnedSkills::new();
                skills.set_rank(&skill_id, new_rank);
                let _ = w.insert(entity, (skills, oxide_core::Dirty));
            });
        },
    );
    engine.register_fn("get_mana", |entity: Entity| -> i64 {
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::Mana>(entity) {
                q.get().map(|m| m.current as i64).unwrap_or(0)
            } else {
                0
            }
        })
        .unwrap_or(0)
    });
    engine.register_fn("set_mana", |entity: Entity, mana: i64| {
        with_current_world(|w| {
            let mut updated = false;
            if let Ok(mut q) = w.query_one::<&mut oxide_core::Mana>(entity) {
                if let Some(m) = q.get() {
                    m.current = mana.clamp(0, m.max as i64) as u16;
                    updated = true;
                }
            }
            if updated {
                let _ = w.insert(entity, (oxide_core::Dirty,));
            }
        });
    });
    engine.register_fn("get_max_mana", |entity: Entity| -> i64 {
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::Mana>(entity) {
                q.get().map(|m| m.max as i64).unwrap_or(0)
            } else {
                0
            }
        })
        .unwrap_or(0)
    });
    engine.register_fn("get_stamina", |entity: Entity| -> i64 {
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::Stamina>(entity) {
                q.get().map(|s| s.current as i64).unwrap_or(0)
            } else {
                0
            }
        })
        .unwrap_or(0)
    });
    engine.register_fn("set_stamina", |entity: Entity, stamina: i64| {
        with_current_world(|w| {
            let mut updated = false;
            if let Ok(mut q) = w.query_one::<&mut oxide_core::Stamina>(entity) {
                if let Some(s) = q.get() {
                    s.current = stamina.clamp(0, s.max as i64) as u16;
                    updated = true;
                }
            }
            if updated {
                let _ = w.insert(entity, (oxide_core::Dirty,));
            }
        });
    });
    engine.register_fn("get_max_stamina", |entity: Entity| -> i64 {
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::Stamina>(entity) {
                q.get().map(|s| s.max as i64).unwrap_or(0)
            } else {
                0
            }
        })
        .unwrap_or(0)
    });
    engine.register_fn("get_attr", |entity: Entity, attr_name: String| -> i64 {
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::Attributes>(entity) {
                if let Some(attrs) = q.get() {
                    return match attr_name.to_lowercase().as_str() {
                        "str" | "strength" => attrs.strength as i64,
                        "dex" | "dexterity" => attrs.dexterity as i64,
                        "con" | "constitution" => attrs.constitution as i64,
                        "int" | "intelligence" => attrs.intelligence as i64,
                        "wis" | "wisdom" => attrs.wisdom as i64,
                        "cha" | "charisma" => attrs.charisma as i64,
                        _ => 10,
                    };
                }
            }
            10
        })
        .unwrap_or(10)
    });
    engine.register_fn("set_attr", |entity: Entity, attr_name: String, val: i64| {
        with_current_world(|w| {
            let uval = val.clamp(3, 50) as u8;
            let mut updated = false;
            if let Ok(mut q) = w.query_one::<&mut oxide_core::Attributes>(entity) {
                if let Some(attrs) = q.get() {
                    match attr_name.to_lowercase().as_str() {
                        "str" | "strength" => attrs.strength = uval,
                        "dex" | "dexterity" => attrs.dexterity = uval,
                        "con" | "constitution" => attrs.constitution = uval,
                        "int" | "intelligence" => attrs.intelligence = uval,
                        "wis" | "wisdom" => attrs.wisdom = uval,
                        "cha" | "charisma" => attrs.charisma = uval,
                        _ => {}
                    }
                    updated = true;
                }
            }
            if updated {
                let _ = w.insert(entity, (oxide_core::Dirty,));
                return;
            }
            let mut attrs = oxide_core::Attributes::default();
            match attr_name.to_lowercase().as_str() {
                "str" | "strength" => attrs.strength = uval,
                "dex" | "dexterity" => attrs.dexterity = uval,
                "con" | "constitution" => attrs.constitution = uval,
                "int" | "intelligence" => attrs.intelligence = uval,
                "wis" | "wisdom" => attrs.wisdom = uval,
                "cha" | "charisma" => attrs.charisma = uval,
                _ => {}
            }
            let _ = w.insert(entity, (attrs, oxide_core::Dirty));
        });
    });
    engine.register_fn("set_script_param", |key: String, val: String| {
        crate::context::set_test_var(key.clone(), rhai::Dynamic::from(val.clone()));
        with_current_world(|w| {
            let ent = current_script_context().map(|ctx| ctx.entity);
            if let Some(e) = ent {
                if let Ok(mut q) = w.query_one::<&mut oxide_core::ScriptParams>(e) {
                    if let Some(p) = q.get() {
                        p.0.insert(key, val);
                        return;
                    }
                }
                let mut params = oxide_core::ScriptParams::default();
                params.0.insert(key, val);
                let _ = w.insert(e, (params,));
            }
        });
    });
    engine.register_fn(
        "set_script_param",
        |entity: Entity, key: String, val: String| {
            with_current_world(|w| {
                if let Ok(mut q) = w.query_one::<&mut oxide_core::ScriptParams>(entity) {
                    if let Some(p) = q.get() {
                        p.0.insert(key, val);
                        return;
                    }
                }
                let mut params = oxide_core::ScriptParams::default();
                params.0.insert(key, val);
                let _ = w.insert(entity, (params,));
            });
        },
    );
    engine.register_fn("rand", |low: i64, high: i64| -> i64 {
        let (lo, hi) = if low <= high {
            (low, high)
        } else {
            (high, low)
        };
        fastrand::i64(lo..=hi)
    });
    engine.register_fn("get_name", |entity: Entity| -> String {
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::Name>(entity) {
                q.get()
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "Someone".to_string())
            } else {
                "Someone".to_string()
            }
        })
        .unwrap_or_else(|| "Someone".to_string())
    });
    engine.register_fn("name", |entity: Entity| -> String {
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::Name>(entity) {
                q.get()
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "Someone".to_string())
            } else {
                "Someone".to_string()
            }
        })
        .unwrap_or_else(|| "Someone".to_string())
    });
    engine.register_get("name", |entity: &mut Entity| -> String {
        let ent = *entity;
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::Name>(ent) {
                q.get()
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "Someone".to_string())
            } else {
                "Someone".to_string()
            }
        })
        .unwrap_or_else(|| "Someone".to_string())
    });

    // Follower control
    engine.register_fn("follow", |entity: Entity, target: Entity| {
        with_current_world(|w| {
            let _ = w.insert(
                entity,
                (oxide_core::Following {
                    target,
                    autofollow: true,
                },),
            );
        });
    });
    engine.register_fn("unfollow", |entity: Entity| {
        with_current_world(|w| {
            let _ = w.remove_one::<oxide_core::Following>(entity);
        });
    });

    // Exit controls & Room query
    engine.register_fn("is_exit_closed", |room: Entity, dir_str: String| -> bool {
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::RoomExits>(room) {
                if let Some(exits) = q.get() {
                    if let Some(dir) = oxide_core::Direction::from_short(&dir_str)
                        .or_else(|| oxide_core::Direction::from_long(&dir_str))
                    {
                        if let Some(exit) = exits.0.iter().find(|e| e.direction == dir) {
                            return exit.is_closed();
                        }
                    }
                }
            }
            false
        })
        .unwrap_or(false)
    });
    engine.register_fn("is_exit_locked", |room: Entity, dir_str: String| -> bool {
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::RoomExits>(room) {
                if let Some(exits) = q.get() {
                    if let Some(dir) = oxide_core::Direction::from_short(&dir_str)
                        .or_else(|| oxide_core::Direction::from_long(&dir_str))
                    {
                        if let Some(exit) = exits.0.iter().find(|e| e.direction == dir) {
                            return exit.is_locked();
                        }
                    }
                }
            }
            false
        })
        .unwrap_or(false)
    });
    engine.register_fn(
        "set_exit_closed",
        |room: Entity, dir_str: String, closed: bool| {
            with_current_world(|w| {
                if let Ok(mut q) = w.query_one::<&mut oxide_core::RoomExits>(room) {
                    if let Some(exits) = q.get() {
                        if let Some(dir) = oxide_core::Direction::from_short(&dir_str)
                            .or_else(|| oxide_core::Direction::from_long(&dir_str))
                        {
                            if let Some(exit) = exits.0.iter_mut().find(|e| e.direction == dir) {
                                exit.set_closed(closed);
                            }
                        }
                    }
                }
            });
        },
    );
    engine.register_fn(
        "set_exit_locked",
        |room: Entity, dir_str: String, locked: bool| {
            with_current_world(|w| {
                if let Ok(mut q) = w.query_one::<&mut oxide_core::RoomExits>(room) {
                    if let Some(exits) = q.get() {
                        if let Some(dir) = oxide_core::Direction::from_short(&dir_str)
                            .or_else(|| oxide_core::Direction::from_long(&dir_str))
                        {
                            if let Some(exit) = exits.0.iter_mut().find(|e| e.direction == dir) {
                                exit.set_locked(locked);
                            }
                        }
                    }
                }
            });
        },
    );
    engine.register_fn("get_room", |entity: Entity| -> Entity {
        with_current_world(|w| {
            w.query_one::<&oxide_core::Position>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
                .unwrap_or(entity)
        })
        .unwrap_or(entity)
    });
    engine.register_fn("room_exits", |room: Entity| -> rhai::Array {
        with_current_world(|w| {
            if let Ok(mut q) = w.query_one::<&oxide_core::RoomExits>(room) {
                if let Some(exits) = q.get() {
                    return exits
                        .0
                        .iter()
                        .map(|e| rhai::Dynamic::from(e.direction.long_name().to_string()))
                        .collect();
                }
            }
            Vec::new()
        })
        .unwrap_or_default()
    });
    engine.register_fn(
        "room_exit_target",
        |room: Entity, dir_str: String| -> Entity {
            with_current_world(|w| {
                if let Ok(mut q) = w.query_one::<&oxide_core::RoomExits>(room) {
                    if let Some(exits) = q.get() {
                        if let Some(dir) = oxide_core::Direction::from_short(&dir_str)
                            .or_else(|| oxide_core::Direction::from_long(&dir_str))
                        {
                            if let Some(exit) = exits.0.iter().find(|e| e.direction == dir) {
                                return exit.dest;
                            }
                        }
                    }
                }
                room
            })
            .unwrap_or(room)
        },
    );
    engine.register_fn("move_entity", |entity: Entity, dest: Entity| {
        with_current_world(|w| {
            let is_room = w
                .query_one::<&oxide_core::Room>(dest)
                .is_ok_and(|mut q| q.get().is_some());
            let is_void = w
                .query_one::<&oxide_core::VoidRoom>(dest)
                .is_ok_and(|mut q| q.get().is_some());
            if !is_room || is_void {
                return;
            }
            let _ = w.insert(entity, (oxide_core::Position::new(dest), oxide_core::Dirty));
        });
    });

    // Mob spawning & Template spawn
    engine.register_fn(
        "spawn_mob",
        |template_id: String, room_entity: Entity| -> Entity {
            if !crate::context::try_consume_spawn_quota() {
                return hecs::Entity::DANGLING;
            }
            with_current_world(|w| {
                let is_room = w
                    .query_one::<&oxide_core::Room>(room_entity)
                    .is_ok_and(|mut q| q.get().is_some());
                if !is_room {
                    return hecs::Entity::DANGLING;
                }
                let templates = match oxide_core::templates::get_global_templates() {
                    Some(t) => t,
                    None => return hecs::Entity::DANGLING,
                };
                if let Some(mob_tpl) = templates.mobs.get(&template_id) {
                    mob_tpl.spawn(w, room_entity, &templates)
                } else {
                    hecs::Entity::DANGLING
                }
            })
            .unwrap_or(hecs::Entity::DANGLING)
        },
    );

    // Entities in room
    engine.register_fn("entities_in_room", || -> rhai::Array {
        if let Some(room) = current_script_context().and_then(|ctx| ctx.room) {
            return with_current_world(|w| {
                oxide_core::util::entities_in_room(w, room)
                    .into_iter()
                    .map(rhai::Dynamic::from)
                    .collect()
            })
            .unwrap_or_default();
        }
        Vec::new()
    });

    engine.register_fn("entities_in_room", |room: Entity| -> rhai::Array {
        with_current_world(|w| {
            oxide_core::util::entities_in_room(w, room)
                .into_iter()
                .map(rhai::Dynamic::from)
                .collect()
        })
        .unwrap_or_default()
    });

    engine.register_fn("entities", |room: Entity| -> rhai::Array {
        with_current_world(|w| {
            oxide_core::util::entities_in_room(w, room)
                .into_iter()
                .map(rhai::Dynamic::from)
                .collect()
        })
        .unwrap_or_default()
    });

    // Filtered hostile targets in the current room for AoE scripts.
    engine.register_fn("hostile_targets_in_room", || -> rhai::Array {
        let Some(ctx) = current_script_context() else {
            return Vec::new();
        };
        let Some(room) = ctx.room else {
            return Vec::new();
        };
        let actor = ctx.actor.unwrap_or(ctx.entity);
        with_current_world(|w| {
            let actor_is_player = w
                .query_one::<&oxide_core::Player>(actor)
                .is_ok_and(|mut q| q.get().is_some());
            let actor_switched_orig = w
                .query_one::<&oxide_core::Switched>(actor)
                .ok()
                .and_then(|mut q| q.get().map(|s| s.original_entity));
            let actor_group = w
                .query_one::<&oxide_core::GroupMember>(actor)
                .ok()
                .and_then(|mut q| q.get().map(|gm| gm.group_id));

            oxide_core::util::entities_in_room(w, room)
                .into_iter()
                .filter(|&ent| {
                    if ent == actor || actor_switched_orig == Some(ent) {
                        return false;
                    }
                    let alive = w
                        .query_one::<&oxide_core::Health>(ent)
                        .ok()
                        .and_then(|mut q| q.get().map(|h| h.current > 0))
                        .unwrap_or(false);
                    if !alive {
                        return false;
                    }
                    let obs_orig = oxide_core::resolve_original_entity(w, actor);
                    let obs_access = oxide_core::effective_access_level(w, actor);
                    let obs_holylight = w
                        .query_one::<&oxide_core::HolyLight>(obs_orig)
                        .is_ok_and(|mut q| q.get().is_some());
                    if !oxide_core::evaluate_visibility(
                        w,
                        Some(actor),
                        obs_access,
                        obs_holylight,
                        ent,
                    )
                    .can_see
                    {
                        return false;
                    }
                    let is_imm = w
                        .query_one::<&oxide_core::Immortal>(oxide_core::resolve_original_entity(
                            w, ent,
                        ))
                        .is_ok_and(|mut q| q.get().is_some());
                    if is_imm {
                        return false;
                    }
                    let is_friendly = w
                        .query_one::<&oxide_core::Friendly>(ent)
                        .is_ok_and(|mut q| q.get().is_some())
                        || w.query_one::<&oxide_core::Shopkeeper>(ent)
                            .is_ok_and(|mut q| q.get().is_some())
                        || w.query_one::<&oxide_core::Banker>(ent)
                            .is_ok_and(|mut q| q.get().is_some())
                        || w.query_one::<&oxide_core::Trainer>(ent)
                            .is_ok_and(|mut q| q.get().is_some());
                    if is_friendly {
                        return false;
                    }
                    let target_is_player = w
                        .query_one::<&oxide_core::Player>(ent)
                        .is_ok_and(|mut q| q.get().is_some());
                    let target_is_npc = w
                        .query_one::<&oxide_core::Npc>(ent)
                        .is_ok_and(|mut q| q.get().is_some());
                    if actor_is_player {
                        if target_is_player {
                            return false;
                        }
                        if let Some(gid) = actor_group {
                            let same_group = w
                                .query_one::<&oxide_core::GroupMember>(ent)
                                .ok()
                                .and_then(|mut q| q.get().map(|gm| gm.group_id == gid))
                                .unwrap_or(false);
                            if same_group {
                                return false;
                            }
                        }
                        true
                    } else if target_is_npc {
                        // NPCs do not hit other NPCs with AoE by default
                        false
                    } else {
                        // Matches players when actor is NPC, and plain test entities in Rhai tests
                        true
                    }
                })
                .map(rhai::Dynamic::from)
                .collect()
        })
        .unwrap_or_default()
    });

    // Combat-integrated damage dealing
    fn apply_script_damage(target: Entity, amount: i64, dtype: DamageType) -> i64 {
        let attacker = current_script_context()
            .and_then(|ctx| ctx.actor.or(Some(ctx.entity)))
            .unwrap_or(target);

        with_current_world(|w| {
            if attacker != target {
                let is_imm_plus = oxide_core::effective_access_level(w, attacker)
                    >= oxide_core::AccessLevel::Immortal;
                if !is_imm_plus {
                    if let Some(room) = oxide_core::get_pos_room(w, attacker) {
                        let is_safe = w
                            .query_one::<&oxide_core::RoomFlags>(room)
                            .ok()
                            .and_then(|mut q| q.get().map(|f| f.is_safe()))
                            .unwrap_or(false);
                        if is_safe {
                            if let Some(bridge) = oxide_core::get_message_bridge() {
                                bridge.send_to_entity(attacker, "Violence is not permitted here.");
                            }
                            return 0;
                        }
                    }
                    let target_orig = oxide_core::resolve_original_entity(w, target);
                    let attacker_orig = oxide_core::resolve_original_entity(w, attacker);
                    let target_is_imm = w
                        .query_one::<&oxide_core::Immortal>(target_orig)
                        .is_ok_and(|mut q| q.get().is_some());
                    if target_is_imm {
                        return 0;
                    }
                    let attacker_is_player = w
                        .query_one::<&oxide_core::Player>(attacker_orig)
                        .is_ok_and(|mut q| q.get().is_some());
                    let target_is_player = w
                        .query_one::<&oxide_core::Player>(target_orig)
                        .is_ok_and(|mut q| q.get().is_some());
                    if attacker_is_player && target_is_player {
                        if let Some(bridge) = oxide_core::get_message_bridge() {
                            bridge.send_to_entity(attacker, "You cannot attack other players yet.");
                        }
                        return 0;
                    }
                }
                let switched_orig = w
                    .query_one::<&oxide_core::Switched>(attacker)
                    .ok()
                    .and_then(|mut q| q.get().map(|s| s.original_entity));
                if switched_orig == Some(target) {
                    if let Some(bridge) = oxide_core::get_message_bridge() {
                        bridge.send_to_entity(attacker, "You cannot attack your own body.");
                    }
                    return 0;
                }
            }

            let (mob_template_id, mob_level) = w
                .query_one::<(&oxide_core::Npc, Option<&oxide_core::Level>)>(target)
                .ok()
                .and_then(|mut q| {
                    q.get()
                        .map(|(npc, lvl)| (Some(npc.template_id.clone()), lvl.map_or(1, |l| l.0)))
                })
                .unwrap_or((None, 1));

            let (final_dmg, killed, _unconscious, _xp, corpse) =
                oxide_core::systems::combat::apply_damage(
                    w,
                    attacker,
                    target,
                    amount as i32,
                    dtype,
                );
            if killed && attacker != target {
                if let Some(ref mob_id) = mob_template_id {
                    if let Some(templates) = oxide_core::templates::get_global_templates() {
                        if let Some(corpse_ent) = corpse {
                            oxide_core::spawn_corpse_loot(
                                w, corpse_ent, mob_id, mob_level, &templates,
                            );
                        }
                        let is_player_attacker = w
                            .query_one::<&oxide_core::Player>(attacker)
                            .is_ok_and(|mut q| q.get().is_some());
                        if is_player_attacker {
                            let hook_msgs =
                                oxide_core::resolve_npc_kill_hooks(w, attacker, mob_id, &templates);
                            if let Some(bridge) = oxide_core::get_message_bridge() {
                                for (player, msg) in hook_msgs {
                                    bridge.send_to_entity(player, &msg);
                                }
                            }
                        }
                    }
                }
                let is_player_attacker = w
                    .query_one::<&oxide_core::Player>(attacker)
                    .is_ok_and(|mut q| q.get().is_some());
                if is_player_attacker {
                    let recipients = oxide_core::eligible_group_members_in_room(w, attacker);
                    for recipient in recipients {
                        let is_player = w
                            .query_one::<&oxide_core::Player>(recipient)
                            .is_ok_and(|mut q| q.get().is_some());
                        if !is_player {
                            continue;
                        }
                        let msgs = crate::trigger_award_xp(w, recipient);
                        if !msgs.is_empty() {
                            if let Some(bridge) = oxide_core::get_message_bridge() {
                                for msg in msgs {
                                    bridge.send_to_entity(recipient, &msg);
                                }
                            }
                        }
                    }
                }
            }
            final_dmg as i64
        })
        .unwrap_or(0)
    }

    engine.register_fn(
        "damage",
        |target: Entity, amount: i64, damage_type_str: String| -> i64 {
            let dtype = DamageType::from_str(&damage_type_str).unwrap_or(DamageType::Magic);
            apply_script_damage(target, amount, dtype)
        },
    );

    engine.register_fn("damage", |target: Entity, amount: i64| -> i64 {
        apply_script_damage(target, amount, DamageType::True)
    });
}

pub fn register_test_helpers(engine: &mut Engine) {
    engine.register_fn("spawn_test_room", |name: String| -> Entity {
        with_current_world(|w| {
            w.spawn((
                oxide_core::Room::new(name.clone(), format!("A test room named {}", name)),
                oxide_core::RoomKey(format!("test:{}", name.to_lowercase().replace(' ', "_"))),
                oxide_core::RoomExits(Vec::new()),
            ))
        })
        .unwrap_or(Entity::DANGLING)
    });
    engine.register_fn(
        "add_test_exit",
        |room: Entity, dir_str: String, dest: Entity, closed: bool, locked: bool| {
            with_current_world(|w| {
                if let Some(dir) = oxide_core::Direction::from_short(&dir_str)
                    .or_else(|| oxide_core::Direction::from_long(&dir_str))
                {
                    let mut exit = oxide_core::Exit::new(dir, dest);
                    exit.set_closed(closed);
                    exit.set_locked(locked);
                    if let Ok(mut q) = w.query_one::<&mut oxide_core::RoomExits>(room) {
                        if let Some(exits) = q.get() {
                            exits.0.retain(|e| e.direction != dir);
                            exits.0.push(exit);
                            return;
                        }
                    }
                    let _ = w.insert(room, (oxide_core::RoomExits(vec![exit]),));
                }
            });
        },
    );
}
