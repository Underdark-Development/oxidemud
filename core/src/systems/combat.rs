use crate::dice::DiceRoll;
use crate::systems::trigger::{execute_triggered_effects, process_triggers};
use crate::{
    Armor, CombatState, Corpse, DamageType, Direction, Entity, Equipment, EquipmentSlot, Friendly,
    Health, Inventory, LastActivity, LastMessenger, Level, LootRule, Name, Npc, Player,
    PlayerState, Position, RecallRoom, Resistance, RoomExits, Weapon, WeaponHands, World,
};

// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitResult {
    Hit,
    Crit,
    Miss,
    Aborted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveType {
    Fortitude,
    Reflex,
    Will,
}

impl SaveType {
    pub fn from_str_lossy(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "fort" | "fortitude" => Some(SaveType::Fortitude),
            "ref" | "reflex" => Some(SaveType::Reflex),
            "will" => Some(SaveType::Will),
            _ => None,
        }
    }
}

/// Roll and spawn an NPC template's loot table into a corpse entity's inventory.
pub fn spawn_corpse_loot(
    world: &mut World,
    corpse: Entity,
    mob_template_id: &str,
    mob_level: u8,
    templates: &crate::templates::TemplateRegistry,
) {
    let Some(mob_tmpl) = templates.get_mob(mob_template_id) else {
        return;
    };
    if mob_tmpl.loot.entries.is_empty() {
        return;
    }
    let spawns = crate::systems::loot::roll_loot(&mob_tmpl.loot, mob_level, templates);
    for spawn in spawns {
        for _ in 0..spawn.count.max(1) {
            if let Some(item) = crate::systems::loot::spawn_loot_item(world, &spawn, templates)
                && let Ok(mut q) = world.query_one::<&mut Inventory>(corpse)
                && let Some(inv) = q.get()
            {
                inv.0.push(item);
            }
        }
    }
}

/// Process kill quests and faction standing adjustments for all eligible player
/// group members in the killer's room. Returns `(player_entity, message)` pairs.
pub fn resolve_npc_kill_hooks(
    world: &mut World,
    attacker: Entity,
    mob_template_id: &str,
    templates: &crate::templates::TemplateRegistry,
) -> Vec<(Entity, String)> {
    let players_to_award: Vec<Entity> = crate::eligible_group_members_in_room(world, attacker)
        .into_iter()
        .filter(|&ent| {
            world
                .query_one::<&Player>(ent)
                .is_ok_and(|mut q| q.get().is_some())
        })
        .collect();

    let mut out = Vec::new();
    for player in players_to_award {
        for msg in crate::handle_kill_event(world, player, mob_template_id, templates) {
            out.push((player, msg));
        }
        for msg in crate::handle_faction_kill(world, player, mob_template_id, templates) {
            out.push((player, msg));
        }
    }
    out
}

/// Roll a d20 saving throw (`1d20 + base_save + ability_mod >= dc`).
pub fn roll_saving_throw(world: &World, target: Entity, save_type: SaveType, dc: i32) -> bool {
    let level = world
        .query_one::<&Level>(target)
        .ok()
        .and_then(|mut q| q.get().map(|l| l.0))
        .unwrap_or(1);
    let combat_stats = world
        .query_one::<&crate::CombatStats>(target)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let attrs = crate::get_modified_attributes(world, target);

    let (base_save, stat) = match save_type {
        SaveType::Fortitude => (
            combat_stats
                .map(|cs| cs.fort_save)
                .unwrap_or((level / 3) as i32),
            attrs.constitution,
        ),
        SaveType::Reflex => (
            combat_stats
                .map(|cs| cs.ref_save)
                .unwrap_or((level / 3) as i32),
            attrs.dexterity,
        ),
        SaveType::Will => (
            combat_stats
                .map(|cs| cs.will_save)
                .unwrap_or((level / 3) as i32),
            attrs.wisdom,
        ),
    };

    fastrand::i32(1..=20) + base_save + ability_mod(stat) >= dc
}

#[derive(Debug, Clone)]
pub struct CombatOutcome {
    pub attacker: Entity,
    /// May be despawned (killed) by the time the caller processes this.
    pub target: Entity,
    pub room: Entity,
    pub attacker_name: String,
    pub target_name: String,
    pub attacker_is_player: bool,
    pub target_is_player: bool,
    /// True if attacker is a `&Player` OR a staff-possessed (`&Switched`) NPC.
    pub attacker_is_controlled: bool,
    /// True if target is a `&Player` OR a staff-possessed (`&Switched`) NPC.
    pub target_is_controlled: bool,
    /// Custom unarmed/barehand verb metadata when attacking without a weapon.
    pub attack_verb: Option<crate::AttackVerb>,
    pub kind: CombatOutcomeKind,
}

#[derive(Debug, Clone)]
pub enum CombatOutcomeKind {
    Hit {
        damage: i32,
        damage_type: DamageType,
        unconscious: bool,
        is_crit: bool,
    },
    Miss,
    Killed {
        damage: i32,
        damage_type: DamageType,
        xp_gained: u64,
        corpse: Option<Entity>,
        mob_template_id: Option<String>,
        mob_level: u8,
        is_crit: bool,
        /// Original player entity if the slain target was a possessed (`Switched`) NPC.
        switched_original: Option<Entity>,
    },
    FleeSuccess {
        dest: Entity,
        moved: bool,
        direction: Option<Direction>,
    },
    FleeFail {
        attempts: u8,
    },
}

/// Calculate ability modifier: (stat - 10) / 2
fn ability_mod(stat: u8) -> i32 {
    (stat as i32 - 10) / 2
}

/// Returns the attacker's shield entity if they have one equipped.
fn get_shield(world: &World, entity: Entity) -> Option<Entity> {
    world
        .query_one::<&Equipment>(entity)
        .ok()
        .and_then(|mut q| {
            q.get()
                .and_then(|eq| eq.equipped(&EquipmentSlot::Shield).copied())
        })
}

/// Check if attacker is dual-wielding (non-broken one-handed weapon in Weapon slot
/// and non-broken weapon in Shield slot).
fn is_dual_wielding(world: &World, entity: Entity) -> bool {
    let Some((_, main_weapon)) = get_weapon_data(world, entity, EquipmentSlot::Weapon) else {
        return false;
    };
    if main_weapon.hands != WeaponHands::OneHand {
        return false;
    }

    get_weapon_data(world, entity, EquipmentSlot::Shield).is_some()
}

/// Get the equipped weapon entity and data for a given slot.
fn get_weapon_data(world: &World, entity: Entity, slot: EquipmentSlot) -> Option<(Entity, Weapon)> {
    let mut eq = world.query_one::<&Equipment>(entity).ok()?;
    let weapon_entity = *eq.get()?.equipped(&slot)?;
    if let Ok(mut dq) = world.query_one::<&crate::components::Durability>(weapon_entity)
        && let Some(dur) = dq.get()
        && dur.is_broken()
    {
        return None;
    }
    let weapon = world
        .query_one::<&Weapon>(weapon_entity)
        .ok()?
        .get()?
        .clone();
    Some((weapon_entity, weapon))
}

fn apply_durability_wear(dur: &mut crate::components::Durability) -> bool {
    if dur.is_broken() || dur.decay_rate <= 0.0 {
        return false;
    }
    if dur.decay_rate >= 1.0 {
        dur.damage(dur.decay_rate.round().clamp(1.0, u16::MAX as f32) as u16);
        return true;
    }
    if fastrand::f32() < dur.decay_rate {
        dur.damage(1);
        return true;
    }
    false
}

pub fn degrade_combat_durability(
    world: &mut World,
    attacker: Entity,
    target: Entity,
    weapon_slot: EquipmentSlot,
) {
    let mut attacker_degraded = false;
    if let Some((weapon_ent, _)) = get_weapon_data(world, attacker, weapon_slot)
        && let Ok(mut q) = world.query_one::<&mut crate::components::Durability>(weapon_ent)
        && let Some(dur) = q.get()
    {
        attacker_degraded = apply_durability_wear(dur);
    }
    if attacker_degraded
        && world
            .query_one::<&crate::Player>(attacker)
            .is_ok_and(|mut q| q.get().is_some())
    {
        let _ = world.insert(attacker, (crate::Dirty,));
    }

    let mut target_degraded = false;
    if let Ok(mut eq_q) = world.query_one::<&Equipment>(target)
        && let Some(eq) = eq_q.get()
    {
        for slot in &[
            EquipmentSlot::Torso,
            EquipmentSlot::Head,
            EquipmentSlot::Shield,
            EquipmentSlot::Legs,
        ] {
            if let Some(&armor_ent) = eq.equipped(slot)
                && let Ok(mut dur_q) =
                    world.query_one::<&mut crate::components::Durability>(armor_ent)
                && let Some(dur) = dur_q.get()
            {
                if dur.is_broken() {
                    continue;
                }
                target_degraded = apply_durability_wear(dur);
                break;
            }
        }
    }
    if target_degraded
        && world
            .query_one::<&crate::Player>(target)
            .is_ok_and(|mut q| q.get().is_some())
    {
        let _ = world.insert(target, (crate::Dirty,));
    }
}

/// Calculate AC for an entity.
pub fn calculate_ac(world: &World, entity: Entity) -> i32 {
    let level = world
        .query_one::<&Level>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or(Level(1));

    let dex = crate::get_modified_attributes(world, entity).dexterity;

    let armor = world
        .query_one::<&Armor>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or(Armor { base: 0, bonus: 0 });

    // Shield AC bonus (broken shields provide no protection)
    let shield_bonus = get_shield(world, entity)
        .and_then(|s| {
            let broken = world
                .query_one::<&crate::components::Durability>(s)
                .ok()
                .and_then(|mut q| q.get().map(|d| d.is_broken()))
                .unwrap_or(false);
            if broken {
                None
            } else {
                world
                    .query_one::<&Armor>(s)
                    .ok()
                    .and_then(|mut q| q.get().map(|a| a.total()))
            }
        })
        .unwrap_or(0);

    // Sum armor from non-broken equipped armor pieces (excluding Weapon/Shield)
    let mut equipped_armor = 0;
    if let Ok(mut eq_q) = world.query_one::<&Equipment>(entity)
        && let Some(eq) = eq_q.get()
    {
        for (slot, item_ent) in &eq.slots {
            if matches!(slot, EquipmentSlot::Weapon | EquipmentSlot::Shield) {
                continue;
            }
            let broken = world
                .query_one::<&crate::components::Durability>(*item_ent)
                .ok()
                .and_then(|mut q| q.get().map(|d| d.is_broken()))
                .unwrap_or(false);
            if !broken
                && let Ok(mut aq) = world.query_one::<&Armor>(*item_ent)
                && let Some(item_armor) = aq.get()
            {
                equipped_armor += item_armor.total();
            }
        }
    }

    let ac_modifier =
        crate::systems::skill_use::get_stat_bonus(world, entity, &["ac", "armor_class"]);
    let stance_ac = crate::systems::stance::get_stance_modifiers(world, entity).ac_delta;

    10 + level.0 as i32
        + ability_mod(dex)
        + armor.total()
        + equipped_armor
        + shield_bonus
        + ac_modifier
        + stance_ac
}

/// Calculate to-hit penalty for dual-wielding.
/// Main hand: -2, offhand: -4.
fn dual_wield_penalty(is_offhand: bool) -> i32 {
    if is_offhand { -4 } else { -2 }
}

/// Calculate damage for an attack from `attacker` against `target`.
/// `is_offhand` should be true for the offhand weapon when dual-wielding.
/// Returns (damage_amount, damage_type).
pub fn calculate_damage(
    world: &mut World,
    attacker: Entity,
    target: Entity,
    is_offhand: bool,
) -> (i32, DamageType) {
    let str = crate::get_modified_attributes(world, attacker).strength;

    let level = world
        .query_one::<&Level>(attacker)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or(Level(1));

    let str_mod = ability_mod(str);

    // Check for equipped weapon
    let slot = if is_offhand {
        EquipmentSlot::Shield
    } else {
        EquipmentSlot::Weapon
    };

    let weapon_damage = get_weapon_data(world, attacker, slot);

    let (mut final_dmg, mut final_type) = if let Some((_, ref wep)) = weapon_damage {
        let dice_damage = wep.damage_dice.roll();
        let str_bonus = if wep.is_two_handed() {
            // Two-handed: 1.5x str mod
            (str_mod as f32 * 1.5).round() as i32
        } else if is_offhand {
            // Offhand: 0.5x str mod
            (str_mod as f32 * 0.5).round() as i32
        } else {
            str_mod
        };
        let base = dice_damage + str_bonus;
        (base.max(1), wep.damage_type)
    } else {
        // Unarmed: use entity's UnarmedAttack component (default 1d4 bludgeon + str mod).
        let unarmed = world
            .query_one::<&crate::UnarmedAttack>(attacker)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .unwrap_or_default();
        let is_player = world
            .query_one::<&Player>(attacker)
            .is_ok_and(|mut q| q.get().is_some());
        let level_bonus = if is_player { level.0 as i32 / 5 } else { 0 };
        let base = unarmed.damage_dice.roll() + str_mod + level_bonus;
        (base.max(1), unarmed.damage_type)
    };

    if let Some(bridge) = crate::scripting::get_scripting_bridge()
        && let Ok((dmg, dtype)) =
            bridge.execute_combat_damage_hook(attacker, target, final_dmg, final_type, world)
    {
        final_dmg = dmg;
        final_type = dtype;
    }

    let mut dmg_modifier = crate::systems::skill_use::get_stat_bonus(world, attacker, &["damage"])
        + crate::systems::stance::get_stance_modifiers(world, attacker).damage_delta;

    // Weather damage modifiers (damage_fire, damage_lightning, ranged_attack)
    let room_opt = world
        .query_one::<&Position>(attacker)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room));

    if let Some(room) = room_opt
        && let Ok(mut q_ws) = world.query_one::<&crate::WeatherState>(room)
        && let Some(ws) = q_ws.get()
    {
        let weather_dmg_mod = ws.effects.get_damage_modifier(final_type.as_str());
        dmg_modifier += weather_dmg_mod;

        if let Some((_, ref wep)) = weapon_damage
            && wep.is_ranged()
            && let Some(val) = ws.effects.ranged_attack
        {
            dmg_modifier += val;
        }
    }

    final_dmg = (final_dmg + dmg_modifier).max(1);

    let sickness = resurrection_sickness_penalty(world, attacker);
    if sickness > 0.0 {
        final_dmg = ((final_dmg as f32) * (1.0 - sickness)).round().max(1.0) as i32;
    }

    (final_dmg, final_type)
}

/// Calculate to-hit value for attacker vs target. Returns HitResult.
/// `is_offhand` should be true for the offhand weapon when dual-wielding.
pub fn calculate_hit(
    world: &mut World,
    attacker: Entity,
    target: Entity,
    is_offhand: bool,
) -> HitResult {
    let mut hit_ctx = crate::scripting::HitContext {
        attacker,
        target,
        is_offhand,
        is_aborted: false,
        abort_reason: None,
        hit_modifier: 0,
        override_hit: None,
    };

    if let Some(bridge) = crate::scripting::get_scripting_bridge()
        && let Ok(ctx) = bridge.execute_combat_hit_hook(attacker, target, is_offhand, world)
    {
        hit_ctx = ctx;
    }

    if hit_ctx.is_aborted {
        if let Some(ref msg) = hit_ctx.abort_reason
            && let Some(msg_bridge) = crate::scripting::get_message_bridge()
        {
            let room = world
                .query_one::<&Position>(target)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room));
            if let Some(r) = room {
                msg_bridge.echo_to_room(r, msg);
            }
        }
        return HitResult::Aborted;
    }

    if let Some(override_val) = hit_ctx.override_hit {
        return if override_val {
            HitResult::Hit
        } else {
            HitResult::Miss
        };
    }

    let atk_level = world
        .query_one::<&Level>(attacker)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or(Level(1))
        .0 as i32;
    let atk_bab = world
        .query_one::<&crate::CombatStats>(attacker)
        .ok()
        .and_then(|mut q| q.get().map(|cs| cs.base_attack_bonus))
        .unwrap_or(atk_level);

    let str = crate::get_modified_attributes(world, attacker).strength;

    let ac = calculate_ac(world, target);

    let has_ambidexterity = world
        .query_one::<&crate::components::LearnedSkills>(attacker)
        .ok()
        .and_then(|mut q| q.get().map(|s| s.has("ambidexterity")))
        .unwrap_or(false);

    let dw_penalty = if is_dual_wielding(world, attacker) {
        let base_penalty = dual_wield_penalty(is_offhand);
        if has_ambidexterity {
            base_penalty / 2
        } else {
            base_penalty
        }
    } else {
        0
    };

    let roll = fastrand::i32(1..=20);
    if roll == 1 {
        return HitResult::Miss; // auto-miss
    }
    if roll == 20 {
        return HitResult::Crit; // auto-crit
    }

    let mut atk_modifier =
        crate::systems::skill_use::get_stat_bonus(world, attacker, &["attack", "hit", "to_hit"])
            + crate::systems::stance::get_stance_modifiers(world, attacker).attack_delta;

    // Weather ranged accuracy modifiers
    let room_opt = world
        .query_one::<&Position>(attacker)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room));

    if let Some(room) = room_opt
        && let Ok(mut q_ws) = world.query_one::<&crate::WeatherState>(room)
        && let Some(ws) = q_ws.get()
    {
        let slot = if is_offhand {
            EquipmentSlot::Shield
        } else {
            EquipmentSlot::Weapon
        };
        let is_ranged_wep = get_weapon_data(world, attacker, slot)
            .map(|(_, w)| w.is_ranged())
            .unwrap_or(false);

        if is_ranged_wep {
            if let Some(val) = ws.effects.ranged_accuracy {
                atk_modifier += val;
            }
            if let Some(pct) = ws.effects.ranged_accuracy_pct {
                atk_modifier += (roll * pct) / 100;
            }
        }
    }

    let dodge_modifier = crate::systems::skill_use::get_stat_bonus(world, target, &["dodge"]);
    let sickness = resurrection_sickness_penalty(world, attacker);
    let sickness_pen = if sickness > 0.0 {
        ((atk_bab + ability_mod(str)) as f32 * sickness).round() as i32 + 2
    } else {
        0
    };

    if roll + atk_bab + ability_mod(str) + dw_penalty + hit_ctx.hit_modifier + atk_modifier
        - sickness_pen
        >= ac + dodge_modifier
    {
        HitResult::Hit
    } else {
        HitResult::Miss
    }
}

/// Expire all active script effects on an entity matching a specified expiry condition.
pub fn expire_effects_by_condition(
    world: &mut World,
    entity: Entity,
    condition: crate::EffectExpireCondition,
) {
    let mut expired_msgs = Vec::new();
    if let Ok(mut q) = world.query_one::<&mut crate::ActiveScriptEffects>(entity)
        && let Some(active) = q.get()
    {
        let mut remaining = Vec::new();
        for effect in active.effects.drain(..) {
            if effect.expire_conditions.contains(&condition) {
                if let Some(msg) = effect.expire_message {
                    expired_msgs.push(msg);
                }
            } else {
                remaining.push(effect);
            }
        }
        active.effects = remaining;
    }

    if let Some(bridge) = crate::scripting::get_message_bridge() {
        for msg in expired_msgs {
            bridge.send_to_entity(entity, &msg);
        }
    }
}

pub fn transition_combat_state(world: &mut World, entity: Entity, new_state: CombatState) {
    let old_state = world
        .query_one::<&CombatState>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or(CombatState::NotInCombat);

    if old_state != new_state {
        let _ = world.insert(entity, (new_state.clone(),));

        if matches!(new_state, CombatState::Engaged { .. }) {
            crate::targeting::break_stealth_on_combat(world, entity);
        }

        if new_state == CombatState::NotInCombat {
            let _ = world.remove_one::<crate::AttackTimer>(entity);
            // Automatically expire any active script effects configured to expire on ExitCombat
            expire_effects_by_condition(world, entity, crate::EffectExpireCondition::ExitCombat);
            // Restart idle tracking from the moment combat ended for entities that track activity
            let tracks_activity = world
                .query_one::<&LastActivity>(entity)
                .ok()
                .and_then(|mut q| q.get().copied())
                .is_some();
            if tracks_activity {
                let _ = world.insert(entity, (LastActivity(std::time::Instant::now()),));
            }
        }
    }
}

fn apply_weapon_elemental_affix_damage(
    world: &mut World,
    attacker: Entity,
    target: Entity,
    slot: EquipmentSlot,
) -> (i32, bool, bool, u64, Option<Entity>) {
    let Some((weapon_ent, _)) = get_weapon_data(world, attacker, slot) else {
        return (0, false, false, 0, None);
    };
    let mods = world
        .query_one::<&crate::components::AffixModifiers>(weapon_ent)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let Some(mods) = mods else {
        return (0, false, false, 0, None);
    };

    let mut total_dmg = 0;
    let mut killed = false;
    let mut unconscious = false;
    let mut xp_gained: u64 = 0;
    let mut corpse = None;

    for m in &mods.0 {
        if let (Some(el), Some(dice_str)) = (&m.element, &m.dice)
            && let (Ok(dt), Ok(dice)) = (el.parse::<DamageType>(), dice_str.parse::<DiceRoll>())
        {
            let roll = dice.roll();
            let (d, k, u, xp, c) =
                apply_damage_with_triggers(world, attacker, target, roll, dt, false);
            total_dmg += d;
            if u {
                unconscious = true;
            }
            if k {
                killed = true;
                xp_gained = xp_gained.saturating_add(xp);
                if corpse.is_none() {
                    corpse = c;
                }
                break;
            }
        }
    }

    (total_dmg, killed, unconscious, xp_gained, corpse)
}

struct SwingContext {
    attacker: Entity,
    target: Entity,
    room: Entity,
    attacker_name: String,
    target_name: String,
    attacker_is_player: bool,
    target_is_player: bool,
    attacker_is_controlled: bool,
    target_is_controlled: bool,
}

/// Execute a single mainhand or offhand swing; returns `true` if the target is now down/dead.
fn execute_hand_swing(
    world: &mut World,
    ctx: &SwingContext,
    is_offhand: bool,
    outcomes: &mut Vec<CombatOutcome>,
) -> bool {
    let slot = if is_offhand {
        EquipmentSlot::Shield
    } else {
        EquipmentSlot::Weapon
    };
    let attack_verb = if get_weapon_data(world, ctx.attacker, slot).is_none() {
        let unarmed = world
            .query_one::<&crate::UnarmedAttack>(ctx.attacker)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .unwrap_or_default();
        let default_poss = if ctx.attacker_is_player {
            "their".to_string()
        } else {
            "its".to_string()
        };
        let possessive = world
            .query_one::<&crate::Gender>(ctx.attacker)
            .ok()
            .and_then(|mut q| q.get().map(|g| g.pronoun_possessive.clone()))
            .unwrap_or(default_poss);
        Some(crate::AttackVerb {
            verb_first: unarmed.verb_first,
            verb_third: unarmed.verb_third,
            instrument: unarmed.instrument,
            possessive,
        })
    } else {
        None
    };
    let hit_result = calculate_hit(world, ctx.attacker, ctx.target, is_offhand);
    match hit_result {
        HitResult::Hit | HitResult::Crit => {
            let is_crit = matches!(hit_result, HitResult::Crit);
            let (mut damage, damage_type) =
                calculate_damage(world, ctx.attacker, ctx.target, is_offhand);
            if is_crit {
                damage = damage.saturating_mul(2);
            }
            let mob_template_id = world
                .query_one::<&crate::Npc>(ctx.target)
                .ok()
                .and_then(|mut q| q.get().map(|n| n.template_id.clone()));
            let mob_level = world
                .query_one::<&crate::Level>(ctx.target)
                .ok()
                .and_then(|mut q| q.get().copied())
                .unwrap_or(crate::Level(1))
                .0;
            // Capture before apply_damage potentially despawns a slain NPC.
            let target_switched_original = world
                .query_one::<&crate::Switched>(ctx.target)
                .ok()
                .and_then(|mut q| q.get().map(|s| s.original_entity));

            let (mut final_damage, mut killed, mut unconscious, mut xp_gained, mut corpse) =
                apply_damage(world, ctx.attacker, ctx.target, damage, damage_type);
            if final_damage > 0 {
                degrade_combat_durability(world, ctx.attacker, ctx.target, slot);
                if !killed {
                    let (el_dmg, el_killed, el_unconscious, el_xp, el_corpse) =
                        apply_weapon_elemental_affix_damage(world, ctx.attacker, ctx.target, slot);
                    final_damage += el_dmg;
                    if el_unconscious {
                        unconscious = true;
                    }
                    if el_killed {
                        killed = true;
                        xp_gained = xp_gained.saturating_add(el_xp);
                        if corpse.is_none() {
                            corpse = el_corpse;
                        }
                    }
                }
                let kind = if killed {
                    CombatOutcomeKind::Killed {
                        damage: final_damage,
                        damage_type,
                        xp_gained,
                        corpse,
                        mob_template_id,
                        mob_level,
                        is_crit,
                        switched_original: target_switched_original,
                    }
                } else {
                    CombatOutcomeKind::Hit {
                        damage: final_damage,
                        damage_type,
                        unconscious,
                        is_crit,
                    }
                };
                outcomes.push(CombatOutcome {
                    attacker: ctx.attacker,
                    target: ctx.target,
                    room: ctx.room,
                    attacker_name: ctx.attacker_name.clone(),
                    target_name: ctx.target_name.clone(),
                    attacker_is_player: ctx.attacker_is_player,
                    target_is_player: ctx.target_is_player,
                    attacker_is_controlled: ctx.attacker_is_controlled,
                    target_is_controlled: ctx.target_is_controlled,
                    attack_verb,
                    kind,
                });
            }
            killed || unconscious
        }
        HitResult::Miss => {
            outcomes.push(CombatOutcome {
                attacker: ctx.attacker,
                target: ctx.target,
                room: ctx.room,
                attacker_name: ctx.attacker_name.clone(),
                target_name: ctx.target_name.clone(),
                attacker_is_player: ctx.attacker_is_player,
                target_is_player: ctx.target_is_player,
                attacker_is_controlled: ctx.attacker_is_controlled,
                target_is_controlled: ctx.target_is_controlled,
                attack_verb,
                kind: CombatOutcomeKind::Miss,
            });
            false
        }
        HitResult::Aborted => !world
            .query_one::<&Health>(ctx.target)
            .ok()
            .and_then(|mut q| q.get().map(|h| h.is_conscious()))
            .unwrap_or(false),
    }
}

/// Run one combat pulse for all entities with CombatState.
/// Returns one outcome per attack swing for the server layer to dispatch as messages.
pub fn run_combat_pulse(world: &mut World) -> Vec<CombatOutcome> {
    let attacker_ids: Vec<Entity> = {
        let mut q = world.query::<(Entity, (&CombatState, &Health, &Position))>();
        q.iter().map(|(raw, _)| raw).collect()
    };

    let mut outcomes = Vec::new();

    for attacker in attacker_ids {
        // Re-query current state & room so mutations from earlier swings in this pulse are observed.
        let Some(state) = world
            .query_one::<&CombatState>(attacker)
            .ok()
            .and_then(|mut q| q.get().cloned())
        else {
            continue;
        };
        if state == CombatState::NotInCombat {
            continue;
        }
        let Some(room) = world
            .query_one::<&Position>(attacker)
            .ok()
            .and_then(|mut q| q.get().map(|p| p.room))
        else {
            continue;
        };

        // Verify attacker still exists and is conscious
        let attacker_conscious = world
            .query_one::<&Health>(attacker)
            .ok()
            .and_then(|mut q| q.get().map(|h| h.is_conscious()))
            .unwrap_or(false);

        if !attacker_conscious {
            continue;
        }

        // Verify attacker is active and stand them up if sitting/resting
        let mut attacker_active = true;
        let mut attacker_should_stand = false;
        if let Ok(mut q_state) = world.query_one::<&PlayerState>(attacker)
            && let Some(state) = q_state.get()
        {
            match state {
                PlayerState::Dead
                | PlayerState::Stunned { .. }
                | PlayerState::Casting { .. }
                | PlayerState::Resting(crate::RestState::Sleeping)
                | PlayerState::Resting(crate::RestState::Unconscious)
                | PlayerState::Resting(crate::RestState::Dead) => {
                    attacker_active = false;
                }
                PlayerState::Resting(crate::RestState::Sitting)
                | PlayerState::Resting(crate::RestState::Resting) => {
                    attacker_should_stand = true;
                }
                PlayerState::Resting(crate::RestState::Standing) => {}
            }
        }
        if !attacker_active {
            continue;
        }
        if attacker_should_stand {
            let _ = crate::systems::player_state::try_transition_player_state(
                world,
                attacker,
                crate::systems::player_state::PlayerStateTrigger::Stand,
            );
        }

        match state {
            CombatState::NotInCombat => continue,
            CombatState::Engaged {
                target,
                round_started: _,
                stance: _,
            } => {
                // Verify target still exists and has Health
                if !world.has::<Health>(target) {
                    transition_combat_state(world, attacker, CombatState::NotInCombat);
                    continue;
                }

                // Verify same room
                let target_room = match world
                    .query_one::<&Position>(target)
                    .ok()
                    .and_then(|mut q| q.get().map(|p| p.room))
                {
                    Some(r) => r,
                    None => {
                        transition_combat_state(world, attacker, CombatState::NotInCombat);
                        continue;
                    }
                };

                if target_room != room {
                    // Target has left the room; update combat state to NotInCombat
                    transition_combat_state(world, attacker, CombatState::NotInCombat);
                    continue;
                }

                // Check if target is conscious
                let target_conscious = world
                    .query_one::<&Health>(target)
                    .ok()
                    .and_then(|mut q| q.get().map(|h| h.is_conscious()))
                    .unwrap_or(false);

                if !target_conscious {
                    transition_combat_state(world, attacker, CombatState::NotInCombat);
                    continue;
                }

                // Auto stand up the target if they are sitting/resting
                let mut target_should_stand = false;
                if let Ok(mut q_state) = world.query_one::<&PlayerState>(target)
                    && let Some(PlayerState::Resting(
                        crate::RestState::Sitting
                        | crate::RestState::Resting
                        | crate::RestState::Sleeping,
                    )) = q_state.get()
                {
                    target_should_stand = true;
                }
                if target_should_stand {
                    let _ = crate::systems::player_state::try_transition_player_state(
                        world,
                        target,
                        crate::systems::player_state::PlayerStateTrigger::Stand,
                    );
                }

                // Pre-fetch names before any potential despawn
                let attacker_name = world
                    .query_one::<&Name>(attacker)
                    .ok()
                    .and_then(|mut q| q.get().map(|n| n.to_string()))
                    .unwrap_or_else(|| "Someone".to_owned());
                let target_name = world
                    .query_one::<&Name>(target)
                    .ok()
                    .and_then(|mut q| q.get().map(|n| n.to_string()))
                    .unwrap_or_else(|| "Something".to_owned());
                let attacker_is_player = world
                    .query_one::<&Player>(attacker)
                    .is_ok_and(|mut q| q.get().is_some());
                let target_is_player = world
                    .query_one::<&Player>(target)
                    .is_ok_and(|mut q| q.get().is_some());
                let attacker_is_controlled = attacker_is_player
                    || world
                        .query_one::<&crate::Switched>(attacker)
                        .is_ok_and(|mut q| q.get().is_some());
                let target_is_controlled = target_is_player
                    || world
                        .query_one::<&crate::Switched>(target)
                        .is_ok_and(|mut q| q.get().is_some());

                // Auto-engage non-friendly NPCs that aren't already in combat
                let is_npc = world
                    .query_one::<&Npc>(target)
                    .is_ok_and(|mut q| q.get().is_some());
                let is_friendly = world
                    .query_one::<&Friendly>(target)
                    .is_ok_and(|mut q| q.get().is_some());
                if is_npc && !is_friendly {
                    let current_state = world
                        .query_one::<&CombatState>(target)
                        .ok()
                        .and_then(|mut q| q.get().cloned())
                        .unwrap_or(CombatState::NotInCombat);
                    if current_state == CombatState::NotInCombat {
                        let stance = crate::systems::stance::get_active_stance(world, target);
                        transition_combat_state(
                            world,
                            target,
                            CombatState::Engaged {
                                target: attacker,
                                round_started: std::time::Instant::now(),
                                stance,
                            },
                        );
                    }
                }

                // Weapon::speed / UnarmedAttack::speed attack cadence
                let base_pulse_secs = crate::game_rules().combat.pulse_secs.max(0.25);
                let swing_interval = get_weapon_data(world, attacker, EquipmentSlot::Weapon)
                    .map(|(_, w)| w.effective_speed().max(0.5))
                    .or_else(|| {
                        world
                            .query_one::<&crate::UnarmedAttack>(attacker)
                            .ok()
                            .and_then(|mut q| q.get().map(|u| u.speed.max(0.5)))
                    })
                    .unwrap_or(base_pulse_secs);
                let mut timer = world
                    .query_one::<&crate::AttackTimer>(attacker)
                    .ok()
                    .and_then(|mut q| q.get().map(|t| t.0))
                    .unwrap_or(swing_interval);
                if timer < swing_interval {
                    let _ = world.insert(attacker, (crate::AttackTimer(timer + base_pulse_secs),));
                    continue;
                }

                let swing_ctx = SwingContext {
                    attacker,
                    target,
                    room,
                    attacker_name,
                    target_name,
                    attacker_is_player,
                    target_is_player,
                    attacker_is_controlled,
                    target_is_controlled,
                };
                let bonus_swings = crate::scripting::get_scripting_bridge()
                    .and_then(|bridge| {
                        bridge
                            .execute_combat_round_hook(attacker, target, world)
                            .ok()
                    })
                    .unwrap_or(0)
                    .min(4);
                let max_swings = 2u8.saturating_add(bonus_swings);
                let mut swings = 0u8;
                while (timer >= swing_interval || swings < 1 + bonus_swings) && swings < max_swings
                {
                    if timer >= swing_interval {
                        timer -= swing_interval;
                    }
                    swings += 1;

                    if swings > 1 {
                        let still_ready = world
                            .query_one::<&Health>(target)
                            .ok()
                            .and_then(|mut q| q.get().map(|h| h.is_conscious()))
                            .unwrap_or(false)
                            && world
                                .query_one::<&Position>(target)
                                .ok()
                                .and_then(|mut q| q.get().map(|p| p.room == room))
                                .unwrap_or(false);
                        if !still_ready {
                            break;
                        }
                    }

                    let downed = execute_hand_swing(world, &swing_ctx, false, &mut outcomes);
                    if downed {
                        break;
                    }

                    // Offhand attack if dual-wielding and target is still conscious
                    let target_still_conscious = world
                        .query_one::<&Health>(target)
                        .ok()
                        .and_then(|mut q| q.get().map(|h| h.is_conscious()))
                        .unwrap_or(false);
                    if target_still_conscious
                        && is_dual_wielding(world, attacker)
                        && execute_hand_swing(world, &swing_ctx, true, &mut outcomes)
                    {
                        break;
                    }
                }
                let _ = world.insert(attacker, (crate::AttackTimer(timer + base_pulse_secs),));
            }
            CombatState::Fleeing { target, attempts } => {
                // Verify target still exists and is in the same room
                let is_valid_target = world.has::<Health>(target) && {
                    let target_room = world
                        .query_one::<&Position>(target)
                        .ok()
                        .and_then(|mut q| q.get().map(|p| p.room));
                    target_room == Some(room)
                };

                // Pre-fetch names
                let attacker_name = world
                    .query_one::<&Name>(attacker)
                    .ok()
                    .and_then(|mut q| q.get().map(|n| n.to_string()))
                    .unwrap_or_else(|| "Someone".to_owned());
                let target_name = world
                    .query_one::<&Name>(target)
                    .ok()
                    .and_then(|mut q| q.get().map(|n| n.to_string()))
                    .unwrap_or_else(|| "Something".to_owned());
                let attacker_is_player = world
                    .query_one::<&Player>(attacker)
                    .is_ok_and(|mut q| q.get().is_some());
                let target_is_player = world
                    .query_one::<&Player>(target)
                    .is_ok_and(|mut q| q.get().is_some());
                let attacker_is_controlled = attacker_is_player
                    || world
                        .query_one::<&crate::Switched>(attacker)
                        .is_ok_and(|mut q| q.get().is_some());
                let target_is_controlled = target_is_player
                    || world
                        .query_one::<&crate::Switched>(target)
                        .is_ok_and(|mut q| q.get().is_some());

                if !is_valid_target {
                    // Target has fled/died/left, so attacker succeeds in ending combat
                    transition_combat_state(world, attacker, CombatState::NotInCombat);
                    outcomes.push(CombatOutcome {
                        attacker,
                        target,
                        room,
                        attacker_name,
                        target_name,
                        attacker_is_player,
                        target_is_player,
                        attacker_is_controlled,
                        target_is_controlled,
                        attack_verb: None,
                        kind: CombatOutcomeKind::FleeSuccess {
                            dest: room,
                            moved: false,
                            direction: None,
                        },
                    });
                    continue;
                }

                // Flee check: d20 + dex_mod >= flee_dc
                let dex = crate::get_modified_attributes(world, attacker).dexterity;
                let dex_mod = (dex as i32 - 10) / 2;

                let roll = fastrand::i32(1..=20);
                let success = roll + dex_mod >= crate::game_rules().combat.flee_dc;

                let dest_opt = if success {
                    world
                        .query_one::<&RoomExits>(room)
                        .ok()
                        .and_then(|mut q| q.get().map(|e| e.0.clone()))
                        .and_then(|exits| {
                            let passable: Vec<_> = exits
                                .iter()
                                .filter(|e| !e.is_hidden() && !e.is_closed() && !e.is_locked())
                                .collect();
                            if passable.is_empty() {
                                None
                            } else {
                                let idx = fastrand::usize(..passable.len());
                                Some((passable[idx].dest, passable[idx].direction))
                            }
                        })
                } else {
                    None
                };

                if let Some((dest, dir)) = dest_opt {
                    let _ = world.insert(attacker, (Position::new(dest),));
                    transition_combat_state(world, attacker, CombatState::NotInCombat);
                    outcomes.push(CombatOutcome {
                        attacker,
                        target,
                        room,
                        attacker_name,
                        target_name,
                        attacker_is_player,
                        target_is_player,
                        attacker_is_controlled,
                        target_is_controlled,
                        attack_verb: None,
                        kind: CombatOutcomeKind::FleeSuccess {
                            dest,
                            moved: true,
                            direction: Some(dir),
                        },
                    });
                } else {
                    // Flee failed or no passable exit (dead-end / closed / locked): return to Engaged
                    let active_stance = crate::systems::stance::get_active_stance(world, attacker);
                    transition_combat_state(
                        world,
                        attacker,
                        CombatState::Engaged {
                            target,
                            round_started: std::time::Instant::now(),
                            stance: active_stance,
                        },
                    );

                    outcomes.push(CombatOutcome {
                        attacker,
                        target,
                        room,
                        attacker_name,
                        target_name,
                        attacker_is_player,
                        target_is_player,
                        attacker_is_controlled,
                        target_is_controlled,
                        attack_verb: None,
                        kind: CombatOutcomeKind::FleeFail {
                            attempts: attempts.saturating_add(1),
                        },
                    });
                }
            }
        }
    }

    outcomes
}

/// Apply damage to target, handling resistance, triggers, death, corpse, and XP.
/// Returns `(final_damage, killed, unconscious, xp_gained, corpse_entity)`.
/// On kill: spawns a corpse, grants XP to attacker, despawns the target.
/// `corpse_entity` is `Some(entity)` on kill, `None` otherwise.
pub fn apply_damage(
    world: &mut World,
    attacker: Entity,
    target: Entity,
    damage: i32,
    damage_type: DamageType,
) -> (i32, bool, bool, u64, Option<Entity>) {
    apply_damage_with_triggers(world, attacker, target, damage, damage_type, true)
}

pub fn apply_damage_with_triggers(
    world: &mut World,
    attacker: Entity,
    target: Entity,
    damage: i32,
    damage_type: DamageType,
    fire_triggers: bool,
) -> (i32, bool, bool, u64, Option<Entity>) {
    // Ghosts are already dead — prevent repeated death penalties / duplicate corpses.
    if world.query_one::<&PlayerState>(target).is_ok_and(|mut q| {
        q.get().is_some_and(|s| {
            matches!(
                s,
                PlayerState::Dead | PlayerState::Resting(crate::RestState::Dead)
            )
        })
    }) {
        return (0, false, false, 0, None);
    }

    // Check if target is Immortal
    if world
        .query_one::<&crate::components::Immortal>(target)
        .is_ok_and(|mut q| q.get().is_some())
    {
        return (0, false, false, 0, None);
    }

    // Apply resistance
    let final_damage = if let Ok(mut res) = world.query_one::<&Resistance>(target) {
        if let Some(r) = res.get() {
            r.apply(damage, &damage_type)
        } else {
            damage
        }
    } else {
        damage
    };

    if final_damage < 0 {
        let heal_amount = final_damage.saturating_neg();
        let healed = if let Ok(mut q) = world.query_one::<&mut Health>(target) {
            if let Some(hp) = q.get() {
                hp.heal(heal_amount);
                true
            } else {
                false
            }
        } else {
            false
        };
        if healed
            && world
                .query_one::<&crate::Player>(target)
                .is_ok_and(|mut q| q.get().is_some())
        {
            let _ = world.insert(target, (crate::Dirty,));
        }
        return (0, false, false, 0, None);
    }

    if final_damage == 0 {
        return (0, false, false, 0, None);
    }

    // Process & execute on_hit triggers on attacker and defender
    if fire_triggers {
        let atk_triggers = process_triggers(world, attacker, "on_hit");
        if !atk_triggers.is_empty() {
            let _ = execute_triggered_effects(world, attacker, Some(target), &atk_triggers);
        }
        let def_triggers = process_triggers(world, target, "on_hit");
        if !def_triggers.is_empty() {
            let _ = execute_triggered_effects(world, target, Some(attacker), &def_triggers);
        }
    }

    // Apply damage to target
    let (killed, unconscious) = {
        let mut q = match world.query_one::<&mut Health>(target) {
            Ok(q) => q,
            Err(_) => return (0, false, false, 0, None),
        };
        match q.get() {
            Some(hp) => {
                hp.damage(final_damage);
                let is_player = world
                    .query_one::<&crate::Player>(target)
                    .is_ok_and(|mut q| q.get().is_some());
                let killed = if is_player {
                    hp.is_truly_dead()
                } else {
                    hp.is_dead()
                };
                (killed, hp.is_unconscious())
            }
            None => return (0, false, false, 0, None),
        }
    };

    if world
        .query_one::<&crate::Player>(target)
        .is_ok_and(|mut q| q.get().is_some())
    {
        let _ = world.insert(target, (crate::Dirty,));
    }

    if killed && attacker != target {
        // Compute base XP before death
        let rules = crate::game_rules();
        let base_xp = world
            .query_one::<&Level>(target)
            .ok()
            .and_then(|mut q| q.get().copied())
            .map(|l| (l.0 as u64).saturating_pow(2) * rules.combat.kill_xp_base_factor)
            .unwrap_or(0);

        // Check if attacker is in a group and has members in the same room
        let mut group_members_in_room = Vec::new();
        let attacker_room = world
            .query_one::<&Position>(attacker)
            .ok()
            .and_then(|mut q| q.get().map(|p| p.room));

        if let Some(room) = attacker_room
            && let Ok(mut q_gm) = world.query_one::<&crate::GroupMember>(attacker)
            && let Some(gm) = q_gm.get()
        {
            let group_entity = gm.group_id;
            if let Ok(mut q_group) = world.query_one::<&crate::Group>(group_entity)
                && let Some(group) = q_group.get()
            {
                for member_info in &group.members {
                    if let Some(m_ent) = member_info.entity {
                        let m_room = world
                            .query_one::<&Position>(m_ent)
                            .ok()
                            .and_then(|mut q| q.get().map(|p| p.room));
                        let m_conscious = world
                            .query_one::<&Health>(m_ent)
                            .ok()
                            .and_then(|mut q| q.get().map(|h| h.is_conscious()))
                            .unwrap_or(false);
                        let m_dead_state = world
                            .query_one::<&PlayerState>(m_ent)
                            .ok()
                            .and_then(|mut q| {
                                q.get().map(|ps| {
                                    matches!(
                                        ps,
                                        PlayerState::Dead
                                            | PlayerState::Resting(crate::RestState::Dead)
                                    )
                                })
                            })
                            .unwrap_or(false);
                        if m_room == Some(room) && m_conscious && !m_dead_state {
                            group_members_in_room.push(m_ent);
                        }
                    }
                }
            }
        }

        let mut xp_gained: u64 = 0;

        if group_members_in_room.len() > 1 {
            let n = group_members_in_room.len();
            let group_bonus = 1.0
                + rules.groups.xp_bonus_per_member
                    * (n.min(rules.groups.xp_bonus_max_members) as f32);
            let total_xp = ((base_xp as f32) * group_bonus) as u64;
            let xp_share = total_xp / (n as u64);
            let victim_lvl = world
                .query_one::<&Level>(target)
                .ok()
                .and_then(|mut q| q.get().copied())
                .unwrap_or(Level(1))
                .0;

            for member in group_members_in_room {
                let member_lvl = world
                    .query_one::<&Level>(member)
                    .ok()
                    .and_then(|mut q| q.get().copied())
                    .unwrap_or(Level(1))
                    .0;
                let scaled_share =
                    scale_kill_xp_by_level_diff(xp_share, victim_lvl, member_lvl, &rules);
                let penalty_mult = world
                    .query_one::<&crate::components::MultiClassInfo>(member)
                    .ok()
                    .and_then(|mut q| q.get().map(|mc| mc.xp_penalty_multiplier()))
                    .unwrap_or(1.0);
                let member_xp = ((scaled_share as f32) * penalty_mult).round() as u64;

                let mut xp_updated = false;
                if let Ok(mut q) = world.query_one::<&mut crate::Experience>(member)
                    && let Some(xp) = q.get()
                {
                    xp.0 = xp.0.saturating_add(member_xp);
                    xp_updated = true;
                }
                if xp_updated {
                    let _ = world.insert(member, (crate::Dirty,));
                }

                if member == attacker {
                    xp_gained = member_xp;
                }
            }
        } else {
            // Solo XP
            let victim_lvl = world
                .query_one::<&Level>(target)
                .ok()
                .and_then(|mut q| q.get().copied())
                .unwrap_or(Level(1))
                .0;
            let attacker_lvl = world
                .query_one::<&Level>(attacker)
                .ok()
                .and_then(|mut q| q.get().copied())
                .unwrap_or(Level(1))
                .0;
            let scaled_xp = scale_kill_xp_by_level_diff(base_xp, victim_lvl, attacker_lvl, &rules);
            let penalty_mult = world
                .query_one::<&crate::components::MultiClassInfo>(attacker)
                .ok()
                .and_then(|mut q| q.get().map(|mc| mc.xp_penalty_multiplier()))
                .unwrap_or(1.0);
            xp_gained = ((scaled_xp as f32) * penalty_mult).round() as u64;

            let mut xp_updated = false;
            if let Ok(mut q) = world.query_one::<&mut crate::Experience>(attacker)
                && let Some(xp) = q.get()
            {
                xp.0 = xp.0.saturating_add(xp_gained);
                xp_updated = true;
            }
            if xp_updated {
                let _ = world.insert(attacker, (crate::Dirty,));
            }
        }

        let corpse = handle_death(world, target);

        (final_damage, true, false, xp_gained, corpse)
    } else if unconscious {
        handle_combatant_down(world, target);
        // Set player state to unconscious if they are a player
        if world
            .query_one::<&crate::Player>(target)
            .is_ok_and(|mut q| q.get().is_some())
        {
            let _ = crate::systems::player_state::try_transition_player_state(
                world,
                target,
                crate::systems::player_state::PlayerStateTrigger::Knockout,
            );
        }
        (final_damage, false, true, 0, None)
    } else {
        // Interrupt active spellcasting on taking damage (players and NPCs/mobs alike)
        if crate::game_rules().combat.interrupt_casting_on_damage
            && world
                .query_one::<&PlayerState>(target)
                .is_ok_and(|mut q| matches!(q.get(), Some(PlayerState::Casting { .. })))
            && crate::systems::player_state::try_transition_player_state(
                world,
                target,
                crate::systems::player_state::PlayerStateTrigger::Interrupt,
            )
            .is_ok()
            && let Some(bridge) = crate::scripting::get_message_bridge()
        {
            bridge.send_to_entity(target, "Your spellcasting is interrupted!");
            if let Some(room) = world
                .query_one::<&Position>(target)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
            {
                let target_name = world
                    .query_one::<&Name>(target)
                    .ok()
                    .and_then(|mut q| q.get().map(|n| n.to_string()))
                    .unwrap_or_else(|| "Something".to_owned());
                bridge.echo_to_room_except(
                    room,
                    &format!("{target_name}'s spellcasting is interrupted!\r\n"),
                    &[target],
                );
            }
        }

        // Auto-engage non-friendly NPCs that aren't already in combat
        let is_npc = world
            .query_one::<&Npc>(target)
            .is_ok_and(|mut q| q.get().is_some());
        let is_friendly = world
            .query_one::<&Friendly>(target)
            .is_ok_and(|mut q| q.get().is_some());
        if is_npc && !is_friendly {
            let current_state = world
                .query_one::<&CombatState>(target)
                .ok()
                .and_then(|mut q| q.get().cloned())
                .unwrap_or(CombatState::NotInCombat);
            if current_state == CombatState::NotInCombat {
                let stance = crate::systems::stance::get_active_stance(world, target);
                transition_combat_state(
                    world,
                    target,
                    CombatState::Engaged {
                        target: attacker,
                        round_started: std::time::Instant::now(),
                        stance,
                    },
                );
            }
        }

        (final_damage, false, false, 0, None)
    }
}

pub fn handle_combatant_down(world: &mut World, victim: Entity) {
    let room = match world
        .query_one::<&Position>(victim)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))
    {
        Some(r) => r,
        None => return,
    };

    let mut attackers = Vec::new();
    {
        let mut q = world.query::<(Entity, (&CombatState, &Position))>();
        for (e, (state, pos)) in q.iter() {
            let entity = e;
            if pos.room == room && state.target() == Some(victim) {
                attackers.push(entity);
            }
        }
    }

    for attacker in attackers {
        let mut next_target = None;
        {
            let mut q = world.query::<(Entity, (&CombatState, &Position, &Health))>();
            for (e, (state, pos, health)) in q.iter() {
                let potential_target = e;
                if pos.room == room
                    && potential_target != victim
                    && health.is_conscious()
                    && state.target() == Some(attacker)
                {
                    next_target = Some(potential_target);
                    break;
                }
            }
        }

        if let Some(target) = next_target {
            let stance = crate::systems::stance::get_active_stance(world, attacker);
            transition_combat_state(
                world,
                attacker,
                CombatState::Engaged {
                    target,
                    round_started: std::time::Instant::now(),
                    stance,
                },
            );
        } else {
            transition_combat_state(world, attacker, CombatState::NotInCombat);
        }
    }

    transition_combat_state(world, victim, CombatState::NotInCombat);
}

pub fn handle_death(world: &mut World, victim: Entity) -> Option<Entity> {
    let is_player = world
        .query_one::<&crate::Player>(victim)
        .is_ok_and(|mut q| q.get().is_some());
    let rules = crate::game_rules();

    if is_player && rules.death.death_durability_loss_percent > 0.0 {
        apply_equipment_durability_loss_percent(
            world,
            victim,
            rules.death.death_durability_loss_percent,
        );
    }

    let corpse = spawn_corpse(world, victim, None);

    handle_combatant_down(world, victim);

    if is_player {
        clear_reclaim_grace(world, victim);
        if rules.death.drop_inventory_on_death
            && let Ok(mut q) = world.query_one::<&mut Inventory>(victim)
            && let Some(inv) = q.get()
        {
            inv.0.clear();
        }

        if rules.death.drop_equipment_on_death
            && let Ok(mut q) = world.query_one::<&mut Equipment>(victim)
            && let Some(eq) = q.get()
        {
            eq.slots.clear();
        }

        let level = world
            .query_one::<&Level>(victim)
            .ok()
            .and_then(|mut q| q.get().copied())
            .unwrap_or(Level(1))
            .0;

        let mut death_xp_lost = 0u64;
        if let Ok(mut q) = world.query_one::<&mut crate::Experience>(victim)
            && let Some(xp) = q.get()
        {
            let current_xp = xp.0;
            let max_back = rules.death.xp_loss_max_levels_back;
            let min_level = level.saturating_sub(max_back).max(1);
            let cp = world
                .query_one::<&crate::LearnedGroups>(victim)
                .ok()
                .and_then(|mut q| q.get().map(|lg| lg.creation_points))
                .filter(|&c| c > 0)
                .unwrap_or(rules.progression.base_creation_points);
            let base_xp_current =
                crate::Experience::for_level_for_character(level, cp, 1.0, &rules);
            let base_xp_min =
                crate::Experience::for_level_for_character(min_level, cp, 1.0, &rules);
            let max_loss = base_xp_current.saturating_sub(base_xp_min);

            let loss = ((current_xp as f64) * rules.death.xp_loss_percent).round() as u64;
            let final_loss = loss.min(max_loss);
            death_xp_lost = final_loss;

            xp.0 = current_xp.saturating_sub(final_loss);
        }

        if death_xp_lost > 0
            && let Some(corpse_ent) = corpse
            && let Ok(mut q) = world.query_one::<&mut Corpse>(corpse_ent)
            && let Some(c) = q.get()
        {
            c.death_xp_lost = death_xp_lost;
        }

        if rules.death.death_mode == "temple_respawn" {
            if let Ok(mut q) = world.query_one::<&mut Health>(victim)
                && let Some(hp) = q.get()
            {
                hp.current = ((hp.max as f32 * rules.death.temple_respawn_hp_percent).round()
                    as i32)
                    .clamp(1, hp.max);
            }
            if let Ok(mut q) = world.query_one::<&mut crate::Mana>(victim)
                && let Some(mana) = q.get()
            {
                mana.current = ((mana.max as f32 * rules.death.temple_respawn_mana_percent).round()
                    as u16)
                    .min(mana.max);
            }
            if let Ok(mut q) = world.query_one::<&mut crate::Stamina>(victim)
                && let Some(stam) = q.get()
            {
                stam.current = ((stam.max as f32 * rules.death.temple_respawn_stamina_percent)
                    .round() as u16)
                    .min(stam.max);
            }
            let _ = crate::systems::player_state::try_transition_player_state(
                world,
                victim,
                crate::systems::player_state::PlayerStateTrigger::Stand,
            );
        } else {
            if let Ok(mut q) = world.query_one::<&mut Health>(victim)
                && let Some(hp) = q.get()
            {
                hp.current = 1;
            }

            let _ = crate::systems::player_state::try_transition_player_state(
                world,
                victim,
                crate::systems::player_state::PlayerStateTrigger::Die,
            );
        }
        let _ = world.remove_one::<LastMessenger>(victim);

        let current_room = world
            .query_one::<&Position>(victim)
            .ok()
            .and_then(|mut q| q.get().map(|p| p.room));

        // Dying in the Void must never eject the player: the corpse recall to
        // their bound town would be an escape route. They stay in the Void and
        // revive in place instead.
        let dest = if let Some(void_room) = current_room.filter(|&r| crate::is_void_room(world, r))
        {
            void_room
        } else {
            world
                .query_one::<&RecallRoom>(victim)
                .ok()
                .and_then(|mut q| q.get().map(|r| r.0))
                .or(current_room)
                .unwrap_or_else(|| crate::util::ensure_void_room(world))
        };

        let _ = world.insert(victim, (Position::new(dest), crate::Dirty));
    } else {
        // Record switched-mob death rebind so staff connections are never stranded
        // on despawned mobs when killed by skills, scripts, bleedout, or imm.kill.
        if let Some(orig) = world
            .query_one::<&crate::Switched>(victim)
            .ok()
            .and_then(|mut q| q.get().map(|s| s.original_entity))
        {
            record_switched_death_rebind(victim, orig);
        }
        // Despawn equipped item entities — they don't go on the corpse
        let equipped_items: Vec<Entity> = world
            .query_one::<&Equipment>(victim)
            .ok()
            .and_then(|mut q| q.get().map(|eq| eq.slots.iter().map(|(_, e)| *e).collect()))
            .unwrap_or_default();
        for entity in equipped_items {
            let _ = world.despawn(entity);
        }
        let _ = world.despawn(victim);
    }

    corpse
}

pub fn strip_item_db_ids_recursive(world: &mut World, entity: Entity, depth: usize) {
    if depth > 16 {
        return;
    }
    let _ = world.remove_one::<crate::components::DbId>(entity);
    let children = world
        .query_one::<&crate::components::ItemContainer>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|c| c.contents.clone()))
        .unwrap_or_default();
    for child in children {
        strip_item_db_ids_recursive(world, child, depth + 1);
    }
}

pub fn spawn_corpse(world: &mut World, victim: Entity, _killer: Option<Entity>) -> Option<Entity> {
    let is_player = world
        .query_one::<&crate::Player>(victim)
        .is_ok_and(|mut q| q.get().is_some());

    let rules = crate::game_rules();
    let inv = if !is_player || rules.death.drop_inventory_on_death {
        world
            .query_one::<&Inventory>(victim)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .unwrap_or_default()
    } else {
        Inventory::new()
    };

    let eq = if is_player && rules.death.drop_equipment_on_death {
        world
            .query_one::<&Equipment>(victim)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .unwrap_or_default()
    } else {
        Equipment::new()
    };

    // Strip DbId recursively from items placed into corpses so persisted
    // player item IDs are never aliased across owners.
    for &item in &inv.0 {
        strip_item_db_ids_recursive(world, item, 0);
    }
    for &(_, item) in &eq.slots {
        strip_item_db_ids_recursive(world, item, 0);
    }

    let pos = world
        .query_one::<&Position>(victim)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))?;

    let victim_name = world
        .query_one::<&Name>(victim)
        .ok()
        .and_then(|mut q| q.get().map(|n| n.to_string()))
        .unwrap_or_else(|| "Someone".to_owned());

    let corpse_name = Name::new(format!("Corpse of {victim_name}"));

    let (owner, owner_db_id, decay_secs, lootable_by) = if is_player {
        let db_id = world
            .query_one::<&crate::components::DbId>(victim)
            .ok()
            .and_then(|mut q| q.get().map(|d| d.0));
        let loot_rule = match rules
            .death
            .player_corpse_loot_rule
            .to_ascii_lowercase()
            .as_str()
        {
            "public" => LootRule::Public,
            "group" => LootRule::GroupOnly,
            _ => LootRule::OwnerOnly,
        };
        (
            Some(victim),
            db_id,
            rules.death.player_corpse_decay_secs,
            loot_rule,
        )
    } else {
        (
            None,
            None,
            rules.death.npc_corpse_decay_secs,
            LootRule::Public,
        )
    };

    let faction_id = world
        .query_one::<&crate::components::FactionMember>(victim)
        .ok()
        .and_then(|mut q| q.get().map(|f| f.faction_id.clone()));

    Some(world.spawn((
        Corpse {
            owner,
            owner_db_id,
            created_at: std::time::Instant::now(),
            decay_secs,
            lootable_by,
            faction_id,
            death_xp_lost: 0,
        },
        corpse_name,
        inv,
        eq,
        Position::new(pos),
    )))
}

/// Scale kill XP according to the level difference between defeated mob and player.
pub fn scale_kill_xp_by_level_diff(
    base_xp: u64,
    mob_level: u8,
    player_level: u8,
    rules: &crate::GameRules,
) -> u64 {
    let cb = &rules.combat;
    if !cb.kill_xp_level_diff_enabled || base_xp == 0 {
        return base_xp;
    }
    let diff = mob_level as i32 - player_level as i32;
    let mult = if diff > 0 {
        (1.0 + diff as f64 * cb.kill_xp_diff_bonus_per_level).min(cb.kill_xp_max_multiplier)
    } else if diff < 0 {
        let below = (-diff) as u8;
        if below >= cb.kill_xp_gray_con_diff {
            cb.kill_xp_gray_min_multiplier
        } else {
            (1.0 - below as f64 * cb.kill_xp_diff_penalty_per_level)
                .max(cb.kill_xp_gray_min_multiplier)
        }
    } else {
        1.0
    };
    ((base_xp as f64) * mult).round().max(0.0) as u64
}

pub const EFFECT_RECLAIM_GRACE: &str = "system:reclaim_grace";
pub const EFFECT_RESURRECTION_SICKNESS: &str = "system:resurrection_sickness";

pub fn apply_reclaim_grace(world: &mut World, entity: Entity, secs: u64) {
    if secs == 0 {
        return;
    }
    let mut effects = world
        .query_one::<&crate::ActiveScriptEffects>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();
    effects.add_or_replace(crate::ActiveScriptEffect {
        id: EFFECT_RECLAIM_GRACE.to_string(),
        display_name: "Spirit Grace".to_string(),
        source: EFFECT_RECLAIM_GRACE.to_string(),
        description: "Recently reclaimed; creatures ignore you until you act.".to_string(),
        remaining_secs: secs.min(u32::MAX as u64) as u32,
        expire_message: Some("Your spirit grace fades.".to_string()),
        affects_display: Some("spirit grace".to_string()),
        show_remaining_time: true,
        visible_in_affects: true,
        name_prefix: None,
        name_suffix: None,
        short_desc_override: None,
        visible_on_look: false,
        look_aura: None,
        expire_conditions: vec![],
        params: Default::default(),
    });
    let _ = world.insert(entity, (effects,));
}

pub fn clear_reclaim_grace(world: &mut World, entity: Entity) {
    if let Ok(mut q) = world.query_one::<&mut crate::ActiveScriptEffects>(entity)
        && let Some(effects) = q.get()
    {
        effects.remove(EFFECT_RECLAIM_GRACE);
    }
}

pub fn has_reclaim_grace(world: &World, entity: Entity) -> bool {
    world
        .query_one::<&crate::ActiveScriptEffects>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|e| e.has(EFFECT_RECLAIM_GRACE)))
        .unwrap_or(false)
}

pub fn apply_resurrection_sickness(world: &mut World, entity: Entity, secs: u64, penalty: f64) {
    if secs == 0 || penalty <= 0.0 {
        return;
    }
    let mut effects = world
        .query_one::<&crate::ActiveScriptEffects>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();
    let mut params = std::collections::HashMap::new();
    params.insert("penalty".to_string(), format!("{penalty:.4}"));
    effects.add_or_replace(crate::ActiveScriptEffect {
        id: EFFECT_RESURRECTION_SICKNESS.to_string(),
        display_name: "Resurrection Sickness".to_string(),
        source: EFFECT_RESURRECTION_SICKNESS.to_string(),
        description: "Weakened from returning without your body.".to_string(),
        remaining_secs: secs.min(u32::MAX as u64) as u32,
        expire_message: Some("Your resurrection sickness lifts.".to_string()),
        affects_display: Some("resurrection sickness".to_string()),
        show_remaining_time: true,
        visible_in_affects: true,
        name_prefix: None,
        name_suffix: None,
        short_desc_override: None,
        visible_on_look: false,
        look_aura: None,
        expire_conditions: vec![],
        params,
    });
    let _ = world.insert(entity, (effects,));
}

pub fn resurrection_sickness_penalty(world: &World, entity: Entity) -> f32 {
    world
        .query_one::<&crate::ActiveScriptEffects>(entity)
        .ok()
        .and_then(|mut q| {
            q.get().and_then(|effs| {
                effs.effects
                    .iter()
                    .find(|e| e.id == EFFECT_RESURRECTION_SICKNESS)
                    .and_then(|e| e.params.get("penalty")?.parse::<f32>().ok())
            })
        })
        .unwrap_or(0.0)
        .clamp(0.0, 0.75)
}

/// Reduce durability of all equipped items with a `Durability` component by `pct` (0.0..=1.0).
/// Returns the number of items degraded.
pub fn apply_equipment_durability_loss_percent(
    world: &mut World,
    entity: Entity,
    pct: f64,
) -> usize {
    if pct <= 0.0 {
        return 0;
    }
    let items: Vec<Entity> = world
        .query_one::<&Equipment>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|eq| eq.slots.iter().map(|(_, e)| *e).collect()))
        .unwrap_or_default();
    let mut degraded = 0usize;
    for item in items {
        if let Ok(mut q) = world.query_one::<&mut crate::components::Durability>(item)
            && let Some(dur) = q.get()
            && dur.current > 0
        {
            let loss = ((dur.max as f64) * pct).ceil().max(1.0) as u16;
            dur.current = dur.current.saturating_sub(loss);
            degraded += 1;
        }
    }
    if degraded > 0 {
        let _ = world.insert(entity, (crate::Dirty,));
    }
    degraded
}

/// Outcome of reviving a player ghost.
#[derive(Debug, Clone, Default)]
pub struct ReviveOutcome {
    pub xp_refunded: u64,
    pub durability_items_degraded: usize,
    pub corpse_despawned: bool,
}

/// Options controlling how a player ghost is revived.
#[derive(Debug, Clone, Copy)]
pub struct ReviveOptions {
    pub corpse: Option<Entity>,
    pub dest_room: Option<Entity>,
    pub xp_refund_percent: f64,
    pub hp_percent: f32,
    pub apply_sickness: bool,
    pub extra_durability_pct: f64,
}

/// Shared ghost revival helper used by `reclaim`, `revive`, and script `revive_ghost`.
pub fn revive_player_ghost(
    world: &mut World,
    ghost: Entity,
    opts: ReviveOptions,
) -> Result<ReviveOutcome, String> {
    let is_ghost = world
        .query_one::<&PlayerState>(ghost)
        .ok()
        .and_then(|mut q| q.get().map(|s| matches!(s, PlayerState::Dead)))
        .unwrap_or(false);
    if !is_ghost {
        return Err("Target is not a ghost.".to_string());
    }

    let mut outcome = ReviveOutcome::default();
    if let Some(corpse_ent) = opts.corpse {
        let xp_lost = world
            .query_one::<&Corpse>(corpse_ent)
            .ok()
            .and_then(|mut q| q.get().map(|c| c.death_xp_lost))
            .unwrap_or(0);
        if xp_lost > 0 && opts.xp_refund_percent > 0.0 {
            let refund = ((xp_lost as f64) * opts.xp_refund_percent.clamp(0.0, 1.0)).round() as u64;
            if refund > 0
                && let Ok(mut q) = world.query_one::<&mut crate::Experience>(ghost)
                && let Some(xp) = q.get()
            {
                xp.0 = xp.0.saturating_add(refund);
                outcome.xp_refunded = refund;
            }
        }
        // Restore any items still on the corpse back to the ghost before despawning it
        // so `revive_ghost` never destroys player gear or leaks item entities.
        let corpse_inv: Vec<Entity> = world
            .query_one::<&mut Inventory>(corpse_ent)
            .ok()
            .and_then(|mut q| q.get().map(|inv| std::mem::take(&mut inv.0)))
            .unwrap_or_default();
        let corpse_eq: Vec<(crate::EquipmentSlot, Entity)> = world
            .query_one::<&mut Equipment>(corpse_ent)
            .ok()
            .and_then(|mut q| q.get().map(|eq| std::mem::take(&mut eq.slots)))
            .unwrap_or_default();
        if !corpse_eq.is_empty() || !corpse_inv.is_empty() {
            let mut overflow = Vec::new();
            for (slot, item) in corpse_eq {
                let equipped = if let Ok(mut q) = world.query_one::<&mut Equipment>(ghost)
                    && let Some(eq) = q.get()
                {
                    if eq.equipped(&slot).is_none() {
                        eq.equip(slot, item);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !equipped {
                    overflow.push(item);
                }
            }
            let mut all_to_inv = corpse_inv;
            all_to_inv.extend(overflow);
            if !all_to_inv.is_empty() {
                if let Ok(mut q) = world.query_one::<&mut Inventory>(ghost)
                    && let Some(inv) = q.get()
                {
                    inv.0.extend(all_to_inv);
                } else if let Some(room) = world
                    .query_one::<&Position>(corpse_ent)
                    .ok()
                    .and_then(|mut q| q.get().map(|p| p.room))
                    && let Ok(mut q) = world.query_one::<&mut crate::FloorItems>(room)
                    && let Some(floor) = q.get()
                {
                    floor.0.extend(all_to_inv);
                }
            }
            let _ = world.insert(ghost, (crate::Dirty,));
        }
        let _ = world.despawn(corpse_ent);
        outcome.corpse_despawned = true;
    }

    if let Some(room) = opts.dest_room {
        let _ = world.insert(ghost, (Position::new(room),));
    }

    if let Ok(mut q) = world.query_one::<&mut Health>(ghost)
        && let Some(hp) = q.get()
    {
        hp.current = ((hp.max as f32 * opts.hp_percent).round() as i32).clamp(1, hp.max);
    }

    if opts.apply_sickness {
        let d = &crate::game_rules().death;
        apply_resurrection_sickness(
            world,
            ghost,
            d.revive_sickness_secs,
            d.revive_sickness_penalty_percent,
        );
    }

    if opts.extra_durability_pct > 0.0 {
        outcome.durability_items_degraded =
            apply_equipment_durability_loss_percent(world, ghost, opts.extra_durability_pct);
    }

    let _ = crate::try_transition_player_state(
        world,
        ghost,
        crate::systems::player_state::PlayerStateTrigger::Revive,
    );
    let _ = world.insert(ghost, (crate::Dirty,));
    Ok(outcome)
}

/// Queue of `(dead_switched_mob, original_staff_entity)` pairs recorded by
/// `handle_death` when a possessed mob dies outside the melee combat loop.
static SWITCHED_DEATH_REBINDS: std::sync::OnceLock<std::sync::Mutex<Vec<(Entity, Entity)>>> =
    std::sync::OnceLock::new();

fn record_switched_death_rebind(dead_mob: Entity, original_player: Entity) {
    let mut queue = SWITCHED_DEATH_REBINDS
        .get_or_init(|| std::sync::Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    queue.push((dead_mob, original_player));
}

/// Drain all pending `(dead_switched_mob, original_staff_entity)` rebinds recorded
/// when possessed mobs died during skills, scripts, bleedout, or `imm.kill`.
pub fn drain_switched_death_rebinds() -> Vec<(Entity, Entity)> {
    let Some(lock) = SWITCHED_DEATH_REBINDS.get() else {
        return Vec::new();
    };
    let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *queue)
}

/// Grant XP to the attacker based on victim level.
pub fn grant_xp(world: &mut World, attacker: Entity, victim: Entity) {
    let rules = crate::game_rules();
    let victim_level = world
        .query_one::<&Level>(victim)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or(Level(1))
        .0;
    let attacker_level = world
        .query_one::<&Level>(attacker)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or(Level(1))
        .0;

    let base_xp = (victim_level as u64).saturating_pow(2) * rules.combat.kill_xp_base_factor;
    let mut xp_gain = scale_kill_xp_by_level_diff(base_xp, victim_level, attacker_level, &rules);

    let penalty_mult = world
        .query_one::<&crate::components::MultiClassInfo>(attacker)
        .ok()
        .and_then(|mut q| q.get().map(|mc| mc.xp_penalty_multiplier()))
        .unwrap_or(1.0);
    xp_gain = ((xp_gain as f32) * penalty_mult).round() as u64;

    if let Ok(mut q) = world.query_one::<&mut crate::Experience>(attacker)
        && let Some(xp) = q.get()
    {
        xp.0 = xp.0.saturating_add(xp_gain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Attributes, Experience, Name, PlayerState};

    fn setup_world() -> (World, Entity, Entity) {
        let mut world = World::new();
        let room = world.spawn(());
        let attacker = world.spawn((
            Position::new(room),
            Health::new(100),
            Attributes::default(),
            Level(5),
            CombatState::Engaged {
                target: hecs::Entity::from_bits(0x0000_0001_0000_0002).unwrap(),
                round_started: std::time::Instant::now(),
                stance: None,
            },
            Experience::default(),
            Name::new("Attacker"),
        ));
        let target = world.spawn((
            Position::new(room),
            Health::new(50),
            Attributes::default(),
            Level(3),
            Name::new("Target"),
        ));
        // Fix CombatState to point to actual target
        world
            .insert(
                attacker,
                (CombatState::Engaged {
                    target,
                    round_started: std::time::Instant::now(),
                    stance: None,
                },),
            )
            .unwrap();
        (world, attacker, target)
    }

    #[test]
    fn test_calculate_ac() {
        let mut world = World::new();
        let room = world.spawn(());
        let entity = world.spawn((
            Position::new(room),
            Health::new(100),
            Attributes::default(),
            Level(1),
        ));
        let ac = calculate_ac(&world, entity);
        // 10 + 1 (level) + 0 (dex 10) + 0 (armor) = 11
        assert_eq!(ac, 11);
    }

    #[test]
    fn test_calculate_ac_with_armor() {
        let mut world = World::new();
        let room = world.spawn(());
        let entity = world.spawn((
            Position::new(room),
            Health::new(100),
            Attributes::new(10, 14, 10, 10, 10, 10),
            Level(5),
            Armor { base: 10, bonus: 2 },
        ));
        let ac = calculate_ac(&world, entity);
        // 10 + 5 (level) + 2 (dex 14) + 12 (armor) = 29
        assert_eq!(ac, 29);
    }

    #[test]
    fn test_ability_mod() {
        assert_eq!(ability_mod(10), 0);
        assert_eq!(ability_mod(14), 2);
        assert_eq!(ability_mod(18), 4);
        assert_eq!(ability_mod(8), -1);
        assert_eq!(ability_mod(3), -3);
    }

    #[test]
    fn test_combat_pulse_no_crash() {
        let (mut world, _attacker, _target) = setup_world();
        // Just run the pulse — should not crash
        run_combat_pulse(&mut world);
    }

    #[test]
    fn test_spawn_corpse_transfers_inventory() {
        let mut world = World::new();
        let room = world.spawn(());
        let item = world.spawn(());
        let victim = world.spawn((
            Position::new(room),
            Health::new(1),
            Inventory(vec![item]),
            Equipment::new(),
            crate::Player::new(1),
            crate::components::DbId(42),
        ));
        spawn_corpse(&mut world, victim, None);
        // Corpse should exist in the same room
        let mut q = world.query::<(&Corpse, &Position)>();
        let mut iter = q.iter();
        let (corpse, pos) = iter.next().unwrap();
        assert_eq!(pos.room, room);
        assert_eq!(corpse.owner_db_id, Some(42));
        assert_eq!(corpse.owner, Some(victim));
    }

    #[test]
    fn test_flee_attempt() {
        let mut world = World::new();
        let room = world.spawn(());
        let attacker = world.spawn((
            Position::new(room),
            Health::new(100),
            Attributes::new(10, 18, 10, 10, 10, 10),
            Level(5),
            CombatState::Fleeing {
                target: hecs::Entity::from_bits(0x0000_0001_0000_0002).unwrap(),
                attempts: 0,
            },
            Name::new("Attacker"),
        ));
        let target = world.spawn((
            Position::new(room),
            Health::new(50),
            Attributes::default(),
            Level(3),
            Name::new("Target"),
        ));
        // Update Fleeing state to point to actual target
        world
            .insert(
                attacker,
                (CombatState::Fleeing {
                    target,
                    attempts: 0,
                },),
            )
            .unwrap();

        // Run combat pulse
        let outcomes = run_combat_pulse(&mut world);

        let state = world
            .query_one::<&CombatState>(attacker)
            .unwrap()
            .get()
            .cloned()
            .unwrap();

        assert!(matches!(
            state,
            CombatState::NotInCombat | CombatState::Engaged { .. }
        ));
        assert!(!outcomes.is_empty());
    }

    #[test]
    fn test_mob_fight_back() {
        let mut world = World::new();
        let room = world.spawn(());

        let player = world.spawn((
            Position::new(room),
            Health::new(100),
            Attributes::default(),
            Level(5),
            CombatState::NotInCombat,
            crate::Player::new(1),
            Name::new("Player"),
        ));

        let mob = world.spawn((
            Position::new(room),
            Health::new(100),
            Attributes::default(),
            Level(5),
            CombatState::NotInCombat,
            crate::Npc::new("goblin"),
            Name::new("Goblin"),
        ));

        let player_stance = crate::systems::stance::get_active_stance(&world, player);
        transition_combat_state(
            &mut world,
            player,
            CombatState::Engaged {
                target: mob,
                round_started: std::time::Instant::now(),
                stance: player_stance,
            },
        );

        // First pulse: player attacks, mob auto-engages via apply_damage
        let _outcomes = run_combat_pulse(&mut world);

        // The mob should have been auto-engaged by apply_damage
        let mob_state = world
            .query_one::<&CombatState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(mob_state, CombatState::Engaged { target, .. } if target == player));

        // Second pulse: mob attacks back
        let outcomes = run_combat_pulse(&mut world);
        let mob_attacked = outcomes
            .iter()
            .any(|o| o.attacker == mob && o.target == player);
        assert!(mob_attacked, "Mob did not attack the player!");
    }

    #[test]
    fn test_combat_target_switching() {
        let mut world = World::new();
        let room = world.spawn(());

        let player_a = world.spawn((
            Position::new(room),
            Health::new(100),
            Attributes::default(),
            Level(5),
            CombatState::NotInCombat,
            crate::Player::new(1),
            Name::new("PlayerA"),
        ));

        let player_b = world.spawn((
            Position::new(room),
            Health::new(100),
            Attributes::default(),
            Level(5),
            CombatState::NotInCombat,
            crate::Player::new(2),
            Name::new("PlayerB"),
        ));

        let mob = world.spawn((
            Position::new(room),
            Health::new(100),
            Attributes::default(),
            Level(5),
            CombatState::NotInCombat,
            crate::Npc::new("goblin"),
            Name::new("Goblin"),
        ));

        // Mob targets Player A. Player A targets Mob. Player B targets Mob.
        transition_combat_state(
            &mut world,
            mob,
            CombatState::Engaged {
                target: player_a,
                round_started: std::time::Instant::now(),
                stance: None,
            },
        );
        transition_combat_state(
            &mut world,
            player_a,
            CombatState::Engaged {
                target: mob,
                round_started: std::time::Instant::now(),
                stance: None,
            },
        );
        transition_combat_state(
            &mut world,
            player_b,
            CombatState::Engaged {
                target: mob,
                round_started: std::time::Instant::now(),
                stance: None,
            },
        );

        // Player A goes down
        handle_combatant_down(&mut world, player_a);

        // Player A should be NotInCombat
        let state_a = world
            .query_one::<&CombatState>(player_a)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert_eq!(state_a, CombatState::NotInCombat);

        // Mob should now target Player B
        let mob_state = world
            .query_one::<&CombatState>(mob)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(mob_state, CombatState::Engaged { target, .. } if target == player_b));
    }

    #[test]
    fn test_combat_end_refreshes_last_activity() {
        let mut world = World::new();
        let stale =
            crate::LastActivity(std::time::Instant::now() - std::time::Duration::from_secs(300));
        let player = world.spawn((CombatState::NotInCombat, stale));

        let old_idle = crate::player_idle_secs(&world, player);
        assert!(old_idle >= 300);

        transition_combat_state(
            &mut world,
            player,
            CombatState::Engaged {
                target: player,
                round_started: std::time::Instant::now(),
                stance: None,
            },
        );
        transition_combat_state(&mut world, player, CombatState::NotInCombat);

        let fresh_idle = crate::player_idle_secs(&world, player);
        assert!(fresh_idle < 300);
        assert_eq!(fresh_idle, 0);
    }

    #[test]
    fn test_combat_end_does_not_stamp_mobs_without_activity() {
        let mut world = World::new();
        let mob = world.spawn((CombatState::NotInCombat, crate::Npc::new("goblin")));
        transition_combat_state(&mut world, mob, CombatState::NotInCombat);
        let has_activity = world
            .query_one::<&crate::LastActivity>(mob)
            .ok()
            .and_then(|mut q| q.get().copied())
            .is_some();
        assert!(!has_activity);
    }

    #[test]
    fn test_player_death_loop() {
        let mut world = World::new();
        let spawn_room = world.spawn(());
        let recall_room = world.spawn(());

        let item = world.spawn(());
        let messenger = world.spawn(());
        let player = world.spawn((
            Position::new(spawn_room),
            Health::new(100),
            Attributes::default(),
            Level(5),
            CombatState::NotInCombat,
            crate::Player::new(1),
            Name::new("Player"),
            Inventory(vec![item]),
            Equipment::new(),
            RecallRoom(recall_room),
            LastMessenger(messenger),
        ));

        // Player dies
        let corpse = handle_death(&mut world, player).expect("corpse should spawn");

        // Corpse checks
        let corpse_comp = world
            .query_one::<&Corpse>(corpse)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert_eq!(corpse_comp.owner, Some(player));
        assert_eq!(corpse_comp.decay_secs, 1800);
        assert_eq!(corpse_comp.lootable_by, LootRule::OwnerOnly);

        // Player checks
        let hp = world
            .query_one::<&Health>(player)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert_eq!(hp.current, 1);

        let pos = world
            .query_one::<&Position>(player)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert_eq!(pos.room, recall_room);

        let state = world
            .query_one::<&PlayerState>(player)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert!(matches!(state, PlayerState::Dead));

        assert!(
            world
                .query_one::<&LastMessenger>(player)
                .unwrap()
                .get()
                .is_none()
        );
    }

    #[test]
    fn test_player_death_in_void_stays_in_void() {
        use crate::util::ensure_void_room;

        let mut world = World::new();
        let void_room = ensure_void_room(&mut world);
        let recall_room = world.spawn(());

        let item = world.spawn(());
        let player = world.spawn((
            Position::new(void_room),
            Health::new(100),
            Attributes::default(),
            Level(5),
            CombatState::NotInCombat,
            crate::Player::new(1),
            Name::new("Player"),
            Inventory(vec![item]),
            Equipment::new(),
            RecallRoom(recall_room),
        ));

        let _corpse = handle_death(&mut world, player);

        let pos = world
            .query_one::<&Position>(player)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert_eq!(
            pos.room, void_room,
            "death in the Void must not recall the player to their bound town"
        );
    }

    #[test]
    fn test_npc_death_at_zero_hp() {
        let mut world = World::new();
        let room = world.spawn(());

        let player = world.spawn((
            Position::new(room),
            Health::new(100),
            Attributes::default(),
            Level(1),
            CombatState::NotInCombat,
            crate::Player::new(1),
            Name::new("Player"),
            crate::Experience(0),
        ));

        let npc = world.spawn((
            Position::new(room),
            Health::new(10),
            Attributes::default(),
            Level(1),
            CombatState::NotInCombat,
            crate::Npc::new("river_rat"),
            Name::new("River Rat"),
        ));

        // Apply 10 damage to NPC, reducing health to 0
        let (final_damage, killed, unconscious, xp_gained, corpse) =
            apply_damage(&mut world, player, npc, 10, DamageType::Bludgeon);

        assert!(!unconscious);

        assert_eq!(final_damage, 10);
        assert!(killed);
        assert!(xp_gained > 0);
        assert!(corpse.is_some());

        // Verify NPC is despawned
        assert!(world.query_one::<&Health>(npc).is_err());

        // Verify player gained XP
        let xp = world
            .query_one::<&crate::Experience>(player)
            .unwrap()
            .get()
            .unwrap()
            .0;
        assert_eq!(xp, xp_gained);
    }

    #[test]
    fn test_effective_speed() {
        use crate::components::{Weapon, WeaponHands};
        use crate::dice::DiceRoll;
        let one_handed_wep = Weapon {
            damage_dice: DiceRoll::new(1, 6, 0),
            damage_type: DamageType::Slash,
            speed: 2.0,
            range: crate::components::WeaponRange::Melee,
            hands: WeaponHands::OneHand,
        };
        assert_eq!(one_handed_wep.effective_speed(), 2.0);

        let two_handed_wep = Weapon {
            damage_dice: DiceRoll::new(2, 6, 0),
            damage_type: DamageType::Slash,
            speed: 2.0,
            range: crate::components::WeaponRange::Melee,
            hands: WeaponHands::TwoHand,
        };
        assert_eq!(two_handed_wep.effective_speed(), 2.4); // 2.0 * 1.2
    }

    #[test]
    fn test_ambidexterity_mitigation() {
        // Check dual wield penalty with vs without Ambidexterity
        let penalty_with_main = {
            let has_ambidexterity = true;
            let base_penalty = dual_wield_penalty(false); // main hand
            if has_ambidexterity {
                base_penalty / 2
            } else {
                base_penalty
            }
        };
        let penalty_without_main = {
            let has_ambidexterity = false;
            let base_penalty = dual_wield_penalty(false); // main hand
            if has_ambidexterity {
                base_penalty / 2
            } else {
                base_penalty
            }
        };
        assert_eq!(penalty_with_main, -1);
        assert_eq!(penalty_without_main, -2);

        let penalty_with_off = {
            let has_ambidexterity = true;
            let base_penalty = dual_wield_penalty(true); // off hand
            if has_ambidexterity {
                base_penalty / 2
            } else {
                base_penalty
            }
        };
        let penalty_without_off = {
            let has_ambidexterity = false;
            let base_penalty = dual_wield_penalty(true); // off hand
            if has_ambidexterity {
                base_penalty / 2
            } else {
                base_penalty
            }
        };
        assert_eq!(penalty_with_off, -2);
        assert_eq!(penalty_without_off, -4);
    }

    #[test]
    fn test_combat_gated_by_player_state() {
        let (mut world, attacker, target) = setup_world();

        // Spawn both with default standing states
        world
            .insert(
                attacker,
                (PlayerState::Resting(crate::RestState::Standing),),
            )
            .unwrap();
        world
            .insert(target, (PlayerState::Resting(crate::RestState::Standing),))
            .unwrap();

        // 1. Stun the attacker
        world
            .insert(attacker, (PlayerState::Stunned { remaining_ms: 1000 },))
            .unwrap();

        // Run combat pulse — should skip attack because attacker is stunned
        let outcomes = run_combat_pulse(&mut world);
        assert!(outcomes.is_empty());

        // 2. Remove stun and put target to sleep
        world
            .insert(
                attacker,
                (PlayerState::Resting(crate::RestState::Standing),),
            )
            .unwrap();
        world
            .insert(target, (PlayerState::Resting(crate::RestState::Sleeping),))
            .unwrap();

        // Run combat pulse — attacker attacks target. Target should automatically stand up
        let outcomes = run_combat_pulse(&mut world);
        assert!(!outcomes.is_empty());

        let target_state = world
            .query_one::<&PlayerState>(target)
            .unwrap()
            .get()
            .cloned()
            .unwrap();
        assert_eq!(
            target_state,
            PlayerState::Resting(crate::RestState::Standing)
        );
    }

    #[test]
    fn test_broken_armor_and_shield_grant_no_ac_bonus() {
        let mut world = World::new();
        let defender = world.spawn((Level(1), Attributes::default(), Equipment::new()));

        let base_ac = calculate_ac(&world, defender);

        let chest = world.spawn((
            Armor { base: 4, bonus: 1 },
            crate::components::Durability::new(10),
        ));
        let shield = world.spawn((
            Armor { base: 2, bonus: 0 },
            crate::components::Durability::new(10),
        ));

        {
            let mut q = world.query_one::<&mut Equipment>(defender).unwrap();
            let eq = q.get().unwrap();
            eq.equip(EquipmentSlot::Torso, chest);
            eq.equip(EquipmentSlot::Shield, shield);
        }

        // Pristine chest (+5) and shield (+2)
        assert_eq!(calculate_ac(&world, defender), base_ac + 7);

        // Break chest & shield
        world
            .query_one::<&mut crate::components::Durability>(chest)
            .unwrap()
            .get()
            .unwrap()
            .damage(10);
        world
            .query_one::<&mut crate::components::Durability>(shield)
            .unwrap()
            .get()
            .unwrap()
            .damage(10);

        assert_eq!(calculate_ac(&world, defender), base_ac);
    }

    #[test]
    fn test_combat_hit_degrades_durability() {
        let (mut world, attacker, target) = setup_world();

        let weapon = world.spawn((
            Weapon {
                damage_dice: "1d6".parse().unwrap(),
                damage_type: DamageType::Slash,
                speed: 2.0,
                range: crate::WeaponRange::Melee,
                hands: WeaponHands::OneHand,
            },
            crate::components::Durability::new(10),
        ));
        let armor = world.spawn((
            Armor { base: 1, bonus: 0 },
            crate::components::Durability::new(10),
        ));
        world.insert(attacker, (Equipment::new(),)).unwrap();
        world
            .query_one::<&mut Equipment>(attacker)
            .unwrap()
            .get()
            .unwrap()
            .equip(EquipmentSlot::Weapon, weapon);
        world.insert(target, (Equipment::new(),)).unwrap();
        world
            .query_one::<&mut Equipment>(target)
            .unwrap()
            .get()
            .unwrap()
            .equip(EquipmentSlot::Torso, armor);

        degrade_combat_durability(&mut world, attacker, target, EquipmentSlot::Weapon);

        let w_dur = world
            .query_one::<&crate::components::Durability>(weapon)
            .unwrap()
            .get()
            .unwrap()
            .current;
        let a_dur = world
            .query_one::<&crate::components::Durability>(armor)
            .unwrap()
            .get()
            .unwrap()
            .current;
        assert_eq!(w_dur, 9);
        assert_eq!(a_dur, 9);
    }

    #[test]
    fn test_absorption_heals_instead_of_damaging() {
        let (mut world, attacker, target) = setup_world();
        {
            let mut q = world.query_one::<&mut Health>(target).unwrap();
            q.get().unwrap().current = 20;
        }
        let mut map = std::collections::HashMap::new();
        map.insert(DamageType::Fire, -1.0);
        world.insert(target, (Resistance(map),)).unwrap();

        let (dmg, killed, unconscious, _xp, _corpse) =
            apply_damage(&mut world, attacker, target, 20, DamageType::Fire);
        assert_eq!(dmg, 0);
        assert!(!killed);
        assert!(!unconscious);
        let hp = world
            .query_one::<&Health>(target)
            .unwrap()
            .get()
            .unwrap()
            .current;
        assert_eq!(hp, 40, "absorbed damage must heal the target");
    }

    #[test]
    fn test_durability_skips_broken_torso_and_offhand_degrades_shield_slot() {
        let (mut world, attacker, target) = setup_world();
        let offhand_wep = world.spawn((
            Weapon {
                damage_dice: "1d4".parse().unwrap(),
                damage_type: DamageType::Pierce,
                speed: 1.5,
                range: crate::WeaponRange::Melee,
                hands: WeaponHands::OneHand,
            },
            crate::components::Durability::new(10),
        ));
        let broken_torso = world.spawn((
            Armor { base: 3, bonus: 0 },
            crate::components::Durability {
                current: 0,
                max: 10,
                decay_rate: 1.0,
            },
        ));
        let head_armor = world.spawn((
            Armor { base: 2, bonus: 0 },
            crate::components::Durability {
                current: 10,
                max: 10,
                decay_rate: 2.0,
            },
        ));
        let mut atk_eq = Equipment::new();
        atk_eq.equip(EquipmentSlot::Shield, offhand_wep);
        world.insert(attacker, (atk_eq,)).unwrap();

        let mut tgt_eq = Equipment::new();
        tgt_eq.equip(EquipmentSlot::Torso, broken_torso);
        tgt_eq.equip(EquipmentSlot::Head, head_armor);
        world.insert(target, (tgt_eq,)).unwrap();

        degrade_combat_durability(&mut world, attacker, target, EquipmentSlot::Shield);

        assert_eq!(
            world
                .query_one::<&crate::components::Durability>(offhand_wep)
                .unwrap()
                .get()
                .unwrap()
                .current,
            9
        );
        assert_eq!(
            world
                .query_one::<&crate::components::Durability>(head_armor)
                .unwrap()
                .get()
                .unwrap()
                .current,
            8,
            "broken Torso must not block Head armor degradation, and decay_rate=2.0 must apply 2 wear"
        );
    }

    #[test]
    fn test_calculate_ac_uses_real_shield_armor_and_affixes() {
        let (mut world, _attacker, target) = setup_world();
        let ac_base = calculate_ac(&world, target);

        let shield = world.spawn((
            Armor { base: 5, bonus: 1 },
            crate::components::AffixModifiers(vec![crate::AffixMod::stat("ac", 2)]),
        ));
        let mut eq = Equipment::new();
        eq.equip(EquipmentSlot::Shield, shield);
        world.insert(target, (eq,)).unwrap();

        let ac_with_shield = calculate_ac(&world, target);
        assert_eq!(ac_with_shield, ac_base + 8);
    }

    #[test]
    fn test_flee_fails_in_dead_end_or_closed_exit_and_casting_no_auto_attack() {
        let mut world = World::new();
        let room_a = world.spawn((crate::Room::new("Dead End", "No way out."),));
        let room_b = world.spawn((crate::Room::new("Locked Beyond", "Locked."),));
        let mut closed_exit = crate::Exit::new(crate::Direction::North, room_b);
        closed_exit.flags |= crate::EXIT_IS_DOOR | crate::EXIT_IS_CLOSED;
        world
            .insert(room_a, (RoomExits(vec![closed_exit]),))
            .unwrap();

        let target = world.spawn((Position::new(room_a), Health::new(100), Name::new("Goblin")));
        let fleer = world.spawn((
            Position::new(room_a),
            Health::new(100),
            Attributes::new(10, 50, 10, 10, 10, 10),
            Name::new("Runner"),
            CombatState::Fleeing {
                target,
                attempts: 0,
            },
        ));
        let caster = world.spawn((
            Position::new(room_a),
            Health::new(100),
            Name::new("Mage"),
            PlayerState::Casting { remaining_ms: 1000 },
            CombatState::Engaged {
                target,
                round_started: std::time::Instant::now(),
                stance: None,
            },
        ));

        let outcomes = run_combat_pulse(&mut world);
        // Caster must not auto-attack
        assert!(!outcomes.iter().any(|o| o.attacker == caster));
        // Fleer must remain Engaged because only exit is closed
        assert!(matches!(
            world
                .query_one::<&CombatState>(fleer)
                .unwrap()
                .get()
                .unwrap(),
            CombatState::Engaged { .. }
        ));
    }

    #[test]
    fn test_stance_modifiers_bab_and_saving_throw() {
        let (mut world, attacker, target) = setup_world();
        let base_ac = calculate_ac(&world, target);
        world
            .insert(target, (crate::ActiveStance(Some("defensive".into())),))
            .unwrap();
        assert_eq!(calculate_ac(&world, target), base_ac + 2);

        world
            .insert(target, (crate::ActiveStance(Some("berserk".into())),))
            .unwrap();
        assert_eq!(calculate_ac(&world, target), base_ac - 4);

        // Extremely high Fort save guarantees SaveType::Fortitude succeeds even on roll=1
        world
            .insert(
                target,
                (crate::CombatStats {
                    base_attack_bonus: 5,
                    fort_save: 30,
                    ref_save: 0,
                    will_save: 0,
                },),
            )
            .unwrap();
        assert!(roll_saving_throw(&world, target, SaveType::Fortitude, 15));
        assert!(!roll_saving_throw(&world, target, SaveType::Reflex, 30));

        // Attacker CombatStats BAB doesn't panic and flows into calculate_hit
        world
            .insert(
                attacker,
                (crate::CombatStats {
                    base_attack_bonus: 25,
                    fort_save: 5,
                    ref_save: 5,
                    will_save: 5,
                },),
            )
            .unwrap();
        let _ = calculate_hit(&mut world, attacker, target, false);
    }

    #[test]
    fn test_weapon_speed_cadence_and_cast_interruption() {
        let mut world = World::new();
        let room = world.spawn(());
        let slow_wep = world.spawn((Weapon {
            damage_dice: "1d6".parse().unwrap(),
            damage_type: DamageType::Slash,
            speed: 2.5,
            range: crate::WeaponRange::Melee,
            hands: WeaponHands::TwoHand, // effective_speed = 3.0s
        },));
        let mut eq = Equipment::new();
        eq.equip(EquipmentSlot::Weapon, slow_wep);

        let target = world.spawn((
            Position::new(room),
            Health::new(500),
            Attributes::default(),
            Level(1),
            Name::new("Dummy"),
            PlayerState::Casting { remaining_ms: 2000 },
            crate::PendingCast {
                skill_id: "fireball".into(),
                target: None,
                args: String::new(),
                is_dynamic_spell: false,
            },
        ));
        let attacker = world.spawn((
            Position::new(room),
            Health::new(100),
            Attributes::default(),
            Level(5),
            Name::new("Warrior"),
            eq,
            CombatState::Engaged {
                target,
                round_started: std::time::Instant::now(),
                stance: None,
            },
        ));

        // Pulse 1 (t=0): swings 1 time (remaining timer stored as 0.0 + 2.0 = 2.0 < 3.0)
        let o1 = run_combat_pulse(&mut world);
        assert_eq!(o1.iter().filter(|o| o.attacker == attacker).count(), 1);
        // Pulse 2 (t=2s): timer=2.0 < 3.0 -> skips swing! Casting must NOT be interrupted without a hit.
        world
            .insert(
                target,
                (
                    PlayerState::Casting { remaining_ms: 2000 },
                    crate::PendingCast {
                        skill_id: "fireball".into(),
                        target: None,
                        args: String::new(),
                        is_dynamic_spell: false,
                    },
                ),
            )
            .unwrap();
        let o2 = run_combat_pulse(&mut world);
        assert_eq!(o2.iter().filter(|o| o.attacker == attacker).count(), 0);
        assert_eq!(
            *world
                .query_one::<&PlayerState>(target)
                .unwrap()
                .get()
                .unwrap(),
            PlayerState::Casting { remaining_ms: 2000 }
        );
        // Pulse 3 (t=4s): timer=4.0 >= 3.0 -> swings 1 time!
        let o3 = run_combat_pulse(&mut world);
        assert_eq!(o3.iter().filter(|o| o.attacker == attacker).count(), 1);

        // Ensure target is casting again before explicit damage checks
        world
            .insert(
                target,
                (
                    PlayerState::Casting { remaining_ms: 2000 },
                    crate::PendingCast {
                        skill_id: "fireball".into(),
                        target: None,
                        args: String::new(),
                        is_dynamic_spell: false,
                    },
                ),
            )
            .unwrap();

        // Immune (0 damage) hit must NOT interrupt casting
        let mut imm_map = std::collections::HashMap::new();
        imm_map.insert(DamageType::Fire, 0.0);
        world.insert(target, (Resistance(imm_map),)).unwrap();
        apply_damage(&mut world, attacker, target, 10, DamageType::Fire);
        assert_eq!(
            *world
                .query_one::<&PlayerState>(target)
                .unwrap()
                .get()
                .unwrap(),
            PlayerState::Casting { remaining_ms: 2000 }
        );

        // Taking > 0 damage interrupts Casting and clears PendingCast
        apply_damage(&mut world, attacker, target, 10, DamageType::Slash);
        assert_eq!(
            *world
                .query_one::<&PlayerState>(target)
                .unwrap()
                .get()
                .unwrap(),
            PlayerState::Resting(crate::RestState::Standing)
        );
        assert!(
            world
                .query_one::<&crate::PendingCast>(target)
                .unwrap()
                .get()
                .is_none()
        );
    }

    #[test]
    fn test_cast_interruption_respects_rule_flag_for_players_and_npcs() {
        let _guard = crate::rules::global_rules_test_lock();
        let prev = crate::game_rules();

        let mut no_interrupt = (*prev).clone();
        no_interrupt.combat.interrupt_casting_on_damage = false;
        crate::set_game_rules(std::sync::Arc::new(no_interrupt));

        let mut world = World::new();
        let room = world.spawn(());
        let attacker = world.spawn((
            Position::new(room),
            Health::new(100),
            Attributes::default(),
            Level(5),
            Name::new("Attacker"),
        ));
        let npc_caster = world.spawn((
            Position::new(room),
            Health::new(200),
            Attributes::default(),
            Level(3),
            Name::new("Cultist"),
            Npc::new("cultist"),
            PlayerState::Casting { remaining_ms: 2000 },
            crate::PendingCast {
                skill_id: "fireball".into(),
                target: Some(attacker),
                args: String::new(),
                is_dynamic_spell: false,
            },
        ));
        let player_caster = world.spawn((
            Position::new(room),
            Health::new(200),
            Attributes::default(),
            Level(3),
            Name::new("Wizard"),
            Player::new(1),
            PlayerState::Casting { remaining_ms: 2000 },
            crate::PendingCast {
                skill_id: "fireball".into(),
                target: Some(attacker),
                args: String::new(),
                is_dynamic_spell: false,
            },
        ));

        apply_damage(&mut world, attacker, npc_caster, 5, DamageType::Slash);
        apply_damage(&mut world, attacker, player_caster, 5, DamageType::Slash);
        assert!(matches!(
            world.query_one::<&PlayerState>(npc_caster).unwrap().get(),
            Some(PlayerState::Casting { .. })
        ));
        assert!(matches!(
            world
                .query_one::<&PlayerState>(player_caster)
                .unwrap()
                .get(),
            Some(PlayerState::Casting { .. })
        ));

        // Re-enable rule: both NPC and player casters are interrupted
        let mut with_interrupt = (*prev).clone();
        with_interrupt.combat.interrupt_casting_on_damage = true;
        crate::set_game_rules(std::sync::Arc::new(with_interrupt));

        apply_damage(&mut world, attacker, npc_caster, 5, DamageType::Slash);
        apply_damage(&mut world, attacker, player_caster, 5, DamageType::Slash);
        assert_eq!(
            *world
                .query_one::<&PlayerState>(npc_caster)
                .unwrap()
                .get()
                .unwrap(),
            PlayerState::Resting(crate::RestState::Standing)
        );
        assert!(
            world
                .query_one::<&crate::PendingCast>(npc_caster)
                .unwrap()
                .get()
                .is_none()
        );
        assert_eq!(
            *world
                .query_one::<&PlayerState>(player_caster)
                .unwrap()
                .get()
                .unwrap(),
            PlayerState::Resting(crate::RestState::Standing)
        );
        assert!(
            world
                .query_one::<&crate::PendingCast>(player_caster)
                .unwrap()
                .get()
                .is_none()
        );

        crate::set_game_rules(prev);
    }

    #[test]
    fn test_revive_player_ghost_restores_corpse_items() {
        let mut world = World::new();
        let room = world.spawn((crate::FloorItems::default(),));
        let sword = world.spawn((Name::new("Iron Sword"),));
        let potion = world.spawn((Name::new("Healing Potion"),));

        let ghost = world.spawn((
            Name::new("FallenHero"),
            Player::new(1),
            Position::new(room),
            Health {
                current: 1,
                max: 100,
            },
            PlayerState::Dead,
            Inventory::default(),
            Equipment::default(),
        ));

        let mut corpse_eq = Equipment::default();
        corpse_eq.equip(crate::EquipmentSlot::Weapon, sword);
        let corpse = world.spawn((
            Name::new("corpse of FallenHero"),
            Position::new(room),
            Corpse {
                owner: Some(ghost),
                owner_db_id: Some(1),
                created_at: std::time::Instant::now(),
                decay_secs: 100,
                lootable_by: LootRule::OwnerOnly,
                faction_id: None,
                death_xp_lost: 50,
            },
            corpse_eq,
            Inventory(vec![potion]),
        ));

        let outcome = revive_player_ghost(
            &mut world,
            ghost,
            ReviveOptions {
                corpse: Some(corpse),
                dest_room: Some(room),
                xp_refund_percent: 0.0,
                hp_percent: 0.5,
                apply_sickness: false,
                extra_durability_pct: 0.0,
            },
        )
        .expect("revive should succeed");

        assert!(outcome.corpse_despawned);
        assert!(!world.contains(corpse));
        assert_eq!(
            world
                .query_one::<&Equipment>(ghost)
                .unwrap()
                .get()
                .unwrap()
                .equipped(&crate::EquipmentSlot::Weapon)
                .copied(),
            Some(sword)
        );
        assert_eq!(
            world
                .query_one::<&Inventory>(ghost)
                .unwrap()
                .get()
                .unwrap()
                .0,
            vec![potion]
        );
    }
}
