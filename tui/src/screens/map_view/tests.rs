use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use oxide_core::templates::{
    AreaTemplate, ExitTemplate, RoomPortalTemplate, RoomTemplate, SpawnEntry, TemplateRegistry,
};
use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
};

use crate::content::FileMap;
use crate::screens::{Screen, ScreenAction};

use super::layout::{EdgeKind, build_area_layout};
use super::{MapPane, MapViewScreen, ZoomLevel};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn shift_key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::SHIFT)
}

fn make_room(area: &str, id: &str, name: &str) -> RoomTemplate {
    RoomTemplate {
        id: id.to_string(),
        area: area.to_string(),
        name: name.to_string(),
        description: "Test room description.".to_string(),
        exits: HashMap::new(),
        portals: Vec::new(),
        flags: Vec::new(),
        content: Default::default(),
        allow_revive: false,
        no_weather: false,
        exclude_weather: Vec::new(),
        additional_weather: HashMap::new(),
        z: None,
        sector: None,
        script: None,
        params: HashMap::new(),
    }
}

fn make_starting_vale_registry() -> TemplateRegistry {
    let mut reg = TemplateRegistry::default();
    let area_id = "starting_vale";

    let mut rooms = HashMap::new();

    let mut town_square = make_room(area_id, "town_square", "Village Square");
    town_square
        .exits
        .insert("north".into(), ExitTemplate::Simple("market_stall".into()));
    town_square
        .exits
        .insert("south".into(), ExitTemplate::Simple("town_gate".into()));
    town_square.exits.insert(
        "east".into(),
        ExitTemplate::Simple("temple_of_light".into()),
    );
    town_square
        .exits
        .insert("west".into(), ExitTemplate::Simple("guard_post".into()));
    rooms.insert("town_square".into(), town_square);

    let mut market = make_room(area_id, "market_stall", "Market Stall");
    market
        .exits
        .insert("south".into(), ExitTemplate::Simple("town_square".into()));
    rooms.insert("market_stall".into(), market);

    let mut temple = make_room(area_id, "temple_of_light", "Temple of Light");
    temple
        .exits
        .insert("west".into(), ExitTemplate::Simple("town_square".into()));
    rooms.insert("temple_of_light".into(), temple);

    let mut guard = make_room(area_id, "guard_post", "Guard Post");
    guard
        .exits
        .insert("east".into(), ExitTemplate::Simple("town_square".into()));
    rooms.insert("guard_post".into(), guard);

    let mut gate = make_room(area_id, "town_gate", "Town Gate");
    gate.exits
        .insert("north".into(), ExitTemplate::Simple("town_square".into()));
    gate.exits
        .insert("south".into(), ExitTemplate::Simple("forest_path".into()));
    rooms.insert("town_gate".into(), gate);

    let mut fpath = make_room(area_id, "forest_path", "Forest Path");
    fpath
        .exits
        .insert("north".into(), ExitTemplate::Simple("town_gate".into()));
    fpath.exits.insert(
        "south".into(),
        ExitTemplate::Simple("forest_crossing".into()),
    );
    rooms.insert("forest_path".into(), fpath);

    let mut fcross = make_room(area_id, "forest_crossing", "Forest Crossing");
    fcross
        .exits
        .insert("north".into(), ExitTemplate::Simple("forest_path".into()));
    fcross
        .exits
        .insert("east".into(), ExitTemplate::Simple("dark_thicket".into()));
    fcross.exits.insert(
        "west".into(),
        ExitTemplate::Simple("ruined_watchtower".into()),
    );
    rooms.insert("forest_crossing".into(), fcross);

    let mut thicket = make_room(area_id, "dark_thicket", "Dark Thicket");
    thicket.exits.insert(
        "west".into(),
        ExitTemplate::Simple("forest_crossing".into()),
    );
    rooms.insert("dark_thicket".into(), thicket);

    let mut tower = make_room(area_id, "ruined_watchtower", "Ruined Watchtower");
    tower.exits.insert(
        "east".into(),
        ExitTemplate::Simple("forest_crossing".into()),
    );
    tower.portals.push(RoomPortalTemplate {
        keyword: "crack".into(),
        dest: "goblin_encampment".into(),
        description: "A crack in the wall.".into(),
        room_desc: None,
        flags: Vec::new(),
    });
    rooms.insert("ruined_watchtower".into(), tower);

    let mut goblin = make_room(area_id, "goblin_encampment", "Goblin Encampment");
    goblin.portals.push(RoomPortalTemplate {
        keyword: "crack".into(),
        dest: "ruined_watchtower".into(),
        description: "A crack leading back.".into(),
        room_desc: None,
        flags: Vec::new(),
    });
    goblin.exits.insert(
        "down".into(),
        ExitTemplate::Simple("starting_vale:hidden_undercroft".into()),
    );
    rooms.insert("goblin_encampment".into(), goblin);

    let mut undercroft = make_room(area_id, "hidden_undercroft", "Hidden Undercroft");
    undercroft.exits.insert(
        "up".into(),
        ExitTemplate::Simple("starting_vale:goblin_encampment".into()),
    );
    rooms.insert("hidden_undercroft".into(), undercroft);

    reg.areas.insert(
        area_id.into(),
        AreaTemplate {
            id: area_id.into(),
            name: "Starting Vale".into(),
            description: "Starter zone".into(),
            level_range: None,
            flags: Vec::new(),
            weather_zone: None,
            no_weather: false,
            weather_matrix: HashMap::new(),
            reset_interval: None,
            credits: None,
            spawns: vec![SpawnEntry {
                room: "town_square".into(),
                label: "Village Square".into(),
                description: "Spawn".into(),
                allowed_races: Vec::new(),
                allowed_classes: Vec::new(),
                allowed_alignments: Vec::new(),
            }],
            rooms,
        },
    );
    reg
}

#[test]
fn default_startup_centers_on_main_area_spawn_room() {
    let mut reg = make_starting_vale_registry();
    // Add a nested area that sorts alphabetically before starting_vale if not prioritized
    let mut nested_rooms = HashMap::new();
    nested_rooms.insert(
        "sewer_entrance".into(),
        make_room("starting_vale.sewers", "sewer_entrance", "Sewer Entrance"),
    );
    reg.areas.insert(
        "starting_vale.sewers".into(),
        AreaTemplate {
            id: "starting_vale.sewers".into(),
            name: "The Sewers".into(),
            description: String::new(),
            level_range: None,
            flags: Vec::new(),
            weather_zone: None,
            no_weather: false,
            weather_matrix: HashMap::new(),
            reset_interval: None,
            credits: None,
            spawns: Vec::new(),
            rooms: nested_rooms,
        },
    );

    let screen = MapViewScreen::new(PathBuf::from("content"), reg, FileMap::default());
    assert_eq!(screen.active_area, "starting_vale");
    assert_eq!(
        screen.selected_room,
        Some(("starting_vale".into(), "town_square".into()))
    );
    assert_eq!(screen.active_z, 0);
    assert!(!screen.camera_detached);
}

#[test]
fn layout_starting_vale_3d_and_portals() {
    let reg = make_starting_vale_registry();
    let layout = build_area_layout(&reg, "starting_vale").expect("layout");

    assert_eq!(layout.rooms.len(), 11);
    assert!(layout.orphans.is_empty());

    let sq = &layout.rooms["town_square"];
    assert_eq!(sq.coord, (0, 0, 0));
    assert!(sq.is_spawn);
    assert_eq!(layout.rooms["market_stall"].coord, (0, -1, 0));
    assert_eq!(layout.rooms["town_gate"].coord, (0, 1, 0));
    assert_eq!(layout.rooms["temple_of_light"].coord, (1, 0, 0));
    assert_eq!(layout.rooms["guard_post"].coord, (-1, 0, 0));

    let goblin = &layout.rooms["goblin_encampment"];
    let under = &layout.rooms["hidden_undercroft"];
    assert_eq!(goblin.coord.2, 0);
    assert_eq!(under.coord.2, -1);
    assert!(goblin.has_portal);
    assert!(goblin.has_down);
    assert!(under.has_up);
    assert_eq!(layout.floors, vec![0, -1]);
}

#[test]
fn layout_explicit_room_z_and_exit_distance() {
    let mut reg = TemplateRegistry::default();
    let mut rooms = HashMap::new();

    let mut hub = make_room("test", "hub", "Hub");
    hub.exits.insert(
        "east".into(),
        ExitTemplate::Detailed {
            dest: "far_east".into(),
            door: false,
            closed: false,
            locked: false,
            key_id: None,
            distance: Some(3),
            hidden: false,
        },
    );
    hub.exits
        .insert("down".into(), ExitTemplate::Simple("deep_sewer".into()));

    let mut far_east = make_room("test", "far_east", "Far East");
    far_east.exits.insert(
        "west".into(),
        ExitTemplate::Detailed {
            dest: "hub".into(),
            door: false,
            closed: false,
            locked: false,
            key_id: None,
            distance: Some(3),
            hidden: false,
        },
    );

    let mut deep_sewer = make_room("test", "deep_sewer", "Deep Sewer");
    deep_sewer.z = Some(-3);
    deep_sewer
        .exits
        .insert("up".into(), ExitTemplate::Simple("hub".into()));

    rooms.insert("hub".into(), hub);
    rooms.insert("far_east".into(), far_east);
    rooms.insert("deep_sewer".into(), deep_sewer);

    reg.areas.insert(
        "test".into(),
        AreaTemplate {
            id: "test".into(),
            name: "Test".into(),
            description: String::new(),
            level_range: None,
            flags: Vec::new(),
            weather_zone: None,
            no_weather: false,
            weather_matrix: HashMap::new(),
            reset_interval: None,
            credits: None,
            spawns: vec![SpawnEntry {
                room: "hub".into(),
                label: "Hub".into(),
                description: String::new(),
                allowed_races: Vec::new(),
                allowed_classes: Vec::new(),
                allowed_alignments: Vec::new(),
            }],
            rooms,
        },
    );

    let layout = build_area_layout(&reg, "test").expect("layout");
    assert_eq!(layout.rooms["hub"].coord, (0, 0, 0));
    assert_eq!(layout.rooms["far_east"].coord, (3, 0, 0));
    assert_eq!(layout.rooms["deep_sewer"].coord, (0, 0, -3));
    assert!(layout.edges.iter().any(|e| {
        e.from_room == "hub"
            && e.to_room == "far_east"
            && e.distance == 3
            && e.kind == EdgeKind::Bidirectional
    }));
}

#[test]
fn layout_non_euclidean_collision_resolution() {
    let mut reg = TemplateRegistry::default();
    let mut rooms = HashMap::new();

    let mut a = make_room("loop", "a", "Room A");
    a.exits
        .insert("north".into(), ExitTemplate::Simple("b".into()));
    a.exits
        .insert("east".into(), ExitTemplate::Simple("e".into()));
    let mut b = make_room("loop", "b", "Room B");
    b.exits
        .insert("east".into(), ExitTemplate::Simple("c".into()));
    let mut c = make_room("loop", "c", "Room C");
    c.exits
        .insert("south".into(), ExitTemplate::Simple("d".into()));
    let d = make_room("loop", "d", "Room D");
    let mut e = make_room("loop", "e", "Room E");
    e.exits
        .insert("west".into(), ExitTemplate::Simple("a".into()));

    rooms.insert("a".into(), a);
    rooms.insert("b".into(), b);
    rooms.insert("c".into(), c);
    rooms.insert("d".into(), d);
    rooms.insert("e".into(), e);

    reg.areas.insert(
        "loop".into(),
        AreaTemplate {
            id: "loop".into(),
            name: "Loop".into(),
            description: String::new(),
            level_range: None,
            flags: Vec::new(),
            weather_zone: None,
            no_weather: false,
            weather_matrix: HashMap::new(),
            reset_interval: None,
            credits: None,
            spawns: vec![SpawnEntry {
                room: "a".into(),
                label: "A".into(),
                description: String::new(),
                allowed_races: Vec::new(),
                allowed_classes: Vec::new(),
                allowed_alignments: Vec::new(),
            }],
            rooms,
        },
    );

    let layout = build_area_layout(&reg, "loop").expect("layout");
    let unique_coords: HashSet<_> = layout.rooms.values().map(|r| r.coord).collect();
    assert_eq!(unique_coords.len(), layout.rooms.len());
    assert!(layout.edges.iter().any(|edge| {
        edge.from_room == "c" && edge.to_room == "d" && edge.kind == EdgeKind::NonGrid
    }));
}

#[test]
fn layout_true_orphans_tracked() {
    let mut reg = make_starting_vale_registry();
    let orphan = make_room("starting_vale", "secret_vault", "Secret Vault");
    reg.areas
        .get_mut("starting_vale")
        .unwrap()
        .rooms
        .insert("secret_vault".into(), orphan);

    let layout = build_area_layout(&reg, "starting_vale").expect("layout");
    assert_eq!(layout.orphans, vec!["secret_vault".to_string()]);
    assert!(layout.rooms["secret_vault"].is_orphan);
    assert_eq!(layout.rooms["secret_vault"].coord.2, 0);
}

#[test]
fn navigation_respects_exits_and_traverses_one_way_both_ways() {
    let mut reg = make_starting_vale_registry();
    let area = reg.areas.get_mut("starting_vale").unwrap();

    // Add a one-way northeast exit from town_square to cliff_ledge (cliff_ledge has NO exits back)
    area.rooms.get_mut("town_square").unwrap().exits.insert(
        "northeast".into(),
        ExitTemplate::Simple("cliff_ledge".into()),
    );
    area.rooms.insert(
        "cliff_ledge".into(),
        make_room("starting_vale", "cliff_ledge", "Cliff Ledge"),
    );

    let mut screen = MapViewScreen::new(PathBuf::from("content"), reg, FileMap::default());
    assert_eq!(
        screen.selected_room,
        Some(("starting_vale".into(), "town_square".into()))
    );

    // Move north -> market_stall
    assert!(screen.handle_key(key(KeyCode::Up)));
    assert_eq!(
        screen.selected_room,
        Some(("starting_vale".into(), "market_stall".into()))
    );

    // Pressing Up from market_stall (no north exit) must NOT jump anywhere
    assert!(screen.handle_key(key(KeyCode::Up)));
    assert_eq!(
        screen.selected_room,
        Some(("starting_vale".into(), "market_stall".into()))
    );

    // Back south -> town_square
    assert!(screen.handle_key(key(KeyCode::Char('j'))));
    assert_eq!(
        screen.selected_room,
        Some(("starting_vale".into(), "town_square".into()))
    );

    // Follow one-way diagonal northeast ('u') -> cliff_ledge
    assert!(screen.handle_key(key(KeyCode::Char('u'))));
    assert_eq!(
        screen.selected_room,
        Some(("starting_vale".into(), "cliff_ledge".into()))
    );

    // One-way exit can still be traversed back southwest ('b') on the map!
    assert!(screen.handle_key(key(KeyCode::Char('b'))));
    assert_eq!(
        screen.selected_room,
        Some(("starting_vale".into(), "town_square".into()))
    );
}

#[test]
fn zoom_floor_stepper_pan_and_inspector_toggles() {
    let reg = make_starting_vale_registry();
    let mut screen = MapViewScreen::new(PathBuf::from("content"), reg, FileMap::default());

    assert_eq!(screen.zoom, ZoomLevel::Pct100);
    screen.handle_key(key(KeyCode::Char('+')));
    assert_eq!(screen.zoom, ZoomLevel::Pct150);
    screen.handle_key(key(KeyCode::Char('-')));
    assert_eq!(screen.zoom, ZoomLevel::Pct100);
    screen.handle_key(key(KeyCode::Char('-')));
    assert_eq!(screen.zoom, ZoomLevel::Pct25);
    screen.handle_key(key(KeyCode::Char('0')));
    assert_eq!(screen.zoom, ZoomLevel::Pct100);

    // Arbitrary Z stepper with '[' / ']' and '\' reset to 0
    assert_eq!(screen.active_z, 0);
    screen.handle_key(key(KeyCode::Char('[')));
    assert_eq!(screen.active_z, -1);
    screen.handle_key(key(KeyCode::Char('[')));
    assert_eq!(screen.active_z, -2);
    screen.handle_key(key(KeyCode::Char('\\')));
    assert_eq!(screen.active_z, 0);

    // Shift+Arrows and horizontal ScrollLeft/ScrollRight pan camera
    screen.handle_key(shift_key(KeyCode::Right));
    assert!(screen.camera_detached);
    screen.handle_key(key(KeyCode::Char('c')));
    assert!(!screen.camera_detached);

    let mut buf = Buffer::empty(Rect::new(0, 0, 120, 34));
    screen.render(Rect::new(0, 0, 120, 34), &mut buf, None);
    screen.handle_mouse(
        MouseEvent {
            kind: MouseEventKind::ScrollRight,
            column: 20,
            row: 10,
            modifiers: KeyModifiers::NONE,
        },
        Rect::new(0, 0, 120, 34),
    );
    assert!(screen.camera_detached);
    screen.handle_mouse(
        MouseEvent {
            kind: MouseEventKind::ScrollLeft,
            column: 20,
            row: 10,
            modifiers: KeyModifiers::NONE,
        },
        Rect::new(0, 0, 120, 34),
    );
    assert!(!screen.camera_detached);

    // Toggle inspector
    assert!(screen.show_inspector);
    screen.handle_key(key(KeyCode::Char('i')));
    assert!(!screen.show_inspector);
    assert_eq!(screen.focus_pane, MapPane::Canvas);
}

#[test]
fn empty_floor_clears_selection_and_steps_back_to_zero_without_skipping() {
    let reg = make_starting_vale_registry();
    let mut screen = MapViewScreen::new(PathBuf::from("content"), reg, FileMap::default());
    // goblin_encampment at Z: 0 has a `down` exit to hidden_undercroft at Z: -1
    screen.focus_room("starting_vale:goblin_encampment");
    assert_eq!(screen.active_z, 0);

    // Step up to empty floor Z: 1 -> selection clears so Inspector doesn't show stale details
    screen.handle_key(key(KeyCode::Char(']')));
    assert_eq!(screen.active_z, 1);
    assert_eq!(screen.selected_room, None);

    // Render empty floor to verify Inspector renders empty-floor notice cleanly
    let mut buf = Buffer::empty(Rect::new(0, 0, 120, 34));
    screen.render(Rect::new(0, 0, 120, 34), &mut buf, None);
    let rendered: String = (0..120).map(|x| buf[(x, 2)].symbol().to_string()).collect();
    assert!(rendered.contains("No rooms on Z: 1"));

    // Step down '[' from Z: 1 -> must go to Z: 0 (NOT skip to Z: -1!) and restore goblin_encampment
    screen.handle_key(key(KeyCode::Char('[')));
    assert_eq!(screen.active_z, 0);
    assert_eq!(
        screen.selected_room,
        Some(("starting_vale".into(), "goblin_encampment".into()))
    );
}

#[test]
fn quick_jump_filters_on_first_letter_and_fuzzy_matches_acronym() {
    let reg = make_starting_vale_registry();
    let mut screen = MapViewScreen::new(PathBuf::from("content"), reg, FileMap::default());

    assert!(screen.handle_key(key(KeyCode::Char('/'))));
    assert!(screen.quick_jump.is_some());

    // Single letter 'r' filters immediately (excludes rooms without 'r' in name/ID, ranks prefix first)
    screen.handle_key(key(KeyCode::Char('r')));
    {
        let qj = screen.quick_jump.as_ref().unwrap();
        let matched_ids: Vec<&str> = qj
            .filtered
            .iter()
            .map(|&idx| qj.items[idx].1.as_str())
            .collect();
        assert!(matched_ids.contains(&"ruined_watchtower"));
        assert!(!matched_ids.contains(&"town_gate"));
        assert!(!matched_ids.contains(&"goblin_encampment"));
        assert_eq!(matched_ids[0], "ruined_watchtower");
    }

    // Backspace then type "rwt" -> fuzzy matches "Ruined Watchtower"
    screen.handle_key(key(KeyCode::Backspace));
    for ch in "rwt".chars() {
        screen.handle_key(key(KeyCode::Char(ch)));
    }
    {
        let qj = screen.quick_jump.as_ref().unwrap();
        assert!(!qj.filtered.is_empty());
        assert_eq!(qj.items[qj.filtered[0]].1, "ruined_watchtower");
    }

    screen.handle_key(key(KeyCode::Enter));
    assert!(screen.quick_jump.is_none());
    assert_eq!(
        screen.selected_room,
        Some(("starting_vale".into(), "ruined_watchtower".into()))
    );
}

#[test]
fn dig_stubs_include_all_eight_planar_and_up_down_and_quick_dig() {
    let temp = std::env::temp_dir().join(format!(
        "spade-map-view-dig-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let nested_rooms_dir = temp.join("areas/starting_vale/areas/sewers/rooms");
    std::fs::create_dir_all(&nested_rooms_dir).unwrap();
    let sewer_area_file = temp.join("areas/starting_vale/areas/sewers/area.toml");
    let sewer_room_file = nested_rooms_dir.join("sewer_entrance.toml");

    let mut reg = TemplateRegistry::default();
    let mut rooms = HashMap::new();
    rooms.insert(
        "sewer_entrance".into(),
        make_room("starting_vale.sewers", "sewer_entrance", "Sewer Entrance"),
    );
    reg.areas.insert(
        "starting_vale.sewers".into(),
        AreaTemplate {
            id: "starting_vale.sewers".into(),
            name: "The Sewers".into(),
            description: String::new(),
            level_range: None,
            flags: Vec::new(),
            weather_zone: None,
            no_weather: false,
            weather_matrix: HashMap::new(),
            reset_interval: None,
            credits: None,
            spawns: Vec::new(),
            rooms,
        },
    );

    let mut file_map: FileMap = HashMap::new();
    file_map
        .entry("areas".into())
        .or_default()
        .insert("starting_vale.sewers".into(), sewer_area_file);
    file_map.entry("rooms".into()).or_default().insert(
        "starting_vale.sewers:sewer_entrance".into(),
        sewer_room_file,
    );

    let mut screen = MapViewScreen::new(temp.clone(), reg, file_map);
    screen.focus_room("starting_vale.sewers:sewer_entrance");

    let mut buf = Buffer::empty(Rect::new(0, 0, 120, 34));
    screen.render(Rect::new(0, 0, 120, 34), &mut buf, None);
    let stub_dirs: HashSet<&str> = screen
        .hit_rects
        .dig_stubs
        .iter()
        .map(|(d, _)| d.as_str())
        .collect();
    for expected in [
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
    ] {
        assert!(stub_dirs.contains(expected), "missing dig stub: {expected}");
    }

    assert!(
        screen
            .execute_dig(
                "starting_vale.sewers",
                "sewer_entrance",
                "north",
                "../bad",
                "Bad",
                1,
                true,
                false
            )
            .is_err()
    );

    // Quick-Dig chord: 'D' then 'u' (northeast diagonal)
    assert!(screen.handle_key(key(KeyCode::Char('D'))));
    assert!(screen.quick_dig_active);
    assert!(screen.handle_key(key(KeyCode::Char('u'))));
    assert!(!screen.quick_dig_active);

    let expected_new_file = nested_rooms_dir.join("sewer_entrance_ne.toml");
    assert!(
        !expected_new_file.exists(),
        "quick-dig should buffer edits instead of writing directly to disk"
    );
    match screen.take_action() {
        ScreenAction::StageRoomEdits { edits, .. } => {
            assert_eq!(edits.len(), 2);
            let new_edit = edits
                .iter()
                .find(|e| e.room_id == "sewer_entrance_ne")
                .expect("staged new dug room");
            assert!(new_edit.is_new);
        }
        other => panic!("expected StageRoomEdits, got {other:?}"),
    }

    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn link_unlink_and_portal_workflows() {
    let temp = std::env::temp_dir().join(format!(
        "spade-map-view-link-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let rooms_dir = temp.join("areas/starting_vale/rooms");
    std::fs::create_dir_all(&rooms_dir).unwrap();

    let reg = make_starting_vale_registry();
    let mut file_map: FileMap = HashMap::new();
    file_map.entry("areas".into()).or_default().insert(
        "starting_vale".into(),
        temp.join("areas/starting_vale/area.toml"),
    );

    let mut screen = MapViewScreen::new(temp.clone(), reg, file_map);
    screen.focus_room("starting_vale:ruined_watchtower");

    // Follow portal via 'p' -> jumps to goblin_encampment
    assert!(screen.handle_key(key(KeyCode::Char('p'))));
    assert_eq!(
        screen.selected_room,
        Some(("starting_vale".into(), "goblin_encampment".into()))
    );

    // Add portal modal via 'P'
    assert!(screen.handle_key(key(KeyCode::Char('P'))));
    assert!(screen.portal_modal.is_some());
    assert!(screen.modal_overlay_active());
    assert!(screen.is_editing());
    screen.handle_key(key(KeyCode::Esc));
    assert!(screen.portal_modal.is_none());

    // Link diagonal exit with distance=2 and unlink via Inspector + Dialog confirmation
    screen.focus_room("starting_vale:market_stall");
    screen
        .execute_link(
            "starting_vale",
            "market_stall",
            "southeast",
            "temple_of_light",
            2,
            true,
            true,
            true,
            false,
            false,
        )
        .expect("link exit");

    let mut buf = Buffer::empty(Rect::new(0, 0, 120, 34));
    screen.render(Rect::new(0, 0, 120, 34), &mut buf, None);
    screen.handle_key(key(KeyCode::Tab));
    assert_eq!(screen.focus_pane, MapPane::Inspector);
    screen.handle_key(key(KeyCode::Down));
    screen.handle_key(key(KeyCode::Delete));
    assert!(screen.unlink_dialog.is_some());
    screen.handle_key(key(KeyCode::Tab));
    screen.handle_key(key(KeyCode::Enter));
    assert!(screen.unlink_dialog.is_none());

    let market = &screen.registry().unwrap().areas["starting_vale"].rooms["market_stall"];
    assert!(!market.exits.contains_key("southeast"));

    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn jump_to_map_view_downcast_and_enter_inspect() {
    let reg = make_starting_vale_registry();
    let mut screen: Box<dyn Screen> = Box::new(MapViewScreen::new(
        PathBuf::from("content"),
        reg,
        FileMap::default(),
    ));

    let map_view = screen
        .as_any_mut()
        .downcast_mut::<MapViewScreen>()
        .expect("downcast MapViewScreen");
    map_view.focus_room("starting_vale:forest_crossing");
    assert!(map_view.handle_key(key(KeyCode::Enter)));

    match map_view.take_action() {
        ScreenAction::Inspect(cat, id) => {
            assert_eq!(cat, "rooms");
            assert_eq!(id, "starting_vale:forest_crossing");
        }
        other => panic!("expected Inspect, got {other:?}"),
    }
}

#[test]
fn render_smoke_all_zooms_and_small_terminal() {
    let reg = make_starting_vale_registry();
    let mut screen = MapViewScreen::new(PathBuf::from("content"), reg, FileMap::default());

    for zoom in [ZoomLevel::Pct25, ZoomLevel::Pct100, ZoomLevel::Pct150] {
        screen.zoom = zoom;
        let area = Rect::new(0, 0, 120, 34);
        let mut buf = Buffer::empty(area);
        screen.render(area, &mut buf, Some((10, 10)));
        if zoom == ZoomLevel::Pct25 {
            assert!(screen.hit_rects.dig_stubs.is_empty());
        } else {
            assert!(!screen.hit_rects.dig_stubs.is_empty());
        }
    }

    let small = Rect::new(0, 0, 60, 20);
    let mut small_buf = Buffer::empty(small);
    screen.render(small, &mut small_buf, None);

    // Right-click is ignored cleanly
    screen.handle_mouse(
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: 20,
            row: 10,
            modifiers: KeyModifiers::NONE,
        },
        small,
    );
    assert!(!screen.modal_overlay_active());
}

#[test]
fn exit_distance_adjustment_syncs_connecting_return_exit() {
    let temp = std::env::temp_dir().join(format!(
        "oxide_map_dist_sync_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let rooms_dir = temp.join("areas/starting_vale/rooms");
    std::fs::create_dir_all(&rooms_dir).unwrap();

    let mut reg = make_starting_vale_registry();
    // Make market_stall -> town_square south exit a locked door so we verify preservation on sync,
    // and add a one-way cliff exit so one-way adjustment succeeds without a return exit.
    {
        let area = reg.areas.get_mut("starting_vale").unwrap();
        let market = area.rooms.get_mut("market_stall").unwrap();
        market.exits.insert(
            "south".into(),
            ExitTemplate::Detailed {
                dest: "town_square".into(),
                door: true,
                closed: true,
                locked: true,
                key_id: Some("gate_key".into()),
                distance: None,
                hidden: false,
            },
        );
        let mut cliff = make_room("starting_vale", "cliff", "Cliff");
        cliff
            .exits
            .insert("south".into(), ExitTemplate::Simple("market_stall".into()));
        market
            .exits
            .insert("up".into(), ExitTemplate::Simple("cliff".into()));
        // Remove return exit on cliff to make up one-way.
        cliff.exits.remove("south");
        area.rooms.insert("cliff".into(), cliff);
    }

    let mut file_map: FileMap = HashMap::new();
    file_map.entry("areas".into()).or_default().insert(
        "starting_vale".into(),
        temp.join("areas/starting_vale/area.toml"),
    );

    let mut entities = crate::screens::entities::EntitiesScreen::new_shared(
        temp.clone(),
        reg.clone(),
        file_map.clone(),
    );
    let mut screen = MapViewScreen::new(temp.clone(), reg, file_map);
    screen.focus_room("starting_vale:town_square");
    let mut buf = Buffer::empty(Rect::new(0, 0, 120, 34));
    screen.render(Rect::new(0, 0, 120, 34), &mut buf, None);
    // Focus the Inspector and move selection to the `north` exit (-> market_stall).
    screen.handle_key(key(KeyCode::Tab));
    assert_eq!(screen.focus_pane, MapPane::Inspector);
    let north_idx = screen
        .inspector_entries()
        .iter()
        .position(|e| matches!(e, super::InspectorEntry::Exit { dir, .. } if dir == "north"))
        .expect("north exit in inspector");
    screen.inspector_index = north_idx;

    // Increase distance 1 -> 2: both town_square.north and market_stall.south should be distance 2,
    // and market_stall.south should keep its door/locked/key_id fields.
    screen.handle_key(key(KeyCode::Char('+')));
    {
        let rooms = &screen.registry().unwrap().areas["starting_vale"].rooms;
        assert_eq!(rooms["town_square"].exits["north"].distance(), 2);
        assert_eq!(rooms["market_stall"].exits["south"].distance(), 2);
        match &rooms["market_stall"].exits["south"] {
            ExitTemplate::Detailed {
                door,
                closed,
                locked,
                key_id,
                distance,
                ..
            } => {
                assert!(*door && *closed && *locked);
                assert_eq!(key_id.as_deref(), Some("gate_key"));
                assert_eq!(*distance, Some(2));
            }
            ExitTemplate::Simple(_) => panic!("expected Detailed exit to preserve door/key"),
        }
    }

    // Edits must be buffered (not written directly to disk yet) and staged in EntitiesScreen.
    assert!(!rooms_dir.join("town_square.toml").exists());
    assert!(!rooms_dir.join("market_stall.toml").exists());
    match screen.take_action() {
        ScreenAction::StageRoomEdits {
            edits,
            inspect_after,
        } => {
            assert!(inspect_after.is_none());
            assert_eq!(edits.len(), 2);
            entities.stage_room_edits(edits);
        }
        other => panic!("expected StageRoomEdits, got {other:?}"),
    }
    assert_eq!(entities.unsaved_count(), 2);
    assert!(matches!(
        entities.handle_command_action(&crate::components::CommandAction::SaveAllEntities),
        Ok(true)
    ));
    assert_eq!(entities.unsaved_count(), 0);

    // Verify disk persistence after explicit SaveAllEntities on both room files
    let town_disk: RoomTemplate =
        toml::from_str(&std::fs::read_to_string(rooms_dir.join("town_square.toml")).unwrap())
            .unwrap();
    let market_disk: RoomTemplate =
        toml::from_str(&std::fs::read_to_string(rooms_dir.join("market_stall.toml")).unwrap())
            .unwrap();
    assert_eq!(town_disk.exits["north"].distance(), 2);
    assert_eq!(market_disk.exits["south"].distance(), 2);

    // Decrease distance 2 -> 1: town_square.north collapses back to Simple; market_stall.south keeps door with distance None
    screen.handle_key(key(KeyCode::Char('-')));
    {
        let rooms = &screen.registry().unwrap().areas["starting_vale"].rooms;
        assert!(matches!(
            rooms["town_square"].exits["north"],
            ExitTemplate::Simple(_)
        ));
        assert_eq!(rooms["market_stall"].exits["south"].distance(), 1);
        match &rooms["market_stall"].exits["south"] {
            ExitTemplate::Detailed { door, distance, .. } => {
                assert!(*door);
                assert_eq!(*distance, None);
            }
            ExitTemplate::Simple(_) => panic!("door exit should remain Detailed"),
        }
    }

    // One-way exit distance adjustment succeeds without error
    screen.focus_room("starting_vale:market_stall");
    let up_idx = screen
        .inspector_entries()
        .iter()
        .position(|e| matches!(e, super::InspectorEntry::Exit { dir, .. } if dir == "up"))
        .expect("up exit in inspector");
    screen.inspector_index = up_idx;
    screen.handle_key(key(KeyCode::Char('+')));
    assert_eq!(
        screen.registry().unwrap().areas["starting_vale"].rooms["market_stall"].exits["up"]
            .distance(),
        2
    );

    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn vertical_exit_distance_controls_z_layout_and_navigation() {
    let mut reg = TemplateRegistry::default();
    let mut rooms = HashMap::new();

    let mut top = make_room("shaft", "top", "Shaft Top");
    top.exits.insert(
        "down".into(),
        ExitTemplate::Detailed {
            dest: "bottom".into(),
            door: false,
            closed: false,
            locked: false,
            key_id: None,
            distance: Some(2),
            hidden: false,
        },
    );
    let mut bottom = make_room("shaft", "bottom", "Shaft Bottom");
    bottom.exits.insert(
        "up".into(),
        ExitTemplate::Detailed {
            dest: "top".into(),
            door: false,
            closed: false,
            locked: false,
            key_id: None,
            distance: Some(2),
            hidden: false,
        },
    );
    rooms.insert("top".into(), top);
    rooms.insert("bottom".into(), bottom);
    reg.areas.insert(
        "shaft".into(),
        AreaTemplate {
            id: "shaft".into(),
            name: "Deep Shaft".into(),
            description: String::new(),
            level_range: None,
            flags: Vec::new(),
            weather_zone: None,
            no_weather: false,
            weather_matrix: HashMap::new(),
            reset_interval: None,
            credits: None,
            spawns: vec![SpawnEntry {
                room: "top".into(),
                label: "Top".into(),
                description: String::new(),
                allowed_races: Vec::new(),
                allowed_classes: Vec::new(),
                allowed_alignments: Vec::new(),
            }],
            rooms,
        },
    );

    let layout = build_area_layout(&reg, "shaft").expect("layout");
    assert_eq!(layout.rooms["top"].coord, (0, 0, 0));
    assert_eq!(layout.rooms["bottom"].coord, (0, 0, -2));

    let mut screen = MapViewScreen::new(PathBuf::from("content"), reg, FileMap::default());
    assert_eq!(screen.active_z, 0);
    assert_eq!(screen.selected_room, Some(("shaft".into(), "top".into())));

    // '[' from top on Z: 0 follows the distance-2 down exit directly to Z: -2.
    assert!(screen.handle_key(key(KeyCode::Char('['))));
    assert_eq!(screen.active_z, -2);
    assert_eq!(
        screen.selected_room,
        Some(("shaft".into(), "bottom".into()))
    );

    // ']' from bottom on Z: -2 follows the distance-2 up exit directly back to Z: 0.
    assert!(screen.handle_key(key(KeyCode::Char(']'))));
    assert_eq!(screen.active_z, 0);
    assert_eq!(screen.selected_room, Some(("shaft".into(), "top".into())));

    // Stepping up to empty floor Z: 1 and back down with '[' still steps exactly -1 to Z: 0.
    assert!(screen.handle_key(key(KeyCode::Char(']'))));
    assert_eq!(screen.active_z, 1);
    assert!(screen.selected_room.is_none());
    assert!(screen.handle_key(key(KeyCode::Char('['))));
    assert_eq!(screen.active_z, 0);
}

#[test]
fn unsaved_room_renders_yellow_border() {
    let reg = make_starting_vale_registry();
    let mut screen = MapViewScreen::new(PathBuf::from("content"), reg, FileMap::default());
    screen.focus_room("starting_vale:town_square");

    let mut unsaved = HashSet::new();
    unsaved.insert("town_square".to_string());
    unsaved.insert("market_stall".to_string());
    screen.set_unsaved_rooms(unsaved);

    let area = Rect::new(0, 0, 120, 34);
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);

    let town_rect = screen
        .hit_rects
        .room_rects
        .iter()
        .find(|(id, _)| id == "town_square")
        .expect("town_square rect")
        .1;
    let market_rect = screen
        .hit_rects
        .room_rects
        .iter()
        .find(|(id, _)| id == "market_stall")
        .expect("market_stall rect")
        .1;
    assert_eq!(buf[(town_rect.x, town_rect.y)].fg, crate::theme::WARNING);
    assert_eq!(
        buf[(market_rect.x, market_rect.y)].fg,
        crate::theme::WARNING
    );

    // 25% compact zoom also highlights unsaved rooms in warning color
    screen.zoom = ZoomLevel::Pct25;
    let mut compact_buf = Buffer::empty(area);
    screen.render(area, &mut compact_buf, None);
    let town_compact = screen
        .hit_rects
        .room_rects
        .iter()
        .find(|(id, _)| id == "town_square")
        .expect("town_square compact rect")
        .1;
    let market_compact = screen
        .hit_rects
        .room_rects
        .iter()
        .find(|(id, _)| id == "market_stall")
        .expect("market_stall compact rect")
        .1;
    assert_eq!(
        compact_buf[(town_compact.x, town_compact.y)].bg,
        crate::theme::WARNING
    );
    assert_eq!(
        compact_buf[(market_compact.x + 1, market_compact.y)].fg,
        crate::theme::WARNING
    );

    // Clearing unsaved set returns borders to normal selected/idle colors
    screen.zoom = ZoomLevel::Pct100;
    screen.set_unsaved_rooms(HashSet::new());
    let mut clean_buf = Buffer::empty(area);
    screen.render(area, &mut clean_buf, None);
    let town_clean = screen
        .hit_rects
        .room_rects
        .iter()
        .find(|(id, _)| id == "town_square")
        .expect("town_square clean rect")
        .1;
    let market_clean = screen
        .hit_rects
        .room_rects
        .iter()
        .find(|(id, _)| id == "market_stall")
        .expect("market_stall clean rect")
        .1;
    assert_eq!(
        clean_buf[(town_clean.x, town_clean.y)].fg,
        crate::theme::PRIMARY
    );
    assert_eq!(
        clean_buf[(market_clean.x, market_clean.y)].fg,
        crate::theme::BORDER
    );
}

#[test]
fn online_empty_startup_centers_on_remote_spawn_when_synced() {
    let mut screen = MapViewScreen::new(
        PathBuf::from("content"),
        TemplateRegistry::default(),
        FileMap::default(),
    );
    screen.set_online(true);
    assert!(screen.layout.is_none());
    assert!(screen.selected_room.is_none());

    screen.update_registry(&make_starting_vale_registry());
    assert!(screen.layout.is_some());
    assert_eq!(
        screen.selected_room,
        Some(("starting_vale".into(), "town_square".into()))
    );
}

fn buffer_text(buf: &Buffer, area: Rect) -> String {
    let mut out = String::new();
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

#[test]
fn inspector_shows_diff_for_unsaved_room_edits() {
    use crate::components::{DiffLineKind, DiffView};

    let reg = make_starting_vale_registry();
    let base_room = reg.areas["starting_vale"].rooms["town_square"].clone();
    let base_toml = super::serialize_room_canonical_toml(&base_room);

    // Canonical TOML + DiffView produces deterministic inline git-style diffs
    let new_room_diff = DiffView::from_texts("", &base_toml, 0);
    assert!(!new_room_diff.is_empty());
    assert!(
        new_room_diff
            .lines
            .iter()
            .all(|l| l.kind == DiffLineKind::Added)
    );

    let mut edited = base_room.clone();
    edited.z = Some(-2);
    edited.exits.insert(
        "north".into(),
        ExitTemplate::Detailed {
            dest: "market_stall".into(),
            door: false,
            closed: false,
            locked: false,
            key_id: None,
            distance: Some(3),
            hidden: false,
        },
    );
    let edited_toml = super::serialize_room_canonical_toml(&edited);
    let diff = DiffView::from_texts(&base_toml, &edited_toml, 0);
    assert!(diff
        .lines
        .iter()
        .any(|l| l.kind == DiffLineKind::Removed && l.text.contains("north = \"market_stall\"")));
    assert!(
        diff.lines
            .iter()
            .any(|l| l.kind == DiffLineKind::Added && l.text.contains("distance = 3"))
    );
    assert!(
        diff.lines
            .iter()
            .any(|l| l.kind == DiffLineKind::Added && l.text == "z = -2")
    );

    // End-to-end Inspector render after Map View edits
    let mut screen = MapViewScreen::new(PathBuf::from("content"), reg, FileMap::default());
    screen.focus_room("starting_vale:town_square");

    let area = Rect::new(0, 0, 120, 42);
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);
    let north_idx = screen
        .inspector_entries()
        .iter()
        .position(|e| matches!(e, super::InspectorEntry::Exit { dir, .. } if dir == "north"))
        .expect("north exit");
    screen.focus_pane = MapPane::Inspector;
    screen.inspector_index = north_idx;
    screen.handle_key(key(KeyCode::Char('+')));
    screen.adjust_selected_room_z(-1);

    let mut dirty_buf = Buffer::empty(area);
    screen.render(area, &mut dirty_buf, None);
    let dirty_text = buffer_text(&dirty_buf, area);
    assert!(dirty_text.contains("Diff ("));
    assert!(dirty_text.contains("- north = \"market_stall\""));
    assert!(dirty_text.contains("+ distance = 2"));
    assert!(dirty_text.contains("+ z = -1"));

    // Verify red/green git colors exist in rendered Inspector diff cells
    let mut has_added_cell = false;
    let mut has_removed_cell = false;
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            let cell = &dirty_buf[(x, y)];
            if cell.fg == crate::theme::POSITIVE && cell.bg == crate::theme::POSITIVE_BG {
                has_added_cell = true;
            }
            if cell.fg == crate::theme::DANGER && cell.bg == crate::theme::DANGER_BG {
                has_removed_cell = true;
            }
        }
    }
    assert!(has_added_cell, "expected green added diff line cells");
    assert!(has_removed_cell, "expected red removed diff line cells");

    // Saving clears unsaved_rooms and updates baseline_registry -> diff disappears
    let updated_reg = screen.registry().unwrap().clone();
    screen.set_unsaved_rooms(HashSet::new());
    screen.set_baseline_registry(&updated_reg);
    let mut clean_buf = Buffer::empty(area);
    screen.render(area, &mut clean_buf, None);
    let clean_text = buffer_text(&clean_buf, area);
    assert!(!clean_text.contains("Diff ("));
}

#[test]
fn inspector_diff_displays_non_exit_room_changes() {
    use oxide_core::templates::MobSpawnEntry;

    let base_reg = make_starting_vale_registry();
    let mut edited_reg = base_reg.clone();
    {
        let room = edited_reg
            .areas
            .get_mut("starting_vale")
            .unwrap()
            .rooms
            .get_mut("town_square")
            .unwrap();
        room.name = "Grand Square".into();
        room.description = "Updated plaza description.".into();
        room.flags = vec!["sanctuary".into()];
        room.allow_revive = true;
        room.content.mobs.push(MobSpawnEntry {
            template_id: "town_guard".into(),
            count: 2,
            respawn_secs: Some(60),
        });
    }

    let base_toml =
        super::serialize_room_canonical_toml(&base_reg.areas["starting_vale"].rooms["town_square"]);
    let edited_toml = super::serialize_room_canonical_toml(
        &edited_reg.areas["starting_vale"].rooms["town_square"],
    );
    let full_diff = crate::components::DiffView::from_texts(&base_toml, &edited_toml, 0);
    assert!(
        full_diff
            .lines
            .iter()
            .any(|l| l.text == "name = \"Village Square\"")
    );
    assert!(
        full_diff
            .lines
            .iter()
            .any(|l| l.text == "name = \"Grand Square\"")
    );
    assert!(
        full_diff
            .lines
            .iter()
            .any(|l| l.text == "description = \"Updated plaza description.\"")
    );
    assert!(
        full_diff
            .lines
            .iter()
            .any(|l| l.text == "allow_revive = true")
    );
    assert!(
        full_diff
            .lines
            .iter()
            .any(|l| l.text == "template_id = \"town_guard\"")
    );

    let mut screen = MapViewScreen::new(
        PathBuf::from("content"),
        edited_reg.clone(),
        FileMap::default(),
    );
    screen.set_baseline_registry(&base_reg);
    let mut unsaved = HashSet::new();
    unsaved.insert("town_square".to_string());
    screen.set_unsaved_rooms(unsaved);
    screen.focus_room("starting_vale:town_square");

    let area = Rect::new(0, 0, 120, 48);
    let mut buf = Buffer::empty(area);
    screen.render(area, &mut buf, None);
    let text = buffer_text(&buf, area);

    assert!(text.contains("Diff ("));
    assert!(text.contains("- name = \"Village Square\""));
    assert!(text.contains("+ name = \"Grand Square\""));
    assert!(text.contains("+ allow_revive = true"));
}
