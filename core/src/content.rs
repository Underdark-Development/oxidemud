use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::components::SkillDef;
use crate::templates::{
    AffixDef, AreaTemplate, ClassTemplate, DeityTemplate, FactionDef, ItemTemplate, MobTemplate,
    PassiveDef, QuestDef, RaceTemplate, RecipeDef, ReservedNamesConfig, RoomTemplate, SetDef,
    ShopTemplate, SkillGroupDef, SocialDef, StanceDef, TemplateRegistry, WeatherConfig,
};

pub type FileMap = HashMap<String, HashMap<String, PathBuf>>;

/// A single content file that failed to parse during loading.
#[derive(Debug, Clone)]
pub struct ContentLoadError {
    /// Template category (content subdirectory or filename stem).
    pub category: String,
    /// Path to the offending file.
    pub path: PathBuf,
    /// The deserialization error message.
    pub message: String,
}

/// Result of loading a content tree: the parsed registry, the file map, and
/// every file that failed to parse (the loader never silently drops content).
pub struct ContentLoad {
    pub registry: TemplateRegistry,
    pub file_map: FileMap,
    pub errors: Vec<ContentLoadError>,
}

/// Load a content tree, collecting per-file parse errors.
///
/// Files that fail to parse are excluded from the registry but recorded in
/// `errors` with their path and the underlying serde error.
pub fn load_registry_report(content_path: &Path) -> ContentLoad {
    let mut file_map = FileMap::new();
    let mut registry = TemplateRegistry::new();
    let mut errors = Vec::new();

    registry.races = load_dir(content_path, "races", &mut file_map, &mut errors);
    registry.classes = load_dir(content_path, "classes", &mut file_map, &mut errors);
    registry.items = load_dir(content_path, "items", &mut file_map, &mut errors);
    registry.mobs = load_dir(content_path, "mobs", &mut file_map, &mut errors);
    registry.stances = load_dir(content_path, "stances", &mut file_map, &mut errors);
    registry.sets = load_dir(content_path, "sets", &mut file_map, &mut errors);
    registry.affixes = load_dir(content_path, "affixes", &mut file_map, &mut errors);
    registry.passives = load_dir(content_path, "passives", &mut file_map, &mut errors);
    registry.areas = load_areas(content_path, &mut file_map, &mut errors);
    registry.skills = load_dir(content_path, "skills", &mut file_map, &mut errors);
    registry.skill_groups = load_dir(content_path, "skill_groups", &mut file_map, &mut errors);
    registry.shops = load_dir(content_path, "shops", &mut file_map, &mut errors);
    registry.deities = load_dir(content_path, "deities", &mut file_map, &mut errors);
    registry.quests = load_dir(content_path, "quests", &mut file_map, &mut errors);
    registry.factions = load_dir(content_path, "factions", &mut file_map, &mut errors);
    registry.recipes = load_dir(content_path, "recipes", &mut file_map, &mut errors);

    // Load standalone weather.toml
    registry.weather = load_standalone_toml(content_path, "weather.toml", &mut errors);
    insert_standalone_file_map(&mut file_map, "weather", content_path, "weather.toml");

    // Load standalone socials.toml
    registry.socials =
        load_standalone_toml(content_path, "socials.toml", &mut errors).unwrap_or_default();
    insert_standalone_file_map(&mut file_map, "socials", content_path, "socials.toml");

    // Load standalone reserved_names.toml
    registry.reserved_names =
        load_standalone_toml(content_path, "reserved_names.toml", &mut errors).unwrap_or_default();
    insert_standalone_file_map(
        &mut file_map,
        "reserved_names",
        content_path,
        "reserved_names.toml",
    );

    // Load standalone rules.toml
    registry.rules =
        load_standalone_toml(content_path, "rules.toml", &mut errors).unwrap_or_default();
    insert_standalone_file_map(&mut file_map, "rules", content_path, "rules.toml");

    // Raw text assets (path-only registration for edit/save path resolution).
    insert_standalone_file_map(&mut file_map, "motd", content_path, "motd.txt");
    insert_standalone_file_map(&mut file_map, "banner", content_path, "banner.txt");

    registry.build_indices();
    ContentLoad {
        registry,
        file_map,
        errors,
    }
}

/// Backward-compatible wrapper: returns only the registry and file map.
/// Parse failures are logged via `tracing::warn!` so they are never silent.
pub fn load_registry(content_path: &Path) -> (TemplateRegistry, FileMap) {
    let report = load_registry_report(content_path);
    log_load_errors(&report.errors);
    (report.registry, report.file_map)
}

/// Emit one warning per failed file. Safe to call before tracing is
/// initialized — no-ops in that case (validation mode prints errors directly).
pub fn log_load_errors(errors: &[ContentLoadError]) {
    for err in errors {
        tracing::warn!(
            "Content file failed to parse and was skipped: {} ({}): {}",
            err.path.display(),
            err.category,
            err.message
        );
    }
}

/// Load templates and construct a `FileMap` from an in-memory list of
/// `(relative_path, toml_content)` pairs without filesystem access.
pub fn load_registry_from_memory(files: &[(String, String)]) -> ContentLoad {
    let mut file_map = FileMap::new();
    let mut registry = TemplateRegistry::new();
    let mut errors = Vec::new();

    let mut pending_rooms: Vec<(String, &str, &str)> = Vec::new();

    for (rel_path, content) in files {
        let norm_path = rel_path.replace('\\', "/");
        let parts: Vec<&str> = norm_path.split('/').collect();
        if parts.is_empty() {
            continue;
        }

        let first = parts[0];
        let file_name = parts.last().unwrap_or(&"");
        if norm_path == "motd.txt" {
            file_map
                .entry("motd".to_string())
                .or_default()
                .insert("motd".to_string(), PathBuf::from(rel_path));
            continue;
        }
        if norm_path == "banner.txt" {
            file_map
                .entry("banner".to_string())
                .or_default()
                .insert("banner".to_string(), PathBuf::from(rel_path));
            continue;
        }
        if !file_name.ends_with(".toml") {
            continue;
        }
        let file_stem = file_name.strip_suffix(".toml").unwrap_or(file_name);

        if first == "weather.toml" {
            match crate::content_version::parse_versioned_toml::<WeatherConfig>("weather", content)
            {
                Ok(w) => {
                    registry.weather = Some(w);
                    file_map
                        .entry("weather".to_string())
                        .or_default()
                        .insert("weather".to_string(), PathBuf::from(rel_path));
                }
                Err(e) => errors.push(ContentLoadError {
                    category: "weather".into(),
                    path: PathBuf::from(rel_path),
                    message: e,
                }),
            }
        } else if first == "socials.toml" {
            match crate::content_version::parse_versioned_toml::<HashMap<String, SocialDef>>(
                "socials", content,
            ) {
                Ok(s) => {
                    registry.socials = s;
                    file_map
                        .entry("socials".to_string())
                        .or_default()
                        .insert("socials".to_string(), PathBuf::from(rel_path));
                }
                Err(e) => errors.push(ContentLoadError {
                    category: "socials".into(),
                    path: PathBuf::from(rel_path),
                    message: e,
                }),
            }
        } else if first == "reserved_names.toml" {
            match crate::content_version::parse_versioned_toml::<ReservedNamesConfig>(
                "reserved_names",
                content,
            ) {
                Ok(r) => {
                    registry.reserved_names = r;
                    file_map
                        .entry("reserved_names".to_string())
                        .or_default()
                        .insert("reserved_names".to_string(), PathBuf::from(rel_path));
                }
                Err(e) => errors.push(ContentLoadError {
                    category: "reserved_names".into(),
                    path: PathBuf::from(rel_path),
                    message: e,
                }),
            }
        } else if first == "rules.toml" {
            match crate::content_version::parse_versioned_toml::<crate::GameRules>("rules", content)
            {
                Ok(r) => {
                    registry.rules = r;
                    file_map
                        .entry("rules".to_string())
                        .or_default()
                        .insert("rules".to_string(), PathBuf::from(rel_path));
                }
                Err(e) => errors.push(ContentLoadError {
                    category: "rules".into(),
                    path: PathBuf::from(rel_path),
                    message: e,
                }),
            }
        } else if first == "areas" {
            if let Some(inner) = norm_path
                .strip_prefix("areas/")
                .and_then(|s| s.strip_suffix("/area.toml"))
            {
                let path_segments: Vec<&str> = inner.split("/areas/").collect();
                match crate::content_version::parse_versioned_toml::<AreaTemplate>("areas", content)
                {
                    Ok(mut area) => {
                        let leaf = if area.id.is_empty() {
                            (*path_segments.last().unwrap_or(&"")).to_string()
                        } else {
                            area.id.clone()
                        };
                        let id = if path_segments.len() > 1 {
                            let parent = path_segments[..path_segments.len() - 1].join(".");
                            format!("{parent}.{leaf}")
                        } else {
                            leaf
                        };
                        area.id.clone_from(&id);
                        file_map
                            .entry("areas".to_string())
                            .or_default()
                            .insert(id.clone(), PathBuf::from(rel_path));
                        registry.areas.insert(id, area);
                    }
                    Err(e) => errors.push(ContentLoadError {
                        category: "areas".into(),
                        path: PathBuf::from(rel_path),
                        message: e,
                    }),
                }
            } else if parts.len() >= 4
                && parts[parts.len() - 2] == "rooms"
                && let Some(area_sub) = norm_path
                    .strip_prefix("areas/")
                    .and_then(|s| s.rsplit_once("/rooms/").map(|(a, _)| a))
            {
                let dotted_area = area_sub.split("/areas/").collect::<Vec<_>>().join(".");
                pending_rooms.push((dotted_area, rel_path.as_str(), content.as_str()));
            }
        } else {
            let cat = first;
            let id = file_stem.to_string();
            let mut insert_file_map = false;

            match cat {
                "races" => {
                    match crate::content_version::parse_versioned_toml::<RaceTemplate>(cat, content)
                    {
                        Ok(t) => {
                            registry.races.insert(id.clone(), t);
                            insert_file_map = true;
                        }
                        Err(e) => errors.push(ContentLoadError {
                            category: cat.into(),
                            path: PathBuf::from(rel_path),
                            message: e,
                        }),
                    }
                }
                "classes" => match crate::content_version::parse_versioned_toml::<ClassTemplate>(
                    cat, content,
                ) {
                    Ok(t) => {
                        registry.classes.insert(id.clone(), t);
                        insert_file_map = true;
                    }
                    Err(e) => errors.push(ContentLoadError {
                        category: cat.into(),
                        path: PathBuf::from(rel_path),
                        message: e,
                    }),
                },
                "items" => {
                    match crate::content_version::parse_versioned_toml::<ItemTemplate>(cat, content)
                    {
                        Ok(t) => {
                            registry.items.insert(id.clone(), t);
                            insert_file_map = true;
                        }
                        Err(e) => errors.push(ContentLoadError {
                            category: cat.into(),
                            path: PathBuf::from(rel_path),
                            message: e,
                        }),
                    }
                }
                "mobs" => {
                    match crate::content_version::parse_versioned_toml::<MobTemplate>(cat, content)
                    {
                        Ok(t) => {
                            registry.mobs.insert(id.clone(), t);
                            insert_file_map = true;
                        }
                        Err(e) => errors.push(ContentLoadError {
                            category: cat.into(),
                            path: PathBuf::from(rel_path),
                            message: e,
                        }),
                    }
                }
                "stances" => {
                    match crate::content_version::parse_versioned_toml::<StanceDef>(cat, content) {
                        Ok(t) => {
                            registry.stances.insert(id.clone(), t);
                            insert_file_map = true;
                        }
                        Err(e) => errors.push(ContentLoadError {
                            category: cat.into(),
                            path: PathBuf::from(rel_path),
                            message: e,
                        }),
                    }
                }
                "sets" => {
                    match crate::content_version::parse_versioned_toml::<SetDef>(cat, content) {
                        Ok(t) => {
                            registry.sets.insert(id.clone(), t);
                            insert_file_map = true;
                        }
                        Err(e) => errors.push(ContentLoadError {
                            category: cat.into(),
                            path: PathBuf::from(rel_path),
                            message: e,
                        }),
                    }
                }
                "affixes" => {
                    match crate::content_version::parse_versioned_toml::<AffixDef>(cat, content) {
                        Ok(t) => {
                            registry.affixes.insert(id.clone(), t);
                            insert_file_map = true;
                        }
                        Err(e) => errors.push(ContentLoadError {
                            category: cat.into(),
                            path: PathBuf::from(rel_path),
                            message: e,
                        }),
                    }
                }
                "passives" => {
                    match crate::content_version::parse_versioned_toml::<PassiveDef>(cat, content) {
                        Ok(t) => {
                            registry.passives.insert(id.clone(), t);
                            insert_file_map = true;
                        }
                        Err(e) => errors.push(ContentLoadError {
                            category: cat.into(),
                            path: PathBuf::from(rel_path),
                            message: e,
                        }),
                    }
                }
                "skills" => {
                    match crate::content_version::parse_versioned_toml::<SkillDef>(cat, content) {
                        Ok(t) => {
                            registry.skills.insert(id.clone(), t);
                            insert_file_map = true;
                        }
                        Err(e) => errors.push(ContentLoadError {
                            category: cat.into(),
                            path: PathBuf::from(rel_path),
                            message: e,
                        }),
                    }
                }
                "skill_groups" => {
                    match crate::content_version::parse_versioned_toml::<SkillGroupDef>(
                        cat, content,
                    ) {
                        Ok(t) => {
                            registry.skill_groups.insert(id.clone(), t);
                            insert_file_map = true;
                        }
                        Err(e) => errors.push(ContentLoadError {
                            category: cat.into(),
                            path: PathBuf::from(rel_path),
                            message: e,
                        }),
                    }
                }
                "shops" => {
                    match crate::content_version::parse_versioned_toml::<ShopTemplate>(cat, content)
                    {
                        Ok(t) => {
                            registry.shops.insert(id.clone(), t);
                            insert_file_map = true;
                        }
                        Err(e) => errors.push(ContentLoadError {
                            category: cat.into(),
                            path: PathBuf::from(rel_path),
                            message: e,
                        }),
                    }
                }
                "deities" => match crate::content_version::parse_versioned_toml::<DeityTemplate>(
                    cat, content,
                ) {
                    Ok(t) => {
                        registry.deities.insert(id.clone(), t);
                        insert_file_map = true;
                    }
                    Err(e) => errors.push(ContentLoadError {
                        category: cat.into(),
                        path: PathBuf::from(rel_path),
                        message: e,
                    }),
                },
                "quests" => {
                    match crate::content_version::parse_versioned_toml::<QuestDef>(cat, content) {
                        Ok(t) => {
                            registry.quests.insert(id.clone(), t);
                            insert_file_map = true;
                        }
                        Err(e) => errors.push(ContentLoadError {
                            category: cat.into(),
                            path: PathBuf::from(rel_path),
                            message: e,
                        }),
                    }
                }
                "factions" => {
                    match crate::content_version::parse_versioned_toml::<FactionDef>(cat, content) {
                        Ok(t) => {
                            registry.factions.insert(id.clone(), t);
                            insert_file_map = true;
                        }
                        Err(e) => errors.push(ContentLoadError {
                            category: cat.into(),
                            path: PathBuf::from(rel_path),
                            message: e,
                        }),
                    }
                }
                "recipes" => {
                    match crate::content_version::parse_versioned_toml::<RecipeDef>(cat, content) {
                        Ok(t) => {
                            registry.recipes.insert(id.clone(), t);
                            insert_file_map = true;
                        }
                        Err(e) => errors.push(ContentLoadError {
                            category: cat.into(),
                            path: PathBuf::from(rel_path),
                            message: e,
                        }),
                    }
                }
                _ => {}
            }

            if insert_file_map {
                file_map
                    .entry(cat.to_string())
                    .or_default()
                    .insert(id, PathBuf::from(rel_path));
            }
        }
    }

    // Attach pending rooms to their areas
    for (area_dir_name, rel_path, content) in pending_rooms {
        match crate::content_version::parse_versioned_toml::<RoomTemplate>("rooms", content) {
            Ok(room) => {
                let file_stem = Path::new(rel_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                let room_id = if room.id.is_empty() {
                    file_stem.to_string()
                } else {
                    room.id.clone()
                };
                let target_area = if !room.area.is_empty() {
                    room.area.clone()
                } else {
                    area_dir_name.to_string()
                };

                let composite_key = format!("{target_area}:{room_id}");
                file_map
                    .entry("rooms".to_string())
                    .or_default()
                    .insert(composite_key, PathBuf::from(rel_path));

                if let Some(area) = registry.areas.get_mut(&target_area) {
                    area.rooms.insert(room_id, room);
                } else {
                    let mut area = AreaTemplate {
                        id: target_area.clone(),
                        name: target_area.clone(),
                        description: String::new(),
                        level_range: None,
                        flags: Vec::new(),
                        weather_zone: None,
                        no_weather: false,
                        weather_matrix: HashMap::new(),
                        reset_interval: None,
                        credits: None,
                        spawns: Vec::new(),
                        rooms: HashMap::new(),
                    };
                    area.rooms.insert(room_id, room);
                    registry.areas.insert(target_area, area);
                }
            }
            Err(e) => errors.push(ContentLoadError {
                category: "rooms".into(),
                path: PathBuf::from(rel_path),
                message: e.to_string(),
            }),
        }
    }

    registry.build_indices();

    ContentLoad {
        registry,
        file_map,
        errors,
    }
}

fn load_dir<T: serde::de::DeserializeOwned>(
    content_path: &Path,
    subdir: &str,
    file_map: &mut FileMap,
    errors: &mut Vec<ContentLoadError>,
) -> HashMap<String, T> {
    let dir = content_path.join(subdir);
    let mut map = HashMap::new();
    if !dir.exists() {
        return map;
    }
    let mut path_map = HashMap::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "toml") {
                match fs::read_to_string(&path) {
                    Ok(content) => {
                        match crate::content_version::parse_versioned_toml::<T>(subdir, &content) {
                            Ok(t) => {
                                let id = path
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("unknown")
                                    .to_string();
                                path_map.insert(id.clone(), path);
                                map.insert(id, t);
                            }
                            Err(e) => errors.push(ContentLoadError {
                                category: subdir.to_string(),
                                path: path.clone(),
                                message: e,
                            }),
                        }
                    }
                    Err(e) => errors.push(ContentLoadError {
                        category: subdir.to_string(),
                        path: path.clone(),
                        message: format!("read error: {e}"),
                    }),
                }
            }
        }
    }
    file_map.insert(subdir.to_string(), path_map);
    map
}

fn load_standalone_toml<T: serde::de::DeserializeOwned>(
    content_path: &Path,
    filename: &str,
    errors: &mut Vec<ContentLoadError>,
) -> Option<T> {
    let path = content_path.join(filename);
    if !path.exists() {
        return None;
    }
    let content = match fs::read_to_string(&path) {
        Ok(c) => c,
        Err(e) => {
            errors.push(ContentLoadError {
                category: filename.trim_end_matches(".toml").to_string(),
                path: path.clone(),
                message: format!("read error: {e}"),
            });
            return None;
        }
    };
    let category = filename.trim_end_matches(".toml");
    match crate::content_version::parse_versioned_toml::<T>(category, &content) {
        Ok(t) => Some(t),
        Err(e) => {
            errors.push(ContentLoadError {
                category: category.to_string(),
                path,
                message: e,
            });
            None
        }
    }
}

/// Register a standalone root-level content file (e.g. `socials.toml`,
/// `weather.toml`) in the FileMap so its path can be resolved by consumers
/// (spade TUI) for edit/save operations.
fn insert_standalone_file_map(
    file_map: &mut FileMap,
    category: &str,
    content_path: &Path,
    filename: &str,
) {
    let path = content_path.join(filename);
    if path.exists() {
        let mut path_map = HashMap::new();
        path_map.insert(category.to_string(), path);
        file_map.insert(category.to_string(), path_map);
    }
}

fn load_areas(
    content_path: &Path,
    file_map: &mut FileMap,
    errors: &mut Vec<ContentLoadError>,
) -> HashMap<String, AreaTemplate> {
    let dir = content_path.join("areas");
    let mut map = HashMap::new();
    let mut path_map = HashMap::new();
    let mut room_path_map = HashMap::new();

    if !dir.exists() {
        return map;
    }

    load_areas_recursive(
        &dir,
        &mut map,
        &mut path_map,
        &mut room_path_map,
        "",
        errors,
    );
    file_map.insert("areas".to_string(), path_map);
    file_map.insert("rooms".to_string(), room_path_map);
    map
}

fn load_areas_recursive(
    dir: &Path,
    map: &mut HashMap<String, AreaTemplate>,
    path_map: &mut HashMap<String, PathBuf>,
    room_path_map: &mut HashMap<String, PathBuf>,
    prefix: &str,
    errors: &mut Vec<ContentLoadError>,
) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();

        // Only subdirectory format: <dir>/<area_id>/area.toml + rooms/*.toml + areas/*
        if !path.is_dir() {
            continue;
        }

        let area_file = path.join("area.toml");
        if !area_file.exists() {
            continue;
        }
        match fs::read_to_string(&area_file) {
            Ok(content) => match crate::content_version::parse_versioned_toml::<AreaTemplate>(
                "areas", &content,
            ) {
                Ok(mut area) => {
                    let area_id = if prefix.is_empty() {
                        area.id.clone()
                    } else {
                        format!("{}.{}", prefix, area.id)
                    };
                    area.id.clone_from(&area_id);
                    path_map.insert(area_id.clone(), area_file);

                    // Load rooms from <dir>/<area_id>/rooms/*.toml
                    let rooms_dir = path.join("rooms");
                    if rooms_dir.exists()
                        && let Ok(room_entries) = fs::read_dir(&rooms_dir)
                    {
                        for room_entry in room_entries.flatten() {
                            let room_path = room_entry.path();
                            if room_path.extension().is_some_and(|ext| ext == "toml") {
                                match fs::read_to_string(&room_path) {
                                    Ok(room_content) => {
                                        match crate::content_version::parse_versioned_toml::<
                                            RoomTemplate,
                                        >(
                                            "rooms", &room_content
                                        ) {
                                            Ok(room) => {
                                                let room_id = room.id.clone();
                                                if !room_id.is_empty() {
                                                    area.rooms.insert(room_id.clone(), room);
                                                    // Use composite key to avoid collisions
                                                    room_path_map.insert(
                                                        format!("{area_id}:{room_id}"),
                                                        room_path,
                                                    );
                                                }
                                            }
                                            Err(e) => errors.push(ContentLoadError {
                                                category: "rooms".to_string(),
                                                path: room_path.clone(),
                                                message: e,
                                            }),
                                        }
                                    }
                                    Err(e) => errors.push(ContentLoadError {
                                        category: "rooms".to_string(),
                                        path: room_path.clone(),
                                        message: format!("read error: {e}"),
                                    }),
                                }
                            }
                        }
                    }

                    map.insert(area_id.clone(), area);

                    // Recurse into <dir>/<area_id>/areas/* for sub-areas
                    let sub_areas_dir = path.join("areas");
                    if sub_areas_dir.exists() {
                        load_areas_recursive(
                            &sub_areas_dir,
                            map,
                            path_map,
                            room_path_map,
                            &area_id,
                            errors,
                        );
                    }
                }
                Err(e) => errors.push(ContentLoadError {
                    category: "areas".to_string(),
                    path: area_file.clone(),
                    message: e,
                }),
            },
            Err(e) => errors.push(ContentLoadError {
                category: "areas".to_string(),
                path: area_file.clone(),
                message: format!("read error: {e}"),
            }),
        }
    }
}

/// Resolve a room file path from the FileMap using composite key.
pub fn room_path(file_map: &FileMap, area_id: &str, room_id: &str) -> Option<PathBuf> {
    file_map
        .get("rooms")?
        .get(&format!("{area_id}:{room_id}"))
        .cloned()
}

/// Returns the directory path for an area given its area.toml path.
pub fn area_dir_from_file(file_map: &FileMap, area_id: &str) -> Result<PathBuf, String> {
    let area_file = find_file(file_map, "areas", area_id)?;
    area_file
        .parent()
        .map(|p| p.to_path_buf())
        .ok_or_else(|| format!("area '{}' path has no parent", area_id))
}

pub fn find_file(file_map: &FileMap, category: &str, id: &str) -> Result<PathBuf, String> {
    file_map
        .get(category)
        .and_then(|m| m.get(id))
        .cloned()
        .ok_or_else(|| {
            format!(
                "{} '{}' not found on disk",
                category.trim_end_matches('s'),
                id
            )
        })
}

pub fn delete_file(file_map: &FileMap, category: &str, id: &str) -> Result<(), String> {
    let path = find_file(file_map, category, id)?;
    fs::remove_file(&path).map_err(|e| format!("failed to delete {}: {e}", path.display()))
}

/// Validate that a content ID is safe for use in filesystem path construction.
///
/// Rejects path traversal sequences (`..`, `/`, `\`), null bytes, and characters
/// outside the allowed set. This must be called before any `Path::join()` that
/// incorporates a user-supplied ID.
pub fn validate_content_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err("ID must not be empty".to_string());
    }
    if id.len() > 128 {
        return Err("ID must not exceed 128 characters".to_string());
    }
    if id.contains('\0') {
        return Err("ID must not contain null bytes".to_string());
    }
    if id.contains("..")
        || id.contains('/')
        || id.contains('\\')
        || id.starts_with('.')
        || id.ends_with('.')
    {
        return Err(format!("ID '{}' contains invalid path characters", id));
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
    {
        return Err(format!(
            "ID '{}' contains characters outside [a-zA-Z0-9_-]",
            id
        ));
    }
    Ok(())
}

/// Assert that a resolved path is contained within the content directory.
///
/// Call this after constructing a path via `Path::join()` to prevent directory
/// traversal even if `validate_content_id` was bypassed or the content directory
/// is a symlink.
pub fn assert_within_content_dir(content_dir: &Path, resolved_path: &Path) -> Result<(), String> {
    // Canonicalize the base if it exists; otherwise canonicalize its longest
    // existing ancestor and append the remaining tail so relative or symlinked
    // roots (e.g. `/var` -> `/private/var` on macOS) match `accumulated`.
    let base = if content_dir.exists() {
        content_dir
            .canonicalize()
            .map_err(|e| format!("failed to resolve content directory: {e}"))?
    } else {
        let mut ancestor = content_dir.to_path_buf();
        let mut tail: Vec<std::ffi::OsString> = Vec::new();
        while !ancestor.exists() {
            if let Some(name) = ancestor.file_name() {
                tail.push(name.to_os_string());
            } else {
                break;
            }
            if !ancestor.pop() {
                break;
            }
        }
        let mut resolved_base = if ancestor.as_os_str().is_empty() {
            std::env::current_dir()
                .map_err(|e| format!("failed to resolve current directory: {e}"))?
        } else if ancestor.exists() {
            ancestor
                .canonicalize()
                .map_err(|e| format!("failed to resolve content directory: {e}"))?
        } else {
            ancestor
        };
        for part in tail.into_iter().rev() {
            resolved_base.push(part);
        }
        resolved_base
    };
    // Walk the target path from the root, canonicalizing each existing prefix
    // directory. This handles the case where the full target doesn't exist yet
    // (e.g. a file we're about to create) while still resolving symlinks in
    // parent directories.
    let mut accumulated = PathBuf::new();
    let mut missing = false;
    for comp in resolved_path.components() {
        match comp {
            std::path::Component::ParentDir => {
                if !accumulated.pop() {
                    return Err(format!(
                        "path '{}' escapes content directory",
                        resolved_path.display()
                    ));
                }
                if !missing
                    && accumulated.exists()
                    && let Ok(canon) = accumulated.canonicalize()
                {
                    accumulated = canon;
                }
            }
            std::path::Component::CurDir => {}
            std::path::Component::Normal(part) => {
                accumulated.push(part);
                if !missing {
                    match std::fs::symlink_metadata(&accumulated) {
                        Ok(meta) => {
                            if meta.file_type().is_symlink() {
                                let was_within_base = accumulated.starts_with(&base);
                                let canon = accumulated.canonicalize().map_err(|_| {
                                    format!(
                                        "path '{}' contains unresolvable symlink",
                                        resolved_path.display()
                                    )
                                })?;
                                if was_within_base && !canon.starts_with(&base) {
                                    return Err(format!(
                                        "path '{}' escapes content directory via symlink",
                                        resolved_path.display()
                                    ));
                                }
                                accumulated = canon;
                            } else if meta.is_dir()
                                && let Ok(canon) = accumulated.canonicalize()
                            {
                                accumulated = canon;
                            }
                        }
                        Err(_) => {
                            missing = true;
                        }
                    }
                }
            }
            other => {
                if !missing {
                    accumulated.push(other);
                }
            }
        }
    }
    if !accumulated.starts_with(&base) {
        return Err(format!(
            "path '{}' escapes content directory",
            resolved_path.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_content_ids() {
        assert!(validate_content_id("goblin_01").is_ok());
        assert!(validate_content_id("iron-sword").is_ok());
        assert!(validate_content_id("my.area").is_ok());
        assert!(validate_content_id("A").is_ok());
        assert!(validate_content_id("test123").is_ok());
        let max_id = "a".repeat(128);
        assert!(validate_content_id(&max_id).is_ok());
    }

    #[test]
    fn reject_empty_id() {
        assert!(validate_content_id("").is_err());
    }

    #[test]
    fn reject_path_traversal() {
        assert!(validate_content_id("../etc/passwd").is_err());
        assert!(validate_content_id("..").is_err());
        assert!(validate_content_id("foo/../../bar").is_err());
        assert!(validate_content_id("foo\\bar").is_err());
    }

    #[test]
    fn reject_null_bytes() {
        assert!(validate_content_id("foo\0bar").is_err());
    }

    #[test]
    fn reject_special_characters() {
        assert!(validate_content_id("foo bar").is_err());
        assert!(validate_content_id("foo@bar").is_err());
        assert!(validate_content_id("foo:bar").is_err());
        assert!(validate_content_id("foo;bar").is_err());
    }

    #[test]
    fn reject_too_long() {
        let long_id = "a".repeat(129);
        assert!(validate_content_id(&long_id).is_err());
    }

    #[test]
    fn containment_check() {
        let tmp = std::env::temp_dir().join("oxidemud_test_content");
        let mobs = tmp.join("mobs");
        let _ = fs::create_dir_all(&mobs);
        let safe_path = mobs.join("goblin.toml");
        // safe_path doesn't exist, so canonicalize falls back — but the
        // non-canonical path still starts_with the canonicalized parent.
        assert!(assert_within_content_dir(&tmp, &safe_path).is_ok());
        let escape_path = tmp.join("..").join("escape.toml");
        assert!(assert_within_content_dir(&tmp, &escape_path).is_err());
        let nested_escape = tmp
            .join("missing")
            .join("..")
            .join("..")
            .join("escape.toml");
        assert!(assert_within_content_dir(&tmp, &nested_escape).is_err());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn broken_toml_is_collected_not_silent() {
        let tmp = std::env::temp_dir().join("oxidemud_test_broken_content");
        let mobs = tmp.join("mobs");
        let races = tmp.join("races");
        fs::create_dir_all(&mobs).unwrap();
        fs::create_dir_all(&races).unwrap();

        // One syntactically valid but schema-wrong file, one unreadable-garbage file
        fs::write(mobs.join("goblin.toml"), "this is not = = valid toml [").unwrap();
        fs::write(races.join("human.toml"), "[wrong_section]\nfoo = 1\n").unwrap();

        let report = load_registry_report(&tmp);
        assert_eq!(report.errors.len(), 2, "both broken files reported");
        assert!(report.errors.iter().any(|e| e.category == "mobs"));
        assert!(report.errors.iter().any(|e| e.category == "races"));
        assert!(report.errors.iter().all(|e| !e.message.is_empty()));
        // Broken files are excluded from the registry
        assert!(report.registry.mobs.is_empty());
        assert!(report.registry.races.is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn valid_content_loads_without_errors() {
        let tmp = std::env::temp_dir().join("oxidemud_test_valid_content");
        fs::create_dir_all(&tmp).unwrap();
        // Empty tree: no files, no errors
        let report = load_registry_report(&tmp);
        assert!(report.errors.is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_load_registry_from_memory() {
        let item_toml = r#"
id = "iron_sword"
name = "Iron Sword"
description = "A standard iron sword."
item_type = "weapon"
weight = 3.0
value = 50
[weapon]
damage = "1d8"
damage_type = "slash"
"#;
        let area_toml = r#"
id = "vale"
name = "The Starting Vale"
description = "A peaceful starting vale."
"#;
        let room_toml = r#"
id = "town_square"
name = "Town Square"
description = "A busy square with cobblestones."
area = "vale"
"#;
        let sub_area_toml = r#"
id = "sewers"
name = "Vale Sewers"
description = "Damp tunnels."
"#;
        let sub_room_toml = r#"
id = "pipe"
name = "Main Pipe"
description = "Water rushes past."
area = "vale.sewers"
"#;
        let files = vec![
            ("items/iron_sword.toml".to_string(), item_toml.to_string()),
            ("areas/vale/area.toml".to_string(), area_toml.to_string()),
            (
                "areas/vale/rooms/town_square.toml".to_string(),
                room_toml.to_string(),
            ),
            (
                "areas/vale/areas/sewers/area.toml".to_string(),
                sub_area_toml.to_string(),
            ),
            (
                "areas/vale/areas/sewers/rooms/pipe.toml".to_string(),
                sub_room_toml.to_string(),
            ),
        ];

        let load = load_registry_from_memory(&files);
        assert!(load.errors.is_empty(), "errors: {:?}", load.errors);
        assert_eq!(load.registry.items.len(), 1);
        assert_eq!(load.registry.items["iron_sword"].name, "Iron Sword");
        assert_eq!(load.registry.areas.len(), 2);
        assert_eq!(load.registry.areas["vale"].rooms.len(), 1);
        assert_eq!(
            load.registry.areas["vale"].rooms["town_square"].name,
            "Town Square"
        );
        assert_eq!(load.registry.areas["vale.sewers"].name, "Vale Sewers");
        assert_eq!(
            load.registry.areas["vale.sewers"].rooms["pipe"].name,
            "Main Pipe"
        );

        // Verify file_map
        assert!(load.file_map.contains_key("items"));
        assert_eq!(
            load.file_map["items"]["iron_sword"],
            std::path::PathBuf::from("items/iron_sword.toml")
        );
        assert!(load.file_map.contains_key("areas"));
        assert_eq!(
            load.file_map["areas"]["vale"],
            std::path::PathBuf::from("areas/vale/area.toml")
        );
        assert_eq!(
            load.file_map["areas"]["vale.sewers"],
            std::path::PathBuf::from("areas/vale/areas/sewers/area.toml")
        );
        assert!(load.file_map.contains_key("rooms"));
        assert_eq!(
            load.file_map["rooms"]["vale:town_square"],
            std::path::PathBuf::from("areas/vale/rooms/town_square.toml")
        );
        assert_eq!(
            load.file_map["rooms"]["vale.sewers:pipe"],
            std::path::PathBuf::from("areas/vale/areas/sewers/rooms/pipe.toml")
        );
    }

    #[test]
    fn test_assert_within_content_dir_nonexistent_staging() {
        let tmp =
            std::env::temp_dir().join(format!("oxide_content_staging_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let staging = tmp.join(".staging");
        let target = staging.join("items/sword.toml");
        assert!(assert_within_content_dir(&staging, &target).is_ok());
        assert!(assert_within_content_dir(&staging, &tmp.join("outside.toml")).is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
