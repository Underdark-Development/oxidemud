use super::*;
use oxide_ws_rpc::Request as RpcRequest;
use std::fs;
use std::path::PathBuf;

#[test]
fn test_load_player_data_from_db() {
    let db = oxide_data::Database::open_in_memory().unwrap();
    let conn = db.conn();

    conn.execute(
            "INSERT INTO accounts (id, username, password_hash, access_level) VALUES (1, 'legolas_acc', 'hash', 'player')",
            [],
        )
        .unwrap();

    conn.execute("INSERT INTO entities (id, type) VALUES (100, 'player')", [])
        .unwrap();

    conn.execute(
            "INSERT INTO characters (id, account_id, name, race, class, gender, pronoun_subject, pronoun_object, pronoun_possessive, level, experience, entity_id, spawn_key, current_room_key, recall_room_key) \
             VALUES (1, 1, 'Legolas', 'elf', 'ranger', 'male', 'he', 'him', 'his', 10, 25000, 100, 'room_1', 'room_1', 'room_1')",
            [],
        )
        .unwrap();

    let attrs = oxide_data::AttributesRow {
        strength: 12,
        dexterity: 18,
        intelligence: 11,
        wisdom: 14,
        constitution: 12,
        charisma: 10,
    };
    oxide_data::save_attributes_component(conn, 100, &attrs).unwrap();

    oxide_data::save_health_component(conn, 100, 85, 85).unwrap();
    oxide_data::save_level_component(conn, 100, 10).unwrap();
    oxide_data::save_experience_component(conn, 100, 25000).unwrap();
    oxide_data::save_golds_component(conn, 100, 1, 2, 3, 4).unwrap();

    let mut skills = std::collections::HashMap::new();
    skills.insert("archery".to_string(), 45);
    oxide_data::save_skills(conn, 100, &skills).unwrap();

    let res = load_player_data_from_db(&db, "Legolas").unwrap();

    assert_eq!(res.get("name").and_then(|v| v.as_str()), Some("Legolas"));
    assert_eq!(res.get("race_id").and_then(|v| v.as_str()), Some("elf"));
    assert_eq!(res.get("class_id").and_then(|v| v.as_str()), Some("ranger"));
    assert_eq!(res.get("level").and_then(|v| v.as_u64()), Some(10));
    assert_eq!(res.get("experience").and_then(|v| v.as_u64()), Some(25000));
    assert_eq!(
        res.pointer("/gold/copper").and_then(|v| v.as_i64()),
        Some(1)
    );
    assert_eq!(
        res.pointer("/gold/silver").and_then(|v| v.as_i64()),
        Some(2)
    );
    assert_eq!(res.pointer("/gold/gold").and_then(|v| v.as_i64()), Some(3));
    assert_eq!(
        res.pointer("/gold/platinum").and_then(|v| v.as_i64()),
        Some(4)
    );
    assert_eq!(
        res.pointer("/attributes/strength").and_then(|v| v.as_u64()),
        Some(12)
    );
    assert_eq!(
        res.pointer("/attributes/dexterity")
            .and_then(|v| v.as_u64()),
        Some(18)
    );
    assert_eq!(
        res.pointer("/health/current").and_then(|v| v.as_u64()),
        Some(85)
    );
    assert_eq!(
        res.pointer("/health/max").and_then(|v| v.as_u64()),
        Some(85)
    );
    assert_eq!(
        res.pointer("/skills/archery").and_then(|v| v.as_u64()),
        Some(45)
    );

    let fail_res = load_player_data_from_db(&db, "Nobody");
    assert!(fail_res.is_err());
    assert_eq!(fail_res.unwrap_err().0, StatusCode::NOT_FOUND);
}

fn test_content_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oxide_ws_rpc_{}_{}", name, uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn test_req(method: &str, params: serde_json::Value) -> RpcRequest {
    RpcRequest {
        jsonrpc: "2.0".to_string(),
        id: 1,
        method: method.to_string(),
        params: Some(params),
    }
}

#[test]
fn resolve_content_path_rejects_traversal_absolute_and_escape() {
    let content_dir = test_content_dir("traversal");
    // Empty path is rejected.
    assert!(resolve_content_path(&content_dir, "").is_err());
    // Absolute paths are not content-relative.
    assert!(resolve_content_path(&content_dir, "/etc/shadow").is_err());
    assert!(resolve_content_path(&content_dir, "//etc/passwd").is_err());
    // `..` traversal in any position is rejected.
    assert!(resolve_content_path(&content_dir, "../escape.toml").is_err());
    assert!(resolve_content_path(&content_dir, "sub/../../escape.toml").is_err());
    assert!(resolve_content_path(&content_dir, "a/b/../../../etc/motd").is_err());
    // A benign relative path resolves inside the content directory.
    let ok = resolve_content_path(&content_dir, "items/foo.toml").unwrap();
    assert_eq!(ok, content_dir.join("items/foo.toml"));
    let _ = fs::remove_dir_all(&content_dir);
}

#[cfg(unix)]
#[test]
fn resolve_content_path_rejects_symlink_escape() {
    let content_dir = test_content_dir("symlink");
    let outside = test_content_dir("outside");
    std::os::unix::fs::symlink(&outside, content_dir.join("linkdir")).unwrap();
    // No `..` is present, but the path lands outside the content root via a
    // symlinked directory; the containment check must reject it.
    assert!(resolve_content_path(&content_dir, "linkdir/secret.toml").is_err());
    let _ = fs::remove_dir_all(&content_dir);
    let _ = fs::remove_dir_all(&outside);
}

#[cfg(unix)]
#[test]
fn content_write_delete_rejects_final_component_symlink() {
    // A FILE symlink as the FINAL path component is not canonicalized by
    // the containment check (only existing dirs are), so it would otherwise
    // pass through; `content.write`/`content.delete` must still refuse it.
    // Tests `write_content_sync`/`delete_content_sync` directly (rather
    // than via the RPC dispatch) so no other test's shared CONTENT_PATH
    // OnceLock is disturbed.
    let content_dir = test_content_dir("symlink-final");
    let outside = test_content_dir("symlink-final-outside");
    fs::create_dir_all(&outside).unwrap();
    let outside_target = outside.join("pwned.toml");
    fs::write(&outside_target, "ORIGINAL").unwrap();
    std::os::unix::fs::symlink(&outside_target, content_dir.join("pwn.toml")).unwrap();

    // `content.write` through the symlink is rejected (by containment check
    // or final-component symlink guard) and the outside target is NOT overwritten.
    let err = write_content_sync(&content_dir, "pwn.toml", "EVIL")
        .expect_err("write through a symlink must be rejected");
    assert!(
        err.code == ERR_CONTENT_VALIDATION || err.code == -32602,
        "unexpected error code: {}",
        err.code
    );
    assert_eq!(
        fs::read_to_string(&outside_target).unwrap(),
        "ORIGINAL",
        "the symlink target must not be overwritten"
    );

    // `content.delete` through the symlink is refused: the link itself is
    // not unlinked and the outside target is untouched.
    let err = delete_content_sync(&content_dir, "pwn.toml")
        .expect_err("delete through a symlink must be rejected");
    assert!(
        err.code == ERR_CONTENT_VALIDATION || err.code == -32602,
        "unexpected error code: {}",
        err.code
    );
    assert!(
        fs::symlink_metadata(content_dir.join("pwn.toml")).is_ok(),
        "the symlink itself must not be unlinked"
    );
    assert_eq!(fs::read_to_string(&outside_target).unwrap(), "ORIGINAL");

    let _ = fs::remove_dir_all(&content_dir);
    let _ = fs::remove_dir_all(&outside);
}

#[tokio::test(flavor = "current_thread")]
async fn content_write_validation_gate_never_touches_real_tree_on_error() {
    let _shutdown_guard = crate::shutdown::shutdown_test_lock().lock().await;
    // Single shared content dir, set once so the global CONTENT_PATH
    // OnceLock is not raced across parallel tests.
    let content_dir = if let Some(p) = crate::get_content_path() {
        p.clone()
    } else {
        let d = test_content_dir("gate");
        crate::set_content_path(d.clone());
        d
    };
    // Seed a valid area with a spawn point so the world passes the
    // registry's "at least one [[spawns]]" validation. This also proves a
    // pre-existing valid tree is copied into staging untouched by a failed
    // write.
    let area_dir = content_dir.join("areas/test_area");
    fs::create_dir_all(area_dir.join("rooms")).unwrap();
    fs::write(
        area_dir.join("area.toml"),
        "id = \"test_area\"\n\
             name = \"Test Area\"\n\
             description = \"A test area.\"\n\
             [[spawns]]\n\
             room = \"test_room\"\n\
             label = \"Test Spawn\"\n\
             description = \"Spawn here.\"\n",
    )
    .unwrap();
    fs::write(
        area_dir.join("rooms/test_room.toml"),
        "id = \"test_room\"\n\
             name = \"Test Room\"\n\
             description = \"A test room.\"\n",
    )
    .unwrap();
    let admin = AuthedUser {
        username: "tester".into(),
        access_level: "admin".into(),
    };

    // 1. RBAC: a non-immortal key is rejected before any write happens.
    let lurker = AuthedUser {
        username: "lurker".into(),
        access_level: "player".into(),
    };
    let resp = handle_request(
        &test_req(
            "content.write",
            serde_json::json!({ "path": "items/x.toml", "content": "id = \"x\"" }),
        ),
        &lurker,
    )
    .await;
    let err = resp.error.expect("non-immortal write must be rejected");
    assert_eq!(err.code, ERR_FORBIDDEN);
    assert!(!content_dir.join("items/x.toml").exists());

    // 2. Invalid template TOML: validation gate fails with -32002 and the
    //    real content tree is left untouched (staging-only write).
    let bad = test_req(
        "content.write",
        serde_json::json!({ "path": "items/broken.toml", "content": "id = \"unterminated" }),
    );
    let resp = handle_request(&bad, &admin).await;
    let err = resp.error.expect("invalid content must fail validation");
    assert_eq!(err.code, ERR_CONTENT_VALIDATION);
    assert!(
        !content_dir.join("items/broken.toml").exists(),
        "invalid write must not reach the real content dir"
    );

    // 3. Valid template: gate passes and the file lands in `.staging/`, leaving the committed tree untouched.
    let valid = "\
id = \"test_goblet\"\n\
name = \"Test Goblet\"\n\
description = \"A test goblet.\"\n\
item_type = \"misc\"\n\
subtype = \"trash\"\n\
rarity = \"common\"\n\
level_requirement = 1\n\
weight = 1.0\n\
value = 0\n\
flags = []\n\
allowed_classes = []\n\
allowed_races = []\n\
allowed_alignments = []\n\
triggers = []\n";
    let ok = test_req(
        "content.write",
        serde_json::json!({ "path": "items/test_goblet.toml", "content": valid }),
    );
    let resp = handle_request(&ok, &admin).await;
    assert!(resp.error.is_none(), "valid write failed: {:?}", resp.error);
    assert!(
        !content_dir.join("items/test_goblet.toml").exists(),
        "valid write must stay in .staging until committed"
    );
    let written = fs::read_to_string(content_dir.join(".staging/items/test_goblet.toml"))
        .expect("valid write must be staged");
    assert!(written.contains("test_goblet"));

    if crate::get_content_path().as_ref() != Some(&content_dir) {
        let _ = fs::remove_dir_all(&content_dir);
    }
}

#[test]
fn content_write_delete_roundtrip() {
    let _shutdown_guard = crate::shutdown::shutdown_test_lock().blocking_lock();
    // `content.delete` roundtrip. Uses `write_content_sync`/`delete_content_sync`
    // directly (rather than via the RPC dispatch) so no other test's shared
    // CONTENT_PATH OnceLock is disturbed, matching the symlink test.
    let content_dir = test_content_dir("roundtrip");
    // Seed a script file through the real write path, then delete it.
    // `.rhai` bypasses the template validation gate (no registry), keeping
    // the write both real and dependency-free.
    write_content_sync(&content_dir, "scripts/thing.rhai", "fn main() {}\n")
        .expect("seeding the file must succeed");
    assert!(content_dir.join(".staging/scripts/thing.rhai").exists());
    assert!(!content_dir.join("scripts/thing.rhai").exists());
    assert!(read_content_sync(&content_dir, "scripts/thing.rhai").is_ok());

    let msg = delete_content_sync(&content_dir, "scripts/thing.rhai")
        .expect("deleting an existing file must succeed");
    assert!(msg.contains("deleted"));
    assert!(
        !content_dir.join(".staging/scripts/thing.rhai").exists(),
        "the file must be removed from the staging tree"
    );
    assert!(read_content_sync(&content_dir, "scripts/thing.rhai").is_err());

    // Deleting a non-existent path is an error (not found), not a no-op.
    let err = delete_content_sync(&content_dir, "scripts/ghost.rhai")
        .expect_err("deleting a missing file must fail");
    assert_eq!(err.code, ERR_INVALID_PARAMS);

    let _ = fs::remove_dir_all(&content_dir);
}

#[tokio::test(flavor = "current_thread")]
async fn content_delete_requires_confirm() {
    let _shutdown_guard = crate::shutdown::shutdown_test_lock().lock().await;
    // `content.delete` is destructive: like the imm.* ops it must demand
    // `confirm: true` in params, else -32004. The confirm gate runs in the
    // dispatcher BEFORE the content path is touched, so this is testable
    // via handle_request without disturbing the shared CONTENT_PATH OnceLock.
    let admin = AuthedUser {
        username: "tester".into(),
        access_level: "admin".into(),
    };

    // Without `confirm` (or with `confirm: false`) -> -32004.
    for params in [
        serde_json::json!({ "path": "scripts/gone.rhai" }),
        serde_json::json!({ "path": "scripts/gone.rhai", "confirm": false }),
    ] {
        let resp = handle_request(&test_req("content.delete", params), &admin).await;
        let err = resp.error.expect("delete without confirm must be rejected");
        assert_eq!(err.code, ERR_CONFIRM_REQUIRED);
    }

    // With `confirm: true` the gate passes: the response is no longer a
    // confirm-required error (it proceeds to the content handler, which
    // either succeeds or fails for an unrelated reason depending on the
    // shared content path). The actual unlink is covered by
    // `content_write_delete_roundtrip`.
    let resp = handle_request(
        &test_req(
            "content.delete",
            serde_json::json!({ "path": "scripts/gone.rhai", "confirm": true }),
        ),
        &admin,
    )
    .await;
    if let Some(err) = resp.error {
        assert_ne!(
            err.code, ERR_CONFIRM_REQUIRED,
            "confirm:true must clear the confirm gate"
        );
    }
}

#[test]
fn content_write_enforces_size_and_path_bounds() {
    // Cheap pre-write bounds are a pure function, so this needs no content
    // path (and cannot race the shared CONTENT_PATH OnceLock).
    let err = validate_content_write_bounds("items/x.toml", &"x".repeat(MAX_CONTENT_BYTES + 1))
        .expect_err("oversized content must be rejected");
    assert_eq!(err.code, ERR_INVALID_PARAMS);

    let deep = vec!["a"; MAX_PATH_DEPTH + 1].join("/") + "/x.toml";
    let err = validate_content_write_bounds(&deep, "id = \\\"x\\\"")
        .expect_err("overdeep path must be rejected");
    assert_eq!(err.code, ERR_INVALID_PARAMS);

    let long_path = "a/".repeat(MAX_PATH_LEN) + "x.toml";
    let err = validate_content_write_bounds(&long_path, "id = \\\"x\\\"")
        .expect_err("overlong path must be rejected");
    assert_eq!(err.code, ERR_INVALID_PARAMS);

    // A normal short template path + modest content passes the bounds.
    assert!(validate_content_write_bounds("items/x.toml", "id = \\\"x\\\"").is_ok());
}

#[test]
fn dispatch_loop_rejects_malformed_frame() {
    // A malformed frame (invalid JSON, or valid JSON that isn't a Request)
    // must map to a JSON-RPC parse error (-32700) response and never panic
    // in dispatch_loop. We exercise the exact parse branch: assert the
    // frame fails `serde_json::from_str::<RpcRequest>` (the condition
    // dispatch_loop dispatches on) and that it produces the parse-error
    // response via `build_parse_error_response`.
    let frames = ["not json {", r#"{"foo": 1}"#, r#"[1,2,3]"#];
    for frame in frames {
        assert!(
            serde_json::from_str::<RpcRequest>(frame).is_err(),
            "frame should not parse as a Request: {frame:?}"
        );
        let response = build_parse_error_response();
        assert!(response.result.is_none(), "parse error carries no result");
        let err = response
            .error
            .expect("parse-error branch must carry an error body");
        assert_eq!(err.code, ERR_PARSE, "code must be -32700 (ERR_PARSE)");
        assert_eq!(err.message, "parse error");
    }
}

#[tokio::test]
async fn test_content_read_and_list_methods() {
    let tmp =
        std::env::temp_dir().join(format!("oxide_test_content_read_{}", uuid::Uuid::new_v4()));
    let content_dir = tmp.join("content");
    std::fs::create_dir_all(content_dir.join("items")).unwrap();
    std::fs::create_dir_all(content_dir.join("areas/midgaard")).unwrap();

    std::fs::write(
        content_dir.join("items/sword.toml"),
        "id = \"iron_sword\"\nname = \"Iron Sword\"\n",
    )
    .unwrap();
    std::fs::write(
        content_dir.join("areas/midgaard/temple.toml"),
        "id = \"temple_1\"\nname = \"Temple of Midgaard\"\n",
    )
    .unwrap();

    let _admin = AuthedUser {
        username: "immortal_tester".into(),
        access_level: "immortal".into(),
    };
    let lurker = AuthedUser {
        username: "player_tester".into(),
        access_level: "player".into(),
    };

    // 1. RBAC enforcement
    let read_req = test_req(
        "content.read",
        serde_json::json!({ "path": "items/sword.toml" }),
    );
    let resp = handle_request(&read_req, &lurker).await;
    assert_eq!(resp.error.unwrap().code, ERR_FORBIDDEN);

    let list_req = test_req("content.list", serde_json::json!({}));
    let resp = handle_request(&list_req, &lurker).await;
    assert_eq!(resp.error.unwrap().code, ERR_FORBIDDEN);

    // 2. Traversal rejection in read
    let bad_read = read_content_sync(&content_dir, "../etc/passwd");
    assert!(bad_read.is_err());
    assert_eq!(bad_read.unwrap_err().code, ERR_INVALID_PARAMS);

    // 3. Successful read
    let ok_read = read_content_sync(&content_dir, "items/sword.toml").expect("read must succeed");
    assert_eq!(ok_read["path"], "items/sword.toml");
    assert!(ok_read["content"].as_str().unwrap().contains("iron_sword"));
    assert!(ok_read["size_bytes"].as_u64().unwrap() > 0);

    // 4. File not found
    let missing = read_content_sync(&content_dir, "items/ghost.toml");
    assert!(missing.is_err());
    assert_eq!(missing.unwrap_err().code, ERR_INVALID_PARAMS);

    // 5. Successful list all (include_content: false)
    let all_files = list_content_sync(&content_dir, None, false).expect("list must succeed");
    let list = all_files["files"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["path"], "areas/midgaard/temple.toml");
    assert_eq!(list[0]["category"], "areas");
    assert!(list[0].get("content").is_none());
    assert_eq!(list[1]["path"], "items/sword.toml");
    assert_eq!(list[1]["category"], "items");
    assert!(list[1].get("content").is_none());

    // 6. Successful list with category filter and include_content: true
    let item_files =
        list_content_sync(&content_dir, Some("items"), true).expect("list category must succeed");
    let item_list = item_files["files"].as_array().unwrap();
    assert_eq!(item_list.len(), 1);
    assert_eq!(item_list[0]["path"], "items/sword.toml");
    assert!(
        item_list[0]["content"]
            .as_str()
            .unwrap()
            .contains("iron_sword")
    );

    // 7. Traversal in category filter rejected
    let bad_cat = list_content_sync(&content_dir, Some("../areas"), false);
    assert_eq!(bad_cat.unwrap_err().code, ERR_INVALID_PARAMS);

    // 8. Successful list all with include_content: true
    let res = list_content_sync(&content_dir, None, true).expect("list with content must succeed");
    let files = res["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert!(files[0]["content"].as_str().is_some());
    assert!(files[1]["content"].as_str().is_some());

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn ws_rpc_simulate_rbac_dispatch_and_concurrency_guard() {
    let builder = AuthedUser {
        username: "bob_builder".into(),
        access_level: "builder".into(),
    };
    let player = AuthedUser {
        username: "lurker".into(),
        access_level: "player".into(),
    };

    // 1. RBAC: regular player is rejected; builder is allowed.
    let resp = handle_request(
        &test_req(
            "simulate.group_formation",
            serde_json::json!({
                "formation": "Line",
                "members": [{ "class_id": "warrior", "has_shield": false, "is_front_row": true }]
            }),
        ),
        &player,
    )
    .await;
    assert_eq!(
        resp.error.expect("player must be forbidden").code,
        ERR_FORBIDDEN
    );

    let resp = handle_request(
        &test_req(
            "simulate.group_formation",
            serde_json::json!({
                "formation": "Line",
                "members": [{ "class_id": "warrior", "has_shield": false, "is_front_row": true }]
            }),
        ),
        &builder,
    )
    .await;
    assert!(
        resp.error.is_none(),
        "builder should be allowed: {:?}",
        resp.error
    );
    let output = resp
        .result
        .as_ref()
        .and_then(|v| v.get("output"))
        .and_then(|v| v.as_str())
        .expect("simulate.group_formation must return { output }");
    assert!(output.contains("Line"));

    let resp = handle_request(
        &test_req(
            "simulate.death_penalty",
            serde_json::json!({
                "current_level": 5,
                "current_xp": 1500,
                "allow_revive_room": false
            }),
        ),
        &builder,
    )
    .await;
    assert!(
        resp.error.is_none(),
        "death_penalty failed: {:?}",
        resp.error
    );
    assert!(
        resp.result
            .as_ref()
            .and_then(|v| v.get("output"))
            .and_then(|v| v.as_str())
            .is_some()
    );

    // 2. Unknown simulate.<op> returns ERR_METHOD_NOT_FOUND.
    let resp = handle_request(
        &test_req("simulate.unknown_op", serde_json::json!({})),
        &builder,
    )
    .await;
    assert_eq!(
        resp.error.expect("unknown simulate op must fail").code,
        ERR_METHOD_NOT_FOUND
    );

    // 3. Invalid params return ERR_INVALID_PARAMS.
    let resp = handle_request(
        &test_req(
            "simulate.loot",
            serde_json::json!({ "mob_id": "goblin", "iterations": "not_a_number" }),
        ),
        &builder,
    )
    .await;
    assert_eq!(
        resp.error.expect("bad json types must fail").code,
        ERR_INVALID_PARAMS
    );

    let resp = handle_request(
        &test_req(
            "simulate.group_formation",
            serde_json::json!({ "formation": "Line", "members": [] }),
        ),
        &builder,
    )
    .await;
    assert_eq!(
        resp.error.expect("empty members must fail").code,
        ERR_INVALID_PARAMS
    );

    // 4. Concurrency guard: holding all permits rejects new simulations with ERR_SIM_BUSY.
    let mut permits = Vec::new();
    for _ in 0..MAX_CONCURRENT_SIMS {
        permits.push(SIM_SEMAPHORE.try_acquire().expect("permit available"));
    }
    let busy_resp = handle_request(
        &test_req(
            "simulate.group_formation",
            serde_json::json!({
                "formation": "Line",
                "members": [{ "class_id": "warrior", "has_shield": false, "is_front_row": true }]
            }),
        ),
        &builder,
    )
    .await;
    assert_eq!(
        busy_resp.error.expect("busy server must reject").code,
        ERR_SIM_BUSY
    );
    drop(permits);

    let recovered = handle_request(
        &test_req(
            "simulate.group_formation",
            serde_json::json!({
                "formation": "Line",
                "members": [{ "class_id": "warrior", "has_shield": false, "is_front_row": true }]
            }),
        ),
        &builder,
    )
    .await;
    assert!(recovered.error.is_none());
}

#[test]
fn sim_rpc_loads_staged_content_into_cached_registry() {
    let content_dir = test_content_dir("sim_staged_cache");
    fs::create_dir_all(content_dir.join("mobs")).unwrap();
    fs::write(
        content_dir.join("mobs/rat.toml"),
        "id = \"rat\"\nname = \"Giant Rat\"\ndescription = \"A rat\"\nshort_desc = \"a giant rat\"\nlevel = 1\nsize = \"small\"\n[health]\ncurrent = 10\nmax = 10\n",
    )
    .unwrap();

    let reg1 = sim_rpc::load_cached_merged_registry(&content_dir).expect("load base");
    assert!(reg1.mobs.contains_key("rat"));

    // Stage a new mob in .staging/ and verify the revision-keyed cache refreshes.
    staging::stage_write_public(
        &content_dir,
        "mobs/slime.toml",
        "id = \"slime\"\nname = \"Green Slime\"\ndescription = \"A slime\"\nshort_desc = \"a green slime\"\nlevel = 2\nsize = \"small\"\n[health]\ncurrent = 15\nmax = 15\n",
    )
    .expect("stage slime");

    let reg2 = sim_rpc::load_cached_merged_registry(&content_dir).expect("load staged");
    assert!(reg2.mobs.contains_key("rat"));
    assert!(reg2.mobs.contains_key("slime"));

    let _ = fs::remove_dir_all(&content_dir);
}

#[tokio::test]
async fn imm_cancel_shutdown_requires_admin_and_confirm() {
    let imm = AuthedUser {
        username: "imm".into(),
        access_level: "immortal".into(),
    };
    let admin = AuthedUser {
        username: "admin".into(),
        access_level: "admin".into(),
    };

    let denied = handle_request(
        &test_req(
            "imm.cancel_shutdown",
            serde_json::json!({ "confirm": true }),
        ),
        &imm,
    )
    .await;
    assert_eq!(denied.error.as_ref().map(|e| e.code), Some(ERR_FORBIDDEN));

    let unconfirmed = handle_request(
        &test_req("imm.cancel_shutdown", serde_json::json!({})),
        &admin,
    )
    .await;
    assert_eq!(
        unconfirmed.error.as_ref().map(|e| e.code),
        Some(ERR_CONFIRM_REQUIRED)
    );

    let ok = handle_request(
        &test_req(
            "imm.cancel_shutdown",
            serde_json::json!({ "confirm": true }),
        ),
        &admin,
    )
    .await;
    assert!(ok.error.is_none());
}

#[tokio::test]
async fn content_commit_rejects_non_integer_delay_mins() {
    let admin = AuthedUser {
        username: "admin".into(),
        access_level: "admin".into(),
    };
    let resp = handle_request(
        &test_req(
            "content.commit",
            serde_json::json!({ "confirm": true, "delay_mins": "five" }),
        ),
        &admin,
    )
    .await;
    // Either content path is unconfigured (-32003) or invalid params (-32602),
    // never silently coerced to 0 / immediate shutdown.
    let code = resp.error.as_ref().map(|e| e.code);
    assert!(matches!(
        code,
        Some(ERR_INVALID_PARAMS) | Some(ERR_CONTENT_NOT_CONFIGURED)
    ));
}

fn setup_mcp_test_content_dir(tag: &str) -> PathBuf {
    let dir = test_content_dir(tag);
    fs::create_dir_all(dir.join("areas/vale/rooms")).unwrap();
    fs::write(
        dir.join("areas/vale/area.toml"),
        "id = \"vale\"\nname = \"Vale\"\ndescription = \"Valley\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("areas/vale/rooms/square.toml"),
        "id = \"square\"\narea = \"vale\"\nname = \"Town Square\"\ndescription = \"Stone square\"\n",
    )
    .unwrap();
    dir
}

async fn post_mcp(
    app: &Router,
    host: &str,
    role: Option<&str>,
    body: serde_json::Value,
) -> (StatusCode, Option<String>, serde_json::Value) {
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    let payload = serde_json::to_string(&body).unwrap();
    let mut builder = axum::http::Request::builder()
        .method("POST")
        .uri("/mcp")
        .header("host", host)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream");
    if let Some(r) = role {
        builder = builder.header("x-test-role", r);
    }
    let req = builder.body(axum::body::Body::from(payload)).unwrap();

    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let session_id = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let resp_body = String::from_utf8_lossy(&bytes);
    let json = serde_json::from_str(&resp_body)
        .unwrap_or_else(|_| serde_json::json!({ "raw": resp_body }));
    (status, session_id, json)
}

#[tokio::test]
async fn mcp_http_auth_middleware_rejects_missing_auth() {
    let api_cfg = ApiConfig::default();
    let ct = tokio_util::sync::CancellationToken::new();
    let app = build_api_router(&api_cfg, vec!["localhost".into()], ct);

    let (status, _, _) = post_mcp(
        &app,
        "localhost",
        None,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list",
            "params": {}
        }),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn mcp_http_stateless_tools_rbac_and_host_validation() {
    let _shutdown_guard = crate::shutdown::shutdown_test_lock().lock().await;
    let content_dir = setup_mcp_test_content_dir("http_mcp");
    if crate::get_content_path().is_none() {
        crate::set_content_path(content_dir.clone());
    }
    let ct = tokio_util::sync::CancellationToken::new();
    let mcp_state = mcp::build_mcp_service(
        content_dir.clone(),
        vec!["localhost".into(), "mud.example.com".into()],
        2 * 1024 * 1024,
        ct,
    );

    // Test harness router injects AuthedUser from a test header (so parallel tests
    // never fight over the global DB singleton).
    let app = Router::new()
        .route("/mcp", axum::routing::any(mcp::mcp_http_handler))
        .with_state(mcp_state)
        .layer(middleware::from_fn(
            |mut req: axum::extract::Request, next: Next| async move {
                let role = req
                    .headers()
                    .get("x-test-role")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("immortal")
                    .to_string();
                req.extensions_mut().insert(AuthedUser {
                    username: format!("test_{role}"),
                    access_level: role,
                });
                next.run(req).await
            },
        ));

    // 1. Disallowed Host header rejected (DNS rebinding guard).
    let (bad_host_status, _, _) = post_mcp(
        &app,
        "evil.example",
        None,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1.0" }
            }
        }),
    )
    .await;
    assert_eq!(bad_host_status, StatusCode::FORBIDDEN);

    // 2. Allowed custom Host header succeeds stateless initialize with no session ID.
    let (init_status, session_id, init_json) = post_mcp(
        &app,
        "mud.example.com",
        None,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1.0" }
            }
        }),
    )
    .await;
    assert_eq!(init_status, StatusCode::OK, "init resp: {init_json}");
    assert!(
        session_id.is_none(),
        "expected stateless response without Mcp-Session-Id"
    );
    assert!(init_json.pointer("/result/capabilities/tools").is_some());
    assert!(
        init_json
            .pointer("/result/capabilities/resources")
            .is_some()
    );
    assert!(init_json.pointer("/result/capabilities/prompts").is_some());

    // 3. tools/list returns all exposed tools without needing a session ID.
    let (list_status, _, list_json) = post_mcp(
        &app,
        "localhost",
        None,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }),
    )
    .await;
    assert_eq!(list_status, StatusCode::OK, "list resp: {list_json}");
    let tools = list_json
        .pointer("/result/tools")
        .and_then(|v| v.as_array())
        .expect("tools array");
    assert!(
        tools.len() >= 100,
        "expected >=100 tools, got {}",
        tools.len()
    );
    for expected in [
        "list_areas",
        "create_area",
        "simulate_loot",
        "imm_kick",
        "content_commit",
    ] {
        assert!(
            tools
                .iter()
                .any(|t| t.get("name").and_then(|n| n.as_str()) == Some(expected)),
            "missing tool {expected}"
        );
    }

    // 4. Immortal can call get_stats against the in-process backend.
    let (stats_status, _, stats_json) = post_mcp(
        &app,
        "localhost",
        Some("immortal"),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "get_stats", "arguments": {} }
        }),
    )
    .await;
    assert_eq!(stats_status, StatusCode::OK, "stats resp: {stats_json}");
    assert_eq!(
        stats_json
            .pointer("/result/isError")
            .and_then(|v| v.as_bool()),
        Some(false),
        "stats resp: {stats_json}"
    );

    // 5. Immortal cannot run admin-only imm_shutdown.
    let (sd_status, _, sd_json) = post_mcp(
        &app,
        "localhost",
        Some("immortal"),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "imm_shutdown", "arguments": { "confirm": true } }
        }),
    )
    .await;
    assert_eq!(sd_status, StatusCode::OK);
    let sd_text = sd_json
        .pointer("/result/content/0/text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    assert!(
        sd_text.to_ascii_lowercase().contains("admin"),
        "expected admin RBAC error, got: {sd_text}"
    );

    // 6. Mortal cannot call content_status (RBAC enforced via x-test-role header).
    let (mortal_status, _, mortal_json) = post_mcp(
        &app,
        "localhost",
        Some("player"),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": { "name": "content_status", "arguments": {} }
        }),
    )
    .await;
    assert_eq!(mortal_status, StatusCode::OK);
    let mortal_text = mortal_json
        .pointer("/result/content/0/text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    assert!(
        mortal_text.to_ascii_lowercase().contains("forbidden"),
        "expected mortal forbidden error, got: {mortal_text}"
    );

    if crate::get_content_path().as_ref() != Some(&content_dir) {
        let _ = fs::remove_dir_all(&content_dir);
    }
}

#[test]
fn resolve_client_ip_respects_trusted_proxies() {
    use std::net::IpAddr;
    let proxy: IpAddr = "172.18.0.5".parse().unwrap();
    let direct: IpAddr = "198.51.100.10".parse().unwrap();
    let trusted = vec!["127.0.0.1".to_string(), "172.18.0.0/16".to_string()];

    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "x-forwarded-for",
        "203.0.113.1, 198.51.100.7".parse().unwrap(),
    );
    // Untrusted peer cannot spoof forwarded headers.
    assert_eq!(
        resolve_client_ip(Some(direct), &headers, &trusted),
        Some(direct)
    );
    // Trusted proxy picks rightmost untrusted hop (resisting spoofed leftmost IP).
    assert_eq!(
        resolve_client_ip(Some(proxy), &headers, &trusted),
        Some("198.51.100.7".parse().unwrap())
    );
    // Trusted proxy honors CF-Connecting-IP when present.
    headers.insert("cf-connecting-ip", "203.0.113.99".parse().unwrap());
    assert_eq!(
        resolve_client_ip(Some(proxy), &headers, &trusted),
        Some("203.0.113.99".parse().unwrap())
    );
    // IPv6 CIDR matching works.
    let v6_trusted = vec!["fd00:abcd::/32".to_string()];
    assert!(is_trusted_proxy(
        "fd00:abcd::42".parse().unwrap(),
        &v6_trusted
    ));
    assert!(!is_trusted_proxy(
        "2001:db8::1".parse().unwrap(),
        &v6_trusted
    ));
}

#[test]
fn resolve_content_path_and_staging_reject_non_canonical_and_dotfiles() {
    let content_dir = test_content_dir("non_canon");
    assert!(resolve_content_path(&content_dir, "./items/foo.toml").is_err());
    assert!(resolve_content_path(&content_dir, "items//foo.toml").is_err());
    assert!(resolve_content_path(&content_dir, "items/foo.toml/").is_err());
    assert!(write_content_sync(&content_dir, ".env", "SECRET=1").is_err());
    assert!(write_content_sync(&content_dir, "items/.hidden.toml", "id = \"x\"").is_err());
    assert!(write_content_sync(&content_dir, "items/readme.md", "hello").is_err());
    assert!(write_content_sync(&content_dir, "Races/elf.toml", "id = \"elf\"").is_err());
    let _ = fs::remove_dir_all(&content_dir);
}
