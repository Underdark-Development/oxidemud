use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use oxide_core::simulator::{
    self, MockMember, SimulateCharacterCreationParams, SimulateCombatParams, SimulateSkillUseParams,
};
use oxide_core::templates::TemplateRegistry;
use oxide_ws_rpc::RpcErrorBody;

use super::ws_rpc::{
    rpc_error, rpc_status_error, ERR_CONTENT_NOT_CONFIGURED, ERR_INTERNAL, ERR_INVALID_PARAMS,
    ERR_METHOD_NOT_FOUND, ERR_SIM_BUSY, ERR_SIM_TIMEOUT,
};
use super::{staging, AuthedUser};

/// Maximum number of simulations allowed to execute concurrently on the server.
pub(super) const MAX_CONCURRENT_SIMS: usize = 2;

/// Hard wall-clock timeout for a single server-side simulation call.
const SIM_TIMEOUT: Duration = Duration::from_secs(10);

/// Concurrency limiter shared across all `simulate.*` RPC calls.
pub(super) static SIM_SEMAPHORE: std::sync::LazyLock<Arc<tokio::sync::Semaphore>> =
    std::sync::LazyLock::new(|| Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_SIMS)));

type CachedRegistry = (PathBuf, u64, Arc<TemplateRegistry>);
static REGISTRY_CACHE: OnceLock<Mutex<Option<CachedRegistry>>> = OnceLock::new();

#[derive(Debug, serde::Deserialize)]
struct SimulateLootParams {
    mob_id: String,
    iterations: u32,
    detailed: Option<bool>,
}

#[derive(Debug, serde::Deserialize)]
struct SimulateProgressionParams {
    race_id: String,
    class_id: String,
    start_level: u8,
    end_level: u8,
}

#[derive(Debug, serde::Deserialize)]
struct SimulateGearLoadoutParams {
    race_id: String,
    class_id: String,
    level: u8,
    equipped_items: Vec<String>,
}

#[derive(Debug, serde::Deserialize)]
struct SimulateAiWanderParams {
    mob_id: String,
    start_room_str: String,
    ticks: u32,
}

#[derive(Debug, serde::Deserialize)]
struct SimulateShopTransactionParams {
    shop_id: String,
    item_id: String,
}

#[derive(Debug, serde::Deserialize)]
struct SimulateCraftingParams {
    recipe_id: String,
    player_name: Option<String>,
    player_level: Option<u8>,
    dexterity: Option<u8>,
    intelligence: Option<u8>,
    skill_rank: Option<u16>,
    has_station: Option<bool>,
}

#[derive(Debug, serde::Deserialize)]
struct SimulatePrayerParams {
    deity_id: String,
    player_name: Option<String>,
    player_race: Option<String>,
    player_class: Option<String>,
    player_alignment: Option<String>,
    cleric_level: Option<u8>,
    wisdom: Option<u8>,
}

#[derive(Debug, serde::Deserialize)]
struct SimulatePrestigeParams {
    prestige_class_id: String,
    player_name: Option<String>,
    base_classes: Option<HashMap<String, u8>>,
    skill_ranks: Option<HashMap<String, u16>>,
    completed_quests: Option<Vec<String>>,
    faction_standings: Option<HashMap<String, i32>>,
    player_race: Option<String>,
    player_alignment: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
struct SimulateGroupParams {
    formation: String,
    members: Vec<MockMember>,
}

#[derive(Debug, serde::Deserialize)]
struct SimulateDeathParams {
    player_name: Option<String>,
    current_level: Option<u8>,
    current_xp: Option<u64>,
    allow_revive_room: bool,
}

#[derive(Debug, serde::Deserialize)]
struct LoadedAttributes {
    strength: u8,
    dexterity: u8,
    intelligence: u8,
    wisdom: u8,
    constitution: u8,
    charisma: u8,
}

#[derive(Debug, serde::Deserialize)]
struct LoadedPlayer {
    name: String,
    race_id: String,
    class_id: String,
    level: u8,
    experience: u64,
    alignment: String,
    attributes: LoadedAttributes,
    skills: HashMap<String, u16>,
    completed_quests: Vec<String>,
    faction_standings: HashMap<String, i32>,
}

fn parse_params<T: serde::de::DeserializeOwned>(
    params: Option<serde_json::Value>,
) -> Result<T, RpcErrorBody> {
    serde_json::from_value(params.unwrap_or(serde_json::Value::Null))
        .map_err(|e| rpc_error(ERR_INVALID_PARAMS, format!("invalid params: {e}"), None))
}

fn require_content_path() -> Result<PathBuf, RpcErrorBody> {
    crate::get_content_path().ok_or_else(|| {
        rpc_error(
            ERR_CONTENT_NOT_CONFIGURED,
            "content path not configured",
            None,
        )
    })
}

pub(super) fn load_cached_merged_registry(
    content_dir: &Path,
) -> Result<Arc<TemplateRegistry>, RpcErrorBody> {
    let rev = staging::current_revision();
    let cache = REGISTRY_CACHE.get_or_init(|| Mutex::new(None));
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached_dir, cached_rev, registry)) = guard.as_ref() {
            if *cached_rev == rev && cached_dir == content_dir {
                return Ok(Arc::clone(registry));
            }
        }
    }

    let (registry, loaded_rev) = staging::load_merged_registry_sync(content_dir)
        .map_err(|e| rpc_error(ERR_INTERNAL, e, None))?;
    let arc = Arc::new(registry);
    {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some((content_dir.to_path_buf(), loaded_rev, Arc::clone(&arc)));
    }
    Ok(arc)
}

async fn load_player_for_sim(
    user: &super::AuthedUser,
    name: &str,
) -> Result<LoadedPlayer, RpcErrorBody> {
    let value = super::get_character_state_for_user(user, name)
        .await
        .map_err(|(sc, m)| rpc_status_error(sc, m))?;
    serde_json::from_value(value).map_err(|e| {
        rpc_error(
            ERR_INTERNAL,
            format!("failed to decode player data for simulation: {e}"),
            None,
        )
    })
}

fn format_loaded_actor(player: &LoadedPlayer) -> String {
    format!(
        "*   **Simulation Actor**: Loaded from Database (`{}` - Level {} {})\n\n",
        player.name, player.level, player.class_id
    )
}

async fn run_blocking_sim<F>(
    user: &AuthedUser,
    op: &str,
    work: F,
) -> Result<serde_json::Value, RpcErrorBody>
where
    F: FnOnce() -> Result<String, RpcErrorBody> + Send + 'static,
{
    if crate::memory::is_under_memory_pressure() {
        tracing::warn!(
            user = %user.username,
            op,
            "Rejected simulation: memory pressure active"
        );
        return Err(rpc_error(
            ERR_SIM_BUSY,
            "server temporarily low on memory; simulations paused",
            None,
        ));
    }
    let permit = SIM_SEMAPHORE.clone().try_acquire_owned().map_err(|_| {
        tracing::warn!(
            user = %user.username,
            op,
            "Rejected simulation: concurrency limit reached"
        );
        rpc_error(
            ERR_SIM_BUSY,
            "simulation server busy: too many concurrent simulations, please retry shortly",
            None,
        )
    })?;

    let handle = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work()
    });
    let output = match tokio::time::timeout(SIM_TIMEOUT, handle).await {
        Ok(Ok(res)) => res?,
        Ok(Err(e)) => {
            tracing::error!(
                user = %user.username,
                op,
                error = %e,
                "Simulation task failed"
            );
            return Err(rpc_error(
                ERR_INTERNAL,
                format!("simulation task failed: {e}"),
                None,
            ));
        }
        Err(_) => {
            tracing::warn!(
                user = %user.username,
                op,
                timeout_secs = SIM_TIMEOUT.as_secs(),
                "Simulation timed out"
            );
            return Err(rpc_error(
                ERR_SIM_TIMEOUT,
                format!(
                    "simulation timed out after {} seconds",
                    SIM_TIMEOUT.as_secs()
                ),
                None,
            ));
        }
    };

    Ok(serde_json::json!({ "output": output }))
}

fn sim_err(e: String) -> RpcErrorBody {
    rpc_error(ERR_INVALID_PARAMS, e, None)
}

/// Dispatch `simulate.<op>` WS-RPC requests on a bounded blocking pool against
/// the cached merged `committed + .staging` content tree.
pub(super) async fn sim_dispatch(
    user: &AuthedUser,
    op: &str,
    params: Option<serde_json::Value>,
) -> Result<serde_json::Value, RpcErrorBody> {
    match op {
        "loot" => {
            let p: SimulateLootParams = parse_params(params)?;
            let content_dir = require_content_path()?;
            run_blocking_sim(user, op, move || {
                let registry = load_cached_merged_registry(&content_dir)?;
                simulator::simulate_loot(
                    &registry,
                    &p.mob_id,
                    p.iterations,
                    p.detailed.unwrap_or(false),
                )
                .map_err(sim_err)
            })
            .await
        }
        "combat" => {
            let p: SimulateCombatParams = parse_params(params)?;
            let content_dir = require_content_path()?;
            run_blocking_sim(user, op, move || {
                let registry = load_cached_merged_registry(&content_dir)?;
                simulator::simulate_combat(&registry, &p).map_err(sim_err)
            })
            .await
        }
        "progression" => {
            let p: SimulateProgressionParams = parse_params(params)?;
            let content_dir = require_content_path()?;
            run_blocking_sim(user, op, move || {
                let registry = load_cached_merged_registry(&content_dir)?;
                simulator::simulate_progression(
                    &registry,
                    &p.race_id,
                    &p.class_id,
                    p.start_level,
                    p.end_level,
                )
                .map_err(sim_err)
            })
            .await
        }
        "gear_loadout" => {
            let p: SimulateGearLoadoutParams = parse_params(params)?;
            let content_dir = require_content_path()?;
            run_blocking_sim(user, op, move || {
                let registry = load_cached_merged_registry(&content_dir)?;
                simulator::simulate_gear_loadout(
                    &registry,
                    &p.race_id,
                    &p.class_id,
                    p.level,
                    &p.equipped_items,
                )
                .map_err(sim_err)
            })
            .await
        }
        "ai_wander" => {
            let p: SimulateAiWanderParams = parse_params(params)?;
            let content_dir = require_content_path()?;
            run_blocking_sim(user, op, move || {
                let registry = load_cached_merged_registry(&content_dir)?;
                simulator::simulate_ai_wander(&registry, &p.mob_id, &p.start_room_str, p.ticks)
                    .map_err(sim_err)
            })
            .await
        }
        "shop_transaction" => {
            let p: SimulateShopTransactionParams = parse_params(params)?;
            let content_dir = require_content_path()?;
            run_blocking_sim(user, op, move || {
                let registry = load_cached_merged_registry(&content_dir)?;
                simulator::simulate_shop_transaction(&registry, &p.shop_id, &p.item_id)
                    .map_err(sim_err)
            })
            .await
        }
        "character_creation" => {
            let p: SimulateCharacterCreationParams = parse_params(params)?;
            let content_dir = require_content_path()?;
            run_blocking_sim(user, op, move || {
                let registry = load_cached_merged_registry(&content_dir)?;
                simulator::simulate_character_creation(&registry, &p).map_err(sim_err)
            })
            .await
        }
        "crafting" => {
            let p: SimulateCraftingParams = parse_params(params)?;
            let player = match p.player_name.as_deref() {
                Some(name) => Some(load_player_for_sim(user, name).await?),
                None => None,
            };
            let content_dir = require_content_path()?;
            run_blocking_sim(user, op, move || {
                let registry = load_cached_merged_registry(&content_dir)?;
                let mut player_level = p.player_level.unwrap_or(1);
                let mut dexterity = p.dexterity.unwrap_or(10);
                let mut intelligence = p.intelligence.unwrap_or(10);
                let mut skill_rank = p.skill_rank.unwrap_or(0);
                let mut loaded_msg = String::new();

                if let Some(ref pl) = player {
                    player_level = pl.level;
                    dexterity = pl.attributes.dexterity;
                    intelligence = pl.attributes.intelligence;
                    if let Some(recipe) = registry.recipes.get(&p.recipe_id) {
                        if let Some(ref req) = recipe.skill_requirement {
                            skill_rank = pl.skills.get(&req.id).copied().unwrap_or(0);
                        }
                    }
                    loaded_msg = format_loaded_actor(pl);
                }

                let res = simulator::simulate_crafting(
                    &registry,
                    &p.recipe_id,
                    player_level,
                    dexterity,
                    intelligence,
                    skill_rank,
                    p.has_station.unwrap_or(true),
                )
                .map_err(sim_err)?;
                Ok(format!("{loaded_msg}{res}"))
            })
            .await
        }
        "skill_use" => {
            let p: SimulateSkillUseParams = parse_params(params)?;
            let player = match p.actor_name.as_deref() {
                Some(name) => Some(load_player_for_sim(user, name).await?),
                None => None,
            };
            let content_dir = require_content_path()?;
            run_blocking_sim(user, op, move || {
                let registry = load_cached_merged_registry(&content_dir)?;
                let mut sim_params = SimulateSkillUseParams {
                    skill_id: p.skill_id.clone(),
                    actor_name: None,
                    actor_level: Some(p.actor_level.unwrap_or(1)),
                    actor_class: p.actor_class,
                    actor_race: p.actor_race,
                    strength: p.strength,
                    dexterity: p.dexterity,
                    intelligence: p.intelligence,
                    wisdom: p.wisdom,
                    constitution: p.constitution,
                    charisma: p.charisma,
                    skill_rank: p.skill_rank,
                    target_level: p.target_level,
                };
                let mut loaded_msg = String::new();

                if let Some(ref pl) = player {
                    sim_params.actor_level = Some(pl.level);
                    sim_params.actor_class = Some(pl.class_id.clone());
                    sim_params.actor_race = Some(pl.race_id.clone());
                    sim_params.strength = Some(pl.attributes.strength);
                    sim_params.dexterity = Some(pl.attributes.dexterity);
                    sim_params.intelligence = Some(pl.attributes.intelligence);
                    sim_params.wisdom = Some(pl.attributes.wisdom);
                    sim_params.constitution = Some(pl.attributes.constitution);
                    sim_params.charisma = Some(pl.attributes.charisma);
                    sim_params.skill_rank = Some(pl.skills.get(&p.skill_id).copied().unwrap_or(0));
                    loaded_msg = format_loaded_actor(pl);
                }

                let res = simulator::simulate_skill_use(&registry, &sim_params).map_err(sim_err)?;
                Ok(format!("{loaded_msg}{res}"))
            })
            .await
        }
        "prayer" => {
            let p: SimulatePrayerParams = parse_params(params)?;
            let player = match p.player_name.as_deref() {
                Some(name) => Some(load_player_for_sim(user, name).await?),
                None => None,
            };
            let content_dir = require_content_path()?;
            run_blocking_sim(user, op, move || {
                let registry = load_cached_merged_registry(&content_dir)?;
                let mut player_race = p.player_race.unwrap_or_else(|| "human".to_string());
                let mut player_class = p.player_class.unwrap_or_else(|| "cleric".to_string());
                let mut player_alignment =
                    p.player_alignment.unwrap_or_else(|| "Neutral".to_string());
                let mut cleric_level = p.cleric_level;
                let mut wisdom = p.wisdom.unwrap_or(10);
                let mut loaded_msg = String::new();

                if let Some(ref pl) = player {
                    player_race = pl.race_id.clone();
                    player_class = pl.class_id.clone();
                    player_alignment = pl.alignment.clone();
                    if player_class.eq_ignore_ascii_case("cleric")
                        || player_class.eq_ignore_ascii_case("paladin")
                    {
                        cleric_level = Some(pl.level);
                    }
                    wisdom = pl.attributes.wisdom;
                    loaded_msg = format_loaded_actor(pl);
                }

                let res = simulator::simulate_prayer(
                    &registry,
                    &p.deity_id,
                    &player_race,
                    &player_class,
                    &player_alignment,
                    cleric_level,
                    wisdom,
                )
                .map_err(sim_err)?;
                Ok(format!("{loaded_msg}{res}"))
            })
            .await
        }
        "prestige_eligibility" => {
            let p: SimulatePrestigeParams = parse_params(params)?;
            let player = match p.player_name.as_deref() {
                Some(name) => Some(load_player_for_sim(user, name).await?),
                None => None,
            };
            let content_dir = require_content_path()?;
            run_blocking_sim(user, op, move || {
                let registry = load_cached_merged_registry(&content_dir)?;
                let mut base_classes = p.base_classes.unwrap_or_default();
                let mut skill_ranks = p.skill_ranks.unwrap_or_default();
                let mut completed_quests = p.completed_quests.unwrap_or_default();
                let mut faction_standings = p.faction_standings.unwrap_or_default();
                let mut player_race = p.player_race;
                let mut player_alignment = p.player_alignment;
                let mut loaded_msg = String::new();

                if let Some(ref pl) = player {
                    base_classes.clear();
                    base_classes.insert(pl.class_id.clone(), pl.level);
                    skill_ranks = pl.skills.clone();
                    completed_quests = pl.completed_quests.clone();
                    faction_standings = pl.faction_standings.clone();
                    player_race = Some(pl.race_id.clone());
                    player_alignment = Some(pl.alignment.clone());
                    loaded_msg = format_loaded_actor(pl);
                }

                let res = simulator::simulate_prestige_eligibility(
                    &registry,
                    &p.prestige_class_id,
                    &base_classes,
                    &skill_ranks,
                    &completed_quests,
                    &faction_standings,
                    player_race.as_deref(),
                    player_alignment.as_deref(),
                )
                .map_err(sim_err)?;
                Ok(format!("{loaded_msg}{res}"))
            })
            .await
        }
        "group_formation" => {
            let p: SimulateGroupParams = parse_params(params)?;
            run_blocking_sim(user, op, move || {
                simulator::simulate_group_formation(&p.formation, &p.members).map_err(sim_err)
            })
            .await
        }
        "death_penalty" => {
            let p: SimulateDeathParams = parse_params(params)?;
            let player = match p.player_name.as_deref() {
                Some(name) => Some(load_player_for_sim(user, name).await?),
                None => None,
            };
            run_blocking_sim(user, op, move || {
                let mut current_level = p.current_level.unwrap_or(1);
                let mut current_xp = p.current_xp.unwrap_or(0);
                let mut loaded_msg = String::new();

                if let Some(ref pl) = player {
                    current_level = pl.level;
                    current_xp = pl.experience;
                    loaded_msg = format_loaded_actor(pl);
                }

                let res = simulator::simulate_death_penalty(
                    current_level,
                    current_xp,
                    p.allow_revive_room,
                )
                .map_err(sim_err)?;
                Ok(format!("{loaded_msg}{res}"))
            })
            .await
        }
        _ => Err(rpc_error(
            ERR_METHOD_NOT_FOUND,
            format!("method not found: simulate.{op}"),
            None,
        )),
    }
}
