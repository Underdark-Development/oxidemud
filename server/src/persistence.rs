use oxide_core::{
    Alignment, Attributes, BankAccount, DbId, Description, Entity, Equipment, Experience, Health,
    Inventory, LearnedSkills, Level, Player, Position, PracticePoints, RoomKey, TrainPoints,
    Wallet, World,
};

pub fn save_online_players(world: &mut World, db: &oxide_data::Database, force: bool) {
    save_player_positions(world, db);

    let players: Vec<Entity> = if force {
        world
            .query::<(Entity, (&Player, &DbId))>()
            .iter()
            .map(|(raw, _)| raw)
            .collect()
    } else {
        world
            .query::<(Entity, (&Player, &DbId, &oxide_core::Dirty))>()
            .iter()
            .map(|(raw, _)| raw)
            .collect()
    };

    for player in players {
        match save_player_progress(world, player, db) {
            Ok(()) => {
                let _ = world.remove_one::<oxide_core::Dirty>(player);
            }
            Err(e) => {
                tracing::error!(?player, error = %e, "Failed to save player progress; retaining Dirty flag for retry");
            }
        }
    }
}

pub fn save_player_progress(
    world: &mut World,
    player: Entity,
    db: &oxide_data::Database,
) -> Result<(), oxide_data::DbError> {
    let Some(db_id) = world
        .query_one::<&DbId>(player)
        .ok()
        .and_then(|mut q| q.get().copied())
        .map(|db_id| db_id.0)
    else {
        return Ok(());
    };

    // Snapshot ECS components before opening the SQLite transaction so we can
    // write atomically (only `save_player_item` attaches new `DbId`s on `world`).
    let level = world
        .query_one::<&Level>(player)
        .ok()
        .and_then(|mut q| q.get().copied());
    let xp_val = current_xp(world, player);
    let xp_comp = world
        .query_one::<&Experience>(player)
        .ok()
        .and_then(|mut q| q.get().copied());
    let health = world
        .query_one::<&Health>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let mana = world
        .query_one::<&oxide_core::Mana>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let stamina = world
        .query_one::<&oxide_core::Stamina>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let wallet = world
        .query_one::<&Wallet>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let bank_account = world
        .query_one::<&BankAccount>(player)
        .ok()
        .and_then(|mut q| q.get().copied());
    let skills = world
        .query_one::<&LearnedSkills>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let pp = world
        .query_one::<&PracticePoints>(player)
        .ok()
        .and_then(|mut q| q.get().copied());
    let tp = world
        .query_one::<&TrainPoints>(player)
        .ok()
        .and_then(|mut q| q.get().copied());
    let combat_stats = world
        .query_one::<&oxide_core::CombatStats>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let player_comp = world
        .query_one::<&Player>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let attrs = world
        .query_one::<&Attributes>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let alignment = world
        .query_one::<&Alignment>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let description = world
        .query_one::<&Description>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let player_state_str = world
        .query_one::<&oxide_core::PlayerState>(player)
        .ok()
        .and_then(|mut q| {
            q.get().map(|s| match s {
                oxide_core::PlayerState::Dead
                | oxide_core::PlayerState::Resting(oxide_core::RestState::Dead) => "dead",
                oxide_core::PlayerState::Resting(oxide_core::RestState::Unconscious) => {
                    "unconscious"
                }
                _ => "standing",
            })
        });

    let mut has_inventory = false;
    let mut inventory_items = Vec::new();
    if let Some(inventory) = world
        .query_one::<&Inventory>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        has_inventory = true;
        for &item_entity in &inventory.0 {
            if let Ok(mut item_q) =
                world.query_one::<(&oxide_core::Item, Option<&DbId>)>(item_entity)
                && let Some((item, opt_db_id)) = item_q.get()
            {
                inventory_items.push((
                    item_entity,
                    item.template_id.clone(),
                    opt_db_id.map(|d| d.0),
                ));
            }
        }
    }

    let mut has_equipment = false;
    let mut equipment_items = Vec::new();
    if let Some(equipment) = world
        .query_one::<&Equipment>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        has_equipment = true;
        for &(slot, item_entity) in &equipment.slots {
            if let Ok(mut item_q) =
                world.query_one::<(&oxide_core::Item, Option<&DbId>)>(item_entity)
                && let Some((item, opt_db_id)) = item_q.get()
            {
                equipment_items.push((
                    slot,
                    item_entity,
                    item.template_id.clone(),
                    opt_db_id.map(|d| d.0),
                ));
            }
        }
    }

    let appearance = world
        .query_one::<&oxide_core::Appearance>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let age = world
        .query_one::<&oxide_core::Age>(player)
        .ok()
        .and_then(|mut q| q.get().copied());
    let deity = world
        .query_one::<&oxide_core::Deity>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let quest_log = world
        .query_one::<&oxide_core::QuestLog>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let faction_standing = world
        .query_one::<&oxide_core::FactionStanding>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let learned_recipes = world
        .query_one::<&oxide_core::LearnedRecipes>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let learned_groups = world
        .query_one::<&oxide_core::LearnedGroups>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let multiclass_info = world
        .query_one::<&oxide_core::MultiClassInfo>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let aliases = world
        .query_one::<&oxide_core::Aliases>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let channel_prefs = world
        .query_one::<&oxide_core::ChannelPrefs>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let recall_room_key = world
        .query_one::<&oxide_core::RecallRoom>(player)
        .ok()
        .and_then(|mut q| q.get().copied())
        .and_then(|recall_room| {
            world
                .query_one::<&RoomKey>(recall_room.0)
                .ok()
                .and_then(|mut q| q.get().map(|k| k.0.clone()))
        });
    let stance = world
        .query_one::<&oxide_core::ActiveStance>(player)
        .ok()
        .and_then(|mut q| q.get().cloned());

    let mut newly_assigned_db_ids: Vec<(Entity, i64)> = Vec::new();

    db.with_transaction(|conn| {
        if let Some(level) = level {
            oxide_data::save_level_component(conn, db_id, level.0 as i64)?;
            oxide_data::update_character_level(conn, db_id, level.0.into(), xp_val as i64)?;
        }

        if let Some(xp) = xp_comp {
            oxide_data::save_experience_component(conn, db_id, xp.0 as i64)?;
        }

        if let Some(ref health) = health {
            oxide_data::save_health_component(conn, db_id, health.current, health.max)?;
        }

        if let Some(ref mana) = mana {
            oxide_data::save_mana_component(
                conn,
                db_id,
                mana.current as i32,
                Some(mana.max as i32),
            )?;
        }

        if let Some(ref stamina) = stamina {
            oxide_data::save_stamina_component(
                conn,
                db_id,
                stamina.current as i32,
                Some(stamina.max as i32),
            )?;
        }

        if let Some(ref wallet) = wallet {
            oxide_data::save_golds_component(
                conn,
                db_id,
                wallet.copper as i64,
                wallet.silver as i64,
                wallet.gold as i64,
                wallet.platinum as i64,
            )?;
        }

        if let Some(bank_account) = bank_account {
            oxide_data::save_bank_account_component(conn, db_id, bank_account.0 as i64)?;
        }

        if let Some(ref skills) = skills {
            oxide_data::save_skills(conn, db_id, &skills.skills)?;
        }

        if let Some(pp) = pp {
            oxide_data::save_practice_points(conn, db_id, pp.0 as i64)?;
        }

        if let Some(tp) = tp {
            oxide_data::save_train_points(conn, db_id, tp.0 as i64)?;
        }

        if let Some(ref cs) = combat_stats {
            oxide_data::save_combat_stats_component(
                conn,
                db_id,
                cs.base_attack_bonus,
                cs.fort_save,
                cs.ref_save,
                cs.will_save,
            )?;
        }

        if let Some(ref player_comp) = player_comp {
            oxide_data::save_player_component(
                conn,
                db_id,
                player_comp.account_id,
                player_comp.prompt.as_deref(),
                player_comp.screen_width,
            )?;
        }

        if let Some(ref attrs) = attrs {
            oxide_data::save_attributes_component(
                conn,
                db_id,
                &oxide_data::AttributesRow {
                    strength: attrs.strength,
                    dexterity: attrs.dexterity,
                    intelligence: attrs.intelligence,
                    wisdom: attrs.wisdom,
                    constitution: attrs.constitution,
                    charisma: attrs.charisma,
                },
            )?;
        }

        if let Some(ref alignment) = alignment {
            oxide_data::save_alignment_component(conn, db_id, &alignment.0)?;
        }

        if let Some(ref description) = description {
            oxide_data::save_description_component(conn, db_id, &description.0)?;
        }

        let old_item_ids = oxide_data::collect_owned_item_entity_ids(conn, db_id)?;
        let mut kept_item_ids = std::collections::HashSet::new();

        if has_inventory {
            oxide_data::delete_all_inventory(conn, db_id)?;
            for (slot_idx, (item_entity, template_id, opt_db_id)) in
                inventory_items.into_iter().enumerate()
            {
                let item_db_id = save_player_item(
                    world,
                    conn,
                    db_id,
                    item_entity,
                    &template_id,
                    opt_db_id,
                    &mut kept_item_ids,
                    &mut newly_assigned_db_ids,
                    0,
                )?;
                oxide_data::add_inventory_item(conn, db_id, item_db_id, slot_idx as i32)?;
            }
        }

        if has_equipment {
            oxide_data::delete_all_equipment(conn, db_id)?;
            for (slot, item_entity, template_id, opt_db_id) in equipment_items {
                let item_db_id = save_player_item(
                    world,
                    conn,
                    db_id,
                    item_entity,
                    &template_id,
                    opt_db_id,
                    &mut kept_item_ids,
                    &mut newly_assigned_db_ids,
                    0,
                )?;
                let slot_str = format!("{:?}", slot).to_lowercase();
                oxide_data::save_equipment_slot(conn, db_id, &slot_str, item_db_id)?;
            }
        }

        // Prune dropped/sold/destroyed item rows owned previously by this player
        // only when no inventory, equipment, container row, or live player corpse still references them.
        if has_inventory && has_equipment {
            let mut corpse_item_db_ids = std::collections::HashSet::new();
            for (corpse, inv, eq) in world
                .query::<(&oxide_core::Corpse, Option<&Inventory>, Option<&Equipment>)>()
                .iter()
            {
                if corpse.owner_db_id == Some(db_id) {
                    if let Some(inv) = inv {
                        for &item_ent in &inv.0 {
                            if let Ok(mut q) = world.query_one::<&DbId>(item_ent)
                                && let Some(item_db_id) = q.get()
                            {
                                corpse_item_db_ids.insert(item_db_id.0);
                            }
                        }
                    }
                    if let Some(eq) = eq {
                        for &(_, item_ent) in &eq.slots {
                            if let Ok(mut q) = world.query_one::<&DbId>(item_ent)
                                && let Some(item_db_id) = q.get()
                            {
                                corpse_item_db_ids.insert(item_db_id.0);
                            }
                        }
                    }
                }
            }
            for old_id in old_item_ids {
                if !kept_item_ids.contains(&old_id)
                    && !corpse_item_db_ids.contains(&old_id)
                    && !oxide_data::is_item_entity_referenced(conn, old_id)?
                {
                    oxide_data::delete_entity(conn, old_id)?;
                }
            }
        }

        if let Some(ref appearance) = appearance {
            oxide_data::save_appearance_component(conn, db_id, appearance)?;
        }

        if let Some(age) = age {
            oxide_data::save_age_component(conn, db_id, age.0 as i32)?;
        }

        if let Some(ref deity) = deity {
            if let Some(ref deity_id) = deity.0 {
                oxide_data::save_deity_component(conn, db_id, deity_id)?;
            } else {
                oxide_data::delete_deity_component(conn, db_id)?;
            }
        }

        if let Some(state_str) = player_state_str {
            oxide_data::save_player_state_component(conn, db_id, state_str)?;
        }

        if let Some(ref quest_log) = quest_log {
            match serde_json::to_string(quest_log) {
                Ok(json) => oxide_data::save_quest_log_component(conn, db_id, &json)?,
                Err(e) => tracing::error!(
                    db_id,
                    component = "quest_log",
                    error = %e,
                    "Failed to serialize component for persistence"
                ),
            }
        }

        if let Some(ref faction_standing) = faction_standing {
            match serde_json::to_string(faction_standing) {
                Ok(json) => oxide_data::save_faction_standing_component(conn, db_id, &json)?,
                Err(e) => tracing::error!(
                    db_id,
                    component = "faction_standing",
                    error = %e,
                    "Failed to serialize component for persistence"
                ),
            }
        }

        if let Some(ref learned_recipes) = learned_recipes {
            match serde_json::to_string(learned_recipes) {
                Ok(json) => oxide_data::save_learned_recipes_component(conn, db_id, &json)?,
                Err(e) => tracing::error!(
                    db_id,
                    component = "learned_recipes",
                    error = %e,
                    "Failed to serialize component for persistence"
                ),
            }
        }

        if let Some(ref learned_groups) = learned_groups {
            match serde_json::to_string(learned_groups) {
                Ok(json) => oxide_data::save_learned_groups_component(conn, db_id, &json)?,
                Err(e) => tracing::error!(
                    db_id,
                    component = "learned_groups",
                    error = %e,
                    "Failed to serialize component for persistence"
                ),
            }
        }

        if let Some(ref multiclass_info) = multiclass_info {
            match serde_json::to_string(multiclass_info) {
                Ok(json) => oxide_data::save_multiclass_component(conn, db_id, &json)?,
                Err(e) => tracing::error!(
                    db_id,
                    component = "multiclass_info",
                    error = %e,
                    "Failed to serialize component for persistence"
                ),
            }
        }

        if let Some(ref aliases) = aliases {
            match serde_json::to_string(aliases) {
                Ok(json) => oxide_data::save_player_aliases(conn, db_id, &json)?,
                Err(e) => tracing::error!(
                    db_id,
                    component = "aliases",
                    error = %e,
                    "Failed to serialize component for persistence"
                ),
            }
        }

        if let Some(ref channel_prefs) = channel_prefs {
            match serde_json::to_string(channel_prefs) {
                Ok(json) => oxide_data::save_channel_prefs(conn, db_id, &json)?,
                Err(e) => tracing::error!(
                    db_id,
                    component = "channel_prefs",
                    error = %e,
                    "Failed to serialize component for persistence"
                ),
            }
        }

        if let Some(ref room_key) = recall_room_key {
            oxide_data::update_character_recall_room_key(conn, db_id, room_key)?;
        }

        if let Some(ref stance) = stance {
            oxide_data::save_stance_component(conn, db_id, stance.0.as_deref())?;
        }

        Ok(())
    })?;

    for (item_entity, new_db_id) in newly_assigned_db_ids {
        let _ = world.insert(item_entity, (DbId::new(new_db_id),));
    }

    Ok(())
}

const MAX_CONTAINER_SAVE_DEPTH: usize = 8;

/// Persist an item entity (and recursively any contained items) inside an active transaction.
#[allow(clippy::too_many_arguments)]
fn save_player_item(
    world: &World,
    conn: &oxide_data::Connection,
    owner_db_id: i64,
    item_entity: Entity,
    template_id: &str,
    opt_db_id: Option<i64>,
    kept_ids: &mut std::collections::HashSet<i64>,
    newly_assigned: &mut Vec<(Entity, i64)>,
    depth: usize,
) -> Result<i64, oxide_data::DbError> {
    let item_db_id = match opt_db_id {
        Some(id) if oxide_data::is_item_entity_available_for_owner(conn, id, owner_db_id)? => id,
        _ => {
            let new_id = oxide_data::insert_entity(conn, "item")?;
            newly_assigned.push((item_entity, new_id));
            new_id
        }
    };
    kept_ids.insert(item_db_id);

    oxide_data::save_item_component(conn, item_db_id, template_id)?;

    if let Some((current, max, decay_rate)) = world
        .query_one::<&oxide_core::Durability>(item_entity)
        .ok()
        .and_then(|mut q| q.get().map(|d| (d.current, d.max, d.decay_rate as f64)))
    {
        oxide_data::save_durability_component(conn, item_db_id, current, max, decay_rate)?;
    }

    if let Some((damage_dice, damage_type, speed, range)) = world
        .query_one::<&oxide_core::Weapon>(item_entity)
        .ok()
        .and_then(|mut q| {
            q.get().map(|w| {
                (
                    w.damage_dice.to_string(),
                    w.damage_type.name().to_string(),
                    w.speed as f64,
                    w.range.as_str().to_string(),
                )
            })
        })
    {
        oxide_data::save_weapon_component(
            conn,
            item_db_id,
            &damage_dice,
            &damage_type,
            speed,
            &range,
        )?;
    }

    let custom_name = world
        .query_one::<&oxide_core::Name>(item_entity)
        .ok()
        .and_then(|mut q| q.get().map(|n| n.0.clone()))
        .filter(|name_str| {
            crate::get_templates()
                .and_then(|t| t.get_item(template_id).map(|it| it.name != *name_str))
                .unwrap_or(false)
        });
    let affix_names_json = world
        .query_one::<&oxide_core::AffixNames>(item_entity)
        .ok()
        .and_then(|mut q| q.get().and_then(|a| serde_json::to_string(a).ok()));
    let affix_mods_json = world
        .query_one::<&oxide_core::AffixModifiers>(item_entity)
        .ok()
        .and_then(|mut q| q.get().and_then(|m| serde_json::to_string(m).ok()));
    let consumable_charges = world
        .query_one::<&oxide_core::Consumable>(item_entity)
        .ok()
        .and_then(|mut q| q.get().map(|c| c.charges));
    let (drink_charges, drink_liquid_type) = world
        .query_one::<&oxide_core::DrinkContainer>(item_entity)
        .ok()
        .and_then(|mut q| {
            q.get()
                .map(|dc| (Some(dc.charges), Some(dc.liquid_type.clone())))
        })
        .unwrap_or((None, None));
    let (container_is_closed, container_is_locked, container_contents) = world
        .query_one::<&oxide_core::ItemContainer>(item_entity)
        .ok()
        .and_then(|mut q| {
            q.get().map(|c| {
                (
                    Some(c.is_closed),
                    Some(c.is_locked),
                    Some(c.contents.clone()),
                )
            })
        })
        .unwrap_or((None, None, None));

    let instance_row = oxide_data::ItemInstanceRow {
        custom_name,
        affix_names_json,
        affix_mods_json,
        consumable_charges,
        drink_charges,
        drink_liquid_type,
        container_is_closed,
        container_is_locked,
    };
    if instance_row.is_empty() {
        oxide_data::delete_item_instance_component(conn, item_db_id)?;
    } else {
        oxide_data::save_item_instance_component(conn, item_db_id, &instance_row)?;
    }

    if let Some(contents) = container_contents {
        oxide_data::delete_all_container_items(conn, item_db_id)?;
        if depth < MAX_CONTAINER_SAVE_DEPTH {
            let mut slot_idx = 0i32;
            for child_entity in contents {
                let child_info = world
                    .query_one::<(&oxide_core::Item, Option<&DbId>)>(child_entity)
                    .ok()
                    .and_then(|mut q| {
                        q.get()
                            .map(|(item, opt_id)| (item.template_id.clone(), opt_id.map(|d| d.0)))
                    });
                if let Some((child_tpl_id, child_opt_db_id)) = child_info {
                    let child_db_id = save_player_item(
                        world,
                        conn,
                        owner_db_id,
                        child_entity,
                        &child_tpl_id,
                        child_opt_db_id,
                        kept_ids,
                        newly_assigned,
                        depth + 1,
                    )?;
                    oxide_data::add_container_item(conn, item_db_id, child_db_id, slot_idx)?;
                    slot_idx += 1;
                }
            }
        }
    }

    Ok(item_db_id)
}

fn current_xp(world: &World, player: Entity) -> u64 {
    world
        .query_one::<&Experience>(player)
        .ok()
        .and_then(|mut q| q.get().copied())
        .map(|xp| xp.0)
        .unwrap_or(0)
}

pub fn save_player_positions(world: &mut World, db: &oxide_data::Database) {
    let conn = db.conn();
    let players: Vec<(i64, Entity)> = world
        .query::<(&DbId, &Position, &Player)>()
        .iter()
        .map(|(db_id, pos, _)| (db_id.0, pos.room))
        .collect();

    for (player_entity_id, room_entity) in players {
        // Never overwrite a player's saved location with The Void (e.g., while parked
        // in Builder Preview mode).
        if oxide_core::is_void_room(world, room_entity) {
            continue;
        }
        if let Some(room_key) = world
            .query_one::<&RoomKey>(room_entity)
            .ok()
            .and_then(|mut q| q.get().map(|k| k.0.clone()))
        {
            if let Err(e) =
                oxide_data::update_character_current_room_key(conn, player_entity_id, &room_key)
            {
                tracing::error!(
                    db_id = player_entity_id,
                    room_key = %room_key,
                    error = %e,
                    "Failed to save player current_room_key"
                );
            }
            if let Err(e) = oxide_data::update_character_last_seen(conn, player_entity_id) {
                tracing::error!(
                    db_id = player_entity_id,
                    error = %e,
                    "Failed to update player last_seen"
                );
            }
        }
    }
}

pub fn save_world_time(world: &World, db: &oxide_data::Database) {
    let mut q = world.query::<&oxide_core::GameTime>();
    if let Some(gt) = q.into_iter().next()
        && let Err(e) = db.save_world_time(gt.hour, gt.minute, gt.day, gt.season.name(), gt.year)
    {
        tracing::error!(error = %e, "Failed to save world time to database");
    }
}

/// On graceful server shutdown, restore any items remaining on live player
/// corpses back to their owners (in-memory if online, or directly into SQLite
/// inventory if offline) so no gear is permanently wiped across a restart.
pub fn restore_player_corpses_to_owners(world: &mut World, db: &oxide_data::Database) {
    let corpses: Vec<(Entity, i64)> = world
        .query::<(Entity, &oxide_core::Corpse)>()
        .iter()
        .filter_map(|(ent, corpse)| corpse.owner_db_id.map(|db_id| (ent, db_id)))
        .collect();

    if corpses.is_empty() {
        return;
    }

    let conn = db.conn();
    for (corpse_ent, owner_db_id) in corpses {
        let corpse_inv: Vec<Entity> = world
            .query_one::<&mut Inventory>(corpse_ent)
            .ok()
            .and_then(|mut q| q.get().map(|inv| std::mem::take(&mut inv.0)))
            .unwrap_or_default();
        let corpse_eq: Vec<Entity> = world
            .query_one::<&mut Equipment>(corpse_ent)
            .ok()
            .and_then(|mut q| {
                q.get().map(|eq| {
                    std::mem::take(&mut eq.slots)
                        .into_iter()
                        .map(|(_, e)| e)
                        .collect()
                })
            })
            .unwrap_or_default();
        let mut all_items = corpse_eq;
        all_items.extend(corpse_inv);
        if all_items.is_empty() {
            let _ = world.despawn(corpse_ent);
            continue;
        }

        let online_owner = world
            .query::<(Entity, (&Player, &DbId))>()
            .iter()
            .find_map(|(ent, (_, id))| if id.0 == owner_db_id { Some(ent) } else { None });

        if let Some(owner_ent) = online_owner {
            let restored = if let Ok(mut q) = world.query_one::<&mut Inventory>(owner_ent)
                && let Some(inv) = q.get()
            {
                inv.0.extend(all_items);
                true
            } else {
                false
            };
            if restored {
                let _ = world.insert(owner_ent, (oxide_core::Dirty,));
            }
        } else {
            let mut dummy_kept = std::collections::HashSet::new();
            let mut dummy_assigned = Vec::new();
            let base_slot = oxide_data::load_inventory(conn, owner_db_id)
                .map(|v| v.len() as i32)
                .unwrap_or(0);
            for (i, item_ent) in all_items.into_iter().enumerate() {
                let tpl_and_db = world
                    .query_one::<(&oxide_core::Item, Option<&DbId>)>(item_ent)
                    .ok()
                    .and_then(|mut q| {
                        q.get()
                            .map(|(it, id)| (it.template_id.clone(), id.map(|d| d.0)))
                    });
                if let Some((tpl_id, opt_db_id)) = tpl_and_db
                    && let Ok(item_db_id) = save_player_item(
                        world,
                        conn,
                        owner_db_id,
                        item_ent,
                        &tpl_id,
                        opt_db_id,
                        &mut dummy_kept,
                        &mut dummy_assigned,
                        0,
                    )
                {
                    let _ = oxide_data::add_inventory_item(
                        conn,
                        owner_db_id,
                        item_db_id,
                        base_slot + i as i32,
                    );
                }
            }
        }
        let _ = world.despawn(corpse_ent);
    }
}

pub fn load_or_init_world_time(
    world: &mut World,
    db: Option<&oxide_data::Database>,
    config: &oxide_core::TimeConfig,
) -> Entity {
    // Check if GameTime is already spawned in world
    let existing: Vec<Entity> = world
        .query::<(Entity, &oxide_core::GameTime)>()
        .iter()
        .map(|(e, _)| e)
        .collect();

    if let Some(&ent) = existing.first() {
        return ent;
    }

    if let Some(db) = db {
        match db.load_world_time() {
            Ok(Some((hour, minute, day, season_str, year))) => {
                let season = season_str
                    .parse::<oxide_core::Season>()
                    .unwrap_or(oxide_core::Season::Spring);
                let mut gt = oxide_core::GameTime::new(hour, day, season, year);
                gt.minute = minute;
                return world.spawn((gt,));
            }
            Ok(None) => {}
            Err(e) => {
                tracing::error!(error = %e, "Failed to load world time from database; using defaults");
            }
        }
    }

    let season = config
        .start_season
        .parse::<oxide_core::Season>()
        .unwrap_or(oxide_core::Season::Spring);
    let gt = oxide_core::GameTime::new(config.start_hour, 1, season, 1);
    world.spawn((gt,))
}

/// Save per-area weather states to the database using loaded global templates (if any)
/// to skip `no_weather` indoor rooms.
pub fn save_weather_states(world: &World, db: &oxide_data::Database) {
    let templates = crate::get_templates();
    save_weather_states_with_templates(world, db, templates.as_deref());
}

/// Save per-area weather states to the database, skipping `no_weather` rooms and preferring
/// rooms without room-specific `additional_weather` overrides.
pub fn save_weather_states_with_templates(
    world: &World,
    db: &oxide_data::Database,
    templates: Option<&oxide_core::templates::TemplateRegistry>,
) {
    let mut canonical_states: std::collections::HashMap<String, (Option<String>, Option<String>)> =
        std::collections::HashMap::new();
    let mut fallback_states: std::collections::HashMap<String, (Option<String>, Option<String>)> =
        std::collections::HashMap::new();

    for (rk, ws) in world
        .query::<(&oxide_core::RoomKey, &oxide_core::WeatherState)>()
        .iter()
    {
        let mut parts = rk.0.split(':');
        let area_id = parts.next().unwrap_or("");
        let room_id = parts.next().unwrap_or("");
        if area_id.is_empty() {
            continue;
        }

        if let Some(reg) = templates {
            let area_tmpl = reg.areas.get(area_id);
            let room_tmpl = area_tmpl.and_then(|a| a.rooms.get(room_id));
            if area_tmpl.is_some_and(|a| a.no_weather) || room_tmpl.is_some_and(|r| r.no_weather) {
                continue;
            }
            if room_tmpl
                .is_some_and(|r| !r.additional_weather.is_empty() || !r.exclude_weather.is_empty())
            {
                fallback_states.insert(area_id.to_string(), (ws.base.clone(), ws.modifier.clone()));
                continue;
            }
        }

        canonical_states.insert(area_id.to_string(), (ws.base.clone(), ws.modifier.clone()));
    }

    for (zone_id, state) in fallback_states {
        canonical_states.entry(zone_id).or_insert(state);
    }

    for (zone_id, (base, modifier)) in canonical_states {
        if let Err(e) = db.save_weather_state(&zone_id, base.as_deref(), modifier.as_deref()) {
            tracing::error!(zone_id = %zone_id, error = %e, "Failed to save weather state to database");
        }
    }
}

/// Restore saved per-area weather states from the database onto spawned rooms.
pub fn load_weather_states(
    world: &mut World,
    db: &oxide_data::Database,
    weather_config: Option<&oxide_core::templates::weather::WeatherConfig>,
) {
    let templates = crate::get_templates();
    load_weather_states_with_templates(world, db, weather_config, templates.as_deref());
}

/// Restore saved per-area weather states from the database onto spawned rooms while
/// keeping `no_weather` rooms clear and respecting `exclude_weather`.
pub fn load_weather_states_with_templates(
    world: &mut World,
    db: &oxide_data::Database,
    weather_config: Option<&oxide_core::templates::weather::WeatherConfig>,
    templates: Option<&oxide_core::templates::TemplateRegistry>,
) {
    let records = match db.load_weather_states() {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, "Failed to load weather states from database");
            return;
        }
    };
    if records.is_empty() {
        return;
    }

    let zone_map: std::collections::HashMap<String, (Option<String>, Option<String>)> = records
        .into_iter()
        .map(|(zone_id, base, modifier)| (zone_id, (base, modifier)))
        .collect();

    for (rk, ws) in world
        .query::<(&oxide_core::RoomKey, &mut oxide_core::WeatherState)>()
        .iter()
    {
        let mut parts = rk.0.split(':');
        let area_id = parts.next().unwrap_or("");
        let room_id = parts.next().unwrap_or("");
        if area_id.is_empty() {
            continue;
        }

        let room_tmpl = templates.and_then(|reg| reg.areas.get(area_id)).map(|a| {
            if a.no_weather {
                (true, None)
            } else {
                (false, a.rooms.get(room_id))
            }
        });

        if let Some((area_no_weather, rt_opt)) = room_tmpl
            && (area_no_weather || rt_opt.is_some_and(|r| r.no_weather))
        {
            *ws = oxide_core::WeatherState::new(Some("clear"), None::<String>);
            continue;
        }

        if let Some((base, modifier)) = zone_map.get(area_id) {
            let excludes: &[String] = room_tmpl
                .and_then(|(_, rt)| rt.map(|r| r.exclude_weather.as_slice()))
                .unwrap_or(&[]);

            let eff_base = match base {
                Some(b) if excludes.iter().any(|ex| ex.eq_ignore_ascii_case(b)) => {
                    Some("clear".to_string())
                }
                other => other.clone(),
            };
            let eff_mod = match modifier {
                Some(m) if excludes.iter().any(|ex| ex.eq_ignore_ascii_case(m)) => None,
                other => other.clone(),
            };

            let mut restored = oxide_core::WeatherState::new(eff_base, eff_mod);
            if let Some(cfg) = weather_config {
                restored.effects = oxide_core::get_effective_weather_effects(&restored, cfg);
            }
            *ws = restored;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_weather_states_round_trip() {
        let db = oxide_data::Database::open_in_memory().unwrap();
        let mut world = World::new();
        let r1 = world.spawn((
            RoomKey("town:square".to_string()),
            oxide_core::WeatherState::new(Some("rain"), Some("thunderstorm")),
        ));
        let r2 = world.spawn((
            RoomKey("forest:glade".to_string()),
            oxide_core::WeatherState::new(Some("clear"), None::<String>),
        ));

        save_weather_states(&world, &db);

        // Reset both rooms to default weather and restore from DB
        *world
            .query_one::<&mut oxide_core::WeatherState>(r1)
            .unwrap()
            .get()
            .unwrap() = oxide_core::WeatherState::default();
        *world
            .query_one::<&mut oxide_core::WeatherState>(r2)
            .unwrap()
            .get()
            .unwrap() = oxide_core::WeatherState::default();

        let cfg = oxide_core::templates::weather::WeatherConfig::default();
        load_weather_states(&mut world, &db, Some(&cfg));

        let w1 = world
            .query_one::<&oxide_core::WeatherState>(r1)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(w1.base.as_deref(), Some("rain"));
        assert_eq!(w1.modifier.as_deref(), Some("thunderstorm"));

        let w2 = world
            .query_one::<&oxide_core::WeatherState>(r2)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(w2.base.as_deref(), Some("clear"));
        assert_eq!(w2.modifier, None);
    }

    #[test]
    fn test_phase6_weather_save_load_respects_no_weather_and_excludes() {
        let db = oxide_data::Database::open_in_memory().unwrap();
        let mut reg = oxide_core::templates::TemplateRegistry::new();
        let area: oxide_core::templates::AreaTemplate = toml::from_str(
            r#"
id = "town"
name = "Town"
description = "A town"

[rooms.square]
name = "Square"
description = "Open square"

[rooms.inn]
name = "Inn"
description = "Indoor inn"
no_weather = true

[rooms.alley]
name = "Alley"
description = "Sheltered alley"
exclude_weather = ["thunderstorm"]
"#,
        )
        .unwrap();
        reg.areas.insert("town".to_string(), area);

        let mut world = World::new();
        let square = world.spawn((
            RoomKey("town:square".to_string()),
            oxide_core::WeatherState::new(Some("rain"), Some("thunderstorm")),
        ));
        // Spawn indoor room AFTER outdoor room; previously this would overwrite saved state with "clear"!
        let inn = world.spawn((
            RoomKey("town:inn".to_string()),
            oxide_core::WeatherState::new(Some("clear"), None::<String>),
        ));
        let alley = world.spawn((
            RoomKey("town:alley".to_string()),
            oxide_core::WeatherState::new(Some("clear"), None::<String>),
        ));

        save_weather_states_with_templates(&world, &db, Some(&reg));

        // Reset square, put bad rain on inn to prove load forces no_weather rooms clear
        *world
            .query_one::<&mut oxide_core::WeatherState>(square)
            .unwrap()
            .get()
            .unwrap() = oxide_core::WeatherState::default();
        *world
            .query_one::<&mut oxide_core::WeatherState>(inn)
            .unwrap()
            .get()
            .unwrap() = oxide_core::WeatherState::new(Some("rain"), Some("thunderstorm"));

        let cfg = oxide_core::templates::weather::WeatherConfig::default();
        load_weather_states_with_templates(&mut world, &db, Some(&cfg), Some(&reg));

        let sq_ws = world
            .query_one::<&oxide_core::WeatherState>(square)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(sq_ws.base.as_deref(), Some("rain"));
        assert_eq!(sq_ws.modifier.as_deref(), Some("thunderstorm"));

        let inn_ws = world
            .query_one::<&oxide_core::WeatherState>(inn)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(inn_ws.base.as_deref(), Some("clear"));
        assert_eq!(inn_ws.modifier, None);

        let alley_ws = world
            .query_one::<&oxide_core::WeatherState>(alley)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(alley_ws.base.as_deref(), Some("rain"));
        assert_eq!(alley_ws.modifier, None);
    }

    #[test]
    fn test_save_durability_and_stance_components() {
        let db = oxide_data::Database::open_in_memory().unwrap();
        let conn = db.conn();
        let acct = oxide_data::create_account(conn, "tester", "hash").unwrap();
        let player_db_id = oxide_data::insert_entity(conn, "player").unwrap();
        oxide_data::create_character(
            conn,
            &oxide_data::CreateCharacterParams {
                account_id: acct,
                name: "Tester".into(),
                race: "human".into(),
                class: "warrior".into(),
                entity_id: player_db_id,
                spawn_key: None,
                current_room_key: None,
            },
        )
        .unwrap();

        let mut world = World::new();
        let room = world.spawn((RoomKey("void:void".to_string()),));
        let sword = world.spawn((
            oxide_core::Name::new("Iron Sword"),
            oxide_core::Item::new("iron_sword"),
            oxide_core::Durability {
                current: 42,
                max: 100,
                decay_rate: 0.5,
            },
        ));
        let mut inv = Inventory::new();
        inv.0.push(sword);

        let player = world.spawn((
            Player::new(acct),
            DbId::new(player_db_id),
            Position::new(room),
            inv,
            Equipment::new(),
            oxide_core::ActiveStance(Some("defensive".to_string())),
        ));

        save_player_progress(&mut world, player, &db).unwrap();

        let item_db_id = world.query_one::<&DbId>(sword).unwrap().get().unwrap().0;
        let dur = oxide_data::load_durability_component(conn, item_db_id)
            .unwrap()
            .expect("durability should be saved");
        assert_eq!(dur.0, 42);
        assert_eq!(dur.1, 100);
        assert!((dur.2 - 0.5).abs() < 1e-5);

        let stance = oxide_data::load_stance_component(conn, player_db_id)
            .unwrap()
            .expect("stance row should exist");
        assert_eq!(stance.as_deref(), Some("defensive"));
    }

    #[test]
    fn test_save_nested_containers_item_instance_and_channel_prefs() {
        let db = oxide_data::Database::open_in_memory().unwrap();
        let conn = db.conn();
        let acct = oxide_data::create_account(conn, "packrat", "hash").unwrap();
        let player_db_id = oxide_data::insert_entity(conn, "player").unwrap();
        oxide_data::create_character(
            conn,
            &oxide_data::CreateCharacterParams {
                account_id: acct,
                name: "Packrat".into(),
                race: "human".into(),
                class: "warrior".into(),
                entity_id: player_db_id,
                spawn_key: None,
                current_room_key: None,
            },
        )
        .unwrap();

        let mut world = World::new();
        let room = world.spawn((RoomKey("void:void".to_string()),));

        let potion = world.spawn((
            oxide_core::Name::new("Healing Potion"),
            oxide_core::Item::new("healing_potion"),
            oxide_core::Consumable {
                kind: oxide_core::ConsumableKind::Potion,
                charges: 2,
                max_charges: 3,
                effect_script: None,
                restore_health: 20,
                restore_mana: 0,
                restore_stamina: 0,
                depleted_template: None,
                replenishable: false,
                liquid_type: None,
            },
        ));
        let mut bag_cont = oxide_core::ItemContainer::new(50.0, 10, 0, true, false, None);
        bag_cont.contents.push(potion);
        let bag = world.spawn((
            oxide_core::Name::new("Leather Bag"),
            oxide_core::Item::new("leather_bag"),
            bag_cont,
        ));
        let sword = world.spawn((
            oxide_core::Name::new("Runed Longsword"),
            oxide_core::Item::new("iron_sword"),
            oxide_core::Weapon {
                damage_dice: "2d8+2".parse().unwrap(),
                damage_type: oxide_core::DamageType::Slash,
                speed: 2.0,
                range: oxide_core::WeaponRange::Melee,
                hands: oxide_core::WeaponHands::OneHand,
            },
            oxide_core::AffixNames(vec!["of Precision".to_string()]),
            oxide_core::AffixModifiers(vec![oxide_core::AffixMod::stat("hit", 2)]),
        ));

        let mut inv = Inventory::new();
        inv.0.push(bag);
        inv.0.push(sword);
        let mut prefs = oxide_core::ChannelPrefs::default();
        prefs.0.insert("ooc".to_string(), false);

        let player = world.spawn((
            Player::new(acct),
            DbId::new(player_db_id),
            Position::new(room),
            inv,
            Equipment::new(),
            prefs,
        ));

        save_player_progress(&mut world, player, &db).unwrap();

        let bag_db_id = world.query_one::<&DbId>(bag).unwrap().get().unwrap().0;
        let potion_db_id = world.query_one::<&DbId>(potion).unwrap().get().unwrap().0;
        let sword_db_id = world.query_one::<&DbId>(sword).unwrap().get().unwrap().0;

        let cont_rows = oxide_data::load_container_items(conn, bag_db_id).unwrap();
        assert_eq!(cont_rows, vec![(potion_db_id, 0)]);
        let potion_inst = oxide_data::load_item_instance_component(conn, potion_db_id)
            .unwrap()
            .unwrap();
        assert_eq!(potion_inst.consumable_charges, Some(2));

        let sword_wpn = oxide_data::load_weapon_component(conn, sword_db_id)
            .unwrap()
            .unwrap();
        assert_eq!(sword_wpn.0, "2d8+2");

        let prefs_json = oxide_data::load_channel_prefs(conn, player_db_id)
            .unwrap()
            .unwrap();
        assert!(prefs_json.contains("ooc"));

        // Drop sword from inventory and re-save: sword DB row should be pruned
        world
            .query_one::<&mut Inventory>(player)
            .unwrap()
            .get()
            .unwrap()
            .0
            .retain(|&e| e != sword);
        save_player_progress(&mut world, player, &db).unwrap();
        assert!(
            oxide_data::load_item_component(conn, sword_db_id)
                .unwrap()
                .is_none()
        );
    }
}
