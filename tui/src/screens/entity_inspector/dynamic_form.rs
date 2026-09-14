use toml::Table as TomlTable;
use toml::Value;

use crate::components::table::{Badge, BadgeKind, RowBadges};
use crate::components::Table;

/// Flattens an entity's TOML value into Table rows with badges.
pub fn populate_dynamic_table(
    table: &mut Table,
    category: &str,
    toml_val: &Value,
    all_known_fields: bool,
) {
    let mut rows: Vec<FlattenedRow> = Vec::new();

    if let Value::Table(map) = toml_val {
        flatten_table_recursive(&mut rows, "", map);
    }

    if all_known_fields {
        inject_missing_fields(&mut rows, category);
    }

    // Sort rows intuitively: id, name, description first, then scalars, objects, arrays, script, params
    rows.sort_by_key(|r| sort_priority(&r.field));

    // Convert flattened rows to Table rows and badges
    for row in rows {
        let row_idx = table.rows.len();
        let display_field = if row.is_array_item {
            format!("  {}", row.field)
        } else {
            row.field.clone()
        };
        table.add_row(vec![display_field, row.value]);

        if !row.badges.is_empty() {
            table.set_row_badges(
                row_idx,
                RowBadges {
                    col: 1,
                    gap: 2,
                    badges: row.badges,
                },
            );
        }
    }
}

#[derive(Debug, Clone)]
struct FlattenedRow {
    field: String,
    value: String,
    is_array_item: bool,
    badges: Vec<Badge>,
}

pub fn is_script_field_name(field: &str) -> bool {
    let clean = field.trim();
    clean == "script"
        || clean.ends_with(".script")
        || clean.ends_with(".effect_script")
        || clean.ends_with("_script")
        || clean.ends_with(".on_accept")
        || clean.ends_with(".on_update")
        || clean.ends_with(".on_complete")
        || clean.ends_with(".script_predicate")
}

pub fn is_script_field(field: &str, value: &str) -> bool {
    is_script_field_name(field) || value.ends_with(".rhai")
}

fn flatten_table_recursive(rows: &mut Vec<FlattenedRow>, prefix: &str, map: &TomlTable) {
    for (key, val) in map {
        let field_path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };

        match val {
            Value::String(s) => {
                let mut badges = Vec::new();
                if is_script_field(&field_path, s) {
                    badges.push(Badge {
                        text: "Open Script",
                        kind: BadgeKind::OpenScript,
                    });
                }
                rows.push(FlattenedRow {
                    field: field_path,
                    value: s.clone(),
                    is_array_item: false,
                    badges,
                });
            }
            Value::Integer(i) => {
                rows.push(FlattenedRow {
                    field: field_path,
                    value: i.to_string(),
                    is_array_item: false,
                    badges: Vec::new(),
                });
            }
            Value::Float(f) => {
                rows.push(FlattenedRow {
                    field: field_path,
                    value: f.to_string(),
                    is_array_item: false,
                    badges: Vec::new(),
                });
            }
            Value::Boolean(b) => {
                rows.push(FlattenedRow {
                    field: field_path,
                    value: b.to_string(),
                    is_array_item: false,
                    badges: Vec::new(),
                });
            }
            Value::Datetime(d) => {
                rows.push(FlattenedRow {
                    field: field_path,
                    value: d.to_string(),
                    is_array_item: false,
                    badges: Vec::new(),
                });
            }
            Value::Array(arr) => {
                // Add array header with [+] add badge
                rows.push(FlattenedRow {
                    field: field_path.clone(),
                    value: if arr.is_empty() {
                        "(array, 0 items)".to_string()
                    } else {
                        format!("(array, {} items)", arr.len())
                    },
                    is_array_item: false,
                    badges: vec![Badge {
                        text: "+",
                        kind: BadgeKind::AddEntry,
                    }],
                });

                let total = arr.len();
                for (i, elem) in arr.iter().enumerate() {
                    let mut item_badges = Vec::new();
                    if i > 0 {
                        item_badges.push(Badge {
                            text: "▲",
                            kind: BadgeKind::MoveUp,
                        });
                    }
                    if i + 1 < total {
                        item_badges.push(Badge {
                            text: "▼",
                            kind: BadgeKind::MoveDown,
                        });
                    }
                    item_badges.push(Badge {
                        text: "✕",
                        kind: BadgeKind::Remove,
                    });

                    match elem {
                        Value::String(s) => {
                            if is_script_field(&format!("{field_path}[{i}]"), s) {
                                item_badges.insert(
                                    0,
                                    Badge {
                                        text: "Open Script",
                                        kind: BadgeKind::OpenScript,
                                    },
                                );
                            }
                            rows.push(FlattenedRow {
                                field: format!("{field_path}[{i}]"),
                                value: s.clone(),
                                is_array_item: true,
                                badges: item_badges,
                            });
                        }
                        Value::Integer(v) => {
                            rows.push(FlattenedRow {
                                field: format!("{field_path}[{i}]"),
                                value: v.to_string(),
                                is_array_item: true,
                                badges: item_badges,
                            });
                        }
                        Value::Float(v) => {
                            rows.push(FlattenedRow {
                                field: format!("{field_path}[{i}]"),
                                value: v.to_string(),
                                is_array_item: true,
                                badges: item_badges,
                            });
                        }
                        Value::Boolean(v) => {
                            rows.push(FlattenedRow {
                                field: format!("{field_path}[{i}]"),
                                value: v.to_string(),
                                is_array_item: true,
                                badges: item_badges,
                            });
                        }
                        Value::Table(sub) => {
                            let mut first = true;
                            for (sub_k, sub_v) in sub {
                                let sub_field = format!("{field_path}[{i}].{sub_k}");
                                let sub_val_str = match sub_v {
                                    Value::String(s) => s.clone(),
                                    Value::Integer(n) => n.to_string(),
                                    Value::Float(f) => f.to_string(),
                                    Value::Boolean(b) => b.to_string(),
                                    _ => sub_v.to_string(),
                                };
                                let mut badges = if first {
                                    first = false;
                                    item_badges.clone()
                                } else {
                                    Vec::new()
                                };
                                if is_script_field(&sub_field, &sub_val_str) {
                                    badges.insert(
                                        0,
                                        Badge {
                                            text: "Open Script",
                                            kind: BadgeKind::OpenScript,
                                        },
                                    );
                                }
                                rows.push(FlattenedRow {
                                    field: sub_field,
                                    value: sub_val_str,
                                    is_array_item: true,
                                    badges,
                                });
                            }
                        }
                        Value::Array(nested_arr) => {
                            rows.push(FlattenedRow {
                                field: format!("{field_path}[{i}]"),
                                value: format!("(nested array, {} items)", nested_arr.len()),
                                is_array_item: true,
                                badges: item_badges,
                            });
                        }
                        Value::Datetime(d) => {
                            rows.push(FlattenedRow {
                                field: format!("{field_path}[{i}]"),
                                value: d.to_string(),
                                is_array_item: true,
                                badges: item_badges,
                            });
                        }
                    }
                }
            }
            Value::Table(sub_table) => {
                if sub_table.is_empty() {
                    rows.push(FlattenedRow {
                        field: field_path,
                        value: String::new(),
                        is_array_item: false,
                        badges: Vec::new(),
                    });
                } else {
                    flatten_table_recursive(rows, &field_path, sub_table);
                }
            }
        }
    }
}

/// Known standard optional fields for each entity category.
/// Injects any field that is missing from the serialized TOML with an empty value.
fn inject_missing_fields(rows: &mut Vec<FlattenedRow>, category: &str) {
    let known: &[&str] = match category {
        "skills" => &[
            "level_requirement",
            "cooldown_secs",
            "targeting.type",
            "cost.mana",
            "script",
            "requires_skill",
            "must_train",
            "use_while_fighting",
            "use_while_sitting",
            "allowed_classes",
            "allowed_races",
            "trainer_types",
        ],
        "mobs" => &[
            "short_desc",
            "damage",
            "damage_type",
            "race",
            "faction",
            "shop",
            "wander_area",
            "aggro_players",
            "aggro_mobs",
            "friendly",
            "banker",
            "patrol_route",
            "wander_rooms",
            "aggro_race",
            "languages",
            "skills",
            "trainer_types",
            "scripts",
        ],
        "rooms" => &[
            "exits.north",
            "exits.south",
            "exits.east",
            "exits.west",
            "exits.up",
            "exits.down",
            "no_weather",
            "exclude_weather",
            "script",
            "flags",
            "allow_revive",
        ],
        "items" => &[
            "subtype",
            "level_requirement",
            "weight",
            "value",
            "flags",
            "allowed_classes",
            "allowed_races",
            "allowed_alignments",
            "requires_skill.id",
            "consumable.effect_script",
            "consumable.charges",
            "consumable.restore_health",
            "consumable.restore_mana",
            "consumable.restore_stamina",
            "durability.max_durability",
            "triggers",
        ],
        "quests" => &[
            "level_requirement",
            "repeatable",
            "auto_complete",
            "giver_npc",
            "turn_in_npc",
            "prerequisites",
            "scripts.on_accept",
            "scripts.on_update",
            "scripts.on_complete",
        ],
        "classes" => &[
            "prestige",
            "bab",
            "fort_save",
            "ref_save",
            "will_save",
            "allowed_races",
            "allowed_alignments",
            "auto_skills",
            "skill_pool",
            "starting_items",
        ],
        "races" => &[
            "allowed_classes",
            "allowed_alignments",
            "racial_abilities",
            "age_default",
            "age_max",
        ],
        "areas" => &[
            "level_range",
            "flags",
            "weather_zone",
            "no_weather",
            "reset_interval.secs",
            "credits",
            "script",
        ],
        "recipes" => &[
            "station",
            "difficulty",
            "success_chance",
            "quality_scaling",
            "script",
            "skill_requirement.id",
            "skill_requirement.rank",
        ],
        "stances" => &[
            "ac_bonus",
            "attack_penalty",
            "damage_bonus",
            "ac_penalty",
            "min_level",
        ],
        "affixes" => &["element", "amount", "stat"],
        "deities" => &["favored_weapon"],
        "shops" => &["buy_multiplier", "sell_multiplier", "currency"],
        _ => &[],
    };

    for &field in known {
        let exists = rows.iter().any(|r| {
            r.field == field
                || r.field.starts_with(&format!("{field}."))
                || r.field.starts_with(&format!("{field}["))
        });
        if !exists {
            let mut badges = Vec::new();
            if is_script_field(field, "") {
                badges.push(Badge {
                    text: "Open Script",
                    kind: BadgeKind::OpenScript,
                });
            } else if field == "allowed_classes"
                || field == "allowed_races"
                || field == "trainer_types"
                || field == "patrol_route"
                || field == "wander_rooms"
                || field == "aggro_race"
                || field == "languages"
                || field == "skills"
                || field == "scripts"
                || field == "triggers"
                || field == "prerequisites"
                || field == "auto_skills"
                || field == "skill_pool"
                || field == "starting_items"
                || field == "racial_abilities"
                || field == "exclude_weather"
                || field == "flags"
            {
                badges.push(Badge {
                    text: "+",
                    kind: BadgeKind::AddEntry,
                });
            }
            rows.push(FlattenedRow {
                field: field.to_string(),
                value: if badges.iter().any(|b| b.kind == BadgeKind::AddEntry) {
                    "(array, 0 items)".to_string()
                } else {
                    String::new()
                },
                is_array_item: false,
                badges,
            });
        }
    }
}

fn sort_priority(field: &str) -> (usize, String) {
    let clean = field.trim();
    if clean == "id" {
        (0, clean.to_string())
    } else if clean == "name" {
        (1, clean.to_string())
    } else if clean == "description" {
        (2, clean.to_string())
    } else if clean == "short_desc" {
        (3, clean.to_string())
    } else if clean == "skill_type"
        || clean == "item_type"
        || clean == "hit_die"
        || clean == "level"
    {
        (4, clean.to_string())
    } else if !clean.contains('.') && !clean.contains('[') {
        (10, clean.to_string())
    } else if clean.starts_with("exits.") {
        (20, clean.to_string())
    } else if clean.contains('.') && !clean.contains('[') {
        (30, clean.to_string())
    } else if clean.contains('[') {
        (40, clean.to_string())
    } else if clean.starts_with("params") {
        (90, clean.to_string())
    } else {
        (50, clean.to_string())
    }
}

/// Sets a string value at a dotted/indexed path in a `toml::Value`.
pub fn apply_field_update(
    toml_str: &str,
    field_path: &str,
    new_val: &str,
) -> Result<String, String> {
    let mut root: Value =
        toml::from_str(toml_str).map_err(|e| format!("Corrupt TOML structure: {e}"))?;

    let parts = parse_path_segments(field_path);
    if parts.is_empty() {
        return Err("Empty field path".to_string());
    }

    set_value_at_path(&mut root, &parts, new_val)?;
    toml::to_string_pretty(&root).map_err(|e| format!("Failed to serialize TOML: {e}"))
}

/// Appends a new default entry to an array at `array_path`.
pub fn apply_array_add(toml_str: &str, array_path: &str) -> Result<String, String> {
    let mut root: Value =
        toml::from_str(toml_str).map_err(|e| format!("Corrupt TOML structure: {e}"))?;
    let parts = parse_path_segments(array_path);
    let arr = get_or_create_array_mut(&mut root, &parts)?;

    let default_val = match array_path.trim() {
        "scripts" => {
            let mut m = TomlTable::new();
            m.insert("hook".to_string(), Value::String("on_spawn".to_string()));
            m.insert("script".to_string(), Value::String(String::new()));
            Value::Table(m)
        }
        "triggers" => {
            let mut m = TomlTable::new();
            m.insert("event".to_string(), Value::String("on_hit".to_string()));
            m.insert("chance".to_string(), Value::Integer(100));
            m.insert("script".to_string(), Value::String(String::new()));
            Value::Table(m)
        }
        "skills" => {
            let mut m = TomlTable::new();
            m.insert("id".to_string(), Value::String(String::new()));
            m.insert("level".to_string(), Value::Integer(1));
            Value::Table(m)
        }
        "materials" => {
            let mut m = TomlTable::new();
            m.insert("template_id".to_string(), Value::String(String::new()));
            m.insert("quantity".to_string(), Value::Integer(1));
            Value::Table(m)
        }
        _ => Value::String(String::new()),
    };

    arr.push(default_val);
    toml::to_string_pretty(&root).map_err(|e| format!("Failed to serialize TOML: {e}"))
}

/// Removes an entry at `index` from an array at `array_path`.
pub fn apply_array_remove(
    toml_str: &str,
    array_path: &str,
    index: usize,
) -> Result<String, String> {
    let mut root: Value =
        toml::from_str(toml_str).map_err(|e| format!("Corrupt TOML structure: {e}"))?;
    let parts = parse_path_segments(array_path);
    let arr = get_or_create_array_mut(&mut root, &parts)?;
    if index < arr.len() {
        arr.remove(index);
    }
    toml::to_string_pretty(&root).map_err(|e| format!("Failed to serialize TOML: {e}"))
}

/// Moves an entry in an array by swapping i1 and i2.
pub fn apply_array_move(
    toml_str: &str,
    array_path: &str,
    i1: usize,
    i2: usize,
) -> Result<String, String> {
    let mut root: Value =
        toml::from_str(toml_str).map_err(|e| format!("Corrupt TOML structure: {e}"))?;
    let parts = parse_path_segments(array_path);
    let arr = get_or_create_array_mut(&mut root, &parts)?;
    if i1 < arr.len() && i2 < arr.len() {
        arr.swap(i1, i2);
    }
    toml::to_string_pretty(&root).map_err(|e| format!("Failed to serialize TOML: {e}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment {
    Key(String),
    Index(usize),
}

fn parse_path_segments(path: &str) -> Vec<Segment> {
    let mut segments = Vec::new();
    let parts = path.split('.');
    for p in parts {
        let p = p.trim();
        if p.is_empty() {
            continue;
        }
        if let Some(open) = p.find('[') {
            let key = &p[..open];
            if !key.is_empty() {
                segments.push(Segment::Key(key.to_string()));
            }
            let mut rest = &p[open..];
            while let Some(start) = rest.find('[') {
                if let Some(end) = rest.find(']') {
                    let idx_str = &rest[start + 1..end];
                    if let Ok(idx) = idx_str.parse::<usize>() {
                        segments.push(Segment::Index(idx));
                    }
                    rest = &rest[end + 1..];
                } else {
                    break;
                }
            }
        } else {
            segments.push(Segment::Key(p.to_string()));
        }
    }
    segments
}

fn set_value_at_path(root: &mut Value, segments: &[Segment], new_val: &str) -> Result<(), String> {
    if segments.is_empty() {
        return Ok(());
    }

    let mut current = root;
    for seg in &segments[..segments.len() - 1] {
        match seg {
            Segment::Key(k) => {
                if !current.is_table() {
                    *current = Value::Table(TomlTable::new());
                }
                let table = current.as_table_mut().unwrap();
                current = table
                    .entry(k.clone())
                    .or_insert_with(|| Value::Table(TomlTable::new()));
            }
            Segment::Index(idx) => {
                let arr = current
                    .as_array_mut()
                    .ok_or_else(|| format!("Expected array at segment index {idx}"))?;
                if *idx >= arr.len() {
                    return Err(format!("Array index out of bounds: {idx}"));
                }
                current = &mut arr[*idx];
            }
        }
    }

    let last = segments.last().unwrap();
    match last {
        Segment::Key(k) => {
            if !current.is_table() {
                *current = Value::Table(TomlTable::new());
            }
            let table = current.as_table_mut().unwrap();

            if new_val.is_empty() {
                // Remove optional key if cleared, except for id/name
                if k != "id" && k != "name" {
                    table.remove(k);
                    return Ok(());
                }
            }

            let coerced = coerce_value_by_existing_or_name(table.get(k), k, new_val);
            table.insert(k.clone(), coerced);
        }
        Segment::Index(idx) => {
            let arr = current
                .as_array_mut()
                .ok_or_else(|| format!("Expected array at final segment {idx}"))?;
            if *idx >= arr.len() {
                return Err(format!("Array index out of bounds: {idx}"));
            }
            let existing = &arr[*idx];
            let coerced = coerce_value_by_existing_or_name(Some(existing), "", new_val);
            arr[*idx] = coerced;
        }
    }

    Ok(())
}

fn get_or_create_array_mut<'a>(
    root: &'a mut Value,
    segments: &[Segment],
) -> Result<&'a mut Vec<Value>, String> {
    let mut current = root;
    for seg in segments {
        match seg {
            Segment::Key(k) => {
                if !current.is_table() {
                    *current = Value::Table(TomlTable::new());
                }
                let table = current.as_table_mut().unwrap();
                current = table
                    .entry(k.clone())
                    .or_insert_with(|| Value::Array(Vec::new()));
            }
            Segment::Index(idx) => {
                let arr = current
                    .as_array_mut()
                    .ok_or_else(|| format!("Expected array at segment {idx}"))?;
                if *idx >= arr.len() {
                    return Err(format!("Array index {idx} out of bounds"));
                }
                current = &mut arr[*idx];
            }
        }
    }
    current
        .as_array_mut()
        .ok_or_else(|| "Target is not an array".to_string())
}

fn coerce_value_by_existing_or_name(
    existing: Option<&Value>,
    field_name: &str,
    val_str: &str,
) -> Value {
    if let Some(ex) = existing {
        match ex {
            Value::Integer(_) => {
                if let Ok(n) = val_str.parse::<i64>() {
                    return Value::Integer(n);
                }
            }
            Value::Float(_) => {
                if let Ok(f) = val_str.parse::<f64>() {
                    return Value::Float(f);
                }
            }
            Value::Boolean(_) => {
                if let Ok(b) = val_str.parse::<bool>() {
                    return Value::Boolean(b);
                }
            }
            _ => {}
        }
    }

    // Name-based heuristic if existing value is absent
    let leaf = field_name.rsplit('.').next().unwrap_or(field_name);
    if leaf == "level"
        || leaf == "level_requirement"
        || leaf == "max_rank"
        || leaf == "cooldown_secs"
        || leaf == "hit_die"
        || leaf == "armor"
        || leaf == "xp_value"
        || leaf == "aggro_range"
        || leaf == "faction_standing"
        || leaf == "difficulty"
        || leaf == "success_chance"
        || leaf == "charges"
        || leaf == "max_charges"
        || leaf == "restore_health"
        || leaf == "restore_mana"
        || leaf == "restore_stamina"
        || leaf == "value"
        || leaf == "chance"
        || leaf == "quantity"
        || leaf == "rank"
        || leaf == "min"
        || leaf == "max"
        || leaf == "current"
        || leaf == "strength"
        || leaf == "dexterity"
        || leaf == "constitution"
        || leaf == "intelligence"
        || leaf == "wisdom"
        || leaf == "charisma"
        || leaf == "str"
        || leaf == "dex"
        || leaf == "con"
        || leaf == "int"
        || leaf == "wis"
        || leaf == "cha"
    {
        if let Ok(n) = val_str.parse::<i64>() {
            return Value::Integer(n);
        }
    }

    if leaf == "weight" || leaf == "speed" || leaf == "capacity_weight" {
        if let Ok(f) = val_str.parse::<f64>() {
            return Value::Float(f);
        }
    }

    if leaf == "must_train"
        || leaf == "use_while_fighting"
        || leaf == "use_while_sitting"
        || leaf == "wander_area"
        || leaf == "aggro_players"
        || leaf == "aggro_mobs"
        || leaf == "friendly"
        || leaf == "banker"
        || leaf == "allow_revive"
        || leaf == "no_weather"
        || leaf == "repeatable"
        || leaf == "auto_complete"
        || leaf == "prestige"
        || leaf == "quality_scaling"
    {
        if let Ok(b) = val_str.parse::<bool>() {
            return Value::Boolean(b);
        }
    }

    // Try parsing as JSON/TOML array or table literal if formatted as such
    if (val_str.starts_with('[') && val_str.ends_with(']'))
        || (val_str.starts_with('{') && val_str.ends_with('}'))
    {
        if let Ok(parsed) = toml::from_str::<Value>(val_str) {
            return parsed;
        }
    }

    Value::String(val_str.to_string())
}
