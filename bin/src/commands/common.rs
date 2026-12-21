use oxide_core as core;
use oxide_server::{Connection, ConnectionFlag, ConnectionRegistry};

pub fn send_formatted(conn: &mut dyn Connection, text: &core::format::RichText) {
    let ansi = conn.flags().has(ConnectionFlag::Ansi);
    let blink = conn.flags().has(ConnectionFlag::Blink);
    let width = conn.screen_width() as usize;
    conn.send_line(&text.render_wrapped(width, ansi, blink));
}

pub fn broadcast_to_room_except(
    world: &core::World,
    registry: &ConnectionRegistry,
    room: core::Entity,
    except: core::Entity,
    message: &str,
) {
    let bytes = format!("{}\r\n", message).into_bytes();
    for &other in &registry.occupants(world, room) {
        if other == except {
            continue;
        }
        if let Some(tx) = registry.sender(other) {
            let _ = tx.send(bytes.clone());
        }
    }
}

pub fn send_to_online_player(registry: &ConnectionRegistry, entity: core::Entity, message: &str) {
    if let Some(tx) = registry.sender(entity) {
        let text = core::format::parse_tags(message);
        let rendered = text.render(true, true);
        let _ = tx.send(format!("{}\r\n", rendered).into_bytes());
    }
}

pub fn send_to_conn(conn: &mut dyn Connection, message: &str) {
    let text = core::format::parse_tags(message);
    send_formatted(conn, &text);
}

/// Whether a non-staff actor is gagged from sending world-facing comms
/// (tells, replies, whispers, channels, shouts, group chat, emotes-via-remote)
/// from the Void. Only room-local communication (`say`, `emote`) is allowed in
/// the Void.
pub fn void_gags_sending(world: &core::World, entity: core::Entity) -> bool {
    core::is_void_isolated(world, entity)
}

/// Whether a non-staff sender's message must be withheld from a Void-isolated
/// recipient. Staff senders always reach any player, including Void occupants.
pub fn void_blocks_delivery(
    world: &core::World,
    sender: core::Entity,
    recipient: core::Entity,
) -> bool {
    core::is_void_isolated(world, recipient) && !core::is_staff(world, sender)
}

pub fn find_online_player(
    world: &core::World,
    registry: &ConnectionRegistry,
    name: &str,
) -> Option<core::Entity> {
    let lower_name = name.to_lowercase();
    let candidates: Vec<core::Entity> = registry
        .connected_entities()
        .into_iter()
        .filter(|&e| {
            if let Some(n) = core::get_name(world, e) {
                n.0.to_lowercase().starts_with(&lower_name)
            } else {
                false
            }
        })
        .collect();

    if let Some(&exact) = candidates.iter().find(|&&e| {
        if let Some(n) = core::get_name(world, e) {
            n.0.to_lowercase() == lower_name
        } else {
            false
        }
    }) {
        return Some(exact);
    }

    if candidates.len() == 1 {
        Some(candidates[0])
    } else {
        None
    }
}

pub fn format_ghost_text(text: &str) -> String {
    let mut out = String::new();
    let mut use_cyan = true;
    for c in text.chars() {
        if c.is_whitespace() {
            out.push(c);
        } else {
            if use_cyan {
                out.push_str(&format!("{{cyan}}{c}"));
            } else {
                out.push_str(&format!("{{brightblue}}{c}"));
            }
            use_cyan = !use_cyan;
        }
    }
    out.push_str("{/}");
    out
}

pub fn find_item_in_inventory(
    world: &core::World,
    player: core::Entity,
    query: &str,
) -> Option<core::Entity> {
    let inv_items = world
        .query_one::<&core::Inventory>(player)
        .ok()?
        .get()?
        .0
        .clone();
    let candidates: Vec<(String, core::Entity)> = inv_items
        .iter()
        .filter_map(|&e| core::get_name(world, e).map(|n| (n.0.clone(), e)))
        .collect();
    match core::trie::trie_match(query, candidates) {
        core::trie::TrieMatch::One(e) => Some(e),
        core::trie::TrieMatch::Many(items) => items.into_iter().next(),
        core::trie::TrieMatch::None => None,
    }
}

pub fn find_item_in_room(
    world: &core::World,
    room: core::Entity,
    query: &str,
) -> Option<core::Entity> {
    let floor_items = world
        .query_one::<&core::FloorItems>(room)
        .ok()?
        .get()?
        .0
        .clone();
    let candidates: Vec<(String, core::Entity)> = floor_items
        .iter()
        .filter_map(|&e| core::get_name(world, e).map(|n| (n.0.clone(), e)))
        .collect();
    match core::trie::trie_match(query, candidates) {
        core::trie::TrieMatch::One(e) => Some(e),
        core::trie::TrieMatch::Many(items) => items.into_iter().next(),
        core::trie::TrieMatch::None => None,
    }
}

pub fn find_item_in_inv_or_room(
    world: &core::World,
    player: core::Entity,
    room: core::Entity,
    query: &str,
) -> Option<core::Entity> {
    find_item_in_inventory(world, player, query).or_else(|| find_item_in_room(world, room, query))
}

/// Find an equipped item on `player` matching `query` via trie matching.
pub fn find_item_in_equipment(
    world: &core::World,
    player: core::Entity,
    query: &str,
) -> Option<(core::EquipmentSlot, core::Entity)> {
    let slots = world
        .query_one::<&core::Equipment>(player)
        .ok()?
        .get()?
        .slots
        .clone();
    let candidates: Vec<(String, usize)> = slots
        .iter()
        .enumerate()
        .filter_map(|(idx, (_, e))| core::get_name(world, *e).map(|n| (n.0.clone(), idx)))
        .collect();
    let idx = match core::trie::trie_match(query, candidates) {
        core::trie::TrieMatch::One(i) => i,
        core::trie::TrieMatch::Many(items) => items.into_iter().next()?,
        core::trie::TrieMatch::None => return None,
    };
    slots.get(idx).cloned()
}

/// Posture requirement when validating whether a player can perform an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionPosture {
    /// Allows standing, sitting, or resting (blocks dead, unconscious, sleeping, stunned, casting).
    AllowSittingResting,
    /// Requires standing (blocks dead, unconscious, sleeping, stunned, casting, sitting, resting).
    RequireStanding,
}

/// Validate that `entity`'s current `PlayerState` permits an action requiring `posture`.
///
/// Entities without a `PlayerState` component (such as minimal test fixtures) are allowed.
pub fn require_conscious_action(
    world: &core::World,
    entity: core::Entity,
    posture: ActionPosture,
) -> Result<(), &'static str> {
    let Ok(mut q) = world.query_one::<&core::PlayerState>(entity) else {
        return Ok(());
    };
    let Some(ps) = q.get() else {
        return Ok(());
    };
    match ps {
        core::PlayerState::Dead | core::PlayerState::Resting(core::RestState::Dead) => {
            Err("You cannot do that while dead.")
        }
        core::PlayerState::Resting(core::RestState::Unconscious) => {
            Err("You are unconscious and cannot do that.")
        }
        core::PlayerState::Resting(core::RestState::Sleeping) => {
            Err("You cannot do that while sleeping. Try waking up first.")
        }
        core::PlayerState::Stunned { .. } => Err("You are stunned and cannot do that."),
        core::PlayerState::Casting { .. } => Err("You are too busy casting to do that."),
        core::PlayerState::Resting(core::RestState::Sitting | core::RestState::Resting) => {
            match posture {
                ActionPosture::AllowSittingResting => Ok(()),
                ActionPosture::RequireStanding => Err("You must be standing to do that."),
            }
        }
        core::PlayerState::Resting(core::RestState::Standing) => Ok(()),
    }
}

/// Returns true if `entity` is currently dead (ghost form).
pub fn is_player_ghost(world: &core::World, entity: core::Entity) -> bool {
    world
        .query_one::<&core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| {
            q.get().map(|s| {
                matches!(
                    s,
                    core::PlayerState::Dead | core::PlayerState::Resting(core::RestState::Dead)
                )
            })
        })
        .unwrap_or(false)
}

/// Returns true if `observer` has an active effect enabling ghost/invisible detection.
pub fn can_detect_ghost(world: &core::World, observer: core::Entity) -> bool {
    if let Ok(mut q) = world.query_one::<&Vec<core::ActiveEffect>>(observer) {
        if let Some(effects) = q.get() {
            for eff in effects {
                if let Some(stat) = &eff.stat {
                    let lower = stat.to_lowercase();
                    if lower.contains("detect_invisible")
                        || lower.contains("detect_undead")
                        || lower.contains("detect-invisible")
                        || lower.contains("detect-undead")
                    {
                        return true;
                    }
                }
                let source_lower = eff.source.to_lowercase();
                if source_lower.contains("detect_invisible")
                    || source_lower.contains("detect_undead")
                    || source_lower.contains("detect-invisible")
                    || source_lower.contains("detect-undead")
                {
                    return true;
                }
            }
        }
    }
    false
}

/// Returns true if `observer_access` meets or exceeds `target`'s `Wizin` level.
/// Admin `wizin 4` hides from other Admins unless they have `HolyLight` enabled.
pub fn can_see_wizin(
    world: &core::World,
    observer_access: core::AccessLevel,
    target: core::Entity,
) -> bool {
    core::can_see_wizin(world, observer_access, false, target)
}

/// Returns true if `observer` can see `target` under `Wizin` rules (honoring Admin `HolyLight`).
pub fn can_see_wizin_by(
    world: &core::World,
    observer: core::Entity,
    observer_access: core::AccessLevel,
    target: core::Entity,
) -> bool {
    let orig_obs = core::resolve_original_entity(world, observer);
    let orig_target = core::resolve_original_entity(world, target);
    if orig_obs == orig_target {
        return true;
    }
    let has_explicit_holylight = world
        .query_one::<&core::HolyLight>(orig_obs)
        .is_ok_and(|mut q| q.get().is_some());
    core::can_see_wizin(world, observer_access, has_explicit_holylight, orig_target)
}

/// Returns true if `observer` can perceive `target` when `target` is in ghost form.
pub fn can_see_ghost(
    world: &core::World,
    observer: core::Entity,
    observer_access: core::AccessLevel,
    target: core::Entity,
) -> bool {
    if !is_player_ghost(world, target) {
        return true;
    }
    observer_access >= core::AccessLevel::Immortal
        || is_player_ghost(world, observer)
        || can_detect_ghost(world, observer)
}

/// Combined visibility check (`Wizin` + ghost) for `observer` perceiving `target`.
pub fn can_observer_see_entity(
    world: &core::World,
    observer: core::Entity,
    observer_access: core::AccessLevel,
    target: core::Entity,
) -> bool {
    can_see_wizin_by(world, observer, observer_access, target)
        && can_see_ghost(world, observer, observer_access, target)
}

/// Returns true if `observer` is staff (`Immortal+`) or has `HolyLight`.
pub fn has_holy_light(
    world: &core::World,
    observer: core::Entity,
    observer_access: core::AccessLevel,
) -> bool {
    observer_access >= core::AccessLevel::Immortal
        || world
            .query_one::<&core::HolyLight>(observer)
            .ok()
            .is_some_and(|mut q| q.get().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_require_conscious_action_all_states() {
        let mut world = core::World::new();
        let e = world.spawn(());
        assert!(require_conscious_action(&world, e, ActionPosture::RequireStanding).is_ok());

        world
            .insert(e, (core::PlayerState::Resting(core::RestState::Standing),))
            .unwrap();
        assert!(require_conscious_action(&world, e, ActionPosture::AllowSittingResting).is_ok());
        assert!(require_conscious_action(&world, e, ActionPosture::RequireStanding).is_ok());

        for rest in [core::RestState::Sitting, core::RestState::Resting] {
            world
                .insert(e, (core::PlayerState::Resting(rest),))
                .unwrap();
            assert!(
                require_conscious_action(&world, e, ActionPosture::AllowSittingResting).is_ok()
            );
            assert!(require_conscious_action(&world, e, ActionPosture::RequireStanding).is_err());
        }

        let blocked_states = [
            core::PlayerState::Dead,
            core::PlayerState::Resting(core::RestState::Dead),
            core::PlayerState::Resting(core::RestState::Unconscious),
            core::PlayerState::Resting(core::RestState::Sleeping),
            core::PlayerState::Stunned { remaining_ms: 2000 },
            core::PlayerState::Casting { remaining_ms: 2000 },
        ];
        for state in blocked_states {
            world.insert(e, (state,)).unwrap();
            assert!(
                require_conscious_action(&world, e, ActionPosture::AllowSittingResting).is_err()
            );
            assert!(require_conscious_action(&world, e, ActionPosture::RequireStanding).is_err());
        }
    }
}

/// Reconcile gather quest objectives for `player` and check for level-up XP
/// rewards if any quest auto-completed.
pub fn reconcile_quests_and_award_xp(
    world: &mut core::World,
    conn: &mut dyn Connection,
    player: core::Entity,
    templates: &core::templates::TemplateRegistry,
) {
    let msgs = core::reconcile_gather_objectives(world, player, templates);
    if !msgs.is_empty() {
        for msg in msgs {
            conn.send_line(&msg);
        }
        for msg in oxide_server::award_xp(world, player) {
            conn.send_line(&msg);
        }
    }
}
