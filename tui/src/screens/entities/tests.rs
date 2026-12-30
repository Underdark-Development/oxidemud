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
    ]);

    // Inspect nested hierarchy:
    // Areas (1) -> Starting Vale -> [area.toml, Rooms (1) -> Town Square, Areas (1) -> The Sewers -> [area.toml, Rooms (1) -> Sewer Entrance]]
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
            (0, "Areas (1)".into(), "areas".into(), "".into()),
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
                "Areas (1)".into(),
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
