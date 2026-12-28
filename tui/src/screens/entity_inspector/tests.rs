use super::*;
use crate::theme;
use oxide_core::templates::{AreaTemplate, ExitTemplate, RoomPortalTemplate, RoomTemplate};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use std::collections::HashMap;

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
    other_area.rooms.insert(
        "gate".to_string(),
        RoomTemplate {
            id: "gate".to_string(),
            area: "other_area".to_string(),
            name: "Gate".to_string(),
            description: String::new(),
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
        },
    );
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

#[test]
fn test_validate_room_exits_unqualified_and_qualified() {
    let mut room1 = RoomTemplate {
        id: "room1".to_string(),
        area: "starting_vale".to_string(),
        name: "Room 1".to_string(),
        description: String::new(),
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
    };
    room1.exits.insert(
        "north".to_string(),
        ExitTemplate::Simple("room2".to_string()),
    );
    room1.exits.insert(
        "east".to_string(),
        ExitTemplate::Simple("starting_vale:room2".to_string()),
    );
    room1.exits.insert(
        "south".to_string(),
        ExitTemplate::Simple("other_area:gate".to_string()),
    );

    let room2 = RoomTemplate {
        id: "room2".to_string(),
        area: "starting_vale".to_string(),
        name: "Room 2".to_string(),
        description: String::new(),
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
    };

    let inspector = make_test_inspector(vec![room1, room2], "room1");
    let errors = inspector.validate_entity();
    assert!(errors.is_empty(), "expected no errors, got: {:?}", errors);
}

#[test]
fn test_validate_room_exits_invalid_destinations() {
    let mut room1 = RoomTemplate {
        id: "room1".to_string(),
        area: "starting_vale".to_string(),
        name: "Room 1".to_string(),
        description: String::new(),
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
    };
    room1.exits.insert(
        "north".to_string(),
        ExitTemplate::Simple("nonexistent".to_string()),
    );
    room1.exits.insert(
        "east".to_string(),
        ExitTemplate::Simple("starting_vale:nonexistent".to_string()),
    );
    room1.exits.insert(
        "south".to_string(),
        ExitTemplate::Simple("missing_area:gate".to_string()),
    );

    let inspector = make_test_inspector(vec![room1], "room1");
    let errors = inspector.validate_entity();
    assert_eq!(errors.len(), 3, "expected 3 errors, got: {:?}", errors);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("exit.north")
                && e.contains("does not exist in area 'starting_vale'"))
    );
    assert!(
        errors.iter().any(
            |e| e.contains("exit.east") && e.contains("does not exist in area 'starting_vale'")
        )
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("exit.south")
                && e.contains("references unknown area 'missing_area'"))
    );
}

#[test]
fn test_validate_room_portals() {
    let room1 = RoomTemplate {
        id: "room1".to_string(),
        area: "starting_vale".to_string(),
        name: "Room 1".to_string(),
        description: String::new(),
        exits: HashMap::new(),
        portals: vec![
            RoomPortalTemplate {
                keyword: "portal1".to_string(),
                dest: "other_area:gate".to_string(),
                description: "A portal".to_string(),
                room_desc: None,
                flags: Vec::new(),
            },
            RoomPortalTemplate {
                keyword: "portal2".to_string(),
                dest: "invalid_area:room".to_string(),
                description: "Broken portal".to_string(),
                room_desc: None,
                flags: Vec::new(),
            },
        ],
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
    };

    let inspector = make_test_inspector(vec![room1], "room1");
    let errors = inspector.validate_entity();
    assert_eq!(errors.len(), 1, "expected 1 error, got: {:?}", errors);
    assert!(
        errors[0].contains("portal[1]")
            && errors[0].contains("references unknown area 'invalid_area'")
    );
}

#[test]
fn ctrl_c_does_not_insert_inline_char_but_bare_c_still_does() {
    let room1 = RoomTemplate {
        id: "room1".to_string(),
        area: "starting_vale".to_string(),
        name: "Room 1".to_string(),
        description: String::new(),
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
    };
    let mut inspector = make_test_inspector(vec![room1], "room1");
    let id_row = inspector
        .row_metadata
        .iter()
        .position(|m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "id"))
        .expect("id row should exist");
    inspector.start_edit(id_row);
    let original = inspector.table.rows[id_row][1].clone();

    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    inspector.handle_key_inline(ctrl_c);
    assert_eq!(
        inspector.table.rows[id_row][1], original,
        "Ctrl+C must not insert 'c' into the inline field"
    );

    let bare_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE);
    inspector.handle_key_inline(bare_c);
    assert!(
        inspector.table.rows[id_row][1].ends_with('c'),
        "bare 'c' must still insert into the inline field"
    );
}

#[test]
fn test_dynamic_form_skill_shows_all_properties_and_open_script_badge() {
    let mut registry = TemplateRegistry::default();
    let mut skill = oxide_core::SkillDef::new(
        "fireball",
        "Fireball",
        "A ball of fire",
        oxide_core::components::skills::SkillType::Magic,
    );
    skill.script = Some("spells/fireball.rhai".to_string());
    registry.skills.insert("fireball".to_string(), skill);

    let mut inspector = EntityInspectorScreen::new(
        registry,
        "skills".to_string(),
        "fireball".to_string(),
        HashMap::new(),
        Some(std::path::PathBuf::from("/test/content")),
        false,
    );

    // By default, unset optional fields are hidden; pressing 'o' reveals all fields.
    inspector.handle_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::NONE));
    assert!(inspector.show_empty_fields);

    let field_names: Vec<String> = inspector
        .row_metadata
        .iter()
        .filter(|m| !matches!(m, dynamic_form::RowMeta::SectionHeader { .. }))
        .map(|m| m.field_name().to_string())
        .collect();

    // Must contain all properties including optional ones
    assert!(field_names.contains(&"id".to_string()));
    assert!(field_names.contains(&"name".to_string()));
    assert!(field_names.contains(&"description".to_string()));
    assert!(field_names.contains(&"skill_type".to_string()));
    assert!(field_names.contains(&"max_rank".to_string()));
    assert!(field_names.contains(&"level_requirement".to_string()));
    assert!(field_names.contains(&"cooldown_secs".to_string()));
    assert!(field_names.iter().any(|f| f.starts_with("targeting")));
    assert!(field_names.iter().any(|f| f.starts_with("cost")));
    assert!(field_names.contains(&"allowed_classes".to_string()));
    assert!(field_names.contains(&"allowed_races".to_string()));
    assert!(field_names.contains(&"requires_skill".to_string()));
    assert!(field_names.contains(&"must_train".to_string()));
    assert!(field_names.contains(&"trainer_types".to_string()));
    assert!(field_names.contains(&"use_while_fighting".to_string()));
    assert!(field_names.contains(&"use_while_sitting".to_string()));
    assert!(field_names.contains(&"script".to_string()));
    assert!(field_names.contains(&"params".to_string()));

    // The script field row must have BadgeKind::OpenScript
    let script_row_idx = inspector
        .row_metadata
        .iter()
        .position(|m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "script"))
        .expect("script row must exist");
    let badges = inspector
        .table
        .overlays
        .get(script_row_idx)
        .and_then(|o| o.as_ref());
    assert!(badges.is_some(), "script row must have badges");
    assert!(
        badges
            .unwrap()
            .badges
            .iter()
            .any(|b| matches!(b.kind, crate::components::BadgeKind::OpenScript)),
        "script row must have OpenScript badge"
    );
}

#[test]
fn test_open_script_badge_click_emits_load_script_action() {
    let mut registry = TemplateRegistry::default();
    let mut skill = oxide_core::SkillDef::new(
        "chain_lightning",
        "Chain Lightning",
        "Shocking",
        oxide_core::components::skills::SkillType::Magic,
    );
    skill.script = Some("spells/chain_lightning.rhai".to_string());
    registry.skills.insert("chain_lightning".to_string(), skill);

    let mut inspector = EntityInspectorScreen::new(
        registry,
        "skills".to_string(),
        "chain_lightning".to_string(),
        HashMap::new(),
        Some(std::path::PathBuf::from("/workspace/content")),
        false,
    );

    let script_row_idx = inspector
        .row_metadata
        .iter()
        .position(|m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "script"))
        .unwrap();

    // Render table to populate badge render rects
    let render_rect = Rect::new(0, 1, 80, 20);
    let spans = inspector.table.badge_spans(script_row_idx, render_rect);
    let open_script_span = spans
        .iter()
        .find(|s| matches!(s.kind, crate::components::BadgeKind::OpenScript))
        .expect("must have OpenScript badge span");

    // Simulate left click on the badge
    let mouse_event = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: open_script_span.x0,
        row: (script_row_idx as u16) + 2,
        modifiers: KeyModifiers::NONE,
    };
    inspector.handle_mouse_idle(mouse_event, Rect::new(0, 0, 80, 24));

    match inspector.take_action() {
        super::super::ScreenAction::LoadScript(p) => {
            assert!(
                p.ends_with("content/scripts/spells/chain_lightning.rhai"),
                "unexpected script path: {:?}",
                p
            );
        }
        other => panic!("expected LoadScript action, got: {:?}", other),
    }
}

#[test]
fn test_dropdown_options_enums_and_registry() {
    let mut registry = TemplateRegistry::default();
    let race: oxide_core::templates::RaceTemplate =
        toml::from_str("id = 'elf'\nname = 'Elf'\ndescription = ''\n").unwrap();
    registry.races.insert("elf".to_string(), race);

    let class: oxide_core::templates::ClassTemplate =
        toml::from_str("id = 'mage'\nname = 'Mage'\ndescription = ''\n").unwrap();
    registry.classes.insert("mage".to_string(), class);

    let inspector = EntityInspectorScreen::new(
        registry,
        "races".to_string(),
        "elf".to_string(),
        HashMap::new(),
        None,
        false,
    );

    // Enums
    let skill_types = inspector.get_dropdown_options("skill_type").unwrap();
    assert!(skill_types.contains(&"combat".to_string()));
    assert!(skill_types.contains(&"magic".to_string()));

    let damage_types = inspector
        .get_dropdown_options("weapon.damage_type")
        .unwrap();
    assert!(damage_types.contains(&"slash".to_string()));
    assert!(damage_types.contains(&"fire".to_string()));

    let slots = inspector.get_dropdown_options("equipment.slot").unwrap();
    assert!(slots.contains(&"head".to_string()));
    assert!(slots.contains(&"torso".to_string()));

    let ranges = inspector.get_dropdown_options("weapon.range").unwrap();
    assert!(ranges.contains(&"melee".to_string()));
    assert!(ranges.contains(&"ranged".to_string()));

    let hands = inspector.get_dropdown_options("weapon.hands").unwrap();
    assert!(hands.contains(&"one_hand".to_string()));
    assert!(hands.contains(&"two_hand".to_string()));

    let consumables = inspector.get_dropdown_options("consumable_kind").unwrap();
    assert!(consumables.contains(&"potion".to_string()));
    assert!(consumables.contains(&"scroll".to_string()));

    // Registry dynamic foreign keys
    let races = inspector.get_dropdown_options("race").unwrap();
    assert!(races.contains(&"elf".to_string()));
    let allowed_races = inspector.get_dropdown_options("allowed_races").unwrap();
    assert!(allowed_races.contains(&"elf".to_string()));

    let classes = inspector.get_dropdown_options("class").unwrap();
    assert!(classes.contains(&"mage".to_string()));
    let allowed_classes = inspector.get_dropdown_options("allowed_classes").unwrap();
    assert!(allowed_classes.contains(&"mage".to_string()));

    let trainer_types = inspector.get_dropdown_options("trainer_types").unwrap();
    assert!(trainer_types.contains(&"combat".to_string()));

    let alignments = inspector
        .get_dropdown_options("allowed_alignments")
        .unwrap();
    assert!(alignments.contains(&"lawful_good".to_string()));
}

#[test]
fn test_dynamic_form_update_registry() {
    let mut registry = TemplateRegistry::default();
    let skill = oxide_core::SkillDef::new(
        "heal",
        "Heal",
        "Heals wounds",
        oxide_core::components::skills::SkillType::Magic,
    );
    registry.skills.insert("heal".to_string(), skill);

    let mut inspector = EntityInspectorScreen::new(
        registry,
        "skills".to_string(),
        "heal".to_string(),
        HashMap::new(),
        None,
        false,
    );

    // Update description
    inspector
        .update_registry("description", "Restores health points")
        .unwrap();
    assert_eq!(
        inspector.registry.skills.get("heal").unwrap().description,
        "Restores health points"
    );

    // Update level_requirement (number)
    inspector.update_registry("level_requirement", "5").unwrap();
    assert_eq!(
        inspector
            .registry
            .skills
            .get("heal")
            .unwrap()
            .level_requirement,
        5
    );

    // Update must_train (boolean)
    inspector.update_registry("must_train", "true").unwrap();
    assert!(inspector.registry.skills.get("heal").unwrap().must_train);

    // Update script
    inspector
        .update_registry("script", "spells/heal.rhai")
        .unwrap();
    assert_eq!(
        inspector
            .registry
            .skills
            .get("heal")
            .unwrap()
            .script
            .as_deref(),
        Some("spells/heal.rhai")
    );

    // Array operations: add allowed_classes
    inspector.add_array_entry("allowed_classes", 0).unwrap();
    assert_eq!(
        inspector
            .registry
            .skills
            .get("heal")
            .unwrap()
            .allowed_classes
            .len(),
        1
    );
}

#[test]
fn test_object_array_summary_navigation_and_collapsible_header() {
    let room = RoomTemplate {
        id: "portal_room".to_string(),
        area: "starting_vale".to_string(),
        name: "Portal Room".to_string(),
        description: "A room with portals".to_string(),
        exits: HashMap::new(),
        portals: vec![RoomPortalTemplate {
            keyword: "mirror".to_string(),
            dest: "other_area:gate".to_string(),
            description: "A shimmering obsidian mirror.".to_string(),
            room_desc: None,
            flags: Vec::new(),
        }],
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
    };

    let mut inspector = make_test_inspector(vec![room], "portal_room");

    let header_row_idx = inspector
        .row_metadata
        .iter()
        .position(
            |m| matches!(m, dynamic_form::RowMeta::ArrayHeader { field, .. } if field == "portals"),
        )
        .expect("portals header row should exist");

    assert!(matches!(
        inspector.row_metadata.get(header_row_idx),
        Some(dynamic_form::RowMeta::ArrayHeader {
            count: 1,
            collapsed: false,
            ..
        })
    ));
    assert!(matches!(
        inspector.row_metadata.get(header_row_idx + 1),
        Some(dynamic_form::RowMeta::ObjectArrayItem {
            index: 0,
            summary,
            ..
        }) if summary == "mirror → other_area:gate"
    ));

    // Down from header lands directly on ObjectArrayItem #1
    inspector.table.selected = Some(header_row_idx);
    inspector.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    assert_eq!(inspector.table.selected, Some(header_row_idx + 1));

    // Enter on ObjectArrayItem opens RecordModal
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(inspector.edit_mode, EditMode::RecordModal(_)));
    inspector.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(matches!(inspector.edit_mode, EditMode::Idle));

    // Enter on ArrayHeader collapses the array; Right re-expands it
    inspector.table.selected = Some(header_row_idx);
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(
        inspector.row_metadata.get(header_row_idx),
        Some(dynamic_form::RowMeta::ArrayHeader {
            collapsed: true,
            ..
        })
    ));
    assert!(!matches!(
        inspector.row_metadata.get(header_row_idx + 1),
        Some(dynamic_form::RowMeta::ObjectArrayItem { .. })
    ));

    inspector.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
    assert!(matches!(
        inspector.row_metadata.get(header_row_idx + 1),
        Some(dynamic_form::RowMeta::ObjectArrayItem { index: 0, .. })
    ));
}

#[test]
fn test_object_array_add_opens_record_modal_and_cancel_rolls_back() {
    let room = RoomTemplate {
        id: "portal_room".to_string(),
        area: "starting_vale".to_string(),
        name: "Portal Room".to_string(),
        description: "A room with portals".to_string(),
        exits: HashMap::new(),
        portals: vec![RoomPortalTemplate {
            keyword: "mirror".to_string(),
            dest: "other_area:gate".to_string(),
            description: "A shimmering obsidian mirror.".to_string(),
            room_desc: None,
            flags: Vec::new(),
        }],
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
    };

    let mut inspector = make_test_inspector(vec![room], "portal_room");
    let header_row_idx = inspector
        .row_metadata
        .iter()
        .position(
            |m| matches!(m, dynamic_form::RowMeta::ArrayHeader { field, .. } if field == "portals"),
        )
        .expect("portals header row should exist");

    // Pressing 'a' appends and immediately opens RecordModal
    inspector.table.selected = Some(header_row_idx);
    inspector.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
    assert!(matches!(inspector.edit_mode, EditMode::RecordModal(_)));

    // Cancelling with Esc rolls back the uncommitted blank entry and restores dirty == false
    inspector.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(matches!(inspector.edit_mode, EditMode::Idle));
    assert!(!inspector.dirty);
    let room_after_cancel = inspector
        .registry
        .areas
        .get("starting_vale")
        .unwrap()
        .rooms
        .get("portal_room")
        .unwrap();
    assert_eq!(room_after_cancel.portals.len(), 1);

    // Pressing 'a' again and confirming with Ctrl+Enter keeps the new entry
    inspector.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert!(inspector.dirty);
    let room_after_save = inspector
        .registry
        .areas
        .get("starting_vale")
        .unwrap()
        .rooms
        .get("portal_room")
        .unwrap();
    assert_eq!(room_after_save.portals.len(), 2);

    // Delete key removes the second entry
    let item_1_row = inspector
        .row_metadata
        .iter()
        .position(|m| {
            matches!(
                m,
                dynamic_form::RowMeta::ObjectArrayItem {
                    array_field,
                    index: 1,
                    ..
                } if array_field == "portals"
            )
        })
        .expect("second portal row should exist");
    inspector.table.selected = Some(item_1_row);
    inspector.handle_key(KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE));

    let room_final = inspector
        .registry
        .areas
        .get("starting_vale")
        .unwrap()
        .rooms
        .get("portal_room")
        .unwrap();
    assert_eq!(room_final.portals.len(), 1);
}

#[test]
fn test_primitive_array_chip_rendering_and_tag_modal_editing() {
    let room = RoomTemplate {
        id: "flag_room".to_string(),
        area: "starting_vale".to_string(),
        name: "Flag Room".to_string(),
        description: "A room with primitive array flags".to_string(),
        exits: HashMap::new(),
        portals: Vec::new(),
        flags: vec!["indoors".to_string(), "peaceful".to_string()],
        content: Default::default(),
        allow_revive: false,
        no_weather: false,
        exclude_weather: Vec::new(),
        additional_weather: HashMap::new(),
        script: None,
        z: None,
        sector: None,
        params: HashMap::new(),
    };

    let mut inspector = make_test_inspector(vec![room], "flag_room");

    let flags_row_idx = inspector
        .row_metadata
        .iter()
        .position(
            |m| matches!(m, dynamic_form::RowMeta::PrimitiveArray { field, .. } if field == "flags"),
        )
        .expect("flags PrimitiveArray row should exist");

    // Inline chip line renders padded pill spans without literal brackets
    let chips_text: String = inspector
        .table
        .custom_col1
        .get(&flags_row_idx)
        .expect("flags row should have chip widget")
        .spans
        .iter()
        .map(|s| s.content.as_ref())
        .collect();
    assert!(chips_text.contains(" indoors "));
    assert!(chips_text.contains(" peaceful "));
    assert!(!chips_text.contains("[indoors]"));

    // Enter opens TagModal with permanent comma-separated text box active
    inspector.table.selected = Some(flags_row_idx);
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(inspector.edit_mode, EditMode::TagModal { .. }));
    assert!(inspector.modal_overlay_active());

    // Type comma-separated tags directly into the permanent box and commit with Enter + Ctrl+Enter
    for ch in "safe, lit".chars() {
        inspector.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert!(!inspector.is_editing());
    assert!(inspector.dirty);

    let room_after = inspector
        .registry
        .areas
        .get("starting_vale")
        .unwrap()
        .rooms
        .get("flag_room")
        .unwrap();
    assert_eq!(
        room_after.flags,
        vec![
            "indoors".to_string(),
            "peaceful".to_string(),
            "safe".to_string(),
            "lit".to_string(),
        ]
    );
}

#[test]
fn test_inline_edit_cell_styling_and_cursor() {
    let room = RoomTemplate {
        id: "style_room".to_string(),
        area: "starting_vale".to_string(),
        name: "Style Room".to_string(),
        description: "A room for testing edit style".to_string(),
        exits: HashMap::new(),
        portals: Vec::new(),
        flags: vec!["indoors".to_string()],
        content: Default::default(),
        allow_revive: false,
        no_weather: false,
        exclude_weather: Vec::new(),
        additional_weather: HashMap::new(),
        script: None,
        z: None,
        sector: None,
        params: HashMap::new(),
    };

    let mut inspector = make_test_inspector(vec![room], "style_room");

    let name_row = inspector
        .row_metadata
        .iter()
        .position(|m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "name"))
        .expect("name row should exist");

    inspector.table.selected = Some(name_row);
    assert_eq!(inspector.table.editing_cell, None);

    // Enter edit mode
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(inspector.is_editing());
    inspector.rebuild_custom_lines();
    assert_eq!(inspector.table.editing_cell, Some((name_row, 1)));

    // Cancel edit
    inspector.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(!inspector.is_editing());
    inspector.rebuild_custom_lines();
    assert_eq!(inspector.table.editing_cell, None);
}

#[test]
fn test_area_spawns_record_modal_multiselect_and_summary() {
    let mut registry = TemplateRegistry::default();
    let class_mage: oxide_core::templates::ClassTemplate =
        toml::from_str("id = 'mage'\nname = 'Mage'\ndescription = ''\n").unwrap();
    let class_warrior: oxide_core::templates::ClassTemplate =
        toml::from_str("id = 'warrior'\nname = 'Warrior'\ndescription = ''\n").unwrap();
    registry.classes.insert("mage".to_string(), class_mage);
    registry
        .classes
        .insert("warrior".to_string(), class_warrior);

    let area = oxide_core::templates::AreaTemplate {
        id: "vale".to_string(),
        name: "The Vale".to_string(),
        description: "A valley".to_string(),
        level_range: None,
        flags: Vec::new(),
        weather_zone: None,
        no_weather: false,
        weather_matrix: HashMap::new(),
        reset_interval: None,
        credits: None,
        spawns: vec![oxide_core::templates::SpawnEntry {
            room: "town_square".to_string(),
            label: "Village Square".to_string(),
            description: "Starting location".to_string(),
            allowed_classes: vec!["mage".to_string()],
            allowed_races: Vec::new(),
            allowed_alignments: Vec::new(),
        }],
        rooms: HashMap::new(),
    };
    registry.areas.insert("vale".to_string(), area);

    let mut inspector = EntityInspectorScreen::new(
        registry,
        "areas".to_string(),
        "vale".to_string(),
        HashMap::new(),
        None,
        false,
    );

    let spawn_row_idx = inspector
        .row_metadata
        .iter()
        .position(|m| {
            matches!(
                m,
                dynamic_form::RowMeta::ObjectArrayItem {
                    array_field,
                    index: 0,
                    ..
                } if array_field == "spawns"
            )
        })
        .expect("spawn item 0 should exist");

    if let Some(dynamic_form::RowMeta::ObjectArrayItem { summary, .. }) =
        inspector.row_metadata.get(spawn_row_idx)
    {
        assert!(summary.contains("Village Square"));
        assert!(summary.contains("class: mage"));
    }
    inspector.table.selected = Some(spawn_row_idx);

    // Press Enter on spawn row -> should open RecordModal!
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(inspector.is_editing());

    match &mut inspector.edit_mode {
        EditMode::RecordModal(state) => {
            let ac_idx = state
                .modal
                .fields
                .iter()
                .position(|f| f.key == "allowed_classes")
                .expect("allowed_classes field");
            match &mut state.modal.fields[ac_idx].value {
                crate::components::RecordFieldValue::MultiSelect {
                    options,
                    selected,
                    cursor,
                } => {
                    assert!(selected.contains("mage"));
                    assert!(!selected.contains("warrior"));
                    assert!(options.contains(&"mage".to_string()));
                    assert!(options.contains(&"warrior".to_string()));
                    *cursor = options.iter().position(|c| c == "warrior").unwrap();
                }
                other => panic!("expected MultiSelect for allowed_classes, got {other:?}"),
            }
            state.modal.focused_index = ac_idx;
        }
        other => panic!(
            "expected RecordModal mode, got discriminant {:?}",
            std::mem::discriminant(other)
        ),
    }

    // Toggle warrior on with Space
    inspector.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));

    // Switch to Save button (button index 1) and press Enter
    if let EditMode::RecordModal(ref mut state) = inspector.edit_mode {
        state.modal.focused_index = state.modal.fields.len();
        state.modal.modal.selected_button = 1;
    }
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(!inspector.is_editing());
    assert!(inspector.dirty);

    let area_after = inspector.registry.areas.get("vale").unwrap();
    assert_eq!(area_after.spawns.len(), 1);
    assert!(
        area_after.spawns[0]
            .allowed_classes
            .contains(&"mage".to_string())
    );
    assert!(
        area_after.spawns[0]
            .allowed_classes
            .contains(&"warrior".to_string())
    );

    let updated_row = &inspector.table.rows[spawn_row_idx];
    assert!(updated_row[1].contains("mage") && updated_row[1].contains("warrior"));
}

#[test]
fn test_spawn_modal_render_and_dropdown_event_options() {
    let mut registry = TemplateRegistry::default();
    let class_mage: oxide_core::templates::ClassTemplate =
        toml::from_str("id = 'mage'\nname = 'Mage'\ndescription = ''\n").unwrap();
    registry.classes.insert("mage".to_string(), class_mage);

    let area = oxide_core::templates::AreaTemplate {
        id: "vale".to_string(),
        name: "The Vale".to_string(),
        description: "A valley".to_string(),
        level_range: None,
        flags: Vec::new(),
        weather_zone: None,
        no_weather: false,
        weather_matrix: HashMap::new(),
        reset_interval: None,
        credits: None,
        spawns: vec![oxide_core::templates::SpawnEntry {
            room: "town_square".to_string(),
            label: "Village Square".to_string(),
            description: "Starting location".to_string(),
            allowed_classes: vec!["mage".to_string()],
            allowed_races: Vec::new(),
            allowed_alignments: Vec::new(),
        }],
        rooms: HashMap::new(),
    };
    registry.areas.insert("vale".to_string(), area);

    let mut inspector = EntityInspectorScreen::new(
        registry,
        "areas".to_string(),
        "vale".to_string(),
        HashMap::new(),
        None,
        false,
    );

    // Verify dropdown options for event, target, condition
    let event_opts = inspector
        .get_dropdown_options("event")
        .expect("event options");
    assert!(event_opts.contains(&"on_hit".to_string()));
    assert!(event_opts.contains(&"on_damage".to_string()));
    assert!(event_opts.contains(&"on_equip".to_string()));

    let target_opts = inspector
        .get_dropdown_options("target")
        .expect("target options");
    assert!(target_opts.contains(&"target".to_string()));
    assert!(target_opts.contains(&"self".to_string()));

    let cond_opts = inspector
        .get_dropdown_options("condition")
        .expect("condition options");
    assert!(cond_opts.contains(&"none".to_string()));
    assert!(cond_opts.contains(&"equipped".to_string()));

    // Open modal
    inspector.open_record_modal("spawns", 0, Some("label"));
    assert!(matches!(inspector.edit_mode, EditMode::RecordModal(_)));

    let mut buf = Buffer::empty(Rect::new(0, 0, 80, 30));
    inspector.render(Rect::new(0, 0, 80, 30), &mut buf, None);

    // Find cell containing "mage" in the modal area
    let mut found_mage_cell = false;
    for y in 0..30 {
        for x in 0..75 {
            let cell = buf.cell((x, y)).unwrap();
            if cell.symbol() == "m" {
                let next_a = buf.cell((x + 1, y)).map(|c| c.symbol()).unwrap_or("");
                let next_g = buf.cell((x + 2, y)).map(|c| c.symbol()).unwrap_or("");
                let next_e = buf.cell((x + 3, y)).map(|c| c.symbol()).unwrap_or("");
                if next_a == "a" && next_g == "g" && next_e == "e" {
                    found_mage_cell = true;
                    // Crucial UX check: checkbox chips must NOT have grey theme::SURFACE background!
                    assert_ne!(cell.style().bg, Some(theme::SURFACE));
                    assert_eq!(cell.style().bg, Some(theme::BG_DARK));
                }
            }
        }
    }
    assert!(
        found_mage_cell,
        "mage checkbox chip should be rendered in modal"
    );
}

#[test]
fn test_spacebar_toggles_boolean_scalar_row() {
    let room = RoomTemplate {
        id: "revive_room".to_string(),
        area: "starting_vale".to_string(),
        name: "Revive Room".to_string(),
        description: "A room for testing".to_string(),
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
    };

    let mut inspector = make_test_inspector(vec![room], "revive_room");

    // Find allow_revive row
    let revive_row = inspector
        .row_metadata
        .iter()
        .position(
            |m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "allow_revive"),
        )
        .expect("allow_revive row must exist");

    inspector.table.selected = Some(revive_row);
    assert_eq!(inspector.table.rows[revive_row][1], "false");

    // Press Space to toggle
    inspector.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
    assert!(inspector.dirty);
    assert_eq!(inspector.table.rows[revive_row][1], "true");

    let room_check = inspector
        .registry
        .areas
        .get("starting_vale")
        .unwrap()
        .rooms
        .get("revive_room")
        .unwrap();
    assert!(room_check.allow_revive);

    // Press Space again to toggle back
    inspector.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
    assert_eq!(inspector.table.rows[revive_row][1], "false");
    let room_check2 = inspector
        .registry
        .areas
        .get("starting_vale")
        .unwrap()
        .rooms
        .get("revive_room")
        .unwrap();
    assert!(!room_check2.allow_revive);
}

#[test]
fn test_record_modal_opens_and_renders() {
    let room = RoomTemplate {
        id: "portal_room_modal".to_string(),
        area: "starting_vale".to_string(),
        name: "Portal Room".to_string(),
        description: "A room with portals".to_string(),
        exits: HashMap::new(),
        portals: vec![RoomPortalTemplate {
            keyword: "mirror".to_string(),
            dest: "other_area:gate".to_string(),
            description: "A shimmering obsidian mirror.".to_string(),
            room_desc: None,
            flags: Vec::new(),
        }],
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
    };

    let mut inspector = make_test_inspector(vec![room], "portal_room_modal");

    // Open the record modal for portals[0]
    inspector.open_record_modal("portals", 0, Some("keyword"));
    assert!(inspector.modal_overlay_active());
    assert!(matches!(inspector.edit_mode, EditMode::RecordModal(_)));

    // Render to buffer and verify title and button elements exist
    let mut buf = Buffer::empty(Rect::new(0, 0, 80, 24));
    inspector.render(Rect::new(0, 0, 80, 24), &mut buf, None);

    let mut found_save_btn = false;
    for y in 0..24 {
        for x in 0..76 {
            let s0 = buf.cell((x, y)).map(|c| c.symbol()).unwrap_or("");
            let s1 = buf.cell((x + 1, y)).map(|c| c.symbol()).unwrap_or("");
            let s2 = buf.cell((x + 2, y)).map(|c| c.symbol()).unwrap_or("");
            let s3 = buf.cell((x + 3, y)).map(|c| c.symbol()).unwrap_or("");
            if s0 == "S" && s1 == "a" && s2 == "v" && s3 == "e" {
                found_save_btn = true;
            }
        }
    }
    assert!(
        found_save_btn,
        "Save button should render in RecordModal shell"
    );

    // Press Esc to dismiss
    inspector.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(!inspector.modal_overlay_active());
    assert!(matches!(inspector.edit_mode, EditMode::Idle));
}

#[test]
fn test_mode_button_chips_and_mouse_click() {
    let room = RoomTemplate {
        id: "mode_room".to_string(),
        area: "starting_vale".to_string(),
        name: "Mode Room".to_string(),
        description: "Room for testing mode buttons".to_string(),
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
    };

    let mut inspector = make_test_inspector(vec![room], "mode_room");
    assert_eq!(inspector.view_mode, ViewMode::Structured);

    let area = Rect::new(0, 0, 100, 30);
    let mut buf = Buffer::empty(area);
    inspector.render(area, &mut buf, None);

    let tabs_area = inspector
        .mode_tabs_rect
        .expect("mode_tabs_rect should be computed");
    let tab_rects = inspector.mode_tabs.tab_rects(tabs_area);
    let form_rect = tab_rects[0];
    let raw_rect = tab_rects[1];

    // Click on raw button
    inspector.handle_mouse(
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: raw_rect.x,
            row: raw_rect.y,
            modifiers: KeyModifiers::NONE,
        },
        area,
    );
    assert_eq!(inspector.view_mode, ViewMode::RawToml);

    // Click on form button
    inspector.handle_mouse(
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: form_rect.x,
            row: form_rect.y,
            modifiers: KeyModifiers::NONE,
        },
        area,
    );
    assert_eq!(inspector.view_mode, ViewMode::Structured);
}

#[test]
fn test_validation_tooltip_does_not_appear_on_table_border() {
    let room = RoomTemplate {
        id: "err_room".to_string(),
        area: "starting_vale".to_string(),
        name: "Error Room".to_string(),
        description: "Room with bad portal".to_string(),
        exits: HashMap::new(),
        portals: vec![RoomPortalTemplate {
            keyword: "mirror".to_string(),
            dest: "nonexistent_area:void".to_string(),
            description: "A bad portal".to_string(),
            room_desc: None,
            flags: Vec::new(),
        }],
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
    };

    let mut inspector = make_test_inspector(vec![room], "err_room");
    let val_errors = inspector.validate_entity();
    assert!(
        !val_errors.is_empty(),
        "Room should have validation error for invalid portal"
    );

    let area = Rect::new(0, 0, 100, 30);
    let mut buf = Buffer::empty(area);

    // Render once to populate row_errors
    inspector.render(area, &mut buf, None);
    assert!(!inspector.table.row_errors.is_empty());

    // Make sure no decoration border rows received an error entry
    for (idx, meta) in inspector.row_metadata.iter().enumerate() {
        if meta.is_decoration() {
            assert!(
                !inspector.table.row_errors.contains_key(&idx),
                "Decoration border row {} should not have row_errors",
                idx
            );
        }
    }

    // Select the row that has the error
    let err_row_idx = *inspector.table.row_errors.keys().next().unwrap();
    inspector.table.selected = Some(err_row_idx);

    let buffer_has_tooltip = |b: &Buffer| -> bool {
        for y in 0..area.height {
            for x in 0..area.width.saturating_sub(16) {
                let mut s = String::new();
                for dx in 0..16 {
                    if let Some(cell) = b.cell((x + dx, y)) {
                        s.push_str(cell.symbol());
                    }
                }
                if s.contains("Validation Error") {
                    return true;
                }
            }
        }
        false
    };

    // 1. Hover on top border of table (area.y + 1 or area.y)
    let mut buf_border = Buffer::empty(area);
    inspector.render(area, &mut buf_border, Some((area.x + 5, area.y + 1)));
    assert!(
        !buffer_has_tooltip(&buf_border),
        "TooltipPopup should NOT render when mouse is over a table border"
    );

    // 2. Hover directly on the error row
    let mut buf_hover = Buffer::empty(area);
    let row_screen_y = area.y + 2 + err_row_idx as u16;
    if row_screen_y < area.height {
        inspector.render(area, &mut buf_hover, Some((area.x + 10, row_screen_y)));
        assert!(
            buffer_has_tooltip(&buf_hover),
            "TooltipPopup SHOULD render when hovering directly on error row"
        );
    }
}

#[test]
fn test_duplicate_rewrites_internal_id_and_raw_toml_serializes_active_mode() {
    let mut inspector = make_test_inspector(
        vec![RoomTemplate {
            id: "town_square".into(),
            area: "starting_vale".into(),
            name: "Town Square".into(),
            description: "Center of town".into(),
            flags: vec![],
            exits: HashMap::new(),
            portals: vec![],
            content: Default::default(),
            allow_revive: false,
            no_weather: false,
            exclude_weather: Vec::new(),
            additional_weather: HashMap::new(),
            script: None,
            z: None,
            sector: None,
            params: HashMap::new(),
        }],
        "town_square",
    );
    inspector.duplicate_entity();
    assert_eq!(inspector.template_id, "town_square_copy");
    assert_eq!(
        inspector.get_internal_id().as_deref(),
        Some("town_square_copy")
    );

    inspector.toggle_view_mode();
    assert_eq!(inspector.view_mode, ViewMode::RawToml);
    inspector
        .raw_editor
        .set_content("id = \"custom_room\"\narea = \"starting_vale\"\nname = \"Custom\"");
    let serialized = inspector.serialize_registry_data().unwrap();
    assert!(serialized.contains("custom_room"));
}

#[test]
fn test_wrap_text_and_cursor_visual_pos_utf8_safe() {
    let text = "Héllo ✨ world\nSecond line 🌍";
    let wrapped = crate::components::text_editor_modal::wrap_lines(text, 8);
    assert!(wrapped.len() >= 2);
    let (r, c) = crate::components::text_editor_modal::cursor_to_visual(text, text.len(), 8);
    assert!(r >= 1);
    assert!(c <= 8);
}

#[test]
fn test_sectioned_form_collapsing_empty_toggle_and_widgets() {
    let mut room = RoomTemplate {
        id: "sec_room".to_string(),
        area: "starting_vale".to_string(),
        name: "Section Room".to_string(),
        description: String::new(),
        exits: HashMap::new(),
        portals: Vec::new(),
        flags: Vec::new(),
        content: Default::default(),
        allow_revive: true,
        no_weather: false,
        exclude_weather: Vec::new(),
        additional_weather: HashMap::new(),
        script: None,
        z: None,
        sector: None,
        params: HashMap::new(),
    };
    room.exits.insert(
        "north".to_string(),
        ExitTemplate::Simple("room2".to_string()),
    );

    let mut inspector = make_test_inspector(vec![room], "sec_room");

    // 1. Section headers exist and Identity starts expanded while empty optional fields (e.g. portals) are hidden/collapsed
    let identity_idx = inspector
        .row_metadata
        .iter()
        .position(|m| matches!(m, dynamic_form::RowMeta::SectionHeader { id, collapsed: false, .. } if id == "identity"))
        .expect("Identity section must exist and start expanded");

    // Initial selection skips SectionHeader and lands on first field (id)
    assert_eq!(inspector.table.selected, Some(identity_idx + 1));

    // Portals section has 0 filled fields -> auto-collapsed when show_empty_fields == false
    assert!(inspector.row_metadata.iter().any(|m| matches!(
        m,
        dynamic_form::RowMeta::SectionHeader {
            id,
            collapsed: true,
            filled_fields: 0,
            ..
        } if id == "portals"
    )));
    assert!(!inspector.row_metadata.iter().any(
        |m| matches!(m, dynamic_form::RowMeta::ArrayHeader { field, .. } if field == "portals")
    ));

    // Press Enter on Identity SectionHeader collapses it
    inspector.table.selected = Some(identity_idx);
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(inspector.row_metadata.iter().any(|m| matches!(
        m,
        dynamic_form::RowMeta::SectionHeader { id, collapsed: true, .. } if id == "identity"
    )));
    assert!(
        !inspector
            .row_metadata
            .iter()
            .any(|m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "id"))
    );

    // Press Right re-expands Identity
    inspector.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
    assert!(
        inspector
            .row_metadata
            .iter()
            .any(|m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "id"))
    );

    // Humanized labels + boolean ☑ widget + exit section humanized prefix removal
    let north_row = inspector
        .row_metadata
        .iter()
        .position(
            |m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "exits.north"),
        )
        .expect("exits.north row");
    assert_eq!(inspector.table.rows[north_row][0], "North");

    let revive_row = inspector
        .row_metadata
        .iter()
        .position(
            |m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "allow_revive"),
        )
        .expect("allow_revive row");
    let widget_text: String = inspector
        .table
        .custom_col1
        .get(&revive_row)
        .expect("boolean row should have custom_col1 widget")
        .spans
        .iter()
        .map(|s| s.content.as_ref())
        .collect();
    assert!(widget_text.contains('☑'));
    assert!(!widget_text.contains("true"));

    // Pressing 'o' reveals empty optional fields (such as exits.south & portals)
    inspector.handle_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::NONE));
    assert!(inspector.show_empty_fields);
    assert!(inspector.row_metadata.iter().any(
        |m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "exits.south")
    ));
}

#[test]
fn test_inline_text_input_number_filter_and_horizontal_scroll_commit() {
    let mut registry = TemplateRegistry::default();
    let mut skill = oxide_core::SkillDef::new(
        "spark",
        "Spark",
        "Small bolt",
        oxide_core::components::skills::SkillType::Magic,
    );
    skill.max_rank = 6;
    registry.skills.insert("spark".to_string(), skill);
    let mut inspector = EntityInspectorScreen::new(
        registry,
        "skills".to_string(),
        "spark".to_string(),
        FileMap::default(),
        None,
        false,
    );

    let rank_row = inspector
        .row_metadata
        .iter()
        .position(
            |m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "max_rank"),
        )
        .expect("max_rank row");
    inspector.start_edit(rank_row);
    assert!(matches!(inspector.edit_mode, EditMode::Inline { .. }));

    // Number filter rejects letters and accepts digits
    inspector.handle_key_inline(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
    assert_eq!(inspector.table.rows[rank_row][1], "6");
    inspector.handle_key_inline(KeyEvent::new(KeyCode::Char('5'), KeyModifiers::NONE));
    assert_eq!(inspector.table.rows[rank_row][1], "65");
    inspector.handle_key_inline(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(inspector.registry.skills["spark"].max_rank, 65);

    // Long inline string scrolls horizontally cleanly on narrow viewports
    let name_row = inspector
        .row_metadata
        .iter()
        .position(|m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "name"))
        .expect("name row");
    inspector.start_edit(name_row);
    let extra = " Of The Endless Enchanted Horizon";
    for ch in extra.chars() {
        inspector.handle_key_inline(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    let area_rect = Rect::new(0, 0, 42, 16);
    let mut buf = Buffer::empty(area_rect);
    inspector.render_body(area_rect, &mut buf, None);
    let mut rendered_text = String::new();
    for y in 0..area_rect.height {
        for x in 0..area_rect.width {
            if let Some(cell) = buf.cell((x, y)) {
                rendered_text.push_str(cell.symbol());
            }
        }
        rendered_text.push('\n');
    }
    assert!(
        rendered_text.contains("Horizon"),
        "narrow cell should scroll horizontally to keep cursor end visible: {rendered_text}"
    );
    inspector.handle_key_inline(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        inspector.registry.skills["spark"].name,
        format!("Spark{extra}")
    );
}

#[test]
fn test_live_form_filter_matches_and_esc_clears() {
    let mut exits = HashMap::new();
    exits.insert(
        "north".to_string(),
        ExitTemplate::Simple("other_area:gate".to_string()),
    );
    let room1 = RoomTemplate {
        id: "room1".to_string(),
        area: "starting_vale".to_string(),
        name: "Sanctuary".to_string(),
        description: String::new(),
        exits,
        portals: Vec::new(),
        flags: Vec::new(),
        content: Default::default(),
        allow_revive: true,
        no_weather: false,
        exclude_weather: Vec::new(),
        additional_weather: HashMap::new(),
        script: None,
        z: None,
        sector: None,
        params: HashMap::new(),
    };
    let mut inspector = make_test_inspector(vec![room1], "room1");
    let full_row_count = inspector.row_metadata.len();

    inspector.handle_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
    assert!(inspector.filter_active);
    assert!(inspector.is_editing());

    for ch in "revive".chars() {
        inspector.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    assert!(inspector.row_metadata.len() < full_row_count);
    assert!(inspector.row_metadata.iter().any(
        |m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "allow_revive")
    ));
    assert!(!inspector.row_metadata.iter().any(
        |m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "exits.north")
    ));

    let area_rect = Rect::new(0, 0, 80, 20);
    let mut buf = Buffer::empty(area_rect);
    inspector.render_body(area_rect, &mut buf, None);
    let filter_row_str: String = (0..80u16)
        .filter_map(|x| buf.cell((x, 1)).map(|c| c.symbol().to_string()))
        .collect();
    assert!(filter_row_str.contains("/ revive"));

    // Enter exits filter typing mode while retaining the active filter
    inspector.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(!inspector.filter_active);
    assert!(!inspector.is_editing());
    assert!(inspector.filter_bar_visible());

    // Esc clears the retained filter and restores all rows
    inspector.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(!inspector.filter_bar_visible());
    assert_eq!(inspector.row_metadata.len(), full_row_count);
}

#[test]
fn test_section_header_transparent_bg_and_compact_dropdown_width() {
    let mut registry = TemplateRegistry::default();
    let skill = oxide_core::SkillDef::new(
        "fire_lance",
        "Fire Lance",
        "Lance of fire",
        oxide_core::components::skills::SkillType::Magic,
    );
    registry.skills.insert("fire_lance".to_string(), skill);

    let mut inspector = EntityInspectorScreen::new(
        registry,
        "skills".to_string(),
        "fire_lance".to_string(),
        FileMap::default(),
        None,
        false,
    );

    // Move selection off row 0/1 if needed and verify unselected SectionHeader has no SURFACE bg
    let sec_row = inspector
        .row_metadata
        .iter()
        .position(|m| matches!(m, dynamic_form::RowMeta::SectionHeader { .. }))
        .expect("section header row");
    assert_ne!(inspector.table.selected, Some(sec_row));
    let sec_line = inspector
        .table
        .custom_full_row
        .get(&sec_row)
        .expect("section header custom line");
    assert!(
        sec_line.spans.iter().all(|s| s.style.bg.is_none()),
        "unselected section header should use default background, got: {:?}",
        sec_line.spans
    );

    // Dropdown popover width stays compact instead of spanning the whole value column
    let type_row = inspector
        .row_metadata
        .iter()
        .position(
            |m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "skill_type"),
        )
        .expect("skill_type row");
    inspector.table.selected = Some(type_row);
    inspector.start_edit(type_row);
    let area = Rect::new(0, 0, 100, 24);
    let mut buf = Buffer::empty(area);
    inspector.render_body(area, &mut buf, None);
    let dd_rect = inspector.dropdown_rect.expect("dropdown rect populated");
    let col1_w = inspector.table.col_width(1, area);
    assert!(
        dd_rect.width < col1_w,
        "dropdown width ({}) should be narrower than value column ({})",
        dd_rect.width,
        col1_w
    );
}

#[test]
fn test_mouse_click_away_commits_inline_and_blurs_filter() {
    let room = RoomTemplate {
        id: "click_room".to_string(),
        area: "starting_vale".to_string(),
        name: "Original Name".to_string(),
        description: String::new(),
        exits: HashMap::new(),
        portals: Vec::new(),
        flags: Vec::new(),
        content: Default::default(),
        allow_revive: true,
        no_weather: false,
        exclude_weather: Vec::new(),
        additional_weather: HashMap::new(),
        script: None,
        z: None,
        sector: None,
        params: HashMap::new(),
    };
    let mut inspector = make_test_inspector(vec![room], "click_room");
    let area = Rect::new(0, 0, 80, 24);
    let mut buf = Buffer::empty(area);
    inspector.render_body(area, &mut buf, None);

    let name_row = inspector
        .row_metadata
        .iter()
        .position(|m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "name"))
        .expect("name row");
    let revive_row = inspector
        .row_metadata
        .iter()
        .position(
            |m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "allow_revive"),
        )
        .expect("allow_revive row");
    let val_x = inspector.table.col_x(1, area) + 1;

    // 1. Activate `/` filter (shifts rendered rows down by 1), then click col 1 of `name` -> blurs filter & starts editing `name`
    inspector.handle_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
    assert!(inspector.filter_active);
    inspector.render_body(area, &mut buf, None);
    inspector.handle_mouse(
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: val_x,
            row: 3 + name_row as u16,
            modifiers: KeyModifiers::NONE,
        },
        area,
    );
    assert!(!inspector.filter_active);
    assert!(matches!(inspector.edit_mode, EditMode::Inline { row, .. } if row == name_row));

    // Type suffix into `name`
    inspector.handle_key_inline(KeyEvent::new(KeyCode::Char('!'), KeyModifiers::NONE));

    // 2. Click directly onto boolean col 1 (`allow_revive`) without Esc -> commits `name` and toggles bool
    inspector.render_body(area, &mut buf, None);
    inspector.handle_mouse(
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: val_x,
            row: 2 + revive_row as u16,
            modifiers: KeyModifiers::NONE,
        },
        area,
    );
    assert!(matches!(inspector.edit_mode, EditMode::Idle));
    let updated_room = &inspector.registry.areas["starting_vale"].rooms["click_room"];
    assert_eq!(updated_room.name, "Original Name!");
    assert!(!updated_room.allow_revive);
}

#[test]
fn test_net_zero_edits_in_form_and_raw_mode_clear_dirty() {
    let room = RoomTemplate {
        id: "net_zero_room".to_string(),
        area: "starting_vale".to_string(),
        name: "Clean Room".to_string(),
        description: String::new(),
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
    };
    let mut inspector = make_test_inspector(vec![room], "net_zero_room");
    assert!(!inspector.dirty);
    assert_eq!(Screen::unsaved_count(&inspector), 0);

    // 1. Toggle bool twice -> net-zero clears dirty
    let revive_row = inspector
        .row_metadata
        .iter()
        .position(
            |m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "allow_revive"),
        )
        .expect("allow_revive row");
    inspector.table.selected = Some(revive_row);
    inspector.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
    assert!(inspector.dirty);
    assert_eq!(Screen::unsaved_count(&inspector), 1);

    inspector.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
    assert!(!inspector.dirty);
    assert_eq!(Screen::unsaved_count(&inspector), 0);

    // 2. Edit inline scalar -> dirty, then restore original -> clean
    let name_row = inspector
        .row_metadata
        .iter()
        .position(|m| matches!(m, dynamic_form::RowMeta::Scalar { field, .. } if field == "name"))
        .expect("name row");
    inspector.start_edit(name_row);
    inspector.handle_key_inline(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
    inspector.handle_key_inline(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(inspector.dirty);

    inspector.start_edit(name_row);
    inspector.handle_key_inline(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    inspector.handle_key_inline(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(!inspector.dirty);

    // 3. Edit in RawToml and backspace back -> raw_editor.dirty & inspector.dirty clear
    inspector.toggle_view_mode();
    assert_eq!(inspector.view_mode, ViewMode::RawToml);
    inspector.handle_key(KeyEvent::new(KeyCode::Char('#'), KeyModifiers::NONE));
    assert!(inspector.dirty);
    assert!(inspector.raw_editor.dirty);

    inspector.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    assert!(!inspector.dirty);
    assert!(!inspector.raw_editor.dirty);
}
