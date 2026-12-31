use rusqlite::Connection;

use crate::Database;

/// Pre-flight record counts for the console `wipe world` confirmation screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorldWipeDbCounts {
    pub characters: usize,
    pub entities: usize,
    pub reports: usize,
    pub report_replies: usize,
    pub weather_states: usize,
    pub world_time: usize,
    pub accounts: usize,
    pub api_keys: usize,
}

/// Summary of rows deleted and preserved by [`execute_world_wipe_db`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorldWipeDbResult {
    pub characters_deleted: usize,
    pub entities_deleted: usize,
    pub reports_deleted: usize,
    pub report_replies_deleted: usize,
    pub weather_states_deleted: usize,
    pub world_time_deleted: usize,
    pub accounts_preserved: usize,
    pub api_keys_preserved: usize,
}

fn count_table(conn: &Connection, sql: &str) -> Result<usize, rusqlite::Error> {
    let count: i64 = conn.query_row(sql, [], |row| row.get(0))?;
    Ok(usize::try_from(count).unwrap_or(0))
}

/// Count persisted records that will be deleted or preserved by a world wipe.
pub fn count_world_wipe_records(conn: &Connection) -> Result<WorldWipeDbCounts, rusqlite::Error> {
    Ok(WorldWipeDbCounts {
        characters: count_table(conn, "SELECT COUNT(*) FROM characters")?,
        entities: count_table(conn, "SELECT COUNT(*) FROM entities")?,
        reports: count_table(conn, "SELECT COUNT(*) FROM reports")?,
        report_replies: count_table(conn, "SELECT COUNT(*) FROM report_replies")?,
        weather_states: count_table(conn, "SELECT COUNT(*) FROM weather_states")?,
        world_time: count_table(conn, "SELECT COUNT(*) FROM world_time")?,
        accounts: count_table(conn, "SELECT COUNT(*) FROM accounts")?,
        api_keys: count_table(conn, "SELECT COUNT(*) FROM api_keys")?,
    })
}

/// Permanently delete all world, entity, character, report, weather, and clock
/// rows from SQLite inside a single transaction while preserving `accounts`,
/// `api_keys`, `api_key_scopes`, and `schema_version`.
///
/// After the transaction commits, attempts a `PRAGMA wal_checkpoint(TRUNCATE)`
/// so changes are flushed into the main database file before exit.
pub fn execute_world_wipe_db(db: &Database) -> Result<WorldWipeDbResult, rusqlite::Error> {
    let result = db.with_transaction(|tx| {
        let accounts_preserved = count_table(tx, "SELECT COUNT(*) FROM accounts")?;
        let api_keys_preserved = count_table(tx, "SELECT COUNT(*) FROM api_keys")?;

        // Delete in strict foreign-key-safe order:
        // 1. `characters` releases `entity_id` and legacy Migration 17 `recall_room_id` FKs.
        // 2. Non-cascading entity references (`components_exit`, `components_position`,
        //    `components_equipment`) release their FKs before clearing `entities`.
        // 3. `entities` cascades to all remaining `components_*` tables and `attributes`.
        let characters_deleted = tx.execute("DELETE FROM characters", [])?;
        tx.execute("DELETE FROM components_exit", [])?;
        tx.execute("DELETE FROM components_position", [])?;
        tx.execute("DELETE FROM components_equipment", [])?;
        let entities_deleted = tx.execute("DELETE FROM entities", [])?;
        let world_time_deleted = tx.execute("DELETE FROM world_time", [])?;
        let weather_states_deleted = tx.execute("DELETE FROM weather_states", [])?;
        let report_replies_deleted = tx.execute("DELETE FROM report_replies", [])?;
        let reports_deleted = tx.execute("DELETE FROM reports", [])?;

        let has_sqlite_sequence = tx
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sqlite_sequence'",
                [],
                |_| Ok(()),
            )
            .is_ok();
        if has_sqlite_sequence {
            tx.execute(
                "DELETE FROM sqlite_sequence WHERE name IN ('entities', 'characters', 'components_exit', 'reports', 'report_replies')",
                [],
            )?;
        }

        Ok(WorldWipeDbResult {
            characters_deleted,
            entities_deleted,
            reports_deleted,
            report_replies_deleted,
            weather_states_deleted,
            world_time_deleted,
            accounts_preserved,
            api_keys_preserved,
        })
    })?;

    // Checkpoint outside the transaction so the wipe is flushed to the main DB file.
    // `wal_checkpoint` returns `(busy, log, checkpointed)`, so `query_row` must be used.
    match db
        .conn()
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        }) {
        Ok((busy, _, _)) if busy != 0 => {
            tracing::warn!(
                busy,
                "WAL checkpoint busy after world wipe; changes remain committed"
            );
        }
        Ok(_) => {}
        Err(e) => {
            tracing::warn!(
                error = %e,
                "WAL checkpoint failed after world wipe; changes remain committed"
            );
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .unwrap()
    }

    fn seed_populated_db(db: &Database, include_legacy_recall_room_id: bool) {
        let conn = db.conn();

        if include_legacy_recall_room_id {
            let has_col = conn
                .prepare("SELECT recall_room_id FROM characters LIMIT 0")
                .is_ok();
            if !has_col {
                conn.execute_batch(
                    "ALTER TABLE characters ADD COLUMN recall_room_id INTEGER REFERENCES entities(id);",
                )
                .unwrap();
            }
        }

        // Preserved account + API key + scopes
        conn.execute(
            "INSERT INTO accounts (id, username, password_hash, access_level) VALUES (1, 'admin', 'hash1', 'admin')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO accounts (id, username, password_hash, access_level) VALUES (2, 'player1', 'hash2', 'player')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO api_keys (key, account_id, description) VALUES ('key-123', 1, 'test key')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO api_key_scopes (key, scope) VALUES ('key-123', 'mcp')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO api_key_scopes (key, scope) VALUES ('key-123', 'spade')",
            [],
        )
        .unwrap();

        // Rooms, player entity, bag, nested item, equipped sword
        for (id, kind) in [
            (1, "room"),
            (2, "room"),
            (3, "player"),
            (4, "item"),
            (5, "item"),
            (6, "item"),
        ] {
            conn.execute(
                "INSERT INTO entities (id, type) VALUES (?1, ?2)",
                rusqlite::params![id, kind],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO components_room (entity_id, name, description, spawn_key) VALUES (1, 'Square', 'Center', 'start:sq')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_room (entity_id, name, description) VALUES (2, 'North', 'North room')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_exit (entity_id, direction, dest_entity_id, flags) VALUES (1, 'north', 2, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_position (entity_id, room_entity_id) VALUES (3, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_player (entity_id, account_id) VALUES (3, 2)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_item (entity_id, template_id) VALUES (4, 'leather_backpack')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_item (entity_id, template_id) VALUES (5, 'copper_coin')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_item (entity_id, template_id) VALUES (6, 'iron_shortsword')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_item_instance (entity_id, container_is_closed) VALUES (4, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_inventory_items (entity_id, item_entity_id, slot) VALUES (3, 4, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_container_items (container_entity_id, item_entity_id, slot) VALUES (4, 5, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_equipment (entity_id, slot, item_entity_id) VALUES (3, 'weapon', 6)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_skills (entity_id, skill_id, rank) VALUES (3, 'backstab', 50)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_quest_log (entity_id, log_json) VALUES (3, '{}')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_bank_account (entity_id, gold) VALUES (3, 100)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_player_aliases (entity_id, aliases_json) VALUES (3, '{}')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO attributes (entity_id, key, value) VALUES (3, 'title', 'Tester')",
            [],
        )
        .unwrap();

        if include_legacy_recall_room_id {
            conn.execute(
                "INSERT INTO characters (id, account_id, name, race, class, entity_id, recall_room_id) VALUES (1, 2, 'TestHero', 'human', 'warrior', 3, 1)",
                [],
            )
            .unwrap();
        } else {
            conn.execute(
                "INSERT INTO characters (id, account_id, name, race, class, entity_id, current_room_key, recall_room_key) VALUES (1, 2, 'TestHero', 'human', 'warrior', 3, 'start:sq', 'start:sq')",
                [],
            )
            .unwrap();
        }

        conn.execute(
            "INSERT INTO world_time (id, hour, minute, day, season, year) VALUES (1, 14, 30, 5, 'summer', 2)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO weather_states (zone_id, base, modifier) VALUES ('temperate', 'rain', 'strong_wind')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO reports (id, reporter_name, report_type, message, room_key) VALUES (1, 'TestHero', 'bug', 'test bug', 'start:sq')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO report_replies (id, report_id, staff_name, message) VALUES (1, 1, 'Admin', 'noted')",
            [],
        )
        .unwrap();
    }

    #[test]
    fn world_wipe_counts_and_clears_all_world_tables_preserving_accounts_and_keys() {
        let db = Database::open_in_memory().unwrap();
        seed_populated_db(&db, false);
        let schema_versions_before = table_count(db.conn(), "schema_version");

        let counts = count_world_wipe_records(db.conn()).unwrap();
        assert_eq!(
            counts,
            WorldWipeDbCounts {
                characters: 1,
                entities: 6,
                reports: 1,
                report_replies: 1,
                weather_states: 1,
                world_time: 1,
                accounts: 2,
                api_keys: 1,
            }
        );

        let res = execute_world_wipe_db(&db).unwrap();
        assert_eq!(
            res,
            WorldWipeDbResult {
                characters_deleted: 1,
                entities_deleted: 6,
                reports_deleted: 1,
                report_replies_deleted: 1,
                weather_states_deleted: 1,
                world_time_deleted: 1,
                accounts_preserved: 2,
                api_keys_preserved: 1,
            }
        );

        let wiped_tables = [
            "characters",
            "entities",
            "components_room",
            "components_exit",
            "components_position",
            "components_player",
            "components_item",
            "components_item_instance",
            "components_inventory_items",
            "components_container_items",
            "components_equipment",
            "components_skills",
            "components_quest_log",
            "components_bank_account",
            "components_player_aliases",
            "attributes",
            "world_time",
            "weather_states",
            "report_replies",
            "reports",
        ];
        for table in wiped_tables {
            assert_eq!(table_count(db.conn(), table), 0, "expected {table} empty");
        }

        // Preserved tables remain untouched
        assert_eq!(table_count(db.conn(), "accounts"), 2);
        assert_eq!(table_count(db.conn(), "api_keys"), 1);
        assert_eq!(table_count(db.conn(), "api_key_scopes"), 2);
        assert_eq!(
            table_count(db.conn(), "schema_version"),
            schema_versions_before
        );

        // Zero foreign key violations
        let fk_issues: i64 = db
            .conn()
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .query_map([], |_| Ok(1i64))
            .unwrap()
            .count() as i64;
        assert_eq!(fk_issues, 0);
    }

    #[test]
    fn world_wipe_handles_legacy_recall_room_id_fk() {
        let db = Database::open_in_memory().unwrap();
        seed_populated_db(&db, true);

        let res = execute_world_wipe_db(&db).unwrap();
        assert_eq!(res.characters_deleted, 1);
        assert_eq!(res.entities_deleted, 6);
        assert_eq!(res.accounts_preserved, 2);
        assert_eq!(table_count(db.conn(), "characters"), 0);
        assert_eq!(table_count(db.conn(), "entities"), 0);
    }
}
