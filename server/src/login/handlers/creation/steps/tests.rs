use super::super::helpers::*;
use super::*;
use crate::login::LoginFlow;
use crate::login::state::{CharacterCreateSubstate, CharacterSelectSubstate, LoginState};
use oxide_core::templates::{
    ClassAttributeMods, ClassTemplate, DeityPolicy, DeityTemplate, TemplateRegistry, WalletAmount,
};
use oxide_core::{DbId, Inventory, Position, RecallRoom, World};
use std::collections::HashMap;
use tokio::sync::Mutex;

#[test]
fn test_deity_filtering() {
    let mut registry = TemplateRegistry::new();

    let warrior = ClassTemplate {
        id: "warrior".to_string(),
        name: "Warrior".to_string(),
        description: "A warrior".to_string(),
        hit_die: 10,
        attribute_mods: ClassAttributeMods::default(),
        bab: "full".to_string(),
        fort_save: "good".to_string(),
        ref_save: "poor".to_string(),
        will_save: "poor".to_string(),
        allowed_races: vec![],
        allowed_alignments: vec![],
        auto_skills: vec![],
        skill_pool: vec![],
        starting_skill_slots: 3,
        starting_items: vec![],
        starting_gold: WalletAmount::default(),
        deity_policy: DeityPolicy::Any,
        params: HashMap::new(),
        prestige: false,
        prestige_gate: None,
        base_groups: vec![],
        default_groups: vec![],
        allowed_groups: vec![],
        default_skills: vec![],
        creation_points: 40,
        hp_gain_min: None,
        hp_gain_max: None,
        mana_gain_min: None,
        mana_gain_max: None,
        stamina_gain_min: None,
        stamina_gain_max: None,
        starting_hp: None,
        starting_mana: None,
        starting_stamina: None,
    };
    registry.classes.insert(warrior.id.clone(), warrior);

    let astra = DeityTemplate {
        id: "astra".to_string(),
        name: "Astra".to_string(),
        description: "Good deity".to_string(),
        alignment: Some("neutral_good".to_string()),
        symbol: "Stars".to_string(),
        favored_weapon: None,
        tenets: vec![],
        domains: vec![],
        allowed_races: vec![],
        allowed_classes: vec![],
        allowed_alignments: vec![
            "lawful_good".to_string(),
            "neutral_good".to_string(),
            "chaotic_good".to_string(),
            "lawful_neutral".to_string(),
            "true_neutral".to_string(),
            "chaotic_neutral".to_string(),
        ],
        prayer_effect: None,
        params: HashMap::new(),
    };
    registry.deities.insert(astra.id.clone(), astra);

    let kronos = DeityTemplate {
        id: "kronos".to_string(),
        name: "Kronos".to_string(),
        description: "Neutral deity".to_string(),
        alignment: Some("true_neutral".to_string()),
        symbol: "Hourglass".to_string(),
        favored_weapon: None,
        tenets: vec![],
        domains: vec![],
        allowed_races: vec![],
        allowed_classes: vec![],
        allowed_alignments: vec![
            "lawful_good".to_string(),
            "neutral_good".to_string(),
            "chaotic_good".to_string(),
            "lawful_neutral".to_string(),
            "true_neutral".to_string(),
            "chaotic_neutral".to_string(),
            "lawful_evil".to_string(),
            "neutral_evil".to_string(),
            "chaotic_evil".to_string(),
        ],
        prayer_effect: None,
        params: HashMap::new(),
    };
    registry.deities.insert(kronos.id.clone(), kronos);

    let vulgath = DeityTemplate {
        id: "vulgath".to_string(),
        name: "Vulgath".to_string(),
        description: "Evil deity".to_string(),
        alignment: Some("neutral_evil".to_string()),
        symbol: "Skull".to_string(),
        favored_weapon: None,
        tenets: vec![],
        domains: vec![],
        allowed_races: vec![],
        allowed_classes: vec![],
        allowed_alignments: vec![
            "lawful_neutral".to_string(),
            "true_neutral".to_string(),
            "chaotic_neutral".to_string(),
            "lawful_evil".to_string(),
            "neutral_evil".to_string(),
            "chaotic_evil".to_string(),
        ],
        prayer_effect: None,
        params: HashMap::new(),
    };
    registry.deities.insert(vulgath.id.clone(), vulgath);

    let karrgath = DeityTemplate {
        id: "karrgath".to_string(),
        name: "Karrgath".to_string(),
        description: "Orc war deity".to_string(),
        alignment: Some("chaotic_neutral".to_string()),
        symbol: "Axe".to_string(),
        favored_weapon: None,
        tenets: vec![],
        domains: vec![],
        allowed_races: vec!["orc".to_string()],
        allowed_classes: vec![],
        allowed_alignments: vec![
            "lawful_good".to_string(),
            "neutral_good".to_string(),
            "chaotic_good".to_string(),
            "lawful_neutral".to_string(),
            "true_neutral".to_string(),
            "chaotic_neutral".to_string(),
            "lawful_evil".to_string(),
            "neutral_evil".to_string(),
            "chaotic_evil".to_string(),
        ],
        prayer_effect: None,
        params: HashMap::new(),
    };
    registry.deities.insert(karrgath.id.clone(), karrgath);

    let mut flow = LoginFlow::new();
    flow.create_buffer.race = Some("human".to_string());
    flow.create_buffer.class = Some("warrior".to_string());
    flow.create_buffer.alignment = Some("lawful_good".to_string());
    let allowed = get_allowed_deities(&flow, Some(&registry));
    assert_eq!(allowed, vec!["astra".to_string(), "kronos".to_string()]);

    let mut flow = LoginFlow::new();
    flow.create_buffer.race = Some("human".to_string());
    flow.create_buffer.class = Some("warrior".to_string());
    flow.create_buffer.alignment = Some("true_neutral".to_string());
    let allowed = get_allowed_deities(&flow, Some(&registry));
    assert_eq!(
        allowed,
        vec![
            "astra".to_string(),
            "kronos".to_string(),
            "vulgath".to_string()
        ]
    );

    let mut flow = LoginFlow::new();
    flow.create_buffer.race = Some("human".to_string());
    flow.create_buffer.class = Some("warrior".to_string());
    flow.create_buffer.alignment = Some("chaotic_evil".to_string());
    let allowed = get_allowed_deities(&flow, Some(&registry));
    assert_eq!(allowed, vec!["kronos".to_string(), "vulgath".to_string()]);

    let mut flow = LoginFlow::new();
    flow.create_buffer.race = Some("orc".to_string());
    flow.create_buffer.class = Some("warrior".to_string());
    flow.create_buffer.alignment = Some("chaotic_evil".to_string());
    let allowed = get_allowed_deities(&flow, Some(&registry));
    assert_eq!(
        allowed,
        vec![
            "karrgath".to_string(),
            "kronos".to_string(),
            "vulgath".to_string()
        ]
    );
}

#[tokio::test]
async fn test_spawn_key_healing() {
    let _lock_guard = crate::server::TEMPLATE_TEST_LOCK.lock().await;
    use oxide_core::templates::{AreaTemplate, SpawnEntry};
    use std::collections::HashMap;

    let mut registry = TemplateRegistry::new();

    let warrior = ClassTemplate {
        id: "warrior".to_string(),
        name: "Warrior".to_string(),
        description: "A warrior".to_string(),
        hit_die: 10,
        attribute_mods: ClassAttributeMods::default(),
        bab: "full".to_string(),
        fort_save: "good".to_string(),
        ref_save: "poor".to_string(),
        will_save: "poor".to_string(),
        allowed_races: vec![],
        allowed_alignments: vec![],
        auto_skills: vec![],
        skill_pool: vec![],
        starting_skill_slots: 3,
        starting_items: vec![],
        starting_gold: WalletAmount::default(),
        deity_policy: DeityPolicy::Any,
        params: HashMap::new(),
        prestige: false,
        prestige_gate: None,
        base_groups: vec![],
        default_groups: vec![],
        allowed_groups: vec![],
        default_skills: vec![],
        creation_points: 40,
        hp_gain_min: None,
        hp_gain_max: None,
        mana_gain_min: None,
        mana_gain_max: None,
        stamina_gain_min: None,
        stamina_gain_max: None,
        starting_hp: None,
        starting_mana: None,
        starting_stamina: None,
    };
    registry.classes.insert("warrior".to_string(), warrior);

    let area = AreaTemplate {
        id: "starting_vale".to_string(),
        name: "Starting Vale".to_string(),
        description: "A start area".to_string(),
        level_range: None,
        flags: vec![],
        weather_zone: None,
        no_weather: false,
        weather_matrix: HashMap::new(),
        reset_interval: None,
        credits: None,
        spawns: vec![SpawnEntry {
            room: "town_square".to_string(),
            label: "Town Square".to_string(),
            description: "The main town square".to_string(),
            allowed_races: vec![],
            allowed_classes: vec![],
            allowed_alignments: vec![],
        }],
        rooms: HashMap::new(),
    };
    registry.areas.insert("starting_vale".to_string(), area);

    crate::server::init_templates_for_test(registry);

    let db = Mutex::new(oxide_data::Database::open_in_memory().unwrap());
    let account_id = {
        let db_guard = db.lock().await;
        oxide_data::create_account(db_guard.conn(), "testuser", "hash").unwrap()
    };

    let mut world = World::new();
    world.spawn((
        oxide_core::Name::new("Town Square"),
        oxide_core::RoomKey("starting_vale:town_square".to_string()),
    ));

    let _char_id = {
        let db_guard = db.lock().await;
        let entity_id = oxide_data::insert_entity(db_guard.conn(), "player").unwrap();
        oxide_data::create_character(
            db_guard.conn(),
            &oxide_data::CreateCharacterParams {
                account_id,
                name: "TestChar".into(),
                race: "human".into(),
                class: "warrior".into(),
                entity_id,
                spawn_key: Some("starting_vale:town_square".into()),
                current_room_key: Some("starting_vale:town_square".into()),
            },
        )
        .unwrap()
    };

    let char_row = {
        let db_guard = db.lock().await;
        oxide_data::get_characters_by_account(db_guard.conn(), account_id)
            .unwrap()
            .remove(0)
    };

    let mut flow = LoginFlow::new();
    let _lines = load_character(&mut flow, &mut world, &char_row, &db).await;

    let player_entity = flow.entity.unwrap();
    let recall_comp = world
        .query_one::<&RecallRoom>(player_entity)
        .unwrap()
        .get()
        .map(|r| r.0)
        .unwrap();
    assert_eq!(
        world
            .query_one::<&oxide_core::RoomKey>(recall_comp)
            .unwrap()
            .get()
            .map(|k| &k.0),
        Some(&"starting_vale:town_square".to_string())
    );

    let healed_char_row = {
        let db_guard = db.lock().await;
        oxide_data::get_characters_by_account(db_guard.conn(), account_id)
            .unwrap()
            .remove(0)
    };
    assert_eq!(
        healed_char_row.spawn_key,
        Some("starting_vale:town_square".to_string())
    );
}

#[tokio::test]
async fn test_load_character_falls_back_to_void_with_no_spawns() {
    let _lock_guard = crate::server::TEMPLATE_TEST_LOCK.lock().await;
    crate::server::init_templates_for_test(TemplateRegistry::new());

    let db = Mutex::new(oxide_data::Database::open_in_memory().unwrap());
    let account_id = {
        let db_guard = db.lock().await;
        oxide_data::create_account(db_guard.conn(), "testuser", "hash").unwrap()
    };

    // World with only the Void — no content rooms at all.
    let mut world = World::new();
    let void = oxide_core::ensure_void_room(&mut world);

    let _char_id = {
        let db_guard = db.lock().await;
        let entity_id = oxide_data::insert_entity(db_guard.conn(), "player").unwrap();
        oxide_data::create_character(
            db_guard.conn(),
            &oxide_data::CreateCharacterParams {
                account_id,
                name: "VoidSpawn".into(),
                race: "human".into(),
                class: "warrior".into(),
                entity_id,
                spawn_key: Some("starting_vale:town_square".into()),
                current_room_key: Some("starting_vale:town_square".into()),
            },
        )
        .unwrap()
    };

    let char_row = {
        let db_guard = db.lock().await;
        oxide_data::get_characters_by_account(db_guard.conn(), account_id)
            .unwrap()
            .remove(0)
    };

    let mut flow = LoginFlow::new();
    let _lines = load_character(&mut flow, &mut world, &char_row, &db).await;

    let player_entity = flow.entity.unwrap();
    let pos = world
        .query_one::<&Position>(player_entity)
        .unwrap()
        .get()
        .map(|p| p.room)
        .unwrap();
    assert_eq!(pos, void, "player should be contained in the Void");

    let recall_comp = world
        .query_one::<&RecallRoom>(player_entity)
        .unwrap()
        .get()
        .map(|r| r.0)
        .unwrap();
    assert_eq!(recall_comp, void);

    let healed_char_row = {
        let db_guard = db.lock().await;
        oxide_data::get_characters_by_account(db_guard.conn(), account_id)
            .unwrap()
            .remove(0)
    };
    assert_eq!(
        healed_char_row.spawn_key,
        Some(oxide_core::VOID_ROOM_KEY.to_string())
    );
}

#[tokio::test]
async fn test_load_character_keeps_void_spawn_when_content_spawns_exist() {
    let _lock_guard = crate::server::TEMPLATE_TEST_LOCK.lock().await;
    use oxide_core::templates::{AreaTemplate, SpawnEntry};
    use std::collections::HashMap;

    let mut registry = TemplateRegistry::new();
    let area = AreaTemplate {
        id: "starting_vale".to_string(),
        name: "Starting Vale".to_string(),
        description: "A start area".to_string(),
        level_range: None,
        flags: vec![],
        weather_zone: None,
        no_weather: false,
        weather_matrix: HashMap::new(),
        reset_interval: None,
        credits: None,
        spawns: vec![SpawnEntry {
            room: "town_square".to_string(),
            label: "Town Square".to_string(),
            description: "The main town square".to_string(),
            allowed_races: vec![],
            allowed_classes: vec![],
            allowed_alignments: vec![],
        }],
        rooms: HashMap::new(),
    };
    registry.areas.insert("starting_vale".to_string(), area);
    crate::server::init_templates_for_test(registry);

    let db = Mutex::new(oxide_data::Database::open_in_memory().unwrap());
    let account_id = {
        let db_guard = db.lock().await;
        oxide_data::create_account(db_guard.conn(), "testuser", "hash").unwrap()
    };

    let mut world = World::new();
    let void = oxide_core::ensure_void_room(&mut world);
    world.spawn((
        oxide_core::Name::new("Town Square"),
        oxide_core::RoomKey("starting_vale:town_square".to_string()),
    ));

    let _char_id = {
        let db_guard = db.lock().await;
        let entity_id = oxide_data::insert_entity(db_guard.conn(), "player").unwrap();
        oxide_data::create_character(
            db_guard.conn(),
            &oxide_data::CreateCharacterParams {
                account_id,
                name: "HeldInVoid".into(),
                race: "human".into(),
                class: "warrior".into(),
                entity_id,
                spawn_key: Some(oxide_core::VOID_ROOM_KEY.to_string()),
                current_room_key: Some(oxide_core::VOID_ROOM_KEY.to_string()),
            },
        )
        .unwrap()
    };

    let char_row = {
        let db_guard = db.lock().await;
        oxide_data::get_characters_by_account(db_guard.conn(), account_id)
            .unwrap()
            .remove(0)
    };

    let mut flow = LoginFlow::new();
    let _lines = load_character(&mut flow, &mut world, &char_row, &db).await;

    let player_entity = flow.entity.unwrap();
    let pos = world
        .query_one::<&Position>(player_entity)
        .unwrap()
        .get()
        .map(|p| p.room)
        .unwrap();
    assert_eq!(pos, void, "a Void-housed character should stay in the Void");

    let kept_char_row = {
        let db_guard = db.lock().await;
        oxide_data::get_characters_by_account(db_guard.conn(), account_id)
            .unwrap()
            .remove(0)
    };
    assert_eq!(
        kept_char_row.spawn_key,
        Some(oxide_core::VOID_ROOM_KEY.to_string()),
        "the Void spawn key must not be healed to a content spawn"
    );
}

#[test]
fn test_gender_selection_sorting() {
    use oxide_core::templates::{AppearanceBounds, GenderPronouns, RaceAttributes, RaceTemplate};
    let mut registry = TemplateRegistry::new();
    let mut race = RaceTemplate {
        id: "human".to_string(),
        name: "Human".to_string(),
        description: "A human".to_string(),
        attributes: RaceAttributes::default(),
        allowed_classes: vec![],
        allowed_alignments: vec![],
        racial_abilities: vec![],
        allowed_genders: HashMap::new(),
        appearance_bounds: AppearanceBounds::default(),
        age_min: None,
        age_default: 20,
        age_max: 100,
        xp_multiplier: 1.0,
        unarmed_attack: None,
        params: HashMap::new(),
    };
    race.allowed_genders.insert(
        "neutral".to_string(),
        GenderPronouns {
            subject: "they".into(),
            object: "them".into(),
            possessive: "their".into(),
        },
    );
    race.allowed_genders.insert(
        "male".to_string(),
        GenderPronouns {
            subject: "he".into(),
            object: "him".into(),
            possessive: "his".into(),
        },
    );
    race.allowed_genders.insert(
        "female".to_string(),
        GenderPronouns {
            subject: "she".into(),
            object: "her".into(),
            possessive: "hers".into(),
        },
    );
    registry.races.insert("human".to_string(), race);

    let mut flow = LoginFlow::new();
    flow.create_buffer.race = Some("human".to_string());
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Gender,
    ));

    let _ = handle_character_create_gender_state(&mut flow, "1", Some(&registry));
    assert_eq!(flow.create_buffer.gender.as_deref(), Some("female"));
}

#[test]
fn test_deity_selection_index_and_names() {
    let mut registry = TemplateRegistry::new();
    let astra = DeityTemplate {
        id: "astra".to_string(),
        name: "Astra Goddess".to_string(),
        description: "A deity".to_string(),
        alignment: None,
        symbol: "".to_string(),
        favored_weapon: None,
        tenets: vec![],
        domains: vec![],
        allowed_races: vec![],
        allowed_classes: vec![],
        allowed_alignments: vec![],
        prayer_effect: None,
        params: HashMap::new(),
    };
    registry.deities.insert("astra".to_string(), astra);

    let mut flow = LoginFlow::new();
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Deity(vec!["astra".to_string()]),
    ));
    flow.create_buffer.class = Some("warrior".to_string());
    let _ = handle_character_create_deity_state(&mut flow, "1", Some(&registry));
    assert_eq!(flow.create_buffer.deity.as_deref(), Some("astra"));

    let mut flow = LoginFlow::new();
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Deity(vec!["astra".to_string()]),
    ));
    flow.create_buffer.class = Some("warrior".to_string());
    let _ = handle_character_create_deity_state(&mut flow, "AsTrA", Some(&registry));
    assert_eq!(flow.create_buffer.deity.as_deref(), Some("astra"));

    let mut flow = LoginFlow::new();
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Deity(vec!["astra".to_string()]),
    ));
    flow.create_buffer.class = Some("warrior".to_string());
    let _ = handle_character_create_deity_state(&mut flow, "astra goddess", Some(&registry));
    assert_eq!(flow.create_buffer.deity.as_deref(), Some("astra"));
}

#[test]
fn test_appearance_build_selection() {
    let mut flow = LoginFlow::new();
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::AppearanceBuild(vec!["slim".to_string(), "heavy".to_string()]),
    ));

    let _ = handle_appearance_build_state(&mut flow, "2", None);
    assert_eq!(
        flow.create_buffer.appearance_build.as_deref(),
        Some("heavy")
    );

    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::AppearanceBuild(vec!["slim".to_string(), "heavy".to_string()]),
    ));
    let _ = handle_appearance_build_state(&mut flow, "sLiM", None);
    assert_eq!(flow.create_buffer.appearance_build.as_deref(), Some("slim"));
}

#[test]
fn test_alignment_setting() {
    let registry = TemplateRegistry::new();
    let mut flow = LoginFlow::new();
    flow.create_buffer.race = Some("human".to_string());
    flow.create_buffer.class = Some("warrior".to_string());
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Alignment,
    ));

    let _ = handle_alignment_state(&mut flow, "1", Some(&registry));
    assert_eq!(flow.create_buffer.alignment.as_deref(), Some("lawful_good"));
}

#[tokio::test]
async fn test_load_character_restores_durability_and_stance() {
    let _lock_guard = crate::server::TEMPLATE_TEST_LOCK.lock().await;
    let mut registry = TemplateRegistry::new();
    registry.items.insert(
        "iron_sword".to_string(),
        oxide_core::templates::ItemTemplate {
            id: "iron_sword".to_string(),
            name: "Iron Sword".to_string(),
            description: "A sturdy iron blade.".to_string(),
            item_type: "weapon".to_string(),
            durability: Some(oxide_core::templates::defs::DurabilityDef {
                max: 100,
                decay_rate: 0.5,
            }),
            ..Default::default()
        },
    );
    crate::server::init_templates_for_test(registry);

    let db = Mutex::new(oxide_data::Database::open_in_memory().unwrap());
    let (account_id, entity_id, item_db_id) = {
        let db_guard = db.lock().await;
        let conn = db_guard.conn();
        let account_id = oxide_data::create_account(conn, "stanceuser", "hash").unwrap();
        let entity_id = oxide_data::insert_entity(conn, "player").unwrap();
        oxide_data::create_character(
            conn,
            &oxide_data::CreateCharacterParams {
                account_id,
                name: "StanceChar".into(),
                race: "human".into(),
                class: "warrior".into(),
                entity_id,
                spawn_key: None,
                current_room_key: None,
            },
        )
        .unwrap();
        let item_db_id = oxide_data::insert_entity(conn, "item").unwrap();
        oxide_data::save_item_component(conn, item_db_id, "iron_sword").unwrap();
        oxide_data::save_durability_component(conn, item_db_id, 37, 100, 0.5).unwrap();
        oxide_data::add_inventory_item(conn, entity_id, item_db_id, 0).unwrap();
        oxide_data::save_stance_component(conn, entity_id, Some("aggressive")).unwrap();
        (account_id, entity_id, item_db_id)
    };

    let char_row = {
        let db_guard = db.lock().await;
        oxide_data::get_characters_by_account(db_guard.conn(), account_id)
            .unwrap()
            .remove(0)
    };

    let mut world = World::new();
    oxide_core::ensure_void_room(&mut world);
    let mut flow = LoginFlow::new();
    let _lines = load_character(&mut flow, &mut world, &char_row, &db).await;

    let player = flow.entity.expect("player should be spawned");
    let stance = world
        .query_one::<&oxide_core::ActiveStance>(player)
        .unwrap()
        .get()
        .expect("ActiveStance should be restored")
        .clone();
    assert_eq!(stance.0.as_deref(), Some("aggressive"));

    let inv = world
        .query_one::<&Inventory>(player)
        .unwrap()
        .get()
        .expect("Inventory should exist")
        .clone();
    assert_eq!(inv.0.len(), 1);
    let sword_ent = inv.0[0];
    let sword_db_id = world
        .query_one::<&DbId>(sword_ent)
        .unwrap()
        .get()
        .expect("DbId should be attached")
        .0;
    assert_eq!(sword_db_id, item_db_id);

    let dur = world
        .query_one::<&oxide_core::Durability>(sword_ent)
        .unwrap()
        .get()
        .expect("Durability should be restored")
        .clone();
    assert_eq!(dur.current, 37);
    assert_eq!(dur.max, 100);
    assert!((dur.decay_rate - 0.5).abs() < 1e-5);
    let _ = entity_id;
}

#[tokio::test]
async fn test_finalize_character_attaches_all_expected_components() {
    let _lock_guard = crate::server::TEMPLATE_TEST_LOCK.lock().await;
    let mut registry = TemplateRegistry::new();
    let class_t = oxide_core::templates::ClassTemplate {
        id: "warrior".to_string(),
        name: "Warrior".to_string(),
        description: "A skilled fighter".to_string(),
        prestige: false,
        prestige_gate: None,
        hit_die: 10,
        attribute_mods: oxide_core::templates::ClassAttributeMods::default(),
        bab: "full".to_string(),
        fort_save: "good".to_string(),
        ref_save: "poor".to_string(),
        will_save: "poor".to_string(),
        allowed_races: vec![],
        allowed_alignments: vec![],
        auto_skills: vec![],
        params: Default::default(),
        skill_pool: vec![],
        starting_skill_slots: 3,
        starting_items: vec![],
        starting_gold: oxide_core::templates::WalletAmount::default(),
        deity_policy: oxide_core::templates::DeityPolicy::Any,
        base_groups: vec![],
        default_groups: vec![],
        allowed_groups: vec![],
        default_skills: vec![],
        creation_points: 40,
        hp_gain_min: None,
        hp_gain_max: None,
        mana_gain_min: None,
        mana_gain_max: None,
        stamina_gain_min: None,
        stamina_gain_max: None,
        starting_hp: None,
        starting_mana: None,
        starting_stamina: None,
    };
    registry.classes.insert("warrior".to_string(), class_t);
    let race_t = oxide_core::templates::RaceTemplate {
        id: "human".to_string(),
        name: "Human".to_string(),
        description: "A versatile human".to_string(),
        attributes: Default::default(),
        allowed_classes: vec![],
        allowed_alignments: vec![],
        racial_abilities: vec![],
        allowed_genders: Default::default(),
        appearance_bounds: Default::default(),
        age_min: None,
        age_default: 20,
        age_max: 100,
        xp_multiplier: 1.0,
        unarmed_attack: None,
        params: Default::default(),
    };
    registry.races.insert("human".to_string(), race_t);

    let db = Mutex::new(oxide_data::Database::open_in_memory().unwrap());
    let account_id = {
        let db_guard = db.lock().await;
        oxide_data::create_account(db_guard.conn(), "newbie_acct", "hash").unwrap()
    };

    let mut world = World::new();
    let _void = oxide_core::ensure_void_room(&mut world);
    let mut flow = LoginFlow::new();
    flow.account_id = Some(account_id);
    flow.create_buffer.name = Some("FreshHero".to_string());
    flow.create_buffer.race = Some("human".to_string());
    flow.create_buffer.class = Some("warrior".to_string());
    flow.create_buffer.attributes = Some(oxide_core::Attributes::default());
    flow.create_buffer.alignment = Some("true_neutral".to_string());
    flow.create_buffer.spawn_key = Some(oxide_core::VOID_ROOM_KEY.to_string());

    let _lines = handle_character_create_confirm_state(
        &mut flow,
        "yes",
        Some(&db),
        &mut world,
        Some(&registry),
    )
    .await;

    let player = flow.entity.expect("character should be spawned");
    assert!(
        world
            .query_one::<&oxide_core::PracticePoints>(player)
            .is_ok()
    );
    assert!(world.query_one::<&oxide_core::CombatStats>(player).is_ok());
    assert!(world.query_one::<&oxide_core::BankAccount>(player).is_ok());
    assert!(world.query_one::<&oxide_core::QuestLog>(player).is_ok());
    assert!(
        world
            .query_one::<&oxide_core::FactionStanding>(player)
            .is_ok()
    );
    assert!(
        world
            .query_one::<&oxide_core::LearnedRecipes>(player)
            .is_ok()
    );
}

#[test]
fn test_name_and_height_helpers() {
    assert!(is_valid_character_name("Aragorn"));
    assert!(is_valid_character_name("Kael'thas"));
    assert!(is_valid_character_name("Anne-Marie"));
    assert!(!is_valid_character_name("A--B"));
    assert!(!is_valid_character_name("A''B"));
    assert!(!is_valid_character_name("A-'B"));
    assert!(!is_valid_character_name("-Aragorn"));
    assert!(!is_valid_character_name("Aragorn-"));

    assert_eq!(parse_height_input("70"), Some(70));
    assert_eq!(parse_height_input("70in"), Some(70));
    assert_eq!(parse_height_input("70\""), Some(70));
    assert_eq!(parse_height_input("5'10\""), Some(70));
    assert_eq!(parse_height_input("5'10"), Some(70));
    assert_eq!(parse_height_input("5ft 10in"), Some(70));
    assert_eq!(parse_height_input("5'12\""), None);
    assert_eq!(parse_height_input("abc"), None);
    assert_eq!(format_height(70), "5'10\"");
}

#[test]
fn test_point_buy_overflow_and_spacing() {
    let mut flow = LoginFlow::new();
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::AttributesPointBuy {
            remaining: MAX_POINT_BUY_POINTS,
            attrs: [8u8; 6],
        },
    ));

    // Overflow inputs must never panic or wrap
    let lines = handle_point_buy_state(&mut flow, "str+250", None);
    assert!(lines.iter().any(|l| l.contains("Invalid adjustment")));
    let lines = handle_point_buy_state(&mut flow, "str-250", None);
    assert!(lines.iter().any(|l| l.contains("Invalid adjustment")));

    // Space before + parses cleanly as +1
    let lines = handle_point_buy_state(&mut flow, "str +1", None);
    assert!(lines.is_empty());
    match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesPointBuy { remaining, attrs },
        )) => {
            assert_eq!(attrs[0], 9);
            assert_eq!(*remaining, MAX_POINT_BUY_POINTS - 1);
        }
        _ => panic!("Expected AttributesPointBuy"),
    }
}

#[test]
fn test_standard_array_case_insensitive_and_undo() {
    let mut flow = LoginFlow::new();
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::AttributesArray {
            values: STANDARD_ARRAY,
            assign_idx: 0,
            attrs: [0u8; 6],
        },
    ));

    let lines = handle_standard_array_state(&mut flow, "STR", None);
    assert!(lines.is_empty());
    match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesArray {
                assign_idx, attrs, ..
            },
        )) => {
            assert_eq!(*assign_idx, 1);
            assert_eq!(attrs[0], 15);
        }
        _ => panic!("Expected AttributesArray"),
    }

    let lines = handle_standard_array_state(&mut flow, "UNDO", None);
    assert!(lines.is_empty());
    match &flow.state {
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AttributesArray {
                assign_idx, attrs, ..
            },
        )) => {
            assert_eq!(*assign_idx, 0);
            assert_eq!(attrs[0], 0);
        }
        _ => panic!("Expected AttributesArray"),
    }
}

#[test]
fn test_gender_rejects_custom_pronouns() {
    let mut registry = TemplateRegistry::new();
    let mut race = oxide_core::templates::RaceTemplate {
        id: "human".into(),
        name: "Human".into(),
        description: String::new(),
        attributes: Default::default(),
        allowed_classes: vec![],
        allowed_alignments: vec![],
        racial_abilities: vec![],
        allowed_genders: HashMap::new(),
        appearance_bounds: Default::default(),
        age_min: None,
        age_default: 20,
        age_max: 100,
        xp_multiplier: 1.0,
        unarmed_attack: None,
        params: HashMap::new(),
    };
    race.allowed_genders.insert(
        "male".into(),
        oxide_core::templates::GenderPronouns {
            subject: "he".into(),
            object: "him".into(),
            possessive: "his".into(),
        },
    );
    registry.races.insert("human".into(), race);

    let mut flow = LoginFlow::new();
    flow.create_buffer.race = Some("human".into());
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Gender,
    ));

    let lines =
        handle_character_create_gender_state(&mut flow, "other:xe/xem/xyr", Some(&registry));
    assert!(lines.iter().any(|l| l.contains("Invalid selection")));
    assert!(flow.create_buffer.gender.is_none());

    let lines = handle_character_create_gender_state(&mut flow, "male", Some(&registry));
    assert!(lines.is_empty());
    assert_eq!(flow.create_buffer.gender.as_deref(), Some("male"));
    assert_eq!(flow.create_buffer.pronoun_subject.as_deref(), Some("he"));
}

#[test]
fn test_appearance_menu_and_bald_skips_hair_color() {
    let mut flow = LoginFlow::new();
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::AppearanceMenu,
    ));
    let lines = handle_appearance_menu_state(&mut flow, "3", None);
    assert!(lines.iter().any(|l| l.contains("randomized")));
    assert!(flow.create_buffer.appearance_height.is_some());

    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::AppearanceHairStyle,
    ));
    let lines = handle_appearance_hair_style_state(&mut flow, "bald", None);
    assert!(lines.is_empty());
    assert_eq!(
        flow.create_buffer.appearance_hair_color.as_deref(),
        Some("none")
    );
    assert!(matches!(
        flow.state,
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::AppearanceEyeColor(_)
        ))
    ));
}

#[test]
fn test_description_editor_commands_and_single_banner() {
    let mut flow = LoginFlow::new();
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Description {
            lines: Vec::new(),
            banner_shown: false,
        },
    ));

    let first_prompt = crate::login::prompt::show_description_prompt(&flow);
    assert!(
        first_prompt
            .iter()
            .any(|l| l.contains("Character Description"))
    );

    let _ = handle_description_state(&mut flow, "Tall and quiet.", None);
    let _ = handle_description_state(&mut flow, "Wears a dark cloak.", None);

    let second_prompt = crate::login::prompt::show_description_prompt(&flow);
    assert!(
        !second_prompt
            .iter()
            .any(|l| l.contains("Character Description"))
    );
    assert!(second_prompt.iter().any(|l| l.contains("3>")));

    let list_out = handle_description_state(&mut flow, "/l", None);
    assert_eq!(list_out.len(), 2);

    let _ = handle_description_state(&mut flow, "/d 1", None);
    let _ = handle_description_state(&mut flow, ".", None);
    assert_eq!(
        flow.create_buffer.description.as_deref(),
        Some("Wears a dark cloak.")
    );
}

#[tokio::test]
async fn test_rom_skill_groups_default_and_customize_creation() {
    use oxide_core::templates::{SkillGroupDef, SkillGroupEntry, SkillGroupKind};
    let _lock_guard = crate::server::TEMPLATE_TEST_LOCK.lock().await;

    let mut registry = TemplateRegistry::new();
    let mut staff = oxide_core::SkillDef::new(
        "staff",
        "Staff",
        "Wield staves.",
        oxide_core::SkillType::Combat,
    );
    staff.max_rank = 100;
    registry.skills.insert("staff".into(), staff);

    let mut magic_missile = oxide_core::SkillDef::new(
        "magic_missile",
        "Magic Missile",
        "Arcane bolt.",
        oxide_core::SkillType::Magic,
    );
    magic_missile.is_spell = true;
    registry
        .skills
        .insert("magic_missile".into(), magic_missile);

    let mut fireball = oxide_core::SkillDef::new(
        "fireball",
        "Fireball",
        "Flaming orb.",
        oxide_core::SkillType::Magic,
    );
    fireball.is_spell = true;
    registry.skills.insert("fireball".into(), fireball);

    let mut basics = SkillGroupDef::new("basics", "Basics", SkillGroupKind::SkillGroup);
    basics.entries.push(SkillGroupEntry {
        skill_id: "recall".into(),
        level: 1,
        class_levels: HashMap::new(),
        starting_rank: 50,
    });
    registry.skill_groups.insert("basics".into(), basics);

    let mut mage_basics =
        SkillGroupDef::new("mage_basics", "Mage Basics", SkillGroupKind::SkillGroup);
    mage_basics.entries.push(SkillGroupEntry {
        skill_id: "staff".into(),
        level: 1,
        class_levels: HashMap::new(),
        starting_rank: 40,
    });
    registry
        .skill_groups
        .insert("mage_basics".into(), mage_basics);

    let mut combat = SkillGroupDef::new("combat", "Combat", SkillGroupKind::SpellSchool);
    combat.class_costs.insert("mage".into(), 4);
    combat.entries.push(SkillGroupEntry {
        skill_id: "magic_missile".into(),
        level: 1,
        class_levels: HashMap::new(),
        starting_rank: 1,
    });
    combat.entries.push(SkillGroupEntry {
        skill_id: "fireball".into(),
        level: 22,
        class_levels: HashMap::new(),
        starting_rank: 1,
    });
    registry.skill_groups.insert("combat".into(), combat);

    let mut pricey = SkillGroupDef::new("pricey", "Pricey", SkillGroupKind::SpellSchool);
    pricey.class_costs.insert("mage".into(), 10);
    registry.skill_groups.insert("pricey".into(), pricey);

    let mage = ClassTemplate {
        id: "mage".into(),
        name: "Mage".into(),
        description: "Arcane student.".into(),
        prestige: false,
        prestige_gate: None,
        hit_die: 6,
        attribute_mods: ClassAttributeMods::default(),
        bab: "poor".into(),
        fort_save: "poor".into(),
        ref_save: "poor".into(),
        will_save: "good".into(),
        allowed_races: vec![],
        allowed_alignments: vec![],
        auto_skills: vec![],
        params: HashMap::new(),
        skill_pool: vec![],
        starting_skill_slots: 0,
        starting_items: vec![],
        starting_gold: WalletAmount::default(),
        deity_policy: DeityPolicy::None,
        base_groups: vec!["basics".into(), "mage_basics".into()],
        default_groups: vec!["combat".into()],
        allowed_groups: vec!["combat".into(), "pricey".into()],
        default_skills: vec![],
        creation_points: 8,
        hp_gain_min: None,
        hp_gain_max: None,
        mana_gain_min: None,
        mana_gain_max: None,
        stamina_gain_min: None,
        stamina_gain_max: None,
        starting_hp: None,
        starting_mana: None,
        starting_stamina: None,
    };
    registry.classes.insert("mage".into(), mage);

    let race = oxide_core::templates::RaceTemplate {
        id: "human".into(),
        name: "Human".into(),
        description: "Human.".into(),
        attributes: Default::default(),
        allowed_classes: vec![],
        allowed_alignments: vec![],
        racial_abilities: vec![],
        allowed_genders: Default::default(),
        appearance_bounds: Default::default(),
        age_min: None,
        age_default: 20,
        age_max: 100,
        xp_multiplier: 1.0,
        unarmed_attack: None,
        params: Default::default(),
    };
    registry.races.insert("human".into(), race);

    // Customize flow: Y -> reject drop base group -> reject over-budget -> add combat -> done
    let mut flow = LoginFlow::new();
    flow.create_buffer.race = Some("human".into());
    flow.create_buffer.class = Some("mage".into());
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::SkillCustomizeChoice,
    ));

    let _ = handle_skill_customize_choice_state(&mut flow, "y", Some(&registry));
    assert!(matches!(
        flow.state,
        LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
            CharacterCreateSubstate::SkillGroupCustomize { .. }
        ))
    ));

    let drop_base = handle_skill_group_customize_state(&mut flow, "drop basics", Some(&registry));
    assert!(
        drop_base
            .iter()
            .any(|l| l.contains("cannot drop base class group"))
    );

    let over_cp = handle_skill_group_customize_state(&mut flow, "add pricey", Some(&registry));
    assert!(
        over_cp
            .iter()
            .any(|l| l.contains("Not enough Creation Points"))
    );

    let add_ok = handle_skill_group_customize_state(&mut flow, "add combat", Some(&registry));
    assert!(add_ok.iter().any(|l| l.contains("Added group 'combat'")));

    let info_out = handle_skill_group_customize_state(&mut flow, "info combat", Some(&registry));
    assert!(info_out.iter().any(|l| l.contains("Magic Missile")));

    let _ = handle_skill_group_customize_state(&mut flow, "done", Some(&registry));
    assert_eq!(flow.create_buffer.customize_skills, Some(true));
    assert_eq!(flow.create_buffer.selected_groups, vec!["combat"]);
    assert_eq!(flow.create_buffer.creation_points_spent, 4);

    // Default flow: N -> persists LearnedGroups + base_groups starting ranks + level-1 entries
    let db = Mutex::new(oxide_data::Database::open_in_memory().unwrap());
    let account_id = {
        let g = db.lock().await;
        oxide_data::create_account(g.conn(), "romuser", "password123").unwrap()
    };
    let mut world = World::new();
    let _ = oxide_core::ensure_void_room(&mut world);

    let mut default_flow = LoginFlow::new();
    default_flow.account_id = Some(account_id);
    default_flow.account_username = Some("romuser".into());
    default_flow.create_buffer.name = Some("Zara".into());
    default_flow.create_buffer.race = Some("human".into());
    default_flow.create_buffer.class = Some("mage".into());
    default_flow.create_buffer.attributes =
        Some(oxide_core::Attributes::new(10, 10, 15, 14, 12, 8));
    default_flow.create_buffer.alignment = Some("true_neutral".into());
    default_flow.create_buffer.spawn_key = Some(oxide_core::VOID_ROOM_KEY.into());
    default_flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::SkillCustomizeChoice,
    ));

    let _ = handle_skill_customize_choice_state(&mut default_flow, "n", Some(&registry));
    assert_eq!(default_flow.create_buffer.customize_skills, Some(false));
    default_flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Confirm,
    ));
    let _ = handle_character_create_confirm_state(
        &mut default_flow,
        "y",
        Some(&db),
        &mut world,
        Some(&registry),
    )
    .await;

    let player = default_flow.entity().expect("player entity spawned");
    let skills = world
        .query_one::<&oxide_core::LearnedSkills>(player)
        .unwrap()
        .get()
        .unwrap()
        .clone();
    assert_eq!(skills.rank("recall"), 50);
    assert_eq!(skills.rank("staff"), 40);
    assert_eq!(skills.rank("magic_missile"), 1);
    assert_eq!(skills.rank("fireball"), 0);

    let groups = world
        .query_one::<&oxide_core::LearnedGroups>(player)
        .unwrap()
        .get()
        .unwrap()
        .clone();
    assert!(groups.has_group("basics"));
    assert!(groups.has_group("mage_basics"));
    assert!(groups.has_group("combat"));
    assert_eq!(groups.creation_points, 4);

    let db_id = world.query_one::<&DbId>(player).unwrap().get().unwrap().0;
    let saved_json = {
        let g = db.lock().await;
        oxide_data::load_learned_groups_component(g.conn(), db_id)
            .unwrap()
            .expect("saved learned groups JSON")
    };
    let roundtrip: oxide_core::LearnedGroups = serde_json::from_str(&saved_json).unwrap();
    assert_eq!(roundtrip, groups);
}

#[test]
fn test_chargen_trie_matching_race_class_and_edit_section() {
    let mut reg = TemplateRegistry::new();
    let make_race = |id: &str, name: &str| oxide_core::templates::RaceTemplate {
        id: id.into(),
        name: name.into(),
        description: format!("{name} race."),
        attributes: Default::default(),
        allowed_classes: vec![],
        allowed_alignments: vec![],
        racial_abilities: vec![],
        allowed_genders: Default::default(),
        appearance_bounds: Default::default(),
        age_min: None,
        age_default: 20,
        age_max: 100,
        xp_multiplier: 1.0,
        unarmed_attack: None,
        params: Default::default(),
    };
    reg.races
        .insert("human".into(), make_race("human", "Human"));
    reg.races
        .insert("halfling".into(), make_race("halfling", "Halfling"));
    reg.races.insert("elf".into(), make_race("elf", "Elf"));

    let make_class = |id: &str, name: &str| ClassTemplate {
        id: id.into(),
        name: name.into(),
        description: format!("{name} class."),
        hit_die: 8,
        attribute_mods: ClassAttributeMods::default(),
        bab: "medium".into(),
        fort_save: "poor".into(),
        ref_save: "poor".into(),
        will_save: "good".into(),
        allowed_races: vec![],
        allowed_alignments: vec![],
        auto_skills: vec![],
        skill_pool: vec![],
        starting_skill_slots: 0,
        starting_items: vec![],
        starting_gold: WalletAmount::default(),
        deity_policy: DeityPolicy::Any,
        params: HashMap::new(),
        prestige: false,
        prestige_gate: None,
        base_groups: vec![],
        default_groups: vec![],
        allowed_groups: vec![],
        default_skills: vec![],
        creation_points: 40,
        hp_gain_min: None,
        hp_gain_max: None,
        mana_gain_min: None,
        mana_gain_max: None,
        stamina_gain_min: None,
        stamina_gain_max: None,
        starting_hp: None,
        starting_mana: None,
        starting_stamina: None,
    };
    reg.classes
        .insert("sorcerer".into(), make_class("sorcerer", "Sorcerer"));
    reg.classes
        .insert("warrior".into(), make_class("warrior", "Warrior"));

    let mut flow = LoginFlow::new();
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Race(vec!["elf".into(), "halfling".into(), "human".into()]),
    ));

    // info half -> Halfling
    let info = handle_character_create_race_state(&mut flow, "info half", Some(&reg));
    assert!(info.iter().any(|l| l.contains("Halfling")));

    // ambiguous "h" -> Which race did you mean?
    let amb = handle_character_create_race_state(&mut flow, "h", Some(&reg));
    assert!(amb.iter().any(|l| l.contains("Which race did you mean?")));
    assert!(
        amb.iter()
            .any(|l| l.contains("Halfling") && l.contains("Human"))
    );

    // unique prefix "half" selects halfling and advances to Class
    let out = handle_character_create_race_state(&mut flow, "half", Some(&reg));
    assert!(out.is_empty());
    assert_eq!(flow.create_buffer.race.as_deref(), Some("halfling"));

    // info sorc -> Sorcerer
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Class(vec!["sorcerer".into(), "warrior".into()]),
    ));
    let cinfo = handle_character_create_class_state(&mut flow, "info sorc", Some(&reg));
    assert!(cinfo.iter().any(|l| l.contains("Sorcerer")));

    // unique prefix "sorc" selects sorcerer
    let cout = handle_character_create_class_state(&mut flow, "sorc", Some(&reg));
    assert!(cout.is_empty());
    assert_eq!(flow.create_buffer.class.as_deref(), Some("sorcerer"));
}

#[test]
fn test_halfling_default_height_and_age_min_validation() {
    let mut reg = TemplateRegistry::new();
    let halfling = oxide_core::templates::RaceTemplate {
        id: "halfling".into(),
        name: "Halfling".into(),
        description: "Small folk.".into(),
        attributes: Default::default(),
        allowed_classes: vec![],
        allowed_alignments: vec![],
        racial_abilities: vec![],
        allowed_genders: Default::default(),
        appearance_bounds: oxide_core::templates::AppearanceBounds {
            height_min: 32,
            height_max: 42,
            height_default: Some(36),
            weight_min: 30,
            weight_max: 55,
            weight_default: Some(40),
            allowed_hair_styles: vec!["curly".into(), "short".into(), "braided".into()],
            hair_style_default: Some("curly".into()),
            ..Default::default()
        },
        age_min: Some(18),
        age_default: 25,
        age_max: 150,
        xp_multiplier: 1.0,
        unarmed_attack: None,
        params: Default::default(),
    };
    reg.races.insert("halfling".into(), halfling);

    let mut flow = LoginFlow::new();
    flow.create_buffer.race = Some("halfling".into());
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::AppearanceMenu,
    ));

    // Accept defaults -> 36" (3'0"), 40 lbs, curly, age 25
    let _ = handle_appearance_menu_state(&mut flow, "2", Some(&reg));
    assert_eq!(flow.create_buffer.appearance_height, Some(36));
    assert_eq!(format_height(36), "3'0\"");
    assert_eq!(flow.create_buffer.appearance_weight, Some(40));
    assert_eq!(
        flow.create_buffer.appearance_hair_style.as_deref(),
        Some("curly")
    );
    assert_eq!(flow.create_buffer.age, Some(25));

    // Age accepts age_min..=age_max (18 allowed, 17 rejected)
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::Age,
    ));
    let bad = handle_age_state(&mut flow, "17", Some(&reg));
    assert!(bad.iter().any(|l| l.contains("18 and 150")));
    let ok = handle_age_state(&mut flow, "18", Some(&reg));
    assert!(ok.is_empty());
    assert_eq!(flow.create_buffer.age, Some(18));

    // Hair style uses allowed_hair_styles trie matching when configured
    flow.state = LoginState::CharacterSelect(CharacterSelectSubstate::CharacterCreate(
        CharacterCreateSubstate::AppearanceHairStyle,
    ));
    let bad_hs = handle_appearance_hair_style_state(&mut flow, "mohawk", Some(&reg));
    assert!(bad_hs.iter().any(|l| l.contains("not a valid hair style")));
    let ok_hs = handle_appearance_hair_style_state(&mut flow, "brai", Some(&reg));
    assert!(ok_hs.is_empty());
    assert_eq!(
        flow.create_buffer.appearance_hair_style.as_deref(),
        Some("braided")
    );
}

#[tokio::test]
async fn test_lockout_blocks_player_login_and_allows_immortal() {
    let _guard = crate::shutdown::shutdown_test_lock().lock().await;
    let (tx, _rx) = tokio::sync::watch::channel(false);
    let _ = crate::shutdown::install_shutdown_sender(tx);
    let _ = crate::shutdown::cancel_scheduled_shutdown("test reset");

    let db = Mutex::new(oxide_data::Database::open_in_memory().unwrap());
    let hash = oxide_data::hash_password("password123").unwrap();
    {
        let g = db.lock().await;
        let _ = oxide_data::create_account(g.conn(), "player_lockout", &hash).unwrap();
        let imm_id = oxide_data::create_account(g.conn(), "imm_lockout", &hash).unwrap();
        oxide_data::set_account_access_level(g.conn(), imm_id, "immortal").unwrap();
    }

    crate::shutdown::schedule_delayed_shutdown(std::time::Duration::from_secs(180), "test")
        .unwrap();

    // New account creation blocked immediately at username step
    let mut new_flow = LoginFlow::new();
    let new_out = crate::login::handlers::auth::handle_username_state(
        &mut new_flow,
        "brand_new_user",
        Some(&db),
        None,
    )
    .await;
    assert!(new_flow.disconnect_requested);
    assert!(
        new_out
            .iter()
            .any(|l| l.contains("restricted to Immortals only"))
    );

    // Existing Player password login blocked without setting account_id
    let mut p_flow = LoginFlow::new();
    let p_out = crate::login::handlers::auth::handle_password_state(
        &mut p_flow,
        "password123",
        Some(&db),
        std::sync::Arc::from("player_lockout"),
        0,
        None,
    )
    .await;
    assert!(p_flow.disconnect_requested);
    assert!(p_flow.account_id.is_none());
    assert!(
        p_out
            .iter()
            .any(|l| l.contains("restricted to Immortals only"))
    );

    // Immortal login succeeds with notice
    let mut i_flow = LoginFlow::new();
    let i_out = crate::login::handlers::auth::handle_password_state(
        &mut i_flow,
        "password123",
        Some(&db),
        std::sync::Arc::from("imm_lockout"),
        0,
        None,
    )
    .await;
    assert!(i_flow.account_id.is_some());
    assert!(i_out.iter().any(|l| l.contains("Immortal access granted")));

    let _ = crate::shutdown::cancel_scheduled_shutdown("test cleanup");
}
