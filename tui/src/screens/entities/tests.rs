use super::crud::{clean_remote_path, insert_draft_into_registry};
use super::*;
use ratatui::crossterm::event::{KeyCode, KeyModifiers};

#[test]
fn test_remote_sync_state_transitions() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    assert_eq!(screen.sync_state, RemoteSyncState::Local);
    assert!(!screen.is_online());

    // Connect
    screen.set_online_status(true);
    assert_eq!(screen.sync_state, RemoteSyncState::Syncing);
    assert!(screen.is_online());

    // Apply content
    screen.apply_remote_content(vec![]);
    assert_eq!(screen.sync_state, RemoteSyncState::Synced { count: 0 });
    assert!(screen.is_online());

    // Disconnect
    screen.set_online_status(false);
    assert_eq!(
        screen.sync_state,
        RemoteSyncState::Disconnected { count: 0 }
    );
    assert!(screen.is_online()); // Retains cache and marks disconnected

    // Reconnect (count == 0 stays Syncing until content.list returns)
    screen.set_online_status(true);
    assert_eq!(screen.sync_state, RemoteSyncState::Syncing);

    // Error
    screen.set_sync_error("Network timeout".to_string());
    assert_eq!(
        screen.sync_state,
        RemoteSyncState::Error("Network timeout".to_string())
    );
}

#[test]
fn test_apply_remote_content_populates_registry() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    let item_toml = r#"
id = "magic_wand"
name = "Magic Wand"
description = "A shimmering wooden wand."
item_type = "weapon"
weight = 1.0
value = 100
"#;
    let files = vec![("items/magic_wand.toml".to_string(), item_toml.to_string())];
    screen.apply_remote_content(files);

    assert_eq!(screen.sync_state, RemoteSyncState::Synced { count: 1 });
    assert!(screen.registry.items.contains_key("magic_wand"));
    assert_eq!(screen.registry.items["magic_wand"].name, "Magic Wand");
    assert!(screen.file_map.contains_key("items"));
    assert_eq!(
        screen.file_map["items"]["magic_wand"],
        PathBuf::from("items/magic_wand.toml")
    );
}

#[test]
fn test_non_destructive_editing() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    let item_toml = r#"
id = "dagger"
name = "Iron Dagger"
description = "A sharp blade."
item_type = "weapon"
weight = 1.0
value = 25
"#;
    screen.apply_remote_content(vec![(
        "items/dagger.toml".to_string(),
        item_toml.to_string(),
    )]);
    assert_eq!(screen.registry.items["dagger"].name, "Iron Dagger");

    // Open detail
    screen.open_detail("items".to_string(), "dagger".to_string());
    assert!(screen.detail.is_some());

    // Modify detail's working copy
    if let Some(ref mut detail) = screen.detail {
        detail.dirty = true;
        if let Some(item) = detail.registry.items.get_mut("dagger") {
            item.name = "Poisoned Dagger".to_string();
        }
    }

    // Authoritative registry in EntitiesScreen MUST STILL HAVE "Iron Dagger"
    assert_eq!(
        screen.registry.items["dagger"].name, "Iron Dagger",
        "Authoritative registry was modified before saving!"
    );

    // Commit save
    screen.commit_saved_entity("items", "dagger");

    // Now authoritative registry has "Poisoned Dagger"
    assert_eq!(
        screen.registry.items["dagger"].name, "Poisoned Dagger",
        "Registry should be updated after commit_saved_entity"
    );
}

#[test]
fn test_rebuild_tree_preserves_selection_and_collapse() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    let area_toml = r#"
id = "vale"
name = "The Vale"
description = "Starting area."
"#;
    let item_toml = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
    screen.apply_remote_content(vec![
        ("areas/vale/area.toml".to_string(), area_toml.to_string()),
        ("items/sword.toml".to_string(), item_toml.to_string()),
    ]);

    // Open the sword entity
    screen.open_detail("items".to_string(), "sword".to_string());
    assert!(screen.detail.is_some());

    // Locate sword in flattened tree and select it
    let flat = screen.tree.flatten();
    let sword_idx = flat
        .iter()
        .position(|(_, node)| node.data.category == "items" && node.data.id == "sword")
        .expect("sword should be in flattened tree");
    assert!(
        sword_idx > 0,
        "sword should not be at index 0 (which is Areas)"
    );
    screen.tree.selected = Some(sword_idx);

    // Edit form: mark dirty and sync detail changes (which triggers rebuild_tree)
    if let Some(ref mut detail) = screen.detail {
        detail.dirty = true;
    }
    screen.sync_detail_changes();

    // Selection should STILL be on sword, NOT reset to index 0 (Areas)!
    let new_selected_idx = screen.tree.selected.expect("should have selected item");
    let selected_data = screen
        .tree
        .selected_data()
        .expect("should have selected data");
    assert_eq!(selected_data.category, "items");
    assert_eq!(selected_data.id, "sword");
    assert_eq!(new_selected_idx, sword_idx);
}

#[test]
fn test_reselection_preserves_modified_working_copy() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
    let item_dagger = r#"
id = "dagger"
name = "Iron Dagger"
description = "A swift dagger."
item_type = "weapon"
"#;
    screen.apply_remote_content(vec![
        ("items/sword.toml".to_string(), item_sword.to_string()),
        ("items/dagger.toml".to_string(), item_dagger.to_string()),
    ]);

    // Open sword entity
    screen.open_detail("items".to_string(), "sword".to_string());
    assert!(screen.detail.is_some());

    // Modify sword in detail
    if let Some(ref mut detail) = screen.detail {
        detail.dirty = true;
        if let Some(item) = detail.registry.items.get_mut("sword") {
            item.name = "Flaming Sword".to_string();
        }
    }
    screen.sync_detail_changes();

    // 1. Authoritative registry must still have original "Bronze Sword"
    assert_eq!(screen.registry.items["sword"].name, "Bronze Sword");
    // 2. Working registry must have "Flaming Sword"
    assert_eq!(screen.working_registry.items["sword"].name, "Flaming Sword");

    // 3. Re-click/re-open sword (same entity already open): should NOT reset the form!
    screen.open_detail("items".to_string(), "sword".to_string());
    let current_detail = screen.detail.as_ref().unwrap();
    assert_eq!(
        current_detail.registry.items["sword"].name, "Flaming Sword",
        "Clicking already open entity reset its working form!"
    );
    assert!(current_detail.dirty);

    // 4. Switch to dagger
    screen.open_detail("items".to_string(), "dagger".to_string());
    assert_eq!(screen.detail.as_ref().unwrap().template_id, "dagger");

    // 5. Switch back to sword: should load from working copy ("Flaming Sword"), not original!
    screen.open_detail("items".to_string(), "sword".to_string());
    let reloaded_detail = screen.detail.as_ref().unwrap();
    assert_eq!(
        reloaded_detail.registry.items["sword"].name, "Flaming Sword",
        "Re-opening previously edited entity reset its modified working copy!"
    );
    assert!(reloaded_detail.dirty, "Should maintain dirty state");

    // 6. Commit save
    screen.commit_saved_entity("items", "sword");
    assert_eq!(screen.registry.items["sword"].name, "Flaming Sword");
    assert_eq!(screen.working_registry.items["sword"].name, "Flaming Sword");
    assert!(
        !screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string()))
    );
    assert!(!screen.detail.as_ref().unwrap().dirty);
}

#[test]
fn test_tree_mouse_click_selection_accuracy() {
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;

    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
    let item_dagger = r#"
id = "dagger"
name = "Iron Dagger"
description = "A swift dagger."
item_type = "weapon"
"#;
    screen.apply_remote_content(vec![
        ("items/sword.toml".to_string(), item_sword.to_string()),
        ("items/dagger.toml".to_string(), item_dagger.to_string()),
    ]);
    screen.expand_all_tree();

    let area = Rect::new(0, 0, 100, 40);
    let flat = screen.tree.flatten();
    assert!(flat.len() >= 3);

    // Click row 0 in tree (y = area.y + 3 + 0 = 3, below header + persistent search + divider)
    let mouse_click_0 = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 5,
        row: 3,
        modifiers: KeyModifiers::empty(),
    };
    screen.handle_mouse(mouse_click_0, area);
    assert_eq!(
        screen.tree.selected,
        Some(0),
        "Click on row 0 should select item 0"
    );

    // Click row 1 in tree (y = area.y + 3 + 1 = 4)
    let mouse_click_1 = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 5,
        row: 4,
        modifiers: KeyModifiers::empty(),
    };
    screen.handle_mouse(mouse_click_1, area);
    assert_eq!(
        screen.tree.selected,
        Some(1),
        "Click on row 1 should select item 1"
    );

    // Click row 2 in tree (y = area.y + 3 + 2 = 5)
    let mouse_click_2 = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 5,
        row: 5,
        modifiers: KeyModifiers::empty(),
    };
    screen.handle_mouse(mouse_click_2, area);
    assert_eq!(
        screen.tree.selected,
        Some(2),
        "Click on row 2 should select item 2"
    );
}

#[test]
fn test_edit_mode_not_aborted_by_mouse_events() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;

    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
    screen.apply_remote_content(vec![(
        "items/sword.toml".to_string(),
        item_sword.to_string(),
    )]);

    // Open sword entity
    screen.open_detail("items".to_string(), "sword".to_string());
    assert!(screen.detail.is_some());
    assert_eq!(screen.focus, Focus::Detail);

    // Press Enter on the first field to start editing
    screen.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(
        screen.detail.as_ref().unwrap().is_editing(),
        "Detail should be in edit mode after Enter"
    );

    // Simulate a mouse move over the detail area
    let area = Rect::new(0, 0, 100, 40);
    let mouse_move = MouseEvent {
        kind: MouseEventKind::Moved,
        column: 50,
        row: 10,
        modifiers: KeyModifiers::empty(),
    };
    screen.handle_mouse(mouse_move, area);

    // Edit mode MUST NOT be aborted by mouse movement!
    assert!(
        screen.detail.as_ref().unwrap().is_editing(),
        "Edit mode should NOT be aborted by mouse movement"
    );
}

#[test]
fn test_save_all_entities_offline() {
    let temp_dir = std::env::temp_dir().join(format!(
        "spade_save_all_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let items_dir = temp_dir.join("items");
    std::fs::create_dir_all(&items_dir).unwrap();

    let sword_file = items_dir.join("sword.toml");
    std::fs::write(
            &sword_file,
            "id = \"sword\"\nname = \"Bronze Sword\"\ndescription = \"A sword.\"\nitem_type = \"weapon\"\nweight = 1.0\nvalue = 10\n",
        )
        .unwrap();

    let dagger_file = items_dir.join("dagger.toml");
    std::fs::write(
            &dagger_file,
            "id = \"dagger\"\nname = \"Iron Dagger\"\ndescription = \"A dagger.\"\nitem_type = \"weapon\"\nweight = 0.5\nvalue = 5\n",
        )
        .unwrap();

    let mut screen =
        EntitiesScreen::new_shared(temp_dir.clone(), TemplateRegistry::new(), FileMap::new());
    screen.apply_remote_content(vec![
        (
            "items/sword.toml".to_string(),
            std::fs::read_to_string(&sword_file).unwrap(),
        ),
        (
            "items/dagger.toml".to_string(),
            std::fs::read_to_string(&dagger_file).unwrap(),
        ),
    ]);
    // Switch to offline mode for test
    screen.remote_catalog = None;
    screen.sync_state = RemoteSyncState::Local;
    let mut item_map = HashMap::new();
    item_map.insert("sword".to_string(), sword_file.clone());
    item_map.insert("dagger".to_string(), dagger_file.clone());
    screen.file_map.insert("items".to_string(), item_map);

    // Modify sword in working registry directly
    screen.working_registry.items.get_mut("sword").unwrap().name = "Flaming Sword".to_string();
    screen
        .unsaved
        .insert(("items".to_string(), "sword".to_string()));

    // Open dagger in detail and modify it
    screen.open_detail("items".to_string(), "dagger".to_string());
    if let Some(ref mut detail) = screen.detail {
        detail.dirty = true;
        detail.registry.items.get_mut("dagger").unwrap().name = "Poison Dagger".to_string();
    }

    // Save all entities
    let res = screen.handle_command_action(&CommandAction::SaveAllEntities);
    assert_eq!(res, Ok(true));

    // Disk files updated
    let sword_content = std::fs::read_to_string(&sword_file).unwrap();
    assert!(sword_content.contains("Flaming Sword"));
    let dagger_content = std::fs::read_to_string(&dagger_file).unwrap();
    assert!(dagger_content.contains("Poison Dagger"));

    // In-memory registries updated
    assert_eq!(screen.registry.items["sword"].name, "Flaming Sword");
    assert_eq!(screen.registry.items["dagger"].name, "Poison Dagger");
    assert_eq!(screen.working_registry.items["sword"].name, "Flaming Sword");
    assert_eq!(
        screen.working_registry.items["dagger"].name,
        "Poison Dagger"
    );

    // Unsaved cleared & detail dirty cleared
    assert!(screen.unsaved.is_empty());
    assert!(!screen.detail.as_ref().unwrap().dirty);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_save_all_entities_online_batch() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );
    let item_sword = "id = \"sword\"\nname = \"Bronze Sword\"\ndescription = \"A sword.\"\nitem_type = \"weapon\"\n";
    let item_dagger = "id = \"dagger\"\nname = \"Iron Dagger\"\ndescription = \"A dagger.\"\nitem_type = \"weapon\"\n";
    screen.apply_remote_content(vec![
        ("items/sword.toml".to_string(), item_sword.to_string()),
        ("items/dagger.toml".to_string(), item_dagger.to_string()),
    ]);

    screen.working_registry.items.get_mut("sword").unwrap().name = "Sword+1".to_string();
    screen
        .unsaved
        .insert(("items".to_string(), "sword".to_string()));

    screen
        .working_registry
        .items
        .get_mut("dagger")
        .unwrap()
        .name = "Dagger+1".to_string();
    screen
        .unsaved
        .insert(("items".to_string(), "dagger".to_string()));

    let res = screen.handle_command_action(&CommandAction::SaveAllEntities);
    assert_eq!(res, Ok(true));

    let action = screen.take_action();
    match action {
        crate::screens::ScreenAction::RpcBatch(calls) => {
            assert_eq!(calls.len(), 2);
        }
        other => panic!("Expected RpcBatch, got: {other:?}"),
    }
}

#[test]
fn test_save_all_entities_empty_returns_err() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );
    let res = screen.handle_command_action(&CommandAction::SaveAllEntities);
    assert!(res.is_err());
    assert_eq!(res.unwrap_err(), "No unsaved entities");
}

#[test]
fn test_room_save_path_resolution_with_empty_room_area() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    let area_toml = "id = \"vale\"\nname = \"Starting Vale\"\ndescription = \"A vale.\"\n";
    let room_toml = "id = \"temple\"\nname = \"Temple\"\ndescription = \"A temple.\"\n";
    screen.apply_remote_content(vec![
        ("areas/vale/area.toml".to_string(), area_toml.to_string()),
        (
            "areas/vale/rooms/temple.toml".to_string(),
            room_toml.to_string(),
        ),
    ]);

    screen.open_detail("rooms".to_string(), "temple".to_string());
    if let Some(ref mut detail) = screen.detail {
        detail.dirty = true;
        if let Some(r) = detail
            .registry
            .areas
            .get_mut("vale")
            .and_then(|a| a.rooms.get_mut("temple"))
        {
            r.name = "Temple of Light".to_string();
        }
    }

    let res = screen.handle_command_action(&CommandAction::SaveEntity);
    assert_eq!(res, Ok(true));

    let action = screen.take_action();
    match action {
        crate::screens::ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "content.write");
            assert_eq!(params["path"], "areas/vale/rooms/temple.toml");
            assert!(
                params["content"]
                    .as_str()
                    .unwrap()
                    .contains("Temple of Light")
            );
        }
        other => panic!("Expected RpcCall, got {other:?}"),
    }
}

#[test]
fn test_room_save_fallback_path_with_empty_room_area() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    let area_toml = "id = \"vale\"\nname = \"Starting Vale\"\ndescription = \"A vale.\"\n";
    let room_toml = "id = \"temple\"\nname = \"Temple\"\ndescription = \"A temple.\"\n";
    screen.apply_remote_content(vec![
        ("areas/vale/area.toml".to_string(), area_toml.to_string()),
        (
            "areas/vale/rooms/temple.toml".to_string(),
            room_toml.to_string(),
        ),
    ]);
    // Clear file_map to force fallback path resolution
    screen.file_map.clear();

    screen.open_detail("rooms".to_string(), "temple".to_string());
    if let Some(ref mut detail) = screen.detail {
        detail.dirty = true;
        if let Some(r) = detail
            .registry
            .areas
            .get_mut("vale")
            .and_then(|a| a.rooms.get_mut("temple"))
        {
            r.name = "Temple of Light".to_string();
        }
    }

    let res = screen.handle_command_action(&CommandAction::SaveEntity);
    assert_eq!(res, Ok(true));

    let action = screen.take_action();
    match action {
        crate::screens::ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "content.write");
            assert_eq!(params["path"], "areas/vale/rooms/temple.toml");
        }
        other => panic!("Expected RpcCall, got {other:?}"),
    }
}

#[test]
fn test_room_apply_changes_with_empty_room_area() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    let area_toml = "id = \"vale\"\nname = \"Starting Vale\"\ndescription = \"A vale.\"\n";
    let room_toml = "id = \"temple\"\nname = \"Temple\"\ndescription = \"A temple.\"\n";
    screen.apply_remote_content(vec![
        ("areas/vale/area.toml".to_string(), area_toml.to_string()),
        (
            "areas/vale/rooms/temple.toml".to_string(),
            room_toml.to_string(),
        ),
    ]);

    screen.open_detail("rooms".to_string(), "temple".to_string());
    if let Some(ref mut detail) = screen.detail {
        detail.dirty = true;
        if let Some(r) = detail
            .registry
            .areas
            .get_mut("vale")
            .and_then(|a| a.rooms.get_mut("temple"))
        {
            r.name = "Temple of Light".to_string();
        }
        detail.apply_changes(&mut screen.working_registry);
    }

    // Verify room is still present in working_registry under vale
    assert!(
        screen.working_registry.areas["vale"]
            .rooms
            .contains_key("temple")
    );
    assert_eq!(
        screen.working_registry.areas["vale"].rooms["temple"].name,
        "Temple of Light"
    );

    // Now commit saved entity
    screen.commit_saved_entity("rooms", "temple");
    assert!(screen.registry.areas["vale"].rooms.contains_key("temple"));
    assert_eq!(
        screen.registry.areas["vale"].rooms["temple"].name,
        "Temple of Light"
    );
}

#[test]
fn test_room_delete_path_resolution_with_empty_room_area() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    let area_toml = "id = \"vale\"\nname = \"Starting Vale\"\ndescription = \"A vale.\"\n";
    let room_toml = "id = \"temple\"\nname = \"Temple\"\ndescription = \"A temple.\"\n";
    screen.apply_remote_content(vec![
        ("areas/vale/area.toml".to_string(), area_toml.to_string()),
        (
            "areas/vale/rooms/temple.toml".to_string(),
            room_toml.to_string(),
        ),
    ]);

    screen.open_detail("rooms".to_string(), "temple".to_string());
    if let Some(ref mut detail) = screen.detail {
        detail.deleted = true;
    }
    screen.handle_detail_key(KeyEvent::from(KeyCode::Enter));

    let action = screen.take_action();
    match action {
        crate::screens::ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "content.delete");
            assert_eq!(params["path"], "areas/vale/rooms/temple.toml");
        }
        other => panic!("Expected RpcCall, got {other:?}"),
    }
}

#[test]
fn test_clean_remote_path_normalizes_content_prefixes() {
    let content_path = PathBuf::from("content");
    assert_eq!(
        clean_remote_path("content/areas/vale/rooms/temple.toml", &content_path),
        "areas/vale/rooms/temple.toml"
    );
    assert_eq!(
        clean_remote_path(
            "/mock/content/areas/vale/rooms/temple.toml",
            &PathBuf::from("/mock/content"),
        ),
        "areas/vale/rooms/temple.toml"
    );
    assert_eq!(
        clean_remote_path(
            "/mock/custom/content/areas/vale/rooms/temple.toml",
            &content_path,
        ),
        "areas/vale/rooms/temple.toml"
    );
    assert_eq!(
        clean_remote_path("areas/vale/rooms/temple.toml", &content_path),
        "areas/vale/rooms/temple.toml"
    );
    assert_eq!(
        clean_remote_path("content/items/sword.toml", &content_path),
        "items/sword.toml"
    );
}

#[test]
fn test_room_save_cleans_content_prefix_from_file_map() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    let area_toml = "id = \"vale\"\nname = \"Starting Vale\"\ndescription = \"A vale.\"\n";
    let room_toml = "id = \"temple\"\nname = \"Temple\"\ndescription = \"A temple.\"\n";
    screen.apply_remote_content(vec![
        ("areas/vale/area.toml".to_string(), area_toml.to_string()),
        (
            "areas/vale/rooms/temple.toml".to_string(),
            room_toml.to_string(),
        ),
    ]);
    // Overwrite file_map to simulate local content startup prefix
    let mut rooms_map = HashMap::new();
    rooms_map.insert(
        "vale:temple".to_string(),
        PathBuf::from("content/areas/vale/rooms/temple.toml"),
    );
    screen.file_map.insert("rooms".to_string(), rooms_map);

    screen.open_detail("rooms".to_string(), "temple".to_string());
    if let Some(ref mut detail) = screen.detail {
        detail.dirty = true;
        if let Some(r) = detail
            .registry
            .areas
            .get_mut("vale")
            .and_then(|a| a.rooms.get_mut("temple"))
        {
            r.name = "Temple of Light".to_string();
        }
    }

    let res = screen.handle_command_action(&CommandAction::SaveEntity);
    assert_eq!(res, Ok(true));

    let action = screen.take_action();
    match action {
        crate::screens::ScreenAction::RpcCall { method, params, .. } => {
            assert_eq!(method, "content.write");
            assert_eq!(params["path"], "areas/vale/rooms/temple.toml");
            assert!(
                params["content"]
                    .as_str()
                    .unwrap()
                    .contains("Temple of Light")
            );
        }
        other => panic!("Expected RpcCall, got {other:?}"),
    }
}

#[test]
fn test_apply_remote_content_preserves_unsaved_edits_and_drafts() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
    let item_dagger = r#"
id = "dagger"
name = "Iron Dagger"
description = "A swift dagger."
item_type = "weapon"
"#;
    screen.apply_remote_content(vec![
        ("items/sword.toml".to_string(), item_sword.to_string()),
        ("items/dagger.toml".to_string(), item_dagger.to_string()),
    ]);

    // 1. Edit sword in detail
    screen.open_detail("items".to_string(), "sword".to_string());
    if let Some(ref mut detail) = screen.detail {
        detail.dirty = true;
        if let Some(item) = detail.registry.items.get_mut("sword") {
            item.name = "Flaming Sword".to_string();
        }
    }
    screen.sync_detail_changes();
    assert!(
        screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string()))
    );

    // 2. Add a draft
    let draft_toml = r#"
id = "healing_potion"
name = "Healing Potion"
description = "Restores HP."
item_type = "consumable"
"#;
    screen.draft_data.insert(
        ("items".to_string(), "healing_potion".to_string()),
        draft_toml.to_string(),
    );
    insert_draft_into_registry(
        &mut screen.working_registry,
        "items",
        "healing_potion",
        draft_toml,
    );

    // 3. Simulate remote sync / reconnect where server sends updated dagger
    let server_dagger = r#"
id = "dagger"
name = "Silver Dagger"
description = "An updated dagger from server."
item_type = "weapon"
"#;
    screen.apply_remote_content(vec![
        ("items/sword.toml".to_string(), item_sword.to_string()),
        ("items/dagger.toml".to_string(), server_dagger.to_string()),
    ]);

    // Verify: server dagger was updated
    assert_eq!(screen.registry.items["dagger"].name, "Silver Dagger");
    assert_eq!(
        screen.working_registry.items["dagger"].name,
        "Silver Dagger"
    );

    // Verify: local unsaved edit on sword was PRESERVED
    assert_eq!(screen.working_registry.items["sword"].name, "Flaming Sword");
    assert!(
        screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string()))
    );
    assert!(screen.detail.as_ref().unwrap().dirty);
    assert_eq!(
        screen.detail.as_ref().unwrap().registry.items["sword"].name,
        "Flaming Sword"
    );

    // Verify: draft was PRESERVED
    assert!(
        screen
            .draft_data
            .contains_key(&("items".to_string(), "healing_potion".to_string()))
    );
    assert!(screen.working_registry.items.contains_key("healing_potion"));
}

#[test]
fn test_revert_current_entity() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
    screen.apply_remote_content(vec![(
        "items/sword.toml".to_string(),
        item_sword.to_string(),
    )]);

    // Edit sword
    screen.open_detail("items".to_string(), "sword".to_string());
    if let Some(ref mut detail) = screen.detail {
        detail.dirty = true;
        if let Some(item) = detail.registry.items.get_mut("sword") {
            item.name = "Flaming Sword".to_string();
        }
    }
    screen.sync_detail_changes();
    assert_eq!(screen.working_registry.items["sword"].name, "Flaming Sword");

    // Revert entity
    let reverted = screen
        .revert_current_entity()
        .expect("revert should succeed");
    assert!(reverted);
    assert_eq!(screen.working_registry.items["sword"].name, "Bronze Sword");
    assert!(
        !screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string()))
    );
    assert!(!screen.detail.as_ref().unwrap().dirty);

    // Revert again when clean returns Ok(false)
    let reverted_again = screen.revert_current_entity().unwrap();
    assert!(!reverted_again);
}

#[test]
fn test_insert_and_remove_draft_mark_dirty() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );
    assert!(!screen.take_drafts_dirty());

    screen.insert_draft(
        "items".to_string(),
        "longsword".to_string(),
        "id = \"longsword\"\nname = \"Longsword\"\n".to_string(),
    );
    assert!(screen.take_drafts_dirty());
    assert!(
        screen
            .draft_data
            .contains_key(&("items".to_string(), "longsword".to_string()))
    );

    // Restoring drafts must NOT flag dirty (already persisted)
    screen.restore_drafts(screen.drafts_map());
    screen.restore_drafts(std::collections::BTreeMap::new());
    assert!(!screen.take_drafts_dirty());

    screen.remove_draft("items", "longsword");
    assert!(screen.take_drafts_dirty());
    assert!(
        !screen
            .draft_data
            .contains_key(&("items".to_string(), "longsword".to_string()))
    );
}

#[test]
fn test_restore_drafts_rehydrates_registries() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );
    let whole_draft = r#"
id = "healing_potion"
name = "Healing Potion"
description = "Restores HP."
item_type = "consumable"
"#;
    let drafts = std::collections::BTreeMap::from([(
        "items/healing_potion".to_string(),
        whole_draft.to_string(),
    )]);
    screen.restore_drafts(drafts);

    assert!(
        screen
            .draft_data
            .contains_key(&("items".to_string(), "healing_potion".to_string()))
    );
    assert!(screen.registry.items.contains_key("healing_potion"));
    assert!(screen.working_registry.items.contains_key("healing_potion"));
    assert_eq!(
        screen
            .drafts_map()
            .get("items/healing_potion")
            .map(String::as_str),
        Some(whole_draft)
    );
}

#[test]
fn test_drafts_map_and_sidecar_roundtrip() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );
    let whole_draft = r#"
id = "health_potion"
name = "Health Potion"
description = "Restores HP."
item_type = "consumable"
"#;
    screen.insert_draft(
        "items".to_string(),
        "health_potion".to_string(),
        whole_draft.to_string(),
    );
    let serialized = screen.drafts_map();
    assert!(serialized.contains_key("items/health_potion"));

    // Simulate sidecar persistence + restore into a fresh screen
    let path = std::env::temp_dir().join(format!(
        "spade_entities_drafts_test_{}.json",
        std::process::id()
    ));
    crate::config_file::drafts::save_path(&path, &serialized).unwrap();
    let reloaded = crate::config_file::drafts::load_path(&path);

    let mut fresh = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );
    fresh.restore_drafts(reloaded);
    assert!(fresh.working_registry.items.contains_key("health_potion"));
    assert!(
        fresh
            .draft_data
            .contains_key(&("items".to_string(), "health_potion".to_string()))
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn test_reload_from_disk_preserves_unsaved_edits_and_drafts() {
    let temp_dir = std::env::temp_dir().join(format!("spade_reload_test_{}", std::process::id()));
    let items_dir = temp_dir.join("items");
    std::fs::create_dir_all(&items_dir).unwrap();
    std::fs::write(
        items_dir.join("sword.toml"),
        r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#,
    )
    .unwrap();

    let mut screen = EntitiesScreen::new(temp_dir.clone());
    assert_eq!(screen.registry.items["sword"].name, "Bronze Sword");
    assert!(screen.unsaved.is_empty());

    // Edit sword (unsaved)
    screen.open_detail("items".to_string(), "sword".to_string());
    if let Some(ref mut detail) = screen.detail {
        detail.dirty = true;
        if let Some(item) = detail.registry.items.get_mut("sword") {
            item.name = "Flaming Sword".to_string();
        }
        detail.apply_changes(&mut screen.working_registry);
    }
    screen.sync_detail_changes();
    assert!(
        screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string()))
    );

    // Add a draft
    screen.insert_draft(
        "items".to_string(),
        "healing_potion".to_string(),
        r#"
id = "healing_potion"
name = "Healing Potion"
description = "Restores HP."
item_type = "consumable"
"#
        .to_string(),
    );

    // Simulate the offline reload (e.g. Ctrl+R in offline mode)
    screen.reload_from_disk();

    assert_eq!(screen.working_registry.items["sword"].name, "Flaming Sword");
    assert!(
        screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string()))
    );
    assert!(
        screen
            .draft_data
            .contains_key(&("items".to_string(), "healing_potion".to_string()))
    );
    assert!(screen.working_registry.items.contains_key("healing_potion"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_bare_letter_keys_no_longer_trigger_actions() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );
    let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
    screen.apply_remote_content(vec![(
        "items/sword.toml".to_string(),
        item_sword.to_string(),
    )]);
    assert_eq!(screen.sync_state, RemoteSyncState::Synced { count: 1 });
    assert!(matches!(
        screen.pending_action,
        crate::screens::ScreenAction::None
    ));
    let drafts_before = screen.draft_data.len();
    let working_items_before = screen.working_registry.items.len();

    // Bare s / r / n in tree focus must not dispatch sync/create actions
    for key in ['s', 'r', 'n'] {
        screen.handle_key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE));
    }

    assert_eq!(screen.sync_state, RemoteSyncState::Synced { count: 1 });
    assert!(matches!(
        screen.pending_action,
        crate::screens::ScreenAction::None
    ));
    assert_eq!(screen.draft_data.len(), drafts_before);
    assert_eq!(screen.working_registry.items.len(), working_items_before);
}

#[test]
fn test_ctrl_n_creates_entity_from_tree_selection() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );
    let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
    screen.apply_remote_content(vec![(
        "items/sword.toml".to_string(),
        item_sword.to_string(),
    )]);
    screen.expand_all_tree();

    // Select the swords node in the tree
    let idx = screen
        .tree
        .flatten()
        .iter()
        .position(|(_, node)| node.data.category == "items" && node.data.id == "sword");
    let idx = idx.expect("sword node should exist in tree");
    screen.tree.selected = Some(idx);

    let items_before = screen.working_registry.items.len();
    screen.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL));

    assert_eq!(screen.working_registry.items.len(), items_before + 1);
    assert_eq!(screen.draft_data.len(), 1);
    assert_eq!(screen.focus, Focus::Detail);
    let new_item = screen
        .working_registry
        .items
        .iter()
        .find(|(id, _)| *id != "sword")
        .map(|(id, _)| id.clone())
        .expect("a new item draft should exist");
    assert!(
        screen
            .draft_data
            .contains_key(&("items".to_string(), new_item))
    );

    // bare n must do nothing even with a selection
    screen.show_help = false;
    screen.focus = Focus::Tree;
    let before = screen.draft_data.len();
    screen.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
    assert_eq!(screen.draft_data.len(), before);
}

#[test]
fn test_net_zero_revert_across_entity_switch_clears_unsaved() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );
    screen.apply_remote_content(vec![
        (
            "items/sword.toml".to_string(),
            "id = \"sword\"\nname = \"Iron Sword\"\ndescription = \"A sword.\"\nitem_type = \"weapon\"\n".to_string(),
        ),
        (
            "items/shield.toml".to_string(),
            "id = \"shield\"\nname = \"Oak Shield\"\ndescription = \"A shield.\"\nitem_type = \"armor\"\n".to_string(),
        ),
    ]);
    assert_eq!(screen.unsaved_count(), 0);

    // 1. Open sword, render once to populate layout targets, and edit its name (`"Iron Sword"` -> `"Iron Sword!"`)
    screen.open_detail("items".into(), "sword".into());
    assert_eq!(screen.focus, Focus::Detail);
    let mut buf = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 120, 36));
    screen.render(Rect::new(0, 0, 120, 36), &mut buf, None);
    assert!(screen.detail.as_mut().unwrap().focus_field_by_path("name"));
    screen.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    screen.handle_key(KeyEvent::new(KeyCode::Char('!'), KeyModifiers::NONE));
    screen.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(screen.unsaved_count(), 1);
    assert!(
        screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string()))
    );

    // 2. Switch to shield, then back to sword
    screen.open_detail("items".into(), "shield".into());
    assert_eq!(screen.unsaved_count(), 1);
    screen.open_detail("items".into(), "sword".into());
    assert!(screen.detail.as_ref().unwrap().dirty);

    // 3. Edit sword's name back to `"Iron Sword"` -> clears dirty and removes from unsaved
    screen.render(Rect::new(0, 0, 120, 36), &mut buf, None);
    assert!(screen.detail.as_mut().unwrap().focus_field_by_path("name"));
    screen.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    screen.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    screen.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

    assert!(!screen.detail.as_ref().unwrap().dirty);
    assert_eq!(screen.unsaved_count(), 0);
    assert!(
        !screen
            .unsaved
            .contains(&("items".to_string(), "sword".to_string()))
    );
}

#[test]
fn test_collection_dashboard_and_nondestructive_esc() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );
    screen.apply_remote_content(vec![(
        "items/dagger.toml".to_string(),
        "id = \"dagger\"\nname = \"Iron Dagger\"\ndescription = \"Sharp.\"\nitem_type = \"weapon\"\n".to_string(),
    )]);

    // Selecting the Items category shows the analytics Collection Dashboard (2 tiles + breakdown bars).
    let area = Rect::new(0, 0, 120, 34);
    let mut buf = ratatui::buffer::Buffer::empty(area);
    screen.tree.selected = Some(0);
    screen.show_collection = true;
    screen.render(area, &mut buf, None);
    assert!(screen.selected_collection_target().is_some());
    let rendered: String = (0..area.height)
        .flat_map(|y| (0..area.width).map(move |x| (x, y)))
        .map(|(x, y)| buf[(x, y)].symbol())
        .collect();
    assert!(rendered.contains("Total"));
    assert!(rendered.contains("Modified / Drafts"));
    assert!(rendered.contains("BY ITEM TYPE"));
    assert!(rendered.contains("weapon"));
    assert!(!rendered.contains("Showing"));

    // Mark dagger unsaved -> conditional quick-jump appears and Enter opens it.
    screen
        .unsaved
        .insert(("items".to_string(), "dagger".to_string()));
    screen.focus = Focus::Detail;
    screen.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(screen.detail.is_some());
    assert!(!screen.show_collection);

    // Preview (v) works from detail even if sidebar cursor is still on the Items folder node.
    screen.tree.selected = Some(0);
    screen.handle_key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE));
    assert!(screen.preview.is_some());
    screen.preview = None;

    // Non-destructive Esc moves focus back to sidebar without closing detail.
    screen.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(screen.focus, Focus::Tree);
    assert!(screen.detail.is_some());

    // Hover sweep across Collection Dashboard (including rows above list body) must not panic.
    screen.show_collection = true;
    screen.tree.selected = Some(0);
    for row in 0..area.height {
        for col in (0..area.width).step_by(6) {
            screen.render(area, &mut buf, Some((col, row)));
        }
    }
}

#[test]
fn test_areas_tree_mirrors_file_hierarchy_and_filters_subareas() {
    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );

    screen.apply_remote_content(vec![
        (
            "areas/starting_vale/area.toml".to_string(),
            r#"
id = "starting_vale"
name = "Starting Vale"
description = "Starter zone."
"#
            .to_string(),
        ),
        (
            "areas/starting_vale/rooms/town_square.toml".to_string(),
            r#"
name = "Town Square"
description = "The central square."
"#
            .to_string(),
        ),
        (
            "areas/starting_vale/areas/sewers/area.toml".to_string(),
            r#"
id = "sewers"
name = "The Sewers"
description = "Below the vale."
"#
            .to_string(),
        ),
        (
            "areas/starting_vale/areas/sewers/rooms/sewer_entrance.toml".to_string(),
            r#"
name = "Sewer Entrance"
description = "Damp grate."
"#
            .to_string(),
        ),
        (
            "areas/starting_vale/areas/sewers/areas/deep/area.toml".to_string(),
            r#"
id = "deep"
name = "The Deep"
description = "Below the sewers."
"#
            .to_string(),
        ),
    ]);
    screen.expand_all_tree();

    // Inspect nested hierarchy:
    // Areas (3) -> Starting Vale -> [area.toml, Rooms (1) -> Town Square, Areas (2) -> The Sewers -> [area.toml, Rooms (1) -> Sewer Entrance, Areas (1) -> The Deep -> [area.toml]]]
    let flat = screen.tree.flatten();
    let labels: Vec<(u16, String, String, String)> = flat
        .iter()
        .map(|(depth, node)| {
            (
                *depth,
                node.label.clone(),
                node.data.category.clone(),
                node.data.id.clone(),
            )
        })
        .collect();

    assert_eq!(
        labels,
        vec![
            (0, "Areas (3)".into(), "areas".into(), "".into()),
            (
                1,
                "Starting Vale".into(),
                "areas_folder".into(),
                "starting_vale".into()
            ),
            (
                2,
                "area.toml".into(),
                "areas".into(),
                "starting_vale".into()
            ),
            (
                2,
                "Rooms (1)".into(),
                "rooms_folder".into(),
                "starting_vale".into()
            ),
            (
                3,
                "Town Square".into(),
                "rooms".into(),
                "town_square".into()
            ),
            (
                2,
                "Areas (2)".into(),
                "subareas_folder".into(),
                "starting_vale".into()
            ),
            (
                3,
                "The Sewers".into(),
                "areas_folder".into(),
                "starting_vale.sewers".into()
            ),
            (
                4,
                "area.toml".into(),
                "areas".into(),
                "starting_vale.sewers".into()
            ),
            (
                4,
                "Rooms (1)".into(),
                "rooms_folder".into(),
                "starting_vale.sewers".into()
            ),
            (
                5,
                "Sewer Entrance".into(),
                "rooms".into(),
                "sewer_entrance".into()
            ),
            (
                4,
                "Areas (1)".into(),
                "subareas_folder".into(),
                "starting_vale.sewers".into()
            ),
            (
                5,
                "The Deep".into(),
                "areas_folder".into(),
                "starting_vale.sewers.deep".into()
            ),
            (
                6,
                "area.toml".into(),
                "areas".into(),
                "starting_vale.sewers.deep".into()
            ),
        ]
    );

    // Search filtering into sub-area keeps full ancestor chain without unrelated rooms
    screen.search = Some("sewer entrance".into());
    screen.rebuild_tree();
    let filtered_labels: Vec<String> = screen
        .tree
        .flatten()
        .into_iter()
        .map(|(_, n)| n.label.clone())
        .collect();
    assert_eq!(
        filtered_labels,
        vec![
            "Areas (1)",
            "Starting Vale",
            "Areas (1)",
            "The Sewers",
            "Rooms (1)",
            "Sewer Entrance",
        ]
    );

    // Clear search, select Rooms (1) folder under Starting Vale, press Enter -> toggles collapse instead of opening detail
    screen.search = None;
    screen.rebuild_tree();
    screen.detail = None;
    let rooms_idx = screen
        .tree
        .flatten()
        .iter()
        .position(|(_, n)| n.data.category == "rooms_folder" && n.data.id == "starting_vale")
        .expect("rooms_folder row");
    screen.tree.selected = Some(rooms_idx);
    screen.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(
        screen.detail.is_none(),
        "Enter on rooms_folder must toggle collapse rather than opening inspector"
    );
    assert!(screen.tree.flatten()[rooms_idx].1.collapsed);

    // Sub-area fallback path expansion
    assert_eq!(
        super::crud::construct_fallback_path("rooms", "sewer_entrance", "starting_vale.sewers"),
        "areas/starting_vale/areas/sewers/rooms/sewer_entrance.toml"
    );
    assert_eq!(
        super::crud::construct_fallback_path("areas", "starting_vale.sewers", ""),
        "areas/starting_vale/areas/sewers/area.toml"
    );
}

#[test]
fn test_open_detail_syncs_tree_selection_and_multiterm_fuzzy_filter() {
    let area_toml = r#"
id = "vale"
name = "Starting Vale"
description = "A peaceful valley."
level_range = [1, 10]
"#;
    let bridge_toml = r#"
id = "old_stone_bridge"
area = "vale"
name = "Old Stone Bridge"
description = "An arched stone bridge."
[exits]
"#;
    let square_toml = r#"
id = "town_square"
area = "vale"
name = "Town Square"
description = "The busy square."
[exits]
"#;
    let mut screen =
        EntitiesScreen::new_shared(PathBuf::from("."), TemplateRegistry::new(), FileMap::new());
    screen.apply_remote_content(vec![
        ("areas/vale/area.toml".to_string(), area_toml.to_string()),
        (
            "areas/vale/rooms/old_stone_bridge.toml".to_string(),
            bridge_toml.to_string(),
        ),
        (
            "areas/vale/rooms/town_square.toml".to_string(),
            square_toml.to_string(),
        ),
    ]);

    // Categories start collapsed by default; expand Areas -> Starting Vale (leaving Rooms collapsed)
    // to simulate viewing the Area Collection Dashboard.
    assert!(screen.tree.flatten()[0].1.collapsed);
    screen.tree.selected = Some(0);
    screen.tree.toggle_selected();
    screen.sync_expanded_keys_from_tree();

    let area_folder_idx = screen
        .tree
        .flatten()
        .iter()
        .position(|(_, n)| n.data.category == "areas_folder" && n.data.id == "vale")
        .expect("areas_folder");
    screen.tree.selected = Some(area_folder_idx);
    screen.tree.toggle_selected();
    screen.sync_expanded_keys_from_tree();

    let rooms_folder_idx = screen
        .tree
        .flatten()
        .iter()
        .position(|(_, n)| n.data.category == "rooms_folder" && n.data.id == "vale")
        .expect("rooms_folder");
    assert!(screen.tree.flatten()[rooms_folder_idx].1.collapsed);

    let area_folder_idx = screen
        .tree
        .flatten()
        .iter()
        .position(|(_, n)| n.data.category == "areas_folder" && n.data.id == "vale")
        .expect("areas_folder");
    screen.tree.selected = Some(area_folder_idx);
    screen.show_collection = true;

    // Opening the room from the dashboard expands Rooms and selects old_stone_bridge in the tree.
    screen.open_detail("rooms".to_string(), "old_stone_bridge".to_string());
    let sel = screen.tree.selected_data().expect("selected room in tree");
    assert_eq!(sel.category, "rooms");
    assert_eq!(sel.id, "old_stone_bridge");

    // Re-opening the already-cached room after moving back to the area folder still syncs selection.
    screen.tree.selected = Some(area_folder_idx);
    screen.show_collection = true;
    screen.open_detail("rooms".to_string(), "old_stone_bridge".to_string());
    let sel2 = screen.tree.selected_data().expect("re-selected room");
    assert_eq!(sel2.category, "rooms");
    assert_eq!(sel2.id, "old_stone_bridge");

    // Multi-term fuzzy search: "ston br" narrows to Old Stone Bridge and excludes Town Square.
    screen.search = Some("ston br".to_string());
    screen.rebuild_tree();
    let flat = screen.tree.flatten();
    assert!(
        flat.iter()
            .any(|(_, n)| n.data.category == "rooms" && n.data.id == "old_stone_bridge"),
        "expected Old Stone Bridge to match 'ston br'"
    );
    assert!(
        !flat
            .iter()
            .any(|(_, n)| n.data.category == "rooms" && n.data.id == "town_square"),
        "expected Town Square to be excluded by 'ston br'"
    );
}

#[test]
fn test_sidebar_default_collapsed_shortcuts_and_nondestructive_search_reveal() {
    let mut screen =
        EntitiesScreen::new_shared(PathBuf::from("."), TemplateRegistry::new(), FileMap::new());
    screen.apply_remote_content(vec![
        (
            "areas/vale/area.toml".to_string(),
            r#"
id = "vale"
name = "Starting Vale"
description = "A peaceful valley."
level_range = [1, 10]
"#
            .to_string(),
        ),
        (
            "areas/vale/rooms/old_stone_bridge.toml".to_string(),
            r#"
id = "old_stone_bridge"
area = "vale"
name = "Old Stone Bridge"
description = "An arched stone bridge."
[exits]
"#
            .to_string(),
        ),
        (
            "mobs/stone_golem.toml".to_string(),
            r#"
id = "stone_golem"
name = "Stone Golem"
description = "A heavy stone guardian."
level = 5
health = [40, 60]
"#
            .to_string(),
        ),
        (
            "items/iron_sword.toml".to_string(),
            r#"
id = "iron_sword"
name = "Iron Sword"
description = "A sturdy sword."
item_type = "weapon"
"#
            .to_string(),
        ),
    ]);

    // 1. Fresh online load starts with all top-level categories collapsed.
    let initial_flat = screen.tree.flatten();
    assert_eq!(
        initial_flat.len(),
        3,
        "only Areas, Items, Mobs headers visible"
    );
    assert!(
        initial_flat
            .iter()
            .all(|(depth, node)| *depth == 0 && node.collapsed)
    );

    // 2. Ctrl+O expands all and persists across rebuild_tree(); Ctrl+W collapses all and persists.
    screen.handle_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL));
    assert!(screen.tree.flatten().len() > 3);
    screen.rebuild_tree();
    assert!(
        screen
            .tree
            .flatten()
            .iter()
            .any(|(_, n)| n.data.category == "rooms" && n.data.id == "old_stone_bridge")
    );
    screen.handle_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
    assert_eq!(screen.tree.flatten().len(), 3);
    screen.rebuild_tree();
    assert_eq!(screen.tree.flatten().len(), 3);

    // 3. Manually expand Items while Areas and Mobs remain collapsed, then search "stone".
    let items_idx = screen
        .tree
        .flatten()
        .iter()
        .position(|(_, n)| n.data.category == "items" && n.data.id.is_empty())
        .expect("Items category header");
    screen.tree.selected = Some(items_idx);
    screen.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(
        screen
            .tree
            .flatten()
            .iter()
            .any(|(_, n)| n.data.category == "items" && n.data.id == "iron_sword")
    );

    screen.handle_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
    for ch in "stone".chars() {
        screen.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    let search_flat = screen.tree.flatten();
    assert!(
        search_flat
            .iter()
            .any(|(_, n)| n.data.category == "rooms" && n.data.id == "old_stone_bridge"),
        "search should reveal matching room under collapsed Areas"
    );
    assert!(
        search_flat
            .iter()
            .any(|(_, n)| n.data.category == "mobs" && n.data.id == "stone_golem"),
        "search should reveal matching mob under collapsed Mobs"
    );

    // Clearing search without opening anything restores Areas & Mobs collapsed, keeps Items expanded.
    screen.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    let after_clear = screen.tree.flatten();
    assert!(
        after_clear
            .iter()
            .any(|(_, n)| n.data.category == "items" && n.data.id == "iron_sword"),
        "Items was expanded before search and should stay expanded"
    );
    assert!(
        !after_clear
            .iter()
            .any(|(_, n)| n.data.category == "rooms" && n.data.id == "old_stone_bridge"),
        "Areas was collapsed before search and should return to collapsed"
    );
    assert!(
        !after_clear
            .iter()
            .any(|(_, n)| n.data.category == "mobs" && n.data.id == "stone_golem"),
        "Mobs was collapsed before search and should return to collapsed"
    );

    // 4. Search again, open the matched mob, then clear search via Esc in tree:
    // Mobs stays expanded with stone_golem selected, while Areas returns to collapsed.
    screen.handle_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
    for ch in "stone".chars() {
        screen.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    screen.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)); // leave search bar
    screen.open_detail("mobs".to_string(), "stone_golem".to_string());
    screen.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)); // focus -> Tree
    screen.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)); // clear search filter

    let after_open_clear = screen.tree.flatten();
    assert!(
        after_open_clear
            .iter()
            .any(|(_, n)| n.data.category == "mobs" && n.data.id == "stone_golem"),
        "opened mob's category should stay expanded after clearing search"
    );
    assert!(
        !after_open_clear
            .iter()
            .any(|(_, n)| n.data.category == "rooms" && n.data.id == "old_stone_bridge"),
        "unopened Areas category should return to collapsed after clearing search"
    );
    let sel = screen.tree.selected_data().expect("selected node");
    assert_eq!(sel.category, "mobs");
    assert_eq!(sel.id, "stone_golem");
}

#[test]
fn test_modal_and_popup_suppress_background_hover_and_sidebar_clicks() {
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

    let mut screen = EntitiesScreen::new_shared(
        PathBuf::from("/mock/content"),
        TemplateRegistry::new(),
        FileMap::new(),
    );
    let item_sword = r#"
id = "sword"
name = "Bronze Sword"
description = "A basic sword."
item_type = "weapon"
"#;
    screen.apply_remote_content(vec![(
        "items/sword.toml".to_string(),
        item_sword.to_string(),
    )]);
    screen.open_detail("items".to_string(), "sword".to_string());

    let area = Rect::new(0, 0, 120, 40);
    let mut buf = Buffer::empty(area);
    let tree_hover_pos = Some((2, 3));

    // Baseline: hovering a tree row sets tree.hovered when no overlay is open.
    screen.render(area, &mut buf, tree_hover_pos);
    assert!(
        screen.tree.hovered.is_some(),
        "baseline hover over tree row should set tree.hovered"
    );
    let new_rect = screen.sidebar_new_rect.expect("sidebar + New rect");

    // 1. Help modal suppresses tree and detail hover.
    screen.show_help = true;
    screen.render(area, &mut buf, tree_hover_pos);
    assert!(screen.tree.hovered.is_none());
    assert!(screen.detail.as_ref().unwrap().hovered_idx.is_none());
    screen.show_help = false;

    // 2. Detail modal dialog (delete dialog) suppresses tree and detail hover
    //    AND blocks sidebar + New click bleed-through.
    if let Some(ref mut d) = screen.detail {
        d.delete_dialog = Some(crate::components::Dialog::new(
            crate::theme::DialogTone::Destructive,
            "Delete?",
            "Confirm delete.",
            &["Cancel".into(), "Delete".into()],
        ));
    }
    screen.render(area, &mut buf, tree_hover_pos);
    assert!(screen.tree.hovered.is_none());
    assert!(screen.detail.as_ref().unwrap().hovered_idx.is_none());

    let drafts_before = screen.draft_data.len();
    screen.handle_mouse(
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: new_rect.x,
            row: new_rect.y,
            modifiers: KeyModifiers::NONE,
        },
        area,
    );
    assert_eq!(
        screen.draft_data.len(),
        drafts_before,
        "clicking sidebar + New behind a detail modal must not create a draft"
    );

    if let Some(ref mut d) = screen.detail {
        d.delete_dialog = None;
    }

    // 3. Floating Dropdown popup suppresses sidebar tree and underlying field hover.
    if let Some(ref mut d) = screen.detail {
        d.edit_mode = crate::screens::entity_inspector::EditMode::Dropdown {
            field: "item_type".to_string(),
            dropdown: crate::components::DropdownList::new(
                vec!["weapon".into(), "armor".into()],
                0,
                Rect::new(40, 10, 20, 1),
            ),
            original: "weapon".to_string(),
        };
    }
    screen.render(area, &mut buf, tree_hover_pos);
    assert!(screen.tree.hovered.is_none());
    assert!(screen.detail.as_ref().unwrap().hovered_idx.is_none());
}

#[test]
fn test_opening_config_assets_offline_and_online_is_not_dirty() {
    // 1. Offline mode with trailing LF and CRLF files.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("spade_cfg_clean_{}_{}", std::process::id(), nanos));
    std::fs::create_dir_all(&dir).unwrap();
    let rules_content = "[progression]\nmax_level = 50\n";
    let motd_content = "Welcome to OxideMUD!\r\nHave fun.\r\n";
    std::fs::write(dir.join("rules.toml"), rules_content).unwrap();
    std::fs::write(dir.join("motd.txt"), motd_content).unwrap();

    let mut offline = EntitiesScreen::new(dir.clone());
    for cat in ["rules", "motd"] {
        offline.open_detail(cat.to_string(), cat.to_string());
        let detail = offline.detail.as_ref().expect("detail opened");
        assert!(!detail.dirty, "{cat} should not be dirty on offline open");
        assert!(
            !detail.raw_editor.dirty,
            "{cat} raw_editor should not be dirty on offline open"
        );
        offline.sync_detail_changes();
        assert!(offline.unsaved.is_empty());
        assert!(offline.unsaved_raw_files.is_empty());
    }

    // Editing marks dirty; reverting back to clean clears dirty.
    offline.open_detail("motd".to_string(), "motd".to_string());
    let detail = offline.detail.as_mut().expect("motd detail");
    detail.raw_editor.lines[0] = "Changed!".to_string();
    detail.recompute_dirty();
    assert!(detail.dirty);
    assert!(detail.raw_editor.dirty);
    detail.raw_editor.lines[0] = "Welcome to OxideMUD!".to_string();
    detail.recompute_dirty();
    assert!(!detail.dirty);
    assert!(!detail.raw_editor.dirty);

    let _ = std::fs::remove_dir_all(&dir);

    // 2. Online mode with trailing LF and CRLF files.
    let mut online = EntitiesScreen::new(PathBuf::from("."));
    online.set_online(true);
    online.apply_remote_content(vec![
        ("rules.toml".to_string(), rules_content.to_string()),
        ("motd.txt".to_string(), motd_content.to_string()),
    ]);
    for cat in ["rules", "motd"] {
        online.open_detail(cat.to_string(), cat.to_string());
        let detail = online.detail.as_ref().expect("detail opened");
        assert!(!detail.dirty, "{cat} should not be dirty on online open");
        assert!(
            !detail.raw_editor.dirty,
            "{cat} raw_editor should not be dirty on online open"
        );
        online.sync_detail_changes();
        assert!(online.unsaved.is_empty());
        assert!(online.unsaved_raw_files.is_empty());
    }
}

#[test]
fn nested_sub_area_draft_paths_expand_dot_segments() {
    let mut reg = TemplateRegistry::default();
    let mut area: oxide_core::templates::AreaTemplate = toml::from_str(
        "id = \"vale.sewers\"\nname = \"Sewers\"\ndescription = \"Under the vale\"\n",
    )
    .unwrap();
    let room: oxide_core::templates::RoomTemplate = toml::from_str(
        "id = \"pipe\"\narea = \"vale.sewers\"\nname = \"Main Pipe\"\ndescription = \"Wet pipe\"\n",
    )
    .unwrap();
    area.rooms.insert("pipe".into(), room);
    reg.areas.insert("vale.sewers".into(), area);

    let area_inspector = EntityInspectorScreen::new(
        reg.clone(),
        "areas".into(),
        "vale.sewers".into(),
        std::collections::HashMap::new(),
        Some(PathBuf::from("/tmp/content")),
        true,
    );
    assert_eq!(
        area_inspector.resolve_save_path().unwrap(),
        PathBuf::from("/tmp/content/areas/vale/areas/sewers/area.toml")
    );

    let room_inspector = EntityInspectorScreen::new(
        reg,
        "rooms".into(),
        "pipe".into(),
        std::collections::HashMap::new(),
        Some(PathBuf::from("/tmp/content")),
        true,
    );
    assert_eq!(
        room_inspector.resolve_save_path().unwrap(),
        PathBuf::from("/tmp/content/areas/vale/areas/sewers/rooms/pipe.toml")
    );
}

#[test]
fn apply_remote_content_preserves_unsaved_raw_toml_buffer() {
    let mut screen = EntitiesScreen::new(PathBuf::from("."));
    screen.set_online(true);
    let initial = "id = \"goblet\"\nname = \"Goblet\"\ndescription = \"A cup.\"\nitem_type = \"misc\"\nsubtype = \"trash\"\nrarity = \"common\"\nlevel_requirement = 1\nweight = 1.0\nvalue = 0\n";
    screen.apply_remote_content(vec![("items/goblet.toml".into(), initial.into())]);
    screen.open_detail("items".into(), "goblet".into());
    {
        let detail = screen.detail.as_mut().unwrap();
        detail.view_mode = crate::screens::entity_inspector::ViewMode::RawToml;
        detail
            .raw_editor
            .set_content(&format!("{initial}# unsaved comment"));
        detail.dirty = true;
    }

    screen.apply_remote_content(vec![("items/goblet.toml".into(), initial.into())]);
    let detail = screen.detail.as_ref().unwrap();
    assert_eq!(
        detail.view_mode,
        crate::screens::entity_inspector::ViewMode::RawToml
    );
    assert!(
        detail
            .raw_editor
            .to_string_content()
            .contains("# unsaved comment")
    );
    assert!(detail.dirty);
}

fn rename_fixture(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "spade_rename_{tag}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let files = [
        (
            "items/sword.toml",
            "id = \"sword\"\nname = \"Sword\"\ndescription = \"\"\nitem_type = \"weapon\"\n",
        ),
        (
            "areas/vale/area.toml",
            "id = \"vale\"\nname = \"Vale\"\ndescription = \"\"\n",
        ),
        (
            "areas/vale/areas/sewers/area.toml",
            "id = \"sewers\"\nname = \"Sewers\"\ndescription = \"\"\n",
        ),
        (
            "areas/vale/areas/sewers/rooms/den.toml",
            "id = \"den\"\narea = \"vale.sewers\"\nname = \"Den\"\ndescription = \"\"\n",
        ),
    ];
    for (rel, content) in files {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    dir
}

fn rename_in_detail(screen: &mut EntitiesScreen, category: &str, from: &str, to: &str) {
    screen.open_detail(category.to_string(), from.to_string());
    let detail = screen.detail.as_mut().unwrap();
    if category == "items" {
        detail.registry.items.get_mut(from).unwrap().id = to.to_string();
    } else {
        detail.registry.areas.get_mut(from).unwrap().id = to.to_string();
    }
    detail.dirty = true;
    screen.sync_detail_changes();
}

#[test]
fn test_rename_survives_navigating_away_before_save() {
    let dir = rename_fixture("item");
    let mut screen = EntitiesScreen::new(dir.clone());
    rename_in_detail(&mut screen, "items", "sword", "blade");
    screen.open_detail("areas".to_string(), "vale".to_string());

    screen
        .handle_command_action(&CommandAction::SaveAllEntities)
        .unwrap();

    assert!(dir.join("items/blade.toml").is_file());
    assert!(!dir.join("items/sword.toml").exists());
    assert!(!screen.working_registry.items.contains_key("sword"));
    let _ = std::fs::remove_dir_all(dir);
}

fn press(screen: &mut EntitiesScreen, code: KeyCode) {
    screen.handle_key(ratatui::crossterm::event::KeyEvent::new(
        code,
        KeyModifiers::NONE,
    ));
}

#[test]
fn test_cancelling_area_rename_restores_id() {
    let dir = rename_fixture("cancel");
    let mut screen = EntitiesScreen::new(dir.clone());
    rename_in_detail(&mut screen, "areas", "vale", "glen");

    press(&mut screen, KeyCode::Esc);

    assert!(screen.rename_prompt.is_none());
    assert!(screen.working_registry.areas.contains_key("vale"));
    assert!(!screen.working_registry.areas.contains_key("glen"));
    assert!(screen.renames.is_empty());
    assert!(screen.unsaved.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_area_without_dependents_renames_without_warning() {
    let dir = rename_fixture("lonely");
    std::fs::remove_dir_all(dir.join("areas/vale/areas")).unwrap();
    let mut screen = EntitiesScreen::new(dir.clone());
    screen.open_detail("items".to_string(), "sword".to_string());
    let detail = screen.detail.as_mut().unwrap();
    detail.registry.items.get_mut("sword").unwrap().name = "Blade".to_string();
    detail.dirty = true;
    rename_in_detail(&mut screen, "areas", "vale", "glen");
    assert!(screen.rename_prompt.is_none());

    screen
        .handle_command_action(&CommandAction::SaveAllEntities)
        .unwrap();

    assert!(dir.join("areas/glen/area.toml").is_file());
    assert!(!dir.join("areas/vale").exists());
    let item = std::fs::read_to_string(dir.join("items/sword.toml")).unwrap();
    assert!(item.contains("Blade"), "{item}");
    assert!(screen.unsaved.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_saving_renamed_area_rewrites_references() {
    let dir = rename_fixture("area");
    let mut screen = EntitiesScreen::new(dir.clone());
    rename_in_detail(&mut screen, "areas", "vale", "glen");
    assert!(screen.rename_prompt.is_some());
    // Nothing is written until the warning is answered.
    assert!(
        screen
            .handle_command_action(&CommandAction::SaveEntity)
            .is_err()
    );
    assert!(dir.join("areas/vale").is_dir());
    press(&mut screen, KeyCode::Right);
    press(&mut screen, KeyCode::Enter);
    assert!(screen.rename_prompt.is_none());

    screen
        .handle_command_action(&CommandAction::SaveEntity)
        .unwrap();

    assert!(!dir.join("areas/vale").exists());
    assert!(screen.registry.areas.contains_key("glen.sewers"));
    assert_eq!(
        screen.registry.areas["glen.sewers"].rooms["den"].area,
        "glen.sewers"
    );
    assert!(screen.unsaved.is_empty());

    // Saving a sub-area keeps its local ID on disk and writes to the same folder.
    screen.open_detail("areas".to_string(), "glen.sewers".to_string());
    screen
        .handle_command_action(&CommandAction::SaveEntity)
        .unwrap();
    let saved = std::fs::read_to_string(dir.join("areas/glen/areas/sewers/area.toml")).unwrap();
    assert!(saved.contains("id = \"sewers\""), "{saved}");
    assert!(!dir.join("areas/glen/areas/glen.sewers").exists());
    let _ = std::fs::remove_dir_all(dir);
}
