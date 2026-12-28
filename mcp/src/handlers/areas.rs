//! Area/room/link/portal/template handler implementations.

use std::collections::HashMap;
use std::fs;

use oxide_core::templates::{
    AffixDef, AreaTemplate, ClassTemplate, DeityTemplate, ExitTemplate, FactionDef, ItemTemplate,
    MobTemplate, PassiveDef, QuestDef, RaceTemplate, RecipeDef, RoomContent, RoomPortalTemplate,
    RoomTemplate, SetDef, ShopTemplate, StanceDef,
};
use oxide_core::SkillDef;
use rmcp::handler::server::wrapper::Parameters;

use crate::content;
use crate::context::HandlerContext;
use crate::params::*;

pub async fn list_areas(ctx: &HandlerContext<'_>) -> String {
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    crate::context::entity_list(
        &registry
            .areas
            .iter()
            .map(|(k, v)| (k.clone(), v.name.as_str()))
            .collect(),
        "Areas",
    )
}

pub async fn get_area(ctx: &HandlerContext<'_>, params: Parameters<IdParam>) -> String {
    let p = params.0;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.get_area(&p.id) {
        Some(area) => {
            let mut out = format!(
                "id: {}\nname: {}\ndescription: {}",
                p.id, area.name, area.description
            );
            let mut room_ids: Vec<&String> = area.rooms.keys().collect();
            room_ids.sort();
            out.push_str(&format!("\nrooms ({}):", room_ids.len()));
            for rid in room_ids {
                out.push_str(&format!(" {rid}"));
            }
            if let Some(ref lr) = area.level_range {
                out.push_str(&format!("\nlevel_range: {}-{}", lr[0], lr[1]));
            }
            if !area.flags.is_empty() {
                out.push_str(&format!("\nflags: {}", area.flags.join(", ")));
            }
            if let Some(ref zone) = area.weather_zone {
                out.push_str(&format!("\nweather_zone: {zone}"));
            }
            if area.no_weather {
                out.push_str("\nno_weather: true");
            }
            if let Some(ref interval) = area.reset_interval {
                out.push_str(&format!("\nreset_interval: {}s", interval.secs));
            }
            if let Some(ref credits) = area.credits {
                out.push_str(&format!("\ncredits: {credits}"));
            }
            if !area.spawns.is_empty() {
                out.push_str(&format!("\nspawns ({}):", area.spawns.len()));
                for sp in &area.spawns {
                    out.push_str(&format!("\n  {} -> {}", sp.label, sp.room));
                }
            }
            out
        }
        None => format!("Error: area '{}' not found", p.id),
    }
}

/// Convert a dotted area ID (e.g. `vale.sewers`) into its relative directory
/// under `content_path` (`areas/vale/areas/sewers`), validating every segment.
fn area_rel_dir_from_id(id: &str) -> Result<String, String> {
    if id.is_empty() {
        return Err("ID must not be empty".to_string());
    }
    let mut segments = Vec::new();
    for seg in id.split('.') {
        if seg.is_empty() {
            return Err(format!("area ID '{id}' contains an empty segment"));
        }
        content::validate_content_id(seg)?;
        segments.push(seg);
    }
    Ok(format!("areas/{}", segments.join("/areas/")))
}

/// Derive dotted area ID from a relative `areas/.../area.toml` path.
fn area_id_from_rel_path(rel_path: &str) -> Option<String> {
    let inner = rel_path
        .strip_prefix("areas/")?
        .strip_suffix("/area.toml")?;
    Some(inner.split("/areas/").collect::<Vec<_>>().join("."))
}

/// Resolve the server-relative `area.toml` path and full `areas/` file list.
async fn list_and_find_area(
    ctx: &HandlerContext<'_>,
    area_id: &str,
) -> Result<(Vec<String>, Option<String>), String> {
    let files = ctx.list_online_files(Some("areas")).await?;
    let found = files
        .iter()
        .find(|p| area_id_from_rel_path(p).as_deref() == Some(area_id))
        .cloned();
    Ok((files, found))
}

pub async fn create_area(ctx: &HandlerContext<'_>, params: Parameters<CreateAreaParams>) -> String {
    let p = params.0;
    if let Err(e) = ctx.validate_id(&p.id) {
        return format!("Error: {e}");
    }
    let area_rel_dir = match area_rel_dir_from_id(&p.id) {
        Ok(d) => d,
        Err(e) => return format!("Error: {e}"),
    };

    let local_area_id = p.id.rsplit('.').next().unwrap_or(&p.id).to_string();

    // Build metadata-only area.toml (for sub-areas like `vale.sewers`, the
    // on-disk `area.toml` stores the leaf ID `sewers` because `load_areas_recursive`
    // prefixes parent area IDs).
    let area = AreaTemplate {
        id: local_area_id,
        name: p.name,
        description: p.description.unwrap_or_default(),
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
    let area_raw = match toml::to_string_pretty(&area) {
        Ok(s) => s,
        Err(e) => return format!("Error: failed to serialize area: {e}"),
    };
    let area_str = content::stamp_format_version(&area_raw);

    // Build starter room file
    let room = RoomTemplate {
        id: "start".to_string(),
        area: p.id.clone(),
        name: "Starting Room".to_string(),
        description: String::new(),
        exits: HashMap::new(),
        portals: Vec::new(),
        flags: Vec::new(),
        content: RoomContent::default(),
        allow_revive: false,
        no_weather: false,
        exclude_weather: Vec::new(),
        additional_weather: HashMap::new(),
        z: None,
        sector: None,
        script: None,
        params: HashMap::new(),
    };
    let room_raw = match toml::to_string_pretty(&room) {
        Ok(s) => s,
        Err(e) => return format!("Error: failed to serialize starter room: {e}"),
    };
    let room_str = content::stamp_format_version(&room_raw);

    if ctx.has_creds() {
        let (files, existing) = match list_and_find_area(ctx, &p.id).await {
            Ok(v) => v,
            Err(e) => return format!("Error: {e}"),
        };
        if existing.is_some() {
            return format!(
                "Error: area '{}' already exists; use update_template to modify it",
                p.id
            );
        }
        if let Some((parent_id, _)) = p.id.rsplit_once('.') {
            if !files
                .iter()
                .any(|f| area_id_from_rel_path(f).as_deref() == Some(parent_id))
            {
                return format!("Error: parent area '{parent_id}' not found");
            }
        }
        let area_rel = format!("{area_rel_dir}/area.toml");
        let room_rel = format!("{area_rel_dir}/rooms/start.toml");
        if let Err(e) = ctx.write_online_file(&area_rel, &area_str).await {
            return format!("Error: {e}");
        }
        if let Err(e) = ctx.write_online_file(&room_rel, &room_str).await {
            return format!("Error: {e}");
        }
        return format!("Created area '{}'", p.id);
    }

    let area_dir = ctx.content_path().join(&area_rel_dir);
    if let Err(e) = ctx.validate_and_contain(&p.id, &area_dir) {
        return format!("Error: {e}");
    }
    let (_, file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    if let Some((parent_id, _)) = p.id.rsplit_once('.') {
        if file_map
            .get("areas")
            .and_then(|m| m.get(parent_id))
            .is_none()
        {
            return format!("Error: parent area '{parent_id}' not found");
        }
    }
    if area_dir.join("area.toml").exists()
        || file_map.get("areas").and_then(|m| m.get(&p.id)).is_some()
    {
        return format!(
            "Error: area '{}' already exists; use update_template to modify it",
            p.id
        );
    }
    if let Err(e) = fs::create_dir_all(area_dir.join("rooms"))
        .and_then(|_| fs::create_dir_all(area_dir.join("areas")))
    {
        return format!("Error: failed to create area directories: {e}");
    }
    if let Err(e) = fs::write(area_dir.join("area.toml"), &area_str) {
        return format!("Error: failed to write area: {e}");
    }
    if let Err(e) = fs::write(area_dir.join("rooms").join("start.toml"), &room_str) {
        return format!("Error: failed to write starter room: {e}");
    }

    format!("Created area '{}'", p.id)
}

pub async fn delete_area(ctx: &HandlerContext<'_>, params: Parameters<DeleteIdParam>) -> String {
    let p = params.0;
    if !p.confirm {
        return "Error: This is a destructive operation. Set `confirm` to true to proceed."
            .to_string();
    }
    if let Err(e) = ctx.validate_id(&p.id) {
        return format!("Error: {e}");
    }

    if ctx.has_creds() {
        let (files, area_rel) = match list_and_find_area(ctx, &p.id).await {
            Ok(v) => v,
            Err(e) => return format!("Error: {e}"),
        };
        let Some(area_rel) = area_rel else {
            return format!("Error: area '{}' not found", p.id);
        };
        let mut to_delete: Vec<String> =
            if let Some(prefix_dir) = area_rel.strip_suffix("/area.toml") {
                let dir_prefix = format!("{prefix_dir}/");
                files
                    .into_iter()
                    .filter(|f| f.starts_with(&dir_prefix))
                    .collect()
            } else {
                vec![area_rel]
            };
        // Delete child files (rooms/sub-areas) before area.toml in one atomic batch.
        to_delete.sort_by(|a, b| b.cmp(a));
        if let Err(e) = ctx.delete_online_files_batch(&to_delete).await {
            return format!("Error: {e}");
        }
        return format!("Deleted area '{}'", p.id);
    }

    let (_, file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    let area_path = match file_map.get("areas").and_then(|m| m.get(&p.id)) {
        Some(p) => p.clone(),
        None => return format!("Error: area '{}' not found", p.id),
    };
    if let Err(e) = oxide_core::content::assert_within_content_dir(ctx.content_path(), &area_path) {
        return format!("Error: {e}");
    }

    // If it's a subdirectory-format area, delete the whole directory.
    // If it's a flat file, just delete the file.
    if area_path.file_name().is_some_and(|n| n == "area.toml") {
        let parent_dir = match area_path.parent() {
            Some(path) => path,
            None => return "Error: invalid area path".to_string(),
        };
        if let Err(e) = fs::remove_dir_all(parent_dir) {
            return format!("Error: failed to delete area directory: {e}");
        }
    } else if let Err(e) = fs::remove_file(&area_path) {
        return format!("Error: failed to delete {}: {e}", area_path.display());
    }

    format!("Deleted area '{}'", p.id)
}

pub async fn list_rooms(ctx: &HandlerContext<'_>, params: Parameters<AreaIdParam>) -> String {
    let p = params.0;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.get_area(&p.area_id) {
        Some(area) => {
            let mut ids: Vec<&String> = area.rooms.keys().collect();
            ids.sort();
            let mut out = format!("Rooms in '{}':\n", p.area_id);
            for id in ids {
                let room = &area.rooms[id];
                out.push_str(&format!("  {id}: {}\n", room.name));
            }
            out.trim().to_string()
        }
        None => format!("Error: area '{}' not found", p.area_id),
    }
}

pub async fn get_room(ctx: &HandlerContext<'_>, params: Parameters<RoomIdParam>) -> String {
    let p = params.0;
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    match registry.get_room(&p.area_id, &p.room_id) {
        Some(room) => {
            let mut out = format!(
                "room_id: {}\nname: {}\ndescription: {}",
                p.room_id, room.name, room.description
            );
            if !room.exits.is_empty() {
                out.push_str("\nexits:");
                let mut dirs: Vec<&String> = room.exits.keys().collect();
                dirs.sort();
                for dir in dirs {
                    out.push_str(&format!("\n  {dir}: {}", room.exits[dir].dest()));
                }
            }
            if !room.portals.is_empty() {
                out.push_str("\nportals:");
                for portal in &room.portals {
                    out.push_str(&format!(
                        "\n  {} -> {}: {}",
                        portal.keyword, portal.dest, portal.description
                    ));
                    if let Some(ref rd) = portal.room_desc {
                        out.push_str(&format!(" (room_desc: {rd})"));
                    }
                    if !portal.flags.is_empty() {
                        out.push_str(&format!(" [{}]", portal.flags.join(", ")));
                    }
                }
            }
            if !room.allow_revive {
                out.push_str("\nallow_revive: false");
            }
            if room.no_weather {
                out.push_str("\nno_weather: true");
            }
            if !room.content.mobs.is_empty() {
                out.push_str("\nmob spawns:");
                for mob in &room.content.mobs {
                    out.push_str(&format!("\n  {} x{}", mob.template_id, mob.count));
                    if let Some(secs) = mob.respawn_secs {
                        out.push_str(&format!(" (respawn {secs}s)"));
                    }
                }
            }
            if !room.content.items.is_empty() {
                out.push_str("\nitem spawns:");
                for item in &room.content.items {
                    out.push_str(&format!("\n  {} x{}", item.template_id, item.count));
                }
            }
            if !room.flags.is_empty() {
                out.push_str(&format!("\nflags: {}", room.flags.join(", ")));
            }
            out
        }
        None => format!(
            "Error: room '{}' not found in area '{}'",
            p.room_id, p.area_id
        ),
    }
}

pub async fn create_room(ctx: &HandlerContext<'_>, params: Parameters<CreateRoomParams>) -> String {
    let p = params.0;
    let area_id = &p.area_id;
    let room_id = &p.room_id;
    if let Err(e) = ctx.validate_id(area_id) {
        return format!("Error: {e}");
    }
    if let Err(e) = ctx.validate_id(room_id) {
        return format!("Error: {e}");
    }

    let room = RoomTemplate {
        id: room_id.clone(),
        area: area_id.clone(),
        name: p.name,
        description: String::new(),
        exits: HashMap::new(),
        portals: Vec::new(),
        flags: Vec::new(),
        content: RoomContent::default(),
        allow_revive: false,
        no_weather: false,
        exclude_weather: Vec::new(),
        additional_weather: HashMap::new(),
        z: None,
        sector: p.sector,
        script: None,
        params: HashMap::new(),
    };
    let room_raw = match toml::to_string_pretty(&room) {
        Ok(s) => s,
        Err(e) => return format!("Error: failed to serialize room: {e}"),
    };
    let room_str = content::stamp_format_version(&room_raw);

    if ctx.has_creds() {
        let (files, area_rel) = match list_and_find_area(ctx, area_id).await {
            Ok(v) => v,
            Err(e) => return format!("Error: {e}"),
        };
        let Some(area_dir_rel) = area_rel
            .as_deref()
            .and_then(|r| r.strip_suffix("/area.toml"))
        else {
            return format!("Error: area '{area_id}' not found");
        };
        let room_rel = format!("{area_dir_rel}/rooms/{room_id}.toml");
        if files.iter().any(|f| f == &room_rel) {
            return format!(
                "Error: room '{}' already exists in area '{}'",
                room_id, area_id
            );
        }
        return match ctx.write_online_file(&room_rel, &room_str).await {
            Ok(()) => format!("Created room '{}' in area '{}'", room_id, area_id),
            Err(e) => format!("Error: {e}"),
        };
    }

    let (_, file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    let area_dir = match content::area_dir_from_file(&file_map, area_id) {
        Ok(d) => d,
        Err(e) => return format!("Error: {e}"),
    };

    let room_path = area_dir.join("rooms").join(format!("{room_id}.toml"));
    if let Err(e) = ctx.validate_and_contain(room_id, &room_path) {
        return format!("Error: {e}");
    }
    if room_path.exists() {
        return format!(
            "Error: room '{}' already exists in area '{}'",
            room_id, area_id
        );
    }
    let Some(room_parent) = room_path.parent() else {
        return "Error: invalid room path".to_string();
    };
    if let Err(e) = fs::create_dir_all(room_parent).and_then(|_| fs::write(&room_path, &room_str)) {
        return format!("Error: failed to write {}: {e}", room_path.display());
    }
    format!("Created room '{}' in area '{}'", room_id, area_id)
}

pub async fn delete_room(ctx: &HandlerContext<'_>, params: Parameters<DeleteRoomParam>) -> String {
    let p = params.0;
    if !p.confirm {
        return "Error: This is a destructive operation. Set `confirm` to true to proceed."
            .to_string();
    }
    if let Err(e) = ctx.validate_id(&p.area_id) {
        return format!("Error: {e}");
    }
    if let Err(e) = ctx.validate_id(&p.room_id) {
        return format!("Error: {e}");
    }

    if ctx.has_creds() {
        let (files, area_rel) = match list_and_find_area(ctx, &p.area_id).await {
            Ok(v) => v,
            Err(e) => return format!("Error: {e}"),
        };
        let room_rel = area_rel
            .as_deref()
            .and_then(|r| r.strip_suffix("/area.toml"))
            .map(|dir| format!("{dir}/rooms/{}.toml", p.room_id))
            .filter(|candidate| files.iter().any(|f| f == candidate));
        let Some(rel) = room_rel else {
            return format!(
                "Error: room '{}' not found in area '{}'",
                p.room_id, p.area_id
            );
        };
        return match ctx.delete_online_file(&rel).await {
            Ok(()) => format!("Deleted room '{}' from area '{}'", p.room_id, p.area_id),
            Err(e) => format!("Error: {e}"),
        };
    }

    let (_, file_map) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    let room_key = format!("{}:{}", p.area_id, p.room_id);
    let room_path = match file_map.get("rooms").and_then(|m| m.get(&room_key)) {
        Some(p) => p.clone(),
        None => {
            return format!(
                "Error: room '{}' not found in area '{}'",
                p.room_id, p.area_id
            )
        }
    };

    if let Err(e) = fs::remove_file(&room_path) {
        return format!("Error: failed to delete {}: {e}", room_path.display());
    }
    format!("Deleted room '{}' from area '{}'", p.room_id, p.area_id)
}

enum RoomLocation {
    Online(String),
    Local(std::path::PathBuf),
}

async fn load_room_toml(
    ctx: &HandlerContext<'_>,
    area_id: &str,
    room_id: &str,
) -> Result<(RoomLocation, String), String> {
    if ctx.has_creds() {
        let (files, area_rel) = list_and_find_area(ctx, area_id).await?;
        let Some(rel) = area_rel
            .as_deref()
            .and_then(|r| r.strip_suffix("/area.toml"))
            .map(|dir| format!("{dir}/rooms/{room_id}.toml"))
            .filter(|candidate| files.iter().any(|f| f == candidate))
        else {
            return Err(format!("room '{room_id}' not found in area '{area_id}'"));
        };
        let content = ctx.read_online_file(&rel).await?;
        Ok((RoomLocation::Online(rel), content))
    } else {
        let (_, file_map) = ctx.load().await?;
        let room_key = format!("{area_id}:{room_id}");
        let room_path = file_map
            .get("rooms")
            .and_then(|m| m.get(&room_key))
            .cloned()
            .ok_or_else(|| format!("room '{room_id}' not found in area '{area_id}'"))?;
        let content = fs::read_to_string(&room_path)
            .map_err(|e| format!("failed to read {}: {e}", room_path.display()))?;
        Ok((RoomLocation::Local(room_path), content))
    }
}

async fn write_room_toml(
    ctx: &HandlerContext<'_>,
    loc: &RoomLocation,
    out: &str,
) -> Result<(), String> {
    match loc {
        RoomLocation::Online(rel) => ctx.write_online_file(rel, out).await,
        RoomLocation::Local(path) => {
            fs::write(path, out).map_err(|e| format!("failed to write {}: {e}", path.display()))
        }
    }
}

async fn room_exists(
    ctx: &HandlerContext<'_>,
    area_id: &str,
    room_id: &str,
) -> Result<bool, String> {
    if ctx.has_creds() {
        let (files, area_rel) = list_and_find_area(ctx, area_id).await?;
        Ok(area_rel
            .as_deref()
            .and_then(|r| r.strip_suffix("/area.toml"))
            .map(|dir| format!("{dir}/rooms/{room_id}.toml"))
            .is_some_and(|candidate| files.iter().any(|f| f == &candidate)))
    } else {
        let (_, file_map) = ctx.load().await?;
        let room_key = format!("{area_id}:{room_id}");
        Ok(file_map
            .get("rooms")
            .and_then(|m| m.get(&room_key))
            .is_some())
    }
}

pub async fn link_rooms(ctx: &HandlerContext<'_>, params: Parameters<LinkRoomsParams>) -> String {
    let p = params.0;
    let Some(dir) = oxide_core::Direction::try_from(&p.direction) else {
        return format!(
            "Error: invalid direction '{}'; valid directions: north, south, east, west, northeast, northwest, southeast, southwest, up, down",
            p.direction
        );
    };
    let dir_key = dir.long_name().to_string();

    match room_exists(ctx, &p.to_area, &p.to_room).await {
        Ok(true) => {}
        Ok(false) => {
            return format!(
                "Error: destination room '{}' not found in area '{}'",
                p.to_room, p.to_area
            );
        }
        Err(e) => return format!("Error: {e}"),
    }

    let (loc, room_content) = match load_room_toml(ctx, &p.area_id, &p.from_room).await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };

    let mut room: RoomTemplate =
        match oxide_core::content_version::parse_versioned_toml("rooms", &room_content) {
            Ok(r) => r,
            Err(e) => return format!("Error: failed to parse room: {e}"),
        };

    // Parse and validate the destination room BEFORE writing the source room so
    // bidirectional link_rooms never leaves a half-linked exit on error.
    let rev_plan = if p.bidirectional == Some(true) {
        let (dest_loc, dest_content) = match load_room_toml(ctx, &p.to_area, &p.to_room).await {
            Ok(v) => v,
            Err(e) => return format!("Error: {e}"),
        };
        let mut dest_room: RoomTemplate =
            match oxide_core::content_version::parse_versioned_toml("rooms", &dest_content) {
                Ok(r) => r,
                Err(e) => return format!("Error: failed to parse destination room: {e}"),
            };
        let rev_dir = dir.opposite().long_name().to_string();
        let rev_dest = format!("{}:{}", p.area_id, p.from_room);
        dest_room
            .exits
            .insert(rev_dir.clone(), ExitTemplate::Simple(rev_dest));
        let dest_raw = match toml::to_string_pretty(&dest_room) {
            Ok(out) => out,
            Err(e) => return format!("Error: failed to serialize destination room: {e}"),
        };
        let dest_out = content::stamp_format_version(&dest_raw);
        Some((dest_loc, dest_out, rev_dir))
    } else {
        None
    };

    let dest = format!("{}:{}", p.to_area, p.to_room);
    room.exits
        .insert(dir_key.clone(), ExitTemplate::Simple(dest));
    let raw = match toml::to_string_pretty(&room) {
        Ok(out) => out,
        Err(e) => return format!("Error: failed to serialize room: {e}"),
    };
    let out = content::stamp_format_version(&raw);

    if let Err(e) = write_room_toml(ctx, &loc, &out).await {
        return format!("Error: {e}");
    }

    if let Some((dest_loc, dest_out, rev_dir)) = rev_plan {
        if let Err(e) = write_room_toml(ctx, &dest_loc, &dest_out).await {
            return format!("Error: {e}");
        }
        return format!(
            "Linked {} -> {}:{} via {}.{} (and reverse {})",
            p.from_room, p.to_area, p.to_room, p.area_id, dir_key, rev_dir
        );
    }

    format!(
        "Linked {} -> {}:{} via {}.{}",
        p.from_room, p.to_area, p.to_room, p.area_id, dir_key
    )
}

pub async fn add_portal(ctx: &HandlerContext<'_>, params: Parameters<AddPortalParams>) -> String {
    let p = params.0;
    if p.keyword.trim().is_empty() || p.dest.trim().is_empty() {
        return "Error: 'keyword' and 'dest' must not be empty".to_string();
    }
    let (dest_area, dest_room) = match p.dest.split_once(':') {
        Some((a, r)) if !a.is_empty() && !r.is_empty() => (a, r),
        _ => (p.area_id.as_str(), p.dest.as_str()),
    };
    match room_exists(ctx, dest_area, dest_room).await {
        Ok(true) => {}
        Ok(false) => {
            return format!(
                "Error: destination room '{}' not found in area '{}'",
                dest_room, dest_area
            );
        }
        Err(e) => return format!("Error: {e}"),
    }

    let (loc, room_content) = match load_room_toml(ctx, &p.area_id, &p.room_id).await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    let mut room: RoomTemplate =
        match oxide_core::content_version::parse_versioned_toml("rooms", &room_content) {
            Ok(r) => r,
            Err(e) => return format!("Error: failed to parse room: {e}"),
        };
    if room
        .portals
        .iter()
        .any(|existing| existing.keyword.eq_ignore_ascii_case(&p.keyword))
    {
        return format!(
            "Error: portal '{}' already exists in room {}/{}",
            p.keyword, p.area_id, p.room_id
        );
    }
    room.portals.push(RoomPortalTemplate {
        keyword: p.keyword.clone(),
        dest: p.dest.clone(),
        description: p.description.unwrap_or_default(),
        room_desc: p.room_desc,
        flags: p.flags.unwrap_or_default(),
    });
    let raw = match toml::to_string_pretty(&room) {
        Ok(out) => out,
        Err(e) => return format!("Error: failed to serialize room: {e}"),
    };
    let out = content::stamp_format_version(&raw);
    if let Err(e) = write_room_toml(ctx, &loc, &out).await {
        return format!("Error: {e}");
    }
    format!(
        "Added portal '{}' -> '{}' to room {}/{}",
        p.keyword, p.dest, p.area_id, p.room_id
    )
}

pub async fn remove_portal(
    ctx: &HandlerContext<'_>,
    params: Parameters<RemovePortalParams>,
) -> String {
    let p = params.0;
    let (loc, room_content) = match load_room_toml(ctx, &p.area_id, &p.room_id).await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    let mut room: RoomTemplate =
        match oxide_core::content_version::parse_versioned_toml("rooms", &room_content) {
            Ok(r) => r,
            Err(e) => return format!("Error: failed to parse room: {e}"),
        };
    let Some(pos) = room
        .portals
        .iter()
        .position(|existing| existing.keyword.eq_ignore_ascii_case(&p.keyword))
    else {
        return format!(
            "Error: portal '{}' not found in room {}/{}",
            p.keyword, p.area_id, p.room_id
        );
    };
    room.portals.remove(pos);
    let raw = match toml::to_string_pretty(&room) {
        Ok(out) => out,
        Err(e) => return format!("Error: failed to serialize room: {e}"),
    };
    let out = content::stamp_format_version(&raw);
    if let Err(e) = write_room_toml(ctx, &loc, &out).await {
        return format!("Error: {e}");
    }
    format!(
        "Removed portal '{}' from room {}/{}",
        p.keyword, p.area_id, p.room_id
    )
}

pub async fn update_room(
    ctx: &HandlerContext<'_>,
    params: Parameters<UpdateRoomFieldsParams>,
) -> String {
    let p = params.0;
    update_room_fields(ctx, &p.area_id, &p.room_id, &p.fields).await
}

fn patch_value<T: serde::Serialize + serde::de::DeserializeOwned>(
    category: &str,
    raw_toml: &str,
    fields: &serde_json::Map<String, serde_json::Value>,
) -> Result<T, String> {
    let parsed: T = oxide_core::content_version::parse_versioned_toml(category, raw_toml)
        .map_err(|e| format!("failed to parse {category}: {e}"))?;
    let mut json_val =
        serde_json::to_value(&parsed).map_err(|e| format!("failed to convert to JSON: {e}"))?;
    if let Some(obj) = json_val.as_object_mut() {
        for (key, value) in fields {
            obj.insert(key.clone(), value.clone());
        }
    }
    serde_json::from_value(json_val)
        .map_err(|e| format!("failed to deserialize {category} after patch: {e}"))
}

fn patch_typed_template<T: serde::Serialize + serde::de::DeserializeOwned>(
    category: &str,
    raw_toml: &str,
    fields: &serde_json::Map<String, serde_json::Value>,
) -> Result<String, String> {
    let patched: T = patch_value(category, raw_toml, fields)?;
    let raw = toml::to_string_pretty(&patched)
        .map_err(|e| format!("failed to serialize {category}: {e}"))?;
    Ok(content::stamp_format_version(&raw))
}

pub async fn update_template(
    ctx: &HandlerContext<'_>,
    params: Parameters<UpdateFieldsParams>,
) -> String {
    let p = params.0;
    if p.category == "rooms" {
        return "Error: use update_room for room fields".to_string();
    }

    let (online_rel, local_path, content) = if ctx.has_creds() {
        if let Err(e) = ctx.validate_id(&p.category) {
            return format!("Error: {e}");
        }
        if let Err(e) = ctx.validate_id(&p.id) {
            return format!("Error: {e}");
        }
        let rel = if p.category == "areas" {
            let (_, area_rel) = match list_and_find_area(ctx, &p.id).await {
                Ok(v) => v,
                Err(e) => return format!("Error: {e}"),
            };
            match area_rel {
                Some(r) => r,
                None => return format!("Error: area '{}' not found on disk", p.id),
            }
        } else {
            format!("{}/{}.toml", p.category, p.id)
        };
        let content = match ctx.read_online_file(&rel).await {
            Ok(c) => c,
            Err(e) => return format!("Error: {e}"),
        };
        (Some(rel), None, content)
    } else {
        let (_, file_map) = match ctx.load().await {
            Ok(v) => v,
            Err(e) => return format!("Error: {e}"),
        };
        let path = match content::find_file(&file_map, &p.category, &p.id) {
            Ok(p) => p,
            Err(e) => {
                // If `load_registry` skipped the file (e.g., unsupported future
                // `format_version` or syntax error), still locate it on disk so
                // `parse_versioned_toml` surfaces the real error instead of
                // reporting "not found".
                let candidate = if p.category == "areas" {
                    area_rel_dir_from_id(&p.id)
                        .ok()
                        .map(|rel| ctx.content_path().join(rel).join("area.toml"))
                } else if ctx.validate_id(&p.category).is_ok() && ctx.validate_id(&p.id).is_ok() {
                    Some(
                        ctx.content_path()
                            .join(&p.category)
                            .join(format!("{}.toml", p.id)),
                    )
                } else {
                    None
                };
                match candidate {
                    Some(cand)
                        if cand.exists() && ctx.validate_and_contain(&p.id, &cand).is_ok() =>
                    {
                        cand
                    }
                    _ => return format!("Error: {e}"),
                }
            }
        };
        let content = match fs::read_to_string(&path) {
            Ok(c) => c,
            Err(e) => return format!("Error: failed to read {}: {e}", path.display()),
        };
        (None, Some(path), content)
    };

    if p.category == "areas" {
        let t: AreaTemplate = match patch_value("areas", &content, &p.fields) {
            Ok(t) => t,
            Err(e) => return format!("Error: {e}"),
        };
        let rooms = t.rooms.clone();
        let mut meta = t;
        meta.rooms = HashMap::new();
        let meta_raw = match toml::to_string_pretty(&meta) {
            Ok(s) => s,
            Err(e) => return format!("Error: failed to serialize area: {e}"),
        };
        let meta_str = content::stamp_format_version(&meta_raw);
        for room_id in rooms.keys() {
            if let Err(e) = ctx.validate_id(room_id) {
                return format!("Error: invalid room ID '{room_id}': {e}");
            }
        }
        if let Some(ref rel) = online_rel {
            let area_dir_rel = rel.trim_end_matches("/area.toml");
            if let Err(e) = ctx.write_online_file(rel, &meta_str).await {
                return format!("Error: {e}");
            }
            for (room_id, room) in &rooms {
                let room_raw = match toml::to_string_pretty(room) {
                    Ok(s) => s,
                    Err(e) => return format!("Error: failed to serialize room {room_id}: {e}"),
                };
                let room_str = content::stamp_format_version(&room_raw);
                let room_rel = format!("{area_dir_rel}/rooms/{room_id}.toml");
                if let Err(e) = ctx.write_online_file(&room_rel, &room_str).await {
                    return format!("Error: {e}");
                }
            }
        } else if let Some(ref path) = local_path {
            let area_dir = match path.parent() {
                Some(d) => d.to_path_buf(),
                None => return "Error: area path has no parent".to_string(),
            };
            let rooms_dir = area_dir.join("rooms");
            if let Err(e) = fs::create_dir_all(&rooms_dir) {
                return format!("Error: failed to create rooms dir: {e}");
            }
            if let Err(e) = fs::write(area_dir.join("area.toml"), &meta_str) {
                return format!("Error: failed to write area.toml: {e}");
            }
            for (room_id, room) in &rooms {
                let room_raw = match toml::to_string_pretty(room) {
                    Ok(s) => s,
                    Err(e) => return format!("Error: failed to serialize room {room_id}: {e}"),
                };
                let room_str = content::stamp_format_version(&room_raw);
                let room_path = area_dir.join("rooms").join(format!("{room_id}.toml"));
                if let Err(e) = ctx.validate_and_contain(room_id, &room_path) {
                    return format!("Error: {e}");
                }
                if let Err(e) = fs::write(&room_path, &room_str) {
                    return format!("Error: failed to write {room_id}: {e}");
                }
            }
        }
        return format!(
            "Updated {} field(s) on {}/{}",
            p.fields.len(),
            p.category,
            p.id
        );
    }

    let out = match match p.category.as_str() {
        "mobs" => patch_typed_template::<MobTemplate>("mobs", &content, &p.fields),
        "items" => patch_typed_template::<ItemTemplate>("items", &content, &p.fields),
        "races" => patch_typed_template::<RaceTemplate>("races", &content, &p.fields),
        "classes" => patch_typed_template::<ClassTemplate>("classes", &content, &p.fields),
        "skills" => patch_typed_template::<SkillDef>("skills", &content, &p.fields),
        "skill_groups" => patch_typed_template::<oxide_core::templates::SkillGroupDef>(
            "skill_groups",
            &content,
            &p.fields,
        ),
        "stances" => patch_typed_template::<StanceDef>("stances", &content, &p.fields),
        "sets" => patch_typed_template::<SetDef>("sets", &content, &p.fields),
        "affixes" => patch_typed_template::<AffixDef>("affixes", &content, &p.fields),
        "passives" => patch_typed_template::<PassiveDef>("passives", &content, &p.fields),
        "shops" => patch_typed_template::<ShopTemplate>("shops", &content, &p.fields),
        "deities" => patch_typed_template::<DeityTemplate>("deities", &content, &p.fields),
        "quests" => patch_typed_template::<QuestDef>("quests", &content, &p.fields),
        "factions" => patch_typed_template::<FactionDef>("factions", &content, &p.fields),
        "recipes" => patch_typed_template::<RecipeDef>("recipes", &content, &p.fields),
        other => return format!("Error: unknown category '{other}'"),
    } {
        Ok(out) => out,
        Err(e) => return format!("Error: {e}"),
    };

    if let Some(rel) = online_rel {
        if let Err(e) = ctx.write_online_file(&rel, &out).await {
            return format!("Error: {e}");
        }
    } else if let Some(path) = local_path {
        if let Err(e) = fs::write(&path, &out) {
            return format!("Error: failed to write {}: {e}", path.display());
        }
    }
    format!(
        "Updated {} field(s) on {}/{}",
        p.fields.len(),
        p.category,
        p.id
    )
}

pub(crate) async fn update_room_fields(
    ctx: &HandlerContext<'_>,
    area_id: &str,
    room_id: &str,
    fields: &serde_json::Map<String, serde_json::Value>,
) -> String {
    let (loc, content) = match load_room_toml(ctx, area_id, room_id).await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    let out = match patch_typed_template::<RoomTemplate>("rooms", &content, fields) {
        Ok(out) => out,
        Err(e) => return format!("Error: {e}"),
    };
    if let Err(e) = write_room_toml(ctx, &loc, &out).await {
        return format!("Error: {e}");
    }
    format!(
        "Updated {} field(s) on room {}/{}",
        fields.len(),
        area_id,
        room_id
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_id_from_rel_path_handles_top_level_and_nested_subareas() {
        assert_eq!(
            area_id_from_rel_path("areas/starting_vale/area.toml").as_deref(),
            Some("starting_vale")
        );
        assert_eq!(
            area_id_from_rel_path("areas/starting_vale/areas/sewers/area.toml").as_deref(),
            Some("starting_vale.sewers")
        );
        assert_eq!(
            area_id_from_rel_path("areas/starting_vale/rooms/town_square.toml"),
            None
        );
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "oxide_mcp_areas_test_{tag}_{}_{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn create_area_refuses_overwrite_and_supports_dotted_subareas() {
        let dir = temp_dir("create_area");
        let pool = std::sync::Arc::new(tokio::sync::Mutex::new(None));
        let url = None;
        let key = None;
        let ctx = HandlerContext::new(&dir, &url, &key, &pool);

        let res1 = create_area(
            &ctx,
            Parameters(CreateAreaParams {
                id: "vale".to_string(),
                name: "The Vale".to_string(),
                description: Some("Original".to_string()),
            }),
        )
        .await;
        assert_eq!(res1, "Created area 'vale'");
        let area_toml = fs::read_to_string(dir.join("areas/vale/area.toml")).unwrap();
        assert!(area_toml.starts_with("format_version = 1"));

        let res_dup = create_area(
            &ctx,
            Parameters(CreateAreaParams {
                id: "vale".to_string(),
                name: "Wiped".to_string(),
                description: None,
            }),
        )
        .await;
        assert!(res_dup.starts_with("Error:"));
        assert!(res_dup.contains("already exists"));
        assert!(fs::read_to_string(dir.join("areas/vale/area.toml"))
            .unwrap()
            .contains("Original"));

        let res_sub = create_area(
            &ctx,
            Parameters(CreateAreaParams {
                id: "vale.sewers".to_string(),
                name: "Vale Sewers".to_string(),
                description: None,
            }),
        )
        .await;
        assert_eq!(res_sub, "Created area 'vale.sewers'");
        assert!(dir.join("areas/vale/areas/sewers/area.toml").exists());
        assert!(dir
            .join("areas/vale/areas/sewers/rooms/start.toml")
            .exists());

        let (reg, _) = ctx.load().await.unwrap();
        assert!(reg.areas.contains_key("vale"));
        assert!(reg.areas.contains_key("vale.sewers"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn portal_add_and_remove_round_trip() {
        let dir = temp_dir("portals");
        let pool = std::sync::Arc::new(tokio::sync::Mutex::new(None));
        let url = None;
        let key = None;
        let ctx = HandlerContext::new(&dir, &url, &key, &pool);

        let _ = create_area(
            &ctx,
            Parameters(CreateAreaParams {
                id: "hub".to_string(),
                name: "Hub".to_string(),
                description: None,
            }),
        )
        .await;

        let add_res = add_portal(
            &ctx,
            Parameters(AddPortalParams {
                area_id: "hub".to_string(),
                room_id: "start".to_string(),
                keyword: "mirror".to_string(),
                dest: "hub:start".to_string(),
                description: Some("A shimmering mirror".to_string()),
                room_desc: None,
                flags: Some(vec!["hidden".to_string()]),
            }),
        )
        .await;
        assert!(add_res.starts_with("Added portal"), "got: {add_res}");

        let (reg, _) = ctx.load().await.unwrap();
        let room = reg.get_room("hub", "start").unwrap();
        assert_eq!(room.portals.len(), 1);
        assert_eq!(room.portals[0].keyword, "mirror");
        assert_eq!(room.portals[0].dest, "hub:start");
        assert_eq!(room.portals[0].flags, vec!["hidden".to_string()]);

        let dup_res = add_portal(
            &ctx,
            Parameters(AddPortalParams {
                area_id: "hub".to_string(),
                room_id: "start".to_string(),
                keyword: "MIRROR".to_string(),
                dest: "hub:start".to_string(),
                description: None,
                room_desc: None,
                flags: None,
            }),
        )
        .await;
        assert!(dup_res.starts_with("Error:"));

        let rm_res = remove_portal(
            &ctx,
            Parameters(RemovePortalParams {
                area_id: "hub".to_string(),
                room_id: "start".to_string(),
                keyword: "mirror".to_string(),
            }),
        )
        .await;
        assert!(rm_res.starts_with("Removed portal"), "got: {rm_res}");

        let (reg2, _) = ctx.load().await.unwrap();
        assert!(reg2.get_room("hub", "start").unwrap().portals.is_empty());

        let rm_missing = remove_portal(
            &ctx,
            Parameters(RemovePortalParams {
                area_id: "hub".to_string(),
                room_id: "start".to_string(),
                keyword: "mirror".to_string(),
            }),
        )
        .await;
        assert!(rm_missing.starts_with("Error:"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn link_rooms_validates_direction_destination_and_bidirectional() {
        let dir = temp_dir("link_rooms");
        let pool = std::sync::Arc::new(tokio::sync::Mutex::new(None));
        let url = None;
        let key = None;
        let ctx = HandlerContext::new(&dir, &url, &key, &pool);

        let _ = create_area(
            &ctx,
            Parameters(CreateAreaParams {
                id: "town".to_string(),
                name: "Town".to_string(),
                description: None,
            }),
        )
        .await;
        let _ = create_room(
            &ctx,
            Parameters(CreateRoomParams {
                area_id: "town".to_string(),
                room_id: "inn".to_string(),
                name: "Inn".to_string(),
                sector: None,
            }),
        )
        .await;

        let bad_dir = link_rooms(
            &ctx,
            Parameters(LinkRoomsParams {
                area_id: "town".to_string(),
                from_room: "start".to_string(),
                direction: "sideways".to_string(),
                to_area: "town".to_string(),
                to_room: "inn".to_string(),
                bidirectional: None,
            }),
        )
        .await;
        assert!(bad_dir.starts_with("Error: invalid direction"));

        let missing_dest = link_rooms(
            &ctx,
            Parameters(LinkRoomsParams {
                area_id: "town".to_string(),
                from_room: "start".to_string(),
                direction: "north".to_string(),
                to_area: "town".to_string(),
                to_room: "nowhere".to_string(),
                bidirectional: None,
            }),
        )
        .await;
        assert!(missing_dest.starts_with("Error: destination room"));

        let ok = link_rooms(
            &ctx,
            Parameters(LinkRoomsParams {
                area_id: "town".to_string(),
                from_room: "start".to_string(),
                direction: "n".to_string(),
                to_area: "town".to_string(),
                to_room: "inn".to_string(),
                bidirectional: Some(true),
            }),
        )
        .await;
        assert!(ok.starts_with("Linked "), "got: {ok}");

        let (reg, _) = ctx.load().await.unwrap();
        assert_eq!(
            reg.get_room("town", "start").unwrap().exits["north"].dest(),
            "town:inn"
        );
        assert_eq!(
            reg.get_room("town", "inn").unwrap().exits["south"].dest(),
            "town:start"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn update_template_preserves_format_version_and_rejects_future_version() {
        let dir = temp_dir("update_template");
        let pool = std::sync::Arc::new(tokio::sync::Mutex::new(None));
        let url = None;
        let key = None;
        let ctx = HandlerContext::new(&dir, &url, &key, &pool);

        let mobs_dir = dir.join("mobs");
        fs::create_dir_all(&mobs_dir).unwrap();
        let mob_path = mobs_dir.join("slime.toml");
        fs::write(
            &mob_path,
            "format_version = 1\nid = \"slime\"\nname = \"Slime\"\ndescription = \"\"\nhealth = { current = 10, max = 10 }\n",
        )
        .unwrap();

        let mut fields = serde_json::Map::new();
        fields.insert(
            "name".to_string(),
            serde_json::Value::String("King Slime".to_string()),
        );
        let res = update_template(
            &ctx,
            Parameters(UpdateFieldsParams {
                category: "mobs".to_string(),
                id: "slime".to_string(),
                fields: fields.clone(),
            }),
        )
        .await;
        assert!(res.starts_with("Updated 1 field(s)"), "got: {res}");
        let updated = fs::read_to_string(&mob_path).unwrap();
        assert!(updated.starts_with("format_version = 1"));
        assert!(updated.contains("name = \"King Slime\""));

        fs::write(
            &mob_path,
            "format_version = 999\nid = \"slime\"\nname = \"Future Slime\"\ndescription = \"\"\nhealth = { current = 10, max = 10 }\n",
        )
        .unwrap();
        let res_future = update_template(
            &ctx,
            Parameters(UpdateFieldsParams {
                category: "mobs".to_string(),
                id: "slime".to_string(),
                fields,
            }),
        )
        .await;
        assert!(res_future.starts_with("Error:"), "got: {res_future}");
        assert!(res_future.contains("999"));

        let _ = fs::remove_dir_all(&dir);
    }
}
