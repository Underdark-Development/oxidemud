use crate::{
    Alignment, Attributes, CombatState, Entity, Experience, Health, Level, Mana, Name, PlayerState,
    Position, Room, RoomExits, Stamina, Wallet, World,
};

pub struct PromptVars {
    pub hp: String,
    pub max_hp: String,
    pub mana: String,
    pub max_mana: String,
    pub stamina: String,
    pub max_stamina: String,
    pub level: String,
    pub xp: String,
    pub xp_next: String,
    pub name: String,
    pub gold: String,
    pub alignment: String,
    pub room_name: String,
    pub exits: String,
    pub strength: String,
    pub dexterity: String,
    pub intelligence: String,
    pub wisdom: String,
    pub constitution: String,
    pub charisma: String,
    pub rest_state: String,
    pub combat_state: String,
    pub time: String,
    pub weather: String,
}

pub fn build_vars(world: &World, entity: Entity) -> PromptVars {
    let hp = world
        .query_one::<&Health>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let mana = world
        .query_one::<&Mana>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let stamina = world
        .query_one::<&Stamina>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let level = world
        .query_one::<&Level>(entity)
        .ok()
        .and_then(|mut q| q.get().copied());
    let xp = world
        .query_one::<&Experience>(entity)
        .ok()
        .and_then(|mut q| q.get().copied());
    let name = world
        .query_one::<&Name>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let wallet = world
        .query_one::<&Wallet>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let alignment = world
        .query_one::<&Alignment>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let attrs = world
        .query_one::<&Attributes>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let player_state = world
        .query_one::<&PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let combat_state = world
        .query_one::<&CombatState>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let pos = world
        .query_one::<&Position>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());

    let see_hidden = crate::effective_access_level(world, entity) >= crate::AccessLevel::Immortal
        || world
            .query_one::<&crate::HolyLight>(crate::resolve_original_entity(world, entity))
            .is_ok_and(|mut q| q.get().is_some());

    let (room_name, exits_str) = if let Some(ref p) = pos {
        let room_name = world
            .query_one::<&Room>(p.room)
            .ok()
            .and_then(|mut q| q.get().map(|r| r.name.clone()))
            .unwrap_or_default();
        let exits_str = world
            .query_one::<&RoomExits>(p.room)
            .ok()
            .and_then(|mut q| {
                q.get().map(|exits| {
                    exits
                        .0
                        .iter()
                        .filter(|e| see_hidden || !e.is_hidden())
                        .map(|e| e.direction.short_name())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
            })
            .unwrap_or_default();
        (room_name, exits_str)
    } else {
        (String::new(), String::new())
    };

    let lvl = level.map(|l| l.0).unwrap_or(1);
    let xp_val = xp.map(|x| x.0).unwrap_or(0);
    let rules = crate::game_rules();
    let templates = crate::templates::get_global_templates();
    let (cp, race_mult) =
        Experience::character_xp_params(world, entity, templates.as_deref(), &rules);
    let xp_next = Experience(xp_val)
        .to_next_level_for_character(lvl, cp, race_mult, &rules)
        .to_string();

    PromptVars {
        hp: hp
            .as_ref()
            .map(|h| h.current.to_string())
            .unwrap_or_else(|| "?".to_string()),
        max_hp: hp
            .as_ref()
            .map(|h| h.max.to_string())
            .unwrap_or_else(|| "?".to_string()),
        mana: mana
            .as_ref()
            .map(|m| m.current.to_string())
            .unwrap_or_else(|| "?".to_string()),
        max_mana: mana
            .as_ref()
            .map(|m| m.max.to_string())
            .unwrap_or_else(|| "?".to_string()),
        stamina: stamina
            .as_ref()
            .map(|s| s.current.to_string())
            .unwrap_or_else(|| "?".to_string()),
        max_stamina: stamina
            .as_ref()
            .map(|s| s.max.to_string())
            .unwrap_or_else(|| "?".to_string()),
        level: lvl.to_string(),
        xp: xp_val.to_string(),
        xp_next,
        name: name
            .as_ref()
            .map(|n| n.0.clone())
            .unwrap_or_else(|| "?".to_string()),
        gold: wallet
            .as_ref()
            .map(|w| w.total_copper().to_string())
            .unwrap_or_else(|| "0".to_string()),
        alignment: alignment.as_ref().map(|a| a.0.clone()).unwrap_or_default(),
        room_name,
        exits: exits_str,
        strength: attrs
            .as_ref()
            .map(|a| a.strength.to_string())
            .unwrap_or_else(|| "?".to_string()),
        dexterity: attrs
            .as_ref()
            .map(|a| a.dexterity.to_string())
            .unwrap_or_else(|| "?".to_string()),
        intelligence: attrs
            .as_ref()
            .map(|a| a.intelligence.to_string())
            .unwrap_or_else(|| "?".to_string()),
        wisdom: attrs
            .as_ref()
            .map(|a| a.wisdom.to_string())
            .unwrap_or_else(|| "?".to_string()),
        constitution: attrs
            .as_ref()
            .map(|a| a.constitution.to_string())
            .unwrap_or_else(|| "?".to_string()),
        charisma: attrs
            .as_ref()
            .map(|a| a.charisma.to_string())
            .unwrap_or_else(|| "?".to_string()),
        rest_state: player_state
            .as_ref()
            .map(|ps| format!("{:?}", ps.rest()))
            .unwrap_or_else(|| "Standing".to_string()),
        combat_state: combat_state
            .as_ref()
            .map(|cs| {
                if cs.is_in_combat() {
                    "In Combat".to_string()
                } else {
                    "Not In Combat".to_string()
                }
            })
            .unwrap_or_else(|| "Not In Combat".to_string()),
        time: world
            .query::<&crate::GameTime>()
            .into_iter()
            .next()
            .map(|gt| gt.period().name().to_string())
            .unwrap_or_else(|| "Dawn".to_string()),
        weather: pos
            .as_ref()
            .and_then(|p| {
                world
                    .query_one::<&crate::WeatherState>(p.room)
                    .ok()
                    .and_then(|mut q| q.get().cloned())
            })
            .map(|ws| {
                let mut parts = Vec::new();
                if let Some(b) = &ws.base
                    && !b.eq_ignore_ascii_case("clear")
                {
                    let mut c = b.chars();
                    let cap = match c.next() {
                        None => String::new(),
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    };
                    parts.push(cap);
                }
                if let Some(m) = &ws.modifier {
                    let mut c = m.chars();
                    let cap = match c.next() {
                        None => String::new(),
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    };
                    parts.push(cap);
                }
                if parts.is_empty() {
                    "Clear".to_string()
                } else {
                    parts.join(", ")
                }
            })
            .unwrap_or_else(|| "Clear".to_string()),
    }
}

pub fn render_prompt(template: &str, vars: &PromptVars) -> String {
    let mut result = String::with_capacity(template.len() + 32);
    let mut chars = template.chars();

    while let Some(ch) = chars.next() {
        if ch != '%' {
            result.push(ch);
            continue;
        }

        match chars.next() {
            Some('h') => result.push_str(&vars.hp),
            Some('H') => result.push_str(&vars.max_hp),
            Some('m') => result.push_str(&vars.mana),
            Some('M') => result.push_str(&vars.max_mana),
            Some('v') => result.push_str(&vars.stamina),
            Some('V') => result.push_str(&vars.max_stamina),
            Some('l') => result.push_str(&vars.level),
            Some('x') => result.push_str(&vars.xp),
            Some('X') => result.push_str(&vars.xp_next),
            Some('n') => result.push_str(&vars.name),
            Some('g') => result.push_str(&vars.gold),
            Some('a') => result.push_str(&vars.alignment),
            Some('r') => result.push_str(&vars.room_name),
            Some('e') => result.push_str(&vars.exits),
            Some('s') => result.push_str(&vars.strength),
            Some('d') => result.push_str(&vars.dexterity),
            Some('i') => result.push_str(&vars.intelligence),
            Some('w') => result.push_str(&vars.weather),
            Some('W') => result.push_str(&vars.wisdom),
            Some('o') => result.push_str(&vars.constitution),
            Some('u') => result.push_str(&vars.charisma),
            Some('R') => result.push_str(&vars.rest_state),
            Some('C') => result.push_str(&vars.combat_state),
            Some('t') => result.push_str(&vars.time),
            Some('c') => result.push_str("\r\n"),
            Some('%') => result.push('%'),
            Some(c) => {
                result.push('%');
                result.push(c);
            }
            None => result.push('%'),
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_prompt_time() {
        let vars = PromptVars {
            hp: "100".into(),
            max_hp: "100".into(),
            mana: "50".into(),
            max_mana: "50".into(),
            stamina: "100".into(),
            max_stamina: "100".into(),
            level: "1".into(),
            xp: "0".into(),
            xp_next: "1000".into(),
            name: "Hero".into(),
            gold: "10".into(),
            alignment: "Neutral".into(),
            room_name: "Town Square".into(),
            exits: "n s".into(),
            strength: "10".into(),
            dexterity: "10".into(),
            intelligence: "10".into(),
            wisdom: "10".into(),
            constitution: "10".into(),
            charisma: "10".into(),
            rest_state: "Standing".into(),
            combat_state: "Not In Combat".into(),
            time: "Dawn".into(),
            weather: "Rain, Fog".into(),
        };

        assert_eq!(render_prompt("<%t>", &vars), "<Dawn>");
        assert_eq!(render_prompt("<%w>", &vars), "<Rain, Fog>");
    }

    #[test]
    fn test_build_vars_filters_hidden_exits_and_uses_build_scaled_xp() {
        let _guard = crate::rules::global_rules_test_lock();
        let prev = crate::game_rules();
        let mut rules = (*prev).clone();
        rules.progression.xp_mode = "build_scaled".to_string();
        rules.progression.base_xp_per_level = 1000;
        rules.progression.base_creation_points = 40;
        rules.progression.creation_point_xp_step_percent = 0.05;
        crate::set_game_rules(std::sync::Arc::new(rules));

        let mut world = World::new();
        let dest = world.spawn((Room::new("Secret", ""),));
        let mut secret_exit = crate::Exit::new(crate::Direction::East, dest);
        secret_exit.flags |= crate::EXIT_HIDDEN;
        let visible_exit = crate::Exit::new(crate::Direction::North, dest);
        let room = world.spawn((
            Room::new("Hall", ""),
            RoomExits(vec![visible_exit, secret_exit]),
        ));

        let mut lg = crate::LearnedGroups::new();
        lg.creation_points = 44; // +4 CP -> +20% XP -> 1200/level
        let mortal = world.spawn((
            Name::new("Mortal"),
            Position::new(room),
            Level(2),
            Experience(200),
            lg,
            crate::AccessLevel::Player,
        ));
        let m_vars = build_vars(&world, mortal);
        assert_eq!(m_vars.exits, "n");
        assert_eq!(m_vars.xp_next, "1000");

        let imm = world.spawn((
            Name::new("Imm"),
            Position::new(room),
            Level(50),
            Experience(0),
            crate::AccessLevel::Immortal,
        ));
        let i_vars = build_vars(&world, imm);
        assert_eq!(i_vars.exits, "n e");
        assert_eq!(i_vars.xp_next, "0");

        world.insert(mortal, (crate::HolyLight,)).unwrap();
        let hl_vars = build_vars(&world, mortal);
        assert_eq!(hl_vars.exits, "n e");

        crate::set_game_rules(prev);
    }
}
