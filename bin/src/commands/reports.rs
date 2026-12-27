use oxide_core as core;
use oxide_core::{get_name, get_pos_room, AccessLevel, World};
use oxide_server::{Command, CommandHelp, Connection, ConnectionRegistry, Server};

pub fn register(server: &mut Server) {
    server.register_command(Command {
        name: "bug",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Reports",
        help: CommandHelp {
            short: "File a bug report",
            body: Some("Usage: bug <message>\nFile a report that will be reviewed by staff."),
        },
        handler: |w, c, n, a, r| submit_report(w, c, n, a, r, "bug"),
    });
    server.register_command(Command {
        name: "idea",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Reports",
        help: CommandHelp {
            short: "Suggest an idea or feature",
            body: Some("Usage: idea <message>\nSuggest an idea for the game."),
        },
        handler: |w, c, n, a, r| submit_report(w, c, n, a, r, "idea"),
    });
    server.register_command(Command {
        name: "typo",
        aliases: &[],
        access: AccessLevel::Player,
        topic: "Reports",
        help: CommandHelp {
            short: "Report a typo in game text",
            body: Some("Usage: typo <message>\nReport a typo you found in the game."),
        },
        handler: |w, c, n, a, r| submit_report(w, c, n, a, r, "typo"),
    });
    server.register_command(Command {
        name: "complaint",
        aliases: &["complain"],
        access: AccessLevel::Player,
        topic: "Reports",
        help: CommandHelp {
            short: "File a complaint or appeal",
            body: Some("Usage: complaint <message>\nFile a complaint about another player or appeal a staff action."),
        },
        handler: |w, c, n, a, r| submit_report(w, c, n, a, r, "complaint"),
    });
}

fn check_and_record_report_cooldown(entity: core::Entity, cooldown_secs: u64) -> bool {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    static COOLDOWNS: OnceLock<Mutex<HashMap<core::Entity, Instant>>> = OnceLock::new();
    let map_lock = COOLDOWNS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map_lock.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let cooldown = Duration::from_secs(cooldown_secs);
    if let Some(&last) = map.get(&entity) {
        if now.duration_since(last) < cooldown {
            return false;
        }
    }
    if map.len() > 2048 {
        map.retain(|_, &mut t| now.duration_since(t) < cooldown);
    }
    map.insert(entity, now);
    true
}

fn submit_report(
    world: &mut World,
    conn: &mut dyn Connection,
    _name: &str,
    args: &str,
    registry: &ConnectionRegistry,
    report_type: &'static str,
) {
    let entity = match conn.entity() {
        Some(e) => e,
        None => return,
    };

    let msg = args.trim();
    if msg.is_empty() {
        conn.send_line(&format!("Report what? Use: {} <message>", report_type));
        return;
    }
    let econ = &core::game_rules().economy;
    let max_report_chars = econ.max_report_chars;
    let report_cooldown_secs = econ.report_cooldown_secs;
    if msg.chars().count() > max_report_chars {
        conn.send_line(&format!(
            "Report message is too long (maximum {max_report_chars} characters)."
        ));
        return;
    }
    if !check_and_record_report_cooldown(entity, report_cooldown_secs) {
        conn.send_line(&format!(
            "Please wait {report_cooldown_secs} seconds between reports."
        ));
        return;
    }

    let reporter_name = get_name(world, entity)
        .map(|n| n.0.clone())
        .unwrap_or_else(|| "Unknown".to_string());

    let room_key = get_pos_room(world, entity).and_then(|room| {
        world
            .query_one::<&core::RoomKey>(room)
            .ok()
            .and_then(|mut q| q.get().map(|k| k.0.clone()))
    });

    let db = match oxide_server::get_db() {
        Some(d) => d,
        None => {
            conn.send_line("The report system is not available right now.");
            return;
        }
    };

    let report_id = {
        let guard = match db.try_lock() {
            Ok(g) => g,
            Err(_) => {
                conn.send_line("The report system is busy. Please try again.");
                return;
            }
        };
        match oxide_data::insert_report(
            guard.conn(),
            &reporter_name,
            report_type,
            msg,
            room_key.as_deref(),
        ) {
            Ok(id) => id,
            Err(e) => {
                tracing::error!("Failed to insert report: {e}");
                conn.send_line("Failed to save your report. Please try again.");
                return;
            }
        }
    };

    super::common::send_to_conn(
        conn,
        &format!(
            "{{green}}{} report #{} filed. Thank you.{{/}}",
            report_type, report_id
        ),
    );

    let alert = format!(
        "{{yellow}}[Report] New {{/}}{{cyan}}{}{{/}}{{yellow}} report #{} by {{/}}{{green}}{}{{/}}",
        report_type, report_id, reporter_name
    );
    let alert_parsed = core::format::parse_tags(&alert);
    let alert_rendered = alert_parsed.render(true, true);
    let alert_bytes = format!("{}\r\n", alert_rendered).into_bytes();

    for &other in &registry.connected_entities() {
        if other == entity {
            continue;
        }
        let has_staff_access =
            core::effective_access_level(world, other) >= core::AccessLevel::Builder;
        if has_staff_access {
            if let Some(tx) = registry.sender(other) {
                let _ = tx.send(alert_bytes.clone());
            }
        }
    }
}
