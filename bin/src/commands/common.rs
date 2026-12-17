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
