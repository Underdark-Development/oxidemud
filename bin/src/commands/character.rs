use oxide_core as core;
use oxide_core::templates::SkillResolveError;
use oxide_core::{get_pos_room, AccessLevel, FloorItems, Item, Name, World};
use oxide_server::{Command, CommandHelp, Connection, ConnectionRegistry, Server};

use super::common::*;

pub const HELP_TRAIN: &str =
    "Usage: train [attribute]\n  show attributes and cost, or train an attribute";

pub const HELP_PRACTICE: &str = "Usage: practice [list|skill]\n  show skills and points, list trainable skills, or train a skill";

pub const HELP_PRAY: &str =
    "Usage: pray\n  offer a prayer to your deity for a blessing (cooldown applies)";

pub fn register(server: &mut Server) {
    server.register_command(Command {
        name: "affects",
        aliases: &["effects"],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Display active spells, effects, and passives",
            body: Some("Usage:\n  affects"),
        },
        handler: cmd_affects,
    });
    server.register_command(Command {
        name: "skills",
        aliases: &["sk"],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Display your known and upcoming skills by level",
            body: Some("Usage:\n  skills"),
        },
        handler: cmd_skills,
    });
    server.register_command(Command {
        name: "spells",
        aliases: &["sp"],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Display your known and upcoming spells by level",
            body: Some("Usage:\n  spells"),
        },
        handler: cmd_spells,
    });
    server.register_command(Command {
        name: "gain",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Learn additional skill/spell groups or standalone skills at a trainer",
            body: Some(
                "Usage:\n  gain [list]         — list available groups and standalone skills\n  gain info <name>    — inspect a group or skill\n  gain <name>         — spend practice points to learn a group or skill",
            ),
        },
        handler: cmd_gain,
    });
    server.register_command(Command {
        name: "score",
        aliases: &["stats"],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Display your character stats",
            body: Some("Usage:\n  score"),
        },
        handler: cmd_score,
    });
    server.register_command(Command {
        name: "quest",
        aliases: &["quests"],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Manage your quests",
            body: Some(
                "Usage: quest [list|show <id>|accept <id>|complete <id>|abandon <id>]\n  list: show active and completed quests (default)\n  show <id>: inspect quest objectives and progress\n  accept <id>: accept an available quest\n  complete <id>: turn in a completed quest\n  abandon <id>: drop an active quest",
            ),
        },
        handler: cmd_quest,
    });
    server.register_command(Command {
        name: "talk",
        aliases: &["hail"],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Speak with an NPC to advance quests",
            body: Some("Usage: talk <npc>\n  Speak with an NPC in the room."),
        },
        handler: cmd_talk,
    });
    server.register_command(Command {
        name: "faction",
        aliases: &["factions"],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Display faction standings and ranks",
            body: Some("Usage:\n  faction"),
        },
        handler: cmd_faction,
    });
    server.register_command(Command {
        name: "corpse",
        aliases: &["locatecorpse"],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Locate your corpse and sense the direction to it",
            body: Some(
                "Usage:\n  corpse\nDisplays your corpse's room, remaining decay time, and spirit-sense direction.",
            ),
        },
        handler: cmd_corpse,
    });
    server.register_command(Command {
        name: "recipes",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Display learned crafting recipes",
            body: Some("Usage:\n  recipes"),
        },
        handler: cmd_recipes,
    });
    server.register_command(Command {
        name: "train",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Spend practice points to increase attributes",
            body: Some(HELP_TRAIN),
        },
        handler: cmd_train,
    });
    server.register_command(Command {
        name: "practice",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "View skills and spend practice points",
            body: Some(HELP_PRACTICE),
        },
        handler: cmd_practice,
    });
    server.register_command(Command {
        name: "pray",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Pray to your deity for a blessing",
            body: Some(HELP_PRAY),
        },
        handler: cmd_pray,
    });
    server.register_command(Command {
        name: "sit",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Sit down to rest or look around",
            body: Some("Usage:\n  sit"),
        },
        handler: cmd_sit,
    });
    server.register_command(Command {
        name: "rest",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Rest and recover health/mana/stamina faster",
            body: Some("Usage:\n  rest"),
        },
        handler: cmd_rest,
    });
    server.register_command(Command {
        name: "sleep",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Go to sleep for maximum recovery rate",
            body: Some("Usage:\n  sleep"),
        },
        handler: cmd_sleep,
    });
    server.register_command(Command {
        name: "wake",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Wake up from sleep",
            body: Some("Usage:\n  wake"),
        },
        handler: cmd_wake,
    });
    server.register_command(Command {
        name: "stand",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Stand up to allow movement and combat",
            body: Some("Usage:\n  stand"),
        },
        handler: cmd_stand,
    });
    server.register_command(Command {
        name: "die",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Submit to death when unconscious to respawn as a ghost",
            body: Some("Usage:\n  die"),
        },
        handler: cmd_die,
    });
    server.register_command(Command {
        name: "reclaim",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Reclaim your corpse to return to life with your items",
            body: Some("Usage:\n  reclaim"),
        },
        handler: cmd_reclaim,
    });
    server.register_command(Command {
        name: "revive",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Pray at an altar or reclaim your corpse to revive",
            body: Some("Usage:\n  revive"),
        },
        handler: cmd_revive,
    });
    server.register_command(Command {
        name: "toggle",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Character",
        help: CommandHelp {
            short: "Toggle player settings",
            body: Some("Usage:\n  toggle\n  toggle resurrect\n  toggle follow\n  toggle portal"),
        },
        handler: cmd_toggle,
    });
    server.register_command(Command {
        name: "@advance",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Progression",
        help: CommandHelp {
            short: "Spend a pending level to advance a class level",
            body: Some("Usage:\n  @advance [class_id]"),
        },
        handler: cmd_advance,
    });
    server.register_command(Command {
        name: "@multi_class",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Progression",
        help: CommandHelp {
            short: "Adopt a new base class at level 1",
            body: Some("Usage:\n  @multi_class <class_id>\n  @multi_class rogue"),
        },
        handler: cmd_multi_class,
    });
    server.register_command(Command {
        name: "@prestige",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Progression",
        help: CommandHelp {
            short: "Adopt a prestige class at level 1",
            body: Some("Usage:\n  @prestige <class_id>"),
        },
        handler: cmd_prestige,
    });
}

fn title_case_id(id: &str) -> String {
    id.split(['_', '-', ' '])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut out = first.to_uppercase().to_string();
                    out.push_str(&chars.as_str().to_lowercase());
                    out
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_player_state(state: Option<&core::PlayerState>) -> &'static str {
    match state {
        None | Some(core::PlayerState::Resting(core::RestState::Standing)) => "Standing",
        Some(core::PlayerState::Resting(core::RestState::Sitting)) => "Sitting",
        Some(core::PlayerState::Resting(core::RestState::Resting)) => "Resting",
        Some(core::PlayerState::Resting(core::RestState::Sleeping)) => "Sleeping",
        Some(core::PlayerState::Resting(core::RestState::Unconscious)) => "Unconscious",
        Some(core::PlayerState::Resting(core::RestState::Dead)) | Some(core::PlayerState::Dead) => {
            "Dead (Ghost)"
        }
        Some(core::PlayerState::Stunned { .. }) => "Stunned",
        Some(core::PlayerState::Casting { .. }) => "Casting",
    }
}

const SCORE_WIDE_WIDTH: usize = 78;
const SCORE_LEFT_COL_WIDTH: usize = 40;

fn visible_len(tagged: &str) -> usize {
    core::format::parse_tags(tagged).plain().chars().count()
}

fn format_modifier(val: i32) -> String {
    if val >= 0 {
        format!("+{val}")
    } else {
        val.to_string()
    }
}

fn format_attr_cell(label: &str, effective: u8, base: u8) -> String {
    let mod_val = (effective as i32 - 10) / 2;
    let mod_str = format_modifier(mod_val);
    if effective != base {
        format!("{label}: {effective:>2} ({mod_str}) [{base}]")
    } else {
        format!("{label}: {effective:>2} ({mod_str})")
    }
}

fn format_attr_line(label: &str, effective: u8, base: u8) -> String {
    format!("  {}", format_attr_cell(label, effective, base))
}

fn format_weight_lbs(weight: f32) -> String {
    let rounded = (weight.max(0.0) * 10.0).round() / 10.0;
    if (rounded - rounded.trunc()).abs() < 0.05 {
        format!("{} lbs", rounded as u64)
    } else {
        format!("{rounded:.1} lbs")
    }
}

fn compute_carried_weight(
    world: &World,
    entity: core::Entity,
    templates: Option<&core::templates::TemplateRegistry>,
) -> f32 {
    let mut total = 0.0f32;
    if let Ok(mut q) = world.query_one::<&core::Inventory>(entity) {
        if let Some(inv) = q.get() {
            for &item_ent in &inv.0 {
                total += super::items::effective_item_weight(world, item_ent, templates);
            }
        }
    }
    if let Ok(mut q) = world.query_one::<&core::Equipment>(entity) {
        if let Some(eq) = q.get() {
            for (_slot, item_ent) in &eq.slots {
                total += super::items::effective_item_weight(world, *item_ent, templates);
            }
        }
    }
    total
}

fn format_centered_header(title: &str, width: usize) -> String {
    let inner = format!(" {title} ");
    let inner_len = inner.chars().count();
    if inner_len >= width {
        return format!("{{bold}}{{cyan}}{inner}{{/}}");
    }
    let remaining = width - inner_len;
    let left_eq = remaining / 2;
    let right_eq = remaining - left_eq;
    format!(
        "{{cyan}}{}{{/}}{{bold}}{{cyan}}{inner}{{/}}{{cyan}}{}{{/}}",
        "=".repeat(left_eq),
        "=".repeat(right_eq)
    )
}

fn send_two_col_rows(conn: &mut dyn Connection, left: &[String], right: &[String]) {
    let rows = left.len().max(right.len());
    for i in 0..rows {
        let l = left.get(i).map(|s| s.as_str()).unwrap_or("");
        let r = right.get(i).map(|s| s.as_str()).unwrap_or("");
        let pad = SCORE_LEFT_COL_WIDTH.saturating_sub(visible_len(l));
        send_to_conn(conn, &format!("{l}{}{{cyan}} | {{/}}{r}", " ".repeat(pad)));
    }
}

pub fn cmd_score(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    let templates = oxide_server::get_templates();

    let name = world
        .query_one::<&core::Name>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|n| n.to_string()))
        .unwrap_or_else(|| "Unknown".to_string());

    let level = world
        .query_one::<&core::Level>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or(core::Level(1));

    let xp = world
        .query_one::<&core::Experience>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or(core::Experience(0));

    let base_attrs = world
        .query_one::<&core::Attributes>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();
    let eff_attrs = core::systems::skill_use::get_modified_attributes(world, entity);

    let hp = world
        .query_one::<&core::Health>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or(core::Health::new(20));

    let practice_pts = world
        .query_one::<&core::PracticePoints>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or(core::PracticePoints(0));
    let train_pts = world
        .query_one::<&core::TrainPoints>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or(core::TrainPoints(0));

    let combat_stats = world
        .query_one::<&core::CombatStats>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();

    let mana = world
        .query_one::<&core::Mana>(entity)
        .ok()
        .and_then(|mut q| q.get().copied());

    let stamina = world
        .query_one::<&core::Stamina>(entity)
        .ok()
        .and_then(|mut q| q.get().copied());

    let energy = world
        .query_one::<&core::Energy>(entity)
        .ok()
        .and_then(|mut q| q.get().copied());

    let psi = world
        .query_one::<&core::Psi>(entity)
        .ok()
        .and_then(|mut q| q.get().copied());

    let deity_id = world
        .query_one::<&core::Deity>(entity)
        .ok()
        .and_then(|mut q| q.get().and_then(|d| d.0.clone()))
        .filter(|s| !s.trim().is_empty());
    let deity_display = match deity_id {
        Some(ref id) => templates
            .as_ref()
            .and_then(|t| t.deities.get(id).map(|d| d.name.clone()))
            .unwrap_or_else(|| title_case_id(id)),
        None => "None".to_string(),
    };

    let race_display = world
        .query_one::<&core::Race>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|r| r.0.clone()))
        .filter(|s| !s.trim().is_empty())
        .map(|id| {
            templates
                .as_ref()
                .and_then(|t| t.races.get(&id).map(|r| r.name.clone()))
                .unwrap_or_else(|| title_case_id(&id))
        });

    let resolve_class_name = |id: &str| {
        templates
            .as_ref()
            .and_then(|t| t.classes.get(id).map(|tpl| tpl.name.clone()))
            .unwrap_or_else(|| title_case_id(id))
    };

    let primary_class = world
        .query_one::<&core::Class>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|c| c.0.clone()))
        .filter(|s| !s.trim().is_empty());

    let multiclass = world
        .query_one::<&core::MultiClassInfo>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());

    let class_lines: Vec<String> = match multiclass.filter(|m| !m.classes.is_empty()) {
        Some(mc) if mc.classes.len() >= 2 => mc
            .classes
            .iter()
            .map(|c| format!("{} (Lv {})", resolve_class_name(&c.id), c.level))
            .collect(),
        Some(mc) => vec![resolve_class_name(&mc.classes[0].id)],
        None => match primary_class {
            Some(id) => vec![resolve_class_name(&id)],
            None => vec!["None".to_string()],
        },
    };
    let class_summary = class_lines.join(" / ");

    let alignment_display = world
        .query_one::<&core::Alignment>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|a| a.0.clone()))
        .filter(|s| !s.trim().is_empty())
        .map(|a| title_case_id(&a));

    let gender_display = world
        .query_one::<&core::Gender>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .map(|g| title_case_id(&g.gender));

    let stance_id = world
        .query_one::<&core::ActiveStance>(entity)
        .ok()
        .and_then(|mut q| q.get().and_then(|s| s.0.clone()))
        .filter(|s| !s.trim().is_empty());
    let stance_display = match stance_id {
        Some(ref id) => templates
            .as_ref()
            .and_then(|t| t.stances.get(id).map(|s| s.name.clone()))
            .unwrap_or_else(|| title_case_id(id)),
        None => "Normal".to_string(),
    };

    let wallet = world
        .query_one::<&core::Wallet>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();
    let bank_gold = world
        .query_one::<&core::BankAccount>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|b| b.0))
        .unwrap_or(0);

    let inv_count = world
        .query_one::<&core::Inventory>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|inv| inv.0.len()));
    let eq_count = world
        .query_one::<&core::Equipment>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|eq| eq.slots.len()));
    let total_weight = compute_carried_weight(world, entity, templates.as_deref());
    let weight_display = format_weight_lbs(total_weight);

    let ac = core::systems::combat::calculate_ac(world, entity);

    let age = world
        .query_one::<&core::Age>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .map(|a| a.0)
        .unwrap_or(20);

    let state = world
        .query_one::<&core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());
    let status_display = format_player_state(state.as_ref());

    let (temp_affects, perm_affects) = collect_affect_lines(world, entity);
    let affect_count = temp_affects.len() + perm_affects.len();
    let affects_summary = if affect_count == 0 {
        "None".to_string()
    } else {
        format!("{affect_count} active")
    };

    let eff_access = core::effective_access_level(world, entity);
    let wizin = world
        .query_one::<&core::Wizin>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|w| w.0))
        .filter(|&lvl| lvl > 0);
    let has_holylight = world
        .query_one::<&core::HolyLight>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|_| ()))
        .is_some();

    let appearance = world
        .query_one::<&core::Appearance>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned());

    let description = world
        .query_one::<&core::Description>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|d| d.0.trim().to_string()))
        .filter(|s| !s.is_empty());

    let xp_next = core::Experience::for_next_level(level.0);
    let xp_to_next = {
        let rules = core::game_rules();
        let cp = world
            .query_one::<&core::LearnedGroups>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|lg| lg.creation_points))
            .filter(|&c| c > 0)
            .unwrap_or(rules.progression.base_creation_points);
        let race_mult = world
            .query_one::<&core::Race>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|r| r.0.clone()))
            .and_then(|rid| {
                templates
                    .as_ref()
                    .and_then(|t| t.get_race(&rid).map(|r| r.xp_multiplier))
            })
            .unwrap_or(1.0);
        xp.to_next_level_for_character(level.0, cp, race_mult, &rules)
    };

    let mut badges = Vec::new();
    if eff_access >= AccessLevel::Builder {
        badges.push(format!("[{eff_access:?}]"));
    }
    if let Some(lvl) = wizin {
        badges.push(format!("[Wizin Lv {lvl}]"));
    }
    if has_holylight {
        badges.push("[HolyLight]".to_string());
    }

    let items_line = match (inv_count, eq_count) {
        (Some(carried), Some(eq)) => Some(format!("{carried} carried, {eq} equipped")),
        (Some(carried), None) => Some(format!("{carried} carried")),
        (None, Some(eq)) => Some(format!("{eq} equipped")),
        (None, None) => None,
    };

    let screen_width = conn.screen_width() as usize;
    let use_wide = screen_width == 0 || screen_width >= 76;

    conn.send_line("");
    if use_wide {
        let rule = format!("{{cyan}}{}{{/}}", "-".repeat(SCORE_WIDE_WIDTH));
        let bottom = format!("{{cyan}}{}{{/}}", "=".repeat(SCORE_WIDE_WIDTH));

        send_to_conn(conn, &format_centered_header(&name, SCORE_WIDE_WIDTH));
        if !badges.is_empty() {
            conn.send_line(&format!("  {}", badges.join(" ")));
        }
        send_to_conn(conn, &rule);

        // Band 1: Identity (left) | Progression & State (right)
        let mut b1_left = Vec::new();
        if let Some(ref race) = race_display {
            b1_left.push(format!("  Race:       {race}"));
        }
        if let Some((first, rest)) = class_lines.split_first() {
            b1_left.push(format!("  Class:      {first}"));
            for extra in rest {
                b1_left.push(format!("              {extra}"));
            }
        }
        if let Some(ref align) = alignment_display {
            b1_left.push(format!("  Alignment:  {align}"));
        }
        b1_left.push(format!("  Deity:      {deity_display}"));
        if let Some(ref gender) = gender_display {
            b1_left.push(format!("  Gender:     {gender}"));
        }
        b1_left.push(format!("  Age:        {age} years"));

        let b1_right = vec![
            format!("  Level:      {}", level.0),
            format!("  Experience: {} / {xp_next}", xp.0),
            format!("  To Next:    {xp_to_next}"),
            if core::game_rules().progression.separate_train_pool {
                format!("  Trains: {}  Prac: {}", train_pts.0, practice_pts.0)
            } else {
                format!("  Practice:   {}", practice_pts.0)
            },
            format!("  Status:     {status_display}"),
            format!("  Stance:     {stance_display}"),
        ];
        send_two_col_rows(conn, &b1_left, &b1_right);
        send_to_conn(conn, &rule);

        // Band 2: Attributes (left) | Vitals & Status (right)
        let str_cell = format_attr_cell("STR", eff_attrs.strength, base_attrs.strength);
        let dex_cell = format_attr_cell("DEX", eff_attrs.dexterity, base_attrs.dexterity);
        let con_cell = format_attr_cell("CON", eff_attrs.constitution, base_attrs.constitution);
        let int_cell = format_attr_cell("INT", eff_attrs.intelligence, base_attrs.intelligence);
        let wis_cell = format_attr_cell("WIS", eff_attrs.wisdom, base_attrs.wisdom);
        let cha_cell = format_attr_cell("CHA", eff_attrs.charisma, base_attrs.charisma);
        let b2_left = vec![
            "  {bold}Attributes{/}".to_string(),
            format!("    {str_cell:<19}{int_cell}"),
            format!("    {dex_cell:<19}{wis_cell}"),
            format!("    {con_cell:<19}{cha_cell}"),
        ];

        let mut b2_right = vec![
            "  {bold}Vitals & Status{/}".to_string(),
            format!("    HP:       {:>3} / {}", hp.current, hp.max),
        ];
        if let Some(m) = mana {
            b2_right.push(format!("    Mana:     {:>3} / {}", m.current, m.max));
        }
        if let Some(s) = stamina {
            b2_right.push(format!("    Stamina:  {:>3} / {}", s.current, s.max));
        }
        if let Some(e) = energy {
            b2_right.push(format!("    Energy:   {:>3} / {}", e.current, e.max));
        }
        if let Some(p) = psi {
            b2_right.push(format!("    Psi:      {:>3} / {}", p.current, p.max));
        }
        b2_right.push(format!("    Affects:  {affects_summary}"));
        send_two_col_rows(conn, &b2_left, &b2_right);
        send_to_conn(conn, &rule);

        // Band 3: Combat & Defenses (left) | Wealth & Inventory (right)
        let b3_left = vec![
            "  {bold}Combat & Defenses{/}".to_string(),
            format!(
                "    AC:    {ac:<11} BAB:  {}",
                format_modifier(combat_stats.base_attack_bonus)
            ),
            format!(
                "    Fort:  {:<11} Ref:  {}",
                format_modifier(combat_stats.fort_save),
                format_modifier(combat_stats.ref_save)
            ),
            format!("    Will:  {}", format_modifier(combat_stats.will_save)),
        ];

        let mut b3_right = vec![
            "  {bold}Wealth & Inventory{/}".to_string(),
            format!(
                "    Wallet:   {{yellow}}{}p {}g {}s {}c{{/}}",
                wallet.platinum, wallet.gold, wallet.silver, wallet.copper
            ),
            format!("    Bank:     {{yellow}}{bank_gold} gold{{/}}"),
        ];
        if let Some(ref items) = items_line {
            b3_right.push(format!("    Items:    {items}"));
        }
        b3_right.push(format!("    Weight:   {weight_display}"));
        send_two_col_rows(conn, &b3_left, &b3_right);
        send_to_conn(conn, &rule);

        // Band 4: Appearance & Description (full width)
        if let Some(app) = appearance {
            let feet = app.height / 12;
            let inches = app.height % 12;
            conn.send_line(&format!(
                "  Appearance: {feet}'{inches}\", {} lbs, {} build",
                app.weight, app.build
            ));
            conn.send_line(&format!(
                "              Hair: {} {}, Eyes: {}, Skin: {}",
                app.hair_style, app.hair_color, app.eye_color, app.skin_tone
            ));
        }
        match description {
            Some(desc) => {
                conn.send_line("  Description:");
                for line in desc.lines() {
                    send_to_conn(conn, &format!("    {line}"));
                }
            }
            None => {
                conn.send_line("  Description: (none set)");
            }
        }
        send_to_conn(conn, &bottom);
    } else {
        // Narrow single-column layout ordered by everyday gameplay priority
        let w = screen_width.clamp(32, 75);
        let rule = format!("{{cyan}}{}{{/}}", "-".repeat(w));
        let bottom = format!("{{cyan}}{}{{/}}", "=".repeat(w));

        let header_detail = match &race_display {
            Some(race) => format!("Level {} {race} {class_summary}", level.0),
            None => format!("Level {} {class_summary}", level.0),
        };
        send_to_conn(
            conn,
            &format!("{{bold}}{{cyan}}=== {name} ({header_detail}) ==={{/}}"),
        );
        if !badges.is_empty() {
            conn.send_line(&format!("  {}", badges.join(" ")));
        }
        conn.send_line(&format!(
            "  Status: {status_display}   Stance: {stance_display}"
        ));

        send_to_conn(conn, &rule);
        send_to_conn(conn, "{bold}Vitals{/}");
        conn.send_line(&format!("  HP:       {:>3} / {}", hp.current, hp.max));
        if let Some(m) = mana {
            conn.send_line(&format!("  Mana:     {:>3} / {}", m.current, m.max));
        }
        if let Some(s) = stamina {
            conn.send_line(&format!("  Stamina:  {:>3} / {}", s.current, s.max));
        }
        if let Some(e) = energy {
            conn.send_line(&format!("  Energy:   {:>3} / {}", e.current, e.max));
        }
        if let Some(p) = psi {
            conn.send_line(&format!("  Psi:      {:>3} / {}", p.current, p.max));
        }
        conn.send_line(&format!("  Affects:  {affects_summary}"));

        send_to_conn(conn, &rule);
        send_to_conn(conn, "{bold}Progression{/}");
        conn.send_line(&format!(
            "  Experience: {} / {xp_next} ({xp_to_next} to next)",
            xp.0
        ));
        if core::game_rules().progression.separate_train_pool {
            conn.send_line(&format!(
                "  Trains: {}  Prac: {}",
                train_pts.0, practice_pts.0
            ));
        } else {
            conn.send_line(&format!("  Practice:   {}", practice_pts.0));
        }

        send_to_conn(conn, &rule);
        send_to_conn(conn, "{bold}Wealth & Inventory{/}");
        send_to_conn(
            conn,
            &format!(
                "  Wallet:   {{yellow}}{}p {}g {}s {}c{{/}}",
                wallet.platinum, wallet.gold, wallet.silver, wallet.copper
            ),
        );
        send_to_conn(
            conn,
            &format!("  Bank:     {{yellow}}{bank_gold} gold{{/}}"),
        );
        if let Some(ref items) = items_line {
            conn.send_line(&format!("  Items:    {items}"));
        }
        conn.send_line(&format!("  Weight:   {weight_display}"));

        send_to_conn(conn, &rule);
        send_to_conn(conn, "{bold}Combat & Defenses{/}");
        conn.send_line(&format!(
            "  AC: {ac}   BAB: {}",
            format_modifier(combat_stats.base_attack_bonus)
        ));
        conn.send_line(&format!(
            "  Saves: Fort {}, Ref {}, Will {}",
            format_modifier(combat_stats.fort_save),
            format_modifier(combat_stats.ref_save),
            format_modifier(combat_stats.will_save)
        ));

        send_to_conn(conn, &rule);
        send_to_conn(conn, "{bold}Attributes{/}");
        conn.send_line(&format_attr_line(
            "STR",
            eff_attrs.strength,
            base_attrs.strength,
        ));
        conn.send_line(&format_attr_line(
            "DEX",
            eff_attrs.dexterity,
            base_attrs.dexterity,
        ));
        conn.send_line(&format_attr_line(
            "CON",
            eff_attrs.constitution,
            base_attrs.constitution,
        ));
        conn.send_line(&format_attr_line(
            "INT",
            eff_attrs.intelligence,
            base_attrs.intelligence,
        ));
        conn.send_line(&format_attr_line(
            "WIS",
            eff_attrs.wisdom,
            base_attrs.wisdom,
        ));
        conn.send_line(&format_attr_line(
            "CHA",
            eff_attrs.charisma,
            base_attrs.charisma,
        ));

        send_to_conn(conn, &rule);
        send_to_conn(conn, "{bold}Character{/}");
        if let Some(ref align) = alignment_display {
            conn.send_line(&format!("  Alignment: {align}"));
        }
        conn.send_line(&format!("  Deity:     {deity_display}"));
        if let Some(ref gender) = gender_display {
            conn.send_line(&format!("  Gender:    {gender}"));
        }
        conn.send_line(&format!("  Age:       {age} years"));
        if let Some(app) = appearance {
            let feet = app.height / 12;
            let inches = app.height % 12;
            conn.send_line(&format!(
                "  Appearance: {feet}'{inches}\", {} lbs, {} build",
                app.weight, app.build
            ));
            conn.send_line(&format!(
                "              Hair: {} {}, Eyes: {}, Skin: {}",
                app.hair_style, app.hair_color, app.eye_color, app.skin_tone
            ));
        }
        match description {
            Some(desc) => {
                conn.send_line("  Description:");
                for line in desc.lines() {
                    send_to_conn(conn, &format!("    {line}"));
                }
            }
            None => {
                conn.send_line("  Description: (none set)");
            }
        }
        send_to_conn(conn, &bottom);
    }
    conn.send_line("");
}

fn max_rank_for_level(level: u8) -> u16 {
    let s = &core::game_rules().skills;
    s.legacy_practice_base_cap + level as u16 * s.legacy_practice_per_level
}

fn resolve_skill_name_for_practicing(
    input: &str,
    world: &World,
    entity: core::Entity,
) -> Result<String, String> {
    let templates = match oxide_server::get_templates() {
        Some(t) => t,
        None => return Ok(input.to_lowercase()),
    };

    let raw = input.to_lowercase();
    match templates.resolve_skill(&raw, None) {
        Ok(id) => {
            let known = world
                .query_one::<&core::LearnedSkills>(entity)
                .ok()
                .and_then(|mut q| q.get().cloned())
                .is_some_and(|s| s.has(&id));
            if known {
                Ok(id)
            } else {
                Ok(raw)
            }
        }
        Err(SkillResolveError::NotFound) => Ok(raw),
        Err(SkillResolveError::Multiple(candidates)) => {
            let names: Vec<String> = candidates
                .into_iter()
                .map(|(id, name)| format!("{id} ({name})"))
                .collect();
            Err(format!("Which skill did you mean? {}", names.join(", ")))
        }
    }
}

fn is_rom_skill_mode(
    world: &World,
    entity: core::Entity,
    templates: Option<&core::templates::TemplateRegistry>,
) -> bool {
    let has_groups = world
        .query_one::<&core::LearnedGroups>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|g| !g.is_empty()))
        .unwrap_or(false);
    if has_groups {
        return true;
    }
    let class_id = world
        .query_one::<&core::Class>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|c| c.0.clone()));
    if let (Some(cid), Some(t)) = (class_id, templates) {
        if let Some(c) = t.get_class(&cid) {
            return c.uses_skill_groups();
        }
    }
    false
}

fn send_skills_or_spells(world: &World, conn: &mut dyn Connection, is_spell: bool) {
    let Some(entity) = conn.entity() else {
        conn.send_line("You have no form.");
        return;
    };
    let Some(templates) = oxide_server::get_templates() else {
        conn.send_line("Error: Template registry not loaded.");
        return;
    };
    let class_id = world
        .query_one::<&core::Class>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|c| c.0.clone()))
        .unwrap_or_default();
    let learned_groups = world
        .query_one::<&core::LearnedGroups>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();
    let learned_skills = world
        .query_one::<&core::LearnedSkills>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();

    let entries = core::accessible_skills_for_character(
        &templates,
        &class_id,
        &learned_groups,
        &learned_skills,
        is_spell,
    );

    let heading = if is_spell { "Spells" } else { "Skills" };
    conn.send_line("");
    conn.send_line(&format!("--- {heading} ---"));
    if entries.is_empty() {
        conn.send_line(if is_spell {
            "You do not have access to any spells."
        } else {
            "You do not have access to any skills."
        });
        conn.send_line("");
        return;
    }

    let mut current_level: Option<u8> = None;
    for (lvl, skill_id, rank) in entries {
        if current_level != Some(lvl) {
            current_level = Some(lvl);
            conn.send_line(&format!("Level {lvl:>2}:"));
        }
        let def = templates.get_skill(&skill_id);
        let name = def.map(|s| s.name.as_str()).unwrap_or(skill_id.as_str());
        let rank_str = if rank > 0 {
            format!("{rank:>3}%")
        } else {
            " n/a".to_string()
        };
        if is_spell {
            let mana_str = match def.map(|s| &s.cost) {
                Some(core::ResourceCost::Mana(m)) => format!(" ({m} mana)"),
                _ => String::new(),
            };
            conn.send_line(&format!("  {:<24} {rank_str}{mana_str}", name));
        } else {
            let kind_str = if def.is_some_and(|s| s.is_passive()) {
                " [passive]"
            } else {
                ""
            };
            conn.send_line(&format!("  {:<24} {rank_str}{kind_str}", name));
        }
    }
    conn.send_line("");
}

pub fn cmd_skills(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    _registry: &ConnectionRegistry,
) {
    send_skills_or_spells(world, conn, false);
}

pub fn cmd_spells(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    _registry: &ConnectionRegistry,
) {
    send_skills_or_spells(world, conn, true);
}

pub fn cmd_gain(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let Some(entity) = conn.entity() else {
        conn.send_line("You have no form.");
        return;
    };
    let Some(templates) = oxide_server::get_templates() else {
        conn.send_line("Error: Template registry not loaded.");
        return;
    };
    let Some(room) = get_pos_room(world, entity) else {
        conn.send_line("You can't do that here. Seek out a trainer.");
        return;
    };
    let has_trainer = core::util::entities_in_room(world, room).iter().any(|e| {
        world
            .query_one::<&core::Trainer>(*e)
            .is_ok_and(|mut q| q.get().is_some())
    });
    if !has_trainer {
        conn.send_line("You can't do that here. Seek out a trainer.");
        return;
    }

    let rules = core::game_rules();
    let separate_train = rules.progression.separate_train_pool;
    let conv_rate = rules.progression.gain_convert_practices_per_train.max(1);
    let trimmed = args.trim();
    let lower = trimmed.to_ascii_lowercase();

    let mut practice_pts = world
        .query_one::<&core::PracticePoints>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or_default();
    let mut train_pts = world
        .query_one::<&core::TrainPoints>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or_default();

    if separate_train && lower == "convert" {
        if practice_pts.0 < conv_rate {
            conn.send_line(&format!(
                "Converting practices to a train costs {conv_rate} practice point(s), but you only have {}.",
                practice_pts.0
            ));
            return;
        }
        practice_pts.0 -= conv_rate;
        train_pts.0 = train_pts.0.saturating_add(1);
        let _ = world.insert(entity, (practice_pts, train_pts, core::Dirty));
        conn.send_line(&format!(
            "You convert {conv_rate} practice point(s) into 1 training point. (Trains: {}, Practices: {})",
            train_pts.0, practice_pts.0
        ));
        return;
    }
    if separate_train && lower == "revert" {
        if train_pts.0 < 1 {
            conn.send_line("You have no training points to revert.");
            return;
        }
        train_pts.0 -= 1;
        practice_pts.0 = practice_pts.0.saturating_add(conv_rate);
        let _ = world.insert(entity, (practice_pts, train_pts, core::Dirty));
        conn.send_line(&format!(
            "You convert 1 training point into {conv_rate} practice point(s). (Trains: {}, Practices: {})",
            train_pts.0, practice_pts.0
        ));
        return;
    }

    let class_id = match world
        .query_one::<&core::Class>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|c| c.0.clone()))
    {
        Some(c) => c,
        None => {
            conn.send_line("You have no class.");
            return;
        }
    };
    let Some(class) = templates.get_class(&class_id) else {
        conn.send_line("Class template not found.");
        return;
    };
    if !class.uses_skill_groups() {
        conn.send_line("Your class does not use skill groups.");
        return;
    }

    let mut learned_groups = world
        .query_one::<&core::LearnedGroups>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_default();
    let level = world
        .query_one::<&core::Level>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|l| l.0))
        .unwrap_or(1);

    let pool_label = if separate_train {
        "training"
    } else {
        "practice"
    };
    let avail_pts = if separate_train {
        train_pts.0
    } else {
        practice_pts.0
    };

    if lower.is_empty() || lower == "list" {
        conn.send_line("");
        if separate_train {
            conn.send_line(&format!(
                "--- Available to Gain (Trains: {}, Practices: {}) ---",
                train_pts.0, practice_pts.0
            ));
            conn.send_line(&format!(
                "  gain convert — convert {conv_rate} practice(s) into 1 train"
            ));
            conn.send_line(&format!(
                "  gain revert  — convert 1 train into {conv_rate} practice(s)"
            ));
        } else {
            conn.send_line(&format!(
                "--- Available to Gain (Practice points: {}) ---",
                practice_pts.0
            ));
        }
        let mut shown = false;
        let available_groups: Vec<_> = class
            .allowed_groups
            .iter()
            .filter(|gid| {
                !class.base_groups.contains(*gid) && !learned_groups.has_group(gid.as_str())
            })
            .filter_map(|gid| templates.get_skill_group(gid))
            .collect();
        if !available_groups.is_empty() {
            shown = true;
            conn.send_line("Groups:");
            for g in available_groups {
                let cost = g.cp_cost_for_class(&class_id).unwrap_or(1).max(1) as u32;
                conn.send_line(&format!(
                    "  {:<22} {:>2} pt(s) — {}",
                    g.name, cost, g.description
                ));
            }
        }
        let available_skills: Vec<_> =
            core::class_available_standalone_skills(&templates, &class_id)
                .into_iter()
                .filter(|s| !learned_groups.has_standalone(&s.id))
                .collect();
        if !available_skills.is_empty() {
            shown = true;
            conn.send_line("Standalone skills:");
            for s in available_skills {
                let cost = s.cp_cost_for_class(&class_id).unwrap_or(1).max(1) as u32;
                let lvl = s.unlock_level_for_class(&class_id);
                conn.send_line(&format!(
                    "  {:<22} L{lvl:<2} {:>2} pt(s) — {}",
                    s.name, cost, s.description
                ));
            }
        }
        if !shown {
            conn.send_line("You have already learned every available group and skill.");
        }
        conn.send_line("");
        conn.send_line("Use 'gain <name>' to learn, or 'gain info <name>' for details.");
        conn.send_line("");
        return;
    }

    if let Some(target) = lower.strip_prefix("info ").map(str::trim) {
        if let Ok(gid) = templates.resolve_skill_group(target, Some(&class.allowed_groups)) {
            if let Some(g) = templates.get_skill_group(&gid) {
                conn.send_line(&format!("{} ({}): {}", g.name, g.id, g.description));
                for entry in &g.entries {
                    let sname = templates
                        .get_skill(&entry.skill_id)
                        .map(|s| s.name.as_str())
                        .unwrap_or(&entry.skill_id);
                    conn.send_line(&format!(
                        "  L{:<2}  {sname}",
                        entry.unlock_level_for_class(&class_id)
                    ));
                }
                return;
            }
        }
        let standalone_ids: Vec<String> =
            core::class_available_standalone_skills(&templates, &class_id)
                .into_iter()
                .map(|s| s.id.clone())
                .collect();
        if let Ok(sid) = templates.resolve_skill(target, Some(&standalone_ids)) {
            if let Some(s) = templates.get_skill(&sid) {
                conn.send_line(&format!(
                    "{} (L{}): {}",
                    s.name,
                    s.unlock_level_for_class(&class_id),
                    s.description
                ));
                return;
            }
        }
        conn.send_line(&format!("No available group or skill matching '{target}'."));
        return;
    }

    // Purchase group or standalone skill
    if let Ok(gid) = templates.resolve_skill_group(&lower, Some(&class.allowed_groups)) {
        if class.base_groups.contains(&gid) || learned_groups.has_group(&gid) {
            conn.send_line(&format!("You already know the '{gid}' group."));
            return;
        }
        let cost = templates
            .get_skill_group(&gid)
            .and_then(|g| g.cp_cost_for_class(&class_id))
            .unwrap_or(1)
            .max(1) as u32;
        if avail_pts < cost {
            conn.send_line(&format!(
                "Learning '{gid}' costs {cost} {pool_label} point(s), but you only have {avail_pts}."
            ));
            return;
        }
        let remaining = if separate_train {
            train_pts.0 -= cost;
            train_pts.0
        } else {
            practice_pts.0 -= cost;
            practice_pts.0
        };
        learned_groups.add_group(gid.clone());
        let mut learned_skills = world
            .query_one::<&core::LearnedSkills>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .unwrap_or_default();
        let unlocked = core::unlock_skills_for_level(
            &templates,
            &class_id,
            &learned_groups,
            &mut learned_skills,
            level,
        );
        let _ = world.insert(
            entity,
            (
                learned_groups,
                learned_skills,
                practice_pts,
                train_pts,
                core::Dirty,
            ),
        );
        let gname = templates
            .get_skill_group(&gid)
            .map(|g| g.name.as_str())
            .unwrap_or(&gid);
        conn.send_line(&format!(
            "You gain the '{gname}' group for {cost} {pool_label} point(s). ({remaining} remaining)"
        ));
        if !unlocked.is_empty() {
            let names: Vec<String> = unlocked
                .iter()
                .map(|id| {
                    templates
                        .get_skill(id)
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| id.clone())
                })
                .collect();
            conn.send_line(&format!("Newly unlocked: {}.", names.join(", ")));
        }
        return;
    }

    let standalone_ids: Vec<String> =
        core::class_available_standalone_skills(&templates, &class_id)
            .into_iter()
            .map(|s| s.id.clone())
            .collect();
    if let Ok(sid) = templates.resolve_skill(&lower, Some(&standalone_ids)) {
        if learned_groups.has_standalone(&sid) {
            conn.send_line(&format!("You already know '{sid}'."));
            return;
        }
        let cost = templates
            .get_skill(&sid)
            .and_then(|s| s.cp_cost_for_class(&class_id))
            .unwrap_or(1)
            .max(1) as u32;
        if avail_pts < cost {
            conn.send_line(&format!(
                "Learning '{sid}' costs {cost} {pool_label} point(s), but you only have {avail_pts}."
            ));
            return;
        }
        let remaining = if separate_train {
            train_pts.0 -= cost;
            train_pts.0
        } else {
            practice_pts.0 -= cost;
            practice_pts.0
        };
        learned_groups.add_standalone(sid.clone());
        let mut learned_skills = world
            .query_one::<&core::LearnedSkills>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .unwrap_or_default();
        let unlocked = core::unlock_skills_for_level(
            &templates,
            &class_id,
            &learned_groups,
            &mut learned_skills,
            level,
        );
        let _ = world.insert(
            entity,
            (
                learned_groups,
                learned_skills,
                practice_pts,
                train_pts,
                core::Dirty,
            ),
        );
        let sname = templates
            .get_skill(&sid)
            .map(|s| s.name.as_str())
            .unwrap_or(&sid);
        conn.send_line(&format!(
            "You learn '{sname}' for {cost} {pool_label} point(s). ({remaining} remaining)"
        ));
        if !unlocked.is_empty() {
            conn.send_line(&format!("'{sname}' is now available to practice."));
        }
        return;
    }

    conn.send_line(&format!(
        "No available group or skill matching '{trimmed}'. Type 'gain' to list options."
    ));
}

pub fn cmd_practice(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    let level = match world.query_one::<&core::Level>(entity) {
        Ok(mut q) => match q.get() {
            Some(l) => *l,
            None => {
                conn.send_line("You have no level component.");
                return;
            }
        },
        Err(_) => {
            conn.send_line("You have no level component.");
            return;
        }
    };

    let templates = oxide_server::get_templates();
    let rom_mode = is_rom_skill_mode(world, entity, templates.as_deref());
    let args = args.trim();

    if args.is_empty() || args.eq_ignore_ascii_case("list") {
        let skills = match world.query_one::<&core::LearnedSkills>(entity) {
            Ok(mut q) => match q.get() {
                Some(s) => s.clone(),
                None => {
                    conn.send_line("You have no skills component.");
                    return;
                }
            },
            Err(_) => {
                conn.send_line("You have no skills component.");
                return;
            }
        };

        let practice_pts = match world.query_one::<&core::PracticePoints>(entity) {
            Ok(mut q) => match q.get() {
                Some(p) => *p,
                None => {
                    conn.send_line("You have no practice points.");
                    return;
                }
            },
            Err(_) => {
                conn.send_line("You have no practice points.");
                return;
            }
        };

        conn.send_line("");
        conn.send_line("--- Practice & Skills ---");
        conn.send_line(&format!("Practice points: {}", practice_pts.0));
        conn.send_line("");

        if skills.skills.is_empty() {
            conn.send_line("You know no skills.");
        } else if rom_mode {
            let skill_rules = &core::game_rules().skills;
            conn.send_line("Known skills & spells:");
            let mut entries: Vec<_> = skills.skills.iter().collect();
            entries.sort_by_key(|(id, _)| id.as_str());
            for (id, rank) in entries {
                let def = templates.as_ref().and_then(|t| t.get_skill(id));
                let max_rank = def
                    .map(|d| d.max_rank)
                    .unwrap_or(skill_rules.max_skill_rank);
                let practice_cap = skill_rules.practice_cap.min(max_rank);
                let name = def.map(|d| d.name.as_str()).unwrap_or(id.as_str());
                conn.send_line(&format!(
                    "  {:<22} {:>3}% / {:>3}% (max {:>3}%)",
                    name, rank, practice_cap, max_rank
                ));
            }
        } else {
            conn.send_line("Known skills:");
            let max_rank = max_rank_for_level(level.0);
            for (id, rank) in &skills.skills {
                conn.send_line(&format!("  {:<20} rank {:>3} / {:>3}", id, rank, max_rank));
            }
        }
        conn.send_line("");
        if rom_mode {
            let cap = core::game_rules().skills.practice_cap;
            conn.send_line(&format!(
                "  Use 'practice <skill|spell>' at a trainer (up to {cap}%)."
            ));
            conn.send_line("  Use 'gain' at a trainer to acquire new groups or skills.");
        } else {
            conn.send_line("  Skills are granted through race/class selection.");
            conn.send_line("  Use 'practice <skill>' to increase a known skill's rank.");
        }
        conn.send_line("");
        return;
    }

    let skill_id = match resolve_skill_name_for_practicing(args, world, entity) {
        Ok(id) => id,
        Err(msg) => {
            conn.send_line(&msg);
            return;
        }
    };

    let mut skills = match world.query_one::<&mut core::LearnedSkills>(entity) {
        Ok(mut q) => match q.get() {
            Some(s) => s.clone(),
            None => {
                conn.send_line("You have no skills component.");
                return;
            }
        },
        Err(_) => {
            conn.send_line("You have no skills component.");
            return;
        }
    };

    let mut practice_pts = match world.query_one::<&mut core::PracticePoints>(entity) {
        Ok(mut q) => match q.get() {
            Some(p) => *p,
            None => {
                conn.send_line("You have no practice points.");
                return;
            }
        },
        Err(_) => {
            conn.send_line("You have no practice points.");
            return;
        }
    };

    let current_rank = skills.rank(&skill_id);
    if current_rank == 0 {
        conn.send_line(&format!("You don't know the skill '{skill_id}'."));
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You can't do that here. Seek out a trainer.");
            return;
        }
    };

    let room_entities = core::util::entities_in_room(world, room);
    let mut has_trainer = false;
    for e in &room_entities {
        if let Ok(mut q) = world.query_one::<&core::Trainer>(*e) {
            if q.get().is_some() {
                has_trainer = true;
                break;
            }
        }
    }

    if !has_trainer {
        conn.send_line("You can't do that here. Seek out a trainer.");
        return;
    }

    let skill_def = templates.as_ref().and_then(|t| t.get_skill(&skill_id));
    let skill_type_str = skill_def
        .map(|def| format!("{:?}", def.skill_type).to_lowercase())
        .unwrap_or_else(|| "combat".to_string());

    let mut can_train_skill = false;
    for e in room_entities {
        if let Ok(mut q) = world.query_one::<&core::Trainer>(e) {
            if let Some(t) = q.get() {
                if t.can_train(&skill_type_str) {
                    can_train_skill = true;
                    break;
                }
            }
        }
    }

    if !can_train_skill {
        conn.send_line("You can't practice that here.");
        return;
    }

    if rom_mode {
        let skill_rules = &core::game_rules().skills;
        let max_rank = skill_def
            .map(|d| d.max_rank)
            .unwrap_or(skill_rules.max_skill_rank);
        let practice_cap = skill_rules.practice_cap.min(max_rank);
        if current_rank >= practice_cap {
            conn.send_line(&format!(
                "You are already learned at '{skill_id}' ({current_rank}%). You must improve it further through use."
            ));
            return;
        }
        let cost = 1;
        if practice_pts.0 < cost {
            conn.send_line(&format!(
                "Practicing '{skill_id}' costs {cost} point(s), but you only have {}.",
                practice_pts.0
            ));
            return;
        }
        let intelligence = world
            .query_one::<&core::Attributes>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|a| a.intelligence))
            .unwrap_or(10);
        let gain = core::rom_practice_gain(intelligence);
        let new_rank = current_rank.saturating_add(gain).min(practice_cap);
        practice_pts.0 -= cost;
        skills.set_rank(&skill_id, new_rank);
        let remaining = practice_pts.0;
        let _ = world.insert(entity, (skills, practice_pts, core::Dirty));
        conn.send_line(&format!(
            "You practice '{skill_id}' to {new_rank}%. ({remaining} point(s) remaining)"
        ));
        return;
    }

    let max_rank = max_rank_for_level(level.0);
    if current_rank >= max_rank {
        conn.send_line(&format!(
            "You cannot practice '{skill_id}' beyond rank {max_rank} at your level."
        ));
        return;
    }

    let cost = 1;
    if practice_pts.0 < cost {
        conn.send_line(&format!(
            "Practicing '{skill_id}' costs {cost} point(s), but you only have {}.",
            practice_pts.0
        ));
        return;
    }

    practice_pts.0 -= cost;
    let new_rank = current_rank + 1;
    skills.set_rank(&skill_id, new_rank);
    let remaining = practice_pts.0;

    let _ = world.insert(entity, (skills, practice_pts, core::Dirty));
    conn.send_line(&format!(
        "You practice '{skill_id}' to rank {new_rank}. ({remaining} point(s) remaining)",
    ));
}

pub fn cmd_train(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    let args = args.trim();

    let mut attrs = match world.query_one::<&mut core::Attributes>(entity) {
        Ok(mut q) => match q.get() {
            Some(a) => a.clone(),
            None => {
                conn.send_line("You have no attributes component.");
                return;
            }
        },
        Err(_) => {
            conn.send_line("You have no attributes component.");
            return;
        }
    };

    let rules = core::game_rules();
    let separate_train = rules.progression.separate_train_pool;
    let prog_rules = &rules.progression;
    let prime_cost = prog_rules.train_prime_cost;
    let non_prime_cost = prog_rules.train_non_prime_cost;
    let attr_max = prog_rules.attribute_max;
    let train_attr_cost = prog_rules.train_attribute_cost;
    let accumulative = prog_rules.resource_growth_mode == "accumulative";

    let mut practice_pts = world
        .query_one::<&core::PracticePoints>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or_default();
    let mut train_pts = world
        .query_one::<&core::TrainPoints>(entity)
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or_default();

    let class_id = world
        .query_one::<&core::Class>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|c| c.0.clone()));

    let templates = oxide_server::get_templates();

    let get_attr_cost = |attr_name: &str| -> u32 {
        if separate_train {
            return train_attr_cost;
        }
        if let (Some(c_id), Some(t)) = (&class_id, &templates) {
            if let Some(class_template) = t.get_class(c_id) {
                let c = &class_template.attribute_mods;
                let mods = [
                    c.strength,
                    c.dexterity,
                    c.intelligence,
                    c.wisdom,
                    c.constitution,
                    c.charisma,
                ];
                let max_val = mods.into_iter().max().unwrap_or(0);
                if max_val > 0 {
                    let is_prime = match attr_name {
                        "strength" => c.strength == max_val,
                        "dexterity" => c.dexterity == max_val,
                        "intelligence" => c.intelligence == max_val,
                        "wisdom" => c.wisdom == max_val,
                        "constitution" => c.constitution == max_val,
                        "charisma" => c.charisma == max_val,
                        _ => false,
                    };
                    if is_prime {
                        return prime_cost;
                    }
                }
            }
        }
        non_prime_cost
    };

    if args.is_empty() {
        conn.send_line("");
        conn.send_line("--- Attribute Training ---");
        if separate_train {
            conn.send_line(&format!("Training points: {}", train_pts.0));
        } else {
            conn.send_line(&format!("Practice points: {}", practice_pts.0));
        }
        conn.send_line("");
        conn.send_line("Attributes:");
        conn.send_line(&format!(
            "  Strength:     {} (cost: {} pt(s))",
            attrs.strength,
            get_attr_cost("strength")
        ));
        conn.send_line(&format!(
            "  Dexterity:    {} (cost: {} pt(s))",
            attrs.dexterity,
            get_attr_cost("dexterity")
        ));
        conn.send_line(&format!(
            "  Intelligence: {} (cost: {} pt(s))",
            attrs.intelligence,
            get_attr_cost("intelligence")
        ));
        conn.send_line(&format!(
            "  Wisdom:       {} (cost: {} pt(s))",
            attrs.wisdom,
            get_attr_cost("wisdom")
        ));
        conn.send_line(&format!(
            "  Constitution: {} (cost: {} pt(s))",
            attrs.constitution,
            get_attr_cost("constitution")
        ));
        conn.send_line(&format!(
            "  Charisma:     {} (cost: {} pt(s))",
            attrs.charisma,
            get_attr_cost("charisma")
        ));
        if separate_train {
            conn.send_line("");
            conn.send_line("Pools (1 train each):");
            conn.send_line(&format!("  hp:      +{} max HP", prog_rules.train_hp_gain));
            conn.send_line(&format!(
                "  mana:    +{} max Mana",
                prog_rules.train_mana_gain
            ));
            conn.send_line(&format!(
                "  stamina: +{} max Stamina",
                prog_rules.train_stamina_gain
            ));
        }
        conn.send_line("");
        return;
    }

    let input = args.to_lowercase();
    let is_pool_train =
        separate_train && matches!(input.as_str(), "hp" | "mana" | "stamina" | "move" | "moves");
    let (target_attr, attr_name_cap) = if is_pool_train {
        (input.as_str(), "")
    } else {
        match input.as_str() {
            "str" | "strength" => ("strength", "Strength"),
            "dex" | "dexterity" => ("dexterity", "Dexterity"),
            "int" | "intelligence" => ("intelligence", "Intelligence"),
            "wis" | "wisdom" => ("wisdom", "Wisdom"),
            "con" | "constitution" => ("constitution", "Constitution"),
            "cha" | "charisma" => ("charisma", "Charisma"),
            _ => {
                if separate_train {
                    conn.send_line("Invalid training target. Choose from: str, dex, int, wis, con, cha, hp, mana, stamina.");
                } else {
                    conn.send_line("Invalid attribute. Choose from: Strength, Dexterity, Intelligence, Wisdom, Constitution, Charisma.");
                }
                return;
            }
        }
    };

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You can't do that here. Seek out a trainer.");
            return;
        }
    };

    let room_entities = core::util::entities_in_room(world, room);
    let mut has_trainer = false;
    for e in &room_entities {
        if let Ok(mut q) = world.query_one::<&core::Trainer>(*e) {
            if q.get().is_some() {
                has_trainer = true;
                break;
            }
        }
    }

    if !has_trainer {
        conn.send_line("You can't do that here. Seek out a trainer.");
        return;
    }

    let mut can_train_attr = false;
    for e in room_entities {
        if let Ok(mut q) = world.query_one::<&core::Trainer>(e) {
            if let Some(t) = q.get() {
                if t.can_train("attributes") {
                    can_train_attr = true;
                    break;
                }
            }
        }
    }

    if !can_train_attr {
        conn.send_line("You can't train that here.");
        return;
    }

    if is_pool_train {
        let cost = 1u32;
        if train_pts.0 < cost {
            conn.send_line(&format!(
                "Training {target_attr} costs {cost} training point, but you only have {}.",
                train_pts.0
            ));
            return;
        }
        train_pts.0 -= cost;
        match target_attr {
            "hp" => {
                let gain = prog_rules.train_hp_gain;
                if let Ok(mut q) = world.query_one::<&mut core::Health>(entity) {
                    if let Some(hp) = q.get() {
                        hp.max = hp.max.saturating_add(gain);
                        hp.current = hp.current.saturating_add(gain).min(hp.max);
                    }
                }
                let _ = world.insert(entity, (train_pts, core::Dirty));
                conn.send_line(&format!(
                    "Your maximum HP increases by {gain}! ({} training point(s) remaining)",
                    train_pts.0
                ));
            }
            "mana" => {
                let gain = prog_rules.train_mana_gain;
                if let Ok(mut q) = world.query_one::<&mut core::Mana>(entity) {
                    if let Some(mana) = q.get() {
                        mana.max = mana.max.saturating_add(gain);
                        mana.current = mana.current.saturating_add(gain).min(mana.max);
                    }
                }
                let _ = world.insert(entity, (train_pts, core::Dirty));
                conn.send_line(&format!(
                    "Your maximum Mana increases by {gain}! ({} training point(s) remaining)",
                    train_pts.0
                ));
            }
            _ => {
                let gain = prog_rules.train_stamina_gain;
                if let Ok(mut q) = world.query_one::<&mut core::Stamina>(entity) {
                    if let Some(stam) = q.get() {
                        stam.max = stam.max.saturating_add(gain);
                        stam.current = stam.current.saturating_add(gain).min(stam.max);
                    }
                }
                let _ = world.insert(entity, (train_pts, core::Dirty));
                conn.send_line(&format!(
                    "Your maximum Stamina increases by {gain}! ({} training point(s) remaining)",
                    train_pts.0
                ));
            }
        }
        return;
    }

    let current_val = match target_attr {
        "strength" => attrs.strength,
        "dexterity" => attrs.dexterity,
        "intelligence" => attrs.intelligence,
        "wisdom" => attrs.wisdom,
        "constitution" => attrs.constitution,
        "charisma" => attrs.charisma,
        _ => unreachable!(),
    };

    if current_val >= attr_max {
        conn.send_line(&format!(
            "Your {} is already at the maximum of {}.",
            attr_name_cap, attr_max
        ));
        return;
    }

    let cost = get_attr_cost(target_attr);
    let remaining_after = if separate_train {
        if train_pts.0 < cost {
            conn.send_line(&format!(
                "Training {} costs {} training point(s), but you only have {}.",
                attr_name_cap, cost, train_pts.0
            ));
            return;
        }
        train_pts.0 -= cost;
        train_pts.0
    } else {
        if practice_pts.0 < cost {
            conn.send_line(&format!(
                "Training {} costs {} practice points, but you only have {}.",
                attr_name_cap, cost, practice_pts.0
            ));
            return;
        }
        practice_pts.0 -= cost;
        practice_pts.0
    };

    let new_val = current_val + 1;
    let old_con_mod = (attrs.constitution as i32 - 10) / 2;
    match target_attr {
        "strength" => attrs.strength = new_val,
        "dexterity" => attrs.dexterity = new_val,
        "intelligence" => attrs.intelligence = new_val,
        "wisdom" => attrs.wisdom = new_val,
        "constitution" => attrs.constitution = new_val,
        "charisma" => attrs.charisma = new_val,
        _ => unreachable!(),
    }

    let level = world
        .query_one::<&core::Level>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|l| l.0))
        .unwrap_or(1);

    if target_attr == "constitution" {
        let new_con_mod = (attrs.constitution as i32 - 10) / 2;
        let hp_delta = (new_con_mod - old_con_mod) * i32::from(level);
        if hp_delta != 0 {
            if let Ok(mut q) = world.query_one::<&mut core::Health>(entity) {
                if let Some(hp) = q.get() {
                    hp.max = (hp.max + hp_delta).max(1);
                    hp.current = hp.current.min(hp.max);
                }
            }
        }
    } else if matches!(target_attr, "intelligence" | "wisdom") {
        if accumulative {
            let delta = if target_attr == "intelligence" {
                rules.regen.mana_int_mult
            } else {
                rules.regen.mana_wis_mult
            };
            if let Ok(mut q) = world.query_one::<&mut core::Mana>(entity) {
                if let Some(mana) = q.get() {
                    mana.max = mana.max.saturating_add(delta);
                }
            }
        } else {
            let formula_mana = core::Mana::from_formula(
                u16::from(level),
                u16::from(attrs.intelligence),
                u16::from(attrs.wisdom),
            );
            if let Ok(mut q) = world.query_one::<&mut core::Mana>(entity) {
                if let Some(mana) = q.get() {
                    mana.max = formula_mana.max;
                    mana.current = mana.current.min(mana.max);
                }
            }
        }
    } else if matches!(target_attr, "strength" | "dexterity") {
        if accumulative {
            let delta = if target_attr == "strength" {
                rules.regen.stamina_str_mult
            } else {
                rules.regen.stamina_dex_mult
            };
            if let Ok(mut q) = world.query_one::<&mut core::Stamina>(entity) {
                if let Some(stamina) = q.get() {
                    stamina.max = stamina.max.saturating_add(delta);
                }
            }
        } else {
            let formula_stam = core::Stamina::from_formula(
                u16::from(level),
                u16::from(attrs.strength),
                u16::from(attrs.dexterity),
            );
            if let Ok(mut q) = world.query_one::<&mut core::Stamina>(entity) {
                if let Some(stamina) = q.get() {
                    stamina.max = formula_stam.max;
                    stamina.current = stamina.current.min(stamina.max);
                }
            }
        }
    }

    let _ = world.insert(entity, (attrs, practice_pts, train_pts, core::Dirty));
    let pool_word = if separate_train {
        "training"
    } else {
        "practice"
    };
    conn.send_line(&format!(
        "You train {} to {}. ({} {} point(s) remaining)",
        attr_name_cap, new_val, remaining_after, pool_word
    ));
}

fn room_has_shrine_for_deity(world: &World, player: core::Entity, deity_id: &str) -> bool {
    let Some(room) = get_pos_room(world, player) else {
        return false;
    };
    let Ok(mut q) = world.query_one::<&FloorItems>(room) else {
        return false;
    };
    let Some(floor_items) = q.get() else {
        return false;
    };
    for &item_entity in &floor_items.0 {
        if let Ok(mut item_q) = world.query_one::<(&Name, &Item)>(item_entity) {
            if let Some((name, item)) = item_q.get() {
                let name_lower = name.0.to_lowercase();
                if name_lower.contains("shrine") && name_lower.contains(&deity_id.to_lowercase()) {
                    return true;
                }
                if item.template_id.to_lowercase().contains("shrine")
                    && item
                        .template_id
                        .to_lowercase()
                        .contains(&deity_id.to_lowercase())
                {
                    return true;
                }
            }
        }
    }
    false
}

pub fn cmd_pray(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    if let Ok(mut q) = world.query_one::<&core::PlayerState>(entity) {
        if let Some(ps) = q.get() {
            match ps {
                core::PlayerState::Resting(
                    core::RestState::Standing | core::RestState::Sitting | core::RestState::Resting,
                ) => {}
                core::PlayerState::Dead | core::PlayerState::Resting(core::RestState::Dead) => {
                    conn.send_line("You cannot pray while dead.");
                    return;
                }
                core::PlayerState::Resting(core::RestState::Unconscious) => {
                    conn.send_line("You are unconscious.");
                    return;
                }
                core::PlayerState::Resting(core::RestState::Sleeping) => {
                    conn.send_line("You cannot pray while asleep.");
                    return;
                }
                core::PlayerState::Stunned { .. } => {
                    conn.send_line("You are too stunned to focus on prayer.");
                    return;
                }
                core::PlayerState::Casting { .. } => {
                    conn.send_line("You are busy casting a spell.");
                    return;
                }
            }
        }
    }

    let in_combat = world
        .query_one::<&core::CombatState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|cs| cs.is_in_combat()))
        .unwrap_or(false);
    if in_combat {
        conn.send_line("You cannot pray in the middle of combat!");
        return;
    }

    let is_unconscious = world
        .query_one::<&core::Health>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|h| h.is_unconscious()))
        .unwrap_or(false);
    if is_unconscious {
        conn.send_line("You are unconscious.");
        return;
    }

    let target = args.trim();
    let player_deity = world
        .query_one::<&core::Deity>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .and_then(|d| d.0);

    let templates = match oxide_server::get_templates() {
        Some(t) => t,
        None => {
            conn.send_line("Server error: templates unavailable.");
            return;
        }
    };

    let deity_id = if target.is_empty() {
        match player_deity {
            Some(d) => d,
            None => {
                conn.send_line("You do not follow a deity. Who do you wish to pray to?");
                return;
            }
        }
    } else {
        let resolved = templates
            .deities
            .keys()
            .find(|k| k.to_lowercase() == target.to_lowercase())
            .cloned();
        let deity_id = match resolved {
            Some(d) => d,
            None => {
                conn.send_line(&format!("There is no deity named '{}'.", target));
                return;
            }
        };

        if Some(&deity_id) != player_deity.as_ref() {
            let room_has_shrine = room_has_shrine_for_deity(world, entity, &deity_id);
            if !room_has_shrine {
                conn.send_line(&format!(
                    "You do not follow {}, and there is no shrine to them here.",
                    deity_id
                ));
                return;
            }
        }
        deity_id
    };

    let deity_tmpl = match templates.deities.get(&deity_id) {
        Some(d) => d,
        None => {
            conn.send_line(&format!(
                "The deity '{}' does not exist in our archives.",
                deity_id
            ));
            return;
        }
    };

    let player_class = world
        .query_one::<&core::Class>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|c| c.0.clone()));
    let player_race = world
        .query_one::<&core::Race>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|r| r.0.clone()));
    let player_align = world
        .query_one::<&core::Alignment>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|a| a.0.clone()));

    if let Some(ref c_id) = player_class {
        if let Some(class_tmpl) = templates.get_class(c_id) {
            let race = player_race.as_deref().unwrap_or("");
            let align = player_align.as_deref().unwrap_or("true_neutral");
            let elig =
                core::check_deity_eligibility(&deity_id, deity_tmpl, class_tmpl, race, c_id, align);
            if !elig.is_eligible() {
                conn.send_line(&format!(
                    "You are not eligible to pray to {}.",
                    deity_tmpl.name
                ));
                return;
            }
        }
    } else {
        let race_ok = deity_tmpl.allowed_races.is_empty()
            || player_race.as_deref().is_some_and(|r| {
                deity_tmpl
                    .allowed_races
                    .iter()
                    .any(|ar| ar.eq_ignore_ascii_case(r))
            });
        let class_ok = deity_tmpl.allowed_classes.is_empty();
        let align_ok = deity_tmpl.allowed_alignments.is_empty()
            || player_align.as_deref().is_some_and(|a| {
                deity_tmpl
                    .allowed_alignments
                    .iter()
                    .any(|aa| aa.eq_ignore_ascii_case(a))
            });
        if !(race_ok && class_ok && align_ok) {
            conn.send_line(&format!(
                "You are not eligible to pray to {}.",
                deity_tmpl.name
            ));
            return;
        }
    }

    let effect = match &deity_tmpl.prayer_effect {
        Some(e) => e,
        None => {
            conn.send_line(&format!(
                "You pray to {}, but feel no response.",
                deity_tmpl.name
            ));
            return;
        }
    };

    let now = std::time::Instant::now();
    let on_cooldown = if let Ok(mut q) = world.query_one::<&core::PrayerCooldown>(entity) {
        if let Some(cooldown) = q.get() {
            let elapsed = now.duration_since(cooldown.last_prayed).as_secs();
            if elapsed < effect.cooldown_secs {
                let wait = effect.cooldown_secs - elapsed;
                conn.send_line(&format!("Your prayers to {} have been answered too recently. You must wait {} more seconds.", deity_tmpl.name, wait));
                true
            } else {
                false
            }
        } else {
            false
        }
    } else {
        false
    };

    if on_cooldown {
        return;
    }

    let _ = world.remove_one::<core::PrayerCooldown>(entity);
    let _ = world.insert(entity, (core::PrayerCooldown { last_prayed: now },));

    conn.send_line(&format!(
        "You bow your head and pray to {}.",
        deity_tmpl.name
    ));
    conn.send_line(&format!("You feel a response: {}", effect.description));

    for msg in core::systems::prayer::apply_prayer_effect(world, entity, &deity_id, effect) {
        conn.send_line(&msg);
    }

    let _ = world.insert(entity, (core::Dirty,));
}

pub fn cmd_sit(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    match core::try_transition_player_state(world, entity, core::PlayerStateTrigger::Sit) {
        Ok(_) => {
            conn.send_line("You sit down.");
            if let Ok(mut name_q) = world.query_one::<&core::Name>(entity) {
                if let Some(name) = name_q.get() {
                    if let Some(room) = get_pos_room(world, entity) {
                        broadcast_to_room_perceived(
                            world,
                            registry,
                            room,
                            entity,
                            false,
                            &format!("{} sits down.", name.0),
                            Some("Someone sits down."),
                        );
                    }
                }
            }
        }
        Err(err) => {
            let msg = match err {
                "You are stunned and cannot move." => "You are stunned and cannot move.",
                "You are too busy casting to do that." => "You are too busy casting to sit down.",
                "You must wake up first." => "You must wake up first.",
                "You are unconscious." => "You are unconscious.",
                "You are already sitting." => "You are already sitting.",
                "You are a ghost and cannot do that." => "You are a ghost! Ghosts do not sit down.",
                _ => err,
            };
            conn.send_line(msg);
        }
    }
}

pub fn cmd_rest(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    match core::try_transition_player_state(world, entity, core::PlayerStateTrigger::Rest) {
        Ok(_) => {
            conn.send_line("You lean back and rest.");
            if let Ok(mut name_q) = world.query_one::<&core::Name>(entity) {
                if let Some(name) = name_q.get() {
                    if let Some(room) = get_pos_room(world, entity) {
                        broadcast_to_room_perceived(
                            world,
                            registry,
                            room,
                            entity,
                            false,
                            &format!("{} rests.", name.0),
                            Some("Someone rests."),
                        );
                    }
                }
            }
        }
        Err(err) => {
            let msg = match err {
                "You are stunned and cannot move." => "You are stunned and cannot rest.",
                "You are too busy casting to do that." => "You are too busy casting to rest.",
                "You must wake up first." => "You must wake up first.",
                "You are unconscious." => "You are unconscious.",
                "You are already resting." => "You are already resting.",
                "You are a ghost and cannot do that." => "You are a ghost! Ghosts do not rest.",
                _ => err,
            };
            conn.send_line(msg);
        }
    }
}

pub fn cmd_sleep(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    match core::try_transition_player_state(world, entity, core::PlayerStateTrigger::Sleep) {
        Ok(_) => {
            conn.send_line("You lie down and go to sleep.");
            if let Ok(mut name_q) = world.query_one::<&core::Name>(entity) {
                if let Some(name) = name_q.get() {
                    if let Some(room) = get_pos_room(world, entity) {
                        broadcast_to_room_perceived(
                            world,
                            registry,
                            room,
                            entity,
                            false,
                            &format!("{} goes to sleep.", name.0),
                            Some("Someone goes to sleep."),
                        );
                    }
                }
            }
        }
        Err(err) => {
            let msg = match err {
                "You are stunned and cannot move." => "You are stunned and cannot sleep.",
                "You are too busy casting to do that." => "You are too busy casting to sleep.",
                "You must wake up first." => "You must wake up first.",
                "You are unconscious." => "You are unconscious.",
                "You are already sleeping." => "You are already sleeping.",
                "You are a ghost and cannot do that." => "You are a ghost! Ghosts do not sleep.",
                _ => err,
            };
            conn.send_line(msg);
        }
    }
}

pub fn cmd_wake(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    match core::try_transition_player_state(world, entity, core::PlayerStateTrigger::Wake) {
        Ok(_) => {
            conn.send_line("You wake up.");
            if let Ok(mut name_q) = world.query_one::<&core::Name>(entity) {
                if let Some(name) = name_q.get() {
                    if let Some(room) = get_pos_room(world, entity) {
                        broadcast_to_room_perceived(
                            world,
                            registry,
                            room,
                            entity,
                            false,
                            &format!("{} wakes up.", name.0),
                            Some("Someone wakes up."),
                        );
                    }
                }
            }
        }
        Err(err) => {
            let msg = match err {
                "You are stunned and cannot move." => "You are stunned and cannot wake up.",
                "You are unconscious." => "You are unconscious.",
                "You are already awake." => "You are already awake.",
                "You are a ghost and cannot do that." => "You are a ghost! You cannot wake up.",
                _ => err,
            };
            conn.send_line(msg);
        }
    }
}

pub fn cmd_stand(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    match core::try_transition_player_state(world, entity, core::PlayerStateTrigger::Stand) {
        Ok(_) => {
            conn.send_line("You stand up.");
            if let Ok(mut name_q) = world.query_one::<&core::Name>(entity) {
                if let Some(name) = name_q.get() {
                    if let Some(room) = get_pos_room(world, entity) {
                        broadcast_to_room_perceived(
                            world,
                            registry,
                            room,
                            entity,
                            false,
                            &format!("{} stands up.", name.0),
                            Some("Someone stands up."),
                        );
                    }
                }
            }
        }
        Err(err) => {
            let msg = match err {
                "You are stunned and cannot move." => "You are stunned and cannot stand up.",
                "You are unconscious." => "You are unconscious.",
                "You are already standing." => "You are already standing.",
                "You are too busy casting to do that." => "You are too busy casting to stand up.",
                "You are a ghost and cannot do that." => {
                    "You are a ghost! Ghosts stand in ethereal form."
                }
                _ => err,
            };
            conn.send_line(msg);
        }
    }
}

pub fn cmd_die(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    let mut is_unconscious = false;
    if let Ok(mut q) = world.query_one::<&core::Health>(entity) {
        if let Some(hp) = q.get() {
            if hp.current <= 0 {
                is_unconscious = true;
            }
        }
    }
    if !is_unconscious {
        if let Ok(mut q) = world.query_one::<&core::PlayerState>(entity) {
            if let Some(core::PlayerState::Resting(core::RestState::Unconscious)) = q.get() {
                is_unconscious = true;
            }
        }
    }

    if !is_unconscious {
        conn.send_line("You can only choose to die when you are unconscious.");
        return;
    }

    let name = world
        .query_one::<&core::Name>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|n| n.0.clone()))
        .unwrap_or_else(|| "Someone".to_string());

    let room = get_pos_room(world, entity);

    core::systems::combat::handle_death(world, entity);

    conn.send_line(
        "You choose to submit to death...\r\nAlas, you are dead! You are a ghost now...",
    );

    oxide_server::prompt::send_player_prompt(world, entity, registry);

    if let Some(r) = room {
        broadcast_to_room_except(
            world,
            registry,
            r,
            entity,
            &format!("{} has died.\r\n{} is dead! R.I.P.", name, name),
        );
    }
}

pub fn cmd_reclaim(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    let is_ghost = world
        .query_one::<&core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| matches!(s, core::PlayerState::Dead)))
        .unwrap_or(false);

    if !is_ghost {
        conn.send_line("You are already alive.");
        return;
    }

    let player_db_id = world
        .query_one::<&core::DbId>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|d| d.0));

    let corpse_entity = if let Some(room) = get_pos_room(world, entity) {
        let mut eligible_rooms = vec![room];
        if core::game_rules().death.reclaim_adjacent_room {
            if let Ok(mut q) = world.query_one::<&core::RoomExits>(room) {
                if let Some(exits) = q.get() {
                    for ex in &exits.0 {
                        eligible_rooms.push(ex.dest);
                    }
                }
            }
        }
        let mut found = None;
        let mut to_update = None;
        {
            let mut q = world.query::<(&core::Corpse, &core::Position)>();
            for (raw, (corpse, pos)) in q.iter() {
                if eligible_rooms.contains(&pos.room) {
                    let is_owner = corpse.owner == Some(entity)
                        || (player_db_id.is_some() && corpse.owner_db_id == player_db_id);
                    if is_owner {
                        found = Some(raw);
                        if corpse.owner != Some(entity) {
                            to_update = Some(raw);
                        }
                        break;
                    }
                }
            }
        }
        if let Some(c_entity) = to_update {
            if let Ok(mut q) = world.query_one::<&mut core::Corpse>(c_entity) {
                if let Some(corpse) = q.get() {
                    corpse.owner = Some(entity);
                }
            }
        }
        found
    } else {
        None
    };

    let corpse_entity = match corpse_entity {
        Some(c) => c,
        None => {
            conn.send_line("Your corpse is not in this room. You cannot reclaim your body here.");
            return;
        }
    };

    let corpse_eq = world
        .query_one::<&core::Equipment>(corpse_entity)
        .ok()
        .and_then(|mut q| q.get().map(|eq| eq.slots.clone()))
        .unwrap_or_default();

    let mut spilled_items = Vec::new();
    let mut insert_new_eq = None;
    if let Ok(mut q) = world.query_one::<&mut core::Equipment>(entity) {
        if let Some(player_eq) = q.get() {
            for (slot, item) in corpse_eq {
                if player_eq.equipped(&slot).is_some() {
                    spilled_items.push(item);
                } else {
                    player_eq.equip(slot, item);
                }
            }
        } else if !corpse_eq.is_empty() {
            let mut eq = core::Equipment::new();
            eq.slots = corpse_eq;
            insert_new_eq = Some(eq);
        }
    } else if !corpse_eq.is_empty() {
        let mut eq = core::Equipment::new();
        eq.slots = corpse_eq;
        insert_new_eq = Some(eq);
    }
    if let Some(eq) = insert_new_eq {
        let _ = world.insert(entity, (eq,));
    }

    let corpse_inv = world
        .query_one::<&core::Inventory>(corpse_entity)
        .ok()
        .and_then(|mut q| q.get().map(|inv| inv.0.clone()))
        .unwrap_or_default();

    let mut insert_new_inv = None;
    if let Ok(mut q) = world.query_one::<&mut core::Inventory>(entity) {
        if let Some(player_inv) = q.get() {
            player_inv.0.extend(corpse_inv);
            player_inv.0.extend(spilled_items);
        } else if !corpse_inv.is_empty() || !spilled_items.is_empty() {
            let mut combined = corpse_inv;
            combined.extend(spilled_items);
            insert_new_inv = Some(combined);
        }
    } else if !corpse_inv.is_empty() || !spilled_items.is_empty() {
        let mut combined = corpse_inv;
        combined.extend(spilled_items);
        insert_new_inv = Some(combined);
    }
    if let Some(combined) = insert_new_inv {
        let _ = world.insert(entity, (core::Inventory(combined),));
    }

    let death_rules = &core::game_rules().death;
    let xp_lost = world
        .query_one::<&core::Corpse>(corpse_entity)
        .ok()
        .and_then(|mut q| q.get().map(|c| c.death_xp_lost))
        .unwrap_or(0);
    let mut xp_refunded = 0u64;
    if xp_lost > 0 && death_rules.reclaim_xp_refund_percent > 0.0 {
        let refund = ((xp_lost as f64) * death_rules.reclaim_xp_refund_percent).round() as u64;
        if refund > 0 {
            if let Ok(mut q) = world.query_one::<&mut core::Experience>(entity) {
                if let Some(xp) = q.get() {
                    xp.0 = xp.0.saturating_add(refund);
                    xp_refunded = refund;
                }
            }
        }
    }

    if let Ok(mut q) = world.query_one::<&mut core::Health>(entity) {
        if let Some(hp) = q.get() {
            let pct = death_rules.reclaim_hp_percent;
            hp.current = ((hp.max as f32 * pct).round() as i32).clamp(1, hp.max);
        }
    }

    if death_rules.reclaim_grace_secs > 0 {
        core::apply_reclaim_grace(world, entity, death_rules.reclaim_grace_secs);
    }

    let _ = core::try_transition_player_state(world, entity, core::PlayerStateTrigger::Revive);
    let _ = world.insert(entity, (core::Dirty,));

    let _ = world.despawn(corpse_entity);

    conn.send_line("You reclaim your body and return to the land of the living!");
    if xp_refunded > 0 {
        conn.send_line(&format!(
            "You recover {xp_refunded} experience from your corpse."
        ));
    }
    if death_rules.reclaim_grace_secs > 0 {
        conn.send_line(&format!(
            "A brief spirit grace shields you for {} second(s) until you act.",
            death_rules.reclaim_grace_secs
        ));
    }
    if let Ok(mut name_q) = world.query_one::<&core::Name>(entity) {
        if let Some(name) = name_q.get() {
            if let Some(room) = get_pos_room(world, entity) {
                broadcast_to_room_except(
                    world,
                    registry,
                    room,
                    entity,
                    &format!("{} returns to life!", name.0),
                );
            }
        }
    }
}

/// Locate the player's active corpse, displaying room name, decay countdown,
/// and a spirit-sense direction hint via bounded BFS over non-hidden exits.
pub fn cmd_corpse(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };
    let player_db_id = world
        .query_one::<&core::DbId>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|d| d.0));
    let mut found: Option<(core::Entity, core::Entity, u64)> = None;
    {
        let now = std::time::Instant::now();
        let mut q = world.query::<(&core::Corpse, &core::Position)>();
        for (raw, (corpse, pos)) in q.iter() {
            let is_owner = corpse.owner == Some(entity)
                || (player_db_id.is_some() && corpse.owner_db_id == player_db_id);
            if is_owner {
                let elapsed = now.duration_since(corpse.created_at).as_secs();
                let remaining = corpse.decay_secs.saturating_sub(elapsed);
                found = Some((raw, pos.room, remaining));
                break;
            }
        }
    }
    let Some((_, corpse_room, remaining_secs)) = found else {
        conn.send_line("You do not currently have a corpse in the world.");
        return;
    };
    let room_name = world
        .query_one::<&core::Room>(corpse_room)
        .ok()
        .and_then(|mut q| q.get().map(|r| r.name.clone()))
        .unwrap_or_else(|| "an unknown place".to_string());
    let mins = remaining_secs / 60;
    let secs = remaining_secs % 60;
    conn.send_line(&format!(
        "Your corpse lies in {room_name} (decays in {mins}m {secs:02}s)."
    ));

    let Some(start_room) = get_pos_room(world, entity) else {
        return;
    };
    if start_room == corpse_room {
        conn.send_line("Your corpse is right here!");
        return;
    }

    // Bounded BFS over non-hidden exits to compute first direction step.
    use std::collections::{HashSet, VecDeque};
    let mut visited = HashSet::new();
    let mut queue: VecDeque<(core::Entity, &'static str, usize)> = VecDeque::new();
    visited.insert(start_room);
    if let Ok(mut q) = world.query_one::<&core::RoomExits>(start_room) {
        if let Some(exits) = q.get() {
            for ex in &exits.0 {
                if !ex.is_hidden() && visited.insert(ex.dest) {
                    queue.push_back((ex.dest, ex.direction.long_name(), 1));
                }
            }
        }
    }
    let mut sense = None;
    while let Some((curr, first_dir, dist)) = queue.pop_front() {
        if curr == corpse_room {
            sense = Some((first_dir, dist));
            break;
        }
        if visited.len() >= 100 {
            break;
        }
        if let Ok(mut q) = world.query_one::<&core::RoomExits>(curr) {
            if let Some(exits) = q.get() {
                for ex in &exits.0 {
                    if !ex.is_hidden() && visited.insert(ex.dest) {
                        queue.push_back((ex.dest, first_dir, dist + 1));
                    }
                }
            }
        }
    }
    if let Some((dir, dist)) = sense {
        let noun = if dist == 1 { "room" } else { "rooms" };
        conn.send_line(&format!(
            "You sense your body to the {dir} ({dist} {noun} away)."
        ));
    } else {
        conn.send_line("You cannot sense a direct path to your corpse from here.");
    }
}

pub fn cmd_revive(
    world: &mut World,
    conn: &mut dyn Connection,
    name: &str,
    args: &str,
    registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    let is_ghost = world
        .query_one::<&core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|s| matches!(s, core::PlayerState::Dead)))
        .unwrap_or(false);

    if !is_ghost {
        conn.send_line("You are already alive.");
        return;
    }

    let room = match get_pos_room(world, entity) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    let player_db_id = world
        .query_one::<&core::DbId>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|d| d.0));

    let corpse_entity = {
        let mut found = None;
        let mut q = world.query::<(&core::Corpse, &core::Position)>();
        for (raw, (corpse, pos)) in q.iter() {
            if pos.room == room {
                let is_owner = corpse.owner == Some(entity)
                    || (player_db_id.is_some() && corpse.owner_db_id == player_db_id);
                if is_owner {
                    found = Some(raw);
                    break;
                }
            }
        }
        found
    };

    if corpse_entity.is_some() {
        cmd_reclaim(world, conn, name, args, registry);
        return;
    }

    let can_revive = world.query_one::<&core::RoomAllowRevive>(room).is_ok();

    if !can_revive {
        conn.send_line("You cannot revive here. You must find your corpse or pray at a temple.");
        return;
    }

    let death_rules = &core::game_rules().death;
    if let Ok(mut q) = world.query_one::<&mut core::Health>(entity) {
        if let Some(hp) = q.get() {
            let pct = death_rules.revive_hp_percent;
            hp.current = ((hp.max as f32 * pct).round() as i32).clamp(1, hp.max);
        }
    }

    if death_rules.revive_sickness_secs > 0 && death_rules.revive_sickness_penalty_percent > 0.0 {
        core::apply_resurrection_sickness(
            world,
            entity,
            death_rules.revive_sickness_secs,
            death_rules.revive_sickness_penalty_percent,
        );
    }

    let degraded = if death_rules.revive_extra_durability_loss_percent > 0.0 {
        core::apply_equipment_durability_loss_percent(
            world,
            entity,
            death_rules.revive_extra_durability_loss_percent,
        )
    } else {
        0
    };

    let _ = core::try_transition_player_state(world, entity, core::PlayerStateTrigger::Revive);
    let _ = world.insert(entity, (core::Dirty,));

    conn.send_line("You pray at the altar and are restored to life!");
    if death_rules.revive_sickness_secs > 0 && death_rules.revive_sickness_penalty_percent > 0.0 {
        conn.send_line(&format!(
            "Resurrection sickness weakens you for {} second(s).",
            death_rules.revive_sickness_secs
        ));
    }
    if degraded > 0 {
        conn.send_line(&format!(
            "The violent recall wears down {degraded} piece(s) of your equipment."
        ));
    }
    if let Ok(mut name_q) = world.query_one::<&core::Name>(entity) {
        if let Some(name) = name_q.get() {
            broadcast_to_room_except(
                world,
                registry,
                room,
                entity,
                &format!("{} returns to life!", name.0),
            );
        }
    }
}

pub fn cmd_toggle(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    let arg = args.trim().to_lowercase();
    if arg.is_empty() {
        if let Ok(mut q) = world.query_one::<&core::Player>(entity) {
            if let Some(p) = q.get() {
                conn.send_line("Toggle settings:");
                conn.send_line(&format!(
                    "  resurrect: {}",
                    if p.no_resurrect {
                        "OFF (blocked)"
                    } else {
                        "ON (allowed)"
                    }
                ));
                conn.send_line(&format!(
                    "  follow:    {}",
                    if p.no_follow {
                        "OFF (blocked)"
                    } else {
                        "ON (allowed)"
                    }
                ));
                conn.send_line(&format!(
                    "  portal:    {}",
                    if p.no_portal {
                        "OFF (blocked)"
                    } else {
                        "ON (allowed)"
                    }
                ));
                return;
            }
        }
        conn.send_line("Toggle options: resurrect, follow, portal");
        return;
    }
    if arg == "resurrect" || arg == "res" {
        let mut current_val = false;
        if let Ok(mut q) = world.query_one::<&mut core::Player>(entity) {
            if let Some(player) = q.get() {
                player.no_resurrect = !player.no_resurrect;
                current_val = player.no_resurrect;
            }
        }
        let _ = world.insert(entity, (core::Dirty,));
        if current_val {
            conn.send_line("You will now prevent unwanted resurrections (no_resurrect is ON).");
        } else {
            conn.send_line("You now allow resurrections (no_resurrect is OFF).");
        }
    } else if arg == "follow" {
        let mut current_val = false;
        if let Ok(mut q) = world.query_one::<&mut core::Player>(entity) {
            if let Some(player) = q.get() {
                player.no_follow = !player.no_follow;
                current_val = player.no_follow;
            }
        }
        let _ = world.insert(entity, (core::Dirty,));
        if current_val {
            conn.send_line("You will now prevent others from following you (no_follow is ON).");
        } else {
            conn.send_line("You now allow others to follow you (no_follow is OFF).");
        }
    } else if arg == "portal" || arg == "teleport" {
        let mut current_val = false;
        if let Ok(mut q) = world.query_one::<&mut core::Player>(entity) {
            if let Some(player) = q.get() {
                player.no_portal = !player.no_portal;
                current_val = player.no_portal;
            }
        }
        let _ = world.insert(entity, (core::Dirty,));
        if current_val {
            conn.send_line(
                "You will now prevent others from teleporting/portaling you (no_portal is ON).",
            );
        } else {
            conn.send_line("You now allow others to teleport/portal you (no_portal is OFF).");
        }
    } else {
        conn.send_line("Toggle options: resurrect, follow, portal");
    }
}

pub fn cmd_quest(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    let templates = match oxide_server::get_templates() {
        Some(t) => t,
        None => {
            conn.send_line("Error: Template registry not loaded.");
            return;
        }
    };

    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.is_empty() {
        list_quests(world, conn, entity, &templates);
        return;
    }

    match parts[0].to_lowercase().as_str() {
        "list" => {
            list_quests(world, conn, entity, &templates);
        }
        "show" | "info" => {
            if parts.len() < 2 {
                conn.send_line("Usage: quest show <quest_id>");
                return;
            }
            show_quest(world, conn, entity, parts[1], &templates);
        }
        "accept" => {
            if parts.len() < 2 {
                conn.send_line("Usage: quest accept <quest_id>");
                return;
            }
            accept_quest_command(world, conn, entity, parts[1], &templates);
        }
        "complete" | "turnin" => {
            if parts.len() < 2 {
                conn.send_line("Usage: quest complete <quest_id>");
                return;
            }
            complete_quest_command(world, conn, entity, parts[1], &templates);
        }
        "abandon" => {
            if parts.len() < 2 {
                conn.send_line("Usage: quest abandon <quest_id>");
                return;
            }
            abandon_quest_command(world, conn, entity, parts[1]);
        }
        _ => {
            conn.send_line("Unknown quest subcommand. Try: list, show, accept, complete, abandon");
        }
    }
}

fn list_quests(
    world: &World,
    conn: &mut dyn Connection,
    player: core::Entity,
    templates: &core::templates::TemplateRegistry,
) {
    let mut q_log = match world.query_one::<&core::QuestLog>(player) {
        Ok(q) => q,
        Err(_) => {
            conn.send_line("You have no quest log.");
            return;
        }
    };
    let quest_log = match q_log.get() {
        Some(log) => log,
        None => {
            conn.send_line("You have no quest log.");
            return;
        }
    };

    if quest_log.active.is_empty() && quest_log.completed.is_empty() {
        conn.send_line("You have no quests.");
        return;
    }

    if !quest_log.active.is_empty() {
        conn.send_line("Active Quests:");
        let mut active_entries: Vec<(&String, &core::QuestProgress)> =
            quest_log.active.iter().collect();
        active_entries.sort_by(|a, b| a.0.cmp(b.0));
        for (quest_id, progress) in active_entries {
            if let Some(quest_def) = templates.quests.get(quest_id) {
                let all_done = progress.objectives.iter().all(|o| o.completed);
                let status = if all_done { " (Ready to turn in)" } else { "" };
                conn.send_line(&format!(
                    "  {} - {}{}",
                    quest_def.id, quest_def.name, status
                ));
            } else {
                conn.send_line(&format!("  {} (Unknown Quest definition)", quest_id));
            }
        }
    }

    if !quest_log.completed.is_empty() {
        conn.send_line("Completed Quests:");
        let mut completed_ids: Vec<&String> = quest_log.completed.iter().collect();
        completed_ids.sort();
        for quest_id in completed_ids {
            if let Some(quest_def) = templates.quests.get(quest_id) {
                conn.send_line(&format!("  {} - {}", quest_def.id, quest_def.name));
            } else {
                conn.send_line(&format!("  {}", quest_id));
            }
        }
    }
}

fn show_quest(
    world: &World,
    conn: &mut dyn Connection,
    player: core::Entity,
    quest_id: &str,
    templates: &core::templates::TemplateRegistry,
) {
    let mut q_log = match world.query_one::<&core::QuestLog>(player) {
        Ok(q) => q,
        Err(_) => {
            conn.send_line("You have no quest log.");
            return;
        }
    };
    let quest_log = match q_log.get() {
        Some(log) => log,
        None => {
            conn.send_line("You have no quest log.");
            return;
        }
    };

    let progress = match quest_log.active.get(quest_id) {
        Some(p) => p,
        None => {
            if quest_log.completed.contains(quest_id) {
                if let Some(quest_def) = templates.quests.get(quest_id) {
                    conn.send_line(&format!("Quest: {}", quest_def.name));
                    conn.send_line("Status: Completed");
                    conn.send_line(&format!("Description: {}", quest_def.description));
                } else {
                    conn.send_line(&format!("Quest '{}' (Completed)", quest_id));
                }
            } else {
                conn.send_line("You are not on that quest.");
            }
            return;
        }
    };

    let quest_def = match templates.quests.get(quest_id) {
        Some(d) => d,
        None => {
            conn.send_line("Error: Quest definition not found.");
            return;
        }
    };

    conn.send_line(&format!("Quest: {}", quest_def.name));
    conn.send_line(&format!("Description: {}", quest_def.description));
    conn.send_line("Objectives:");
    for (objective, obj_progress) in quest_def.objectives.iter().zip(&progress.objectives) {
        let status = if obj_progress.completed { "[x]" } else { "[ ]" };
        match objective {
            core::templates::QuestObjective::Kill { mob, count } => {
                let mob_name = templates
                    .mobs
                    .get(mob)
                    .map(|m| m.name.as_str())
                    .unwrap_or(mob);
                conn.send_line(&format!(
                    "  {} Kill {}: {}/{}",
                    status, mob_name, obj_progress.current, count
                ));
            }
            core::templates::QuestObjective::Gather { item, count } => {
                let item_name = templates
                    .items
                    .get(item)
                    .map(|i| i.name.as_str())
                    .unwrap_or(item);
                conn.send_line(&format!(
                    "  {} Gather {}: {}/{}",
                    status, item_name, obj_progress.current, count
                ));
            }
            core::templates::QuestObjective::Deliver { item, npc } => {
                let item_name = templates
                    .items
                    .get(item)
                    .map(|i| i.name.as_str())
                    .unwrap_or(item);
                let npc_name = templates
                    .mobs
                    .get(npc)
                    .map(|m| m.name.as_str())
                    .unwrap_or(npc);
                conn.send_line(&format!(
                    "  {} Deliver {} to {}",
                    status, item_name, npc_name
                ));
            }
            core::templates::QuestObjective::Explore { room } => {
                let room_name = room
                    .split_once(':')
                    .and_then(|(area_id, room_id)| {
                        templates
                            .areas
                            .get(area_id)
                            .and_then(|a| a.rooms.get(room_id))
                            .map(|r| r.name.as_str())
                    })
                    .unwrap_or(room.as_str());
                conn.send_line(&format!("  {} Explore room: {}", status, room_name));
            }
            core::templates::QuestObjective::Talk { npc } => {
                let npc_name = templates
                    .mobs
                    .get(npc)
                    .map(|m| m.name.as_str())
                    .unwrap_or(npc);
                conn.send_line(&format!("  {} Talk to {}", status, npc_name));
            }
        }
    }
}

fn accept_quest_command(
    world: &mut World,
    conn: &mut dyn Connection,
    player: core::Entity,
    quest_id: &str,
    templates: &core::templates::TemplateRegistry,
) {
    let quest_def = match templates.quests.get(quest_id) {
        Some(qd) => qd,
        None => {
            conn.send_line(&format!("Quest '{}' does not exist.", quest_id));
            return;
        }
    };

    let room = match get_pos_room(world, player) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    if let Some(ref giver_id) = quest_def.giver_npc {
        let occupants = core::util::entities_in_room(world, room);
        let mut giver_present = false;
        for occupant in occupants {
            if let Ok(mut q_npc) = world.query_one::<&core::Npc>(occupant) {
                if let Some(npc) = q_npc.get() {
                    if npc.template_id == *giver_id {
                        giver_present = true;
                        break;
                    }
                }
            }
        }
        if !giver_present {
            let giver_name = templates
                .mobs
                .get(giver_id)
                .map(|m| m.name.as_str())
                .unwrap_or(giver_id);
            conn.send_line(&format!(
                "You must be near {} to accept this quest.",
                giver_name
            ));
            return;
        }
    }

    match core::accept_quest(world, player, quest_id, templates) {
        Ok(msgs) => {
            for msg in msgs {
                conn.send_line(&msg);
            }
            let level_up_msgs = oxide_server::award_xp(world, player);
            for msg in level_up_msgs {
                conn.send_line(&msg);
            }
        }
        Err(err) => {
            conn.send_line(&err);
        }
    }
}

fn complete_quest_command(
    world: &mut World,
    conn: &mut dyn Connection,
    player: core::Entity,
    quest_id: &str,
    templates: &core::templates::TemplateRegistry,
) {
    let quest_def = match templates.quests.get(quest_id) {
        Some(qd) => qd,
        None => {
            conn.send_line(&format!("Quest '{}' does not exist.", quest_id));
            return;
        }
    };

    let room = match get_pos_room(world, player) {
        Some(r) => r,
        None => {
            conn.send_line("You are nowhere.");
            return;
        }
    };

    if let Some(ref turn_in_id) = quest_def.turn_in_npc {
        let occupants = core::util::entities_in_room(world, room);
        let mut turn_in_present = false;
        for occupant in occupants {
            if let Ok(mut q_npc) = world.query_one::<&core::Npc>(occupant) {
                if let Some(npc) = q_npc.get() {
                    if npc.template_id == *turn_in_id {
                        turn_in_present = true;
                        break;
                    }
                }
            }
        }
        if !turn_in_present {
            let turn_in_name = templates
                .mobs
                .get(turn_in_id)
                .map(|m| m.name.as_str())
                .unwrap_or(turn_in_id);
            conn.send_line(&format!(
                "You must be near {} to complete this quest.",
                turn_in_name
            ));
            return;
        }
    }

    match core::complete_quest(world, player, quest_id, templates) {
        Ok(msgs) => {
            for msg in msgs {
                conn.send_line(&msg);
            }
            let level_up_msgs = oxide_server::award_xp(world, player);
            for msg in level_up_msgs {
                conn.send_line(&msg);
            }
        }
        Err(err) => {
            conn.send_line(&err);
        }
    }
}

fn abandon_quest_command(
    world: &mut World,
    conn: &mut dyn Connection,
    player: core::Entity,
    quest_id: &str,
) {
    match core::abandon_quest(world, player, quest_id) {
        Ok(msgs) => {
            for msg in msgs {
                conn.send_line(&msg);
            }
        }
        Err(err) => {
            conn.send_line(&err);
        }
    }
}

pub fn cmd_talk(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let Some(entity) = conn.entity() else {
        conn.send_line("You have no form.");
        return;
    };

    let target_query = args.trim();
    if target_query.is_empty() {
        conn.send_line("Talk to whom?");
        return;
    }

    let Some(room) = get_pos_room(world, entity) else {
        conn.send_line("You are nowhere.");
        return;
    };

    let mut npc_candidates = Vec::new();
    for (npc_ent, (npc, pos)) in world.query::<(&core::Npc, &core::Position)>().iter() {
        if pos.room == room {
            let npc_name = core::get_name(world, npc_ent)
                .map(|n| n.0)
                .unwrap_or_else(|| npc.template_id.clone());
            npc_candidates.push((
                npc_name.clone(),
                (npc_ent, npc.template_id.clone(), npc_name),
            ));
        }
    }

    let matched = match core::trie::trie_match(target_query, npc_candidates) {
        core::trie::TrieMatch::One(m) => Some(m),
        core::trie::TrieMatch::Many(mut list) => list.drain(..).next(),
        core::trie::TrieMatch::None => None,
    };

    let Some((_npc_ent, npc_template_id, npc_name)) = matched else {
        conn.send_line(&format!("You don't see '{}' here.", target_query));
        return;
    };

    let Some(templates) = oxide_server::get_templates() else {
        conn.send_line("Error: Template registry not loaded.");
        return;
    };

    conn.send_line(&format!("You speak with {}.", npc_name));

    let msgs = core::handle_talk_event(world, entity, &npc_template_id, &templates);
    if msgs.is_empty() {
        conn.send_line(&format!("{} nods politely.", npc_name));
    } else {
        for msg in msgs {
            conn.send_line(&msg);
        }
        let level_up_msgs = oxide_server::award_xp(world, entity);
        for msg in level_up_msgs {
            conn.send_line(&msg);
        }
        let _ = world.insert(entity, (core::Dirty,));
    }
}

pub fn cmd_faction(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    let templates = match oxide_server::get_templates() {
        Some(t) => t,
        None => {
            conn.send_line("Error: Template registry not loaded.");
            return;
        }
    };

    let fs = match world.query_one::<&core::FactionStanding>(entity) {
        Ok(mut q) => q.get().cloned().unwrap_or_default(),
        Err(_) => core::FactionStanding::new(),
    };

    if fs.standings.is_empty() {
        conn.send_line("You have no faction standings.");
        return;
    }

    conn.send_line("Your faction standings:");
    conn.send_line("------------------------------------------------");
    for (faction_id, standing) in &fs.standings {
        let faction_name = templates
            .factions
            .get(faction_id)
            .map(|f| f.name.as_str())
            .unwrap_or(faction_id);

        let rank = templates
            .factions
            .get(faction_id)
            .map(|f| f.get_rank(*standing))
            .unwrap_or_else(|| "Neutral".to_string());

        conn.send_line(&format!(
            "{:<24} : {:>6} ({})",
            faction_name, standing, rank
        ));
    }
}

pub fn cmd_recipes(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    let templates = match oxide_server::get_templates() {
        Some(t) => t,
        None => {
            conn.send_line("Error: Template registry not loaded.");
            return;
        }
    };

    let lr = match world.query_one::<&core::LearnedRecipes>(entity) {
        Ok(mut q) => q.get().cloned().unwrap_or_default(),
        Err(_) => core::LearnedRecipes::new(),
    };

    if lr.recipes.is_empty() {
        conn.send_line("You do not know any crafting recipes.");
        return;
    }

    conn.send_line("You know the following recipes:");
    conn.send_line("------------------------------------------------");
    for recipe_id in &lr.recipes {
        if let Some(recipe) = templates.recipes.get(recipe_id) {
            conn.send_line(&format!(
                "{} (Difficulty {}, Success Chance {}%):",
                recipe.name, recipe.difficulty, recipe.success_chance
            ));
            conn.send_line(&format!("  Description: {}", recipe.description));
            if let Some(ref station) = recipe.station {
                conn.send_line(&format!("  Station: {}", station.replace("station:", "")));
            }
            if let Some(ref skill_req) = recipe.skill_requirement {
                conn.send_line(&format!(
                    "  Skill: {} (Rank {})",
                    skill_req.id, skill_req.rank
                ));
            }
            conn.send_line("  Materials:");
            for material in &recipe.materials {
                let mat_name = templates
                    .items
                    .get(&material.template_id)
                    .map(|i| i.name.as_str())
                    .unwrap_or(&material.template_id);
                conn.send_line(&format!("    - {} x {}", mat_name, material.quantity));
            }
            let res_name = templates
                .items
                .get(&recipe.result.template_id)
                .map(|i| i.name.as_str())
                .unwrap_or(&recipe.result.template_id);
            conn.send_line("  Result:");
            conn.send_line(&format!("    - {} x {}", res_name, recipe.result.quantity));
            conn.send_line("");
        }
    }
}

pub fn cmd_advance(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let player = match conn.entity() {
        Some(p) => p,
        None => return,
    };
    let class_id = args.trim();
    if class_id.is_empty() {
        conn.send_line("Usage: @advance <class_id>");
        return;
    }
    match oxide_server::advance_player_class(world, player, class_id) {
        Ok(msgs) => {
            for m in msgs {
                conn.send_line(&m);
            }
        }
        Err(e) => conn.send_line(&format!("Error: {}", e)),
    }
}

pub fn cmd_multi_class(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let player = match conn.entity() {
        Some(p) => p,
        None => return,
    };
    let class_id = args.trim();
    if class_id.is_empty() {
        conn.send_line("Usage: @multi_class <class_id>");
        return;
    }

    if !core::game_rules().progression.multiclass_enabled {
        conn.send_line("Multiclassing is disabled on this server.");
        return;
    }

    let templates = match oxide_server::get_templates() {
        Some(t) => t,
        None => {
            conn.send_line("Error: Template registry not loaded.");
            return;
        }
    };

    let class_template = match templates.get_class(class_id) {
        Some(c) => c,
        None => {
            conn.send_line(&format!("Error: Class '{}' not found.", class_id));
            return;
        }
    };

    if class_template.prestige {
        conn.send_line("Error: That is a prestige class. Use '@prestige' instead.");
        return;
    }

    let mut mc_info = match oxide_server::resolve_or_seed_multiclass(world, player) {
        Some(mc) => mc,
        None => {
            conn.send_line("Error: You do not have class information.");
            return;
        }
    };

    if mc_info.has_class(class_id) {
        conn.send_line(&format!(
            "Error: You already have the class '{}'. Use '@advance' to level it up.",
            class_id
        ));
        return;
    }

    if !class_template.allowed_races.is_empty() {
        let race = world
            .query_one::<&core::Race>(player)
            .ok()
            .and_then(|mut q| q.get().map(|r| r.0.clone()))
            .unwrap_or_default();
        if !class_template
            .allowed_races
            .iter()
            .any(|r| r.to_lowercase() == race.to_lowercase())
        {
            conn.send_line(&format!(
                "Error: Your race '{}' is not allowed for this class.",
                race
            ));
            return;
        }
    }

    if !class_template.allowed_alignments.is_empty() {
        let align = world
            .query_one::<&core::Alignment>(player)
            .ok()
            .and_then(|mut q| q.get().map(|a| a.0.clone()))
            .unwrap_or_default();
        if !class_template
            .allowed_alignments
            .iter()
            .any(|a| a.to_lowercase() == align.to_lowercase())
        {
            conn.send_line(&format!(
                "Error: Your alignment '{}' is not allowed for this class.",
                align
            ));
            return;
        }
    }

    match oxide_server::apply_class_progression(
        world,
        player,
        &mut mc_info,
        class_id,
        true,
        &templates,
    ) {
        Ok((next_level, hp_gain, practice_gain, class_name, unlocked_names)) => {
            conn.send_line(&format!(
                "You successfully multi-classed into {}!",
                class_name
            ));
            conn.send_line(&format!(
                "You are now level {} ({} level 1).",
                next_level, class_name
            ));
            conn.send_line(&format!(
                "You gained {} max HP and {} practice point(s).",
                hp_gain, practice_gain
            ));
            if !unlocked_names.is_empty() {
                conn.send_line(&format!(
                    "You have unlocked new abilities: {}! Visit a guildmaster to practice them.",
                    unlocked_names.join(", ")
                ));
            }
        }
        Err(msg) => {
            conn.send_line(&format!("Error: {msg}"));
        }
    }
}

pub fn cmd_prestige(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    _registry: &ConnectionRegistry,
) {
    let player = match conn.entity() {
        Some(p) => p,
        None => return,
    };
    let class_id = args.trim();
    if class_id.is_empty() {
        conn.send_line("Usage: @prestige <prestige_class_id>");
        return;
    }

    let templates = match oxide_server::get_templates() {
        Some(t) => t,
        None => {
            conn.send_line("Error: Template registry not loaded.");
            return;
        }
    };

    let class_template = match templates.get_class(class_id) {
        Some(c) => c,
        None => {
            conn.send_line(&format!("Error: Prestige Class '{}' not found.", class_id));
            return;
        }
    };

    if !class_template.prestige {
        conn.send_line("Error: That is not a prestige class. Use '@multi_class' instead.");
        return;
    }

    if let Some(ref gate) = class_template.prestige_gate {
        if let Err(gate_err) = core::satisfies_prestige_gate(world, player, gate, &templates) {
            conn.send_line(&format!(
                "Error: You do not satisfy requirements for prestige class '{}': {}",
                class_template.name, gate_err
            ));
            return;
        }
    }

    let mut mc_info = match oxide_server::resolve_or_seed_multiclass(world, player) {
        Some(mc) => mc,
        None => {
            conn.send_line("Error: You do not have class information.");
            return;
        }
    };

    if mc_info.has_class(class_id) {
        conn.send_line(&format!(
            "Error: You already have prestige class '{}'. Use '@advance' to level it up.",
            class_id
        ));
        return;
    }

    match oxide_server::apply_class_progression(
        world,
        player,
        &mut mc_info,
        class_id,
        true,
        &templates,
    ) {
        Ok((next_level, hp_gain, practice_gain, class_name, unlocked_names)) => {
            conn.send_line(&format!(
                "You successfully unlocked prestige class {}!",
                class_name
            ));
            conn.send_line(&format!(
                "You are now level {} ({} level 1).",
                next_level, class_name
            ));
            conn.send_line(&format!(
                "You gained {} max HP and {} practice point(s).",
                hp_gain, practice_gain
            ));
            if !unlocked_names.is_empty() {
                conn.send_line(&format!(
                    "You have unlocked new abilities: {}! Visit a guildmaster to practice them.",
                    unlocked_names.join(", ")
                ));
            }
        }
        Err(msg) => {
            conn.send_line(&format!("Error: {msg}"));
        }
    }
}

fn collect_affect_lines(world: &World, entity: core::Entity) -> (Vec<String>, Vec<String>) {
    let mut temp_lines: Vec<String> = Vec::new();
    if let Ok(mut q) = world.query_one::<&core::ActiveScriptEffects>(entity) {
        if let Some(active) = q.get() {
            for effect in &active.effects {
                if !effect.visible_in_affects {
                    continue;
                }
                let display = if let Some(ref custom) = effect.affects_display {
                    if effect.show_remaining_time && effect.remaining_secs > 0 {
                        format!("  {} ({}s remaining)", custom, effect.remaining_secs)
                    } else {
                        format!("  {}", custom)
                    }
                } else if effect.show_remaining_time && effect.remaining_secs > 0 {
                    format!(
                        "  [{}] {} ({}s remaining)",
                        effect.display_name, effect.description, effect.remaining_secs
                    )
                } else {
                    format!("  [{}] {}", effect.display_name, effect.description)
                };
                temp_lines.push(display);
            }
        }
    }

    if let Ok(mut q) = world.query_one::<&Vec<core::TemporaryEffect>>(entity) {
        if let Some(effects) = q.get() {
            for eff in effects {
                let desc = match &eff.effect {
                    core::EffectTemplate::Buff { stat, amount, .. } => {
                        format!("{:+} {}", amount, stat)
                    }
                    core::EffectTemplate::Debuff { stat, amount, .. } => {
                        format!("-{} {}", amount, stat)
                    }
                    core::EffectTemplate::Script { id } => format!("script:{id}"),
                    other => format!("{other:?}"),
                };
                if eff.remaining_secs > 0 {
                    temp_lines.push(format!(
                        "  [{}] {} ({}s remaining)",
                        eff.source, desc, eff.remaining_secs
                    ));
                } else {
                    temp_lines.push(format!("  [{}] {}", eff.source, desc));
                }
            }
        }
    }

    let mut perm_lines: Vec<String> = Vec::new();
    if let Ok(mut q) = world.query_one::<&Vec<core::ActiveEffect>>(entity) {
        if let Some(effects) = q.get() {
            for eff in effects {
                let detail = match (&eff.stat, eff.amount, &eff.aura_id) {
                    (Some(stat), Some(amount), _) => format!("{} ({:+})", stat, amount),
                    (Some(stat), None, _) => stat.clone(),
                    (None, _, Some(aura)) => format!("aura: {}", aura),
                    (None, Some(amount), None) => format!("{:+}", amount),
                    (None, None, None) => "active".to_string(),
                };
                perm_lines.push(format!("  [{}] {}", eff.source, detail));
            }
        }
    }

    let mut equipment_items = Vec::new();
    if let Ok(mut q) = world.query_one::<&core::Equipment>(entity) {
        if let Some(eq) = q.get() {
            for (_slot, item_entity) in &eq.slots {
                equipment_items.push(*item_entity);
            }
        }
    }

    for item_entity in equipment_items {
        if let Ok(mut q) = world.query_one::<&core::PermanentItemAffects>(item_entity) {
            if let Some(perm) = q.get() {
                let item_name =
                    core::get_short_desc(world, item_entity).unwrap_or_else(|| "Item".to_string());
                for affect in &perm.affects {
                    let display = if let Some(ref custom) = affect.affects_display {
                        format!("  [{item_name}] {custom}")
                    } else {
                        format!("  [{item_name}] {} ({:+})", affect.name, affect.amount)
                    };
                    perm_lines.push(display);
                }
            }
        }
    }

    (temp_lines, perm_lines)
}

pub fn cmd_affects(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    _args: &str,
    _registry: &ConnectionRegistry,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => {
            conn.send_line("You have no form.");
            return;
        }
    };

    let (temp_lines, perm_lines) = collect_affect_lines(world, entity);

    if temp_lines.is_empty() && perm_lines.is_empty() {
        conn.send_line("You are not affected by anything.");
        return;
    }

    conn.send_line("");
    conn.send_line("Active Spells & Temporary Effects:");
    if temp_lines.is_empty() {
        conn.send_line("  None");
    } else {
        for line in &temp_lines {
            conn.send_line(line);
        }
    }

    conn.send_line("");
    conn.send_line("Permanent Passives & Blessings:");
    if perm_lines.is_empty() {
        conn.send_line("  None");
    } else {
        for line in &perm_lines {
            conn.send_line(line);
        }
    }
    conn.send_line("");
}

#[cfg(test)]
mod tests {
    use super::super::test_helpers::*;
    use super::*;
    use oxide_core::Position;

    #[test]
    fn test_practice_success() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        let _trainer = world.spawn((
            Position::new(room_a),
            core::Trainer {
                trainer_types: vec!["combat".to_string()],
            },
        ));

        let mut skills = core::LearnedSkills::new();
        skills.set_rank("swords", 1);
        world
            .insert(player, (skills, core::PracticePoints(5), core::Level(1)))
            .unwrap();

        cmd_practice(&mut world, &mut conn, "practice", "swords", &registry);

        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("You practice 'swords' to rank 2")));

        let mut pts = world.query_one::<&core::PracticePoints>(player).unwrap();
        assert_eq!(pts.get().unwrap().0, 4);
    }

    #[test]
    fn test_practice_no_trainer() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        let mut skills = core::LearnedSkills::new();
        skills.set_rank("swords", 1);
        world
            .insert(player, (skills, core::PracticePoints(5), core::Level(1)))
            .unwrap();

        cmd_practice(&mut world, &mut conn, "practice", "swords", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("Seek out a trainer")));
    }

    #[test]
    fn test_practice_wrong_trainer() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        let _trainer = world.spawn((
            Position::new(room_a),
            core::Trainer {
                trainer_types: vec!["magic".to_string()],
            },
        ));

        let mut skills = core::LearnedSkills::new();
        skills.set_rank("swords", 1);
        world
            .insert(player, (skills, core::PracticePoints(5), core::Level(1)))
            .unwrap();

        cmd_practice(&mut world, &mut conn, "practice", "swords", &registry);

        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("You can't practice that here.")));
    }

    #[test]
    fn test_practice_not_known_skill() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        let _trainer = world.spawn((
            Position::new(room_a),
            core::Trainer {
                trainer_types: vec!["combat".to_string()],
            },
        ));

        world
            .insert(
                player,
                (
                    core::LearnedSkills::new(),
                    core::PracticePoints(5),
                    core::Level(1),
                ),
            )
            .unwrap();

        cmd_practice(&mut world, &mut conn, "practice", "swords", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You don't know the skill")));
    }

    #[test]
    fn test_practice_max_rank() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        let _trainer = world.spawn((
            Position::new(room_a),
            core::Trainer {
                trainer_types: vec!["combat".to_string()],
            },
        ));

        let mut skills = core::LearnedSkills::new();
        skills.set_rank("swords", 10); // max for level 1 (1*5+5 = 10)
        world
            .insert(player, (skills, core::PracticePoints(5), core::Level(1)))
            .unwrap();

        cmd_practice(&mut world, &mut conn, "practice", "swords", &registry);

        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("cannot practice 'swords' beyond rank 10")));
    }

    #[test]
    fn test_practice_no_points() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        let _trainer = world.spawn((
            Position::new(room_a),
            core::Trainer {
                trainer_types: vec!["combat".to_string()],
            },
        ));

        let mut skills = core::LearnedSkills::new();
        skills.set_rank("swords", 1);
        world
            .insert(player, (skills, core::PracticePoints(0), core::Level(1)))
            .unwrap();

        cmd_practice(&mut world, &mut conn, "practice", "swords", &registry);

        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("costs 1 point(s), but you only have 0")));
    }

    #[test]
    fn test_train_success() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        let _trainer = world.spawn((
            Position::new(room_a),
            core::Trainer {
                trainer_types: vec!["attributes".to_string()],
            },
        ));

        let attrs = core::Attributes {
            strength: 10,
            dexterity: 10,
            intelligence: 10,
            wisdom: 10,
            constitution: 10,
            charisma: 10,
        };
        world
            .insert(
                player,
                (attrs, core::PracticePoints(10), core::TrainPoints(5)),
            )
            .unwrap();

        cmd_train(&mut world, &mut conn, "train", "strength", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("You train Strength to 11")));

        let mut a = world.query_one::<&core::Attributes>(player).unwrap();
        assert_eq!(a.get().unwrap().strength, 11);
    }

    #[test]
    fn test_train_no_trainer() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        world
            .insert(
                player,
                (core::Attributes::default(), core::PracticePoints(10)),
            )
            .unwrap();

        cmd_train(&mut world, &mut conn, "train", "strength", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("Seek out a trainer")));
    }

    #[test]
    fn test_train_wrong_trainer() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        let _trainer = world.spawn((
            Position::new(room_a),
            core::Trainer {
                trainer_types: vec!["combat".to_string()],
            },
        ));

        world
            .insert(
                player,
                (core::Attributes::default(), core::PracticePoints(10)),
            )
            .unwrap();

        cmd_train(&mut world, &mut conn, "train", "strength", &registry);

        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("You can't train that here")));
    }

    #[test]
    fn test_train_already_max() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        let _trainer = world.spawn((
            Position::new(room_a),
            core::Trainer {
                trainer_types: vec!["attributes".to_string()],
            },
        ));

        let attrs = core::Attributes {
            strength: core::Attributes::MAX,
            ..Default::default()
        };
        world
            .insert(
                player,
                (attrs, core::PracticePoints(10), core::TrainPoints(5)),
            )
            .unwrap();

        cmd_train(&mut world, &mut conn, "train", "strength", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("already at the maximum")));
    }

    #[test]
    fn test_train_no_points() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        let _trainer = world.spawn((
            Position::new(room_a),
            core::Trainer {
                trainer_types: vec!["attributes".to_string()],
            },
        ));

        world
            .insert(
                player,
                (core::Attributes::default(), core::PracticePoints(0)),
            )
            .unwrap();

        cmd_train(&mut world, &mut conn, "train", "strength", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("costs")));
    }

    #[test]
    fn test_score_displays_stats() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, registry) = test_player(&mut world, room_a);

        world
            .insert(
                player,
                (
                    core::Level(5),
                    core::Experience(1200),
                    core::Health::new(50),
                    core::Attributes {
                        strength: 14,
                        dexterity: 12,
                        intelligence: 10,
                        wisdom: 8,
                        constitution: 14,
                        charisma: 10,
                    },
                    core::PracticePoints(3),
                    core::CombatStats {
                        base_attack_bonus: 3,
                        fort_save: 4,
                        ref_save: 1,
                        will_save: 0,
                    },
                ),
            )
            .unwrap();

        cmd_score(&mut world, &mut conn, "score", "", &registry);

        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("TestPlayer")));
        assert!(lines.iter().any(|l| l.contains("Level:      5")));
        assert!(lines.iter().any(|l| l.contains("1200")));
        assert!(lines.iter().any(|l| l.contains("50 / 50")));
        assert!(lines.iter().any(|l| l.contains("STR: 14 (+2)")));
        assert!(lines.iter().any(|l| l.contains("BAB:  +3")));
    }

    #[test]
    fn test_pray_command() {
        let _guard = init_test_templates();

        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        world
            .insert(
                player,
                (
                    core::Deity(Some("solaris".into())),
                    core::Health::new(100),
                    core::Stamina::new(100),
                ),
            )
            .unwrap();

        cmd_pray(&mut world, &mut conn, "pray", "", &conn_reg);

        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("You bow your head and pray to Solaris.")));

        cmd_pray(&mut world, &mut conn, "pray", "", &conn_reg);
        let lines2 = conn.take_lines();
        assert!(lines2
            .iter()
            .any(|l| l.contains("have been answered too recently")));
    }

    #[test]
    fn test_toggle_resurrect() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        world.insert(player, (core::Player::new(1),)).unwrap();

        cmd_toggle(&mut world, &mut conn, "toggle", "resurrect", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("ON")));

        cmd_toggle(&mut world, &mut conn, "toggle", "resurrect", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("OFF")));
    }

    #[test]
    fn test_reclaim_corpse() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        world
            .insert(
                player,
                (
                    core::PlayerState::Dead,
                    core::DbId(42),
                    core::Inventory::new(),
                    core::Equipment::new(),
                    core::Health::new(100),
                ),
            )
            .unwrap();

        let item = world.spawn((core::Item::new("sword"),));

        let _corpse = world.spawn((
            core::Corpse {
                owner: None,
                owner_db_id: Some(42),
                created_at: std::time::Instant::now(),
                decay_secs: 1800,
                lootable_by: core::LootRule::OwnerOnly,
                faction_id: None,
                death_xp_lost: 0,
            },
            Position::new(room_a),
            core::Name::new("corpse"),
            core::Inventory(vec![item]),
        ));

        cmd_reclaim(&mut world, &mut conn, "reclaim", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("reclaim your body and return to the land of the living")));
    }

    #[test]
    fn test_die_command() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        world
            .insert(
                player,
                (
                    core::Health {
                        current: 0,
                        max: 100,
                    },
                    core::PlayerState::Resting(core::RestState::Unconscious),
                ),
            )
            .unwrap();

        cmd_die(&mut world, &mut conn, "die", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("You choose to submit to death")));
    }

    #[test]
    fn test_revive_at_altar() {
        let (mut world, _void, room_a, _room_b) = test_world();

        world.insert(room_a, (core::RoomAllowRevive,)).unwrap();

        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        world
            .insert(
                player,
                (
                    core::PlayerState::Dead,
                    core::Health {
                        current: 0,
                        max: 100,
                    },
                ),
            )
            .unwrap();

        cmd_revive(&mut world, &mut conn, "revive", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("You pray at the altar and are restored to life")));
    }

    #[test]
    fn test_ghost_command_restrictions() {
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        world
            .insert(
                player,
                (
                    core::PlayerState::Dead,
                    core::Inventory::new(),
                    core::Equipment::new(),
                ),
            )
            .unwrap();

        cmd_sit(&mut world, &mut conn, "sit", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("You are a ghost! Ghosts do not sit down.")));

        cmd_rest(&mut world, &mut conn, "rest", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("You are a ghost! Ghosts do not rest.")));

        cmd_sleep(&mut world, &mut conn, "sleep", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("You are a ghost! Ghosts do not sleep.")));
    }

    #[test]
    fn test_phase5_train_pray_reclaim_and_multiclass_fixes() {
        let _guard = init_test_templates();
        oxide_server::update_templates(|reg| {
            reg.classes.insert(
                "phase5_commoner".to_string(),
                core::templates::ClassTemplate {
                    id: "phase5_commoner".to_string(),
                    name: "Commoner".to_string(),
                    description: "Zero mods".to_string(),
                    prestige: false,
                    prestige_gate: None,
                    hit_die: 6,
                    attribute_mods: core::templates::ClassAttributeMods::default(),
                    bab: "half".to_string(),
                    fort_save: "poor".to_string(),
                    ref_save: "poor".to_string(),
                    will_save: "poor".to_string(),
                    allowed_races: vec![],
                    allowed_alignments: vec![],
                    auto_skills: vec![],
                    params: std::collections::HashMap::new(),
                    skill_pool: vec![],
                    starting_skill_slots: 2,
                    starting_items: vec![],
                    starting_gold: core::templates::WalletAmount::default(),
                    deity_policy: core::templates::DeityPolicy::None,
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
                },
            );
            reg.classes.insert(
                "phase5_mage".to_string(),
                core::templates::ClassTemplate {
                    id: "phase5_mage".to_string(),
                    name: "Archmage".to_string(),
                    description: "Caster".to_string(),
                    prestige: false,
                    prestige_gate: None,
                    hit_die: 8,
                    attribute_mods: core::templates::ClassAttributeMods::default(),
                    bab: "half".to_string(),
                    fort_save: "poor".to_string(),
                    ref_save: "poor".to_string(),
                    will_save: "good".to_string(),
                    allowed_races: vec![],
                    allowed_alignments: vec![],
                    auto_skills: vec!["spell_fireball".to_string()],
                    params: std::collections::HashMap::new(),
                    skill_pool: vec![],
                    starting_skill_slots: 2,
                    starting_items: vec![],
                    starting_gold: core::templates::WalletAmount::default(),
                    deity_policy: core::templates::DeityPolicy::Any,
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
                },
            );
        })
        .unwrap();

        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);
        let trainer = world.spawn((
            core::Position::new(room_a),
            core::Name::new("Master Trainer"),
            core::Trainer::new(vec!["attributes".to_string()]),
        ));
        let _ = trainer;

        // 1. In legacy single-pool mode, train with all-zero class mods costs 5 (not 3), and CON recalc increases max HP
        oxide_server::update_templates(|reg| {
            reg.rules.progression.separate_train_pool = false;
        })
        .unwrap();
        world
            .insert(
                player,
                (
                    core::Class("phase5_commoner".to_string()),
                    core::Level(4),
                    core::Attributes {
                        constitution: 11,
                        ..core::Attributes::default()
                    },
                    core::Health::new(40),
                    core::Mana::new(20),
                    core::Stamina::new(20),
                    core::PracticePoints(10),
                ),
            )
            .unwrap();
        cmd_train(&mut world, &mut conn, "train", "con", &conn_reg);
        let _ = conn.take_lines();
        oxide_server::update_templates(|reg| {
            reg.rules = core::GameRules::default();
        })
        .unwrap();
        assert_eq!(
            world
                .query_one::<&core::PracticePoints>(player)
                .unwrap()
                .get()
                .unwrap()
                .0,
            5 // 10 - 5 (not 3!)
        );
        assert_eq!(
            world
                .query_one::<&core::Health>(player)
                .unwrap()
                .get()
                .unwrap()
                .max,
            44 // +1 CON mod * level 4 = +4 max HP
        );

        // 2. cmd_pray rejects ineligible DeityPolicy::None and Sleeping state
        world
            .insert(player, (core::Deity(Some("solaris".to_string())),))
            .unwrap();
        cmd_pray(&mut world, &mut conn, "pray", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("not eligible")));

        world
            .insert(
                player,
                (core::PlayerState::Resting(core::RestState::Sleeping),),
            )
            .unwrap();
        cmd_pray(&mut world, &mut conn, "pray", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("asleep")));

        // 3. cmd_multi_class without MultiClassInfo seeds level 4 -> advances to level 5 (not 1),
        // grants PracticePoints, auto_skills, and missing pools
        let _ = world.remove_one::<core::Mana>(player);
        world
            .insert(
                player,
                (core::PlayerState::default(), core::Experience(1_000_000)),
            )
            .unwrap();
        cmd_multi_class(
            &mut world,
            &mut conn,
            "multi_class",
            "phase5_mage",
            &conn_reg,
        );
        let _ = conn.take_lines();
        assert_eq!(
            world
                .query_one::<&core::Level>(player)
                .unwrap()
                .get()
                .unwrap()
                .0,
            5
        );
        assert!(
            world
                .query_one::<&core::PracticePoints>(player)
                .unwrap()
                .get()
                .unwrap()
                .0
                > 5
        );
        assert!(
            world
                .query_one::<&core::LearnedSkills>(player)
                .unwrap()
                .get()
                .unwrap()
                .rank("spell_fireball")
                >= 1
        );
        assert!(world
            .query_one::<&core::Mana>(player)
            .is_ok_and(|mut q| q.get().is_some()));

        // 4. cmd_reclaim merges inventory and spills conflicting eq slots to inventory
        let kept_inv = world.spawn((core::Item::new("kept"),));
        let corpse_inv_item = world.spawn((core::Item::new("corpse_item"),));
        let new_helm = world.spawn((core::Item::new("new_helm"),));
        let old_helm = world.spawn((core::Item::new("old_helm"),));
        let mut live_eq = core::Equipment::new();
        live_eq.equip(core::EquipmentSlot::Head, new_helm);
        let mut corpse_eq = core::Equipment::new();
        corpse_eq.equip(core::EquipmentSlot::Head, old_helm);

        world
            .insert(
                player,
                (
                    core::PlayerState::Dead,
                    core::DbId(77),
                    core::Inventory(vec![kept_inv]),
                    live_eq,
                ),
            )
            .unwrap();
        let _corpse = world.spawn((
            core::Corpse {
                owner: None,
                owner_db_id: Some(77),
                created_at: std::time::Instant::now(),
                decay_secs: 1800,
                lootable_by: core::LootRule::OwnerOnly,
                faction_id: None,
                death_xp_lost: 0,
            },
            Position::new(room_a),
            core::Name::new("corpse"),
            core::Inventory(vec![corpse_inv_item]),
            corpse_eq,
        ));
        cmd_reclaim(&mut world, &mut conn, "reclaim", "", &conn_reg);
        let _ = conn.take_lines();
        let inv_items = world
            .query_one::<&core::Inventory>(player)
            .unwrap()
            .get()
            .unwrap()
            .0
            .clone();
        assert!(inv_items.contains(&kept_inv));
        assert!(inv_items.contains(&corpse_inv_item));
        assert!(inv_items.contains(&old_helm));
        assert_eq!(
            world
                .query_one::<&core::Equipment>(player)
                .unwrap()
                .get()
                .unwrap()
                .equipped(&core::EquipmentSlot::Head),
            Some(&new_helm)
        );
    }

    #[test]
    fn test_phase6_affects_stand_casting_and_quest_polish() {
        let _guard = init_test_templates();
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        // Empty affects message
        cmd_affects(&mut world, &mut conn, "affects", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("You are not affected by anything.")));

        // TemporaryEffect + ActiveEffect appear in cmd_affects
        let temps = vec![core::TemporaryEffect {
            effect: core::EffectTemplate::Buff {
                stat: "strength".into(),
                amount: 4,
                duration: 30,
            },
            remaining_secs: 25,
            source: "Giant Strength".into(),
        }];
        let actives = vec![core::ActiveEffect {
            source: "Elven Keenness".into(),
            stat: Some("dexterity".into()),
            amount: Some(2),
            aura_id: None,
            radius: None,
        }];
        world.insert(player, (temps, actives)).unwrap();
        cmd_affects(&mut world, &mut conn, "affects", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("Giant Strength")
            && l.contains("+4 strength")
            && l.contains("25s")));
        assert!(lines
            .iter()
            .any(|l| l.contains("Elven Keenness") && l.contains("dexterity (+2)")));

        // cmd_stand while casting reports failure message, not standing up
        world
            .insert(player, (core::PlayerState::Casting { remaining_ms: 2000 },))
            .unwrap();
        cmd_stand(&mut world, &mut conn, "stand", "", &conn_reg);
        let lines = conn.take_lines();
        assert!(lines
            .iter()
            .any(|l| l.contains("You are too busy casting to stand up.")));

        // cmd_quest case-insensitive subcommand + Explore room name resolution
        let mut reg = oxide_server::get_templates().unwrap().as_ref().clone();
        let area: core::templates::AreaTemplate = toml::from_str(
            r#"
id = "crypt"
name = "Crypt"
description = "Dark crypt"
[rooms.hall]
name = "Hall of Echoes"
description = "Echoes."
"#,
        )
        .unwrap();
        reg.areas.insert("crypt".into(), area);
        reg.quests.insert(
            "explore_crypt".into(),
            core::templates::QuestDef {
                id: "explore_crypt".into(),
                name: "Explore Crypt".into(),
                description: "Find the hall.".into(),
                level_requirement: 1,
                repeatable: false,
                auto_complete: false,
                giver_npc: None,
                turn_in_npc: None,
                prerequisites: vec![],
                objectives: vec![core::templates::QuestObjective::Explore {
                    room: "crypt:hall".into(),
                }],
                rewards: core::templates::QuestRewards {
                    xp: 0,
                    gold: 0,
                    items: vec![],
                    faction: vec![],
                },
                scripts: None,
                params: std::collections::HashMap::new(),
            },
        );
        oxide_server::init_templates_for_test(reg.clone());

        world.insert(player, (core::QuestLog::new(),)).unwrap();
        core::accept_quest(&mut world, player, "explore_crypt", &reg).unwrap();
        cmd_quest(
            &mut world,
            &mut conn,
            "quest",
            "SHOW explore_crypt",
            &conn_reg,
        );
        let lines = conn.take_lines();
        assert!(lines.iter().any(|l| l.contains("Hall of Echoes")));
    }

    #[test]
    fn test_score_overhaul_displays_complete_sheet() {
        let _guard = init_test_templates();
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        // Register a weighted item template to verify carry weight display.
        let mut reg = oxide_server::get_templates().unwrap().as_ref().clone();
        let iron_bar: core::templates::ItemTemplate = toml::from_str(
            r#"
id = "iron_bar"
name = "iron bar"
item_type = "misc"
description = "A heavy iron bar."
weight = 4.5
value = 10
"#,
        )
        .unwrap();
        reg.items.insert("iron_bar".into(), iron_bar);
        oxide_server::init_templates_for_test(reg);

        let bar = world.spawn((core::Item::new("iron_bar"), core::Name::new("iron bar")));
        let mut mc = core::MultiClassInfo::new();
        mc.add_class("ranger".to_string(), 5, true);

        world
            .insert(
                player,
                (
                    core::Name::new("Aldric"),
                    core::Gender::male(),
                    mc,
                    core::Level(5),
                    core::Deity(Some("solaris_prime".to_string())),
                    core::Wallet {
                        platinum: 1,
                        gold: 25,
                        silver: 4,
                        copper: 9,
                    },
                    core::BankAccount::new(150),
                    core::Attributes::new(14, 12, 16, 10, 8, 11),
                    core::Description("A weathered ranger in a forest cloak.".to_string()),
                    core::Inventory(vec![bar]),
                    vec![core::TemporaryEffect {
                        effect: core::EffectTemplate::Buff {
                            stat: "strength".into(),
                            amount: 2,
                            duration: 30,
                        },
                        remaining_secs: 30,
                        source: "Bull's Strength".into(),
                    }],
                ),
            )
            .unwrap();

        cmd_score(&mut world, &mut conn, "score", "", &conn_reg);
        let lines = conn.take_lines();
        let joined = lines.join("\n");

        // Wide two-column structure & band pairing
        assert!(
            joined.contains(" | "),
            "expected two-column divider:\n{joined}"
        );
        let attr_line = lines
            .iter()
            .find(|l| l.contains("Attributes"))
            .expect("missing Attributes header");
        assert!(
            attr_line.contains("Vitals & Status"),
            "Attributes (left) should pair with Vitals & Status (right): {attr_line}"
        );
        let combat_line = lines
            .iter()
            .find(|l| l.contains("Combat & Defenses"))
            .expect("missing Combat & Defenses header");
        assert!(
            combat_line.contains("Wealth & Inventory"),
            "Combat & Defenses (left) should pair with Wealth & Inventory (right): {combat_line}"
        );

        // Single-class omits redundant level; gender omits pronouns; affects omits hint.
        assert!(
            joined.contains("Class:      Ranger"),
            "single class:\n{joined}"
        );
        assert!(
            !joined.contains("Ranger (Lv 5)"),
            "single class should not include redundant level:\n{joined}"
        );
        assert!(joined.contains("Gender:     Male"), "gender:\n{joined}");
        assert!(
            !joined.contains("he/him/his"),
            "gender must not display pronouns:\n{joined}"
        );
        assert!(
            joined.contains("Affects:  1 active"),
            "expected compact affects count:\n{joined}"
        );
        assert!(
            !joined.contains("('affects')"),
            "should not include affects command hint:\n{joined}"
        );

        assert!(
            joined.contains("Solaris Prime"),
            "expected title-cased deity:\n{joined}"
        );
        assert!(
            joined.contains("1p 25g 4s 9c"),
            "expected wallet:\n{joined}"
        );
        assert!(
            joined.contains("150 gold"),
            "expected bank balance:\n{joined}"
        );
        assert!(
            joined.contains("Weight:   4.5 lbs"),
            "expected carry weight:\n{joined}"
        );
        assert!(
            joined.contains("A weathered ranger in a forest cloak."),
            "expected character description:\n{joined}"
        );
        assert!(
            joined.contains("STR: 16 (+3) [14]"),
            "expected modified STR with base:\n{joined}"
        );
    }

    #[test]
    fn test_score_multiclass_and_narrow_fallback() {
        let _guard = init_test_templates();
        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);

        let mut mc = core::MultiClassInfo::new();
        mc.add_class("fighter".to_string(), 5, true);
        mc.add_class("rogue".to_string(), 3, false);

        world
            .insert(
                player,
                (
                    core::Name::new("Vex"),
                    core::Gender::female(),
                    mc,
                    core::Level(8),
                    core::Attributes::new(14, 16, 12, 10, 10, 12),
                ),
            )
            .unwrap();

        // Wide layout stacks multiclass entries with explicit (Lv N) labels.
        cmd_score(&mut world, &mut conn, "score", "", &conn_reg);
        let wide = conn.take_lines().join("\n");
        assert!(
            wide.contains("Class:      Fighter (Lv 5)"),
            "expected stacked Fighter:\n{wide}"
        );
        assert!(
            wide.contains("Rogue (Lv 3)"),
            "expected stacked Rogue:\n{wide}"
        );
        assert!(
            wide.contains("Gender:     Female"),
            "expected Gender without pronouns:\n{wide}"
        );
        assert!(
            !wide.contains("she/her"),
            "must not display pronouns:\n{wide}"
        );

        // Narrow screen_width (60) uses single-column priority order without center | divider.
        conn.set_screen_width(60);
        cmd_score(&mut world, &mut conn, "score", "", &conn_reg);
        let narrow_lines = conn.take_lines();
        let narrow = narrow_lines.join("\n");
        assert!(
            !narrow.contains(" | "),
            "narrow layout should not use two-column divider:\n{narrow}"
        );

        let section_pos = |label: &str| {
            narrow_lines
                .iter()
                .position(|l| l.contains(label) && !l.contains("==="))
                .unwrap_or_else(|| panic!("missing section '{label}' in:\n{narrow}"))
        };
        assert!(section_pos("Vitals") < section_pos("Progression"));
        assert!(section_pos("Progression") < section_pos("Wealth & Inventory"));
        assert!(section_pos("Wealth & Inventory") < section_pos("Combat & Defenses"));
        assert!(section_pos("Combat & Defenses") < section_pos("Attributes"));
        assert!(section_pos("Attributes") < section_pos("Character"));
    }

    #[test]
    fn test_rom_skills_spells_practice_and_gain() {
        use oxide_core::templates::{SkillGroupDef, SkillGroupEntry, SkillGroupKind};
        let _guard = init_test_templates();
        oxide_server::update_templates(|reg| {
            let mut mm = core::SkillDef::new(
                "magic_missile",
                "Magic Missile",
                "Bolt.",
                core::SkillType::Magic,
            );
            mm.is_spell = true;
            mm.cost = core::ResourceCost::Mana(10);
            mm.max_rank = 100;
            reg.skills.insert("magic_missile".into(), mm);

            let mut fb =
                core::SkillDef::new("fireball", "Fireball", "Boom.", core::SkillType::Magic);
            fb.is_spell = true;
            fb.cost = core::ResourceCost::Mana(25);
            fb.max_rank = 100;
            reg.skills.insert("fireball".into(), fb);

            let mut basics = SkillGroupDef::new("basics", "Basics", SkillGroupKind::SkillGroup);
            basics.entries.push(SkillGroupEntry {
                skill_id: "recall".into(),
                level: 1,
                class_levels: std::collections::HashMap::new(),
                starting_rank: 50,
            });
            reg.skill_groups.insert("basics".into(), basics);

            let mut combat = SkillGroupDef::new("combat", "Combat", SkillGroupKind::SpellSchool);
            combat.class_costs.insert("rom_mage".into(), 2);
            combat.entries.push(SkillGroupEntry {
                skill_id: "magic_missile".into(),
                level: 1,
                class_levels: std::collections::HashMap::new(),
                starting_rank: 1,
            });
            combat.entries.push(SkillGroupEntry {
                skill_id: "fireball".into(),
                level: 22,
                class_levels: std::collections::HashMap::new(),
                starting_rank: 1,
            });
            reg.skill_groups.insert("combat".into(), combat);

            reg.classes.insert(
                "rom_mage".into(),
                core::templates::ClassTemplate {
                    id: "rom_mage".into(),
                    name: "ROM Mage".into(),
                    description: "".into(),
                    prestige: false,
                    prestige_gate: None,
                    hit_die: 6,
                    attribute_mods: core::templates::ClassAttributeMods::default(),
                    bab: "poor".into(),
                    fort_save: "poor".into(),
                    ref_save: "poor".into(),
                    will_save: "good".into(),
                    allowed_races: vec![],
                    allowed_alignments: vec![],
                    auto_skills: vec![],
                    params: std::collections::HashMap::new(),
                    skill_pool: vec![],
                    starting_skill_slots: 0,
                    starting_items: vec![],
                    starting_gold: core::templates::WalletAmount::default(),
                    deity_policy: core::templates::DeityPolicy::None,
                    base_groups: vec!["basics".into()],
                    default_groups: vec!["combat".into()],
                    allowed_groups: vec!["combat".into()],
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
                },
            );
        })
        .unwrap();

        let (mut world, _void, room_a, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);
        let _trainer = world.spawn((
            Position::new(room_a),
            core::Trainer {
                trainer_types: vec![],
            },
        ));

        let mut lg = core::LearnedGroups::new();
        lg.add_group("basics");
        let mut ls = core::LearnedSkills::new();
        ls.set_rank("recall", 50);
        world
            .insert(
                player,
                (
                    core::Class("rom_mage".into()),
                    core::Level(1),
                    core::Attributes::new(10, 10, 18, 14, 12, 10),
                    core::PracticePoints(10),
                    core::TrainPoints(10),
                    lg,
                    ls,
                ),
            )
            .unwrap();

        // Gain `combat` group for 2 practice points -> immediately unlocks magic_missile at L1
        cmd_gain(&mut world, &mut conn, "gain", "list", &conn_reg);
        let list_lines = conn.take_lines();
        assert!(list_lines.iter().any(|l| l.contains("Combat")));

        cmd_gain(&mut world, &mut conn, "gain", "combat", &conn_reg);
        let gain_lines = conn.take_lines();
        assert!(gain_lines.iter().any(|l| l.contains("Magic Missile")));

        // Verify strict separation in `skills` vs `spells`
        cmd_skills(&mut world, &mut conn, "skills", "", &conn_reg);
        let sk_lines = conn.take_lines();
        assert!(sk_lines
            .iter()
            .any(|l| l.contains("Recall") && l.contains("50%")));
        assert!(!sk_lines.iter().any(|l| l.contains("Magic Missile")));

        cmd_spells(&mut world, &mut conn, "spells", "", &conn_reg);
        let sp_lines = conn.take_lines();
        assert!(sp_lines
            .iter()
            .any(|l| l.contains("Magic Missile") && l.contains("10 mana")));
        assert!(sp_lines
            .iter()
            .any(|l| l.contains("Fireball") && l.contains("n/a")));
        assert!(!sp_lines.iter().any(|l| l.contains("Recall")));

        // Practice caps at 75% in ROM mode with INT-scaled gains
        for _ in 0..5 {
            cmd_practice(
                &mut world,
                &mut conn,
                "practice",
                "magic_missile",
                &conn_reg,
            );
        }
        let rank = world
            .query_one::<&core::LearnedSkills>(player)
            .unwrap()
            .get()
            .unwrap()
            .rank("magic_missile");
        assert_eq!(rank, 75);
        let _ = conn.take_lines();
        cmd_practice(
            &mut world,
            &mut conn,
            "practice",
            "magic_missile",
            &conn_reg,
        );
        let capped_lines = conn.take_lines();
        assert!(capped_lines
            .iter()
            .any(|l| l.contains("improve it further through use")));
    }

    #[test]
    fn test_phase1_game_rules_in_commands() {
        let _guard = init_test_templates();
        oxide_server::update_templates(|reg| {
            reg.rules.progression.separate_train_pool = false;
            reg.rules.progression.attribute_max = 15;
            reg.rules.progression.train_non_prime_cost = 7;
            reg.rules.progression.multiclass_enabled = false;
            reg.rules.skills.practice_cap = 50;
            reg.skills.insert(
                "magic_missile".into(),
                core::SkillDef::new(
                    "magic_missile",
                    "Magic Missile",
                    "Bolt.",
                    core::SkillType::Magic,
                ),
            );
            reg.classes.insert(
                "mage".into(),
                oxide_core::templates::ClassTemplate {
                    id: "mage".into(),
                    name: "Mage".into(),
                    description: "Caster.".into(),
                    hit_die: 6,
                    attribute_mods: oxide_core::templates::ClassAttributeMods {
                        intelligence: 2,
                        ..Default::default()
                    },
                    bab: "poor".into(),
                    fort_save: "poor".into(),
                    ref_save: "poor".into(),
                    will_save: "good".into(),
                    allowed_races: vec![],
                    allowed_alignments: vec![],
                    auto_skills: vec![],
                    skill_pool: vec![],
                    starting_skill_slots: 0,
                    starting_items: vec![],
                    starting_gold: oxide_core::templates::WalletAmount::default(),
                    deity_policy: oxide_core::templates::DeityPolicy::Any,
                    params: std::collections::HashMap::new(),
                    prestige: false,
                    prestige_gate: None,
                    base_groups: vec![],
                    default_groups: vec!["combat".into()],
                    allowed_groups: vec!["combat".into()],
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
                },
            );
        })
        .unwrap();

        let (mut world, _void, room, _room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room);
        let _trainer = world.spawn((
            core::Position::new(room),
            core::Trainer {
                trainer_types: vec!["attributes".into(), "magic".into()],
            },
        ));
        let mut skills = core::LearnedSkills::new();
        skills.set_rank("magic_missile", 40);
        let mut lg = core::LearnedGroups::new();
        lg.add_group("combat");
        world
            .insert(
                player,
                (
                    core::Class("mage".into()),
                    core::Level(5),
                    core::Attributes::new(10, 10, 14, 10, 10, 10),
                    core::Health::new(100),
                    core::Mana::new(50),
                    core::Stamina::new(50),
                    core::PracticePoints(10),
                    lg,
                    skills,
                ),
            )
            .unwrap();

        // Custom train_non_prime_cost (7) and attribute_max (15)
        cmd_train(&mut world, &mut conn, "train", "str", &conn_reg);
        let train_lines = conn.take_lines();
        assert!(train_lines.iter().any(|l| l.contains("Strength")));
        let pts = world
            .query_one::<&core::PracticePoints>(player)
            .unwrap()
            .get()
            .unwrap()
            .0;
        assert_eq!(pts, 3);

        cmd_train(&mut world, &mut conn, "train", "int", &conn_reg);
        let _ = conn.take_lines();
        cmd_train(&mut world, &mut conn, "train", "int", &conn_reg);
        let cap_lines = conn.take_lines();
        assert!(cap_lines.iter().any(|l| l.contains("maximum of 15")));

        // Custom rom_practice_cap (50%)
        world.insert(player, (core::PracticePoints(1),)).unwrap();
        cmd_practice(
            &mut world,
            &mut conn,
            "practice",
            "magic_missile",
            &conn_reg,
        );
        let _ = conn.take_lines();
        let rank = world
            .query_one::<&core::LearnedSkills>(player)
            .unwrap()
            .get()
            .unwrap()
            .rank("magic_missile");
        assert_eq!(rank, 50);

        // multiclass_enabled = false
        cmd_multi_class(&mut world, &mut conn, "@multi_class", "mage", &conn_reg);
        let mc_lines = conn.take_lines();
        assert!(mc_lines
            .iter()
            .any(|l| l.contains("Multiclassing is disabled")));

        // Restore default rules for subsequent tests
        oxide_server::update_templates(|reg| {
            reg.rules = core::GameRules::default();
        })
        .unwrap();
    }

    #[test]
    fn test_phase2_train_pools_gain_convert_corpse_reclaim_and_revive() {
        let _guard = init_test_templates();
        oxide_server::update_templates(|reg| {
            reg.classes.insert(
                "mage".into(),
                oxide_core::templates::ClassTemplate {
                    id: "mage".into(),
                    name: "Mage".into(),
                    description: "Caster.".into(),
                    hit_die: 6,
                    attribute_mods: oxide_core::templates::ClassAttributeMods::default(),
                    bab: "poor".into(),
                    fort_save: "poor".into(),
                    ref_save: "poor".into(),
                    will_save: "good".into(),
                    allowed_races: vec![],
                    allowed_alignments: vec![],
                    auto_skills: vec![],
                    skill_pool: vec![],
                    starting_skill_slots: 0,
                    starting_items: vec![],
                    starting_gold: oxide_core::templates::WalletAmount::default(),
                    deity_policy: oxide_core::templates::DeityPolicy::Any,
                    params: std::collections::HashMap::new(),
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
                },
            );
        })
        .unwrap();
        let (mut world, _void, room_a, room_b) = test_world();
        let (player, mut conn, conn_reg) = test_player(&mut world, room_a);
        let _trainer = world.spawn((
            core::Position::new(room_a),
            core::Trainer {
                trainer_types: vec!["attributes".into()],
            },
        ));
        world
            .insert(
                player,
                (
                    core::Class("mage".into()),
                    core::Level(5),
                    core::Attributes::new(10, 10, 12, 10, 10, 10),
                    core::Health::new(100),
                    core::Mana::new(50),
                    core::Stamina::new(50),
                    core::Experience(1000),
                    core::PracticePoints(10),
                    core::TrainPoints(3),
                    core::Equipment::new(),
                    core::Inventory::new(),
                ),
            )
            .unwrap();

        // train hp/mana/stamina
        cmd_train(&mut world, &mut conn, "train", "hp", &conn_reg);
        cmd_train(&mut world, &mut conn, "train", "mana", &conn_reg);
        cmd_train(&mut world, &mut conn, "train", "stamina", &conn_reg);
        assert_eq!(
            world
                .query_one::<&core::Health>(player)
                .unwrap()
                .get()
                .unwrap()
                .max,
            110
        );
        assert_eq!(
            world
                .query_one::<&core::Mana>(player)
                .unwrap()
                .get()
                .unwrap()
                .max,
            60
        );
        assert_eq!(
            world
                .query_one::<&core::Stamina>(player)
                .unwrap()
                .get()
                .unwrap()
                .max,
            60
        );
        assert_eq!(
            world
                .query_one::<&core::TrainPoints>(player)
                .unwrap()
                .get()
                .unwrap()
                .0,
            0
        );

        // gain convert (10 practices -> 1 train) & revert (1 train -> 10 practices)
        cmd_gain(&mut world, &mut conn, "gain", "convert", &conn_reg);
        assert_eq!(
            world
                .query_one::<&core::TrainPoints>(player)
                .unwrap()
                .get()
                .unwrap()
                .0,
            1
        );
        assert_eq!(
            world
                .query_one::<&core::PracticePoints>(player)
                .unwrap()
                .get()
                .unwrap()
                .0,
            0
        );
        cmd_gain(&mut world, &mut conn, "gain", "revert", &conn_reg);
        assert_eq!(
            world
                .query_one::<&core::PracticePoints>(player)
                .unwrap()
                .get()
                .unwrap()
                .0,
            10
        );

        // Corpse compass + adjacent-room reclaim + XP refund + spirit grace
        world.insert(player, (core::PlayerState::Dead,)).unwrap();
        let _corpse = world.spawn((
            core::Position::new(room_b),
            core::Name::new("Corpse of Tester"),
            core::Corpse {
                owner: Some(player),
                owner_db_id: None,
                created_at: std::time::Instant::now(),
                decay_secs: 600,
                lootable_by: core::LootRule::OwnerOnly,
                faction_id: None,
                death_xp_lost: 400,
            },
            core::Inventory::new(),
            core::Equipment::new(),
        ));
        let _ = conn.take_lines();
        cmd_corpse(&mut world, &mut conn, "corpse", "", &conn_reg);
        let corpse_lines = conn.take_lines();
        assert!(
            corpse_lines
                .iter()
                .any(|l| l.contains("east") && l.contains("1 room away")),
            "expected spirit compass, got: {corpse_lines:?}"
        );
        cmd_reclaim(&mut world, &mut conn, "reclaim", "", &conn_reg);
        assert_eq!(
            world
                .query_one::<&core::Experience>(player)
                .unwrap()
                .get()
                .unwrap()
                .0,
            1200
        );
        assert!(core::has_reclaim_grace(&world, player));

        // Temple revive applies resurrection sickness
        world.insert(player, (core::PlayerState::Dead,)).unwrap();
        world.insert(room_a, (core::RoomAllowRevive,)).unwrap();
        cmd_revive(&mut world, &mut conn, "revive", "", &conn_reg);
        assert!(core::resurrection_sickness_penalty(&world, player) > 0.0);
    }
}
