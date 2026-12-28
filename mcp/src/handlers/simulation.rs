//! Gameplay simulation handler implementations.

use rmcp::handler::server::wrapper::Parameters;

use crate::context::HandlerContext;
use crate::params::*;
use crate::simulator;

pub async fn simulate_loot(
    ctx: &HandlerContext<'_>,
    params: Parameters<SimulateLootParams>,
) -> String {
    if ctx.has_creds() {
        return ctx.call_simulate("loot", &params.0).await;
    }
    let p = params.0;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match simulator::simulate_loot(
        &registry,
        &p.mob_id,
        p.iterations,
        p.detailed.unwrap_or(false),
    ) {
        Ok(result) => result,
        Err(e) => format!("Error simulating loot: {e}"),
    }
}

pub async fn simulate_combat(
    ctx: &HandlerContext<'_>,
    params: Parameters<SimulateCombatParams>,
) -> String {
    if ctx.has_creds() {
        return ctx.call_simulate("combat", &params.0).await;
    }
    let p = params.0;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    let core_params = simulator::SimulateCombatParams {
        attacker_template: p.attacker_template,
        attacker_weapon: p.attacker_weapon,
        attacker_level: p.attacker_level,
        defender_template: p.defender_template,
        defender_level: p.defender_level,
        defender_ac_override: p.defender_ac_override,
        rounds: p.rounds,
    };
    match simulator::simulate_combat(&registry, &core_params) {
        Ok(result) => result,
        Err(e) => format!("Error simulating combat: {e}"),
    }
}

pub async fn simulate_progression(
    ctx: &HandlerContext<'_>,
    params: Parameters<SimulateProgressionParams>,
) -> String {
    if ctx.has_creds() {
        return ctx.call_simulate("progression", &params.0).await;
    }
    let p = params.0;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match simulator::simulate_progression(
        &registry,
        &p.race_id,
        &p.class_id,
        p.start_level,
        p.end_level,
    ) {
        Ok(result) => result,
        Err(e) => format!("Error simulating progression: {e}"),
    }
}

pub async fn simulate_gear_loadout(
    ctx: &HandlerContext<'_>,
    params: Parameters<SimulateGearLoadoutParams>,
) -> String {
    if ctx.has_creds() {
        return ctx.call_simulate("gear_loadout", &params.0).await;
    }
    let p = params.0;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match simulator::simulate_gear_loadout(
        &registry,
        &p.race_id,
        &p.class_id,
        p.level,
        &p.equipped_items,
    ) {
        Ok(result) => result,
        Err(e) => format!("Error simulating gear loadout: {e}"),
    }
}

pub async fn simulate_ai_wander(
    ctx: &HandlerContext<'_>,
    params: Parameters<SimulateAiWanderParams>,
) -> String {
    if ctx.has_creds() {
        return ctx.call_simulate("ai_wander", &params.0).await;
    }
    let p = params.0;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match simulator::simulate_ai_wander(&registry, &p.mob_id, &p.start_room_str, p.ticks) {
        Ok(result) => result,
        Err(e) => format!("Error simulating AI wander: {e}"),
    }
}

pub async fn simulate_shop_transaction(
    ctx: &HandlerContext<'_>,
    params: Parameters<SimulateShopTransactionParams>,
) -> String {
    if ctx.has_creds() {
        return ctx.call_simulate("shop_transaction", &params.0).await;
    }
    let p = params.0;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match simulator::simulate_shop_transaction(&registry, &p.shop_id, &p.item_id) {
        Ok(result) => result,
        Err(e) => format!("Error simulating shop transaction: {e}"),
    }
}

pub async fn validate_content_dag(ctx: &HandlerContext<'_>) -> String {
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match simulator::validate_content_dag(&registry) {
        Ok(result) => result,
        Err(e) => format!("Error validating content DAG: {e}"),
    }
}

pub async fn simulate_crafting(
    ctx: &HandlerContext<'_>,
    params: Parameters<SimulateCraftingParams>,
) -> String {
    if ctx.has_creds() {
        return ctx.call_simulate("crafting", &params.0).await;
    }
    let p = params.0;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };

    let mut player_level = p.player_level.unwrap_or(1);
    let mut dexterity = p.dexterity.unwrap_or(10);
    let mut intelligence = p.intelligence.unwrap_or(10);
    let mut skill_rank = p.skill_rank.unwrap_or(0);
    let mut loaded_msg = String::new();

    if let Some(ref name) = p.player_name {
        match ctx.fetch_player_state(name).await {
            Ok(player) => {
                player_level = player.level;
                dexterity = player.attributes.dexterity;
                intelligence = player.attributes.intelligence;
                if let Some(recipe) = registry.recipes.get(&p.recipe_id)
                    && let Some(ref req) = recipe.skill_requirement
                {
                    skill_rank = player.skills.get(&req.id).copied().unwrap_or(0);
                }
                loaded_msg = format!(
                    "*   **Simulation Actor**: Loaded from Database (`{}` - Level {} {})\n\n",
                    player.name, player.level, player.class_id
                );
            }
            Err(e) => return format!("Error loading player from database: {e}"),
        }
    }

    match simulator::simulate_crafting(
        &registry,
        &p.recipe_id,
        player_level,
        dexterity,
        intelligence,
        skill_rank,
        p.has_station.unwrap_or(true),
    ) {
        Ok(result) => {
            if !loaded_msg.is_empty() {
                format!("{}{}", loaded_msg, result)
            } else {
                result
            }
        }
        Err(e) => format!("Error simulating crafting: {e}"),
    }
}

pub async fn simulate_skill_use(
    ctx: &HandlerContext<'_>,
    params: Parameters<SimulateSkillUseParams>,
) -> String {
    if ctx.has_creds() {
        return ctx.call_simulate("skill_use", &params.0).await;
    }
    let p = params.0;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };

    let mut actor_level = p.actor_level.unwrap_or(1);
    let mut actor_class = p.actor_class.clone();
    let mut actor_race = p.actor_race.clone();
    let mut strength = p.strength;
    let mut dexterity = p.dexterity;
    let mut intelligence = p.intelligence;
    let mut wisdom = p.wisdom;
    let mut constitution = p.constitution;
    let mut charisma = p.charisma;
    let mut skill_rank = p.skill_rank;
    let mut loaded_msg = String::new();

    if let Some(ref name) = p.actor_name {
        match ctx.fetch_player_state(name).await {
            Ok(player) => {
                actor_level = player.level;
                actor_class = Some(player.class_id.clone());
                actor_race = Some(player.race_id);
                strength = Some(player.attributes.strength);
                dexterity = Some(player.attributes.dexterity);
                intelligence = Some(player.attributes.intelligence);
                wisdom = Some(player.attributes.wisdom);
                constitution = Some(player.attributes.constitution);
                charisma = Some(player.attributes.charisma);
                skill_rank = Some(player.skills.get(&p.skill_id).copied().unwrap_or(0));
                loaded_msg = format!(
                    "*   **Simulation Actor**: Loaded from Database (`{}` - Level {} {})\n\n",
                    player.name, player.level, player.class_id
                );
            }
            Err(e) => return format!("Error loading actor from database: {e}"),
        }
    }

    match simulator::simulate_skill_use(
        &registry,
        &simulator::SimulateSkillUseParams {
            skill_id: p.skill_id,
            actor_name: None,
            actor_level: Some(actor_level),
            actor_class,
            actor_race,
            strength,
            dexterity,
            intelligence,
            wisdom,
            constitution,
            charisma,
            skill_rank,
            target_level: p.target_level,
        },
    ) {
        Ok(result) => {
            if !loaded_msg.is_empty() {
                format!("{}{}", loaded_msg, result)
            } else {
                result
            }
        }
        Err(e) => format!("Error simulating skill use: {e}"),
    }
}

pub async fn simulate_prayer(
    ctx: &HandlerContext<'_>,
    params: Parameters<SimulatePrayerParams>,
) -> String {
    if ctx.has_creds() {
        return ctx.call_simulate("prayer", &params.0).await;
    }
    let p = params.0;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };

    let mut player_race = p.player_race.unwrap_or_else(|| "human".to_string());
    let mut player_class = p.player_class.unwrap_or_else(|| "cleric".to_string());
    let mut player_alignment = p.player_alignment.unwrap_or_else(|| "Neutral".to_string());
    let mut cleric_level = p.cleric_level;
    let mut wisdom = p.wisdom.unwrap_or(10);
    let mut loaded_msg = String::new();

    if let Some(ref name) = p.player_name {
        match ctx.fetch_player_state(name).await {
            Ok(player) => {
                player_race = player.race_id;
                player_class = player.class_id.clone();
                player_alignment = player.alignment;
                if player_class.eq_ignore_ascii_case("cleric")
                    || player_class.eq_ignore_ascii_case("paladin")
                {
                    cleric_level = Some(player.level);
                }
                wisdom = player.attributes.wisdom;
                loaded_msg = format!(
                    "*   **Simulation Actor**: Loaded from Database (`{}` - Level {} {})\n\n",
                    player.name, player.level, player.class_id
                );
            }
            Err(e) => return format!("Error loading player from database: {e}"),
        }
    }

    match simulator::simulate_prayer(
        &registry,
        &p.deity_id,
        &player_race,
        &player_class,
        &player_alignment,
        cleric_level,
        wisdom,
    ) {
        Ok(result) => {
            if !loaded_msg.is_empty() {
                format!("{}{}", loaded_msg, result)
            } else {
                result
            }
        }
        Err(e) => format!("Error simulating prayer: {e}"),
    }
}

pub async fn simulate_prestige_eligibility(
    ctx: &HandlerContext<'_>,
    params: Parameters<SimulatePrestigeParams>,
) -> String {
    if ctx.has_creds() {
        return ctx.call_simulate("prestige_eligibility", &params.0).await;
    }
    let p = params.0;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };

    let mut base_classes = p.base_classes.unwrap_or_default();
    let mut skill_ranks = p.skill_ranks.unwrap_or_default();
    let mut completed_quests = p.completed_quests.unwrap_or_default();
    let mut faction_standings = p.faction_standings.unwrap_or_default();
    let mut player_race = p.player_race;
    let mut player_alignment = p.player_alignment;
    let mut loaded_msg = String::new();

    if let Some(ref name) = p.player_name {
        match ctx.fetch_player_state(name).await {
            Ok(player) => {
                base_classes.clear();
                base_classes.insert(player.class_id.clone(), player.level);
                skill_ranks = player.skills;
                completed_quests = player.completed_quests;
                faction_standings = player.faction_standings;
                player_race = Some(player.race_id);
                player_alignment = Some(player.alignment);
                loaded_msg = format!(
                    "*   **Simulation Actor**: Loaded from Database (`{}` - Level {} {})\n\n",
                    player.name, player.level, player.class_id
                );
            }
            Err(e) => return format!("Error loading player from database: {e}"),
        }
    }

    match simulator::simulate_prestige_eligibility(
        &registry,
        &p.prestige_class_id,
        &base_classes,
        &skill_ranks,
        &completed_quests,
        &faction_standings,
        player_race.as_deref(),
        player_alignment.as_deref(),
    ) {
        Ok(result) => {
            if !loaded_msg.is_empty() {
                format!("{}{}", loaded_msg, result)
            } else {
                result
            }
        }
        Err(e) => format!("Error simulating prestige eligibility: {e}"),
    }
}

pub async fn simulate_group_formation(
    ctx: &HandlerContext<'_>,
    params: Parameters<SimulateGroupParams>,
) -> String {
    if ctx.has_creds() {
        return ctx.call_simulate("group_formation", &params.0).await;
    }
    let p = params.0;

    let members: Vec<simulator::MockMember> = p
        .members
        .into_iter()
        .map(|m| simulator::MockMember {
            class_id: m.class_id,
            has_shield: m.has_shield,
            is_front_row: m.is_front_row,
        })
        .collect();

    match simulator::simulate_group_formation(&p.formation, &members) {
        Ok(result) => result,
        Err(e) => format!("Error simulating group formation: {e}"),
    }
}

pub async fn simulate_death_penalty(
    ctx: &HandlerContext<'_>,
    params: Parameters<SimulateDeathParams>,
) -> String {
    if ctx.has_creds() {
        return ctx.call_simulate("death_penalty", &params.0).await;
    }
    let p = params.0;
    let mut current_level = p.current_level.unwrap_or(1);
    let mut current_xp = p.current_xp.unwrap_or(0);
    let mut loaded_msg = String::new();

    if let Some(ref name) = p.player_name {
        match ctx.fetch_player_state(name).await {
            Ok(player) => {
                current_level = player.level;
                current_xp = player.experience;
                loaded_msg = format!(
                    "*   **Simulation Actor**: Loaded from Database (`{}` - Level {} {})\n\n",
                    player.name, player.level, player.class_id
                );
            }
            Err(e) => return format!("Error loading player from database: {e}"),
        }
    }

    match simulator::simulate_death_penalty(current_level, current_xp, p.allow_revive_room) {
        Ok(result) => {
            if !loaded_msg.is_empty() {
                format!("{}{}", loaded_msg, result)
            } else {
                result
            }
        }
        Err(e) => format!("Error simulating death penalty: {e}"),
    }
}

pub async fn simulate_character_creation(
    ctx: &HandlerContext<'_>,
    params: Parameters<SimulateCharacterCreationParams>,
) -> String {
    if ctx.has_creds() {
        return ctx.call_simulate("character_creation", &params.0).await;
    }
    let p = params.0;

    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match simulator::simulate_character_creation(
        &registry,
        &simulator::SimulateCharacterCreationParams {
            race_id: p.race_id,
            class_id: p.class_id,
            strength: p.strength,
            dexterity: p.dexterity,
            intelligence: p.intelligence,
            wisdom: p.wisdom,
            constitution: p.constitution,
            charisma: p.charisma,
            selected_skills: p.selected_skills,
            selected_groups: p.selected_groups,
            customize: p.customize,
        },
    ) {
        Ok(result) => result,
        Err(e) => format!("Error simulating character creation: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::Arc;

    struct FailingBackend;

    impl crate::backend::InProcessRpcBackend for FailingBackend {
        fn call<'a>(
            &'a self,
            _caller: &'a crate::backend::McpCaller,
            _method: &'a str,
            _params: serde_json::Value,
        ) -> crate::backend::RpcFuture<'a> {
            Box::pin(async move {
                Err(crate::backend::McpRpcError::Server(
                    "backend unavailable".to_string(),
                ))
            })
        }
    }

    #[tokio::test]
    async fn online_mode_does_not_fall_back_to_local_simulation() {
        let backend: Arc<dyn crate::backend::InProcessRpcBackend> = Arc::new(FailingBackend);
        let ctx = HandlerContext::new(Path::new("content")).with_in_process(&backend);
        let caller = crate::backend::McpCaller {
            username: "builder".to_string(),
            access_level: "immortal".to_string(),
        };

        let res = crate::backend::CURRENT_MCP_CALLER
            .scope(
                Some(caller),
                simulate_group_formation(
                    &ctx,
                    Parameters(SimulateGroupParams {
                        formation: "Line".to_string(),
                        members: vec![MockMemberParam {
                            class_id: "warrior".to_string(),
                            has_shield: false,
                            is_front_row: true,
                        }],
                    }),
                ),
            )
            .await;
        assert!(
            res.starts_with("Error simulating group_formation:"),
            "expected RPC failure without local fallback, got: {res}"
        );
    }

    #[tokio::test]
    async fn offline_mode_runs_group_formation_locally() {
        let ctx = HandlerContext::new(Path::new("content"));

        let res = simulate_group_formation(
            &ctx,
            Parameters(SimulateGroupParams {
                formation: "Line".to_string(),
                members: vec![MockMemberParam {
                    class_id: "warrior".to_string(),
                    has_shield: false,
                    is_front_row: true,
                }],
            }),
        )
        .await;
        assert!(!res.starts_with("Error"), "unexpected error: {res}");
        assert!(res.contains("Line"));
    }
}
