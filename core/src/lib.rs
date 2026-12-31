pub mod area_rename;
pub mod components;
pub mod content;
pub mod content_version;
pub mod dice;
pub mod format;
pub mod prompt;
pub mod regen;
pub mod resources;
pub mod rules;
pub mod script_dispatch;
pub mod scripting;
pub mod simulator;
pub mod systems;
pub mod targeting;
pub mod templates;
pub mod trie;
pub mod util;

pub use _hecs::Entity;

pub use components::{
    AccessLevel, ActiveEffect, ActiveScriptEffect, ActiveScriptEffects, ActiveStance, AffixMod,
    AffixModifiers, AffixNames, Age, Aliases, Alignment, Appearance, Armor, AttackTimer,
    AttackVerb, Attributes, BankAccount, Banker, ChannelPrefs, Class, CombatState, CombatStats,
    CommandRestrictions, Consumable, ConsumableKind, Corpse, DamageType, DbId, Deity, Description,
    Direction, Dirty, DrinkContainer, Durability, EXIT_HIDDEN, EXIT_IS_CLOSED, EXIT_IS_DOOR,
    EXIT_IS_LOCKED, EffectExpireCondition, EffectTemplate, EntityCommandDef, EntityCommands,
    Equipment, EquipmentSlot, Exit, ExitFlags, Experience, FactionMember, FactionStanding,
    FloorItems, Following, Formation, Friendly, Gender, Group, GroupInvite, GroupManager,
    GroupMember, GroupMemberInfo, GroupRole, Health, HolyLight, Immortal, Inventory, Item,
    ItemContainer, ItemFlags, ItemSkillRequirement, LastActivity, LastMessenger, LearnedGroups,
    LearnedRecipes, LearnedSkills, Level, Linkdead, LootMode, LootRule, MAX_SKILL_RANK,
    MultiClassInfo, Name, Npc, ObjectiveProgress, PORTAL_HIDDEN, PRACTICE_CAP_DEFAULT, PatrolRoute,
    PendingCast, PermanentItemAffects, Player, PlayerState, PortalExit, Position, PracticePoints,
    PrayerCooldown, QuestLog, QuestProgress, ROOM_NO_RECALL, ROOM_NO_TELEPORT_IN,
    ROOM_NO_TELEPORT_OUT, ROOM_PORTAL_IN, ROOM_PORTAL_OUT, ROOM_SAFE, ROOM_SILENT, Race,
    RecallRoom, Resistance, ResourceCost, RestState, Room, RoomAllowRevive, RoomExits,
    RoomFlagBits, RoomFlags, RoomKey, RoomPortals, RoomTags, ScriptParams, SetMembership,
    SetTracker, ShortDesc, SkillCooldowns, SkillDef, SkillType, Switched, Targeting,
    TemporaryEffect, TrainPoints, Trainer, UnarmedAttack, VoidRoom, Wallet, WanderBounds, Weapon,
    WeaponHands, WeaponRange, Wizin,
};
pub use components::{HaggleCooldown, LastRestock, PendingHaggle, ShopStock, Shopkeeper};
pub use prompt::PromptVars;
pub use resources::{Energy, Mana, Psi, Stamina, WorldName};
pub use rules::{
    CombatRules, CreationRules, DEFAULT_RULES_TOML, DeathRules, EconomyRules, GameRules,
    GroupRules, ProgressionRules, RegenRules, SkillRules, WorldRules, builtin_recall_skill,
    game_rules, is_builtin_skill_id, set_game_rules,
};
pub use scripting::{
    DynamicSkillRegistry, HitContext, MessageOutputBridge, ScriptSkill, ScriptingBridge,
    get_message_bridge, get_scripting_bridge, register_dynamic_skill, with_dynamic_skills,
};
pub use systems::activity::player_idle_secs;
pub use systems::ai::AiState;
pub use systems::area_reset::{
    AreaResetTracker, DEFAULT_RESET_INTERVAL_SECS, effective_reset_interval, run_area_reset_pulse,
    spawn_room_mob,
};
pub use systems::combat::{
    EFFECT_RECLAIM_GRACE, EFFECT_RESURRECTION_SICKNESS, HitResult, ReviveOptions, ReviveOutcome,
    SaveType, apply_equipment_durability_loss_percent, apply_reclaim_grace,
    apply_resurrection_sickness, clear_reclaim_grace, has_reclaim_grace, resolve_npc_kill_hooks,
    resurrection_sickness_penalty, revive_player_ghost, roll_saving_throw,
    scale_kill_xp_by_level_diff, spawn_corpse_loot, transition_combat_state,
};
pub use systems::crafting::{can_craft_recipe, craft_recipe};
pub use systems::faction::{
    adjust_faction_standing, adjust_faction_standing_with_propagation, handle_faction_kill,
};
pub use systems::group::{
    eligible_group_members_in_room, handle_group_accept, handle_group_disband,
    handle_group_formation, handle_group_invite, handle_group_kick, handle_group_leader,
    handle_group_leave, handle_group_loot, handle_player_disconnect_group,
    handle_player_login_group, run_formation_effects, run_group_cleanup,
};
pub use systems::multi_class::{calculate_multiclass_combat_stats, satisfies_prestige_gate};
pub use systems::player_state::{
    PlayerStateTrigger, run_player_state_decay, transition_player_state,
    try_transition_player_state,
};
pub use systems::prayer::{DeityEligibility, apply_prayer_effect, check_deity_eligibility};
pub use systems::quest::{
    abandon_quest, accept_quest, complete_quest, handle_explore_event, handle_kill_event,
    handle_talk_event, reconcile_gather_objectives,
};
pub use systems::room_pulse::{
    DEFAULT_ROOM_PULSE_INTERVAL_SECS, MAX_ROOM_PULSE_INTERVAL_SECS, MIN_ROOM_PULSE_INTERVAL_SECS,
    RoomPulseTracker, run_room_pulse,
};
pub use systems::shop::{
    CounterOutcome, DEFAULT_HAGGLE_COOLDOWN_SECS, DEFAULT_HAGGLE_FLOOR, DEFAULT_HAGGLE_ROUNDS,
    DEFAULT_INSULT_FLOOR, ShopParams, asking_price, base_price, charisma_bonus, charisma_of,
    evaluate_counter, haggle_floor, haggle_on_cooldown, init_stock, insult_threshold,
    pending_haggle_valid, reputation_multiplier, restock_shops, roll_count, sell_price,
    shop_buys_item, shopkeeper_in_room,
};
pub use systems::skill_gate::run_skill_gate_pulse;
pub use systems::skill_groups::{
    accessible_skills_for_character, calculate_creation_cp, class_available_standalone_skills,
    initial_skills_for_groups, rom_practice_gain, rom_practice_gain_with, try_improve_skill_on_use,
    try_improve_skill_with_roll, try_improve_skill_with_roll_and_rules, unlock_skills_for_level,
};
pub use systems::skill_use::{
    apply_skill_def_effect, apply_skill_effect, can_use_skill, deduct_resource_cost,
    get_modified_attributes, get_stat_bonus, is_skill_offensive, resolve_skill_targets,
    run_cooldown_decay, run_temporary_effect_decay,
};
pub use systems::stance::{StanceModifiers, get_active_stance, get_stance_modifiers};
pub use systems::time::{GameTime, Season, TimeConfig, TimeEvent, advance_time};
pub use systems::trigger::{ItemTriggers, TriggeredEffect, execute_triggered_effects};
pub use systems::weather::{
    ResolutionParams, WeatherState, get_effective_weather_effects, resolve_weather_weights,
    roll_modifier, roll_weather,
};
pub use targeting::{
    BroadcastVisibility, PerceivedVisibility, StealthState, TargetAction, TargetDenyReason,
    break_stealth_on_combat, break_stealth_on_move, check_targetable, entity_has_effect_flag,
    evaluate_visibility, stealth_state,
};
pub use templates::{
    ChannelDef, ChannelScope, ExitTemplate, FactionDef, FactionRank, PrestigeGate, RecipeDef,
    RecipeMaterial, RecipeResult, RecipeSkillReq, SocialDef, default_channel_defs,
    spawn_class_starting_items,
};
pub use util::{
    VOID_ROOM_KEY, can_see_wizin, collect_rooms_by_scope, effective_access_level, ensure_void_room,
    entities_in_room, get_entity_name, get_exits, get_name, get_pos_room, get_room_desc,
    get_room_name, get_short_desc, is_staff, is_void_isolated, is_void_room,
    resolve_original_entity, void_room,
};

use hecs as _hecs;

pub struct QueryOne<'a, Q: _hecs::Query>(_hecs::QueryOne<'a, Q>);

impl<'a, Q: _hecs::Query> QueryOne<'a, Q> {
    pub fn get(&mut self) -> Option<Q::Item<'_>> {
        self.0.get().ok()
    }

    pub fn with<R: _hecs::Query>(self) -> QueryOne<'a, _hecs::With<Q, R>> {
        QueryOne(self.0.with::<R>())
    }

    pub fn without<R: _hecs::Query>(self) -> QueryOne<'a, _hecs::Without<Q, R>> {
        QueryOne(self.0.without::<R>())
    }
}

pub struct World {
    inner: _hecs::World,
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl World {
    pub fn new() -> Self {
        Self {
            inner: _hecs::World::new(),
        }
    }

    pub fn spawn(&mut self, components: impl _hecs::DynamicBundle) -> Entity {
        self.inner.spawn(components)
    }

    pub fn deserialized_spawn(
        &mut self,
        entity_id: u32,
        components: impl _hecs::DynamicBundle,
    ) -> Entity {
        let entity = _hecs::Entity::from_bits(entity_id as u64 | (1 << 32)).unwrap();
        self.inner.spawn_at(entity, components);
        entity
    }

    pub fn deserialized_spawn_at(&mut self, entity: Entity, components: impl _hecs::DynamicBundle) {
        self.inner.spawn_at(entity, components);
    }

    pub fn reserve_entity(&self) -> Entity {
        self.inner.reserve_entity()
    }

    pub fn spawn_at(&mut self, entity: Entity, components: impl _hecs::DynamicBundle) {
        self.inner.spawn_at(entity, components);
    }

    pub fn despawn(&mut self, entity: Entity) -> Result<(), _hecs::NoSuchEntity> {
        self.inner.despawn(entity)
    }

    pub fn contains(&self, entity: Entity) -> bool {
        self.inner.contains(entity)
    }

    pub fn insert(
        &mut self,
        entity: Entity,
        components: impl _hecs::DynamicBundle,
    ) -> Result<(), _hecs::NoSuchEntity> {
        self.inner.insert(entity, components)
    }

    pub fn remove_one<T: _hecs::Component>(
        &mut self,
        entity: Entity,
    ) -> Result<T, _hecs::ComponentError> {
        self.inner.remove_one::<T>(entity)
    }

    pub fn query<Q: _hecs::Query>(&self) -> _hecs::QueryBorrow<'_, Q> {
        self.inner.query::<Q>()
    }

    pub fn query_one<Q: _hecs::Query>(
        &self,
        entity: Entity,
    ) -> Result<QueryOne<'_, Q>, _hecs::NoSuchEntity> {
        if !self.inner.contains(entity) {
            return Err(_hecs::NoSuchEntity);
        }
        Ok(QueryOne(self.inner.query_one::<Q>(entity)))
    }

    /// Returns `true` if `entity` is alive and has component `T`.
    pub fn has<T: _hecs::Component>(&self, entity: Entity) -> bool {
        self.query_one::<&T>(entity)
            .is_ok_and(|mut q| q.get().is_some())
    }

    pub fn clear(&mut self) {
        self.inner.clear();
    }

    pub fn len(&self) -> u32 {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}
