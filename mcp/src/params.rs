//! Request/parameter structs for the MCP tool handlers.
//!
//! Moved verbatim out of the former `server.rs` monolith; no semantic changes.

use std::collections::HashMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct IdParam {
    pub(crate) id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct DeleteIdParam {
    pub(crate) id: String,
    #[schemars(description = "Must be true to confirm this destructive operation")]
    pub(crate) confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct AreaIdParam {
    pub(crate) area_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct RoomIdParam {
    pub(crate) area_id: String,
    pub(crate) room_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct DeleteRoomParam {
    pub(crate) area_id: String,
    pub(crate) room_id: String,
    #[schemars(description = "Must be true to confirm this destructive operation")]
    pub(crate) confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateAreaParams {
    pub(crate) id: String,
    #[schemars(description = "Area display name")]
    pub(crate) name: String,
    #[schemars(description = "Optional description")]
    pub(crate) description: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateRoomParams {
    pub(crate) area_id: String,
    pub(crate) room_id: String,
    #[schemars(description = "Room display name")]
    pub(crate) name: String,
    #[schemars(
        description = "Optional room terrain sector key looked up in world.sector_move_costs (e.g. city, forest, mountain)"
    )]
    pub(crate) sector: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct CreateEntityParams {
    pub(crate) id: String,
    #[schemars(description = "Display name (defaults to id)")]
    pub(crate) name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct UpdateFieldsParams {
    pub(crate) category: String,
    pub(crate) id: String,
    #[schemars(description = "JSON object of fields to update")]
    pub(crate) fields: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct UpdateRoomFieldsParams {
    pub(crate) area_id: String,
    pub(crate) room_id: String,
    #[schemars(description = "JSON object of fields to update on the room")]
    pub(crate) fields: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct GetTemplateRawParams {
    pub(crate) category: String,
    pub(crate) id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ContentCommitParams {
    #[schemars(description = "Must be true to confirm promoting staged changes to live content")]
    pub(crate) confirm: bool,
    #[schemars(
        description = "If true and the commit requires a restart, schedule a graceful server shutdown/restart (Admin only)"
    )]
    pub(crate) auto_restart: Option<bool>,
    #[schemars(description = "Optional shutdown delay in whole minutes when auto_restart is true")]
    pub(crate) delay_mins: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ContentDiscardParams {
    #[schemars(description = "Must be true to confirm discarding all staged content changes")]
    pub(crate) confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct AddPortalParams {
    pub(crate) area_id: String,
    pub(crate) room_id: String,
    #[schemars(description = "Keyword players use to enter the portal")]
    pub(crate) keyword: String,
    #[schemars(description = "Destination room key in 'area:room' or 'room' format")]
    pub(crate) dest: String,
    #[schemars(description = "Portal description shown when examined")]
    pub(crate) description: Option<String>,
    #[schemars(description = "Optional line shown in the room description for the portal")]
    pub(crate) room_desc: Option<String>,
    #[schemars(description = "Optional portal flags (e.g. hidden)")]
    pub(crate) flags: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct RemovePortalParams {
    pub(crate) area_id: String,
    pub(crate) room_id: String,
    #[schemars(description = "Keyword of the portal to remove")]
    pub(crate) keyword: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct LinkRoomsParams {
    pub(crate) area_id: String,
    pub(crate) from_room: String,
    #[schemars(description = "Direction string, e.g. north, south, east, west")]
    pub(crate) direction: String,
    pub(crate) to_area: String,
    pub(crate) to_room: String,
    #[schemars(description = "If true, also add the opposite exit on the destination room")]
    pub(crate) bidirectional: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct SearchParams {
    #[schemars(description = "Search query string")]
    pub(crate) query: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SimulateLootParams {
    #[schemars(description = "ID of the mob template to simulate drops from")]
    pub(crate) mob_id: String,
    #[schemars(description = "Number of corpses to roll loot for (e.g. 1000)")]
    pub(crate) iterations: u32,
    #[schemars(
        description = "If true, returns detailed per-corpse loot drops including quality and affixes"
    )]
    pub(crate) detailed: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SimulateCombatParams {
    #[schemars(description = "Optional ID of the attacker mob template")]
    pub(crate) attacker_template: Option<String>,
    #[schemars(description = "Optional ID of the weapon template equipped by the attacker")]
    pub(crate) attacker_weapon: Option<String>,
    #[schemars(
        description = "Optional level override for the attacker (defaults to template level or 1)"
    )]
    pub(crate) attacker_level: Option<u8>,
    #[schemars(description = "Optional ID of the defender mob template")]
    pub(crate) defender_template: Option<String>,
    #[schemars(
        description = "Optional level override for the defender (defaults to template level or 1)"
    )]
    pub(crate) defender_level: Option<u8>,
    #[schemars(description = "Optional armor class (AC) override for the defender")]
    pub(crate) defender_ac_override: Option<i32>,
    #[schemars(description = "Number of rounds to simulate")]
    pub(crate) rounds: u32,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SimulateCharacterCreationParams {
    pub(crate) race_id: String,
    pub(crate) class_id: String,
    #[schemars(description = "Base strength value (8 to 18)")]
    pub(crate) strength: u8,
    #[schemars(description = "Base dexterity value (8 to 18)")]
    pub(crate) dexterity: u8,
    #[schemars(description = "Base intelligence value (8 to 18)")]
    pub(crate) intelligence: u8,
    #[schemars(description = "Base wisdom value (8 to 18)")]
    pub(crate) wisdom: u8,
    #[schemars(description = "Base constitution value (8 to 18)")]
    pub(crate) constitution: u8,
    #[schemars(description = "Base charisma value (8 to 18)")]
    pub(crate) charisma: u8,
    #[schemars(description = "Optional list of additional selected skill IDs to include")]
    pub(crate) selected_skills: Option<Vec<String>>,
    #[schemars(
        description = "Optional list of selected ROM skill group IDs (implies customize=true)"
    )]
    #[serde(default)]
    pub(crate) selected_groups: Option<Vec<String>>,
    #[schemars(description = "Whether to use ROM Customize mode instead of class Default bundle")]
    #[serde(default)]
    pub(crate) customize: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SimulateSkillUseParams {
    #[schemars(description = "ID of the skill template to use")]
    pub(crate) skill_id: String,
    #[schemars(description = "Optional real actor name from database to load stats from")]
    pub(crate) actor_name: Option<String>,
    #[schemars(description = "Actor level (1 to 100, default: 1)")]
    pub(crate) actor_level: Option<u8>,
    #[schemars(description = "Actor class ID (optional)")]
    pub(crate) actor_class: Option<String>,
    #[schemars(description = "Actor race ID (optional)")]
    pub(crate) actor_race: Option<String>,
    #[schemars(description = "Actor base strength (optional, default: 10)")]
    pub(crate) strength: Option<u8>,
    #[schemars(description = "Actor base dexterity (optional, default: 10)")]
    pub(crate) dexterity: Option<u8>,
    #[schemars(description = "Actor base intelligence (optional, default: 10)")]
    pub(crate) intelligence: Option<u8>,
    #[schemars(description = "Actor base wisdom (optional, default: 10)")]
    pub(crate) wisdom: Option<u8>,
    #[schemars(description = "Actor base constitution (optional, default: 10)")]
    pub(crate) constitution: Option<u8>,
    #[schemars(description = "Actor base charisma (optional, default: 10)")]
    pub(crate) charisma: Option<u8>,
    #[schemars(description = "Mock skill rank for this skill (optional, default: 1)")]
    pub(crate) skill_rank: Option<u16>,
    #[schemars(description = "Target level (optional, default: 1)")]
    pub(crate) target_level: Option<u8>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SimulateProgressionParams {
    #[schemars(description = "ID of the race template")]
    pub(crate) race_id: String,
    #[schemars(description = "ID of the class template")]
    pub(crate) class_id: String,
    #[schemars(description = "Starting level to show stats for")]
    pub(crate) start_level: u8,
    #[schemars(description = "Ending level (inclusive)")]
    pub(crate) end_level: u8,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SimulateGearLoadoutParams {
    #[schemars(description = "ID of the race template")]
    pub(crate) race_id: String,
    #[schemars(description = "ID of the class template")]
    pub(crate) class_id: String,
    #[schemars(description = "Character level")]
    pub(crate) level: u8,
    #[schemars(description = "List of item template IDs to equip")]
    pub(crate) equipped_items: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SimulateAiWanderParams {
    #[schemars(description = "ID of the mob template")]
    pub(crate) mob_id: String,
    #[schemars(description = "Starting room ID in area:room format (e.g. 'tutorial:hallway')")]
    pub(crate) start_room_str: String,
    #[schemars(description = "Number of wander steps (ticks) to simulate")]
    pub(crate) ticks: u32,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SimulateShopTransactionParams {
    #[schemars(description = "ID of the shop template")]
    pub(crate) shop_id: String,
    #[schemars(description = "ID of the item template to buy/sell")]
    pub(crate) item_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct PutItemParams {
    pub(crate) player_name: String,
    pub(crate) item_template_id: String,
    pub(crate) count: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct TeleportParams {
    pub(crate) player_name: String,
    pub(crate) room_key: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct ForceCommandParams {
    pub(crate) player_name: String,
    pub(crate) command: String,
    #[schemars(description = "Must be true to confirm this destructive operation")]
    pub(crate) confirm: bool,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct SetStatParams {
    pub(crate) player_name: String,
    pub(crate) strength: Option<u8>,
    pub(crate) dexterity: Option<u8>,
    pub(crate) intelligence: Option<u8>,
    pub(crate) wisdom: Option<u8>,
    pub(crate) constitution: Option<u8>,
    pub(crate) charisma: Option<u8>,
    pub(crate) hp: Option<i32>,
    pub(crate) mana: Option<u16>,
    pub(crate) stamina: Option<u16>,
    pub(crate) level: Option<u8>,
    pub(crate) xp: Option<u64>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct LoadMobParams {
    pub(crate) room_key: String,
    pub(crate) mob_template_id: String,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct LoadItemParams {
    pub(crate) room_key: String,
    pub(crate) item_template_id: String,
    pub(crate) count: Option<u32>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct GechoParams {
    pub(crate) message: String,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct AdvanceParams {
    pub(crate) player_name: String,
    pub(crate) target_level: u8,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct StatParams {
    pub(crate) target_name: String,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct HealParams {
    pub(crate) target_name: String,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct DamageParams {
    pub(crate) target_name: String,
    pub(crate) amount: i32,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct KillParams {
    pub(crate) target_name: String,
    #[schemars(description = "Must be true to confirm this destructive operation")]
    pub(crate) confirm: bool,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct ReviveParams {
    pub(crate) target_name: String,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct SetAlignmentParams {
    pub(crate) player_name: String,
    pub(crate) alignment: String,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct SetFactionParams {
    pub(crate) player_name: String,
    pub(crate) faction_id: String,
    pub(crate) standing: i32,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct PurgeRoomParams {
    pub(crate) room_key: String,
    #[schemars(description = "Must be true to confirm this destructive operation")]
    pub(crate) confirm: bool,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct ShutdownParams {
    #[schemars(description = "Must be true to confirm this destructive operation")]
    pub(crate) confirm: bool,
    #[schemars(
        description = "Optional delay in whole minutes. Omit or set 0 to shut down immediately."
    )]
    pub(crate) delay_mins: Option<u32>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize, JsonSchema)]
pub(crate) struct CancelShutdownParams {
    #[schemars(description = "Must be true to confirm canceling a scheduled shutdown")]
    pub(crate) confirm: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SimulateCraftingParams {
    #[schemars(description = "ID of the recipe template")]
    pub(crate) recipe_id: String,
    #[schemars(description = "Optional real player name from database to load stats from")]
    pub(crate) player_name: Option<String>,
    #[schemars(description = "Character level (optional, default: 1)")]
    pub(crate) player_level: Option<u8>,
    #[schemars(description = "Dexterity modifier check override (optional, default: 10)")]
    pub(crate) dexterity: Option<u8>,
    #[schemars(description = "Intelligence modifier check override (optional, default: 10)")]
    pub(crate) intelligence: Option<u8>,
    #[schemars(description = "Skill rank for crafting (optional, default: 0)")]
    pub(crate) skill_rank: Option<u16>,
    #[schemars(description = "Has required station present in the room (optional, default: true)")]
    pub(crate) has_station: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SimulatePrayerParams {
    #[schemars(description = "ID of the deity template")]
    pub(crate) deity_id: String,
    #[schemars(description = "Optional real player name from database to load stats from")]
    pub(crate) player_name: Option<String>,
    #[schemars(description = "ID of the player race template")]
    pub(crate) player_race: Option<String>,
    #[schemars(description = "ID of the player class template")]
    pub(crate) player_class: Option<String>,
    #[schemars(description = "Player alignment (e.g. 'Lawful Good') (optional)")]
    pub(crate) player_alignment: Option<String>,
    #[schemars(description = "Mock cleric level (optional, default: 1)")]
    pub(crate) cleric_level: Option<u8>,
    #[schemars(description = "Player base wisdom (default: 10)")]
    pub(crate) wisdom: Option<u8>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SimulatePrestigeParams {
    #[schemars(description = "ID of the prestige class template")]
    pub(crate) prestige_class_id: String,
    #[schemars(description = "Optional real player name from database to load stats from")]
    pub(crate) player_name: Option<String>,
    #[schemars(
        description = "Mock class levels (e.g. { 'warrior': 5 }) (bypassed if player_name matches a real character)"
    )]
    pub(crate) base_classes: Option<HashMap<String, u8>>,
    #[schemars(
        description = "Mock skill ranks (e.g. { 'swordplay': 5 }) (bypassed if player_name matches a real character)"
    )]
    pub(crate) skill_ranks: Option<HashMap<String, u16>>,
    #[schemars(
        description = "Mock list of completed quest IDs (bypassed if player_name matches a real character)"
    )]
    pub(crate) completed_quests: Option<Vec<String>>,
    #[schemars(
        description = "Mock faction standings (e.g. { 'guard': 500 }) (bypassed if player_name matches a real character)"
    )]
    pub(crate) faction_standings: Option<HashMap<String, i32>>,
    #[schemars(
        description = "Optional mock player race ID (bypassed if player_name matches a real character)"
    )]
    pub(crate) player_race: Option<String>,
    #[schemars(
        description = "Optional mock player alignment (bypassed if player_name matches a real character)"
    )]
    pub(crate) player_alignment: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct MockMemberParam {
    #[schemars(description = "Class template ID")]
    pub(crate) class_id: String,
    #[schemars(description = "Equipped with a shield")]
    pub(crate) has_shield: bool,
    #[schemars(description = "Front row position (otherwise back row)")]
    pub(crate) is_front_row: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SimulateGroupParams {
    #[schemars(description = "Formation name (Line, Scattered, Column, Wedge, Shield Wall)")]
    pub(crate) formation: String,
    #[schemars(description = "List of party members")]
    pub(crate) members: Vec<MockMemberParam>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub(crate) struct SimulateDeathParams {
    #[schemars(description = "Optional real player name from database to load stats from")]
    pub(crate) player_name: Option<String>,
    #[schemars(description = "Current character level (1 to 100)")]
    pub(crate) current_level: Option<u8>,
    #[schemars(description = "Current experience points")]
    pub(crate) current_xp: Option<u64>,
    #[schemars(description = "Is current room an allow_revive room")]
    pub(crate) allow_revive_room: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct LoadedPlayer {
    pub(crate) name: String,
    pub(crate) race_id: String,
    pub(crate) class_id: String,
    pub(crate) level: u8,
    pub(crate) experience: u64,
    pub(crate) alignment: String,
    pub(crate) attributes: LoadedAttributes,
    pub(crate) skills: HashMap<String, u16>,
    pub(crate) completed_quests: Vec<String>,
    pub(crate) faction_standings: HashMap<String, i32>,
    // Present in the server response; retained for deserialization completeness.
    #[allow(dead_code)]
    pub(crate) inventory: Vec<String>,
    #[allow(dead_code)]
    pub(crate) equipment: HashMap<String, String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct KickParams {
    #[schemars(description = "Name of the online player to disconnect")]
    pub(crate) player_name: String,
    #[schemars(description = "Optional disconnect reason shown to the player before kicking")]
    pub(crate) message: Option<String>,
    #[schemars(description = "Must be set to true to confirm this destructive operation")]
    #[serde(default)]
    pub(crate) confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct SocialUpsertParams {
    #[schemars(description = "Social command/emote identifier (e.g. 'wave', 'bow')")]
    pub(crate) id: String,
    #[schemars(description = "Display/command name (defaults to id when creating)")]
    pub(crate) name: Option<String>,
    #[schemars(description = "Message shown to actor with no target")]
    pub(crate) char_no_target: Option<String>,
    #[schemars(description = "Message shown to room with no target ($n = actor)")]
    pub(crate) room_no_target: Option<String>,
    #[schemars(description = "Message shown to actor targeting self")]
    pub(crate) char_self: Option<String>,
    #[schemars(description = "Message shown to room targeting self")]
    pub(crate) room_self: Option<String>,
    #[schemars(description = "Message shown to actor targeting someone ($N = target)")]
    pub(crate) char_target: Option<String>,
    #[schemars(description = "Message shown to room when targeting someone")]
    pub(crate) room_target: Option<String>,
    #[schemars(description = "Message shown to the target player")]
    pub(crate) target_char: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct UpdateWeatherConditionParams {
    #[schemars(description = "Weather condition ID (e.g. 'clear', 'storm', 'sandstorm')")]
    pub(crate) id: String,
    #[schemars(description = "Display name of the weather condition")]
    pub(crate) name: Option<String>,
    #[schemars(description = "Atmospheric description shown to players")]
    pub(crate) description: Option<String>,
    #[schemars(description = "Severity level: 'minor' or 'severe'")]
    pub(crate) severity: Option<String>,
    #[schemars(description = "Condition type: 'base' or 'modifier'")]
    pub(crate) condition_type: Option<String>,
    #[schemars(
        description = "Optional numeric effect modifiers map (e.g. { \"ranged_accuracy\": -2 })"
    )]
    pub(crate) effects: Option<serde_json::Map<String, serde_json::Value>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct UpdateReservedNamesParams {
    #[schemars(description = "System/targeting keywords blocked for everyone")]
    pub(crate) system: Option<Vec<String>>,
    #[schemars(description = "Names reserved exclusively for Immortal+ staff accounts")]
    pub(crate) imm_only: Option<Vec<String>>,
    #[schemars(description = "Lowercase prefixes reserved exclusively for Immortal+ staff")]
    pub(crate) blocked_prefixes: Option<Vec<String>>,
    #[schemars(description = "Generic creature/NPC/archetype names blocked for everyone")]
    pub(crate) creatures: Option<Vec<String>>,
    #[schemars(description = "Realm-specific custom reserved names blocked for everyone")]
    pub(crate) custom: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub(crate) struct UpdateGameRulesParams {
    #[schemars(
        description = "Nested JSON object of rules.toml sections and keys to update, e.g. { \"progression\": { \"max_level\": 60 }, \"combat\": { \"pvp_enabled\": true } }. Set a key to null to remove optional keys (such as progression.xp_table)."
    )]
    pub(crate) updates: Option<serde_json::Map<String, serde_json::Value>>,
    #[schemars(
        description = "When true, reset rules.toml to the built-in annotated DEFAULT_RULES_TOML before applying any updates."
    )]
    pub(crate) reset_to_defaults: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct LoadedAttributes {
    pub(crate) strength: u8,
    pub(crate) dexterity: u8,
    pub(crate) intelligence: u8,
    pub(crate) wisdom: u8,
    pub(crate) constitution: u8,
    pub(crate) charisma: u8,
}
