use oxide_core::templates::TemplateRegistry;

use super::*;

impl EntityInspectorScreen {
    pub(super) fn validate_entity(&self) -> Vec<String> {
        let mut errors = Vec::new();

        let room_exists = |room_ref: &str| -> bool {
            if room_ref.is_empty() {
                return true;
            }
            if let Some((target_area, target_room)) = room_ref.split_once(':') {
                self.registry.room_exists(target_area, target_room)
            } else {
                self.registry
                    .areas
                    .values()
                    .any(|a| a.rooms.contains_key(room_ref))
            }
        };

        match self.category.as_str() {
            "rooms" => {
                if let Some((containing_area, room)) =
                    self.registry.areas.iter().find_map(|(aid, a)| {
                        a.rooms.get(&self.template_id).map(|r| (aid.as_str(), r))
                    })
                {
                    let current_area_id = if !room.area.is_empty() {
                        room.area.as_str()
                    } else {
                        containing_area
                    };

                    let validate_destination =
                        |dest: &str, field_prefix: &str, errors: &mut Vec<String>| {
                            if dest.is_empty() {
                                return;
                            }
                            if let Some((target_area, target_room)) = dest.split_once(':') {
                                if !self.registry.areas.contains_key(target_area) {
                                    errors.push(format!(
                                        "{field_prefix}: references unknown area '{target_area}'"
                                    ));
                                } else if !self.registry.room_exists(target_area, target_room) {
                                    errors.push(format!(
                                        "{field_prefix}: destination room '{target_room}' does not exist in area '{target_area}'"
                                    ));
                                }
                            } else if !current_area_id.is_empty() {
                                if !self.registry.room_exists(current_area_id, dest) {
                                    errors.push(format!(
                                        "{field_prefix}: destination room '{dest}' does not exist in area '{current_area_id}'"
                                    ));
                                }
                            } else if !room_exists(dest) {
                                errors.push(format!(
                                    "{field_prefix}: destination room '{dest}' does not exist"
                                ));
                            }
                        };

                    // Validate exits
                    for (dir, exit) in &room.exits {
                        let dest = exit.dest();
                        validate_destination(dest, &format!("exit.{dir}"), &mut errors);
                        if let Some((_target_area, target_room, rev_key, rev_exit)) =
                            self.registry.find_connecting_return_exit(
                                current_area_id,
                                &self.template_id,
                                dir,
                                exit,
                            )
                            && exit.distance() != rev_exit.distance()
                        {
                            errors.push(format!(
                                    "Warning: exit.{dir}.distance is {}, but return exit '{rev_key}' on '{target_room}' has distance {}",
                                    exit.distance(),
                                    rev_exit.distance()
                                ));
                        }
                    }
                    // Validate portals
                    for (i, portal) in room.portals.iter().enumerate() {
                        validate_destination(&portal.dest, &format!("portal[{i}]"), &mut errors);
                    }
                    // Validate mob spawns
                    for (i, spawn) in room.content.mobs.iter().enumerate() {
                        if !spawn.template_id.is_empty()
                            && !self.registry.mobs.contains_key(&spawn.template_id)
                        {
                            errors.push(format!(
                                "content.mobs[{i}]: mob template '{}' does not exist",
                                spawn.template_id
                            ));
                        }
                    }
                    // Validate item spawns
                    for (i, spawn) in room.content.items.iter().enumerate() {
                        if !spawn.template_id.is_empty()
                            && !self.registry.items.contains_key(&spawn.template_id)
                        {
                            errors.push(format!(
                                "content.items[{i}]: item template '{}' does not exist",
                                spawn.template_id
                            ));
                        }
                    }
                }
            }
            "items" => {
                if let Some(item) = self.registry.items.get(&self.template_id) {
                    let valid_types = [
                        "weapon",
                        "armor",
                        "potion",
                        "scroll",
                        "food",
                        "drink",
                        "container",
                        "key",
                        "quest",
                        "misc",
                        "treasure",
                        "light",
                        "wand",
                    ];
                    if !item.item_type.is_empty() && !valid_types.contains(&item.item_type.as_str())
                    {
                        errors.push(format!("item_type: invalid item type '{}'", item.item_type));
                    }
                    let valid_rarities = [
                        "common",
                        "uncommon",
                        "rare",
                        "epic",
                        "legendary",
                        "artifact",
                    ];
                    if !item.rarity.is_empty() && !valid_rarities.contains(&item.rarity.as_str()) {
                        errors.push(format!("rarity: invalid rarity '{}'", item.rarity));
                    }
                    let valid_qualities = ["poor", "standard", "fine", "masterwork"];
                    if !item.quality.is_empty() && !valid_qualities.contains(&item.quality.as_str())
                    {
                        errors.push(format!("quality: invalid quality '{}'", item.quality));
                    }
                    if let Some(ref w) = item.weapon {
                        let hands_lc = w.hands.to_lowercase();
                        let hands_ok = hands_lc.is_empty()
                            || oxide_core::components::item::WeaponHands::all()
                                .iter()
                                .any(|h| h.as_str() == hands_lc)
                            || matches!(
                                hands_lc.as_str(),
                                "one_or_two_hand" | "onehand" | "twohand" | "one_hand" | "two_hand"
                            );
                        if !hands_ok {
                            errors.push(format!("weapon.hands: invalid hands mode '{}'", w.hands));
                        }
                        if !w.damage_type.is_empty()
                            && !oxide_core::components::combat::DamageType::all()
                                .iter()
                                .any(|d| d.as_str() == w.damage_type.to_lowercase())
                        {
                            errors.push(format!(
                                "weapon.damage_type: invalid damage type '{}'",
                                w.damage_type
                            ));
                        }
                    }
                    if let Some(ref eq) = item.equipment
                        && !eq.slot.is_empty()
                        && !oxide_core::components::item::EquipmentSlot::all()
                            .iter()
                            .any(|s| s.as_str() == eq.slot.to_lowercase())
                    {
                        errors.push(format!("equipment.slot: invalid slot '{}'", eq.slot));
                    }
                    if let Some(ref a) = item.armor
                        && a.base < 0
                    {
                        errors.push(format!(
                            "armor.base: armor base ({}) cannot be negative",
                            a.base
                        ));
                    }
                }
            }
            "mobs" => {
                if let Some(mob) = self.registry.mobs.get(&self.template_id) {
                    // "aggressive" is kept as a backwards-compatible legacy alias for "aggro"
                    // (matching `oxide_core`), though Spade's dropdown only offers "aggro".
                    let valid_modes = ["idle", "wander", "patrol", "aggro", "aggressive"];
                    if !mob.ai_mode.is_empty() && !valid_modes.contains(&mob.ai_mode.as_str()) {
                        errors.push(format!("ai_mode: invalid AI mode '{}'", mob.ai_mode));
                    }
                    let valid_sizes = ["tiny", "small", "medium", "large", "huge", "giant"];
                    if !mob.size.is_empty() && !valid_sizes.contains(&mob.size.as_str()) {
                        errors.push(format!("size: invalid size '{}'", mob.size));
                    }
                    for entry in &mob.equipment {
                        if !entry.template_id.is_empty()
                            && !self.registry.items.contains_key(&entry.template_id)
                        {
                            errors.push(format!(
                                "equipment.{}: item template '{}' does not exist",
                                entry.slot, entry.template_id
                            ));
                        }
                    }
                    for (i, entry) in mob.loot.entries.iter().enumerate() {
                        if !entry.item.is_empty() && !self.registry.items.contains_key(&entry.item)
                        {
                            errors.push(format!(
                                "loot.entries[{i}]: item template '{}' does not exist",
                                entry.item
                            ));
                        }
                    }
                    for room_id in &mob.patrol_route {
                        if !room_exists(room_id) {
                            errors.push(format!("patrol_route: room '{room_id}' does not exist"));
                        }
                    }
                    for room_id in &mob.wander_rooms {
                        if !room_exists(room_id) {
                            errors.push(format!("wander_rooms: room '{room_id}' does not exist"));
                        }
                    }
                    let mut seen_factions = std::collections::HashSet::new();
                    for (i, entry) in mob.factions.iter().enumerate() {
                        if !entry.faction_id.is_empty()
                            && !self.registry.factions.contains_key(&entry.faction_id)
                        {
                            errors.push(format!(
                                "factions[{i}].faction_id: faction '{}' does not exist",
                                entry.faction_id
                            ));
                        }
                        if !entry.faction_id.is_empty()
                            && !seen_factions.insert(entry.faction_id.as_str())
                        {
                            errors.push(format!(
                                "factions[{i}].faction_id: duplicate faction '{}'",
                                entry.faction_id
                            ));
                        }
                    }
                    for fac_id in &mob.aggro_factions {
                        if !fac_id.is_empty() && !self.registry.factions.contains_key(fac_id) {
                            errors
                                .push(format!("aggro_factions: faction '{fac_id}' does not exist"));
                        }
                    }
                    for (i, impact) in mob.kill_faction_impacts.iter().enumerate() {
                        if !impact.faction_id.is_empty()
                            && !self.registry.factions.contains_key(&impact.faction_id)
                        {
                            errors.push(format!(
                                "kill_faction_impacts[{i}].faction_id: faction '{}' does not exist",
                                impact.faction_id
                            ));
                        }
                    }
                }
            }
            _ => {}
        }

        errors
    }

    pub(crate) fn validate_raw_editor(&mut self) {
        let category = self.category.clone();
        self.raw_editor.validate_with_schema(|content| {
            try_parse_category(&category, content).unwrap_or(Ok(()))
        });
        if self.raw_editor.error.is_none() {
            let content = self.raw_editor.to_string_content();
            if let Err(err) = self.validate_toml(&content) {
                self.raw_editor.error = Some(raw_editor::RawEditorError {
                    line: 0,
                    col: 0,
                    message: err,
                    is_syntax: false,
                });
                return;
            }
            // Validate semantic rules against a candidate registry containing the live buffer.
            let mut candidate = self.registry.clone();
            crate::screens::entities::insert_draft_into_registry(
                &mut candidate,
                &self.category,
                &self.template_id,
                &content,
            );
            let saved_registry = std::mem::replace(&mut self.registry, candidate);
            let sem_errors = self.validate_entity();
            self.registry = saved_registry;
            if let Some(err) = sem_errors
                .iter()
                .find(|e| !e.to_ascii_lowercase().starts_with("warning:"))
            {
                self.raw_editor.error = Some(raw_editor::RawEditorError {
                    line: 0,
                    col: 0,
                    message: err.clone(),
                    is_syntax: false,
                });
            }
        }
    }

    pub fn validate_toml(&self, toml_str: &str) -> Result<(), String> {
        match category_type_label(&self.category) {
            Some(label) => try_parse_category_versioned(&self.category, toml_str)
                .ok_or_else(|| format!("unknown category: {}", self.category))
                .and_then(|r| r.map_err(|e| format!("invalid {label}: {e}"))),
            None if matches!(self.category.as_str(), "motd" | "banner") => Ok(()),
            None => Err(format!("unknown category: {}", self.category)),
        }
    }

    /// Returns `(canonical_id, optional_display_name)` pairs for searchable content-pointer dropdowns.
    pub(super) fn get_dropdown_items(&self, field: &str) -> Option<Vec<(String, Option<String>)>> {
        let opts = self.get_dropdown_options(field)?;
        let clean = field.trim().trim_start_matches("  ");
        let last_seg = clean.rsplit('.').next().unwrap_or(clean);
        let base_seg = last_seg.split('[').next().unwrap_or(last_seg);

        let labeled: Vec<(String, Option<String>)> = opts
            .into_iter()
            .map(|id| {
                let name = match base_seg {
                    "giver_npc" | "turn_in_npc" | "mob" => {
                        self.registry.mobs.get(&id).map(|m| m.name.clone())
                    }
                    "depleted_template" | "key_template_id" | "key_id" | "item"
                    | "starting_items" => self.registry.items.get(&id).map(|i| i.name.clone()),
                    "cast" | "skill" | "skills" | "auto_skills" | "skill_pool" => {
                        self.registry.skills.get(&id).map(|s| s.name.clone())
                    }
                    "requires_quest" | "prerequisites" => {
                        self.registry.quests.get(&id).map(|q| q.name.clone())
                    }
                    "requires_faction" | "faction" | "aggro_factions" => {
                        self.registry.factions.get(&id).map(|f| f.name.clone())
                    }
                    "requires_race" | "race" | "allowed_races" | "aggro_race" => {
                        self.registry.races.get(&id).map(|r| r.name.clone())
                    }
                    "class" | "allowed_classes" => {
                        self.registry.classes.get(&id).map(|c| c.name.clone())
                    }
                    "area" => self.registry.areas.get(&id).map(|a| a.name.clone()),
                    "shop" => self.registry.shops.get(&id).map(|s| s.name.clone()),
                    "deity" => self.registry.deities.get(&id).map(|d| d.name.clone()),
                    "stance" => self.registry.stances.get(&id).map(|s| s.name.clone()),
                    "set" => self.registry.sets.get(&id).map(|s| s.name.clone()),
                    "racial_abilities" => self.registry.passives.get(&id).map(|p| p.name.clone()),
                    "wander_rooms" => self.registry.areas.iter().find_map(|(area_id, area)| {
                        area.rooms
                            .get(&id)
                            .map(|r| format!("{} ({area_id})", r.name))
                    }),
                    _ => None,
                };
                (id, name)
            })
            .collect();
        Some(labeled)
    }

    pub(super) fn get_dropdown_options(&self, field: &str) -> Option<Vec<String>> {
        let clean = field.trim().trim_start_matches("  ");
        let last_seg = clean.rsplit('.').next().unwrap_or(clean);
        let base_seg = last_seg.split('[').next().unwrap_or(last_seg);

        match base_seg {
            "item_type" | "buy_types" => Some(
                vec![
                    "weapon",
                    "armor",
                    "potion",
                    "scroll",
                    "food",
                    "drink",
                    "container",
                    "key",
                    "quest",
                    "misc",
                    "treasure",
                    "light",
                    "wand",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
            ),
            "rarity" => Some(
                vec![
                    "common",
                    "uncommon",
                    "rare",
                    "epic",
                    "legendary",
                    "artifact",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
            ),
            "skill_type" => Some(
                oxide_core::components::skills::SkillType::all()
                    .iter()
                    .map(|s| s.as_str().to_string())
                    .collect(),
            ),
            "quality" => Some(
                vec!["poor", "standard", "fine", "masterwork"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
            ),
            "ai_mode" => Some(
                vec!["idle", "wander", "patrol", "aggro"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
            ),
            "size" => Some(
                vec!["tiny", "small", "medium", "large", "huge", "giant"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
            ),
            "slot" => Some(
                oxide_core::components::item::EquipmentSlot::all()
                    .iter()
                    .map(|s| s.as_str().to_string())
                    .collect(),
            ),
            "damage_type" => Some(
                oxide_core::components::combat::DamageType::all()
                    .iter()
                    .map(|d| d.as_str().to_string())
                    .collect(),
            ),
            "range" => Some(
                oxide_core::components::item::WeaponRange::all()
                    .iter()
                    .map(|r| r.as_str().to_string())
                    .collect(),
            ),
            "hands" => Some(
                oxide_core::components::item::WeaponHands::all()
                    .iter()
                    .map(|h| h.as_str().to_string())
                    .collect(),
            ),
            "consumable_kind" => Some(
                oxide_core::components::item::ConsumableKind::all()
                    .iter()
                    .map(|k| k.as_str().to_string())
                    .collect(),
            ),
            "kind"
                if clean == "consumable.kind"
                    || (self.category == "items" && clean.ends_with("consumable.kind")) =>
            {
                Some(
                    oxide_core::components::item::ConsumableKind::all()
                        .iter()
                        .map(|k| k.as_str().to_string())
                        .collect(),
                )
            }
            "trigger" => Some(vec![
                "on_spawn".to_string(),
                "on_tick".to_string(),
                "on_death".to_string(),
                "on_combat".to_string(),
                "on_interact".to_string(),
            ]),
            "event" => Some(vec![
                "ai".to_string(),
                "say".to_string(),
                "on_hit".to_string(),
                "on_equip".to_string(),
                "on_unequip".to_string(),
                "on_use".to_string(),
                "on_tick".to_string(),
                "on_kill".to_string(),
                "on_death".to_string(),
                "on_damage".to_string(),
                "on_spawn".to_string(),
            ]),
            "target" => Some(vec![
                "target".to_string(),
                "self".to_string(),
                "room".to_string(),
                "attacker".to_string(),
            ]),
            "stat" => Some(
                oxide_core::templates::VALID_STAT_NAMES
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
            ),
            "condition" => Some(vec![
                "none".to_string(),
                "equipped".to_string(),
                "held".to_string(),
            ]),
            "type"
                if self.category == "affixes" && (clean == "type" || clean.ends_with(".type")) =>
            {
                Some(vec!["prefix".to_string(), "suffix".to_string()])
            }
            "type"
                if self.category == "quests" && (clean == "type" || clean.ends_with(".type")) =>
            {
                Some(vec![
                    "Kill".to_string(),
                    "Gather".to_string(),
                    "Deliver".to_string(),
                    "Explore".to_string(),
                    "Talk".to_string(),
                ])
            }
            "quality_min" => Some(
                vec![
                    "common",
                    "uncommon",
                    "rare",
                    "epic",
                    "legendary",
                    "artifact",
                ]
                .into_iter()
                .map(String::from)
                .collect(),
            ),
            "friendly" | "banker" | "wander_area" | "aggro_players" | "aggro_mobs"
            | "is_locked" | "is_closed" | "is_opaque" | "is_drink_container" | "replenishable"
            | "allow_revive" | "allow_rest" | "allow_combat" | "indoors" | "pvp" | "unique"
            | "two_handed" | "stackable" | "decayable" | "default" | "unlimited" | "no_weather"
            | "repeatable" | "auto_complete" | "prestige" | "quality_scaling" | "must_train"
            | "use_while_fighting" | "use_while_sitting" | "door" | "closed" | "locked"
            | "hidden" => Some(vec!["true".to_string(), "false".to_string()]),
            "bab" => Some(
                vec!["full", "medium", "poor"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
            ),
            "fort_save" | "ref_save" | "will_save" => {
                Some(vec!["good", "poor"].into_iter().map(String::from).collect())
            }
            "alignment" | "requires_alignment" | "allowed_alignments" => Some(
                oxide_core::components::Alignment::ALL
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
            ),
            "weather_zone" => self.registry.weather.as_ref().map(|w| {
                let mut opts: Vec<String> = w.zones.keys().cloned().collect();
                opts.sort();
                opts
            }),
            "racial_abilities" => {
                let mut opts: Vec<String> = self.registry.passives.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "shop" => {
                let mut opts: Vec<String> = self.registry.shops.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "giver_npc" | "turn_in_npc" => {
                let mut opts: Vec<String> = self.registry.mobs.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "depleted_template" | "key_template_id" | "key_id" => {
                let mut opts: Vec<String> = self.registry.items.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "cast" => {
                let mut opts: Vec<String> = self.registry.skills.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "requires_race" => {
                let mut opts: Vec<String> = self.registry.races.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "requires_quest" => {
                let mut opts: Vec<String> = self.registry.quests.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "requires_faction" => {
                let mut opts: Vec<String> = self.registry.factions.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "race" | "allowed_races" | "aggro_race" => {
                let mut opts: Vec<String> = self.registry.races.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "wander_rooms" => {
                let mut opts: Vec<String> = self
                    .registry
                    .areas
                    .values()
                    .flat_map(|a| a.rooms.keys().cloned())
                    .collect();
                opts.sort();
                opts.dedup();
                Some(opts)
            }
            "class" | "allowed_classes" => {
                let mut opts: Vec<String> = self.registry.classes.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "skill" | "skills" | "auto_skills" | "skill_pool" => {
                let mut opts: Vec<String> = self.registry.skills.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "prerequisites" => {
                let mut opts: Vec<String> = self.registry.quests.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "trainer_types" => Some(
                oxide_core::components::SkillType::all()
                    .iter()
                    .map(|s| s.as_str().to_string())
                    .collect(),
            ),
            "exclude_weather" => self.registry.weather.as_ref().map(|w| {
                let mut opts: Vec<String> = w.conditions.keys().cloned().collect();
                opts.sort();
                opts
            }),
            "faction" | "aggro_factions" => {
                let mut opts: Vec<String> = self.registry.factions.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "deity" => {
                let mut opts: Vec<String> = self.registry.deities.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "area" => {
                let mut opts: Vec<String> = self.registry.areas.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "stance" => {
                let mut opts: Vec<String> = self.registry.stances.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "set" => {
                let mut opts: Vec<String> = self.registry.sets.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "mob" => {
                let mut opts: Vec<String> = self.registry.mobs.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            "item" | "starting_items" => {
                let mut opts: Vec<String> = self.registry.items.keys().cloned().collect();
                opts.sort();
                Some(opts)
            }
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Parse category content as that category's template type.
///
/// Returns `None` for categories without a parseable template type
/// (`motd`, `banner`, unknown). Both the structured save path and the raw
/// editor share this mapping so their coverage cannot drift.
pub(super) fn try_parse_category(
    category: &str,
    content: &str,
) -> Option<Result<(), toml::de::Error>> {
    let parsed: Result<(), toml::de::Error> = match category {
        "items" => toml::from_str::<oxide_core::templates::ItemTemplate>(content).map(|_| ()),
        "mobs" => toml::from_str::<oxide_core::templates::MobTemplate>(content).map(|_| ()),
        "races" => toml::from_str::<oxide_core::templates::RaceTemplate>(content).map(|_| ()),
        "classes" => toml::from_str::<oxide_core::templates::ClassTemplate>(content).map(|_| ()),
        "skills" => toml::from_str::<oxide_core::SkillDef>(content).map(|_| ()),
        "stances" => toml::from_str::<oxide_core::templates::StanceDef>(content).map(|_| ()),
        "sets" => toml::from_str::<oxide_core::templates::SetDef>(content).map(|_| ()),
        "affixes" => toml::from_str::<oxide_core::templates::AffixDef>(content).map(|_| ()),
        "passives" => toml::from_str::<oxide_core::templates::PassiveDef>(content).map(|_| ()),
        "quests" => toml::from_str::<oxide_core::templates::QuestDef>(content).map(|_| ()),
        "recipes" => toml::from_str::<oxide_core::templates::RecipeDef>(content).map(|_| ()),
        "factions" => toml::from_str::<oxide_core::templates::FactionDef>(content).map(|_| ()),
        "areas" => toml::from_str::<oxide_core::templates::AreaTemplate>(content).map(|_| ()),
        "rooms" => toml::from_str::<oxide_core::templates::RoomTemplate>(content).map(|_| ()),
        "shops" => toml::from_str::<oxide_core::templates::ShopTemplate>(content).map(|_| ()),
        "deities" => toml::from_str::<oxide_core::templates::DeityTemplate>(content).map(|_| ()),
        "socials" => toml::from_str::<
            std::collections::HashMap<String, oxide_core::templates::SocialDef>,
        >(content)
        .map(|_| ()),
        "rules" => toml::from_str::<oxide_core::GameRules>(content).and_then(|r| {
            let errs = r.validate();
            if errs.is_empty() {
                Ok(())
            } else {
                let msg = errs
                    .into_iter()
                    .map(|(k, m)| format!("{k}: {m}"))
                    .collect::<Vec<_>>()
                    .join("; ");
                Err(serde::de::Error::custom(msg))
            }
        }),
        "weather" => toml::from_str::<oxide_core::templates::WeatherConfig>(content).map(|_| ()),
        "reserved_names" => {
            toml::from_str::<oxide_core::templates::ReservedNamesConfig>(content).map(|_| ())
        }
        _ => return None,
    };
    Some(parsed)
}

/// Version-aware category validation for TOML strings.
pub(super) fn try_parse_category_versioned(
    category: &str,
    content: &str,
) -> Option<Result<(), String>> {
    use oxide_core::content_version::parse_versioned_toml;

    let parsed: Result<(), String> = match category {
        "items" => parse_versioned_toml::<oxide_core::templates::ItemTemplate>(category, content)
            .map(|_| ()),
        "mobs" => parse_versioned_toml::<oxide_core::templates::MobTemplate>(category, content)
            .map(|_| ()),
        "races" => parse_versioned_toml::<oxide_core::templates::RaceTemplate>(category, content)
            .map(|_| ()),
        "classes" => {
            parse_versioned_toml::<oxide_core::templates::ClassTemplate>(category, content)
                .map(|_| ())
        }
        "skills" => parse_versioned_toml::<oxide_core::SkillDef>(category, content).map(|_| ()),
        "stances" => {
            parse_versioned_toml::<oxide_core::templates::StanceDef>(category, content).map(|_| ())
        }
        "sets" => {
            parse_versioned_toml::<oxide_core::templates::SetDef>(category, content).map(|_| ())
        }
        "affixes" => {
            parse_versioned_toml::<oxide_core::templates::AffixDef>(category, content).map(|_| ())
        }
        "passives" => {
            parse_versioned_toml::<oxide_core::templates::PassiveDef>(category, content).map(|_| ())
        }
        "quests" => {
            parse_versioned_toml::<oxide_core::templates::QuestDef>(category, content).map(|_| ())
        }
        "recipes" => {
            parse_versioned_toml::<oxide_core::templates::RecipeDef>(category, content).map(|_| ())
        }
        "factions" => {
            parse_versioned_toml::<oxide_core::templates::FactionDef>(category, content).map(|_| ())
        }
        "areas" => parse_versioned_toml::<oxide_core::templates::AreaTemplate>(category, content)
            .map(|_| ()),
        "rooms" => parse_versioned_toml::<oxide_core::templates::RoomTemplate>(category, content)
            .map(|_| ()),
        "shops" => parse_versioned_toml::<oxide_core::templates::ShopTemplate>(category, content)
            .map(|_| ()),
        "deities" => {
            parse_versioned_toml::<oxide_core::templates::DeityTemplate>(category, content)
                .map(|_| ())
        }
        "socials" => parse_versioned_toml::<
            std::collections::HashMap<String, oxide_core::templates::SocialDef>,
        >(category, content)
        .map(|_| ()),
        "rules" => parse_versioned_toml::<oxide_core::GameRules>(category, content).and_then(|r| {
            let errs = r.validate();
            if errs.is_empty() {
                Ok(())
            } else {
                let msg = errs
                    .into_iter()
                    .map(|(k, m)| format!("{k}: {m}"))
                    .collect::<Vec<_>>()
                    .join("; ");
                Err(msg)
            }
        }),
        "weather" => {
            parse_versioned_toml::<oxide_core::templates::WeatherConfig>(category, content)
                .map(|_| ())
        }
        "reserved_names" => {
            parse_versioned_toml::<oxide_core::templates::ReservedNamesConfig>(category, content)
                .map(|_| ())
        }
        _ => return None,
    };
    Some(parsed)
}

/// Human label for a category's template type, used in validation messages.
pub(super) fn category_type_label(category: &str) -> Option<&'static str> {
    match category {
        "items" => Some("ItemTemplate"),
        "mobs" => Some("MobTemplate"),
        "races" => Some("RaceTemplate"),
        "classes" => Some("ClassTemplate"),
        "skills" => Some("SkillDef"),
        "stances" => Some("StanceDef"),
        "sets" => Some("SetDef"),
        "affixes" => Some("AffixDef"),
        "passives" => Some("PassiveDef"),
        "quests" => Some("QuestDef"),
        "recipes" => Some("RecipeDef"),
        "factions" => Some("FactionDef"),
        "areas" => Some("AreaTemplate"),
        "rooms" => Some("RoomTemplate"),
        "shops" => Some("ShopTemplate"),
        "deities" => Some("DeityTemplate"),
        "rules" => Some("GameRules"),
        "socials" => Some("socials.toml"),
        "weather" => Some("WeatherConfig"),
        "reserved_names" => Some("ReservedNamesConfig"),
        _ => None,
    }
}

pub(super) fn try_deserialize_and_update(
    category: &str,
    template_id: &str,
    content: &str,
    registry: &mut TemplateRegistry,
) -> Result<(), String> {
    use oxide_core::content_version::parse_versioned_toml;

    match category {
        "items" => {
            let val =
                parse_versioned_toml::<oxide_core::templates::ItemTemplate>(category, content)?;
            registry.items.insert(template_id.to_string(), val);
        }
        "mobs" => {
            let val =
                parse_versioned_toml::<oxide_core::templates::MobTemplate>(category, content)?;
            registry.mobs.insert(template_id.to_string(), val);
        }
        "races" => {
            let val =
                parse_versioned_toml::<oxide_core::templates::RaceTemplate>(category, content)?;
            registry.races.insert(template_id.to_string(), val);
        }
        "classes" => {
            let val =
                parse_versioned_toml::<oxide_core::templates::ClassTemplate>(category, content)?;
            registry.classes.insert(template_id.to_string(), val);
        }
        "skills" => {
            let val = parse_versioned_toml::<oxide_core::SkillDef>(category, content)?;
            registry.skills.insert(template_id.to_string(), val);
        }
        "stances" => {
            let val = parse_versioned_toml::<oxide_core::templates::StanceDef>(category, content)?;
            registry.stances.insert(template_id.to_string(), val);
        }
        "sets" => {
            let val = parse_versioned_toml::<oxide_core::templates::SetDef>(category, content)?;
            registry.sets.insert(template_id.to_string(), val);
        }
        "affixes" => {
            let val = parse_versioned_toml::<oxide_core::templates::AffixDef>(category, content)?;
            registry.affixes.insert(template_id.to_string(), val);
        }
        "passives" => {
            let val = parse_versioned_toml::<oxide_core::templates::PassiveDef>(category, content)?;
            registry.passives.insert(template_id.to_string(), val);
        }
        "quests" => {
            let val = parse_versioned_toml::<oxide_core::templates::QuestDef>(category, content)?;
            registry.quests.insert(template_id.to_string(), val);
        }
        "recipes" => {
            let val = parse_versioned_toml::<oxide_core::templates::RecipeDef>(category, content)?;
            registry.recipes.insert(template_id.to_string(), val);
        }
        "factions" => {
            let val = parse_versioned_toml::<oxide_core::templates::FactionDef>(category, content)?;
            registry.factions.insert(template_id.to_string(), val);
        }
        "areas" => {
            let mut val =
                parse_versioned_toml::<oxide_core::templates::AreaTemplate>(category, content)?;
            if let Some(existing) = registry.areas.get(template_id) {
                val.rooms = existing.rooms.clone();
            }
            registry.areas.insert(template_id.to_string(), val);
        }
        "rooms" => {
            let val =
                parse_versioned_toml::<oxide_core::templates::RoomTemplate>(category, content)?;
            let area_key = registry.areas.iter().find_map(|(aid, a)| {
                if a.rooms.contains_key(template_id) {
                    Some(aid.clone())
                } else {
                    None
                }
            });
            if let Some(ak) = area_key {
                if let Some(area) = registry.areas.get_mut(&ak) {
                    area.rooms.insert(template_id.to_string(), val);
                }
            } else if let Some(area) = registry.areas.get_mut(&val.area) {
                area.rooms.insert(template_id.to_string(), val);
            }
        }
        "shops" => {
            let val =
                parse_versioned_toml::<oxide_core::templates::ShopTemplate>(category, content)?;
            registry.shops.insert(template_id.to_string(), val);
        }
        "deities" => {
            let val =
                parse_versioned_toml::<oxide_core::templates::DeityTemplate>(category, content)?;
            registry.deities.insert(template_id.to_string(), val);
        }
        _ => return Err(format!("unsupported category for update: {category}")),
    }
    Ok(())
}

pub(super) fn template_exists_in_registry(
    registry: &TemplateRegistry,
    category: &str,
    id: &str,
) -> bool {
    match category {
        "rooms" => registry.areas.values().any(|a| a.rooms.contains_key(id)),
        "mobs" => registry.mobs.contains_key(id),
        "items" => registry.items.contains_key(id),
        "quests" => registry.quests.contains_key(id),
        "recipes" => registry.recipes.contains_key(id),
        "factions" => registry.factions.contains_key(id),
        "races" => registry.races.contains_key(id),
        "classes" => registry.classes.contains_key(id),
        "areas" => registry.areas.contains_key(id),
        "skills" => registry.skills.contains_key(id),
        "stances" => registry.stances.contains_key(id),
        "sets" => registry.sets.contains_key(id),
        "affixes" => registry.affixes.contains_key(id),
        "passives" => registry.passives.contains_key(id),
        "shops" => registry.shops.contains_key(id),
        "deities" => registry.deities.contains_key(id),
        _ => false,
    }
}
