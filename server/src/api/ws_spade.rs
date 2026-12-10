use axum::{
    extract::ws::{Message as AxumWsMessage, WebSocket, WebSocketUpgrade},
    response::Response,
};
use tracing;

use crate::connection::{Connection, WsConnection};

pub(super) async fn ws_play_handler(ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(handle_ws_play_socket)
}

async fn handle_ws_play_socket(mut socket: WebSocket) {
    let conn_id = format!("ws-{}", uuid::Uuid::new_v4());
    let (mut conn, mut rx) = WsConnection::new(conn_id.clone());

    tracing::info!("New WebSocket player connection established: {}", conn_id);

    let welcome = format!(
        "Welcome to OxideMUD! Connected via WebSocket ({})\r\n",
        conn_id
    );
    let _ = socket.send(AxumWsMessage::Text(welcome)).await;

    loop {
        tokio::select! {
            Some(bytes) = rx.recv() => {
                if let Ok(text) = String::from_utf8(bytes) {
                    if socket.send(AxumWsMessage::Text(text)).await.is_err() {
                        break;
                    }
                }
            }
            res = socket.recv() => {
                match res {
                    Some(Ok(AxumWsMessage::Text(text))) => {
                        let trimmed = text.trim();
                        if !trimmed.is_empty() {
                            tracing::debug!("Received WS command from {}: {}", conn_id, trimmed);
                            conn.send_line(&format!("Received command: {}", trimmed));
                        }
                    }
                    Some(Ok(AxumWsMessage::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }

    tracing::info!("WebSocket player connection closed: {}", conn_id);
}

pub(super) async fn ws_spade_handler(ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(|mut socket| async move {
        tracing::info!("New Spade WebSocket session established");

        let (history, mut log_rx) = crate::subscribe_server_logs();

        // Send existing log backlog so Spade immediately displays current server console logs
        for line in history {
            let msg = serde_json::json!({ "log": line }).to_string();
            if socket.send(AxumWsMessage::Text(msg)).await.is_err() {
                return;
            }
        }

        let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
        let mut sys = sysinfo::System::new();
        sys.refresh_memory();
        let pid = sysinfo::get_current_pid().ok();
        if let Some(p) = pid {
            sys.refresh_process(p);
        }

        loop {
            tokio::select! {
                recv_res = log_rx.recv() => {
                    match recv_res {
                        Ok(log_line) => {
                            let msg = serde_json::json!({ "log": log_line }).to_string();
                            if socket.send(AxumWsMessage::Text(msg)).await.is_err() {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
                _ = interval.tick() => {
                    sys.refresh_memory();
                    let total_mem = sys.total_memory();
                    let used_mem = if let Some(p) = pid {
                        sys.refresh_process(p);
                        sys.process(p)
                            .map(|proc_| proc_.memory())
                            .unwrap_or_else(|| sys.used_memory())
                    } else {
                        sys.used_memory()
                    };



                    let uptime_secs = crate::get_uptime_secs();

                    let wal_size_bytes = if let Some(db_lock) = crate::get_db() {
                        if let Ok(db) = db_lock.try_lock() {
                            match db.path() {
                                Some(path) => {
                                    let wal_path = format!("{}-wal", path.display());
                                    std::fs::metadata(&wal_path).map(|m| m.len()).unwrap_or(0)
                                }
                                None => 0,
                            }
                        } else {
                            0
                        }
                    } else {
                        0
                    };

                    let area_count = crate::get_templates()
                        .map(|t| t.areas.len())
                        .unwrap_or(0);
                    let cfg = crate::config::get();
                    let realm_name = cfg.realm_name.clone();
                    let realm_version = cfg.realm_version.clone().unwrap_or_default();
                    let max_clients = cfg.max_clients as usize;
                    let pulse_drift_ms = crate::get_pulse_drift_ms();

                    let (room_count, mob_count, item_count, dirty_count, game_time_str, season_str, weather_str, players_info) = match crate::get_world() {
                        Some(w_lock) => {
                            if let Ok(w) = w_lock.try_lock() {
                                let rooms = w.query::<&oxide_core::RoomKey>().into_iter().count();
                                let mobs = w.query::<&oxide_core::Npc>().into_iter().count();
                                let items = w.query::<&oxide_core::Item>().into_iter().count();
                                let dirty = w.query::<&oxide_core::Dirty>().into_iter().count();

                                let (gt_str, s_str) = w.query::<&oxide_core::GameTime>().into_iter().next()
                                    .map(|(_, gt)| {
                                        let formatted = format!(
                                            "{:02}:{:02} ({}) — {} of {}, Year {}",
                                            gt.hour,
                                            gt.minute,
                                            gt.period().name(),
                                            oxide_core::systems::time::ordinal_suffix(gt.day),
                                            gt.season.name(),
                                            gt.year
                                        );
                                        (formatted, gt.season.name().to_string())
                                    })
                                    .unwrap_or_else(|| ("12:00 (Noon) — 1st of Spring, Year 1".into(), "Spring".into()));

                                let weather_str = w
                                    .query::<&oxide_core::WeatherState>()
                                    .into_iter()
                                    .find_map(|(_, ws)| {
                                        if ws.is_clear() {
                                            return None;
                                        }
                                        let base = ws.base.as_deref().unwrap_or("Clear");
                                        Some(match ws.modifier.as_deref() {
                                            Some(m) => format!("{base} ({m})"),
                                            None => base.to_string(),
                                        })
                                    })
                                    .unwrap_or_else(|| "Clear".to_string());

                                let mut players = Vec::new();
                                if let Some(reg_lock) = crate::get_registry() {
                                    if let Ok(reg) = reg_lock.try_lock() {
                                        for entity in reg.connected_entities() {
                                            let level = w.query_one::<&oxide_core::Level>(entity).ok().and_then(|mut q| q.get().copied()).map(|l| l.0).unwrap_or(1);
                                            let class_name = w.query_one::<&oxide_core::Class>(entity).ok().and_then(|mut q| q.get().cloned()).map(|c| c.0).unwrap_or_else(|| "Unknown".into());
                                            let race_name = w.query_one::<&oxide_core::Race>(entity).ok().and_then(|mut q| q.get().cloned()).map(|r| r.0).unwrap_or_else(|| "Human".into());
                                            let name = oxide_core::get_name(&w, entity).map(|n| n.0.clone()).unwrap_or_else(|| "Player".into());
                                            let (hp_current, hp_max) = w
                                                .query_one::<&oxide_core::Health>(entity)
                                                .ok()
                                                .and_then(|mut q| q.get().map(|h| (h.current, h.max)))
                                                .unwrap_or((0, 0));
                                            let is_ghost = w
                                                .query_one::<&oxide_core::PlayerState>(entity)
                                                .ok()
                                                .is_some_and(|mut q| {
                                                    matches!(
                                                        q.get(),
                                                        Some(
                                                            oxide_core::PlayerState::Dead
                                                                | oxide_core::PlayerState::Resting(
                                                                    oxide_core::RestState::Dead
                                                                )
                                                        )
                                                    )
                                                });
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
                                            let room_key = if let Ok(mut q_pos) = w.query_one::<&oxide_core::Position>(entity) {
                                                if let Some(pos) = q_pos.get() {
                                                    if let Ok(mut q_rk) = w.query_one::<&oxide_core::RoomKey>(pos.room) {
                                                        q_rk.get().map(|rk| rk.0.clone()).unwrap_or_else(|| "Unknown".to_string())
                                                    } else {
                                                        "Unknown".to_string()
                                                    }
                                                } else {
                                                    "Unknown".to_string()
                                                }
                                            } else {
                                                "Unknown".to_string()
                                            };
                                            let idle_secs = oxide_core::player_idle_secs(&w, entity);
                                            let protocol = reg.protocol(entity);

                                            players.push(serde_json::json!({
                                                "name": name,
                                                "level": level,
                                                "class": class_name,
                                                "race": race_name,
                                                "room": room_key,
                                                "idle_secs": idle_secs,
                                                "protocol": protocol,
                                                "hp_current": hp_current,
                                                "hp_max": hp_max,
                                                "is_ghost": is_ghost,
                                                "access_level": access_level
                                            }));
                                        }
                                    }
                                }
                                (rooms, mobs, items, dirty, gt_str, s_str, weather_str, players)
                            } else {
                                (0, 0, 0, 0, "12:00 (Noon) — 1st of Spring, Year 1".into(), "Spring".into(), "Clear".into(), Vec::new())
                            }
                        }
                        None => (0, 0, 0, 0, "12:00 (Noon) — 1st of Spring, Year 1".into(), "Spring".into(), "Clear".into(), Vec::new()),
                    };

                    let telemetry = serde_json::json!({
                        "status": "connected",
                        "uptime_secs": uptime_secs,
                        "memory_used_bytes": used_mem,
                        "total_memory_bytes": total_mem,
                        "wal_size_bytes": wal_size_bytes,
                        "dirty_entities": dirty_count,
                        "pulse_drift_ms": pulse_drift_ms,
                        "realm_name": realm_name,
                        "realm_version": realm_version,
                        "max_clients": max_clients,
                        "area_count": area_count,
                        "room_count": room_count,
                        "mob_count": mob_count,
                        "item_count": item_count,
                        "game_time": game_time_str,
                        "season": season_str,
                        "weather": weather_str,
                        "rhai_timers": 0,
                        "players": players_info,
                        "logs": []
                    });

                    if socket.send(AxumWsMessage::Text(telemetry.to_string())).await.is_err() {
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
    })
}
