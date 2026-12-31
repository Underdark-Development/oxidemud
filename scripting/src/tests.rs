use crate::context::push_script_context;
use crate::engine::{ScriptEngine, construct_test_script, parse_test_blocks, strip_tests};
use oxide_core::{Room, World};
use rhai::Scope;
use std::collections::HashMap;

#[test]
fn test_eval_arithmetic() {
    let engine = ScriptEngine::new("src");
    engine.eval("let x = 1 + 2;").unwrap();
}

#[test]
fn test_eval_string() {
    let engine = ScriptEngine::new("src");
    engine.eval(r#"let msg = "hello";"#).unwrap();
}

#[test]
fn test_eval_syntax_error() {
    let engine = ScriptEngine::new("src");
    let result = engine.eval("let x = ;");
    assert!(result.is_err());
}

#[test]
fn test_eval_undefined_var() {
    let engine = ScriptEngine::new("src");
    let result = engine.eval("let y = undefined_var;");
    assert!(result.is_err());
}

#[test]
fn test_engine_accessors() {
    let engine = ScriptEngine::new("src");
    assert!(engine.engine().compile("let a = 1;").is_ok());
}

#[test]
fn test_parse_test_blocks() {
    let script = r#"
let a = 1;
//#test my test 1
assert(a == 1);
//#end
//#test
assert(a == 2);
//#end
"#;
    let blocks = parse_test_blocks(script);
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].name, "my test 1");
    assert_eq!(blocks[0].start_line, 2);
    assert_eq!(blocks[0].end_line, 4);

    assert_eq!(blocks[1].name, "Test at line 6");
    assert_eq!(blocks[1].start_line, 5);
    assert_eq!(blocks[1].end_line, 7);
}

#[test]
fn test_construct_test_script() {
    let script = "let a = 1;\n//#test t1\nassert(a == 1);\n//#end\nlet b = 2;\n//#test t2\nassert(b == 2);\n//#end";
    let blocks = parse_test_blocks(script);
    assert_eq!(blocks.len(), 2);

    let s1 = construct_test_script(script, &blocks, 0);
    let s1_lines: Vec<&str> = s1.split('\n').collect();
    assert_eq!(s1_lines.len(), 8);
    assert_eq!(s1_lines[0], "let a = 1;");
    assert_eq!(s1_lines[1], ""); // marker
    assert_eq!(s1_lines[2], "assert(a == 1);"); // target content
    assert_eq!(s1_lines[3], ""); // marker
    assert_eq!(s1_lines[4], "let b = 2;");
    assert_eq!(s1_lines[5], ""); // other block cleared
    assert_eq!(s1_lines[6], ""); // other block cleared
    assert_eq!(s1_lines[7], ""); // other block cleared

    let s2 = construct_test_script(script, &blocks, 1);
    let s2_lines: Vec<&str> = s2.split('\n').collect();
    assert_eq!(s2_lines.len(), 8);
    assert_eq!(s2_lines[0], "let a = 1;");
    assert_eq!(s2_lines[1], "");
    assert_eq!(s2_lines[2], "");
    assert_eq!(s2_lines[3], "");
    assert_eq!(s2_lines[4], "let b = 2;");
    assert_eq!(s2_lines[5], "");
    assert_eq!(s2_lines[6], "assert(b == 2);");
    assert_eq!(s2_lines[7], "");
}

#[test]
fn test_strip_tests_behavior() {
    let script = r#"
let a = 1;
//#test
fn test_foo() {
    assert(a == 1);
}
//#end
let b = 2;
"#;
    let stripped = strip_tests(script);
    assert!(!stripped.contains("test_foo"));
    assert!(stripped.contains("let a = 1;"));
    assert!(stripped.contains("let b = 2;"));
    assert_eq!(script.lines().count(), stripped.lines().count());
}

#[test]
fn test_run_tests_with_blocks() {
    let engine = ScriptEngine::new("src");
    let script = r#"
let val = 10;
//#test success block
assert(val == 10);
//#end
//#test fail block
assert(val == 20);
//#end
"#;
    let results = engine.run_tests(script);
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].name, "success block");
    if !results[0].success {
        panic!("Test 0 failed: {:?}", results[0].error);
    }
    assert_eq!(results[1].name, "fail block");
    assert!(!results[1].success);
    assert!(
        results[1]
            .error
            .as_ref()
            .unwrap()
            .contains("Assertion failed")
    );
}

#[test]
fn test_run_tests_fallback_fns() {
    let engine = ScriptEngine::new("src");
    let script = r#"
fn test_success() {
    let x = 1;
}
fn test_fail() {
    throw "assert failure";
}
"#;
    let results = engine.run_tests(script);
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].name, "test_success");
    assert!(results[0].success);
    assert_eq!(results[1].name, "test_fail");
    assert!(!results[1].success);
}

#[test]
fn test_script_say_hook_execution() {
    use oxide_core::{Direction, Exit, Position, RoomExits};
    let engine = ScriptEngine::default();
    let mut world = World::new();

    let room = world.spawn((Room::new("Test Room", "Desc"),));
    let _ = world.insert(room, (Position::new(room),));

    let mut exits = RoomExits(vec![Exit::new(Direction::North, room)]);
    exits.0[0].set_closed(true);
    exits.0[0].set_locked(true);
    let _ = world.insert(room, (exits,));

    let mut scope = Scope::new();
    scope.push("self", room);

    let _guard = push_script_context(room, None, None, &mut world);

    let exits_list = engine
        .engine()
        .eval_with_scope::<rhai::Array>(&mut scope, "room_exits(self)")
        .unwrap();
    assert_eq!(exits_list.len(), 1);
    assert_eq!(exits_list[0].to_string(), "north");

    let is_closed = engine
        .engine()
        .eval_with_scope::<bool>(&mut scope, r#"is_exit_closed(self, "north")"#)
        .unwrap();
    assert!(is_closed);

    engine
        .engine()
        .run_with_scope(
            &mut scope,
            r#"
            set_exit_locked(self, "north", false);
            set_exit_closed(self, "north", false);
        "#,
        )
        .unwrap();

    let is_closed_now = engine
        .engine()
        .eval_with_scope::<bool>(&mut scope, r#"is_exit_closed(self, "north")"#)
        .unwrap();
    assert!(!is_closed_now);
}

#[test]
fn test_say_hook_dynamic_parameters() {
    use oxide_core::ScriptParams;
    let engine = ScriptEngine::new("../content/scripts");
    let mut world = World::new();

    let room_id = world.spawn((
        Room::new("Para Room", "Desc").with_script(Some("rooms/open_sesame.rhai".to_string())),
        {
            let mut p = HashMap::new();
            p.insert("keyword".to_string(), "please open".to_string());
            p.insert("direction".to_string(), "north".to_string());
            ScriptParams(p)
        },
    ));

    let mut exits = oxide_core::RoomExits(vec![oxide_core::Exit::new(
        oxide_core::Direction::North,
        room_id,
    )]);
    exits.0[0].set_closed(true);
    exits.0[0].set_locked(true);
    world.insert(room_id, (exits,)).unwrap();

    let speaker = world.spawn(());

    use oxide_core::ScriptingBridge;
    engine
        .execute_say_hook(room_id, speaker, "please open", &mut world)
        .unwrap();

    let is_closed = world
        .query_one::<&oxide_core::RoomExits>(room_id)
        .unwrap()
        .get()
        .unwrap()
        .0[0]
        .is_closed();
    assert!(!is_closed);
}

#[test]
fn test_reload_script() {
    use oxide_core::ScriptingBridge;
    let temp_dir = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("temp_scripts_test_{}", std::process::id()));
    if temp_dir.exists() {
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
    std::fs::create_dir_all(&temp_dir).unwrap();

    let script_file = temp_dir.join("test_script.rhai");
    std::fs::write(&script_file, b"fn on_trigger() { true }").unwrap();

    let engine = ScriptEngine::new(&temp_dir);

    let _ast = engine.get_ast("test_script.rhai").unwrap();

    std::fs::write(&script_file, b"fn on_trigger() { false }").unwrap();
    engine.reload_script("test_script.rhai").unwrap();

    let mut world = World::new();
    let entity = world.spawn(());
    let res = engine
        .execute_trigger("test_script.rhai", entity, None, None, &mut world)
        .unwrap();
    assert!(!res);

    let _ = std::fs::remove_file(&script_file);
    engine.reload_script("test_script.rhai").unwrap();

    {
        let cache = engine.ast_cache.read().unwrap();
        assert!(!cache.contains_key("test_script.rhai"));
    }
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_quest_chaining_and_rewards_scripting() {
    let _guard = PHASE2_TEMPLATE_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    use oxide_core::templates::{QuestDef, QuestRewards, TemplateRegistry};
    use oxide_core::{Equipment, Experience, Inventory, Level, QuestLog, ScriptingBridge, Wallet};

    let engine = ScriptEngine::default();
    let mut world = World::new();

    let mut templates = TemplateRegistry::new();

    let quest_a = QuestDef {
        id: "quest_a".to_string(),
        name: "Quest A".to_string(),
        description: "First quest".to_string(),
        level_requirement: 0,
        repeatable: false,
        auto_complete: false,
        giver_npc: None,
        turn_in_npc: None,
        prerequisites: Vec::new(),
        objectives: Vec::new(),
        rewards: QuestRewards {
            xp: 100,
            gold: 50,
            items: Vec::new(),
            faction: Vec::new(),
        },
        scripts: None,
        params: HashMap::new(),
    };

    let quest_b = QuestDef {
        id: "quest_b".to_string(),
        name: "Quest B".to_string(),
        description: "Second quest".to_string(),
        level_requirement: 0,
        repeatable: false,
        auto_complete: false,
        giver_npc: None,
        turn_in_npc: None,
        prerequisites: vec!["quest_a".to_string()],
        objectives: Vec::new(),
        rewards: QuestRewards::default(),
        scripts: None,
        params: HashMap::new(),
    };

    templates.quests.insert("quest_a".to_string(), quest_a);
    templates.quests.insert("quest_b".to_string(), quest_b);

    oxide_core::templates::register_global_templates(std::sync::Arc::new(templates));

    let player = world.spawn((
        QuestLog::new(),
        Level(1),
        Experience(0),
        Wallet::new(0, 0, 0, 0),
        Inventory(Vec::new()),
        Equipment::new(),
    ));

    let global_templates = oxide_core::templates::get_global_templates().unwrap();
    oxide_core::accept_quest(&mut world, player, "quest_a", &global_templates).unwrap();
    {
        let mut q_log = world.query_one::<&mut QuestLog>(player).unwrap();
        let log = q_log.get().unwrap();
        log.completed.insert("quest_a".to_string());
    }

    let script = r#"
            assert(rewards.xp == 100);
            assert(rewards.gold == 50);
            accept_quest(player, "quest_b");
        "#;
    let ast = engine.engine().compile(script).unwrap();

    {
        let mut cache = engine.ast_cache.write().unwrap();
        cache.insert("quest_a_complete.rhai".to_string(), ast);
    }

    engine
        .execute_quest_hook("quest_a_complete.rhai", player, "quest_a", &mut world)
        .unwrap();

    let mut q_log = world.query_one::<&QuestLog>(player).unwrap();
    let log = q_log.get().unwrap();
    assert!(log.active.contains_key("quest_b"));
}

#[test]
fn test_parry_active_stance_and_combat_end_deactivation() {
    use oxide_core::{ActiveScriptEffects, CombatState, LearnedSkills, ScriptingBridge};

    let engine = ScriptEngine::new("../content/scripts");
    let mut world = World::new();

    let attacker = world.spawn(());
    let defender = world.spawn((
        LearnedSkills::default(),
        ActiveScriptEffects::default(),
        CombatState::Engaged {
            target: attacker,
            round_started: std::time::Instant::now(),
            stance: None,
        },
    ));

    {
        let mut q = world.query_one::<&mut LearnedSkills>(defender).unwrap();
        let skills = q.get().unwrap();
        skills.set_rank("parry", 100);
    }

    let hit_ctx = engine
        .execute_combat_hit_hook(attacker, defender, false, &mut world)
        .unwrap();
    assert!(!hit_ctx.is_aborted);

    {
        let mut q = world
            .query_one::<&mut ActiveScriptEffects>(defender)
            .unwrap();
        let effects = q.get().unwrap();
        effects.add_or_replace(oxide_core::ActiveScriptEffect {
            id: "parrying".to_string(),
            display_name: "Parrying Stance".to_string(),
            source: "Parry".to_string(),
            description: "Parrying stance".to_string(),
            remaining_secs: 3600,
            expire_message: Some("You stop parrying.".to_string()),
            affects_display: None,
            show_remaining_time: false,
            visible_in_affects: true,
            name_prefix: None,
            name_suffix: None,
            short_desc_override: None,
            visible_on_look: false,
            look_aura: None,
            expire_conditions: vec![oxide_core::EffectExpireCondition::ExitCombat],
            params: HashMap::new(),
        });
    }

    let parried = (0..50).any(|_| {
        engine
            .execute_combat_hit_hook(attacker, defender, false, &mut world)
            .unwrap()
            .is_aborted
    });
    assert!(parried);

    oxide_core::transition_combat_state(&mut world, defender, CombatState::NotInCombat);

    let has_parry_effect = world
        .query_one::<&ActiveScriptEffects>(defender)
        .unwrap()
        .get()
        .unwrap()
        .has("parrying");
    assert!(!has_parry_effect);
}

#[test]
fn test_evaluate_script_predicate_and_combat_damage_hook() {
    use oxide_core::{DamageType, LearnedSkills, Level, ScriptingBridge};

    let engine = ScriptEngine::default();
    let mut world = World::new();

    let player = world.spawn((Level(10), LearnedSkills::default()));
    {
        let mut q = world.query_one::<&mut LearnedSkills>(player).unwrap();
        let ls = q.get().unwrap();
        ls.set_rank("stoneskin", 100);
    }

    let is_level_10 = engine
        .evaluate_script_predicate("get_level(actor) >= 10", player, None, &mut world)
        .unwrap();
    assert!(is_level_10);

    let is_level_20 = engine
        .evaluate_script_predicate("get_level(actor) >= 20", player, None, &mut world)
        .unwrap();
    assert!(!is_level_20);

    let script = r#"
            fn on_combat_damage(dmg, dtype) {
                return dmg / 2;
            }
        "#;
    let ast = engine.engine().compile(script).unwrap();
    {
        let mut cache = engine.ast_cache.write().unwrap();
        cache.insert("skills/stoneskin.rhai".to_string(), ast);
    }

    let attacker = world.spawn(());
    let (final_dmg, _final_type) = engine
        .execute_combat_damage_hook(attacker, player, 40, DamageType::Slash, &mut world)
        .unwrap();
    assert_eq!(final_dmg, 20);
}

#[test]
fn test_all_content_scripts_compile_and_pass_test_functions() {
    let scripts_dir = std::path::Path::new("../content/scripts");
    if !scripts_dir.exists() {
        return;
    }

    let engine = ScriptEngine::new(scripts_dir);

    let mut script_files = Vec::new();
    fn collect_scripts(dir: &std::path::Path, list: &mut Vec<std::path::PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect_scripts(&path, list);
                } else if path.extension().is_some_and(|ext| ext == "rhai") {
                    list.push(path);
                }
            }
        }
    }
    collect_scripts(scripts_dir, &mut script_files);

    assert!(
        !script_files.is_empty(),
        "Expected to find Rhai script files in content/scripts"
    );

    for file_path in script_files {
        let rel_path = file_path
            .strip_prefix(scripts_dir)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");

        let content = std::fs::read_to_string(&file_path)
            .unwrap_or_else(|e| panic!("Failed to read {}: {}", rel_path, e));

        let compile_res = engine.engine().compile(&content);
        assert!(
            compile_res.is_ok(),
            "Script {} failed compilation: {:?}",
            rel_path,
            compile_res.err()
        );

        let test_results = engine.run_tests(&content);
        for res in test_results {
            assert!(
                res.success,
                "Script {} test {} failed: {:?}",
                rel_path, res.name, res.error
            );
        }
    }
}

#[test]
fn test_nested_script_context_preserves_outer_frame() {
    use crate::context::{current_script_context, with_current_world};

    let mut world = World::new();
    let outer_ent = world.spawn((oxide_core::Name::new("Outer"),));
    let inner_ent = world.spawn((oxide_core::Name::new("Inner"),));

    let _outer_guard = push_script_context(outer_ent, Some(outer_ent), None, &mut world);
    assert_eq!(current_script_context().map(|c| c.entity), Some(outer_ent));

    with_current_world(|w| {
        let _inner_guard = push_script_context(inner_ent, Some(inner_ent), None, w);
        assert_eq!(current_script_context().map(|c| c.entity), Some(inner_ent));
        let inner_name = with_current_world(|iw| oxide_core::get_name(iw, inner_ent));
        assert_eq!(inner_name.flatten().map(|n| n.0), Some("Inner".to_string()));
    });

    assert_eq!(current_script_context().map(|c| c.entity), Some(outer_ent));
    let outer_name = with_current_world(|w| oxide_core::get_name(w, outer_ent));
    assert_eq!(outer_name.flatten().map(|n| n.0), Some("Outer".to_string()));
}

#[test]
fn test_runtime_engine_security_and_no_tester_backdoor() {
    use oxide_core::{LearnedSkills, Name};

    let engine = ScriptEngine::new("../content/scripts");

    // Path traversal rejected
    assert!(engine.get_ast("../Cargo.toml").is_err());
    assert!(engine.get_ast("/etc/passwd").is_err());

    // Test helpers are not exposed in production ScriptEngine::new
    assert!(engine.eval("spawn_test_room(\"hack\");").is_err());
    assert!(engine.eval("set_self(1);").is_err());
    assert!(engine.eval("simulate_skill_use();").is_err());

    // Inverted rand bounds do not panic
    let mut world = World::new();
    let tester = world.spawn((Name::new("Tester"), LearnedSkills::new()));
    let _guard = push_script_context(tester, Some(tester), None, &mut world);
    let r = engine
        .engine()
        .eval::<i64>("rand(10, 5)")
        .expect("inverted rand bounds should not panic");
    assert!((5..=10).contains(&r));

    // Character named "Tester" does NOT get rank 100 in runtime engine
    let rank = engine
        .engine()
        .eval::<i64>(r#"get_skill_rank(actor, "tactics")"#)
        .unwrap();
    assert_eq!(rank, 0);
}

#[test]
fn test_script_damage_kill_triggers_award_xp_callback() {
    use oxide_core::{Health, Name, Npc, Player, Position, World};
    use std::sync::atomic::{AtomicUsize, Ordering};

    static HITS: AtomicUsize = AtomicUsize::new(0);
    crate::register_award_xp_callback(|_w, _ent| {
        HITS.fetch_add(1, Ordering::SeqCst);
        vec!["You gain a level!".to_string()]
    });

    let mut world = World::new();
    let room = world.spawn(());
    let caster = world.spawn((
        Position::new(room),
        Name::new("Caster"),
        Player::new(1),
        oxide_core::Experience(0),
        oxide_core::Level(1),
    ));
    let victim = world.spawn((
        Position::new(room),
        Name::new("Goblin"),
        Npc::new("goblin"),
        Health { current: 5, max: 5 },
        oxide_core::Level(1),
    ));

    let engine = ScriptEngine::new("../content/scripts");
    let _guard = push_script_context(caster, Some(caster), Some(victim), &mut world);
    let mut scope = rhai::Scope::new();
    scope.push("target", victim);
    let dmg = engine
        .engine()
        .eval_with_scope::<i64>(&mut scope, r#"damage(target, 20, "magic")"#)
        .unwrap();
    assert!(dmg >= 5);
    assert!(HITS.load(Ordering::SeqCst) >= 1);
}

#[test]
fn test_same_frame_reentrancy_returns_none_and_panic_restores_world() {
    use crate::context::with_current_world;
    use oxide_core::Name;

    let mut world = World::new();
    let ent = world.spawn((Name::new("Survivor"),));

    {
        let _guard = push_script_context(ent, Some(ent), None, &mut world);
        let reentrant = with_current_world(|_w| with_current_world(|_inner| 42_i32));
        assert_eq!(reentrant, Some(None));
        assert_eq!(
            with_current_world(|w| oxide_core::get_name(w, ent).map(|n| n.0)),
            Some(Some("Survivor".to_string()))
        );
    }
    assert_eq!(
        oxide_core::get_name(&world, ent).map(|n| n.0),
        Some("Survivor".to_string())
    );

    let unwind_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = push_script_context(ent, Some(ent), None, &mut world);
        let _ = with_current_world(|_w| -> () {
            panic!("boom inside script world closure");
        });
    }));
    assert!(unwind_res.is_err());
    assert_eq!(
        oxide_core::get_name(&world, ent).map(|n| n.0),
        Some("Survivor".to_string())
    );
}

#[test]
fn test_rhai_sandbox_caps_array_and_map_sizes() {
    let engine = ScriptEngine::new("../content/scripts");
    assert_eq!(engine.engine().max_array_size(), 1_024);
    assert_eq!(engine.engine().max_map_size(), 512);
    let arr_res = engine.eval("let a = [0]; for i in 0..20 { a += a; }");
    assert!(arr_res.is_err(), "unbounded array growth should be capped");
    match engine
        .engine()
        .eval::<i64>("let m = #{}; for i in 0..600 { m[\"k\" + i] = i; } m.len()")
    {
        Err(_) => {}
        Ok(len) => assert!(
            len <= 512,
            "unbounded map growth should be capped, got {len}"
        ),
    }
}

#[test]
fn test_hostile_targets_in_room_filters_players_friendlies_and_wizin() {
    use oxide_core::{Health, Name, Npc, Player, Position};
    let mut world = World::new();
    let room = world.spawn(());
    let caster = world.spawn((
        Position::new(room),
        Name::new("Caster"),
        Player::new(1),
        Health::new(50),
    ));
    let goblin = world.spawn((
        Position::new(room),
        Name::new("Goblin"),
        Npc::new("goblin"),
        Health::new(20),
    ));
    let _other_player = world.spawn((
        Position::new(room),
        Name::new("Ally"),
        Player::new(2),
        Health::new(50),
    ));
    let _friendly = world.spawn((
        Position::new(room),
        Name::new("Villager"),
        Npc::new("villager"),
        oxide_core::Friendly,
        Health::new(50),
    ));
    let _staff = world.spawn((
        Position::new(room),
        Name::new("Admin"),
        Player::new(3),
        oxide_core::Immortal,
        oxide_core::Wizin(4),
        Health::new(50),
    ));

    let engine = ScriptEngine::new("../content/scripts");
    let _guard = push_script_context(caster, Some(caster), None, &mut world);
    let targets = engine
        .engine()
        .eval::<rhai::Array>("hostile_targets_in_room()")
        .expect("hostile_targets_in_room should succeed");
    assert_eq!(targets.len(), 1);
    let hit = targets[0].clone().cast::<oxide_core::Entity>();
    assert_eq!(hit, goblin);
}

#[test]
fn test_sandbox_blocks_eval_and_import() {
    let engine = ScriptEngine::new("../content/scripts");
    assert!(engine.eval(r#"eval("1 + 1")"#).is_err());
    assert!(engine.eval(r#"import "/etc/passwd" as p;"#).is_err());
}

#[test]
fn test_sandbox_clamps_cooldown_hp_and_protects_entities() {
    use oxide_core::{Health, Name, Player, Position, Room};
    let mut world = World::new();
    let room = world.spawn((
        Room {
            name: "Room".into(),
            description: String::new(),
            script: None,
            sector: None,
        },
        Name::new("Room"),
    ));
    let void_room = world.spawn((
        Room {
            name: "Void".into(),
            description: String::new(),
            script: None,
            sector: None,
        },
        oxide_core::VoidRoom,
        Name::new("Void"),
    ));
    let player = world.spawn((
        Position::new(room),
        Name::new("Alice"),
        Player::new(1),
        Health::new(50),
    ));

    let engine = ScriptEngine::new("../content/scripts");
    {
        let _guard = push_script_context(player, Some(player), Some(player), &mut world);
        engine
            .engine()
            .run(
                r#"
                set_cooldown(actor, "bash", -999);
                set_hp(actor, 9999);
                despawn(actor);
                despawn(room);
                "#,
            )
            .expect("sandbox clamped calls should run");
        // Verify VoidRoom move refusal
        let mut scope = rhai::Scope::new();
        scope.push("dest", void_room);
        engine
            .engine()
            .run_with_scope(&mut scope, "move_entity(actor, dest);")
            .expect("move_entity refusal should not panic");
    }

    assert!(world.contains(player), "player must not be despawned");
    assert!(world.contains(room), "room must not be despawned");
    assert_eq!(
        world
            .query_one::<&Health>(player)
            .unwrap()
            .get()
            .unwrap()
            .current,
        50,
        "set_hp must clamp to max"
    );
    assert_eq!(
        world
            .query_one::<&Position>(player)
            .unwrap()
            .get()
            .unwrap()
            .room,
        room,
        "move_entity must refuse VoidRoom"
    );
    let on_cd = world
        .query_one::<&oxide_core::SkillCooldowns>(player)
        .unwrap()
        .get()
        .unwrap()
        .is_on_cooldown("bash");
    assert!(!on_cd, "negative cooldown must clamp to 0, not wrap");
}

#[test]
fn test_room_pulse_hook_execution_and_params() {
    use oxide_core::{Direction, Exit, RoomExits, ScriptParams, ScriptingBridge};

    let temp_dir = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("temp_room_pulse_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let script_path = temp_dir.join("ambiance.rhai");
    std::fs::write(
        &script_path,
        r#"
fn on_room_pulse() {
    set_exit_closed(room, exit_dir, false);
    echo("Breeze: " + flavor);
}
"#,
    )
    .unwrap();

    let engine = ScriptEngine::new(&temp_dir);
    let mut world = World::new();
    let mut params = HashMap::new();
    params.insert("flavor".to_string(), "incense".to_string());
    params.insert("exit_dir".to_string(), "north".to_string());
    let room = world.spawn((
        Room::new("Sanctum", "Quiet").with_script(Some("ambiance.rhai".to_string())),
        ScriptParams(params),
    ));
    let mut exits = RoomExits(vec![Exit::new(Direction::North, room)]);
    exits.0[0].set_closed(true);
    world.insert(room, (exits,)).unwrap();

    let res = engine.execute_room_pulse("ambiance.rhai", room, &mut world);
    assert!(res.is_ok(), "execute_room_pulse failed: {res:?}");
    let is_closed = world
        .query_one::<&RoomExits>(room)
        .unwrap()
        .get()
        .unwrap()
        .0[0]
        .is_closed();
    assert!(
        !is_closed,
        "room pulse must receive `room` and `ScriptParams`"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_room_pulse_ignores_missing_entrypoint_on_say_only_script() {
    use oxide_core::ScriptingBridge;

    let engine = ScriptEngine::new("../content/scripts");
    let mut world = World::new();
    let room =
        world
            .spawn((Room::new("Door Room", "Desc")
                .with_script(Some("rooms/open_sesame.rhai".to_string())),));

    assert!(
        engine
            .execute_room_pulse("rooms/open_sesame.rhai", room, &mut world)
            .is_ok()
    );
}

#[test]
fn test_say_hook_ignores_missing_entrypoint_on_pulse_only_script() {
    use oxide_core::ScriptingBridge;

    let temp_dir = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("temp_say_skip_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    std::fs::write(temp_dir.join("pulse_only.rhai"), "fn on_room_pulse() {}").unwrap();

    let engine = ScriptEngine::new(&temp_dir);
    let mut world = World::new();
    let room =
        world.spawn((Room::new("Quiet", "Desc").with_script(Some("pulse_only.rhai".to_string())),));
    let speaker = world.spawn(());

    assert!(
        engine
            .execute_say_hook(room, speaker, "hello", &mut world)
            .is_ok()
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_room_pulse_reports_missing_inner_function_error() {
    use oxide_core::ScriptingBridge;

    let temp_dir = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("temp_pulse_err_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    std::fs::write(
        temp_dir.join("broken_pulse.rhai"),
        "fn on_room_pulse() { nonexistent_helper(); }",
    )
    .unwrap();

    let engine = ScriptEngine::new(&temp_dir);
    let mut world = World::new();
    let room = world
        .spawn((Room::new("Broken", "Desc").with_script(Some("broken_pulse.rhai".to_string())),));

    assert!(
        engine
            .execute_room_pulse("broken_pulse.rhai", room, &mut world)
            .is_err()
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_simulate_room_pulse_in_script_test() {
    let script = r#"
fn on_room_pulse() {
    echo("A soft chime drifts across the courtyard.");
}

fn test_ambiance() {
    simulate_room_pulse();
    assert(get_last_message().contains("soft chime"));
}
"#;

    let engine = ScriptEngine::new("src");
    let results = engine.run_tests(script);
    assert_eq!(results.len(), 1);
    assert!(
        results[0].success,
        "{}",
        results[0].error.clone().unwrap_or_default()
    );
}

static PHASE2_TEMPLATE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn test_phase2_generic_hooks_combat_round_regen_haggle() {
    use oxide_core::{LearnedSkills, ScriptingBridge, SkillDef, SkillType};
    use std::sync::Arc;

    let _guard = PHASE2_TEMPLATE_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    let temp_dir = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("temp_phase2_hooks_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    std::fs::create_dir_all(temp_dir.join("skills")).unwrap();
    std::fs::write(
        temp_dir.join("skills/phase2_test_skill.rhai"),
        r#"
fn on_combat_round(attacker, target) {
    2
}

fn on_regen_tick(entity, hp, mana, stamina) {
    #{ hp: hp + 5, mana: mana + 3, stamina: stamina + 2 }
}

fn on_haggle(buyer, shopkeeper, price, is_buying) {
    if is_buying {
        price - 10
    } else {
        price + 10
    }
}
"#,
    )
    .unwrap();

    let prev_templates = oxide_core::templates::get_global_templates();
    let mut templates = prev_templates
        .as_ref()
        .map(|t| (**t).clone())
        .unwrap_or_default();
    let mut skill_def = SkillDef::new(
        "phase2_test_skill",
        "Phase 2 Test Skill",
        "Generic hook test skill",
        SkillType::Combat,
    );
    skill_def.script = Some("skills/phase2_test_skill.rhai".to_string());
    templates.skills.insert(skill_def.id.clone(), skill_def);
    oxide_core::templates::register_global_templates(Arc::new(templates));

    let engine = ScriptEngine::new(&temp_dir);
    let mut world = World::new();
    let mut learned = LearnedSkills::new();
    learned.set_rank("phase2_test_skill", 50);
    let actor = world.spawn((learned,));
    let target = world.spawn(());

    let bonus_swings = engine
        .execute_combat_round_hook(actor, target, &mut world)
        .unwrap();
    assert_eq!(bonus_swings, 2);

    let (hp, mana, stamina) = engine
        .execute_regen_tick_hook(actor, 10, 8, 6, &mut world)
        .unwrap();
    assert_eq!((hp, mana, stamina), (15, 11, 8));

    let buy_price = engine
        .execute_haggle_hook(actor, target, 100, true, &mut world)
        .unwrap();
    assert_eq!(buy_price, 90);

    let sell_price = engine
        .execute_haggle_hook(actor, target, 100, false, &mut world)
        .unwrap();
    assert_eq!(sell_price, 110);

    if let Some(prev) = prev_templates {
        oxide_core::templates::register_global_templates(prev);
    }
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_phase2_generic_ecs_primitives() {
    use oxide_core::dice::DiceRoll;
    use oxide_core::templates::ItemTemplate;
    use oxide_core::{
        CombatState, DamageType, Equipment, EquipmentSlot, Experience, Health, Inventory, Item,
        Level, PendingCast, Player, PlayerState, Position, RestState, ScriptingBridge, Weapon,
        WeaponHands, WeaponRange,
    };
    use std::sync::Arc;

    let _guard = PHASE2_TEMPLATE_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    let temp_dir = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("temp_phase2_prims_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    std::fs::write(
        temp_dir.join("phase2_prims.rhai"),
        r#"
fn on_trigger() {
    assert(is_in_combat(actor));
    assert(get_combat_target(actor) == target);
    assert(redirect_combat_target(actor, self));
    assert(get_combat_target(actor) == self);

    assert(interrupt_cast(target));

    let wep = get_equipped_in_slot(actor, "weapon");
    assert(wep != ());
    assert(get_item_template_id(wep) == "phase2_test_blade");
    assert(get_weapon_damage_type(wep) == "slash");
    let tags = get_item_tags(wep);
    assert(tags.contains("weapon"));
    assert(tags.contains("sword"));
    assert(tags.contains("keen"));
    assert(item_has_tag(wep, "silver"));
    assert(!item_has_tag(wep, "blunt"));

    let dropped = unequip_slot(actor, "weapon");
    assert(dropped == wep);
    assert(get_equipped_in_slot(actor, "weapon") == ());

    assert(is_player_ghost(target));
    assert(revive_ghost(target, self, 0.5, 0.5));
    assert(!is_player_ghost(target));

    true
}
"#,
    )
    .unwrap();

    let prev_templates = oxide_core::templates::get_global_templates();
    let mut templates = prev_templates
        .as_ref()
        .map(|t| (**t).clone())
        .unwrap_or_default();
    let mut item_tmpl = ItemTemplate {
        id: "phase2_test_blade".to_string(),
        name: "Test Blade".to_string(),
        description: "A keen silver sword.".to_string(),
        item_type: "weapon".to_string(),
        subtype: "sword".to_string(),
        ..Default::default()
    };
    item_tmpl
        .params
        .insert("tags".to_string(), "keen, silver".to_string());
    templates.items.insert(item_tmpl.id.clone(), item_tmpl);
    oxide_core::templates::register_global_templates(Arc::new(templates));

    let engine = ScriptEngine::new(&temp_dir);
    let mut world = World::new();

    let room = world.spawn((Room::new("Arena", "A testing arena."),));
    let sword = world.spawn((
        Item::new("phase2_test_blade"),
        Weapon {
            damage_dice: DiceRoll::new(1, 6, 0),
            damage_type: DamageType::Slash,
            speed: 1.0,
            range: WeaponRange::Melee,
            hands: WeaponHands::OneHand,
        },
    ));
    let mut eq = Equipment::new();
    eq.equip(EquipmentSlot::Weapon, sword);

    let ghost = world.spawn((
        Player::new(1),
        PlayerState::Dead,
        Health {
            current: 1,
            max: 100,
        },
        Level(1),
        Experience(0),
        Position { room },
        PendingCast {
            skill_id: "fireball".to_string(),
            target: None,
            args: String::new(),
            is_dynamic_spell: false,
        },
    ));
    let actor = world.spawn((
        eq,
        Inventory(Vec::new()),
        Position { room },
        CombatState::Engaged {
            target: ghost,
            round_started: std::time::Instant::now(),
            stance: None,
        },
    ));

    let ok = engine
        .execute_trigger(
            "phase2_prims.rhai",
            room,
            Some(actor),
            Some(ghost),
            &mut world,
        )
        .unwrap();
    assert!(ok);

    let mut q_inv = world.query_one::<&Inventory>(actor).unwrap();
    assert!(q_inv.get().unwrap().0.contains(&sword));
    drop(q_inv);

    let mut q_state = world.query_one::<&PlayerState>(ghost).unwrap();
    assert!(matches!(
        q_state.get().unwrap(),
        PlayerState::Resting(RestState::Standing)
    ));
    drop(q_state);

    // Verify `interrupt_cast` transitions Casting -> Standing (not stuck in Casting)
    // and `revive_ghost` rejects `no_resurrect = true` for mortal actors via check_targetable.
    let mut blocked_player = Player::new(2);
    blocked_player.no_resurrect = true;
    let blocked_ghost = world.spawn((
        blocked_player,
        PlayerState::Dead,
        Health {
            current: 1,
            max: 100,
        },
        Level(1),
        Experience(0),
        Position { room },
    ));
    let casting_npc = world.spawn((
        Position { room },
        PlayerState::Casting { remaining_ms: 2000 },
        PendingCast {
            skill_id: "fireball".to_string(),
            target: Some(actor),
            args: String::new(),
            is_dynamic_spell: false,
        },
    ));
    std::fs::write(
        temp_dir.join("phase1_interrupt_and_no_rez.rhai"),
        r#"
fn on_trigger() {
    assert(interrupt_cast(target));
    true
}
"#,
    )
    .unwrap();
    assert!(
        engine
            .execute_trigger(
                "phase1_interrupt_and_no_rez.rhai",
                room,
                Some(actor),
                Some(casting_npc),
                &mut world,
            )
            .unwrap()
    );
    assert!(matches!(
        world
            .query_one::<&PlayerState>(casting_npc)
            .unwrap()
            .get()
            .unwrap(),
        PlayerState::Resting(RestState::Standing)
    ));
    assert!(
        world
            .query_one::<&PendingCast>(casting_npc)
            .unwrap()
            .get()
            .is_none()
    );

    std::fs::write(
        temp_dir.join("phase1_revive_blocked.rhai"),
        r#"
fn on_trigger() {
    assert(is_player_ghost(target));
    assert(!revive_ghost(target, self, 0.5, 0.5));
    assert(is_player_ghost(target));
    true
}
"#,
    )
    .unwrap();
    assert!(
        engine
            .execute_trigger(
                "phase1_revive_blocked.rhai",
                room,
                Some(actor),
                Some(blocked_ghost),
                &mut world,
            )
            .unwrap()
    );

    if let Some(prev) = prev_templates {
        oxide_core::templates::register_global_templates(prev);
    }
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_execute_mob_ai_unit_string_and_missing_entrypoint() {
    use oxide_core::ScriptingBridge;
    let scripts_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("content/scripts");
    let engine = ScriptEngine::new(&scripts_dir);

    let mut world = World::new();
    let room = world.spawn((oxide_core::Room::new("Cave", "A dark cave."),));
    let mob = world.spawn((
        oxide_core::Name::new("Goblin"),
        oxide_core::Position::new(room),
        oxide_core::Health {
            current: 100,
            max: 100,
        },
        oxide_core::Npc::new("goblin"),
    ));

    // Healthy goblin returns `()` -> Ok(None), allowing default AI to run.
    let res = engine.execute_mob_ai("mobs/goblin.rhai", mob, &mut world);
    assert_eq!(res, Ok(None));

    // Wounded goblin returns "wander" -> Ok(Some("wander")), suppressing default AI.
    if let Ok(mut q) = world.query_one::<&mut oxide_core::Health>(mob)
        && let Some(hp) = q.get()
    {
        hp.current = 10;
    }
    let res = engine.execute_mob_ai("mobs/goblin.rhai", mob, &mut world);
    assert_eq!(res, Ok(Some("wander".to_string())));

    // Script without `on_ai_pulse` returns Ok(None) rather than erroring.
    let temp_dir =
        std::env::temp_dir().join(format!("oxide_ai_pulse_missing_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    std::fs::write(temp_dir.join("no_pulse.rhai"), "fn on_say() {}\n").unwrap();
    let temp_engine = ScriptEngine::new(&temp_dir);
    assert_eq!(
        temp_engine.execute_mob_ai("no_pulse.rhai", mob, &mut world),
        Ok(None)
    );
    let _ = std::fs::remove_dir_all(&temp_dir);
}
