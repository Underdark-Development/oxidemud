use axum::{
    extract::{Extension, Path},
    http::StatusCode,
    Json,
};
use tracing;

use super::*;

pub(super) async fn list_players() -> Result<Json<serde_json::Value>, StatusCode> {
    let world_lock = crate::get_world().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let world = world_lock.lock().await;
    let registry_lock = crate::get_registry().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let reg = registry_lock.lock().await;

    let mut players_list = Vec::new();
    let entities = reg.connected_entities();

    for entity in entities {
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

        let room_key = if let Ok(mut q_pos) = world.query_one::<&oxide_core::Position>(entity) {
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
            ))
        }
        Err(e) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {e}"),
            ))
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
        .unwrap_or(0);

    let stamina_current = oxide_data::load_stamina_component(conn, entity_id)
        .ok()
        .flatten()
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

    let _gold = oxide_data::load_golds_component(conn, entity_id)
        .ok()
        .flatten()
        .unwrap_or((0, 0, 0, 0));

    let skills_map = oxide_data::load_skills(conn, entity_id).unwrap_or_default();

    let quest_log = oxide_data::load_quest_log_component(conn, entity_id)
        .ok()
        .flatten()
        .map(|json| serde_json::from_str::<oxide_core::QuestLog>(&json).unwrap_or_default())
        .unwrap_or_default();

    let completed_quests: Vec<String> = quest_log.completed.iter().cloned().collect();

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

pub(super) async fn get_character_state(
    Path(name): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let db_lock = crate::get_db().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Database unavailable".to_string(),
    ))?;
    let db = db_lock.lock().await;
    load_player_data_from_db(&db, &name).map(Json)
}

pub(super) async fn imm_put_item_core(
    params: PutItemParams,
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

    let mut world = world_lock.lock().await;

    // Find player entity
    let mut player_raw = None;
    for (entity, (name_comp,)) in world.query::<(&oxide_core::Name,)>().iter() {
        if name_comp.0.to_lowercase() == params.player_name.to_lowercase() {
            player_raw = Some(entity);
            break;
        }
    }

    let player_raw_entity = player_raw.ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;
    let player_entity = player_raw_entity;

    // Spawn item using spawn_loot_item
    let spawn = oxide_core::systems::loot::ItemSpawn {
        template_id: params.item_template_id.clone(),
        count: params.count.unwrap_or(1) as u8,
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
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Inventory>(player_entity) {
        if let Some(inv) = q.get() {
            inv.0.push(item_entity);
            added = true;
        }
    }

    if !added {
        return Err((
            StatusCode::BAD_REQUEST,
            "Player does not have an inventory component".to_string(),
        ));
    }

    // Send line to player
    let reg = registry_lock.lock().await;
    if let Some(tx) = reg.sender(player_entity) {
        let msg = format!(
            "\r\nAn immortal has placed {} in your inventory!\r\n",
            item_def.name
        );
        let _ = tx.send(msg.into_bytes());
    }

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Placed {} (x{}) in {}'s inventory.", item_def.name, params.count.unwrap_or(1), params.player_name)
    }))
}

pub(super) async fn imm_put_item(
    Json(params): Json<PutItemParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_put_item_core(params).await?))
}

pub(super) async fn imm_teleport_core(
    params: TeleportParams,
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

    let world = world_lock.lock().await;

    // Find player entity
    let mut player_raw = None;
    for (entity, (name_comp,)) in world.query::<(&oxide_core::Name,)>().iter() {
        if name_comp.0.to_lowercase() == params.player_name.to_lowercase() {
            player_raw = Some(entity);
            break;
        }
    }
    let player_raw_entity = player_raw.ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;
    let player_entity = player_raw_entity;

    // Find room entity
    let target_room = templates
        .find_room_by_key(&world, &params.room_key)
        .ok_or((
            StatusCode::BAD_REQUEST,
            format!("Room key '{}' not found", params.room_key),
        ))?;

    // Perform teleportation
    let mut current_pos = None;
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Position>(player_entity) {
        if let Some(pos) = q.get() {
            current_pos = Some(pos.room);
            pos.room = target_room;
        }
    }

    let current_room = current_pos.ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Player position component not found".to_string(),
    ))?;

    let reg = registry_lock.lock().await;

    // Broadcast departure
    let player_name_str = if let Ok(mut q) = world.query_one::<&oxide_core::Name>(player_entity) {
        q.get()
            .map(|n| n.0.clone())
            .unwrap_or_else(|| "Someone".to_string())
    } else {
        "Someone".to_string()
    };

    reg.broadcast_to_room(
        &world,
        current_room,
        &format!("\r\n{} disappears in a puff of smoke.\r\n", player_name_str),
        Some(player_entity),
    );
    // Broadcast arrival
    reg.broadcast_to_room(
        &world,
        target_room,
        &format!("\r\n{} arrives in a puff of smoke.\r\n", player_name_str),
        Some(player_entity),
    );

    // Notify player and force look command
    if let Some(tx) = reg.sender(player_entity) {
        let msg = b"\r\nYou disappear in a puff of smoke and reappear elsewhere...\r\n";
        let _ = tx.send(msg.to_vec());
        drop(reg);
        drop(world);
        let _ = execute_forced_command(player_entity, "look").await;
    }

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Teleported {} to room key '{}'.", params.player_name, params.room_key)
    }))
}

pub(super) async fn imm_teleport(
    Json(params): Json<TeleportParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_teleport_core(params).await?))
}

pub(super) async fn imm_force_command_core(
    params: ForceCommandParams,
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
    let mut player_raw = None;
    for (entity, (name_comp,)) in world.query::<(&oxide_core::Name,)>().iter() {
        if name_comp.0.to_lowercase() == params.player_name.to_lowercase() {
            player_raw = Some(entity);
            break;
        }
    }
    let player_raw_entity = player_raw.ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;
    let player_entity = player_raw_entity;
    drop(world);

    execute_forced_command(player_entity, &params.command)
        .await
        .map_err(|e| (e, "Failed to execute forced command".to_string()))?;

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Forced {} to run command '{}'.", params.player_name, params.command)
    }))
}

pub(super) async fn imm_force_command(
    Json(params): Json<ForceCommandParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_force_command_core(params).await?))
}

pub(super) async fn imm_kick_core(
    params: KickParams,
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
        .query::<(&oxide_core::Name, &oxide_core::Player)>()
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

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Kicked player '{}'.", params.player_name)
    }))
}

pub(super) async fn imm_kick(
    Json(params): Json<KickParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_kick_core(params).await?))
}

pub(super) async fn imm_set_stat_core(
    params: SetStatParams,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let mut player_entity = None;
    for (entity, (name_comp,)) in world.query::<(&oxide_core::Name,)>().iter() {
        if name_comp.0.to_lowercase() == params.player_name.to_lowercase() {
            player_entity = Some(entity);
            break;
        }
    }
    let entity = player_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;

    let mut updated = Vec::new();

    if params.strength.is_some()
        || params.dexterity.is_some()
        || params.intelligence.is_some()
        || params.wisdom.is_some()
        || params.constitution.is_some()
        || params.charisma.is_some()
    {
        if let Ok(mut q) = world.query_one::<&mut oxide_core::Attributes>(entity) {
            if let Some(attrs) = q.get() {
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
        }
    }

    if let Some(hp) = params.hp {
        if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(entity) {
            if let Some(h) = q.get() {
                h.current = hp;
                updated.push(format!("hp: {}", hp));
            }
        }
    }

    if let Some(mana) = params.mana {
        if let Ok(mut q) = world.query_one::<&mut oxide_core::Mana>(entity) {
            if let Some(m) = q.get() {
                m.current = mana;
                updated.push(format!("mana: {}", mana));
            }
        }
    }

    if let Some(stamina) = params.stamina {
        if let Ok(mut q) = world.query_one::<&mut oxide_core::Stamina>(entity) {
            if let Some(s) = q.get() {
                s.current = stamina;
                updated.push(format!("stamina: {}", stamina));
            }
        }
    }

    if let Some(lvl) = params.level {
        if let Ok(mut q) = world.query_one::<&mut oxide_core::Level>(entity) {
            if let Some(l) = q.get() {
                l.0 = lvl;
                updated.push(format!("level: {}", lvl));
            }
        }
    }

    if let Some(xp) = params.xp {
        if let Ok(mut q) = world.query_one::<&mut oxide_core::Experience>(entity) {
            if let Some(x) = q.get() {
                x.0 = xp;
                updated.push(format!("xp: {}", xp));
            }
        }
    }

    let _ = world.insert(entity, (oxide_core::Dirty,));

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Updated stats for {}: {}", params.player_name, updated.join(", "))
    }))
}

pub(super) async fn imm_set_stat(
    Json(params): Json<SetStatParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_set_stat_core(params).await?))
}

pub(super) async fn imm_load_mob_core(
    params: LoadMobParams,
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

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Spawned mob '{}' in room '{}'.", mob_tpl.name, params.room_key)
    }))
}

pub(super) async fn imm_load_mob(
    Json(params): Json<LoadMobParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_load_mob_core(params).await?))
}

pub(super) async fn imm_load_item_core(
    params: LoadItemParams,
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

    let count = params.count.unwrap_or(1) as u8;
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

    let _ = world.insert(item_entity, (oxide_core::Position::new(target_room),));
    let _ = world.insert(item_entity, (oxide_core::Dirty,));

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Spawned item '{}' (x{}) in room '{}'.", item_def.name, count, params.room_key)
    }))
}

pub(super) async fn imm_load_item(
    Json(params): Json<LoadItemParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_load_item_core(params).await?))
}

pub(super) async fn imm_gecho_core(
    params: GechoParams,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let registry_lock = crate::get_registry().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "Connection registry unavailable".to_string(),
    ))?;

    let reg = registry_lock.lock().await;
    let formatted_msg = format!("{}\r\n", params.message);
    reg.broadcast_all(&formatted_msg);

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Broadcasted global echo: '{}'", params.message)
    }))
}

pub(super) async fn imm_gecho(
    Json(params): Json<GechoParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_gecho_core(params).await?))
}

pub(super) async fn imm_advance_core(
    params: AdvanceParams,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let mut player_entity = None;
    for (entity, (name_comp,)) in world.query::<(&oxide_core::Name,)>().iter() {
        if name_comp.0.to_lowercase() == params.player_name.to_lowercase() {
            player_entity = Some(entity);
            break;
        }
    }
    let entity = player_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;

    if let Ok(mut q) = world.query_one::<&mut oxide_core::Level>(entity) {
        if let Some(lvl) = q.get() {
            lvl.0 = params.target_level;
        }
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Advanced {} to level {}.", params.player_name, params.target_level)
    }))
}

pub(super) async fn imm_advance(
    Json(params): Json<AdvanceParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_advance_core(params).await?))
}

pub(super) async fn imm_stat_core(
    params: StatParams,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let world = world_lock.lock().await;

    let mut target_entity = None;
    for (entity, (name_comp,)) in world.query::<(&oxide_core::Name,)>().iter() {
        if name_comp.0.to_lowercase() == params.target_name.to_lowercase() {
            target_entity = Some(entity);
            break;
        }
    }
    let entity = target_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Target '{}' not found", params.target_name),
    ))?;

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
    Json(params): Json<StatParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_stat_core(params).await?))
}

pub(super) async fn imm_heal_core(
    params: HealParams,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let mut target_entity = None;
    for (entity, (name_comp,)) in world.query::<(&oxide_core::Name,)>().iter() {
        if name_comp.0.to_lowercase() == params.target_name.to_lowercase() {
            target_entity = Some(entity);
            break;
        }
    }
    let entity = target_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Target '{}' not found", params.target_name),
    ))?;

    if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(entity) {
        if let Some(h) = q.get() {
            h.current = h.max;
        }
    }
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Mana>(entity) {
        if let Some(m) = q.get() {
            m.current = m.max;
        }
    }
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Stamina>(entity) {
        if let Some(s) = q.get() {
            s.current = s.max;
        }
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Fully healed target '{}'.", params.target_name)
    }))
}

pub(super) async fn imm_heal(
    Json(params): Json<HealParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_heal_core(params).await?))
}

pub(super) async fn imm_damage_core(
    params: DamageParams,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let mut target_entity = None;
    for (entity, (name_comp,)) in world.query::<(&oxide_core::Name,)>().iter() {
        if name_comp.0.to_lowercase() == params.target_name.to_lowercase() {
            target_entity = Some(entity);
            break;
        }
    }
    let entity = target_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Target '{}' not found", params.target_name),
    ))?;

    let mut new_hp = 0;
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(entity) {
        if let Some(h) = q.get() {
            h.current = (h.current - params.amount).max(0);
            new_hp = h.current;
        }
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Dealt {} damage to {}. Remaining HP: {}.", params.amount, params.target_name, new_hp)
    }))
}

pub(super) async fn imm_damage(
    Json(params): Json<DamageParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_damage_core(params).await?))
}

pub(super) async fn imm_kill_core(
    params: KillParams,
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
    for (entity, (name_comp,)) in world.query::<(&oxide_core::Name,)>().iter() {
        if name_comp.0.to_lowercase() == params.target_name.to_lowercase() {
            target_entity = Some(entity);
            break;
        }
    }
    let entity = target_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Target '{}' not found", params.target_name),
    ))?;

    if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(entity) {
        if let Some(h) = q.get() {
            h.current = 0;
        }
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Instantly killed target '{}'.", params.target_name)
    }))
}

pub(super) async fn imm_kill(
    Json(params): Json<KillParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_kill_core(params).await?))
}

pub(super) async fn imm_revive_core(
    params: ReviveParams,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let mut target_entity = None;
    for (entity, (name_comp,)) in world.query::<(&oxide_core::Name,)>().iter() {
        if name_comp.0.to_lowercase() == params.target_name.to_lowercase() {
            target_entity = Some(entity);
            break;
        }
    }
    let entity = target_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Target '{}' not found", params.target_name),
    ))?;

    if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(entity) {
        if let Some(h) = q.get() {
            h.current = h.max.max(1);
        }
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Revived target '{}'.", params.target_name)
    }))
}

pub(super) async fn imm_revive(
    Json(params): Json<ReviveParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_revive_core(params).await?))
}

pub(super) async fn imm_set_alignment_core(
    params: SetAlignmentParams,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let mut player_entity = None;
    for (entity, (name_comp,)) in world.query::<(&oxide_core::Name,)>().iter() {
        if name_comp.0.to_lowercase() == params.player_name.to_lowercase() {
            player_entity = Some(entity);
            break;
        }
    }
    let entity = player_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;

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
        if let Ok(mut q) = world.query_one::<&mut oxide_core::Alignment>(entity) {
            if let Some(a) = q.get() {
                *a = align.clone();
                updated_existing = true;
            }
        }
    }
    if !updated_existing {
        let _ = world.insert(entity, (align,));
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Set alignment of {} to '{}'.", params.player_name, params.alignment)
    }))
}

pub(super) async fn imm_set_alignment(
    Json(params): Json<SetAlignmentParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_set_alignment_core(params).await?))
}

pub(super) async fn imm_set_faction_core(
    params: SetFactionParams,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let world_lock = crate::get_world().ok_or((
        StatusCode::INTERNAL_SERVER_ERROR,
        "World unavailable".to_string(),
    ))?;
    let mut world = world_lock.lock().await;

    let mut player_entity = None;
    for (entity, (name_comp,)) in world.query::<(&oxide_core::Name,)>().iter() {
        if name_comp.0.to_lowercase() == params.player_name.to_lowercase() {
            player_entity = Some(entity);
            break;
        }
    }
    let entity = player_entity.ok_or((
        StatusCode::NOT_FOUND,
        format!("Player '{}' not found", params.player_name),
    ))?;

    let mut updated_existing = false;
    {
        if let Ok(mut q) = world.query_one::<&mut oxide_core::FactionStanding>(entity) {
            if let Some(standings) = q.get() {
                standings.set_standing(&params.faction_id, params.standing);
                updated_existing = true;
            }
        }
    }
    if !updated_existing {
        let mut standings = oxide_core::FactionStanding::new();
        standings.set_standing(&params.faction_id, params.standing);
        let _ = world.insert(entity, (standings,));
    }
    let _ = world.insert(entity, (oxide_core::Dirty,));

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Set {}'s faction standing with '{}' to {}.", params.player_name, params.faction_id, params.standing)
    }))
}

pub(super) async fn imm_set_faction(
    Json(params): Json<SetFactionParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_set_faction_core(params).await?))
}

pub(super) async fn imm_purge_room_core(
    params: PurgeRoomParams,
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
        .query::<(&oxide_core::Position, &oxide_core::Npc)>()
        .iter()
    {
        if pos.room == room_entity {
            to_despawn.push(entity);
        }
    }
    let count = to_despawn.len();
    for e in to_despawn {
        let _ = world.despawn(e);
    }

    Ok(serde_json::json!({
        "success": true,
        "message": format!("Purged {} NPC(s) from room '{}'.", count, params.room_key)
    }))
}

pub(super) async fn imm_purge_room(
    Json(params): Json<PurgeRoomParams>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    Ok(Json(imm_purge_room_core(params).await?))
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
    tracing::info!(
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
        tx: Option<tokio::sync::mpsc::UnboundedSender<Vec<u8>>>,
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
        fn output_sender(&self) -> Option<tokio::sync::mpsc::UnboundedSender<Vec<u8>>> {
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
