//! Entity template CRUD handlers (mobs, items, quests, ...).
//!
//! `list_*`/`create_*`/`delete_*` are thinned onto the generic helpers in `crate::crud`
//! while preserving the exact output strings; `get_*` bodies are verbatim moves.

use std::collections::HashMap;

use oxide_core::templates::{
    AffixDef, ClassTemplate, FactionDef, HealthBounds, ItemTemplate, LootTable, MobTemplate,
    PassiveDef, QuestDef, QuestRewards, RaceAttributes, RaceTemplate, RecipeDef, SetDef, StanceDef,
};
use rmcp::handler::server::wrapper::Parameters;

use crate::context::HandlerContext;
use crate::params::*;

pub async fn list_mobs(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Mobs", |r| {
        r.mobs
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_mob(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.get_mob(&p.id) {
        Some(mob) => {
            let route = if mob.patrol_route.is_empty() {
                String::new()
            } else {
                format!("\npatrol_route: {:?}", mob.patrol_route)
            };
            let w_rooms = if mob.wander_rooms.is_empty() {
                String::new()
            } else {
                format!("\nwander_rooms: {:?}", mob.wander_rooms)
            };
            let w_area = if mob.wander_area {
                "\nwander_area: true".to_string()
            } else {
                String::new()
            };
            let mut out = format!(
                "id: {}\nname: {}\nlevel: {}\nhealth: {}/{}\ndescription: {}\narmor: {}\nxp_value: {}\nai: {}{}{}{}",
                p.id,
                mob.name,
                mob.level,
                mob.health.current,
                mob.health.max,
                mob.description,
                mob.armor,
                mob.xp_value,
                mob.ai_mode,
                route,
                w_rooms,
                w_area
            );
            if !mob.equipment.is_empty() {
                let eq_list: Vec<String> = mob
                    .equipment
                    .iter()
                    .map(|e| format!("{} ({})", e.template_id, e.slot))
                    .collect();
                out.push_str(&format!("\nequipment: {}", eq_list.join(", ")));
            }
            if !mob.factions.is_empty() {
                let fac_list: Vec<String> = mob
                    .factions
                    .iter()
                    .map(|f| format!("{} ({:+})", f.faction_id, f.standing))
                    .collect();
                out.push_str(&format!("\nfactions: {}", fac_list.join(", ")));
            }
            if !mob.aggro_factions.is_empty() {
                out.push_str(&format!(
                    "\naggro_factions: {}",
                    mob.aggro_factions.join(", ")
                ));
            }
            if let Some(threshold) = mob.faction_aggro_threshold {
                out.push_str(&format!("\nfaction_aggro_threshold: {threshold}"));
            }
            if mob.kill_impacts_faction {
                out.push_str(&format!(
                    "\nkill_impacts_faction: true (propagate: {})",
                    mob.kill_faction_propagate
                ));
                if !mob.kill_faction_impacts.is_empty() {
                    let imp_list: Vec<String> = mob
                        .kill_faction_impacts
                        .iter()
                        .map(|i| format!("{} ({:+})", i.faction_id, i.amount))
                        .collect();
                    out.push_str(&format!("\nkill_faction_impacts: {}", imp_list.join(", ")));
                }
            }
            if mob.friendly {
                out.push_str("\nfriendly: true");
            }
            if mob.banker {
                out.push_str("\nbanker: true");
            }
            if let Some(ref shop) = mob.shop {
                out.push_str(&format!("\nshop: {shop}"));
            }
            if let Some(ref ua) = mob.unarmed_attack {
                out.push_str(&format!(
                    "\nunarmed_attack: {} {}",
                    ua.damage, ua.damage_type
                ));
            }
            out
        }
        None => format!("Error: mob '{}' not found", p.id),
    }
}

pub async fn create_mob(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let mob = MobTemplate {
        id: p.id.clone(),
        name,
        description: String::new(),
        short_desc: String::new(),
        level: 1,
        attributes: RaceAttributes::default(),
        health: HealthBounds {
            current: 10,
            max: 10,
        },
        armor: 0,
        damage: None,
        damage_type: None,
        unarmed_attack: None,
        race: None,
        size: "medium".to_string(),
        equipment: Vec::new(),
        xp_value: 0,
        loot: LootTable::default(),
        ai_mode: "idle".to_string(),
        patrol_route: Vec::new(),
        wander_rooms: Vec::new(),
        wander_area: false,
        aggro_range: 0,
        aggro_players: false,
        aggro_mobs: false,
        aggro_race: Vec::new(),
        factions: Vec::new(),
        aggro_factions: Vec::new(),
        faction_aggro_threshold: None,
        kill_impacts_faction: false,
        kill_faction_propagate: true,
        kill_faction_impacts: Vec::new(),
        trainer_types: Vec::new(),
        languages: Vec::new(),
        shop: None,
        friendly: false,
        banker: false,
        skills: Vec::new(),
        scripts: Vec::new(),
        params: HashMap::new(),
    };
    crate::crud::create(ctx, &p.id, "mobs", "mob", mob).await
}

pub async fn delete_mob(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "mobs", "mob").await
}

pub async fn list_items(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Items", |r| {
        r.items
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_item(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.get_item(&p.id) {
        Some(item) => {
            let mut out = format!(
                "id: {}\nname: {}\ntype: {}\nrarity: {}\nquality: {}\nvalue: {}\nweight: {}",
                p.id, item.name, item.item_type, item.rarity, item.quality, item.value, item.weight
            );
            if let Some(ref eq) = item.equipment {
                out.push_str(&format!("\nslot: {}", eq.slot));
            }
            if let Some(ref w) = item.weapon {
                out.push_str(&format!(
                    "\nweapon: {} {} (speed {:.2}s, range {}, hands {})",
                    w.damage.as_str(),
                    w.damage_type,
                    w.speed,
                    w.range,
                    w.hands
                ));
            }
            if let Some(ref a) = item.armor {
                out.push_str(&format!("\narmor: base {} bonus {}", a.base, a.bonus));
            }
            out.push_str(&format!("\ndescription: {}", item.description));
            out
        }
        None => format!("Error: item '{}' not found", p.id),
    }
}

pub async fn create_item(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let item = ItemTemplate {
        id: p.id.clone(),
        name,
        description: String::new(),
        item_type: "misc".to_string(),
        subtype: String::new(),
        rarity: "common".to_string(),
        quality: "standard".to_string(),
        level_requirement: 1,
        weight: 1.0,
        value: 0,
        flags: Vec::new(),
        allowed_classes: Vec::new(),
        allowed_races: Vec::new(),
        allowed_alignments: Vec::new(),
        requires_skill: None,
        weapon: None,
        equipment: None,
        set: None,
        triggers: Vec::new(),
        params: HashMap::new(),
        ..Default::default()
    };
    crate::crud::create(ctx, &p.id, "items", "item", item).await
}

pub async fn delete_item(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "items", "item").await
}

pub async fn list_quests(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Quests", |r| {
        r.quests
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_quest(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.quests.get(&p.id) {
        Some(q) => {
            let objectives: Vec<String> = q.objectives.iter().map(|o| format!("{:?}", o)).collect();
            let rewards_items: Vec<String> = q
                .rewards
                .items
                .iter()
                .map(|r| format!("{} x{}", r.item_template_id, r.count))
                .collect();
            let rewards_faction: Vec<String> = q
                .rewards
                .faction
                .iter()
                .map(|r| format!("{} {:+}", r.faction_id, r.amount))
                .collect();
            format!(
                "id: {}\nname: {}\ndescription: {}\nlevel_requirement: {}\nrepeatable: {}\nauto_complete: {}\ngiver_npc: {}\nturn_in_npc: {}\nprerequisites: {:?}\nobjectives: [{}]\nrewards: xp={}, gold={}, items=[{}], faction=[{}]",
                p.id,
                q.name,
                q.description,
                q.level_requirement,
                q.repeatable,
                q.auto_complete,
                q.giver_npc.as_deref().unwrap_or("none"),
                q.turn_in_npc.as_deref().unwrap_or("none"),
                q.prerequisites,
                objectives.join(", "),
                q.rewards.xp,
                q.rewards.gold,
                rewards_items.join(", "),
                rewards_faction.join(", "),
            )
        }
        None => format!("Error: quest '{}' not found", p.id),
    }
}

pub async fn create_quest(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let quest = QuestDef {
        id: p.id.clone(),
        name,
        description: String::new(),
        level_requirement: 1,
        repeatable: false,
        auto_complete: false,
        giver_npc: None,
        turn_in_npc: None,
        prerequisites: Vec::new(),
        objectives: Vec::new(),
        rewards: QuestRewards {
            xp: 0,
            gold: 0,
            items: Vec::new(),
            faction: Vec::new(),
        },
        scripts: None,
        params: HashMap::new(),
    };
    crate::crud::create(ctx, &p.id, "quests", "quest", quest).await
}

pub async fn delete_quest(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "quests", "quest").await
}

pub async fn list_factions(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Factions", |r| {
        r.factions
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_faction(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.factions.get(&p.id) {
        Some(f) => {
            let ranks: Vec<String> = f
                .ranks
                .iter()
                .map(|r| format!("{} (threshold: {})", r.name, r.threshold))
                .collect();
            format!(
                "id: {}\nname: {}\ndescription: {}\nstarting_standing: {}\nmin_standing: {}\nmax_standing: {}\naggro_below: {}\nranks: [{}]\nrelationships: {:?}",
                p.id,
                f.name,
                f.description,
                f.starting_standing,
                f.min_standing,
                f.max_standing,
                f.aggro_below,
                ranks.join(", "),
                f.relationships,
            )
        }
        None => format!("Error: faction '{}' not found", p.id),
    }
}

pub async fn create_faction(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let faction = FactionDef {
        id: p.id.clone(),
        name,
        description: String::new(),
        starting_standing: 0,
        min_standing: -10000,
        max_standing: 10000,
        ranks: Vec::new(),
        relationships: HashMap::new(),
        aggro_below: -500,
    };
    crate::crud::create(ctx, &p.id, "factions", "faction", faction).await
}

pub async fn delete_faction(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "factions", "faction").await
}

pub async fn list_recipes(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Recipes", |r| {
        r.recipes
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_recipe(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.recipes.get(&p.id) {
        Some(r) => {
            let materials: Vec<String> = r
                .materials
                .iter()
                .map(|m| format!("{} x{}", m.template_id, m.quantity))
                .collect();
            let skill_req = r
                .skill_requirement
                .as_ref()
                .map(|s| format!("{} rank {}", s.id, s.rank))
                .unwrap_or_else(|| "none".to_string());
            format!(
                "id: {}\nname: {}\ndescription: {}\nstation: {}\nskill_requirement: {}\ndifficulty: {}\nmaterials: [{}]\nresult: {} x{}\nsuccess_chance: {}\nquality_scaling: {}",
                p.id,
                r.name,
                r.description,
                r.station.as_deref().unwrap_or("none"),
                skill_req,
                r.difficulty,
                materials.join(", "),
                r.result.template_id,
                r.result.quantity,
                r.success_chance,
                r.quality_scaling,
            )
        }
        None => format!("Error: recipe '{}' not found", p.id),
    }
}

pub async fn create_recipe(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let recipe = RecipeDef {
        id: p.id.clone(),
        name,
        description: String::new(),
        station: None,
        skill_requirement: None,
        difficulty: 1,
        materials: Vec::new(),
        result: oxide_core::templates::RecipeResult {
            template_id: String::new(),
            quantity: 1,
        },
        success_chance: 95,
        quality_scaling: false,
        script: None,
    };
    crate::crud::create(ctx, &p.id, "recipes", "recipe", recipe).await
}

pub async fn delete_recipe(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "recipes", "recipe").await
}

pub async fn list_shops(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Shops", |r| {
        r.shops
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_shop(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.shops.get(&p.id) {
        Some(s) => {
            let inv: Vec<String> = s
                .inventory
                .iter()
                .map(|e| {
                    format!(
                        "{} ({}-{}, price: {})",
                        e.item, e.count.min, e.count.max, e.price
                    )
                })
                .collect();
            let price_mods: Vec<String> = s
                .price_mods
                .iter()
                .map(|(k, v)| format!("{k}: {v}x"))
                .collect();
            let params: Vec<String> = s.params.iter().map(|(k, v)| format!("{k}: {v}")).collect();
            format!(
                "id: {}\nname: {}\nbuy_rate: {}\nsell_rate: {}\nrestock_secs: {}\nbuy_types: [{}]\nprice_mods: [{}]\nparams: [{}]\ninventory: [{}]",
                p.id,
                s.name,
                s.buy_rate,
                s.sell_rate,
                s.restock_secs,
                s.buy_types.join(", "),
                price_mods.join(", "),
                params.join(", "),
                inv.join(", "),
            )
        }
        None => format!("Error: shop '{}' not found", p.id),
    }
}

pub async fn create_shop(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let shop = oxide_core::templates::ShopTemplate {
        id: p.id.clone(),
        name,
        buy_rate: 0.5,
        sell_rate: 1.0,
        restock_secs: 3600,
        inventory: Vec::new(),
        buy_types: Vec::new(),
        price_mods: HashMap::new(),
        params: HashMap::new(),
    };
    crate::crud::create(ctx, &p.id, "shops", "shop", shop).await
}

pub async fn delete_shop(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "shops", "shop").await
}

pub async fn list_deities(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Deities", |r| {
        r.deities
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_deity(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.deities.get(&p.id) {
        Some(d) => {
            let prayer = d
                .prayer_effect
                .as_ref()
                .map(|pe| {
                    format!(
                        "buff={}, duration={}s, cooldown={}s, restore_hp={:.0}%+{}/mana={:.0}%+{}/stamina={:.0}%+{}, {}",
                        pe.buff_id,
                        pe.duration_secs,
                        pe.cooldown_secs,
                        pe.restore_hp_percent * 100.0,
                        pe.restore_hp_flat,
                        pe.restore_mana_percent * 100.0,
                        pe.restore_mana_flat,
                        pe.restore_stamina_percent * 100.0,
                        pe.restore_stamina_flat,
                        pe.description
                    )
                })
                .unwrap_or_else(|| "none".to_string());
            format!(
                "id: {}\nname: {}\ndescription: {}\nalignment: {}\nsymbol: {}\nfavored_weapon: {}\ntenets: {:?}\ndomains: {:?}\nallowed_races: {:?}\nallowed_classes: {:?}\nallowed_alignments: {:?}\nprayer_effect: {}",
                p.id,
                d.name,
                d.description,
                d.alignment.as_deref().unwrap_or("any"),
                d.symbol,
                d.favored_weapon.as_deref().unwrap_or("none"),
                d.tenets,
                d.domains,
                d.allowed_races,
                d.allowed_classes,
                d.allowed_alignments,
                prayer,
            )
        }
        None => format!("Error: deity '{}' not found", p.id),
    }
}

pub async fn create_deity(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let deity = oxide_core::templates::DeityTemplate {
        id: p.id.clone(),
        name,
        description: String::new(),
        alignment: None,
        symbol: String::new(),
        favored_weapon: None,
        tenets: Vec::new(),
        domains: Vec::new(),
        allowed_races: Vec::new(),
        allowed_classes: Vec::new(),
        allowed_alignments: Vec::new(),
        prayer_effect: None,
        params: HashMap::new(),
    };
    crate::crud::create(ctx, &p.id, "deities", "deity", deity).await
}

pub async fn delete_deity(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "deities", "deity").await
}

pub async fn list_stances(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Stances", |r| {
        r.stances
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_stance(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.stances.get(&p.id) {
        Some(s) => format!(
            "id: {}\nname: {}\nac_bonus: {}\nattack_penalty: {}\ndamage_bonus: {}\nac_penalty: {}\nmin_level: {}",
            p.id, s.name, s.ac_bonus, s.attack_penalty, s.damage_bonus, s.ac_penalty, s.min_level,
        ),
        None => format!("Error: stance '{}' not found", p.id),
    }
}

pub async fn create_stance(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let stance = StanceDef {
        id: p.id.clone(),
        name,
        ac_bonus: 0,
        attack_penalty: 0,
        damage_bonus: 0,
        ac_penalty: 0,
        min_level: 1,
        params: HashMap::new(),
    };
    crate::crud::create(ctx, &p.id, "stances", "stance", stance).await
}

pub async fn delete_stance(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "stances", "stance").await
}

pub async fn list_sets(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Sets", |r| {
        r.sets
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_set(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.sets.get(&p.id) {
        Some(s) => {
            let bonuses: Vec<String> = s
                .bonuses
                .iter()
                .map(|b| {
                    let effects: Vec<String> = b
                        .effects
                        .iter()
                        .map(|e| {
                            format!(
                                "{} {} {:?}",
                                e.effect_type,
                                e.stat.as_deref().unwrap_or(""),
                                e.amount
                            )
                        })
                        .collect();
                    format!("min_pieces={}: [{}]", b.min_pieces, effects.join(", "))
                })
                .collect();
            format!(
                "id: {}\nname: {}\nbonuses: [{}]",
                p.id,
                s.name,
                bonuses.join("; "),
            )
        }
        None => format!("Error: set '{}' not found", p.id),
    }
}

pub async fn create_set(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let set = SetDef {
        id: p.id.clone(),
        name,
        bonuses: Vec::new(),
        params: HashMap::new(),
    };
    crate::crud::create(ctx, &p.id, "sets", "set", set).await
}

pub async fn delete_set(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "sets", "set").await
}

pub async fn list_affixes(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Affixes", |r| {
        r.affixes
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_affix(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.affixes.get(&p.id) {
        Some(a) => format!(
            "id: {}\nname: {}\ndescription: {}\ntype: {}\nelement: {}\namount: {}\nstat: {}\nquality_min: {}\nslot: {:?}\nweight: {}",
            p.id,
            a.name,
            a.description,
            a.affix_type,
            a.element.as_deref().unwrap_or("none"),
            a.amount.as_deref().unwrap_or("none"),
            a.stat.as_deref().unwrap_or("none"),
            a.quality_min,
            a.slot,
            a.weight,
        ),
        None => format!("Error: affix '{}' not found", p.id),
    }
}

pub async fn create_affix(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let affix = AffixDef {
        id: p.id.clone(),
        name,
        description: String::new(),
        affix_type: "prefix".to_string(),
        element: None,
        amount: None,
        stat: None,
        quality_min: "common".to_string(),
        slot: Vec::new(),
        weight: 1,
        params: HashMap::new(),
    };
    crate::crud::create(ctx, &p.id, "affixes", "affix", affix).await
}

pub async fn delete_affix(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "affixes", "affix").await
}

pub async fn list_passives(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Passives", |r| {
        r.passives
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_passive(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.passives.get(&p.id) {
        Some(pas) => {
            let effects: Vec<String> = pas
                .effects
                .iter()
                .map(|e| format!("{} {} {:?}", e.effect_type, e.target, e.amount))
                .collect();
            format!(
                "id: {}\nname: {}\ndescription: {}\neffects: [{}]",
                p.id,
                pas.name,
                pas.description,
                effects.join(", "),
            )
        }
        None => format!("Error: passive '{}' not found", p.id),
    }
}

pub async fn create_passive(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let passive = PassiveDef {
        id: p.id.clone(),
        name,
        description: String::new(),
        effects: Vec::new(),
        params: HashMap::new(),
    };
    crate::crud::create(ctx, &p.id, "passives", "passive", passive).await
}

pub async fn delete_passive(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "passives", "passive").await
}

pub async fn list_skills(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Skills", |r| {
        r.skills
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_skill(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.skills.get(&p.id) {
        Some(s) => format!(
            "id: {}\nname: {}\ndescription: {}\nskill_type: {:?}\nis_spell: {}\nmax_rank: {}\nlevel_requirement: {}\ncooldown_secs: {}\ncast_time_ms: {}\ntargeting: {:?}\ncost: {:?}\nallowed_classes: {:?}\nallowed_races: {:?}\nrequires_skill: {}\nmust_train: {}\nclass_levels: {:?}\nclass_costs: {:?}",
            p.id,
            s.name,
            s.description,
            s.skill_type,
            s.is_spell,
            s.max_rank,
            s.level_requirement,
            s.cooldown_secs,
            s.cast_time_ms,
            s.targeting,
            s.cost,
            s.allowed_classes,
            s.allowed_races,
            s.requires_skill.as_deref().unwrap_or("none"),
            s.must_train,
            s.class_levels,
            s.class_costs,
        ),
        None => format!("Error: skill '{}' not found", p.id),
    }
}

pub async fn create_skill(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let skill = oxide_core::SkillDef::new(
        p.id.clone(),
        name,
        String::new(),
        oxide_core::SkillType::Combat,
    );
    crate::crud::create(ctx, &p.id, "skills", "skill", skill).await
}

pub async fn delete_skill(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "skills", "skill").await
}

pub async fn list_skill_groups(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Skill Groups", |r| {
        r.skill_groups
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_skill_group(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.skill_groups.get(&p.id) {
        Some(g) => {
            let mut out = format!(
                "id: {}\nname: {}\nkind: {:?}\ndescription: {}\nclass_costs: {:?}\nentries:",
                p.id, g.name, g.kind, g.description, g.class_costs
            );
            for e in &g.entries {
                out.push_str(&format!(
                    "\n  - {} (level {}, starting_rank {}, class_levels {:?})",
                    e.skill_id, e.level, e.starting_rank, e.class_levels
                ));
            }
            out
        }
        None => format!("Error: skill group '{}' not found", p.id),
    }
}

pub async fn create_skill_group(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let group = oxide_core::templates::SkillGroupDef::new(
        p.id.clone(),
        name,
        oxide_core::templates::SkillGroupKind::SkillGroup,
    );
    crate::crud::create(ctx, &p.id, "skill_groups", "skill_group", group).await
}

pub async fn delete_skill_group(
    ctx: &HandlerContext<'_>,
    params: Parameters<DeleteIdParam>,
) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "skill_groups", "skill_group").await
}

pub async fn list_races(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Races", |r| {
        r.races
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_race(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.races.get(&p.id) {
        Some(r) => {
            let b = &r.appearance_bounds;
            let mut out = format!(
                "id: {}\nname: {}\ndescription: {}\nattributes: STR={} DEX={} INT={} WIS={} CON={} CHA={}\nallowed_classes: {:?}\nallowed_alignments: {:?}\nracial_abilities: {:?}\nage_min: {}\nage_default: {}\nage_max: {}\nappearance_bounds:\n  height: {}..={} (default {})\n  weight: {}..={} (default {})\n  allowed_builds: {:?} (default {})\n  allowed_hair_styles: {:?} (default {})\n  allowed_hair_colors: {:?} (default {})\n  allowed_eye_colors: {:?} (default {})\n  allowed_skin_tones: {:?} (default {})",
                p.id,
                r.name,
                r.description,
                r.attributes.strength,
                r.attributes.dexterity,
                r.attributes.intelligence,
                r.attributes.wisdom,
                r.attributes.constitution,
                r.attributes.charisma,
                r.allowed_classes,
                r.allowed_alignments,
                r.racial_abilities,
                r.effective_age_min(),
                r.age_default,
                r.age_max,
                b.height_min,
                b.height_max,
                b.effective_height_default(),
                b.weight_min,
                b.weight_max,
                b.effective_weight_default(),
                b.allowed_builds,
                b.effective_build_default(),
                b.allowed_hair_styles,
                b.effective_hair_style_default(),
                b.allowed_hair_colors,
                b.effective_hair_color_default(),
                b.allowed_eye_colors,
                b.effective_eye_color_default(),
                b.allowed_skin_tones,
                b.effective_skin_tone_default(),
            );
            if let Some(ref ua) = r.unarmed_attack {
                out.push_str(&format!(
                    "\nunarmed_attack: {} {}",
                    ua.damage, ua.damage_type
                ));
            }
            out
        }
        None => format!("Error: race '{}' not found", p.id),
    }
}

pub async fn create_race(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let race = RaceTemplate {
        id: p.id.clone(),
        name,
        description: String::new(),
        attributes: RaceAttributes::default(),
        allowed_classes: Vec::new(),
        allowed_alignments: Vec::new(),
        racial_abilities: Vec::new(),
        allowed_genders: HashMap::new(),
        appearance_bounds: oxide_core::templates::AppearanceBounds::default(),
        age_min: None,
        age_default: 20,
        age_max: 100,
        xp_multiplier: 1.0,
        unarmed_attack: None,
        params: HashMap::new(),
    };
    crate::crud::create(ctx, &p.id, "races", "race", race).await
}

pub async fn delete_race(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "races", "race").await
}

pub async fn list_classes(ctx: &HandlerContext<'_>) -> String {
    crate::crud::list(ctx, "Classes", |r| {
        r.classes
            .iter()
            .map(|(k, v)| (k.clone(), v.name.clone()))
            .collect()
    })
    .await
}

pub async fn get_class(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.classes.get(&p.id) {
        Some(c) => format!(
            "id: {}\nname: {}\ndescription: {}\nprestige: {}\nhit_die: {}\nbab: {}\nfort_save: {}\nref_save: {}\nwill_save: {}\nallowed_races: {:?}\nallowed_alignments: {:?}\nauto_skills: {:?}\nstarting_skill_slots: {}\ndeity_policy: {:?}\nbase_groups: {:?}\ndefault_groups: {:?}\nallowed_groups: {:?}\ndefault_skills: {:?}\ncreation_points: {}",
            p.id,
            c.name,
            c.description,
            c.prestige,
            c.hit_die,
            c.bab,
            c.fort_save,
            c.ref_save,
            c.will_save,
            c.allowed_races,
            c.allowed_alignments,
            c.auto_skills,
            c.starting_skill_slots,
            c.deity_policy,
            c.base_groups,
            c.default_groups,
            c.allowed_groups,
            c.default_skills,
            c.creation_points,
        ),
        None => format!("Error: class '{}' not found", p.id),
    }
}

pub async fn create_class(
    ctx: &HandlerContext<'_>,
    params: Parameters<CreateEntityParams>,
) -> String {
    let p = params.0;
    let name = p.name.unwrap_or_else(|| p.id.clone());
    let class = ClassTemplate {
        id: p.id.clone(),
        name,
        description: String::new(),
        prestige: false,
        prestige_gate: None,
        hit_die: 8,
        attribute_mods: oxide_core::templates::ClassAttributeMods::default(),
        bab: "poor".to_string(),
        fort_save: "poor".to_string(),
        ref_save: "poor".to_string(),
        will_save: "poor".to_string(),
        allowed_races: Vec::new(),
        allowed_alignments: Vec::new(),
        auto_skills: Vec::new(),
        params: HashMap::new(),
        skill_pool: Vec::new(),
        starting_skill_slots: 3,
        starting_items: Vec::new(),
        starting_gold: oxide_core::templates::WalletAmount::default(),
        deity_policy: oxide_core::templates::DeityPolicy::Any,
        base_groups: Vec::new(),
        default_groups: Vec::new(),
        allowed_groups: Vec::new(),
        default_skills: Vec::new(),
        creation_points: 40,
        hp_gain_min: None,
        hp_gain_max: None,
        mana_gain_min: None,
        mana_gain_max: None,
        stamina_gain_min: None,
        stamina_gain_max: None,
        starting_hp: None,
        starting_mana: None,
        starting_stamina: None,
    };
    crate::crud::create(ctx, &p.id, "classes", "class", class).await
}

pub async fn delete_class(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    crate::crud::delete(ctx, &p.id, p.confirm, "classes", "class").await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_skill_group_crud_round_trip() {
        let dir = std::env::temp_dir().join(format!(
            "oxide_mcp_skill_group_test_{}_{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let ctx = HandlerContext::new(&dir);

        let created = create_skill_group(
            &ctx,
            Parameters(CreateEntityParams {
                id: "combat".into(),
                name: Some("Combat".into()),
            }),
        )
        .await;
        assert_eq!(created, "Created skill_group 'combat'");

        let listed = list_skill_groups(&ctx).await;
        assert!(listed.contains("combat: Combat"));

        let got = get_skill_group(
            &ctx,
            Parameters(IdParam {
                id: "combat".into(),
            }),
        )
        .await;
        assert!(got.contains("id: combat"));
        assert!(got.contains("name: Combat"));

        let deleted = delete_skill_group(
            &ctx,
            Parameters(DeleteIdParam {
                id: "combat".into(),
                confirm: true,
            }),
        )
        .await;
        assert_eq!(deleted, "Deleted skill_group 'combat'");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
