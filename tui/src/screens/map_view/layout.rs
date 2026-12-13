//! Deterministic 3D BFS graph layout for Spade's Map View.
//!
//! Converts a single area's room graph into collision-free 3D grid coordinates
//! `(x, y, z)`, honoring explicit `room.z` overrides and `exit.distance` spans,
//! classifying edges, and collecting truly unconnected orphan rooms.

use std::collections::{HashMap, HashSet, VecDeque};

use oxide_core::templates::{ExitTemplate, TemplateRegistry};

/// 3D grid coordinate `(x, y, z)` where `+x` is east, `+y` is south, `+z` is up.
pub type Coord3 = (i32, i32, i32);

/// All 10 standard MUD directions in canonical traversal order.
pub const ALL_DIRS: [&str; 10] = [
    "north",
    "south",
    "east",
    "west",
    "northeast",
    "northwest",
    "southeast",
    "southwest",
    "up",
    "down",
];

/// The 8 planar (2D) directions on a single floor, paired with `(dx, dy)` and a
/// short chord-key hint for Quick-Dig.
pub const PLANAR_DIRS: [(&str, (i32, i32), char); 8] = [
    ("north", (0, -1), 'k'),
    ("south", (0, 1), 'j'),
    ("east", (1, 0), 'l'),
    ("west", (-1, 0), 'h'),
    ("northeast", (1, -1), 'u'),
    ("northwest", (-1, -1), 'y'),
    ("southeast", (1, 1), 'n'),
    ("southwest", (-1, 1), 'b'),
];

/// Normalize shorthand or full direction names to their canonical lowercase form.
pub fn normalize_dir(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "n" | "north" => "north".to_string(),
        "s" | "south" => "south".to_string(),
        "e" | "east" => "east".to_string(),
        "w" | "west" => "west".to_string(),
        "ne" | "northeast" => "northeast".to_string(),
        "nw" | "northwest" => "northwest".to_string(),
        "se" | "southeast" => "southeast".to_string(),
        "sw" | "southwest" => "southwest".to_string(),
        "u" | "up" => "up".to_string(),
        "d" | "down" => "down".to_string(),
        other => other.to_string(),
    }
}

/// Short uppercase display label for a direction (e.g. `"north"` -> `"N"`, `"northeast"` -> `"NE"`).
pub fn short_dir(dir: &str) -> String {
    match normalize_dir(dir).as_str() {
        "north" => "N".to_string(),
        "south" => "S".to_string(),
        "east" => "E".to_string(),
        "west" => "W".to_string(),
        "northeast" => "NE".to_string(),
        "northwest" => "NW".to_string(),
        "southeast" => "SE".to_string(),
        "southwest" => "SW".to_string(),
        "up" => "U".to_string(),
        "down" => "D".to_string(),
        other => other.to_string(),
    }
}

/// 3D grid offset `(dx, dy, dz)` for a canonical or shorthand direction.
pub fn dir_delta(dir: &str) -> Option<Coord3> {
    match normalize_dir(dir).as_str() {
        "north" => Some((0, -1, 0)),
        "south" => Some((0, 1, 0)),
        "east" => Some((1, 0, 0)),
        "west" => Some((-1, 0, 0)),
        "northeast" => Some((1, -1, 0)),
        "northwest" => Some((-1, -1, 0)),
        "southeast" => Some((1, 1, 0)),
        "southwest" => Some((-1, 1, 0)),
        "up" => Some((0, 0, 1)),
        "down" => Some((0, 0, -1)),
        _ => None,
    }
}

/// Opposite canonical direction for two-way linking/digging.
pub fn reverse_dir(dir: &str) -> String {
    match normalize_dir(dir).as_str() {
        "north" => "south".to_string(),
        "south" => "north".to_string(),
        "east" => "west".to_string(),
        "west" => "east".to_string(),
        "northeast" => "southwest".to_string(),
        "northwest" => "southeast".to_string(),
        "southeast" => "northwest".to_string(),
        "southwest" => "northeast".to_string(),
        "up" => "down".to_string(),
        "down" => "up".to_string(),
        other => other.to_string(),
    }
}

/// Resolve an exit or portal destination string (`"area:room"` or `"room"`) into `(area_id, room_id)`.
pub fn split_room_ref(dest: &str, default_area: &str) -> (String, String) {
    if let Some((a, r)) = dest.split_once(':') {
        (a.to_string(), r.to_string())
    } else {
        (default_area.to_string(), dest.to_string())
    }
}

/// A room placed on the 3D area map grid with summary badges for rendering.
#[derive(Debug, Clone)]
pub struct PlacedRoom {
    pub room_id: String,
    pub coord: Coord3,
    pub explicit_z: Option<i32>,
    pub is_orphan: bool,
    pub has_up: bool,
    pub has_down: bool,
    pub has_portal: bool,
    pub has_broken_exit: bool,
    pub is_spawn: bool,
    pub mob_count: usize,
    pub item_count: usize,
}

/// Semantic classification of an exit or portal edge on the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EdgeKind {
    Bidirectional,
    OneWay,
    Door {
        closed: bool,
        locked: bool,
        two_way: bool,
    },
    CrossArea,
    Broken,
    NonGrid,
    Portal {
        keyword: String,
        two_way: bool,
    },
}

/// Directed edge from a room in the active area to a destination room.
#[derive(Debug, Clone)]
pub struct MapEdge {
    pub from_room: String,
    pub to_area: String,
    pub to_room: String,
    pub dir: String,
    pub distance: u8,
    pub kind: EdgeKind,
}

/// Complete computed layout for a single area.
#[derive(Debug, Clone)]
pub struct AreaLayout {
    pub area_id: String,
    pub rooms: HashMap<String, PlacedRoom>,
    pub grid_index: HashMap<Coord3, String>,
    pub edges: Vec<MapEdge>,
    pub floors: Vec<i32>,
    pub orphans: Vec<String>,
}

impl AreaLayout {
    /// Returns all placed rooms on floor `z`, sorted deterministically by room ID.
    pub fn rooms_on_floor(&self, z: i32) -> Vec<&PlacedRoom> {
        let mut list: Vec<&PlacedRoom> = self.rooms.values().filter(|r| r.coord.2 == z).collect();
        list.sort_by(|a, b| a.room_id.cmp(&b.room_id));
        list
    }
}

/// Build a deterministic 3D BFS layout for `area_id` from `registry`.
pub fn build_area_layout(registry: &TemplateRegistry, area_id: &str) -> Option<AreaLayout> {
    let area = registry.areas.get(area_id)?;
    let mut rooms: HashMap<String, PlacedRoom> = HashMap::new();
    let mut grid_index: HashMap<Coord3, String> = HashMap::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut orphans: Vec<String> = Vec::new();

    if area.rooms.is_empty() {
        return Some(AreaLayout {
            area_id: area_id.to_string(),
            rooms,
            grid_index,
            edges: Vec::new(),
            floors: vec![0],
            orphans,
        });
    }

    let spawn_rooms: HashSet<&str> = area.spawns.iter().map(|s| s.room.as_str()).collect();

    let mut sorted_room_ids: Vec<String> = area.rooms.keys().cloned().collect();
    sorted_room_ids.sort();

    // Seed selection: unrestricted spawn room first, else any valid spawn, else alphabetically first room.
    let seed = area
        .spawns
        .iter()
        .find(|s| {
            s.allowed_classes.is_empty()
                && s.allowed_races.is_empty()
                && s.allowed_alignments.is_empty()
                && area.rooms.contains_key(&s.room)
        })
        .or_else(|| {
            area.spawns
                .iter()
                .find(|s| area.rooms.contains_key(&s.room))
        })
        .map(|s| s.room.clone())
        .unwrap_or_else(|| sorted_room_ids[0].clone());

    let seed_z = area.rooms.get(&seed).and_then(|r| r.z).unwrap_or(0);

    // Track rooms reachable via any portal or exit so portal-linked clusters aren't mislabeled as orphans.
    let mut has_any_connection: HashSet<String> = HashSet::new();
    for (rid, r) in &area.rooms {
        if !r.exits.is_empty() || !r.portals.is_empty() {
            has_any_connection.insert(rid.clone());
        }
        for ex in r.exits.values() {
            let (ta, tr) = split_room_ref(ex.dest(), area_id);
            if ta == area_id && area.rooms.contains_key(&tr) {
                has_any_connection.insert(tr);
            }
        }
        for p in &r.portals {
            let (ta, tr) = split_room_ref(&p.dest, area_id);
            if ta == area_id && area.rooms.contains_key(&tr) {
                has_any_connection.insert(tr);
            }
        }
    }

    // Pass 1: Primary directional BFS from seed.
    place_bfs_component(
        registry,
        area_id,
        &seed,
        (0, 0, seed_z),
        false,
        &spawn_rooms,
        &mut visited,
        &mut rooms,
        &mut grid_index,
    );

    // Pass 2: Remaining disconnected components (portal-linked sub-graphs and true orphans).
    // Note: Portals are NOT forced onto adjacent cells; each secondary component is placed cleanly
    // below the current bounding box on its own z (or 0), with `is_orphan` set only for isolated rooms.
    for candidate_id in &sorted_room_ids {
        if visited.contains(candidate_id) {
            continue;
        }
        let cand_z = area.rooms.get(candidate_id).and_then(|r| r.z).unwrap_or(0);
        let max_y = rooms.values().map(|r| r.coord.1).max().unwrap_or(0);
        let min_x = rooms.values().map(|r| r.coord.0).min().unwrap_or(0);
        let start_coord = find_nearest_free_on_plane(&grid_index, (min_x, max_y + 2, cand_z));

        let is_isolated = !has_any_connection.contains(candidate_id);
        let before: HashSet<String> = visited.clone();
        place_bfs_component(
            registry,
            area_id,
            candidate_id,
            start_coord,
            is_isolated,
            &spawn_rooms,
            &mut visited,
            &mut rooms,
            &mut grid_index,
        );
        if is_isolated {
            let mut newly_added: Vec<String> = visited.difference(&before).cloned().collect();
            newly_added.sort();
            orphans.extend(newly_added);
        }
    }

    // Collect floors sorted descending (highest Z first).
    let mut floor_set: HashSet<i32> = rooms.values().map(|r| r.coord.2).collect();
    if floor_set.is_empty() {
        floor_set.insert(0);
    }
    let mut floors: Vec<i32> = floor_set.into_iter().collect();
    floors.sort_by(|a, b| b.cmp(a));

    // Collect classified edges.
    let mut edges = Vec::new();
    for from_id in &sorted_room_ids {
        let Some(room) = area.rooms.get(from_id) else {
            continue;
        };
        let from_coord = rooms.get(from_id).map(|r| r.coord);

        let mut sorted_exits: Vec<(&String, &ExitTemplate)> = room.exits.iter().collect();
        sorted_exits.sort_by_key(|(d, _)| canonical_dir_rank(d));

        for (raw_dir, exit_tpl) in sorted_exits {
            let dir = normalize_dir(raw_dir);
            let dist = exit_tpl.distance();
            let (to_area, to_room) = split_room_ref(exit_tpl.dest(), area_id);
            let target_tmpl = registry
                .areas
                .get(&to_area)
                .and_then(|a| a.rooms.get(&to_room));

            let two_way = target_tmpl.is_some_and(|t| {
                t.exits.values().any(|rev_tpl| {
                    let (ra, rr) = split_room_ref(rev_tpl.dest(), &to_area);
                    ra == area_id && rr == *from_id
                })
            });

            let kind = if target_tmpl.is_none() {
                EdgeKind::Broken
            } else if to_area != area_id {
                EdgeKind::CrossArea
            } else if let ExitTemplate::Detailed {
                door: true,
                closed,
                locked,
                ..
            } = exit_tpl
            {
                EdgeKind::Door {
                    closed: *closed,
                    locked: *locked,
                    two_way,
                }
            } else if let (Some(fc), Some(tc), Some(delta)) = (
                from_coord,
                rooms.get(&to_room).map(|r| r.coord),
                dir_delta(&dir),
            ) {
                let d = dist as i32;
                let expected_xy = (fc.0 + delta.0 * d, fc.1 + delta.1 * d);
                let expected_z = target_tmpl.and_then(|t| t.z).unwrap_or(fc.2 + delta.2);
                if (expected_xy.0, expected_xy.1, expected_z) != tc {
                    EdgeKind::NonGrid
                } else if two_way {
                    EdgeKind::Bidirectional
                } else {
                    EdgeKind::OneWay
                }
            } else if two_way {
                EdgeKind::Bidirectional
            } else {
                EdgeKind::OneWay
            };

            edges.push(MapEdge {
                from_room: from_id.clone(),
                to_area,
                to_room,
                dir,
                distance: dist,
                kind,
            });
        }

        for portal in &room.portals {
            let (to_area, to_room) = split_room_ref(&portal.dest, area_id);
            let target_tmpl = registry
                .areas
                .get(&to_area)
                .and_then(|a| a.rooms.get(&to_room));
            let kind = if target_tmpl.is_none() {
                EdgeKind::Broken
            } else {
                let two_way = target_tmpl.is_some_and(|t| {
                    t.portals.iter().any(|rp| {
                        let (ra, rr) = split_room_ref(&rp.dest, &to_area);
                        ra == area_id && rr == *from_id
                    })
                });
                EdgeKind::Portal {
                    keyword: portal.keyword.clone(),
                    two_way,
                }
            };
            edges.push(MapEdge {
                from_room: from_id.clone(),
                to_area,
                to_room,
                dir: format!("portal:{}", portal.keyword),
                distance: 1,
                kind,
            });
        }
    }

    Some(AreaLayout {
        area_id: area_id.to_string(),
        rooms,
        grid_index,
        edges,
        floors,
        orphans,
    })
}

#[allow(clippy::too_many_arguments)]
fn place_bfs_component(
    registry: &TemplateRegistry,
    area_id: &str,
    seed_id: &str,
    seed_coord: Coord3,
    is_orphan: bool,
    spawn_rooms: &HashSet<&str>,
    visited: &mut HashSet<String>,
    rooms: &mut HashMap<String, PlacedRoom>,
    grid_index: &mut HashMap<Coord3, String>,
) {
    let Some(area) = registry.areas.get(area_id) else {
        return;
    };
    if !area.rooms.contains_key(seed_id) || visited.contains(seed_id) {
        return;
    }

    let mut queue = VecDeque::new();
    let placed_coord = find_nearest_free_on_plane(grid_index, seed_coord);
    visited.insert(seed_id.to_string());
    grid_index.insert(placed_coord, seed_id.to_string());
    if let Some(room_tmpl) = area.rooms.get(seed_id) {
        rooms.insert(
            seed_id.to_string(),
            build_placed_room(
                registry,
                area_id,
                seed_id,
                room_tmpl,
                placed_coord,
                is_orphan,
                spawn_rooms,
            ),
        );
    }
    queue.push_back((seed_id.to_string(), placed_coord));

    while let Some((curr_id, curr_coord)) = queue.pop_front() {
        let Some(curr_room) = area.rooms.get(&curr_id) else {
            continue;
        };

        let mut sorted_exits: Vec<(&String, &ExitTemplate)> = curr_room.exits.iter().collect();
        sorted_exits.sort_by_key(|(d, _)| canonical_dir_rank(d));

        for (raw_dir, exit_tpl) in sorted_exits {
            let dir = normalize_dir(raw_dir);
            let (dest_area, dest_room) = split_room_ref(exit_tpl.dest(), area_id);
            if dest_area != area_id
                || !area.rooms.contains_key(&dest_room)
                || visited.contains(&dest_room)
            {
                continue;
            }
            let Some(delta) = dir_delta(&dir) else {
                continue;
            };
            let Some(dest_tmpl) = area.rooms.get(&dest_room) else {
                continue;
            };
            let dist = exit_tpl.distance() as i32;
            let target_z = dest_tmpl.z.unwrap_or(curr_coord.2 + delta.2 * dist);
            let desired = (
                curr_coord.0 + delta.0 * dist,
                curr_coord.1 + delta.1 * dist,
                target_z,
            );
            let target_coord = find_nearest_free_on_plane(grid_index, desired);

            visited.insert(dest_room.clone());
            grid_index.insert(target_coord, dest_room.clone());
            rooms.insert(
                dest_room.clone(),
                build_placed_room(
                    registry,
                    area_id,
                    &dest_room,
                    dest_tmpl,
                    target_coord,
                    is_orphan,
                    spawn_rooms,
                ),
            );
            queue.push_back((dest_room, target_coord));
        }
    }
}

fn build_placed_room(
    registry: &TemplateRegistry,
    area_id: &str,
    room_id: &str,
    room: &oxide_core::templates::RoomTemplate,
    coord: Coord3,
    is_orphan: bool,
    spawn_rooms: &HashSet<&str>,
) -> PlacedRoom {
    let mut has_up = false;
    let mut has_down = false;
    let mut has_broken_exit = false;

    for (raw_dir, exit_tpl) in &room.exits {
        match normalize_dir(raw_dir).as_str() {
            "up" => has_up = true,
            "down" => has_down = true,
            _ => {}
        }
        let (ta, tr) = split_room_ref(exit_tpl.dest(), area_id);
        if registry
            .areas
            .get(&ta)
            .and_then(|a| a.rooms.get(&tr))
            .is_none()
        {
            has_broken_exit = true;
        }
    }

    for portal in &room.portals {
        let (ta, tr) = split_room_ref(&portal.dest, area_id);
        if registry
            .areas
            .get(&ta)
            .and_then(|a| a.rooms.get(&tr))
            .is_none()
        {
            has_broken_exit = true;
        }
    }

    PlacedRoom {
        room_id: room_id.to_string(),
        coord,
        explicit_z: room.z,
        is_orphan,
        has_up,
        has_down,
        has_portal: !room.portals.is_empty(),
        has_broken_exit,
        is_spawn: spawn_rooms.contains(room_id),
        mob_count: room.content.mobs.iter().map(|m| m.count as usize).sum(),
        item_count: room.content.items.iter().map(|i| i.count as usize).sum(),
    }
}

fn canonical_dir_rank(raw: &str) -> (usize, String) {
    let norm = normalize_dir(raw);
    let idx = ALL_DIRS
        .iter()
        .position(|&d| d == norm)
        .unwrap_or(ALL_DIRS.len());
    (idx, norm)
}

fn find_nearest_free_on_plane(grid_index: &HashMap<Coord3, String>, desired: Coord3) -> Coord3 {
    if !grid_index.contains_key(&desired) {
        return desired;
    }
    let z = desired.2;
    for radius in 1i32..=64 {
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx.abs() != radius && dy.abs() != radius {
                    continue;
                }
                let candidate = (desired.0 + dx, desired.1 + dy, z);
                if !grid_index.contains_key(&candidate) {
                    return candidate;
                }
            }
        }
    }
    let max_x = grid_index.keys().map(|c| c.0).max().unwrap_or(0);
    (max_x + 1, desired.1, z)
}
