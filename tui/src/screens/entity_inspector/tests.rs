use super::*;
use crate::components::DropdownAction;
use oxide_core::templates::{
    AreaTemplate, ExitTemplate, ItemTemplate, MobTemplate, RoomPortalTemplate, RoomTemplate,
};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use std::collections::HashMap;

fn make_room(id: &str, name: &str, desc: &str) -> RoomTemplate {
    RoomTemplate {
        id: id.to_string(),
        area: "starting_vale".to_string(),
        name: name.to_string(),
        description: desc.to_string(),
        exits: HashMap::new(),
        portals: Vec::new(),
        flags: Vec::new(),
        content: Default::default(),
        allow_revive: false,
        no_weather: false,
        exclude_weather: Vec::new(),
        additional_weather: HashMap::new(),
        script: None,
        z: None,
        sector: None,
        params: HashMap::new(),
    }
}

fn make_test_inspector(rooms: Vec<RoomTemplate>, target_room_id: &str) -> EntityInspectorScreen {
    let mut registry = TemplateRegistry::default();
    let mut area = AreaTemplate {
        id: "starting_vale".to_string(),
        name: "Starting Vale".to_string(),
        description: String::new(),
        rooms: HashMap::new(),
        level_range: Some([1, 10]),
        flags: Vec::new(),
        weather_zone: None,
        no_weather: false,
        weather_matrix: HashMap::new(),
        reset_interval: None,
        credits: None,
        spawns: Vec::new(),
    };
    for r in rooms {
        area.rooms.insert(r.id.clone(), r);
    }
    registry.areas.insert("starting_vale".to_string(), area);

    let mut other_area = AreaTemplate {
        id: "other_area".to_string(),
        name: "Other Area".to_string(),
        description: String::new(),
        rooms: HashMap::new(),
        level_range: Some([1, 10]),
        flags: Vec::new(),
        weather_zone: None,
        no_weather: false,
        weather_matrix: HashMap::new(),
        reset_interval: None,
        credits: None,
        spawns: Vec::new(),
    };
    let mut gate = make_room("gate", "Gate", "A stone gate.");
    gate.area = "other_area".to_string();
    other_area.rooms.insert("gate".to_string(), gate);
    registry.areas.insert("other_area".to_string(), other_area);

    EntityInspectorScreen::new(
        registry,
        "rooms".to_string(),
        target_room_id.to_string(),
        HashMap::new(),
        None,
        false,
    )
}

fn render_inspector(inspector: &mut EntityInspectorScreen, width: u16, height: u16) -> Buffer {
    let area = Rect::new(0, 0, width, height);
    let mut buf = Buffer::empty(area);
    inspector.render(area, &mut buf, None);
    buf
}

fn buf_text(buf: &Buffer) -> String {
    let mut s = String::new();
    for y in buf.area.y..buf.area.y + buf.area.height {
        for x in buf.area.x..buf.area.x + buf.area.width {
            s.push_str(buf[(x, y)].symbol());
        }
        s.push('\n');
    }
    s
}

#[test]
fn test_validate_room_exits_unqualified_and_qualified() {
    let mut room1 = make_room("room1", "Room 1", "");
    room1
        .exits
        .insert("north".into(), ExitTemplate::Simple("room2".into()));
    room1.exits.insert(
        "south".into(),
        ExitTemplate::Simple("other_area:gate".into()),
    );
    let room2 = make_room("room2", "Room 2", "");
    let inspector = make_test_inspector(vec![room1, room2], "room1");
    assert!(inspector.validate_entity().is_empty());
}

#[test]
fn test_validate_room_exits_invalid_destinations() {
    let mut room1 = make_room("room1", "Room 1", "");
    room1
        .exits
        .insert("north".into(), ExitTemplate::Simple("missing_room".into()));
    let inspector = make_test_inspector(vec![room1], "room1");
    let errs = inspector.validate_entity();
    assert_eq!(errs.len(), 1);
    assert!(errs[0].contains("missing_room"));
}

#[test]
fn test_validate_room_portals() {
    let mut room1 = make_room("room1", "Room 1", "");
    room1.portals.push(RoomPortalTemplate {
        keyword: "arch".into(),
        dest: "missing:room".into(),
        description: "Glowing arch.".into(),
        room_desc: None,
        flags: Vec::new(),
    });
    let inspector = make_test_inspector(vec![room1], "room1");
    let errs = inspector.validate_entity();
    assert_eq!(errs.len(), 1);
    assert!(errs[0].contains("portal[0]"));
}

#[test]
fn test_room_exit_upsert_remove_and_modal_roundtrip() {
    let mut room1 = make_room("room1", "Village Square", "A sunny square.");
    room1
        .exits
        .insert("north".into(), ExitTemplate::Simple("room2".into()));
    let room2 = make_room("room2", "Market Stall", "Merchant stalls.");
    let mut inspector = make_test_inspector(vec![room1, room2], "room1");

    // Add a key item so key_id dropdown prioritizes it.
    inspector.registry.items.insert(
        "iron_key".into(),
        ItemTemplate {
            id: "iron_key".into(),
            name: "Heavy Iron Key".into(),
            description: "Opens the north door.".into(),
            item_type: "key".into(),
            ..Default::default()
        },
    );

    // Upsert a detailed locked-door exit with key_id and distance.
    let detailed = ExitTemplate::Detailed {
        dest: "room2".into(),
        door: true,
        closed: true,
        locked: true,
        key_id: Some("iron_key".into()),
        distance: Some(2),
        hidden: false,
    };
    inspector
        .upsert_exit(Some("north"), "north", &detailed)
        .expect("upsert detailed exit");
    assert!(inspector.dirty);

    let toml_out = inspector.serialize_registry_data().expect("serialize");
    let parsed: toml::Value = toml::from_str(&toml_out).expect("parse TOML");
    let exits = dynamic_form::extract_room_exits(&parsed);
    assert_eq!(exits.len(), 1);
    assert_eq!(exits[0].direction, "north");
    assert_eq!(exits[0].exit, detailed);

    let chips = dynamic_form::exit_status_chips(&detailed);
    let chip_labels: Vec<&str> = chips.iter().map(|(l, _)| l.as_str()).collect();
    assert!(chip_labels.contains(&"door"));
    assert!(chip_labels.contains(&"closed"));
    assert!(chip_labels.contains(&"locked"));
    assert!(chip_labels.contains(&"key:iron_key"));
    assert!(chip_labels.contains(&"dist:2"));

    // Open exit modal via `open_exit_modal`, verify fields & save round-trip.
    inspector.open_exit_modal(Some("north"));
    assert!(matches!(inspector.edit_mode, EditMode::ExitModal { .. }));
    let buf = render_inspector(&mut inspector, 100, 32);
    let text = buf_text(&buf);
    assert!(text.contains("Edit Exit: north"));
    assert!(text.contains("Has Door"));
    assert!(text.contains("Key Item"));

    // Esc cancels exit modal cleanly.
    inspector.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(matches!(inspector.edit_mode, EditMode::Idle));

    // Remove exit.
    inspector.remove_exit("north").expect("remove exit");
    let toml_after = inspector.serialize_registry_data().expect("serialize");
    let parsed_after: toml::Value = toml::from_str(&toml_after).expect("parse");
    assert!(dynamic_form::extract_room_exits(&parsed_after).is_empty());
}

#[test]
fn test_cms_borderless_render_tabs_and_2d_keyboard_nav() {
    let mut room1 = make_room(
        "town_square",
        "Village Square",
        "The {yellow bold}square{/} sparkles around a marble fountain.",
    );
    room1
        .exits
        .insert("east".into(), ExitTemplate::Simple("temple".into()));
    let temple = make_room("temple", "Temple", "Quiet sanctuary.");
    let mut inspector = make_test_inspector(vec![room1, temple], "town_square");

    let buf = render_inspector(&mut inspector, 110, 36);
    let text = buf_text(&buf);
    // Sticky header shows badge, display name, ID, action chips, and section tabs.
    assert!(text.contains("ROOM"));
    assert!(text.contains("Village Square"));
    assert!(text.contains("town_square"));
    assert!(text.contains("All"));
    assert!(text.contains("Exits & Portals"));
    // Prose preview renders rich text without literal `{yellow bold}` tags.
    assert!(text.contains("The square sparkles"));
    assert!(!text.contains("{yellow"));

    // Tab switching via `]` moves from All (0) to Identity (1).
    assert_eq!(inspector.active_section_tab, 0);
    inspector.handle_key(KeyEvent::new(KeyCode::Char(']'), KeyModifiers::NONE));
    assert_eq!(inspector.active_section_tab, 1);
    render_inspector(&mut inspector, 110, 36);

    // 2D horizontal navigation moves across ID / Name / Area on the same row.
    assert!(inspector.focus_field_by_path("id"));
    let start_idx = inspector.focus_idx;
    inspector.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
    assert_ne!(inspector.focus_idx, start_idx);

    // Rapid-fire Tab inside EditMode::Inline commits and advances to next inline field.
    inspector.focus_field_by_path("id");
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(inspector.is_inline_typing());
    inspector.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert!(inspector.is_inline_typing());
    let focused_field = inspector.current_focus_target().cloned();
    assert!(matches!(
        focused_field,
        Some(document_model::FocusTarget::Scalar { ref field, .. }) if field == "name"
    ));
    inspector.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(!inspector.is_inline_typing());
}

#[test]
fn test_fuzzy_content_pointer_dropdown_with_display_names() {
    let mut room = make_room("r1", "Hall", "A grand hall.");
    let mut inspector = make_test_inspector(vec![room], "r1");
    let guard: MobTemplate = toml::from_str(
        "id = \"m_guard\"\nname = \"Town Guard\"\ndescription = \"Alert.\"\nlevel = 5\n\n[health]\ncurrent = 50\nmax = 50\n",
    )
    .expect("parse guard");
    let smith: MobTemplate = toml::from_str(
        "id = \"m_smith\"\nname = \"Master Blacksmith\"\ndescription = \"Strong.\"\nlevel = 8\n\n[health]\ncurrent = 80\nmax = 80\n",
    )
    .expect("parse smith");
    inspector.registry.mobs.insert("m_guard".into(), guard);
    inspector.registry.mobs.insert("m_smith".into(), smith);

    let mut dd = inspector.build_dropdown("mob", "", Rect::new(2, 2, 24, 1));
    assert!(dd.searchable);
    // Fuzzy match by display name "bs" -> Master Blacksmith ("m_smith")
    dd.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
    dd.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
    let action = dd.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    if let DropdownAction::Selected(idx) = action {
        assert_eq!(dd.options[idx], "m_smith");
    } else {
        panic!("expected DropdownAction::Selected");
    }

    // Also verify room reference stays valid with unused room suppressed.
    room = make_room("r1", "Hall", "A grand hall.");
    assert_eq!(room.id, "r1");
}

#[test]
fn test_space_toggles_boolean_and_net_zero_dirty_clears() {
    let room1 = make_room("room1", "Village Square", "Cobblestones.");
    let mut inspector = make_test_inspector(vec![room1], "room1");
    render_inspector(&mut inspector, 110, 36);
    assert!(!inspector.dirty);

    // Toggle `allow_revive` on -> dirty, toggle back off -> clean.
    assert!(inspector.focus_field_by_path("allow_revive"));
    inspector.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
    assert!(inspector.dirty);
    assert!(inspector.registry.areas["starting_vale"].rooms["room1"].allow_revive);

    render_inspector(&mut inspector, 110, 36);
    assert!(inspector.focus_field_by_path("allow_revive"));
    inspector.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
    assert!(!inspector.dirty);
    assert!(!inspector.registry.areas["starting_vale"].rooms["room1"].allow_revive);
}

#[test]
fn test_ctrl_c_does_not_insert_inline_char() {
    let room1 = make_room("room1", "Village Square", "Cobblestones.");
    let mut inspector = make_test_inspector(vec![room1], "room1");
    render_inspector(&mut inspector, 110, 36);
    assert!(inspector.focus_field_by_path("name"));
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    inspector.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    if let EditMode::Inline { ref input, .. } = inspector.edit_mode {
        assert_eq!(input.text, "Village Square");
    } else {
        panic!("expected Inline edit mode");
    }
    inspector.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
    if let EditMode::Inline { ref input, .. } = inspector.edit_mode {
        assert_eq!(input.text, "Village Squarec");
    }
}

#[test]
fn test_mode_tabs_click_switches_to_raw_toml_with_soft_wrap() {
    let room1 = make_room(
        "room1",
        "Village Square",
        "A very long cobblestone square description that should soft-wrap cleanly in raw TOML mode without running off the screen edge.",
    );
    let mut inspector = make_test_inspector(vec![room1], "room1");
    render_inspector(&mut inspector, 100, 30);

    let tabs_rect = inspector
        .header_rects
        .mode_tabs_rect
        .expect("mode tabs rect");
    let raw_click = ratatui::crossterm::event::MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: tabs_rect.x + tabs_rect.width.saturating_sub(2),
        row: tabs_rect.y,
        modifiers: KeyModifiers::NONE,
    };
    inspector.handle_mouse(raw_click, Rect::new(0, 0, 100, 30));
    assert_eq!(inspector.view_mode, ViewMode::RawToml);
    assert!(inspector.raw_editor.soft_wrap);

    let buf = render_inspector(&mut inspector, 70, 24);
    let text = buf_text(&buf);
    assert!(text.contains("Wrap: On"));
}

#[test]
fn test_duplicate_rewrites_internal_id_and_raw_toml_roundtrip() {
    let room1 = make_room("room1", "Village Square", "Cobblestones.");
    let mut inspector = make_test_inspector(vec![room1], "room1");
    inspector.duplicate_entity();
    assert_eq!(inspector.template_id, "room1_copy");
    assert!(inspector.dirty);
    assert!(inspector.is_draft);

    let serialized = inspector.serialize_registry_data().expect("serialize");
    assert!(serialized.contains("id = \"room1_copy\""));
}

#[test]
fn test_full_viewport_mouse_hover_sweep_and_inline_click_above_canvas() {
    let mut room1 = make_room("room1", "Village Square", "Cobblestones.");
    room1
        .exits
        .insert("north".into(), ExitTemplate::Simple("room2".into()));
    room1
        .content
        .mobs
        .push(oxide_core::templates::MobSpawnEntry {
            template_id: "guard".into(),
            count: 2,
            respawn_secs: None,
        });
    let room2 = make_room("room2", "Market", "Bustling stalls.");
    let mut inspector = make_test_inspector(vec![room1, room2], "room1");
    let area = Rect::new(0, 0, 100, 32);
    let mut buf = Buffer::empty(area);

    // Sweep mouse hover across every coordinate in the viewport.
    for row in 0..area.height {
        for col in (0..area.width).step_by(5) {
            inspector.render(area, &mut buf, Some((col, row)));
        }
    }

    // Start inline editing and click above canvas.y (row 0) — must not underflow/panic.
    assert!(inspector.focus_field_by_path("name"));
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(inspector.is_inline_typing());
    let click_above = ratatui::crossterm::event::MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 10,
        row: 0,
        modifiers: KeyModifiers::NONE,
    };
    inspector.handle_mouse(click_above, area);
}

#[test]
fn test_exits_count_empty_room_exit_and_collapsed_section_tab_expands() {
    let empty_room = make_room("empty_r", "Empty Room", "Nothing here.");
    let mut inspector = make_test_inspector(vec![empty_room], "empty_r");
    // Empty rooms must still expose ExitsCollection and never inflate exit counts.
    let exits_sec = inspector
        .doc
        .sections
        .iter()
        .find(|s| s.id == "exits")
        .expect("exits section");
    assert!(!exits_sec.collapsed);
    assert!(
        exits_sec
            .blocks
            .iter()
            .any(|b| matches!(b, document_model::FormBlock::ExitsCollection(_)))
    );

    // Selecting a normally collapsed/empty section tab must expand it and show its fields.
    let empty_tab_idx = inspector
        .section_tabs
        .data
        .iter()
        .position(|d| d.as_deref() == Some("general"))
        .expect("general tab");
    inspector.select_section_tab(empty_tab_idx);
    let general_sec = inspector
        .doc
        .sections
        .iter()
        .find(|s| s.id == "general")
        .expect("general section");
    assert!(!general_sec.collapsed);
    assert!(!inspector.placed_targets.is_empty());

    // Detailed exit must count as 1 exit, not 1 per subkey.
    let detailed = ExitTemplate::Detailed {
        dest: "empty_r".into(),
        door: true,
        closed: true,
        locked: false,
        key_id: None,
        distance: Some(2),
        hidden: false,
    };
    inspector
        .upsert_exit(None, "north", &detailed)
        .expect("upsert");
    let exits_sec = inspector
        .doc
        .sections
        .iter()
        .find(|s| s.id == "exits")
        .expect("exits section");
    assert_eq!(exits_sec.filled, 1);

    // Mouse-wheel scroll must persist across re-renders (follow_focus == false).
    inspector.select_section_tab(0);
    let area = Rect::new(0, 0, 90, 12);
    let mut buf = Buffer::empty(area);
    inspector.render(area, &mut buf, None);
    inspector.handle_mouse(
        ratatui::crossterm::event::MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 20,
            row: 6,
            modifiers: KeyModifiers::NONE,
        },
        area,
    );
    let after_wheel = inspector.doc_scroll.offset;
    assert!(after_wheel > 0);
    inspector.render(area, &mut buf, None);
    assert_eq!(inspector.doc_scroll.offset, after_wheel);
}

#[test]
fn test_exit_modal_prioritizes_same_area_bare_room_ids() {
    let r1 = make_room("r1", "Square", "Start.");
    let r2 = make_room("r2", "Inn", "Warm.");
    let mut inspector = make_test_inspector(vec![r1, r2], "r1");
    inspector.open_exit_modal(None);
    if let EditMode::ExitModal { ref modal, .. } = inspector.edit_mode {
        let dest_field = modal
            .fields
            .iter()
            .find(|f| f.key == "dest")
            .expect("dest field");
        if let crate::components::RecordFieldValue::Select { options, .. } = &dest_field.value {
            assert_eq!(options.first().map(String::as_str), Some("r2"));
            assert!(options.iter().any(|o| o == "other_area:gate"));
        } else {
            panic!("expected Select for dest");
        }
    } else {
        panic!("expected ExitModal");
    }
}

#[test]
fn test_ai_mode_dropdown_omits_aggressive_alias_and_normalizes_selection() {
    let mut registry = TemplateRegistry::default();
    let mob = MobTemplate {
        id: "wolf".to_string(),
        name: "Wolf".to_string(),
        description: String::new(),
        short_desc: String::new(),
        level: 1,
        attributes: oxide_core::templates::RaceAttributes::default(),
        health: oxide_core::templates::HealthBounds {
            current: 10,
            max: 10,
        },
        armor: 0,
        damage: None,
        damage_type: None,
        unarmed_attack: None,
        race: None,
        size: "medium".to_string(),
        equipment: Vec::new(),
        xp_value: 0,
        loot: oxide_core::templates::LootTable::default(),
        ai_mode: "aggressive".to_string(),
        patrol_route: Vec::new(),
        wander_rooms: Vec::new(),
        wander_area: false,
        aggro_range: 0,
        aggro_players: false,
        aggro_mobs: false,
        aggro_race: Vec::new(),
        factions: Vec::new(),
        aggro_factions: Vec::new(),
        faction_aggro_threshold: None,
        kill_impacts_faction: false,
        kill_faction_propagate: true,
        kill_faction_impacts: Vec::new(),
        trainer_types: Vec::new(),
        languages: Vec::new(),
        shop: None,
        friendly: false,
        banker: false,
        skills: Vec::new(),
        scripts: Vec::new(),
        params: HashMap::new(),
    };
    registry.mobs.insert(mob.id.clone(), mob);

    let inspector = EntityInspectorScreen::new(
        registry,
        "mobs".to_string(),
        "wolf".to_string(),
        HashMap::new(),
        None,
        false,
    );

    let opts = inspector
        .get_dropdown_options("ai_mode")
        .expect("ai_mode dropdown options");
    assert_eq!(opts, vec!["idle", "wander", "patrol", "aggro"]);

    let dd = inspector.build_dropdown("ai_mode", "aggressive", Rect::new(0, 0, 20, 1));
    assert_eq!(
        dd.options.get(dd.selected).map(String::as_str),
        Some("aggro")
    );

    let errors = inspector.validate_entity();
    assert!(
        errors.iter().all(|e| !e.contains("ai_mode")),
        "legacy 'aggressive' ai_mode should remain valid: {errors:?}"
    );
}

#[test]
fn test_ai_mode_surfaces_mode_specific_fields_when_empty_hidden() {
    let mut registry = TemplateRegistry::default();
    let mut area = AreaTemplate {
        id: "starting_vale".to_string(),
        name: "Starting Vale".to_string(),
        description: String::new(),
        rooms: HashMap::new(),
        level_range: Some([1, 10]),
        flags: Vec::new(),
        weather_zone: None,
        no_weather: false,
        weather_matrix: HashMap::new(),
        reset_interval: None,
        credits: None,
        spawns: Vec::new(),
    };
    area.rooms.insert(
        "town_square".to_string(),
        make_room("town_square", "Town Square", "Center."),
    );
    registry.areas.insert("starting_vale".to_string(), area);

    let mob = MobTemplate {
        id: "guard".to_string(),
        name: "Guard".to_string(),
        description: String::new(),
        short_desc: String::new(),
        level: 5,
        attributes: oxide_core::templates::RaceAttributes::default(),
        health: oxide_core::templates::HealthBounds {
            current: 50,
            max: 50,
        },
        armor: 2,
        damage: None,
        damage_type: None,
        unarmed_attack: None,
        race: None,
        size: "medium".to_string(),
        equipment: Vec::new(),
        xp_value: 0,
        loot: oxide_core::templates::LootTable::default(),
        ai_mode: "idle".to_string(),
        patrol_route: Vec::new(),
        wander_rooms: Vec::new(),
        wander_area: false,
        aggro_range: 0,
        aggro_players: false,
        aggro_mobs: false,
        aggro_race: Vec::new(),
        factions: Vec::new(),
        aggro_factions: Vec::new(),
        faction_aggro_threshold: None,
        kill_impacts_faction: false,
        kill_faction_propagate: true,
        kill_faction_impacts: Vec::new(),
        trainer_types: Vec::new(),
        languages: Vec::new(),
        shop: None,
        friendly: false,
        banker: false,
        skills: Vec::new(),
        scripts: Vec::new(),
        params: HashMap::new(),
    };
    registry.mobs.insert(mob.id.clone(), mob);

    let mut inspector = EntityInspectorScreen::new(
        registry,
        "mobs".to_string(),
        "guard".to_string(),
        HashMap::new(),
        None,
        false,
    );
    assert!(!inspector.show_empty_fields);

    let has_field = |insp: &EntityInspectorScreen, key: &str| {
        insp.placed_targets
            .iter()
            .any(|pt| pt.target.field_key() == Some(key))
    };

    // Idle mode: patrol_route, wander_area (false), and wander_rooms are hidden.
    assert!(has_field(&inspector, "ai_mode"));
    assert!(!has_field(&inspector, "patrol_route"));
    assert!(!has_field(&inspector, "wander_area"));
    assert!(!has_field(&inspector, "wander_rooms"));

    // Patrol mode: patrol_route surfaces immediately after ai_mode.
    inspector
        .update_registry("ai_mode", "patrol")
        .expect("set patrol");
    inspector.load_table();
    let ai_idx = inspector
        .placed_targets
        .iter()
        .position(|pt| pt.target.field_key() == Some("ai_mode"))
        .expect("ai_mode target");
    let patrol_idx = inspector
        .placed_targets
        .iter()
        .position(|pt| pt.target.field_key() == Some("patrol_route"))
        .expect("patrol_route should appear when ai_mode == patrol");
    assert!(patrol_idx > ai_idx);
    let behavior_sec = inspector
        .doc
        .sections
        .iter()
        .find(|s| s.id == "behavior")
        .expect("behavior section");
    assert!(behavior_sec.blocks.iter().any(|b| matches!(
        b,
        document_model::FormBlock::ChipField(c) if c.field == "patrol_route"
    )));
    assert!(inspector.get_dropdown_options("patrol_route").is_none());

    // Wander mode: wander_area (Bool) and wander_rooms (ChipField with room picker) surface.
    inspector
        .update_registry("ai_mode", "wander")
        .expect("set wander");
    inspector.load_table();
    assert!(inspector.placed_targets.iter().any(|pt| matches!(
        &pt.target,
        FocusTarget::Bool { field, .. } if field == "wander_area"
    )));
    assert!(inspector.placed_targets.iter().any(|pt| matches!(
        &pt.target,
        FocusTarget::ChipField { field, .. } if field == "wander_rooms"
    )));
    assert!(
        inspector
            .get_dropdown_options("wander_rooms")
            .is_some_and(|opts| opts.contains(&"town_square".to_string()))
    );

    // Aggro mode: aggro_range, aggro_players, aggro_mobs, and aggro_race surface.
    inspector
        .update_registry("ai_mode", "aggro")
        .expect("set aggro");
    inspector.load_table();
    for key in ["aggro_range", "aggro_players", "aggro_mobs", "aggro_race"] {
        assert!(has_field(&inspector, key), "expected {key} in aggro mode");
    }
}

#[test]
fn test_all_mode_partial_scroll_and_custom_params_click_preserve_content() {
    use oxide_core::templates::{CountRange, LootEntry, LootTable, MobEquipmentEntry};

    let mut registry = TemplateRegistry::default();
    let mob = MobTemplate {
        id: "goblin_raider".to_string(),
        name: "Goblin Raider".to_string(),
        description: "A fierce raider.".to_string(),
        short_desc: "a goblin raider".to_string(),
        level: 4,
        attributes: oxide_core::templates::RaceAttributes::default(),
        health: oxide_core::templates::HealthBounds {
            current: 55,
            max: 55,
        },
        armor: 0,
        damage: None,
        damage_type: None,
        unarmed_attack: None,
        race: None,
        size: "small".to_string(),
        equipment: vec![
            MobEquipmentEntry {
                template_id: "rusted_dagger".to_string(),
                slot: "weapon".to_string(),
            },
            MobEquipmentEntry {
                template_id: "leather_vest".to_string(),
                slot: "torso".to_string(),
            },
            MobEquipmentEntry {
                template_id: "wooden_buckler".to_string(),
                slot: "shield".to_string(),
            },
            MobEquipmentEntry {
                template_id: "worn_boots".to_string(),
                slot: "feet".to_string(),
            },
        ],
        xp_value: 100,
        loot: LootTable {
            entries: vec![
                LootEntry {
                    item: "copper_coin".to_string(),
                    chance: 80,
                    count: Some(CountRange { min: 1, max: 3 }),
                    treasure_class: None,
                },
                LootEntry {
                    item: "tower_key".to_string(),
                    chance: 55,
                    count: Some(CountRange { min: 1, max: 1 }),
                    treasure_class: None,
                },
                LootEntry {
                    item: "leather_vest".to_string(),
                    chance: 15,
                    count: Some(CountRange { min: 1, max: 1 }),
                    treasure_class: None,
                },
                LootEntry {
                    item: "rusted_dagger".to_string(),
                    chance: 8,
                    count: Some(CountRange { min: 1, max: 1 }),
                    treasure_class: None,
                },
                LootEntry {
                    item: "goblin_skull".to_string(),
                    chance: 50,
                    count: Some(CountRange { min: 1, max: 1 }),
                    treasure_class: None,
                },
            ],
        },
        ai_mode: "wander".to_string(),
        patrol_route: Vec::new(),
        wander_rooms: vec!["camp".to_string()],
        wander_area: false,
        aggro_range: 8,
        aggro_players: true,
        aggro_mobs: false,
        aggro_race: Vec::new(),
        factions: Vec::new(),
        aggro_factions: Vec::new(),
        faction_aggro_threshold: None,
        kill_impacts_faction: false,
        kill_faction_propagate: true,
        kill_faction_impacts: Vec::new(),
        trainer_types: Vec::new(),
        languages: vec!["goblin".to_string()],
        shop: None,
        friendly: false,
        banker: false,
        skills: Vec::new(),
        scripts: Vec::new(),
        params: HashMap::new(),
    };
    registry.mobs.insert(mob.id.clone(), mob);

    let mut inspector = EntityInspectorScreen::new(
        registry,
        "mobs".to_string(),
        "goblin_raider".to_string(),
        HashMap::new(),
        None,
        false,
    );
    let area = Rect::new(0, 0, 100, 20);
    let mut buf = Buffer::empty(area);
    inspector.render(area, &mut buf, None);

    // 1. Scroll so the loot.entries collection header is above scroll_y,
    //    and verify remaining loot entries STILL render (no top-edge vanishing).
    let loot_hdr = inspector
        .placed_targets
        .iter()
        .find(|pt| matches!(&pt.target, FocusTarget::ArrayHeader { field, .. } if field == "loot.entries"))
        .expect("loot.entries header")
        .clone();
    inspector.follow_focus = false;
    inspector.doc_scroll.offset = (loot_hdr.rect.y + 2) as usize;
    let mut buf = Buffer::empty(area);
    inspector.render(area, &mut buf, None);
    let text = buf_text(&buf);
    assert!(
        text.contains("leather_vest") || text.contains("rusted_dagger"),
        "expected partially scrolled loot.entries items to remain visible:\n{text}"
    );

    // 2. Clicking a non-interactive gap row inside the visible canvas must NOT
    //    open an editor or snap scroll_y back to focus.
    let offset_before_margin = inspector.doc_scroll.offset;
    assert!(offset_before_margin > 0);
    let gap_row = (0..inspector.last_canvas_area.height)
        .find(|dy| {
            let vy = inspector.doc_scroll.offset as u16 + dy;
            inspector
                .placed_targets
                .iter()
                .all(|pt| vy < pt.rect.y || vy >= pt.rect.y + pt.rect.height)
        })
        .expect("visible gap row between blocks");
    inspector.handle_mouse(
        ratatui::crossterm::event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: inspector.last_canvas_area.x + 4,
            row: inspector.last_canvas_area.y + gap_row,
            modifiers: KeyModifiers::NONE,
        },
        area,
    );
    let mut buf = Buffer::empty(area);
    inspector.render(area, &mut buf, None);
    assert_eq!(inspector.doc_scroll.offset, offset_before_margin);

    // 3. Scroll down to Custom Params and click its header to expand it.
    let params_hdr = inspector
        .placed_targets
        .iter()
        .find(|pt| matches!(&pt.target, FocusTarget::SectionHeader { section_id, .. } if section_id == "params"))
        .expect("params section header")
        .clone();
    inspector.follow_focus = false;
    let canvas_h = inspector.last_canvas_area.height;
    inspector.doc_scroll.offset =
        params_hdr.rect.y.saturating_sub(canvas_h.saturating_sub(3)) as usize;
    let mut buf = Buffer::empty(area);
    inspector.render(area, &mut buf, None);

    let click_row = inspector.last_canvas_area.y
        + params_hdr
            .rect
            .y
            .saturating_sub(inspector.doc_scroll.offset as u16);
    inspector.handle_mouse(
        ratatui::crossterm::event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: inspector.last_canvas_area.x + 4,
            row: click_row,
            modifiers: KeyModifiers::NONE,
        },
        area,
    );
    let mut buf = Buffer::empty(area);
    inspector.render(area, &mut buf, None);
    let after_click_text = buf_text(&buf);
    assert!(
        inspector.expanded_empty_sections.contains("params"),
        "expected params section to expand on click"
    );
    assert!(
        after_click_text.contains("CUSTOM PARAMS"),
        "expected CUSTOM PARAMS header to remain visible:\n{after_click_text}"
    );
    assert!(
        after_click_text.contains("goblin_skull") || after_click_text.contains("rusted_dagger"),
        "expected preceding loot entries to remain visible after expanding Custom Params:\n{after_click_text}"
    );
}

#[test]
fn test_mob_faction_fields_contextual_visibility_and_validation() {
    use oxide_core::templates::{FactionDef, MobFactionEntry, MobKillFactionImpact};

    let mut registry = TemplateRegistry::default();
    registry.factions.insert(
        "town_guard".to_string(),
        FactionDef {
            id: "town_guard".to_string(),
            name: "Town Guard".to_string(),
            description: String::new(),
            starting_standing: 0,
            min_standing: -1000,
            max_standing: 1000,
            ranks: Vec::new(),
            relationships: HashMap::new(),
            aggro_below: -500,
        },
    );
    registry.factions.insert(
        "syndicate".to_string(),
        FactionDef {
            id: "syndicate".to_string(),
            name: "Sewer Syndicate".to_string(),
            description: String::new(),
            starting_standing: 0,
            min_standing: -1000,
            max_standing: 1000,
            ranks: Vec::new(),
            relationships: HashMap::new(),
            aggro_below: -500,
        },
    );
    let mob = MobTemplate {
        id: "captain".to_string(),
        name: "Captain".to_string(),
        description: String::new(),
        short_desc: String::new(),
        level: 10,
        attributes: oxide_core::templates::RaceAttributes::default(),
        health: oxide_core::templates::HealthBounds {
            current: 100,
            max: 100,
        },
        armor: 5,
        damage: None,
        damage_type: None,
        unarmed_attack: None,
        race: None,
        size: "medium".to_string(),
        equipment: Vec::new(),
        xp_value: 0,
        loot: oxide_core::templates::LootTable::default(),
        ai_mode: "idle".to_string(),
        patrol_route: Vec::new(),
        wander_rooms: Vec::new(),
        wander_area: false,
        aggro_range: 0,
        aggro_players: false,
        aggro_mobs: false,
        aggro_race: Vec::new(),
        factions: vec![MobFactionEntry {
            faction_id: "town_guard".to_string(),
            standing: 250,
        }],
        aggro_factions: Vec::new(),
        faction_aggro_threshold: None,
        kill_impacts_faction: false,
        kill_faction_propagate: true,
        kill_faction_impacts: Vec::new(),
        trainer_types: Vec::new(),
        languages: Vec::new(),
        shop: None,
        friendly: false,
        banker: false,
        skills: Vec::new(),
        scripts: Vec::new(),
        params: HashMap::new(),
    };
    registry.mobs.insert(mob.id.clone(), mob);

    let mut inspector = EntityInspectorScreen::new(
        registry,
        "mobs".to_string(),
        "captain".to_string(),
        HashMap::new(),
        None,
        false,
    );

    let has_field = |insp: &EntityInspectorScreen, key: &str| {
        insp.placed_targets
            .iter()
            .any(|pt| pt.target.field_key() == Some(key))
    };

    // Always show factions and kill_impacts_faction; hide conditional fields initially.
    assert!(has_field(&inspector, "factions"));
    assert!(has_field(&inspector, "kill_impacts_faction"));
    assert!(!has_field(&inspector, "aggro_factions"));
    assert!(!has_field(&inspector, "faction_aggro_threshold"));
    assert!(!has_field(&inspector, "kill_faction_propagate"));
    assert!(!has_field(&inspector, "kill_faction_impacts"));

    // Enabling aggro_mobs surfaces aggro_factions (with searchable display names).
    inspector
        .update_registry("aggro_mobs", "true")
        .expect("enable aggro_mobs");
    inspector.load_table();
    assert!(has_field(&inspector, "aggro_factions"));
    let dd_items = inspector
        .get_dropdown_items("aggro_factions")
        .expect("aggro_factions dropdown");
    assert!(
        dd_items
            .iter()
            .any(|(id, name)| id == "syndicate" && name.as_deref() == Some("Sewer Syndicate"))
    );

    // Populating aggro_factions surfaces faction_aggro_threshold, which can be set & cleared.
    inspector
        .update_primitive_array("aggro_factions", &["syndicate".to_string()])
        .expect("set aggro_factions");
    inspector.load_table();
    assert!(has_field(&inspector, "faction_aggro_threshold"));
    inspector
        .update_registry("faction_aggro_threshold", "-100")
        .expect("set threshold");
    assert_eq!(
        inspector
            .registry
            .mobs
            .get("captain")
            .unwrap()
            .faction_aggro_threshold,
        Some(-100)
    );
    inspector
        .update_registry("faction_aggro_threshold", "")
        .expect("clear threshold");
    assert_eq!(
        inspector
            .registry
            .mobs
            .get("captain")
            .unwrap()
            .faction_aggro_threshold,
        None
    );

    // Enabling kill_impacts_faction surfaces kill_faction_propagate and kill_faction_impacts.
    inspector
        .update_registry("kill_impacts_faction", "true")
        .expect("enable kill_impacts_faction");
    inspector.load_table();
    assert!(has_field(&inspector, "kill_faction_propagate"));
    assert!(has_field(&inspector, "kill_faction_impacts"));

    // Validation flags unknown faction IDs across all three fields.
    if let Some(m) = inspector.registry.mobs.get_mut("captain") {
        m.factions.push(MobFactionEntry {
            faction_id: "ghost".to_string(),
            standing: 0,
        });
        m.aggro_factions.push("bogus".to_string());
        m.kill_faction_impacts.push(MobKillFactionImpact {
            faction_id: "phantom".to_string(),
            amount: -10,
        });
    }
    let errs = inspector.validate_entity();
    assert!(errs.iter().any(|e| e.contains("factions[1].faction_id")));
    assert!(errs.iter().any(|e| e.contains("aggro_factions")));
    assert!(
        errs.iter()
            .any(|e| e.contains("kill_faction_impacts[0].faction_id"))
    );
}

#[test]
fn test_indented_subsections_and_canonical_combat_attributes() {
    // 1. Mob: Combat & Stats splits into top-level fields + indented Health / Attributes / Unarmed Attack.
    let mut registry = TemplateRegistry::default();
    let mob = MobTemplate {
        id: "hero".to_string(),
        name: "Hero".to_string(),
        description: "A test hero.".to_string(),
        short_desc: "a hero".to_string(),
        level: 5,
        attributes: oxide_core::templates::RaceAttributes {
            strength: 14,
            dexterity: 12,
            constitution: 13,
            intelligence: 10,
            wisdom: 9,
            charisma: 8,
        },
        health: oxide_core::templates::HealthBounds {
            current: 55,
            max: 55,
        },
        armor: 2,
        damage: None,
        damage_type: None,
        unarmed_attack: None,
        race: None,
        size: "medium".to_string(),
        equipment: Vec::new(),
        xp_value: 100,
        loot: oxide_core::templates::LootTable::default(),
        ai_mode: "idle".to_string(),
        patrol_route: Vec::new(),
        wander_rooms: Vec::new(),
        wander_area: false,
        aggro_range: 0,
        aggro_players: false,
        aggro_mobs: false,
        aggro_race: Vec::new(),
        factions: Vec::new(),
        aggro_factions: Vec::new(),
        faction_aggro_threshold: None,
        kill_impacts_faction: false,
        kill_faction_propagate: true,
        kill_faction_impacts: Vec::new(),
        trainer_types: Vec::new(),
        languages: Vec::new(),
        shop: None,
        friendly: false,
        banker: false,
        skills: Vec::new(),
        scripts: Vec::new(),
        params: HashMap::new(),
    };
    registry.mobs.insert(mob.id.clone(), mob);

    let mut mob_insp = EntityInspectorScreen::new(
        registry,
        "mobs".to_string(),
        "hero".to_string(),
        HashMap::new(),
        None,
        false,
    );
    let combat = mob_insp
        .doc
        .sections
        .iter()
        .find(|s| s.id == "combat")
        .expect("combat section");
    let attr_block = combat
        .blocks
        .iter()
        .find_map(|b| match b {
            document_model::FormBlock::FieldGrid { heading, fields }
                if heading.as_deref() == Some("Attributes") =>
            {
                Some(fields)
            }
            _ => None,
        })
        .expect("Attributes FieldGrid sub-section");
    let attr_labels: Vec<&str> = attr_block.iter().map(|f| f.label.as_str()).collect();
    assert_eq!(
        attr_labels,
        vec![
            "Strength",
            "Dexterity",
            "Constitution",
            "Intelligence",
            "Wisdom",
            "Charisma"
        ]
    );
    let area = Rect::new(0, 0, 100, 40);
    let buf = render_inspector(&mut mob_insp, 100, 40);
    let text = buf_text(&buf);
    assert!(text.contains("Attributes"));
    assert!(text.contains("Strength"));
    assert!(!text.contains("Attributes Strength"));

    let level_pt = mob_insp
        .placed_targets
        .iter()
        .find(|pt| pt.target.field_key() == Some("level"))
        .expect("level target");
    let str_pt = mob_insp
        .placed_targets
        .iter()
        .find(|pt| pt.target.field_key() == Some("attributes.strength"))
        .expect("attributes.strength target");
    assert_eq!(level_pt.rect.x, 0);
    assert_eq!(str_pt.rect.x, 2);

    // 2. Room: Content & Scripts collections (Items / Mobs) are indented beneath the section header.
    let mut room = make_room("r1", "Hall", "A grand hall.");
    room.content
        .items
        .push(oxide_core::templates::ItemSpawnEntry {
            template_id: "torch".to_string(),
            count: 1,
        });
    room.content
        .mobs
        .push(oxide_core::templates::MobSpawnEntry {
            template_id: "guard".to_string(),
            count: 1,
            respawn_secs: Some(300),
        });
    let mut room_insp = make_test_inspector(vec![room], "r1");
    let _ = render_inspector(&mut room_insp, area.width, area.height);
    let content_hdr = room_insp
        .placed_targets
        .iter()
        .find(|pt| matches!(&pt.target, FocusTarget::SectionHeader { section_id, .. } if section_id == "content"))
        .expect("content section header");
    let items_hdr = room_insp
        .placed_targets
        .iter()
        .find(|pt| matches!(&pt.target, FocusTarget::ArrayHeader { field, .. } if field == "content.items"))
        .expect("content.items header");
    let mobs_hdr = room_insp
        .placed_targets
        .iter()
        .find(|pt| matches!(&pt.target, FocusTarget::ArrayHeader { field, .. } if field == "content.mobs"))
        .expect("content.mobs header");
    assert_eq!(content_hdr.rect.x, 0);
    assert_eq!(items_hdr.rect.x, 2);
    assert_eq!(mobs_hdr.rect.x, 2);
}

#[test]
fn test_multiselect_labels_no_matches_and_search_click_and_item_contextual_fields() {
    let mut registry = TemplateRegistry::default();
    let item = ItemTemplate {
        id: "dagger".to_string(),
        name: "Dagger".to_string(),
        description: "Sharp.".to_string(),
        item_type: "weapon".to_string(),
        subtype: "dagger".to_string(),
        rarity: "common".to_string(),
        quality: "standard".to_string(),
        level_requirement: 1,
        weight: 1.0,
        value: 10,
        equipment: None,
        weapon: None,
        armor: None,
        consumable: None,
        container: None,
        durability: None,
        set: None,
        flags: Vec::new(),
        allowed_classes: Vec::new(),
        allowed_races: Vec::new(),
        allowed_alignments: Vec::new(),
        requires_skill: None,
        triggers: Vec::new(),
        params: HashMap::new(),
    };
    registry.items.insert(item.id.clone(), item);

    // Weapon item surfaces weapon.* fields even with show_empty_fields == false.
    let item_insp = EntityInspectorScreen::new(
        registry.clone(),
        "items".to_string(),
        "dagger".to_string(),
        HashMap::new(),
        None,
        false,
    );
    assert!(
        item_insp
            .placed_targets
            .iter()
            .any(|pt| pt.target.field_key() == Some("weapon.damage"))
    );

    // Empty room injects portals, content.items, content.mobs when empty fields are shown.
    let room = make_room("empty_r", "Empty", "Blank.");
    let mut room_insp = make_test_inspector(vec![room], "empty_r");
    room_insp.show_empty_fields = true;
    room_insp.load_table();
    for key in ["portals", "content.items", "content.mobs"] {
        assert!(
            room_insp
                .placed_targets
                .iter()
                .any(|pt| pt.target.field_key() == Some(key)),
            "expected room to expose {key}"
        );
    }

    // MultiSelect renders display labels, shows "No matches", and ignores search-bar clicks.
    room_insp.edit_mode = EditMode::MultiSelect {
        field: "aggro_factions".to_string(),
        selection: 0,
        options: vec!["syndicate".to_string()],
        labels: vec![Some("Sewer Syndicate".to_string())],
        selected: HashSet::new(),
        filter_input: TextInput::new(),
    };
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    room_insp.render(area, &mut buf, None);
    let txt = buf_text(&buf);
    assert!(txt.contains("Sewer Syndicate"), "expected label:\n{txt}");

    let dd_rect = room_insp.dropdown_rect.expect("dropdown_rect");
    room_insp.handle_mouse(
        ratatui::crossterm::event::MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: dd_rect.x + 4,
            row: dd_rect.y + 1, // search bar
            modifiers: KeyModifiers::NONE,
        },
        area,
    );
    assert!(matches!(room_insp.edit_mode, EditMode::MultiSelect { .. }));

    if let EditMode::MultiSelect { filter_input, .. } = &mut room_insp.edit_mode {
        filter_input.text = "zzzzzz".to_string();
    }
    let mut buf = Buffer::empty(area);
    room_insp.render(area, &mut buf, None);
    assert!(buf_text(&buf).contains("No matches"));
}

#[test]
fn test_renaming_id_keeps_entity_editable() {
    let mut insp = make_test_inspector(vec![make_room("square", "Square", "")], "square");
    insp.category = "areas".to_string();
    insp.template_id = "starting_vale".to_string();
    insp.original_id = "starting_vale".to_string();
    let mut target = insp.registry.clone();

    assert!(insp.update_registry("id", "other_area").is_err());
    assert!(insp.update_registry("id", "").is_err());

    insp.update_registry("id", "new_vale").unwrap();
    insp.apply_changes(&mut target);
    insp.update_registry("name", "New Vale").unwrap();
    insp.update_registry("no_weather", "true").unwrap();
    insp.apply_changes(&mut target);

    assert!(!target.areas.contains_key("starting_vale"));
    let area = &target.areas["new_vale"];
    assert_eq!(area.name, "New Vale");
    assert!(area.no_weather);
    assert_eq!(area.rooms["square"].area, "new_vale");
}
