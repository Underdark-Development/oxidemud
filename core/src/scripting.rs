use crate::{DamageType, Entity, World};
use std::sync::{Arc, OnceLock};

/// Context passed to and returned from combat hit scripts.
#[derive(Debug, Clone)]
pub struct HitContext {
    pub attacker: Entity,
    pub target: Entity,
    pub is_offhand: bool,
    pub is_aborted: bool,
    pub abort_reason: Option<String>,
    pub hit_modifier: i32,
    pub override_hit: Option<bool>,
}

/// Interface for executing scripts in the scripting layer.
pub trait ScriptingBridge: Send + Sync {
    /// Execute a generic trigger script.
    fn execute_trigger(
        &self,
        script: &str,
        entity: Entity,
        actor: Option<Entity>,
        target: Option<Entity>,
        world: &mut World,
    ) -> Result<bool, String>;

    /// Execute a combat hit hook to check for defenses/modifiers.
    fn execute_combat_hit_hook(
        &self,
        attacker: Entity,
        target: Entity,
        is_offhand: bool,
        world: &mut World,
    ) -> Result<HitContext, String>;

    /// Execute a combat damage hook to modify damage amount or type.
    fn execute_combat_damage_hook(
        &self,
        attacker: Entity,
        target: Entity,
        damage: i32,
        damage_type: DamageType,
        world: &mut World,
    ) -> Result<(i32, DamageType), String>;

    /// Execute a per-round combat hook returning bonus swings (clamped to `0..=4`).
    fn execute_combat_round_hook(
        &self,
        attacker: Entity,
        target: Entity,
        world: &mut World,
    ) -> Result<u8, String> {
        let _ = attacker;
        let _ = target;
        let _ = world;
        Ok(0)
    }

    /// Execute a regeneration tick hook allowing scripts to scale HP/Mana/Stamina gains.
    fn execute_regen_tick_hook(
        &self,
        entity: Entity,
        hp_gain: i32,
        mana_gain: i32,
        stamina_gain: i32,
        world: &mut World,
    ) -> Result<(i32, i32, i32), String> {
        let _ = entity;
        let _ = world;
        Ok((hp_gain, mana_gain, stamina_gain))
    }

    /// Execute a shop price/haggle hook allowing scripts to adjust asking or sellback prices.
    fn execute_haggle_hook(
        &self,
        buyer: Entity,
        shopkeeper: Entity,
        base_price: u64,
        is_buying: bool,
        world: &mut World,
    ) -> Result<u64, String> {
        let _ = buyer;
        let _ = shopkeeper;
        let _ = is_buying;
        let _ = world;
        Ok(base_price)
    }

    /// Execute a custom AI script for an NPC entity.
    fn execute_mob_ai(
        &self,
        script: &str,
        entity: Entity,
        world: &mut World,
    ) -> Result<Option<String>, String>;

    /// Execute a periodic pulse script for a room entity.
    fn execute_room_pulse(
        &self,
        script: &str,
        room: Entity,
        world: &mut World,
    ) -> Result<(), String> {
        let _ = script;
        let _ = room;
        let _ = world;
        Ok(())
    }

    /// Execute a say script when a player speaks in a room.
    fn execute_say_hook(
        &self,
        script_entity: Entity,
        speaker: Entity,
        message: &str,
        world: &mut World,
    ) -> Result<(), String>;

    /// Execute an active skill script.
    fn execute_use_skill(
        &self,
        script: &str,
        actor: Entity,
        target: Option<Entity>,
        world: &mut World,
    ) -> Result<(), String>;

    /// Execute a quest event hook (e.g. on_accept, on_complete, on_update).
    fn execute_quest_hook(
        &self,
        script: &str,
        player: Entity,
        quest_id: &str,
        world: &mut World,
    ) -> Result<(), String> {
        let _ = script;
        let _ = player;
        let _ = quest_id;
        let _ = world;
        Ok(())
    }

    /// Execute a dynamic skill/spell script.
    fn execute_script_skill(
        &self,
        script: &str,
        actor: Entity,
        args: &str,
        world: &mut World,
    ) -> Result<(), String> {
        let _ = script;
        let _ = actor;
        let _ = args;
        let _ = world;
        Ok(())
    }

    /// Execute an entity command script.
    fn execute_entity_command(
        &self,
        entity: Entity,
        script: &str,
        actor: Entity,
        args: &str,
        world: &mut World,
    ) -> Result<(), String> {
        let _ = entity;
        let _ = script;
        let _ = actor;
        let _ = args;
        let _ = world;
        Ok(())
    }

    /// Evaluate a script predicate returning boolean result.
    fn evaluate_script_predicate(
        &self,
        script: &str,
        actor: Entity,
        target_entity: Option<Entity>,
        world: &mut World,
    ) -> Result<bool, String> {
        let _ = script;
        let _ = actor;
        let _ = target_entity;
        let _ = world;
        Ok(true)
    }

    /// Reload a script AST cache, compiling or removing it.
    fn reload_script(&self, _rel_path: &str) -> Result<(), String> {
        Ok(())
    }
}

/// Interface for sending messages from the scripting layer to players/rooms.
pub trait MessageOutputBridge: Send + Sync {
    /// Send a direct message line to a specific connection/entity.
    fn send_to_entity(&self, entity: Entity, message: &str);

    /// Echo a message line to all occupants of a specific room.
    fn echo_to_room(&self, room: Entity, message: &str);

    /// Echo a message line to occupants of a specific room, excluding specified entities.
    fn echo_to_room_except(&self, room: Entity, message: &str, exclude: &[Entity]);
}

static SCRIPTING_BRIDGE: OnceLock<RwLock<Option<Arc<dyn ScriptingBridge>>>> = OnceLock::new();
static MESSAGE_BRIDGE: OnceLock<RwLock<Option<Arc<dyn MessageOutputBridge>>>> = OnceLock::new();

/// Register or replace the global scripting implementation.
pub fn register_scripting_bridge(bridge: Box<dyn ScriptingBridge>) {
    let arc_bridge: Arc<dyn ScriptingBridge> = bridge.into();
    let cell = SCRIPTING_BRIDGE.get_or_init(|| RwLock::new(None));
    let mut writer = cell.write().unwrap_or_else(|e| e.into_inner());
    *writer = Some(arc_bridge);
}

/// Register or replace the global messaging/broadcast implementation.
pub fn register_message_bridge(bridge: Box<dyn MessageOutputBridge>) {
    let arc_bridge: Arc<dyn MessageOutputBridge> = bridge.into();
    let cell = MESSAGE_BRIDGE.get_or_init(|| RwLock::new(None));
    let mut writer = cell.write().unwrap_or_else(|e| e.into_inner());
    *writer = Some(arc_bridge);
}

/// Retrieve the active scripting implementation Arc if set.
pub fn get_scripting_bridge() -> Option<Arc<dyn ScriptingBridge>> {
    SCRIPTING_BRIDGE.get().and_then(|cell| {
        let reader = cell.read().unwrap_or_else(|e| e.into_inner());
        reader.clone()
    })
}

/// Retrieve the active messaging implementation Arc if set.
pub fn get_message_bridge() -> Option<Arc<dyn MessageOutputBridge>> {
    MESSAGE_BRIDGE.get().and_then(|cell| {
        let reader = cell.read().unwrap_or_else(|e| e.into_inner());
        reader.clone()
    })
}

use crate::components::CommandRestrictions;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::RwLock;

/// Dynamic skill or spell registered by a script.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptSkill {
    pub id: String,
    pub name: String,
    pub short: String,
    pub command: Option<String>,
    pub is_spell: bool,
    pub topic: String,
    pub help_text: String,
    pub script: String,
    #[serde(default)]
    pub restrictions: CommandRestrictions,
}

/// Thread-safe registry for dynamically registered skills and spells.
#[derive(Debug, Clone, Default)]
pub struct DynamicSkillRegistry {
    pub skills: HashMap<String, ScriptSkill>,
    pub direct_commands: HashMap<String, String>, // lowercase command name -> skill id
    pub spells: HashMap<String, String>,          // lowercase spell name -> skill id
}

impl DynamicSkillRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, skill: ScriptSkill) {
        let id = skill.id.clone();
        if let Some(cmd) = &skill.command {
            let cmd_lower = cmd.to_lowercase();
            if skill.is_spell {
                self.spells.insert(cmd_lower, id.clone());
            } else {
                self.direct_commands.insert(cmd_lower, id.clone());
            }
        }
        self.skills.insert(id, skill);
    }

    pub fn find_direct_command_exact(&self, name: &str) -> Option<&ScriptSkill> {
        let name_lower = name.to_lowercase();
        self.direct_commands
            .get(&name_lower)
            .and_then(|id| self.skills.get(id))
    }

    pub fn find_direct_command(&self, name: &str) -> Option<&ScriptSkill> {
        let name_lower = name.to_lowercase();
        if let Some(id) = self.direct_commands.get(&name_lower) {
            return self.skills.get(id);
        }
        for (cmd, id) in &self.direct_commands {
            if cmd.starts_with(&name_lower) {
                return self.skills.get(id);
            }
        }
        None
    }

    pub fn find_spell_exact(&self, name: &str) -> Option<&ScriptSkill> {
        let name_lower = name.to_lowercase();
        self.spells
            .get(&name_lower)
            .and_then(|id| self.skills.get(id))
    }

    pub fn find_spell(&self, name: &str) -> Option<&ScriptSkill> {
        let name_lower = name.to_lowercase();
        if let Some(id) = self.spells.get(&name_lower) {
            return self.skills.get(id);
        }
        for (spell, id) in &self.spells {
            if spell.starts_with(&name_lower) {
                return self.skills.get(id);
            }
        }
        None
    }

    pub fn find_by_name_or_command_exact(&self, query: &str) -> Option<&ScriptSkill> {
        let q_lower = query.to_lowercase();
        if let Some(s) = self.find_direct_command_exact(&q_lower) {
            return Some(s);
        }
        if let Some(s) = self.find_spell_exact(&q_lower) {
            return Some(s);
        }
        self.skills
            .values()
            .find(|s| s.id.to_lowercase() == q_lower || s.name.to_lowercase() == q_lower)
    }

    pub fn find_by_name_or_command(&self, query: &str) -> Option<&ScriptSkill> {
        if let Some(s) = self.find_by_name_or_command_exact(query) {
            return Some(s);
        }
        let q_lower = query.to_lowercase();
        if let Some(s) = self.find_direct_command(&q_lower) {
            return Some(s);
        }
        if let Some(s) = self.find_spell(&q_lower) {
            return Some(s);
        }
        self.skills.values().find(|s| {
            s.id.to_lowercase().starts_with(&q_lower) || s.name.to_lowercase().starts_with(&q_lower)
        })
    }

    pub fn topics(&self) -> Vec<String> {
        let mut t: Vec<String> = self.skills.values().map(|s| s.topic.clone()).collect();
        t.sort();
        t.dedup();
        t
    }

    pub fn skills_for_topic(&self, topic: &str) -> Vec<&ScriptSkill> {
        self.skills
            .values()
            .filter(|s| s.topic.eq_ignore_ascii_case(topic))
            .collect()
    }
}

static DYNAMIC_SKILLS: OnceLock<RwLock<DynamicSkillRegistry>> = OnceLock::new();

pub fn register_dynamic_skill(skill: ScriptSkill) {
    if crate::is_builtin_skill_id(&skill.id)
        || skill
            .command
            .as_deref()
            .is_some_and(crate::is_builtin_skill_id)
    {
        return;
    }
    let max_dynamic = crate::game_rules().skills.max_dynamic_skills;
    let registry = DYNAMIC_SKILLS.get_or_init(|| RwLock::new(DynamicSkillRegistry::new()));
    let mut writer = registry.write().unwrap_or_else(|e| e.into_inner());
    if !writer.skills.contains_key(&skill.id) && writer.skills.len() >= max_dynamic {
        return;
    }
    writer.register(skill);
}

pub fn with_dynamic_skills<R>(f: impl FnOnce(&DynamicSkillRegistry) -> R) -> R {
    let registry = DYNAMIC_SKILLS.get_or_init(|| RwLock::new(DynamicSkillRegistry::new()));
    let reader = registry.read().unwrap_or_else(|e| e.into_inner());
    f(&reader)
}
