use oxide_core::{
    Alignment, Attributes, BankAccount, DbId, Description, Entity, Equipment, Experience, Health,
    Inventory, LearnedSkills, Level, Player, Position, PracticePoints, RoomKey, Wallet, World,
};

pub fn save_online_players(world: &mut World, db: &oxide_data::Database, force: bool) {
    save_player_positions(world, db);

    let players: Vec<Entity> = if force {
        world
            .query::<(&Player, &DbId)>()
            .iter()
            .map(|(raw, _)| raw)
            .collect()
    } else {
        world
            .query::<(&Player, &DbId, &oxide_core::Dirty)>()
            .iter()
            .map(|(raw, _)| raw)
            .collect()
    };

    for player in players {
        save_player_progress(world, player, db);
        let _ = world.remove_one::<oxide_core::Dirty>(player);
    }
}

pub fn save_player_progress(world: &mut World, player: Entity, db: &oxide_data::Database) {
    let Some(db_id) = world
        .query_one::<&DbId>(player)
        .ok()
        .and_then(|mut q| q.get().copied())
        .map(|db_id| db_id.0)
    else {
        return;
    };

    let conn = db.conn();

    // 1. Level & Experience
    if let Some(level) = world
        .query_one::<&Level>(player)
        .ok()
        .and_then(|mut q| q.get().copied())
    {
        let _ = oxide_data::save_level_component(conn, db_id, level.0 as i64);
        let _ = oxide_data::update_character_level(
            conn,
            db_id,
            level.0.into(),
            current_xp(world, player) as i64,
        );
    }

    if let Some(xp) = world
        .query_one::<&Experience>(player)
        .ok()
        .and_then(|mut q| q.get().copied())
    {
        let _ = oxide_data::save_experience_component(conn, db_id, xp.0 as i64);
    }

    // 2. Health
    if let Some(health) = world
        .query_one::<&Health>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        let _ = oxide_data::save_health_component(conn, db_id, health.current, health.max);
    }

    // 3. Mana
    if let Some(mana) = world
        .query_one::<&oxide_core::Mana>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        let _ = oxide_data::save_mana_component(conn, db_id, mana.current as i32);
    }

    // 4. Stamina
    if let Some(stamina) = world
        .query_one::<&oxide_core::Stamina>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        let _ = oxide_data::save_stamina_component(conn, db_id, stamina.current as i32);
    }

    // 5. Wallet / Golds
    if let Some(wallet) = world
        .query_one::<&Wallet>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        let _ = oxide_data::save_golds_component(
            conn,
            db_id,
            wallet.copper as i64,
            wallet.silver as i64,
            wallet.gold as i64,
            wallet.platinum as i64,
        );
    }

    // 5.5. Bank account
    if let Some(bank_account) = world
        .query_one::<&BankAccount>(player)
        .ok()
        .and_then(|mut q| q.get().copied())
    {
        let _ = oxide_data::save_bank_account_component(conn, db_id, bank_account.0 as i64);
    }

    // 6. LearnedSkills
    if let Some(skills) = world
        .query_one::<&LearnedSkills>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        if let Err(e) = oxide_data::save_skills(conn, db_id, &skills.skills) {
            tracing::error!(entity_id = db_id, error = %e, "Save player progress: failed to save skills");
        }
    }

    // 7. PracticePoints
    if let Some(pp) = world
        .query_one::<&PracticePoints>(player)
        .ok()
        .and_then(|mut q| q.get().copied())
    {
        let _ = oxide_data::save_practice_points(conn, db_id, pp.0 as i64);
    }

    // 7.5. CombatStats
    if let Some(cs) = world
        .query_one::<&oxide_core::CombatStats>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        let _ = oxide_data::save_combat_stats_component(
            conn,
            db_id,
            cs.base_attack_bonus,
            cs.fort_save,
            cs.ref_save,
            cs.will_save,
        );
    }

    // 8. Player component
    if let Some(player_comp) = world
        .query_one::<&Player>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        if let Err(e) = oxide_data::save_player_component(
            conn,
            db_id,
            player_comp.account_id,
            player_comp.prompt.as_deref(),
            player_comp.screen_width,
        ) {
            tracing::error!(entity_id = db_id, error = %e, "Save player progress: failed to save player component");
        }
    }

    // 9. Attributes
    if let Some(attrs) = world
        .query_one::<&Attributes>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        let _ = oxide_data::save_attributes_component(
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
        );
    }

    // 10. Alignment
    if let Some(alignment) = world
        .query_one::<&Alignment>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        let _ = oxide_data::save_alignment_component(conn, db_id, &alignment.0);
    }

    // 11. Description
    if let Some(description) = world
        .query_one::<&Description>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        let _ = oxide_data::save_description_component(conn, db_id, &description.0);
    }

    // 12. Inventory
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
            {
                if let Some((item, opt_db_id)) = item_q.get() {
                    inventory_items.push((
                        item_entity,
                        item.template_id.clone(),
                        opt_db_id.map(|d| d.0),
                    ));
                }
            }
        }
    }

    if has_inventory {
        let _ = oxide_data::delete_all_inventory(conn, db_id);
        for (slot_idx, (item_entity, template_id, opt_db_id)) in
            inventory_items.into_iter().enumerate()
        {
            if let Some(item_db_id) =
                save_player_item(world, db, item_entity, &template_id, opt_db_id)
            {
                let _ = oxide_data::add_inventory_item(conn, db_id, item_db_id, slot_idx as i32);
            }
        }
    }

    // 13. Equipment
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
            {
                if let Some((item, opt_db_id)) = item_q.get() {
                    equipment_items.push((
                        slot,
                        item_entity,
                        item.template_id.clone(),
                        opt_db_id.map(|d| d.0),
                    ));
                }
            }
        }
    }

    if has_equipment {
        let _ = oxide_data::delete_all_equipment(conn, db_id);
        for (slot, item_entity, template_id, opt_db_id) in equipment_items {
            if let Some(item_db_id) =
                save_player_item(world, db, item_entity, &template_id, opt_db_id)
            {
                let slot_str = format!("{:?}", slot).to_lowercase();
                let _ = oxide_data::save_equipment_slot(conn, db_id, &slot_str, item_db_id);
            }
        }
    }

    // 14. Appearance
    if let Some(appearance) = world
        .query_one::<&oxide_core::Appearance>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        let _ = oxide_data::save_appearance_component(conn, db_id, &appearance);
    }

    // 15. Age
    if let Some(age) = world
        .query_one::<&oxide_core::Age>(player)
        .ok()
        .and_then(|mut q| q.get().copied())
    {
        let _ = oxide_data::save_age_component(conn, db_id, age.0 as i32);
    }

    // 16. Deity
    if let Some(deity) = world
        .query_one::<&oxide_core::Deity>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        if let Some(ref deity_id) = deity.0 {
            let _ = oxide_data::save_deity_component(conn, db_id, deity_id);
        }
    }

    // 17. QuestLog
    if let Some(quest_log) = world
        .query_one::<&oxide_core::QuestLog>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        if let Ok(json) = serde_json::to_string(&quest_log) {
            let _ = oxide_data::save_quest_log_component(conn, db_id, &json);
        }
    }

    // 18. FactionStanding
    if let Some(faction_standing) = world
        .query_one::<&oxide_core::FactionStanding>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        if let Ok(json) = serde_json::to_string(&faction_standing) {
            let _ = oxide_data::save_faction_standing_component(conn, db_id, &json);
        }
    }

    // 19. LearnedRecipes
    if let Some(learned_recipes) = world
        .query_one::<&oxide_core::LearnedRecipes>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        if let Ok(json) = serde_json::to_string(&learned_recipes) {
            let _ = oxide_data::save_learned_recipes_component(conn, db_id, &json);
        }
    }

    // 20. MultiClassInfo
    if let Some(multiclass_info) = world
        .query_one::<&oxide_core::MultiClassInfo>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        if let Ok(json) = serde_json::to_string(&multiclass_info) {
            let _ = oxide_data::save_multiclass_component(conn, db_id, &json);
        }
    }

    // 21. Player aliases
    if let Some(aliases) = world
        .query_one::<&oxide_core::Aliases>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        if let Ok(json) = serde_json::to_string(&aliases) {
            let _ = oxide_data::save_player_aliases(conn, db_id, &json);
        }
    }

    // 22. RecallRoom
    if let Some(recall_room) = world
        .query_one::<&oxide_core::RecallRoom>(player)
        .ok()
        .and_then(|mut q| q.get().copied())
    {
        if let Some(room_key) = world
            .query_one::<&RoomKey>(recall_room.0)
            .ok()
            .and_then(|mut q| q.get().map(|k| k.0.clone()))
        {
            let _ = oxide_data::update_character_recall_room_key(conn, db_id, &room_key);
        }
    }

    // 23. ActiveStance
    if let Some(stance) = world
        .query_one::<&oxide_core::ActiveStance>(player)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        let _ = oxide_data::save_stance_component(conn, db_id, stance.0.as_deref());
    }
}

/// Ensure an item entity has a database row, save its template ID and durability, and return its DB ID.
fn save_player_item(
    world: &mut World,
    db: &oxide_data::Database,
    item_entity: Entity,
    template_id: &str,
    opt_db_id: Option<i64>,
) -> Option<i64> {
    let conn = db.conn();
    let item_db_id = match opt_db_id {
        Some(id) => id,
        None => {
            let new_id = oxide_data::insert_entity(conn, "item").ok()?;
            let _ = world.insert(item_entity, (DbId::new(new_id),));
            new_id
        }
    };
    let _ = oxide_data::save_item_component(conn, item_db_id, template_id);
    if let Some((current, max, decay_rate)) = world
        .query_one::<&oxide_core::Durability>(item_entity)
        .ok()
        .and_then(|mut q| q.get().map(|d| (d.current, d.max, d.decay_rate as f64)))
    {
        let _ = oxide_data::save_durability_component(conn, item_db_id, current, max, decay_rate);
    }
    Some(item_db_id)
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
        .map(|(_, (db_id, pos, _))| (db_id.0, pos.room))
        .collect();

    for (player_entity_id, room_entity) in players {
        if let Some(room_key) = world
            .query_one::<&RoomKey>(room_entity)
            .ok()
            .and_then(|mut q| q.get().map(|k| k.0.clone()))
        {
            let _ =
                oxide_data::update_character_current_room_key(conn, player_entity_id, &room_key);
            let _ = oxide_data::update_character_last_seen(conn, player_entity_id);
        }
    }
}

pub fn save_world_time(world: &World, db: &oxide_data::Database) {
    let mut q = world.query::<&oxide_core::GameTime>();
    if let Some((_, gt)) = q.into_iter().next() {
        let _ = db.save_world_time(gt.hour, gt.minute, gt.day, gt.season.name(), gt.year);
    }
}

pub fn load_or_init_world_time(
    world: &mut World,
    db: Option<&oxide_data::Database>,
    config: &oxide_core::TimeConfig,
) -> Entity {
    // Check if GameTime is already spawned in world
    let existing: Vec<Entity> = world
        .query::<&oxide_core::GameTime>()
        .iter()
        .map(|(e, _)| e)
        .collect();

    if let Some(&ent) = existing.first() {
        return ent;
    }

    if let Some(db) = db {
        if let Ok(Some((hour, minute, day, season_str, year))) = db.load_world_time() {
            let season = season_str
                .parse::<oxide_core::Season>()
                .unwrap_or(oxide_core::Season::Spring);
            let mut gt = oxide_core::GameTime::new(hour, day, season, year);
            gt.minute = minute;
            return world.spawn((gt,));
        }
    }

    let season = config
        .start_season
        .parse::<oxide_core::Season>()
        .unwrap_or(oxide_core::Season::Spring);
    let gt = oxide_core::GameTime::new(config.start_hour, 1, season, 1);
    world.spawn((gt,))
}

pub fn save_weather_states(world: &World, db: &oxide_data::Database) {
    let mut zone_states: std::collections::HashMap<String, (Option<String>, Option<String>)> =
        std::collections::HashMap::new();

    for (_, (rk, ws)) in world
        .query::<(&oxide_core::RoomKey, &oxide_core::WeatherState)>()
        .iter()
    {
        if let Some(area_id) = rk.0.split(':').next() {
            if !area_id.is_empty() {
                zone_states.insert(area_id.to_string(), (ws.base.clone(), ws.modifier.clone()));
            }
        }
    }

    for (zone_id, (base, modifier)) in zone_states {
        let _ = db.save_weather_state(&zone_id, base.as_deref(), modifier.as_deref());
    }
}

/// Restore saved per-area weather states from the database onto spawned rooms.
pub fn load_weather_states(
    world: &mut World,
    db: &oxide_data::Database,
    weather_config: Option<&oxide_core::templates::weather::WeatherConfig>,
) {
    let Ok(records) = db.load_weather_states() else {
        return;
    };
    if records.is_empty() {
        return;
    }

    let zone_map: std::collections::HashMap<String, (Option<String>, Option<String>)> = records
        .into_iter()
        .map(|(zone_id, base, modifier)| (zone_id, (base, modifier)))
        .collect();

    for (_, (rk, ws)) in world
        .query::<(&oxide_core::RoomKey, &mut oxide_core::WeatherState)>()
        .iter()
    {
        let Some(area_id) = rk.0.split(':').next() else {
            continue;
        };
        if let Some((base, modifier)) = zone_map.get(area_id) {
            let mut restored = oxide_core::WeatherState::new(base.clone(), modifier.clone());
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

        save_player_progress(&mut world, player, &db);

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
}
