use axum::{
    extract::{
        Extension,
        ws::{Message as AxumWsMessage, WebSocketUpgrade},
    },
    http::StatusCode,
    response::Response,
};
use std::collections::BTreeMap;
use tracing;

use super::{AuthedUser, ws_rpc::require_immortal};

#[derive(Default, Clone)]
struct SlowDbStats {
    db_path: Option<std::path::PathBuf>,
    db_size_bytes: u64,
    newest_backup_mtime: Option<std::time::SystemTime>,
    total_accounts: usize,
    total_characters: usize,
}

impl SlowDbStats {
    fn last_backup_age_secs(&self) -> Option<u64> {
        self.newest_backup_mtime.and_then(|t| {
            std::time::SystemTime::now()
                .duration_since(t)
                .ok()
                .map(|d| d.as_secs())
        })
    }
}

fn collect_slow_db_stats(prev: &SlowDbStats) -> SlowDbStats {
    let mut stats = prev.clone();

    let backup_dir = crate::config::backup_dir();
    if let Ok(entries) = std::fs::read_dir(&backup_dir) {
        let mut newest: Option<std::time::SystemTime> = None;
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let name = fname.to_string_lossy();
            if name.starts_with("backup_")
                && name.ends_with(".db")
                && let Ok(meta) = entry.metadata()
                && let Ok(mtime) = meta.modified()
                && newest.is_none_or(|prev_t| mtime > prev_t)
            {
                newest = Some(mtime);
            }
        }
        stats.newest_backup_mtime = newest;
    }

    if let Some(db_lock) = crate::get_db()
        && let Ok(db) = db_lock.try_lock()
    {
        if stats.db_path.is_none() {
            stats.db_path = db.path().map(|p| p.to_path_buf());
        }
        if let Some(ref path) = stats.db_path {
            stats.db_size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        }
        stats.total_accounts = db
            .conn()
            .query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            .max(0) as usize;
        stats.total_characters = db
            .conn()
            .query_row("SELECT COUNT(*) FROM characters", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0)
            .max(0) as usize;
    }

    stats
}

#[derive(Clone)]
struct CachedWorldTelemetry {
    live_rooms: usize,
    live_mobs: usize,
    live_items: usize,
    live_in_combat: usize,
    live_corpses: usize,
    live_groups: usize,
    live_total_entities: usize,
    dirty_count: usize,
    linkdead_count: usize,
    lobby_sessions: usize,
    game_time_str: String,
    players_info: Vec<serde_json::Value>,
    active_combats: Vec<serde_json::Value>,
    area_stats: Vec<serde_json::Value>,
}

impl Default for CachedWorldTelemetry {
    fn default() -> Self {
        Self {
            live_rooms: 0,
            live_mobs: 0,
            live_items: 0,
            live_in_combat: 0,
            live_corpses: 0,
            live_groups: 0,
            live_total_entities: 0,
            dirty_count: 0,
            linkdead_count: 0,
            lobby_sessions: 0,
            game_time_str: "12:00 (Noon) — 1st of Spring, Year 1".into(),
            players_info: Vec::new(),
            active_combats: Vec::new(),
            area_stats: Vec::new(),
        }
    }
}

fn area_from_room_key(room_key: &str) -> String {
    room_key
        .split_once(':')
        .map(|(a, _)| a.to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

fn format_player_state(w: &oxide_core::World, entity: oxide_core::Entity) -> &'static str {
    match w
        .query_one::<&oxide_core::PlayerState>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
    {
        Some(oxide_core::PlayerState::Dead)
        | Some(oxide_core::PlayerState::Resting(oxide_core::RestState::Dead)) => "dead",
        Some(oxide_core::PlayerState::Resting(oxide_core::RestState::Unconscious)) => "unconscious",
        Some(oxide_core::PlayerState::Resting(oxide_core::RestState::Sleeping)) => "sleeping",
        Some(oxide_core::PlayerState::Resting(oxide_core::RestState::Resting)) => "resting",
        Some(oxide_core::PlayerState::Resting(oxide_core::RestState::Sitting)) => "sitting",
        Some(oxide_core::PlayerState::Stunned { .. }) => "stunned",
        Some(oxide_core::PlayerState::Casting { .. }) => "casting",
        _ => "standing",
    }
}

fn hp_pct(w: &oxide_core::World, entity: oxide_core::Entity) -> i32 {
    w.query_one::<&oxide_core::Health>(entity)
        .ok()
        .and_then(|mut q| {
            q.get().map(|h| {
                if h.max > 0 {
                    ((h.current.max(0) as f32 / h.max as f32) * 100.0).round() as i32
                } else {
                    0
                }
            })
        })
        .unwrap_or(0)
}

fn room_key_of(w: &oxide_core::World, entity: oxide_core::Entity) -> String {
    w.query_one::<&oxide_core::Position>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))
        .and_then(|room| {
            w.query_one::<&oxide_core::RoomKey>(room)
                .ok()
                .and_then(|mut q| q.get().map(|rk| rk.0.clone()))
        })
        .unwrap_or_else(|| "Unknown".to_string())
}

fn sample_world_telemetry(prev: &CachedWorldTelemetry) -> CachedWorldTelemetry {
    let Some(w_lock) = crate::get_world() else {
        return prev.clone();
    };
    let Ok(w) = w_lock.try_lock() else {
        return prev.clone();
    };

    let rooms = w
        .query::<&oxide_core::RoomKey>()
        .without::<&oxide_core::VoidRoom>()
        .into_iter()
        .count();
    let mobs = w.query::<&oxide_core::Npc>().into_iter().count();
    let items = w.query::<&oxide_core::Item>().into_iter().count();
    let in_combat = w
        .query::<&oxide_core::CombatState>()
        .into_iter()
        .filter(|cs| cs.is_in_combat())
        .count();
    let corpses = w.query::<&oxide_core::Corpse>().into_iter().count();
    let groups = w.query::<&oxide_core::Group>().into_iter().count();
    let total_entities = w.len() as usize;
    let dirty = w.query::<&oxide_core::Dirty>().into_iter().count();

    let game_time_str = w
        .query::<&oxide_core::GameTime>()
        .into_iter()
        .next()
        .map(|gt| {
            format!(
                "{:02}:{:02} ({}) — {} of {}, Year {}",
                gt.hour,
                gt.minute,
                gt.period().name(),
                oxide_core::systems::time::ordinal_suffix(gt.day),
                gt.season.name(),
                gt.year
            )
        })
        .unwrap_or_else(|| prev.game_time_str.clone());

    // Area-level aggregation: mobs, combat, weather, players.
    let mut area_players: BTreeMap<String, usize> = BTreeMap::new();
    let mut area_mobs: BTreeMap<String, usize> = BTreeMap::new();
    let mut area_combat: BTreeMap<String, usize> = BTreeMap::new();
    let mut area_weather: BTreeMap<String, String> = BTreeMap::new();

    for (rk, weather) in w
        .query::<(&oxide_core::RoomKey, &oxide_core::WeatherState)>()
        .without::<&oxide_core::VoidRoom>()
        .iter()
    {
        let area = area_from_room_key(&rk.0);
        area_weather
            .entry(area)
            .or_insert_with(|| weather.base.clone().unwrap_or_else(|| "clear".to_string()));
    }
    for (e, (pos, _npc)) in w
        .query::<(
            oxide_core::Entity,
            (&oxide_core::Position, &oxide_core::Npc),
        )>()
        .iter()
    {
        let rk = w
            .query_one::<&oxide_core::RoomKey>(pos.room)
            .ok()
            .and_then(|mut q| q.get().map(|k| k.0.clone()))
            .unwrap_or_default();
        let area = area_from_room_key(&rk);
        *area_mobs.entry(area.clone()).or_insert(0) += 1;
        if w.query_one::<&oxide_core::CombatState>(e)
            .ok()
            .is_some_and(|mut q| q.get().is_some_and(|cs| cs.is_in_combat()))
        {
            *area_combat.entry(area).or_insert(0) += 1;
        }
    }

    let mut active_combats = Vec::new();
    for (attacker, cs) in w
        .query::<(oxide_core::Entity, &oxide_core::CombatState)>()
        .iter()
    {
        if let Some(target) = cs.target() {
            let attacker_name = oxide_core::get_name(&w, attacker)
                .map(|n| n.0.clone())
                .unwrap_or_else(|| "Unknown".to_string());
            let target_name = oxide_core::get_name(&w, target)
                .map(|n| n.0.clone())
                .unwrap_or_else(|| "Unknown".to_string());
            let room = room_key_of(&w, attacker);
            active_combats.push(serde_json::json!({
                "attacker": attacker_name,
                "target": target_name,
                "room": room,
                "attacker_hp_pct": hp_pct(&w, attacker),
                "target_hp_pct": hp_pct(&w, target),
            }));
            if active_combats.len() >= 25 {
                break;
            }
        }
    }

    let (players_info, lobby_sessions) = match crate::get_registry() {
        Some(reg_lock) => match reg_lock.try_lock() {
            Ok(reg) => {
                let mut players = Vec::new();
                for active_entity in reg.connected_entities() {
                    let orig = reg.original_entity(active_entity);
                    let entity = orig.unwrap_or(active_entity);
                    let possessing = orig.map(|_| {
                        oxide_core::get_name(&w, active_entity)
                            .map(|n| n.0.clone())
                            .unwrap_or_else(|| "NPC".to_string())
                    });

                    let level = w
                        .query_one::<&oxide_core::Level>(entity)
                        .ok()
                        .and_then(|mut q| q.get().copied())
                        .map(|l| l.0)
                        .unwrap_or(1);
                    let class_name = w
                        .query_one::<&oxide_core::Class>(entity)
                        .ok()
                        .and_then(|mut q| q.get().cloned())
                        .map(|c| c.0)
                        .unwrap_or_else(|| "Unknown".into());
                    let race_name = w
                        .query_one::<&oxide_core::Race>(entity)
                        .ok()
                        .and_then(|mut q| q.get().cloned())
                        .map(|r| r.0)
                        .unwrap_or_else(|| "Human".into());
                    let name = oxide_core::get_name(&w, entity)
                        .map(|n| n.0.clone())
                        .unwrap_or_else(|| "Player".into());
                    let (hp_current, hp_max) = w
                        .query_one::<&oxide_core::Health>(entity)
                        .ok()
                        .and_then(|mut q| q.get().map(|h| (h.current, h.max)))
                        .unwrap_or((0, 0));
                    let (mana_current, mana_max) = w
                        .query_one::<&oxide_core::Mana>(entity)
                        .ok()
                        .and_then(|mut q| q.get().map(|m| (m.current as i32, m.max as i32)))
                        .unwrap_or((0, 0));
                    let (stamina_current, stamina_max) = w
                        .query_one::<&oxide_core::Stamina>(entity)
                        .ok()
                        .and_then(|mut q| q.get().map(|s| (s.current as i32, s.max as i32)))
                        .unwrap_or((0, 0));
                    let state_str = format_player_state(&w, entity);
                    let is_ghost = state_str == "dead";
                    let combat_target = w
                        .query_one::<&oxide_core::CombatState>(active_entity)
                        .ok()
                        .and_then(|mut q| q.get().and_then(|cs| cs.target()))
                        .map(|t| {
                            oxide_core::get_name(&w, t)
                                .map(|n| n.0.clone())
                                .unwrap_or_else(|| "Enemy".to_string())
                        });
                    let wizin = w
                        .query_one::<&oxide_core::Wizin>(entity)
                        .ok()
                        .and_then(|mut q| q.get().map(|wz| wz.0))
                        .unwrap_or(0);
                    let access_level = w
                        .query_one::<&oxide_core::AccessLevel>(entity)
                        .ok()
                        .and_then(|mut q| q.get().copied())
                        .map(|al| match al {
                            oxide_core::AccessLevel::Player => "Player",
                            oxide_core::AccessLevel::Builder => "Builder",
                            oxide_core::AccessLevel::Immortal => "Immortal",
                            oxide_core::AccessLevel::God => "God",
                            oxide_core::AccessLevel::Admin => "Admin",
                        })
                        .unwrap_or("Player")
                        .to_string();
                    let room_key = room_key_of(&w, active_entity);
                    let area = area_from_room_key(&room_key);
                    *area_players.entry(area.clone()).or_insert(0) += 1;
                    if combat_target.is_some() {
                        *area_combat.entry(area.clone()).or_insert(0) += 1;
                    }
                    let idle_secs = oxide_core::player_idle_secs(&w, entity);
                    let protocol = reg.protocol(active_entity);

                    players.push(serde_json::json!({
                        "name": name,
                        "level": level,
                        "class": class_name,
                        "race": race_name,
                        "room": room_key,
                        "area": area,
                        "idle_secs": idle_secs,
                        "protocol": protocol,
                        "hp_current": hp_current,
                        "hp_max": hp_max,
                        "mana_current": mana_current,
                        "mana_max": mana_max,
                        "stamina_current": stamina_current,
                        "stamina_max": stamina_max,
                        "state": state_str,
                        "in_combat": combat_target.is_some(),
                        "combat_target": combat_target,
                        "wizin": wizin,
                        "possessing": possessing,
                        "is_linkdead": false,
                        "is_ghost": is_ghost,
                        "access_level": access_level
                    }));
                }
                let lobby = reg
                    .active_account_count()
                    .saturating_sub(reg.player_count());
                (players, lobby)
            }
            Err(_) => (prev.players_info.clone(), prev.lobby_sessions),
        },
        None => (prev.players_info.clone(), prev.lobby_sessions),
    };

    // Include linkdead players held in-world.
    let mut all_players = players_info;
    let mut linkdead_count = 0usize;
    for (entity, (_ld, _player)) in w
        .query::<(
            oxide_core::Entity,
            (&oxide_core::Linkdead, &oxide_core::Player),
        )>()
        .iter()
    {
        linkdead_count += 1;
        let name = oxide_core::get_name(&w, entity)
            .map(|n| n.0.clone())
            .unwrap_or_else(|| "Player".into());
        let level = w
            .query_one::<&oxide_core::Level>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|l| l.0))
            .unwrap_or(1);
        let class_name = w
            .query_one::<&oxide_core::Class>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|c| c.0.clone()))
            .unwrap_or_else(|| "Unknown".into());
        let race_name = w
            .query_one::<&oxide_core::Race>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|r| r.0.clone()))
            .unwrap_or_else(|| "Human".into());
        let (hp_current, hp_max) = w
            .query_one::<&oxide_core::Health>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|h| (h.current, h.max)))
            .unwrap_or((0, 0));
        let wizin = w
            .query_one::<&oxide_core::Wizin>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|wz| wz.0))
            .unwrap_or(0);
        let access_level = w
            .query_one::<&oxide_core::AccessLevel>(entity)
            .ok()
            .and_then(|mut q| q.get().copied())
            .map(|al| match al {
                oxide_core::AccessLevel::Player => "Player",
                oxide_core::AccessLevel::Builder => "Builder",
                oxide_core::AccessLevel::Immortal => "Immortal",
                oxide_core::AccessLevel::God => "God",
                oxide_core::AccessLevel::Admin => "Admin",
            })
            .unwrap_or("Player")
            .to_string();
        let room_key = room_key_of(&w, entity);
        let area = area_from_room_key(&room_key);
        *area_players.entry(area.clone()).or_insert(0) += 1;
        all_players.push(serde_json::json!({
            "name": name,
            "level": level,
            "class": class_name,
            "race": race_name,
            "room": room_key,
            "area": area,
            "idle_secs": oxide_core::player_idle_secs(&w, entity),
            "protocol": "linkdead",
            "hp_current": hp_current,
            "hp_max": hp_max,
            "state": "linkdead",
            "in_combat": w.query_one::<&oxide_core::CombatState>(entity).ok().is_some_and(|mut q| q.get().is_some_and(|cs| cs.is_in_combat())),
            "wizin": wizin,
            "is_linkdead": true,
            "is_ghost": false,
            "access_level": access_level
        }));
    }

    all_players.sort_by(|a, b| {
        let an = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let bn = b.get("name").and_then(|v| v.as_str()).unwrap_or("");
        an.to_lowercase().cmp(&bn.to_lowercase())
    });

    let mut all_areas: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    all_areas.extend(area_weather.keys().cloned());
    all_areas.extend(area_players.keys().cloned());
    all_areas.extend(area_mobs.keys().cloned());
    let area_stats: Vec<serde_json::Value> = all_areas
        .into_iter()
        .map(|area| {
            serde_json::json!({
                "area": area,
                "players": area_players.get(&area).copied().unwrap_or(0),
                "mobs": area_mobs.get(&area).copied().unwrap_or(0),
                "in_combat": area_combat.get(&area).copied().unwrap_or(0),
                "weather": area_weather.get(&area).cloned().unwrap_or_else(|| "clear".to_string()),
            })
        })
        .collect();

    CachedWorldTelemetry {
        live_rooms: rooms,
        live_mobs: mobs,
        live_items: items,
        live_in_combat: in_combat,
        live_corpses: corpses,
        live_groups: groups,
        live_total_entities: total_entities,
        dirty_count: dirty,
        linkdead_count,
        lobby_sessions,
        game_time_str,
        players_info: all_players,
        active_combats,
        area_stats,
    }
}

pub(super) async fn ws_spade_handler(
    ws: WebSocketUpgrade,
    Extension(user): Extension<AuthedUser>,
    Extension(shutdown_ct): Extension<tokio_util::sync::CancellationToken>,
) -> Response {
    if let Err(err) = require_immortal(&user) {
        tracing::warn!(
            user = %user.username,
            access_level = %user.access_level,
            "Rejected unauthorized /ws/spade connection"
        );
        return axum::response::IntoResponse::into_response((StatusCode::FORBIDDEN, err.message));
    }

    let max_msg_size = crate::config::get().websocket.max_message_size_bytes;
    ws.max_message_size(max_msg_size)
        .on_upgrade(move |mut socket| async move {
            tracing::info!(
                user = %user.username,
                "New Spade WebSocket session established"
            );

            if shutdown_ct.is_cancelled() {
                let _ = tokio::time::timeout(
                    std::time::Duration::from_millis(100),
                    socket.send(AxumWsMessage::Close(None)),
                )
                .await;
                return;
            }

            let (history, mut log_rx) = crate::subscribe_server_logs();

            // Send existing log backlog so Spade immediately displays current server console logs
            for line in history {
                let msg = serde_json::json!({ "log": line }).to_string();
                if socket.send(AxumWsMessage::Text(msg.into())).await.is_err() {
                    return;
                }
            }

            let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut ws_ping_interval = tokio::time::interval_at(
                tokio::time::Instant::now() + std::time::Duration::from_secs(30),
                std::time::Duration::from_secs(30),
            );
            ws_ping_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

            let mut slow_stats = SlowDbStats::default();
            let mut last_slow_refresh: Option<std::time::Instant> = None;
            let mut cached_world = CachedWorldTelemetry::default();
            let mut cached_staging_rev: Option<u64> = None;
            let mut cached_staging = serde_json::json!({
                "dirty": false,
                "added": 0,
                "modified": 0,
                "deleted": 0,
                "classification": null,
                "pending_restart": false,
            });

            loop {
                tokio::select! {
                    _ = shutdown_ct.cancelled() => {
                        let _ = tokio::time::timeout(
                            std::time::Duration::from_millis(100),
                            socket.send(AxumWsMessage::Close(None)),
                        )
                        .await;
                        break;
                    }
                    recv_res = log_rx.recv() => {
                        match recv_res {
                            Ok(log_line) => {
                                let msg = serde_json::json!({ "log": log_line }).to_string();
                                if socket.send(AxumWsMessage::Text(msg.into())).await.is_err() {
                                    break;
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(dropped)) => {
                                tracing::warn!(
                                    user = %user.username,
                                    dropped,
                                    "Spade log stream lagged; dropped log lines"
                                );
                                continue;
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        }
                    }
                    _ = ws_ping_interval.tick() => {
                        if socket.send(AxumWsMessage::Ping(Vec::new().into())).await.is_err() {
                            break;
                        }
                    }
                    _ = interval.tick() => {
                        let proc_metrics = crate::get_process_metrics();

                        if last_slow_refresh.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(30)) {
                            let prev = slow_stats.clone();
                            if let Ok(updated) = tokio::task::spawn_blocking(move || collect_slow_db_stats(&prev)).await {
                                slow_stats = updated;
                            }
                            last_slow_refresh = Some(std::time::Instant::now());
                        }

                        let wal_size_bytes = if let Some(path) = slow_stats.db_path.clone() {
                            tokio::task::spawn_blocking(move || {
                                let wal_path = format!("{}-wal", path.display());
                                std::fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0)
                            })
                            .await
                            .unwrap_or(0)
                        } else {
                            0
                        };

                        let staging_rev = super::staging::current_revision_public();
                        if cached_staging_rev != Some(staging_rev) {
                            if let Some(content_dir) = crate::get_content_path()
                                && let Ok(st) = tokio::task::spawn_blocking(move || super::staging::status_sync(&content_dir)).await {
                                    cached_staging = serde_json::json!({
                                        "dirty": st.get("dirty").and_then(|v| v.as_bool()).unwrap_or(false),
                                        "added": st.get("added").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
                                        "modified": st.get("modified").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
                                        "deleted": st.get("deleted").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
                                        "classification": st.get("classification").cloned().unwrap_or(serde_json::Value::Null),
                                        "pending_restart": crate::is_pending_restart(),
                                    });
                                }
                            cached_staging_rev = Some(staging_rev);
                        } else if let Some(obj) = cached_staging.as_object_mut() {
                            obj.insert(
                                "pending_restart".to_string(),
                                serde_json::json!(crate::is_pending_restart()),
                            );
                        }

                        let shutdown_json = crate::shutdown::scheduled_shutdown_status().map(|s| {
                            serde_json::json!({
                                "kind": s.kind,
                                "remaining_secs": s.remaining_secs,
                                "reason": s.reason,
                            })
                        });

                        let uptime_secs = crate::get_uptime_secs();
                        let logins_since_boot = crate::get_logins_since_boot();
                        let cfg = crate::config::get();
                        let realm_name = cfg.realm_name.clone();
                        let realm_version = cfg.realm_version.clone().unwrap_or_default();
                        let max_clients = cfg.max_clients as usize;
                        let pulse_drift_ms = crate::get_pulse_drift_ms();
                        let pulse_drift_peak_ms = crate::get_peak_pulse_drift_ms();

                        let content_counts = match crate::get_templates() {
                            Some(t) => serde_json::json!({
                                "areas": t.areas.len(),
                                "rooms": t.areas.values().map(|a| a.rooms.len()).sum::<usize>(),
                                "mobs": t.mobs.len(),
                                "items": t.items.len(),
                                "shops": t.shops.len(),
                                "quests": t.quests.len(),
                                "factions": t.factions.len(),
                                "races": t.races.len(),
                                "classes": t.classes.len(),
                                "deities": t.deities.len(),
                                "skills": t.skills.len(),
                                "skill_groups": t.skill_groups.len(),
                                "stances": t.stances.len(),
                                "passives": t.passives.len(),
                                "sets": t.sets.len(),
                                "affixes": t.affixes.len(),
                                "recipes": t.recipes.len(),
                                "socials": t.socials.len(),
                            }),
                            None => serde_json::json!({}),
                        };

                        cached_world = sample_world_telemetry(&cached_world);
                        let viewer_level = super::access_level_from_str(&user.access_level);
                        let visible_players: Vec<serde_json::Value> = cached_world
                            .players_info
                            .iter()
                            .filter(|p| {
                                let wizin = p.get("wizin").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
                                if wizin == 0 {
                                    return true;
                                }
                                if wizin >= oxide_core::AccessLevel::Admin as u8 {
                                    return viewer_level == oxide_core::AccessLevel::Admin;
                                }
                                wizin <= viewer_level as u8
                            })
                            .cloned()
                            .collect();
                        let peak_players = crate::record_online_players(cached_world.players_info.len());

                        let telemetry = serde_json::json!({
                            "status": "connected",
                            "uptime_secs": uptime_secs,
                            "engine_version": env!("CARGO_PKG_VERSION"),
                            "memory_used_bytes": proc_metrics.memory_used_bytes,
                            "peak_memory_bytes": proc_metrics.peak_memory_bytes,
                            "total_memory_bytes": proc_metrics.total_memory_bytes,
                            "cpu_usage_pct": proc_metrics.cpu_usage_pct,
                            "peak_cpu_pct": proc_metrics.peak_cpu_pct,
                            "db_size_bytes": slow_stats.db_size_bytes,
                            "wal_size_bytes": wal_size_bytes,
                            "last_backup_age_secs": slow_stats.last_backup_age_secs(),
                            "dirty_entities": cached_world.dirty_count,
                            "pulse_drift_ms": pulse_drift_ms,
                            "pulse_drift_peak_ms": pulse_drift_peak_ms,
                            "realm_name": realm_name,
                            "realm_version": realm_version,
                            "max_clients": max_clients,
                            "peak_players": peak_players,
                            "linkdead_count": cached_world.linkdead_count,
                            "lobby_sessions": cached_world.lobby_sessions,
                            "total_accounts": slow_stats.total_accounts,
                            "total_characters": slow_stats.total_characters,
                            "commands_per_min": proc_metrics.commands_per_min,
                            "logins_since_boot": logins_since_boot,
                            "live": {
                                "rooms": cached_world.live_rooms,
                                "mobs": cached_world.live_mobs,
                                "items": cached_world.live_items,
                                "in_combat": cached_world.live_in_combat,
                                "corpses": cached_world.live_corpses,
                                "groups": cached_world.live_groups,
                                "total_entities": cached_world.live_total_entities
                            },
                            "content": content_counts,
                            "staging": cached_staging,
                            "shutdown": shutdown_json,
                            "active_combats": cached_world.active_combats,
                            "area_stats": cached_world.area_stats,
                            "game_time": cached_world.game_time_str,
                            "players": visible_players,
                            "logs": []
                        });

                        if socket.send(AxumWsMessage::Text(telemetry.to_string().into())).await.is_err() {
                            break;
                        }
                    }
                    res = socket.recv() => {
                        match res {
                            Some(Ok(AxumWsMessage::Text(txt))) => {
                                let trimmed = txt.trim();
                                if trimmed == "ping" || trimmed.contains("\"Ping\"") {
                                    let _ = socket.send(AxumWsMessage::Text("pong".into())).await;
                                }
                            }
                            Some(Ok(AxumWsMessage::Close(_))) | None | Some(Err(_)) => break,
                            _ => {}
                        }
                    }
                }
            }
            tracing::info!(user = %user.username, "Spade WebSocket session closed");
        })
}
