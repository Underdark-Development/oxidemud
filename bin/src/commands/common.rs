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

/// Find an online player visible/targetable to `observer` under `action` rules.
/// Resolves `Switched` staff by their original player name.
/// For `TargetAction::Communicate`, Void-isolated targets are still returned so
/// callers can reply with `"They cannot be reached."` rather than leaking Wizin.
pub fn find_visible_online_player(
    world: &core::World,
    registry: &ConnectionRegistry,
    observer: core::Entity,
    observer_access: core::AccessLevel,
    name: &str,
    action: core::TargetAction,
) -> Option<core::Entity> {
    let lower_name = name.to_lowercase();
    let candidates: Vec<core::Entity> = registry
        .connected_entities()
        .into_iter()
        .filter(
            |&e| match is_targetable_by(world, observer, observer_access, e, action) {
                Ok(()) => true,
                Err(core::TargetDenyReason::VoidIsolated)
                    if action == core::TargetAction::Communicate =>
                {
                    true
                }
                Err(_) => false,
            },
        )
        .filter(|&e| {
            let orig = core::resolve_original_entity(world, e);
            core::get_name(world, orig)
                .or_else(|| core::get_name(world, e))
                .is_some_and(|n| n.0.to_lowercase().starts_with(&lower_name))
        })
        .collect();

    if let Some(&exact) = candidates.iter().find(|&&e| {
        let orig = core::resolve_original_entity(world, e);
        core::get_name(world, orig)
            .or_else(|| core::get_name(world, e))
            .is_some_and(|n| n.0.to_lowercase() == lower_name)
    }) {
        return Some(exact);
    }

    if candidates.len() == 1 {
        Some(candidates[0])
    } else {
        None
    }
}

pub fn broadcast_to_room_perceived(
    world: &core::World,
    registry: &ConnectionRegistry,
    room: core::Entity,
    actor: core::Entity,
    is_movement: bool,
    named_msg: &str,
    someone_msg: Option<&str>,
) {
    let named = if named_msg.ends_with("\r\n") {
        named_msg.to_string()
    } else {
        format!("{named_msg}\r\n")
    };
    let someone_owned = someone_msg.map(|m| {
        if m.ends_with("\r\n") {
            m.to_string()
        } else {
            format!("{m}\r\n")
        }
    });
    registry.broadcast_to_room_perceived(
        world,
        room,
        actor,
        is_movement,
        &named,
        someone_owned.as_deref(),
    );
}

pub fn is_targetable_by(
    world: &core::World,
    observer: core::Entity,
    observer_access: core::AccessLevel,
    target: core::Entity,
    action: core::TargetAction,
) -> Result<(), core::TargetDenyReason> {
    let orig_obs = core::resolve_original_entity(world, observer);
    let eff_access = observer_access.max(core::effective_access_level(world, observer));
    let has_explicit_holylight = world
        .query_one::<&core::HolyLight>(orig_obs)
        .is_ok_and(|mut q| q.get().is_some());
    core::check_targetable(
        world,
        Some(observer),
        eff_access,
        has_explicit_holylight,
        target,
        action,
    )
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
#[allow(dead_code)]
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

/// Combined visibility check (`Wizin` + stealth + ghost + blindness) for `observer` perceiving `target`.
pub fn can_observer_see_entity(
    world: &core::World,
    observer: core::Entity,
    observer_access: core::AccessLevel,
    target: core::Entity,
) -> bool {
    let orig_obs = core::resolve_original_entity(world, observer);
    let has_explicit_holylight = world
        .query_one::<&core::HolyLight>(orig_obs)
        .is_ok_and(|mut q| q.get().is_some());
    core::evaluate_visibility(
        world,
        Some(observer),
        observer_access,
        has_explicit_holylight,
        target,
    )
    .can_see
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
