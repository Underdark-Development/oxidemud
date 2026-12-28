use crate::templates::{ClassTemplate, DeityPolicy, DeityTemplate, PrayerEffect};
use crate::{Entity, Health, Mana, Stamina, World};

/// Breakdown of whether a character satisfies a deity's adoption requirements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeityEligibility {
    pub policy_ok: bool,
    pub race_ok: bool,
    pub class_ok: bool,
    pub align_ok: bool,
}

impl DeityEligibility {
    /// Returns true if all adoption constraints pass.
    pub fn is_eligible(&self) -> bool {
        self.policy_ok && self.race_ok && self.class_ok && self.align_ok
    }
}

/// Evaluate whether a character with the given race, class, and alignment can
/// adopt/pray to `deity_id`.
pub fn check_deity_eligibility(
    deity_id: &str,
    deity: &DeityTemplate,
    class: &ClassTemplate,
    player_race: &str,
    player_class: &str,
    player_alignment: &str,
) -> DeityEligibility {
    let policy_ok = match &class.deity_policy {
        DeityPolicy::None => false,
        DeityPolicy::Any | DeityPolicy::Required => true,
        DeityPolicy::Subset(allowed_list) => allowed_list
            .iter()
            .any(|id| id.eq_ignore_ascii_case(deity_id)),
    };

    let race_ok = deity.allowed_races.is_empty()
        || deity
            .allowed_races
            .iter()
            .any(|r| r.eq_ignore_ascii_case(player_race));

    let class_ok = deity.allowed_classes.is_empty()
        || deity
            .allowed_classes
            .iter()
            .any(|c| c.eq_ignore_ascii_case(player_class));

    let align_ok = deity.allowed_alignments.is_empty()
        || deity
            .allowed_alignments
            .iter()
            .any(|a| a.eq_ignore_ascii_case(player_alignment));

    DeityEligibility {
        policy_ok,
        race_ok,
        class_ok,
        align_ok,
    }
}

/// Apply a deity's prayer restoration and active buff effect to `entity`.
/// Returns human-readable flavor lines describing the immediate restoration.
pub fn apply_prayer_effect(
    world: &mut World,
    entity: Entity,
    deity_id: &str,
    effect: &PrayerEffect,
) -> Vec<String> {
    let mut messages = Vec::new();

    if deity_id == "solaris" {
        if let Ok(mut q) = world.query_one::<&mut Health>(entity) {
            if let Some(h) = q.get() {
                let restore = h.max / 4;
                h.current = (h.current + restore).min(h.max);
                messages.push("Your wounds are knit by Solaris' light.".to_string());
            }
        }
        if let Ok(mut q) = world.query_one::<&mut Stamina>(entity) {
            if let Some(s) = q.get() {
                let restore = s.max / 2;
                s.current = (s.current + restore).min(s.max);
                messages.push("You feel a surge of solar stamina.".to_string());
            }
        }
    } else if deity_id == "luna" {
        if let Ok(mut q) = world.query_one::<&mut Mana>(entity) {
            if let Some(m) = q.get() {
                let restore = m.max / 3;
                m.current = (m.current + restore).min(m.max);
                messages.push("Moonlight replenishes your magical energy.".to_string());
            }
        }
    } else if deity_id == "astra" {
        if let Ok(mut q) = world.query_one::<&mut Mana>(entity) {
            if let Some(m) = q.get() {
                let restore = m.max / 4;
                m.current = (m.current + restore).min(m.max);
                messages.push("Starlight clears your mind and replenishes your mana.".to_string());
            }
        }
        if let Ok(mut q) = world.query_one::<&mut Stamina>(entity) {
            if let Some(s) = q.get() {
                let restore = s.max / 4;
                s.current = (s.current + restore).min(s.max);
                messages.push("Starlight fills your limbs with light energy.".to_string());
            }
        }
    } else if deity_id == "kronos" {
        if let Ok(mut q) = world.query_one::<&mut Stamina>(entity) {
            if let Some(s) = q.get() {
                let restore = s.max / 2;
                s.current = (s.current + restore).min(s.max);
                messages.push(
                    "You feel a moment of stillness, and your stamina is restored.".to_string(),
                );
            }
        }
    } else if deity_id == "vulgath" {
        if let Ok(mut q) = world.query_one::<&mut Health>(entity) {
            if let Some(h) = q.get() {
                let restore = h.max / 6;
                h.current = (h.current + restore).min(h.max);
                messages.push("Sinuous shadows envelope you, drawing away pain.".to_string());
            }
        }
        if let Ok(mut q) = world.query_one::<&mut Mana>(entity) {
            if let Some(m) = q.get() {
                let restore = m.max / 6;
                m.current = (m.current + restore).min(m.max);
                messages.push(
                    "Sinuous shadows seep into your mind, replenishing your mana.".to_string(),
                );
            }
        }
    } else if deity_id == "karrgath" {
        if let Ok(mut q) = world.query_one::<&mut Health>(entity) {
            if let Some(h) = q.get() {
                let restore = h.max / 8;
                h.current = (h.current + restore).min(h.max);
                messages.push("A surge of iron fury knit your minor wounds.".to_string());
            }
        }
        if let Ok(mut q) = world.query_one::<&mut Stamina>(entity) {
            if let Some(s) = q.get() {
                let restore = s.max / 3;
                s.current = (s.current + restore).min(s.max);
                messages.push("A surge of war-fury restores your stamina.".to_string());
            }
        }
    }

    let mut script_effects = world
        .query_one::<&crate::ActiveScriptEffects>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();
    script_effects
        .effects
        .retain(|e| !e.source.starts_with("prayer:"));
    if effect.duration_secs > 0 {
        let remaining_secs = u32::try_from(effect.duration_secs).unwrap_or(u32::MAX);
        script_effects.add_or_replace(crate::ActiveScriptEffect {
            id: format!("prayer:{deity_id}"),
            display_name: effect.buff_id.clone(),
            source: format!("prayer:{deity_id}"),
            description: effect.description.clone(),
            remaining_secs,
            expire_message: Some(format!("Your blessing from {} fades.", deity_id)),
            affects_display: None,
            show_remaining_time: true,
            visible_in_affects: true,
            name_prefix: None,
            name_suffix: None,
            short_desc_override: None,
            visible_on_look: false,
            look_aura: None,
            expire_conditions: vec![crate::EffectExpireCondition::Timer],
            params: std::collections::HashMap::new(),
        });
    }
    let _ = world.remove_one::<crate::ActiveScriptEffects>(entity);
    if !script_effects.effects.is_empty() {
        let _ = world.insert(entity, (script_effects,));
    }

    messages
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::templates::{ClassAttributeMods, WalletAmount};
    use std::collections::HashMap;

    fn sample_class(policy: DeityPolicy) -> ClassTemplate {
        ClassTemplate {
            id: "cleric".to_string(),
            name: "Cleric".to_string(),
            description: String::new(),
            hit_die: 8,
            attribute_mods: ClassAttributeMods::default(),
            bab: "medium".to_string(),
            fort_save: "good".to_string(),
            ref_save: "poor".to_string(),
            will_save: "good".to_string(),
            allowed_races: vec![],
            allowed_alignments: vec![],
            auto_skills: vec![],
            params: HashMap::new(),
            skill_pool: vec![],
            starting_skill_slots: 2,
            starting_items: vec![],
            starting_gold: WalletAmount::default(),
            deity_policy: policy,
            prestige: false,
            prestige_gate: None,
            base_groups: vec![],
            default_groups: vec![],
            allowed_groups: vec![],
            default_skills: vec![],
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
        }
    }

    fn sample_deity() -> DeityTemplate {
        DeityTemplate {
            id: "solaris".to_string(),
            name: "Solaris".to_string(),
            description: String::new(),
            alignment: None,
            symbol: String::new(),
            favored_weapon: None,
            tenets: vec![],
            domains: vec![],
            allowed_alignments: vec!["Lawful Good".to_string()],
            allowed_classes: vec![],
            allowed_races: vec!["Human".to_string()],
            prayer_effect: Some(PrayerEffect {
                buff_id: "sun_blessing".to_string(),
                description: "Light warms you.".to_string(),
                duration_secs: 60,
                cooldown_secs: 300,
            }),
            params: HashMap::new(),
        }
    }

    #[test]
    fn check_deity_eligibility_enforces_policy_and_restrictions() {
        let deity = sample_deity();
        let ok = check_deity_eligibility(
            "solaris",
            &deity,
            &sample_class(DeityPolicy::Subset(vec!["Solaris".to_string()])),
            "human",
            "cleric",
            "lawful good",
        );
        assert!(ok.is_eligible());

        let bad_policy = check_deity_eligibility(
            "solaris",
            &deity,
            &sample_class(DeityPolicy::None),
            "human",
            "cleric",
            "lawful good",
        );
        assert!(!bad_policy.policy_ok);
        assert!(!bad_policy.is_eligible());

        let bad_align = check_deity_eligibility(
            "solaris",
            &deity,
            &sample_class(DeityPolicy::Any),
            "human",
            "cleric",
            "chaotic evil",
        );
        assert!(!bad_align.align_ok);
        assert!(!bad_align.is_eligible());
    }

    #[test]
    fn apply_prayer_effect_restores_resources_and_replaces_prior_prayer_buff() {
        let mut world = World::new();
        let entity = world.spawn((
            Health {
                current: 50,
                max: 100,
            },
            Stamina {
                current: 20,
                max: 100,
            },
            crate::ActiveScriptEffects {
                effects: vec![crate::ActiveScriptEffect {
                    id: "prayer:luna".to_string(),
                    display_name: "old".to_string(),
                    source: "prayer:luna".to_string(),
                    description: "Old blessing.".to_string(),
                    remaining_secs: 30,
                    expire_message: None,
                    affects_display: None,
                    show_remaining_time: true,
                    visible_in_affects: true,
                    name_prefix: None,
                    name_suffix: None,
                    short_desc_override: None,
                    visible_on_look: false,
                    look_aura: None,
                    expire_conditions: vec![crate::EffectExpireCondition::Timer],
                    params: std::collections::HashMap::new(),
                }],
            },
        ));

        let effect = PrayerEffect {
            buff_id: "solar_blessing".to_string(),
            description: "Solaris shines.".to_string(),
            duration_secs: 60,
            cooldown_secs: 300,
        };
        let msgs = apply_prayer_effect(&mut world, entity, "solaris", &effect);
        assert_eq!(msgs.len(), 2);

        let hp = world
            .query_one::<&Health>(entity)
            .unwrap()
            .get()
            .unwrap()
            .current;
        let stam = world
            .query_one::<&Stamina>(entity)
            .unwrap()
            .get()
            .unwrap()
            .current;
        assert_eq!(hp, 75);
        assert_eq!(stam, 70);

        let effects = world
            .query_one::<&crate::ActiveScriptEffects>(entity)
            .unwrap()
            .get()
            .unwrap()
            .effects
            .clone();
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].source, "prayer:solaris");
        assert_eq!(effects[0].display_name, "solar_blessing");
        assert_eq!(effects[0].remaining_secs, 60);
    }
}
