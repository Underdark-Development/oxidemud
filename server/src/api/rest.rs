use axum::{
    Json,
    extract::{Extension, Path},
    http::StatusCode,
};
use tracing;

use super::*;

pub(super) fn access_level_from_str(level: &str) -> oxide_core::AccessLevel {
    match level.to_lowercase().as_str() {
        "admin" => oxide_core::AccessLevel::Admin,
        "god" => oxide_core::AccessLevel::God,
        "immortal" => oxide_core::AccessLevel::Immortal,
        "builder" => oxide_core::AccessLevel::Builder,
        _ => oxide_core::AccessLevel::Player,
    }
}

pub(super) async fn list_players_for_user(
    Extension(user): Extension<AuthedUser>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let observer_access = access_level_from_str(&user.access_level);
    list_players_filtered(observer_access).await
}

pub(super) async fn list_players_filtered(
    observer_access: oxide_core::AccessLevel,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let world_lock = crate::get_world().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let world = world_lock.lock().await;
    let registry_lock = crate::get_registry().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let reg = registry_lock.lock().await;

    let mut players_list = Vec::new();
    let entities = reg.connected_entities();

    for active_entity in entities {
        let entity = reg.original_entity(active_entity).unwrap_or(active_entity);
        if !oxide_core::can_see_wizin(&world, observer_access, false, entity) {
            continue;
        }
        let name = if let Ok(mut q) = world.query_one::<&oxide_core::Name>(entity) {
            q.get()
                .map(|n| n.0.clone())
                .unwrap_or_else(|| "Unknown".to_string())
        } else {
            "Unknown".to_string()
        };

        let level = if let Ok(mut q) = world.query_one::<&oxide_core::Level>(entity) {
            q.get().map(|l| l.0).unwrap_or(1)
        } else {
            1
        };

        let class = if let Ok(mut q) = world.query_one::<&oxide_core::Class>(entity) {
            q.get()
                .map(|c| c.0.clone())
                .unwrap_or_else(|| "None".to_string())
        } else {
            "None".to_string()
        };

        let race = if let Ok(mut q) = world.query_one::<&oxide_core::Race>(entity) {
            q.get()
                .map(|r| r.0.clone())
                .unwrap_or_else(|| "None".to_string())
        } else {
            "None".to_string()
        };

        let room_key =
            if let Ok(mut q_pos) = world.query_one::<&oxide_core::Position>(active_entity) {
                if let Some(pos) = q_pos.get() {
                    if let Ok(mut q_rk) = world.query_one::<&oxide_core::RoomKey>(pos.room) {
                        q_rk.get()
                            .map(|rk| rk.0.clone())
                            .unwrap_or_else(|| "Unknown".to_string())
                    } else {
                        "Unknown".to_string()
                    }
                } else {
                    "Unknown".to_string()
                }
            } else {
                "Unknown".to_string()
            };

        players_list.push(serde_json::json!({
            "entity_id": entity.id(),
            "name": name,
            "level": level,
            "class": class,
            "race": race,
            "room_key": room_key,
        }));
    }

    players_list.sort_by(|a, b| {
        let an = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let bn = b.get("name").and_then(|v| v.as_str()).unwrap_or("");
        an.to_lowercase().cmp(&bn.to_lowercase())
    });

    Ok(Json(serde_json::json!(players_list)))
}

pub(super) fn load_player_data_from_db(
    db: &oxide_data::Database,
    name: &str,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let conn = db.conn();
    let char_row = match oxide_data::get_character_by_name(conn, name) {
        Ok(Some(row)) => row,
        Ok(None) => {
            return Err((
                StatusCode::NOT_FOUND,
                format!("Character '{}' not found", name),
            ));
        }
        Err(e) => {
            tracing::error!(character = %name, error = %e, "Database error loading character state");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {e}"),
            ));
        }
    };

    let entity_id = char_row.entity_id;

    let attrs = oxide_data::load_attributes_component(conn, entity_id)
        .ok()
        .flatten()
        .unwrap_or(oxide_data::AttributesRow {
            strength: 10,
            dexterity: 10,
            intelligence: 10,
            wisdom: 10,
            constitution: 10,
            charisma: 10,
        });

    let hp = oxide_data::load_health_component(conn, entity_id)
        .ok()
        .flatten()
        .unwrap_or((20, 20));

    let mana_current = oxide_data::load_mana_component(conn, entity_id)
        .ok()
        .flatten()
        .map(|(cur, _)| cur)
        .unwrap_or(0);

    let stamina_current = oxide_data::load_stamina_component(conn, entity_id)
        .ok()
        .flatten()
        .map(|(cur, _)| cur)
        .unwrap_or(0);

    let level = oxide_data::load_level_component(conn, entity_id)
        .ok()
        .flatten()
        .unwrap_or(1);

    let xp = oxide_data::load_experience_component(conn, entity_id)
        .ok()
        .flatten()
        .unwrap_or(0);

    let alignment = oxide_data::load_alignment_component(conn, entity_id)
        .ok()
        .flatten()
        .unwrap_or_default();

    let gold = oxide_data::load_golds_component(conn, entity_id)
        .ok()
        .flatten()
        .unwrap_or((0, 0, 0, 0));

    let bank_gold = oxide_data::load_bank_account_component(conn, entity_id)
        .ok()
        .flatten()
        .unwrap_or(0);

    let deity = oxide_data::load_deity_component(conn, entity_id)
        .ok()
        .flatten();

    let skills_map = oxide_data::load_skills(conn, entity_id).unwrap_or_default();

    let quest_log = oxide_data::load_quest_log_component(conn, entity_id)
        .ok()
        .flatten()
        .map(|json| serde_json::from_str::<oxide_core::QuestLog>(&json).unwrap_or_default())
        .unwrap_or_default();

    let completed_quests: Vec<String> = quest_log.completed.iter().cloned().collect();
    let active_quests_count = quest_log.active.len();

    let faction_standing = oxide_data::load_faction_standing_component(conn, entity_id)
        .ok()
        .flatten()
        .map(|json| serde_json::from_str::<oxide_core::FactionStanding>(&json).unwrap_or_default())
        .unwrap_or_default();

    let inv_rows = oxide_data::load_inventory(conn, entity_id).unwrap_or_default();
    let mut inventory = Vec::new();
    for (item_db_id, _) in inv_rows {
        if let Ok(Some(template_id)) = oxide_data::load_item_component(conn, item_db_id) {
            inventory.push(template_id);
        }
    }

    let eq_rows = oxide_data::load_equipment(conn, entity_id).unwrap_or_default();
    let mut equipment = std::collections::HashMap::new();
    for (slot_str, item_db_id) in eq_rows {
        if let Ok(Some(template_id)) = oxide_data::load_item_component(conn, item_db_id) {
            equipment.insert(slot_str, template_id);
        }
    }

    Ok(serde_json::json!({
        "name": char_row.name,
        "race_id": char_row.race,
        "class_id": char_row.class,
        "level": level,
        "experience": xp,
        "alignment": alignment,
        "deity": deity,
        "current_room_key": char_row.current_room_key,
        "gold": {
            "platinum": gold.0,
            "gold": gold.1,
            "silver": gold.2,
            "copper": gold.3
        },
        "bank_copper": bank_gold,
        "active_quests_count": active_quests_count,
        "attributes": {
            "strength": attrs.strength,
            "dexterity": attrs.dexterity,
            "intelligence": attrs.intelligence,
            "wisdom": attrs.wisdom,
            "constitution": attrs.constitution,
            "charisma": attrs.charisma
        },
        "health": {
            "current": hp.0,
            "max": hp.1
        },
        "mana": {
            "current": mana_current,
            "max": oxide_core::Mana::from_formula(level as u16, attrs.intelligence as u16, attrs.wisdom as u16).max
        },
        "stamina": {
            "current": stamina_current,
            "max": oxide_core::Stamina::from_formula(level as u16, attrs.strength as u16, attrs.dexterity as u16).max
        },
        "skills": skills_map,
        "completed_quests": completed_quests,
        "faction_standings": faction_standing.standings,
        "inventory": inventory,
        "equipment": equipment
    }))
}

pub(super) async fn get_character_state_for_user(
    user: &AuthedUser,
    name: &str,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let is_imm = matches!(
        user.access_level.to_lowercase().as_str(),
        "immortal" | "god" | "admin"
    );
    let db_lock = crate::get_db().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Database unavailable".to_string(),
    ))?;
    let db = db_lock.lock().await;
    if !is_imm {
        let char_row = oxide_data::get_character_by_name(db.conn(), name)
            .map_err(|e| {
                tracing::error!(character = %name, error = %e, "Database error looking up character");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Database error: {e}"),
                )
            })?
            .ok_or_else(|| {
                (
                    StatusCode::NOT_FOUND,
                    format!("Character '{name}' not found"),
                )
            })?;
        if let Ok(Some(acc)) = oxide_data::get_account_by_id(db.conn(), char_row.account_id) {
            if !acc.username.eq_ignore_ascii_case(&user.username) {
                tracing::warn!(
                    target: "security",
                    user = %user.username,
                    character = %name,
                    "Rejected cross-account character state inspection"
                );
                return Err((
                    StatusCode::FORBIDDEN,
                    "forbidden: players may only inspect their own characters".to_string(),
                ));
            }
        } else {
            tracing::warn!(
                target: "security",
                user = %user.username,
                character = %name,
                "Rejected cross-account character state inspection"
            );
            return Err((StatusCode::FORBIDDEN, "forbidden".to_string()));
        }
    }
    load_player_data_from_db(&db, name)
}

pub(super) async fn get_character_state(
    Extension(user): Extension<AuthedUser>,
    Path(name): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    get_character_state_for_user(&user, &name).await.map(Json)
}

fn find_player_entity(world: &oxide_core::World, player_name: &str) -> Option<oxide_core::Entity> {
    let needle = player_name.to_lowercase();
    for (entity, (name_comp, _player)) in world
        .query::<(oxide_core::Entity, (&oxide_core::Name, &oxide_core::Player))>()
        .iter()
    {
        if name_comp.0.to_lowercase() == needle {
            return Some(entity);
        }
    }
    None
}

fn check_staff_target(
    world: &oxide_core::World,
    user: &AuthedUser,
    target: oxide_core::Entity,
    target_label: &str,
) -> Result<(), (StatusCode, String)> {
    let caller_access = access_level_from_str(&user.access_level);
    match oxide_core::check_targetable(
        world,
        None,
        caller_access,
        false,
        target,
        oxide_core::TargetAction::StaffAction,
    ) {
        Ok(()) => Ok(()),
        Err(oxide_core::TargetDenyReason::NotVisible) => Err((
            StatusCode::NOT_FOUND,
            format!("Target '{target_label}' not found"),
        )),
        Err(oxide_core::TargetDenyReason::ImmortalProtected) | Err(_) => Err((
            StatusCode::FORBIDDEN,
            "Target outranks your access level".to_string(),
        )),
    }
}

pub(super) async fn imm_put_item_core(
    params: PutItemParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let templates = crate::get_templates().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Templates registry unavailable".to_string(),
    ))?;
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let registry_lock = crate::get_registry().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Connection registry unavailable".to_string(),
    ))?;

    // Check item exists
    let item_def = templates.items.get(&params.item_template_id).ok_or((
        StatusCode::BAD_REQUEST,
        format!("Item template '{}' not found", params.item_template_id),
    ))?;

    let count = params.count.unwrap_or(1).clamp(1, u8::MAX as u32) as u8;

    let mut world = world_lock.lock().await;

    // Find player entity
    let player_entity = find_player_entity(&world, &params.player_name).ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;
    check_staff_target(&world, user, player_entity, &params.player_name)?;

    let has_inventory = world
        .query_one::<&oxide_core::Inventory>(player_entity)
        .ok()
        .and_then(|mut q| q.get().map(|_| ()))
        .is_some();
    if !has_inventory {
        return Err((
            StatusCode::BAD_REQUEST,
            "Player does not have an inventory component".to_string(),
        ));
    }

    // Spawn item using spawn_loot_item
    let spawn = oxide_core::systems::loot::ItemSpawn {
        template_id: params.item_template_id.clone(),
        count,
        quality: oxide_core::systems::loot::QualityTier::Common,
        prefix_ids: vec![],
        suffix_ids: vec![],
    };

    let item_entity = oxide_core::systems::loot::spawn_loot_item(&mut world, &spawn, &templates)
        .ok_or((
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to spawn item entity".to_string(),
        ))?;

    // Add to player's inventory
    let mut added = false;
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Inventory>(player_entity)
        && let Some(inv) = q.get()
    {
        inv.0.push(item_entity);
        added = true;
    }

    if !added {
        let _ = world.despawn(item_entity);
        return Err((
            StatusCode::BAD_REQUEST,
            "Player does not have an inventory component".to_string(),
        ));
    }
    let _ = world.insert(player_entity, (oxide_core::Dirty,));

    // Send line to player
    let reg = registry_lock.lock().await;
    if let Some(tx) = reg.sender(player_entity) {
        let msg = format!(
            "\r\nAn immortal has placed {} in your inventory!\r\n",
            item_def.name
        );
        let _ = tx.send(msg.into_bytes());
    }

    tracing::info!(
        target: "audit",
        user = %user.username,
        player = %params.player_name,
        item_template_id = %params.item_template_id,
        count,
        "API imm.put_item executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Placed {} (x{}) in {}'s inventory.", item_def.name, count, params.player_name)
    }))
}

pub(super) async fn imm_put_item(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<PutItemParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_put_item_core(params, &user).await?))
}

pub(super) async fn imm_teleport_core(
    params: TeleportParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let templates = crate::get_templates().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Templates registry unavailable".to_string(),
    ))?;
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let registry_lock = crate::get_registry().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Connection registry unavailable".to_string(),
    ))?;

    let mut world = world_lock.lock().await;

    // Find player entity
    let player_entity = find_player_entity(&world, &params.player_name).ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;
    check_staff_target(&world, user, player_entity, &params.player_name)?;

    // Find room entity
    let target_room = templates
        .find_room_by_key(&world, &params.room_key)
        .ok_or((
            StatusCode::BAD_REQUEST,
            format!("Room key '{}' not found", params.room_key),
        ))?;

    // Perform teleportation
    let mut current_pos = None;
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Position>(player_entity)
        && let Some(pos) = q.get()
    {
        current_pos = Some(pos.room);
        pos.room = target_room;
    }

    let current_room = current_pos.ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Player position component not found".to_string(),
    ))?;

    // Disengage combat on both the teleported player and any attacker targeting them.
    if let Ok(mut q) = world.query_one::<&mut oxide_core::CombatState>(player_entity)
        && let Some(cs) = q.get()
    {
        *cs = oxide_core::CombatState::NotInCombat;
    }
    for cs in world.query::<&mut oxide_core::CombatState>().iter() {
        if cs.target() == Some(player_entity) {
            *cs = oxide_core::CombatState::NotInCombat;
        }
    }
    let _ = world.insert(player_entity, (oxide_core::Dirty,));

    let reg = registry_lock.lock().await;

    // Broadcast departure and arrival respecting Wizin/visibility rules.
    let player_name_str = if let Ok(mut q) = world.query_one::<&oxide_core::Name>(player_entity) {
        q.get()
            .map(|n| n.0.clone())
            .unwrap_or_else(|| "Someone".to_string())
    } else {
        "Someone".to_string()
    };

    reg.broadcast_to_room_perceived(
        &world,
        current_room,
        player_entity,
        true,
        &format!("\r\n{} disappears in a puff of smoke.\r\n", player_name_str),
        Some("\r\nSomeone disappears in a puff of smoke.\r\n"),
    );
    reg.broadcast_to_room_perceived(
        &world,
        target_room,
        player_entity,
        true,
        &format!("\r\n{} arrives in a puff of smoke.\r\n", player_name_str),
        Some("\r\nSomeone arrives in a puff of smoke.\r\n"),
    );

    // Notify player and force look command
    if let Some(tx) = reg.sender(player_entity) {
        let msg = b"\r\nYou disappear in a puff of smoke and reappear elsewhere...\r\n";
        let _ = tx.send(msg.to_vec());
        drop(reg);
        drop(world);
        let _ = execute_forced_command(player_entity, "look").await;
    }

    tracing::info!(
        target: "audit",
        user = %user.username,
        player = %params.player_name,
        room_key = %params.room_key,
        "API imm.teleport executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Teleported {} to room key '{}'.", params.player_name, params.room_key)
    }))
}

pub(super) async fn imm_teleport(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<TeleportParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_teleport_core(params, &user).await?))
}

pub(super) async fn imm_force_command_core(
    params: ForceCommandParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    if !params.confirm {
        return Err((
            StatusCode::BAD_REQUEST,
            "This is a destructive operation. Set `confirm` to true to proceed.".to_string(),
        ));
    }

    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;

    let world = world_lock.lock().await;
    // Find player entity
    let player_entity = find_player_entity(&world, &params.player_name).ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;
    check_staff_target(&world, user, player_entity, &params.player_name)?;
    drop(world);

    execute_forced_command(player_entity, &params.command)
        .await
        .map_err(|e| (e, "Failed to execute forced command".to_string()))?;

    tracing::warn!(
        target: "audit",
        user = %user.username,
        player = %params.player_name,
        command = %params.command,
        "API imm.force_command executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Forced {} to run command '{}'.", params.player_name, params.command)
    }))
}

pub(super) async fn imm_force_command(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<ForceCommandParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_force_command_core(params, &user).await?))
}

pub(super) async fn imm_kick_core(
    params: KickParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    if !params.confirm {
        return Err((
            StatusCode::BAD_REQUEST,
            "This is a destructive operation. Set `confirm` to true to proceed.".to_string(),
        ));
    }

    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let registry_lock = crate::get_registry().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Connection registry unavailable".to_string(),
    ))?;

    let mut world = world_lock.lock().await;
    let reg = registry_lock.lock().await;

    let mut target_entity = None;
    for (entity, (name_comp, _player)) in world
        .query::<(oxide_core::Entity, (&oxide_core::Name, &oxide_core::Player))>()
        .iter()
    {
        if name_comp.0.eq_ignore_ascii_case(&params.player_name) {
            target_entity = Some(entity);
            break;
        }
    }
    let player_entity = target_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;
    check_staff_target(&world, user, player_entity, &params.player_name)?;

    let tx = reg.sender(player_entity).ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' is not connected", params.player_name),
    ))?;

    let _ = world.insert(player_entity, (oxide_core::Dirty,));

    let mut payload = b"\x00\xFFKICK:".to_vec();
    if let Some(msg) = params
        .message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.extend_from_slice(msg.as_bytes());
    }
    let _ = tx.send(payload);

    tracing::warn!(
        target: "audit",
        user = %user.username,
        player = %params.player_name,
        "API imm.kick executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Kicked player '{}'.", params.player_name)
    }))
}

pub(super) async fn imm_kick(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<KickParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_kick_core(params, &user).await?))
}

pub(super) async fn imm_set_stat_core(
    params: SetStatParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let entity = find_player_entity(&world, &params.player_name).ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;
    check_staff_target(&world, user, entity, &params.player_name)?;

    let mut updated = Vec::new();

    if (params.strength.is_some()
        || params.dexterity.is_some()
        || params.intelligence.is_some()
        || params.wisdom.is_some()
        || params.constitution.is_some()
        || params.charisma.is_some())
        && let Ok(mut q) = world.query_one::<&mut oxide_core::Attributes>(entity)
        && let Some(attrs) = q.get()
    {
        if let Some(val) = params.strength {
            attrs.strength = val;
            updated.push(format!("strength: {}", val));
        }
        if let Some(val) = params.dexterity {
            attrs.dexterity = val;
            updated.push(format!("dexterity: {}", val));
        }
        if let Some(val) = params.intelligence {
            attrs.intelligence = val;
            updated.push(format!("intelligence: {}", val));
        }
        if let Some(val) = params.wisdom {
            attrs.wisdom = val;
            updated.push(format!("wisdom: {}", val));
        }
        if let Some(val) = params.constitution {
            attrs.constitution = val;
            updated.push(format!("constitution: {}", val));
        }
        if let Some(val) = params.charisma {
            attrs.charisma = val;
            updated.push(format!("charisma: {}", val));
        }
    }

    if let Some(hp) = params.hp
        && let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(entity)
        && let Some(h) = q.get()
    {
        h.current = hp;
        updated.push(format!("hp: {}", hp));
    }

    if let Some(mana) = params.mana
        && let Ok(mut q) = world.query_one::<&mut oxide_core::Mana>(entity)
        && let Some(m) = q.get()
    {
        m.current = mana;
        updated.push(format!("mana: {}", mana));
    }

    if let Some(stamina) = params.stamina
        && let Ok(mut q) = world.query_one::<&mut oxide_core::Stamina>(entity)
        && let Some(s) = q.get()
    {
        s.current = stamina;
        updated.push(format!("stamina: {}", stamina));
    }

    if let Some(lvl) = params.level
        && let Ok(mut q) = world.query_one::<&mut oxide_core::Level>(entity)
        && let Some(l) = q.get()
    {
        l.0 = lvl;
        updated.push(format!("level: {}", lvl));
    }

    if let Some(xp) = params.xp
        && let Ok(mut q) = world.query_one::<&mut oxide_core::Experience>(entity)
        && let Some(x) = q.get()
    {
        x.0 = xp;
        updated.push(format!("xp: {}", xp));
    }

    let _ = world.insert(entity, (oxide_core::Dirty,));

    tracing::info!(
        target: "audit",
        user = %user.username,
        player = %params.player_name,
        updated = %updated.join(", "),
        "API imm.set_stat executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Updated stats for {}: {}", params.player_name, updated.join(", "))
    }))
}

pub(super) async fn imm_set_stat(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<SetStatParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_set_stat_core(params, &user).await?))
}

pub(super) async fn imm_load_mob_core(
    params: LoadMobParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let templates = crate::get_templates().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Templates registry unavailable".to_string(),
    ))?;
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let target_room = templates
        .find_room_by_key(&world, &params.room_key)
        .ok_or((
            StatusCode::BAD_REQUEST,
            format!("Room key '{}' not found", params.room_key),
        ))?;

    let mob_tpl = templates.mobs.get(&params.mob_template_id).ok_or((
        StatusCode::BAD_REQUEST,
        format!("Mob template '{}' not found", params.mob_template_id),
    ))?;

    let mob_entity = mob_tpl.spawn(&mut world, target_room, &templates);
    let _ = world.insert(mob_entity, (oxide_core::Dirty,));

    tracing::info!(
        target: "audit",
        user = %user.username,
        room_key = %params.room_key,
        mob_template_id = %params.mob_template_id,
        "API imm.load_mob executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Spawned mob '{}' in room '{}'.", mob_tpl.name, params.room_key)
    }))
}

pub(super) async fn imm_load_mob(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<LoadMobParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_load_mob_core(params, &user).await?))
}

pub(super) async fn imm_load_item_core(
    params: LoadItemParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let templates = crate::get_templates().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Templates registry unavailable".to_string(),
    ))?;
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let target_room = templates
        .find_room_by_key(&world, &params.room_key)
        .ok_or((
            StatusCode::BAD_REQUEST,
            format!("Room key '{}' not found", params.room_key),
        ))?;

    let item_def = templates.items.get(&params.item_template_id).ok_or((
        StatusCode::BAD_REQUEST,
        format!("Item template '{}' not found", params.item_template_id),
    ))?;

    let count = params.count.unwrap_or(1).clamp(1, u8::MAX as u32) as u8;
    let spawn = oxide_core::systems::loot::ItemSpawn {
        template_id: params.item_template_id.clone(),
        count,
        quality: oxide_core::systems::loot::QualityTier::Common,
        prefix_ids: vec![],
        suffix_ids: vec![],
    };

    let item_entity = oxide_core::systems::loot::spawn_loot_item(&mut world, &spawn, &templates)
        .ok_or((
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to spawn item entity".to_string(),
        ))?;

    let mut added_to_floor = false;
    if let Ok(mut q) = world.query_one::<&mut oxide_core::FloorItems>(target_room)
        && let Some(floor) = q.get()
    {
        floor.0.push(item_entity);
        added_to_floor = true;
    }
    if !added_to_floor {
        let _ = world.insert(target_room, (oxide_core::FloorItems(vec![item_entity]),));
    }
    let _ = world.insert(item_entity, (oxide_core::Dirty,));

    tracing::info!(
        target: "audit",
        user = %user.username,
        room_key = %params.room_key,
        item_template_id = %params.item_template_id,
        count,
        "API imm.load_item executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Spawned item '{}' (x{}) in room '{}'.", item_def.name, count, params.room_key)
    }))
}

pub(super) async fn imm_load_item(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<LoadItemParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_load_item_core(params, &user).await?))
}

pub(super) async fn imm_gecho_core(
    params: GechoParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let registry_lock = crate::get_registry().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Connection registry unavailable".to_string(),
    ))?;

    let reg = registry_lock.lock().await;
    let formatted_msg = format!("{}\r\n", params.message);
    reg.broadcast_all(&formatted_msg);

    tracing::warn!(
        target: "audit",
        user = %user.username,
        message = %params.message,
        "API imm.gecho executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Broadcasted global echo: '{}'", params.message)
    }))
}

pub(super) async fn imm_gecho(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<GechoParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_gecho_core(params, &user).await?))
}

pub(super) async fn imm_advance_core(
    params: AdvanceParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    if params.target_level == 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            "Target level must be at least 1.".to_string(),
        ));
    }
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let entity = find_player_entity(&world, &params.player_name).ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;
    check_staff_target(&world, user, entity, &params.player_name)?;

    let old_level = world
        .query_one::<&oxide_core::Level>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|l| l.0))
        .unwrap_or(1);

    if let Ok(mut q) = world.query_one::<&mut oxide_core::Level>(entity)
        && let Some(lvl) = q.get()
    {
        lvl.0 = params.target_level;
    }

    let attrs = world
        .query_one::<&oxide_core::Attributes>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();

    let formula_mana = oxide_core::Mana::from_formula(
        params.target_level as u16,
        attrs.intelligence as u16,
        attrs.wisdom as u16,
    );
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Mana>(entity)
        && let Some(mana) = q.get()
    {
        mana.max = formula_mana.max;
        if params.target_level >= old_level {
            mana.current = mana.max;
        } else {
            mana.current = mana.current.min(mana.max);
        }
    }

    let formula_stamina = oxide_core::Stamina::from_formula(
        params.target_level as u16,
        attrs.strength as u16,
        attrs.dexterity as u16,
    );
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Stamina>(entity)
        && let Some(stamina) = q.get()
    {
        stamina.max = formula_stamina.max;
        if params.target_level >= old_level {
            stamina.current = stamina.max;
        } else {
            stamina.current = stamina.current.min(stamina.max);
        }
    }

    if let Some(templates) = crate::get_templates() {
        let class_id = world
            .query_one::<&oxide_core::Class>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|c| c.0.clone()))
            .unwrap_or_default();
        let hit_die = templates
            .classes
            .get(&class_id)
            .map(|c| c.hit_die as i32)
            .unwrap_or(6);
        let con_mod = (attrs.constitution as i32 - 10) / 2;
        let hp_per_level = (hit_die + con_mod).max(1);
        let delta = params.target_level as i32 - old_level as i32;
        if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(entity)
            && let Some(h) = q.get()
        {
            h.max = (h.max + delta * hp_per_level).max(1);
            if delta >= 0 {
                h.current = h.max;
            } else {
                h.current = h.current.min(h.max);
            }
        }

        let mc_opt = world
            .query_one::<&oxide_core::MultiClassInfo>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned());
        if let Some(mut mc_info) = mc_opt {
            if let Some(primary) = mc_info.classes.first_mut() {
                primary.level = params.target_level;
            }
            let new_stats = oxide_core::calculate_multiclass_combat_stats(&mc_info, &templates);
            let _ = world.insert(entity, (new_stats, mc_info));
        }
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));

    tracing::info!(
        target: "audit",
        user = %user.username,
        player = %params.player_name,
        target_level = params.target_level,
        "API imm.advance executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Advanced {} to level {}.", params.player_name, params.target_level)
    }))
}

pub(super) async fn imm_advance(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<AdvanceParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_advance_core(params, &user).await?))
}

pub(super) async fn imm_stat_core(
    params: StatParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let world = world_lock.lock().await;

    let mut target_entity = None;
    for (entity, (name_comp,)) in world
        .query::<(oxide_core::Entity, (&oxide_core::Name,))>()
        .iter()
    {
        if name_comp.0.to_lowercase() == params.target_name.to_lowercase() {
            target_entity = Some(entity);
            break;
        }
    }
    let entity = target_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Target '{}' not found", params.target_name),
    ))?;
    check_staff_target(&world, user, entity, &params.target_name)?;

    let name = world
        .query_one::<&oxide_core::Name>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|n| n.0.clone()))
        .unwrap_or_default();
    let level = world
        .query_one::<&oxide_core::Level>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|l| l.0))
        .unwrap_or(1);
    let health = world
        .query_one::<&oxide_core::Health>(entity)
        .ok()
        .and_then(|mut q| {
            q.get()
                .map(|h| serde_json::json!({"current": h.current, "max": h.max}))
        });
    let mana = world
        .query_one::<&oxide_core::Mana>(entity)
        .ok()
        .and_then(|mut q| {
            q.get()
                .map(|m| serde_json::json!({"current": m.current, "max": m.max}))
        });
    let stamina = world
        .query_one::<&oxide_core::Stamina>(entity)
        .ok()
        .and_then(|mut q| {
            q.get()
                .map(|s| serde_json::json!({"current": s.current, "max": s.max}))
        });
    let attrs = world
        .query_one::<&oxide_core::Attributes>(entity)
        .ok()
        .and_then(|mut q| {
            q.get().map(|a| {
                serde_json::json!({
                    "strength": a.strength, "dexterity": a.dexterity, "intelligence": a.intelligence,
                    "wisdom": a.wisdom, "constitution": a.constitution, "charisma": a.charisma
                })
            })
        });

    Ok(serde_json::json!({
        "success": true,
        "target": name,
        "level": level,
        "health": health,
        "mana": mana,
        "stamina": stamina,
        "attributes": attrs
    }))
}

pub(super) async fn imm_stat(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<StatParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_stat_core(params, &user).await?))
}

pub(super) async fn imm_heal_core(
    params: HealParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let mut target_entity = None;
    for (entity, (name_comp,)) in world
        .query::<(oxide_core::Entity, (&oxide_core::Name,))>()
        .iter()
    {
        if name_comp.0.to_lowercase() == params.target_name.to_lowercase() {
            target_entity = Some(entity);
            break;
        }
    }
    let entity = target_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Target '{}' not found", params.target_name),
    ))?;
    check_staff_target(&world, user, entity, &params.target_name)?;

    if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(entity)
        && let Some(h) = q.get()
    {
        h.current = h.max;
    }
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Mana>(entity)
        && let Some(m) = q.get()
    {
        m.current = m.max;
    }
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Stamina>(entity)
        && let Some(s) = q.get()
    {
        s.current = s.max;
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));

    tracing::info!(
        target: "audit",
        user = %user.username,
        target = %params.target_name,
        "API imm.heal executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Fully healed target '{}'.", params.target_name)
    }))
}

pub(super) async fn imm_heal(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<HealParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_heal_core(params, &user).await?))
}

pub(super) async fn imm_damage_core(
    params: DamageParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let mut target_entity = None;
    for (entity, (name_comp,)) in world
        .query::<(oxide_core::Entity, (&oxide_core::Name,))>()
        .iter()
    {
        if name_comp.0.to_lowercase() == params.target_name.to_lowercase() {
            target_entity = Some(entity);
            break;
        }
    }
    let entity = target_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Target '{}' not found", params.target_name),
    ))?;
    check_staff_target(&world, user, entity, &params.target_name)?;

    if params.amount <= 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            "Damage amount must be positive.".to_string(),
        ));
    }

    let mut new_hp = 0;
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(entity)
        && let Some(h) = q.get()
    {
        h.current = (h.current - params.amount).max(0);
        new_hp = h.current;
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));

    tracing::info!(
        target: "audit",
        user = %user.username,
        target = %params.target_name,
        amount = params.amount,
        remaining_hp = new_hp,
        "API imm.damage executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Dealt {} damage to {}. Remaining HP: {}.", params.amount, params.target_name, new_hp)
    }))
}

pub(super) async fn imm_damage(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<DamageParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_damage_core(params, &user).await?))
}

pub(super) async fn imm_kill_core(
    params: KillParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    if !params.confirm {
        return Err((
            StatusCode::BAD_REQUEST,
            "This is a destructive operation. Set `confirm` to true to proceed.".to_string(),
        ));
    }

    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let mut target_entity = None;
    for (entity, (name_comp, _health)) in world
        .query::<(oxide_core::Entity, (&oxide_core::Name, &oxide_core::Health))>()
        .iter()
    {
        if name_comp.0.to_lowercase() == params.target_name.to_lowercase() {
            target_entity = Some(entity);
            break;
        }
    }
    let entity = target_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Target '{}' not found", params.target_name),
    ))?;
    check_staff_target(&world, user, entity, &params.target_name)?;

    let switched_orig = world
        .query_one::<&oxide_core::Switched>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| s.original_entity));
    let mob_info = world
        .query_one::<(&oxide_core::Npc, Option<&oxide_core::Level>)>(entity)
        .ok()
        .and_then(|mut q| {
            q.get()
                .map(|(npc, lvl)| (npc.template_id.clone(), lvl.map_or(1, |l| l.0)))
        });
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(entity)
        && let Some(h) = q.get()
    {
        h.current = 0;
    }
    let corpse = oxide_core::systems::combat::handle_death(&mut world, entity);
    if let (Some(corpse_ent), Some((mob_id, mob_level))) = (corpse, mob_info)
        && let Some(templates) = crate::get_templates()
    {
        oxide_core::spawn_corpse_loot(&mut world, corpse_ent, &mob_id, mob_level, &templates);
    }
    if let Some(orig) = switched_orig {
        let _ = world.remove_one::<oxide_core::Switched>(entity);
        let _ = world.insert(orig, (oxide_core::Dirty,));
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));
    let rebinds = oxide_core::systems::combat::drain_switched_death_rebinds();
    drop(world);
    if !rebinds.is_empty()
        && let Some(registry_lock) = crate::get_registry()
    {
        let mut reg = registry_lock.lock().await;
        for (dead_mob, orig) in rebinds {
            if let Some(tx) = reg.sender(dead_mob) {
                let _ = tx.send(
                    b"The creature you were possessing has been slain! You snap back to your own body.\r\n"
                        .to_vec(),
                );
            }
            reg.transfer_entity(dead_mob, orig);
            reg.record_rebind(dead_mob, orig);
        }
    }

    tracing::warn!(
        target: "audit",
        user = %user.username,
        target = %params.target_name,
        "API imm.kill executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Instantly killed target '{}'.", params.target_name)
    }))
}

pub(super) async fn imm_kill(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<KillParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_kill_core(params, &user).await?))
}

pub(super) async fn imm_revive_core(
    params: ReviveParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let mut target_entity = None;
    for (entity, (name_comp,)) in world
        .query::<(oxide_core::Entity, (&oxide_core::Name,))>()
        .iter()
    {
        if name_comp.0.to_lowercase() == params.target_name.to_lowercase() {
            target_entity = Some(entity);
            break;
        }
    }
    let entity = target_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Target '{}' not found", params.target_name),
    ))?;
    check_staff_target(&world, user, entity, &params.target_name)?;

    if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(entity)
        && let Some(h) = q.get()
    {
        h.current = h.max.max(1);
    }
    if let Ok(mut q) = world.query_one::<&mut oxide_core::PlayerState>(entity)
        && let Some(state) = q.get()
        && matches!(
            *state,
            oxide_core::PlayerState::Dead
                | oxide_core::PlayerState::Resting(oxide_core::RestState::Dead)
                | oxide_core::PlayerState::Resting(oxide_core::RestState::Unconscious)
        )
    {
        *state = oxide_core::PlayerState::Resting(oxide_core::RestState::Standing);
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));

    tracing::info!(
        target: "audit",
        user = %user.username,
        target = %params.target_name,
        "API imm.revive executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Revived target '{}'.", params.target_name)
    }))
}

pub(super) async fn imm_revive(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<ReviveParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_revive_core(params, &user).await?))
}

pub(super) async fn imm_set_alignment_core(
    params: SetAlignmentParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let entity = find_player_entity(&world, &params.player_name).ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;
    check_staff_target(&world, user, entity, &params.player_name)?;

    if !oxide_core::Alignment::is_valid(&params.alignment) {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "Invalid alignment '{}'. Valid alignments are: {:?}",
                params.alignment,
                oxide_core::Alignment::ALL
            ),
        ));
    }

    let align = oxide_core::Alignment(params.alignment.clone());
    let mut updated_existing = false;
    {
        if let Ok(mut q) = world.query_one::<&mut oxide_core::Alignment>(entity)
            && let Some(a) = q.get()
        {
            *a = align.clone();
            updated_existing = true;
        }
    }
    if !updated_existing {
        let _ = world.insert(entity, (align,));
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));

    tracing::info!(
        target: "audit",
        user = %user.username,
        player = %params.player_name,
        alignment = %params.alignment,
        "API imm.set_alignment executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Set alignment of {} to '{}'.", params.player_name, params.alignment)
    }))
}

pub(super) async fn imm_set_alignment(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<SetAlignmentParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_set_alignment_core(params, &user).await?))
}

pub(super) async fn imm_set_faction_core(
    params: SetFactionParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let entity = find_player_entity(&world, &params.player_name).ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;
    check_staff_target(&world, user, entity, &params.player_name)?;

    let mut updated_existing = false;
    {
        if let Ok(mut q) = world.query_one::<&mut oxide_core::FactionStanding>(entity)
            && let Some(standings) = q.get()
        {
            standings.set_standing(&params.faction_id, params.standing);
            updated_existing = true;
        }
    }
    if !updated_existing {
        let mut standings = oxide_core::FactionStanding::new();
        standings.set_standing(&params.faction_id, params.standing);
        let _ = world.insert(entity, (standings,));
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));

    tracing::info!(
        target: "audit",
        user = %user.username,
        player = %params.player_name,
        faction_id = %params.faction_id,
        standing = params.standing,
        "API imm.set_faction executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Set {}'s faction standing with '{}' to {}.", params.player_name, params.faction_id, params.standing)
    }))
}

pub(super) async fn imm_set_faction(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<SetFactionParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_set_faction_core(params, &user).await?))
}

pub(super) async fn imm_purge_room_core(
    params: PurgeRoomParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    if !params.confirm {
        return Err((
            StatusCode::BAD_REQUEST,
            "This is a destructive operation. Set `confirm` to true to proceed.".to_string(),
        ));
    }

    let templates = crate::get_templates().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Templates registry unavailable".to_string(),
    ))?;
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let room_entity = templates
        .find_room_by_key(&world, &params.room_key)
        .ok_or((
            StatusCode::BAD_REQUEST,
            format!("Room key '{}' not found", params.room_key),
        ))?;

    let mut to_despawn = Vec::new();
    for (entity, (pos, _npc)) in world
        .query::<(
            oxide_core::Entity,
            (&oxide_core::Position, &oxide_core::Npc),
        )>()
        .without::<&oxide_core::Switched>()
        .iter()
    {
        if pos.room == room_entity {
            to_despawn.push(entity);
        }
    }
    let count = to_despawn.len();
    for e in &to_despawn {
        oxide_core::systems::combat::handle_combatant_down(&mut world, *e);
        let carried: Vec<oxide_core::Entity> = world
            .query_one::<&oxide_core::Inventory>(*e)
            .ok()
            .and_then(|mut q| q.get().map(|inv| inv.0.clone()))
            .unwrap_or_default();
        let equipped: Vec<oxide_core::Entity> = world
            .query_one::<&oxide_core::Equipment>(*e)
            .ok()
            .and_then(|mut q| {
                q.get()
                    .map(|eq| eq.slots.iter().map(|(_, item_e)| *item_e).collect())
            })
            .unwrap_or_default();
        for item_e in carried.into_iter().chain(equipped) {
            let _ = world.despawn(item_e);
        }
        let _ = world.despawn(*e);
    }

    tracing::warn!(
        target: "audit",
        user = %user.username,
        room_key = %params.room_key,
        count,
        "API imm.purge_room executed"
    );

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Purged {} NPC(s) from room '{}'.", count, params.room_key)
    }))
}

pub(super) async fn imm_purge_room(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<PurgeRoomParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_purge_room_core(params, &user).await?))
}

pub(super) async fn imm_shutdown_core(
    params: ShutdownParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    require_admin(user).map_err(|e| (StatusCode::FORBIDDEN, e.message))?;
    if !params.confirm {
        return Err((
            StatusCode::BAD_REQUEST,
            "This is a destructive operation. Set `confirm` to true to proceed.".to_string(),
        ));
    }

    let delay = crate::validate_delay_minutes(params.delay_mins.unwrap_or(0)).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            format!("Failed to request shutdown: {e}"),
        )
    })?;
    tracing::warn!(
        target: "audit",
        user = %user.username,
        delay_secs = delay.as_secs(),
        "Server shutdown requested via API"
    );

    match crate::request_shutdown(delay, "REST API shutdown") {
        Ok(crate::ShutdownDispatch::Immediate) => Ok(serde_json::json!({
            "success": true,
            "message": "Server is shutting down now."
        })),
        Ok(crate::ShutdownDispatch::Scheduled) => Ok(serde_json::json!({
            "success": true,
            "message": format!("Server shutdown scheduled in {} second(s).", delay.as_secs())
        })),
        Err(crate::ShutdownControlError::AlreadyScheduled) => Err((
            StatusCode::CONFLICT,
            "A scheduled shutdown is already active; cancel it first.".to_string(),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to request graceful shutdown: {e}"),
        )),
    }
}

pub(super) async fn imm_shutdown(
    Extension(user): Extension<AuthedUser>,
    Json(params): Json<ShutdownParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_shutdown_core(params, &user).await?))
}

pub(super) async fn imm_cancel_shutdown_core(
    params: CancelShutdownParams,
    user: &AuthedUser,
) -> Result<serde_json::Value, (StatusCode, String)> {
    require_admin(user).map_err(|e| (StatusCode::FORBIDDEN, e.message))?;
    if !params.confirm {
        return Err((
            StatusCode::BAD_REQUEST,
            "This is a destructive operation. Set `confirm` to true to proceed.".to_string(),
        ));
    }
    let reason = format!("API cancel by {}", user.username);
    let cancelled = crate::shutdown::cancel_scheduled_shutdown(&reason);
    if cancelled {
        tracing::info!(user = %user.username, "Scheduled shutdown cancelled via API");
        Ok(serde_json::json!({
            "success": true,
            "cancelled": true,
            "message": "Scheduled shutdown cancelled."
        }))
    } else {
        Ok(serde_json::json!({
            "success": true,
            "cancelled": false,
            "message": "No scheduled shutdown was active."
        }))
    }
}

async fn execute_forced_command(
    player: oxide_core::Entity,
    command_text: &str,
) -> Result<(), StatusCode> {
    let world_lock = crate::get_world().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let registry_lock = crate::get_registry().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let command_dispatch = crate::get_commands().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut world = world_lock.lock().await;
    let reg = registry_lock.lock().await;
    let sender = reg.sender(player).cloned();

    struct ApiForceConnection {
        entity: oxide_core::Entity,
        tx: Option<crate::ClientSender>,
    }

    impl crate::Connection for ApiForceConnection {
        fn send(&mut self, text: &str) {
            if let Some(ref tx) = self.tx {
                let mut bytes = text.as_bytes().to_vec();
                if !bytes.ends_with(b"\n") {
                    bytes.extend_from_slice(b"\r\n");
                }
                let _ = tx.send(bytes);
            }
        }
        fn send_line(&mut self, text: &str) {
            self.send(text);
        }
        fn send_raw(&mut self, bytes: &[u8]) {
            if let Some(ref tx) = self.tx {
                let _ = tx.send(bytes.to_vec());
            }
        }
        fn id(&self) -> &str {
            "api"
        }
        fn entity(&self) -> Option<oxide_core::Entity> {
            Some(self.entity)
        }
        fn set_entity(&mut self, _entity: oxide_core::Entity) {}
        fn disconnect(&mut self) {}
        fn is_disconnected(&self) -> bool {
            false
        }
        fn flags(&self) -> crate::ConnectionFlags {
            crate::ConnectionFlags::new()
        }
        fn set_flags(&mut self, _flags: crate::ConnectionFlags) {}
        fn output_sender(&self) -> Option<crate::ClientSender> {
            self.tx.clone()
        }
    }

    let mut conn = ApiForceConnection {
        entity: player,
        tx: sender,
    };

    command_dispatch.execute(&mut world, &mut conn, command_text, &reg);
    Ok(())
}
