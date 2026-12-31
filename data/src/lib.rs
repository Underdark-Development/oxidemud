mod integrity;
mod password;
mod queries;
mod schema;
mod world_wipe;

pub use integrity::*;
pub use password::*;
pub use queries::*;
pub use rusqlite::{Connection, Error as DbError};
pub use schema::*;
pub use world_wipe::*;

use std::path::Path;

pub struct Database {
    conn: Connection,
    path: Option<std::path::PathBuf>,
}

#[cfg(unix)]
fn restrict_db_file_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.mode() & 0o777 != 0o600 {
            perms.set_mode(0o600);
            if let Err(e) = std::fs::set_permissions(path, perms) {
                tracing::warn!(
                    path = %path.display(),
                    error = %e,
                    "Failed to restrict database file permissions to 0600"
                );
            }
        }
    }
}

#[cfg(unix)]
fn restrict_dir_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.mode() & 0o777 != 0o700 {
            perms.set_mode(0o700);
            if let Err(e) = std::fs::set_permissions(path, perms) {
                tracing::warn!(
                    path = %path.display(),
                    error = %e,
                    "Failed to restrict backup directory permissions to 0700"
                );
            }
        }
    }
}

#[cfg(unix)]
fn restrict_db_file_and_sidecars(path: &Path) {
    restrict_db_file_permissions(path);
    let base = path.as_os_str();
    let mut wal = base.to_os_string();
    wal.push("-wal");
    restrict_db_file_permissions(Path::new(&wal));
    let mut shm = base.to_os_string();
    shm.push("-shm");
    restrict_db_file_permissions(Path::new(&shm));
}

impl Database {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, rusqlite::Error> {
        let conn = Connection::open(path.as_ref())?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;",
        )?;
        #[cfg(unix)]
        restrict_db_file_and_sidecars(path.as_ref());
        let mut db = Database {
            conn,
            path: Some(path.as_ref().to_path_buf()),
        };
        db.run_migrations()?;
        #[cfg(unix)]
        restrict_db_file_and_sidecars(path.as_ref());
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self, rusqlite::Error> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;",
        )?;
        let mut db = Database { conn, path: None };
        db.run_migrations()?;
        Ok(db)
    }

    /// Filesystem path of the underlying SQLite database, if file-backed.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Execute `f` inside a SQLite transaction, committing on `Ok` and rolling back on `Err`.
    pub fn with_transaction<T, F>(&self, f: F) -> Result<T, rusqlite::Error>
    where
        F: FnOnce(&Connection) -> Result<T, rusqlite::Error>,
    {
        let tx = self.conn.unchecked_transaction()?;
        let res = f(&tx)?;
        tx.commit()?;
        Ok(res)
    }

    fn run_migrations(&mut self) -> Result<(), rusqlite::Error> {
        self.conn.execute_batch(schema::SCHEMA)?;

        // Check current schema version and run incremental migrations
        let current: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_version",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);

        if current < 6 {
            // Migration 6: add spawn_key column to characters
            // Guard against double-apply (column already exists in new DBs)
            let has_col: bool = self
                .conn
                .prepare("SELECT spawn_key FROM characters LIMIT 0")
                .is_ok();
            if !has_col {
                self.conn
                    .execute_batch("ALTER TABLE characters ADD COLUMN spawn_key TEXT;")?;
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (6)",
                [],
            )?;
        }

        if current < 7 {
            // Migration 7: expand components_golds with silver, gold, platinum
            let has_silver: bool = self
                .conn
                .prepare("SELECT silver FROM components_golds LIMIT 0")
                .is_ok();
            if !has_silver {
                self.conn.execute_batch(
                    "ALTER TABLE components_golds ADD COLUMN silver INTEGER NOT NULL DEFAULT 0;
                     ALTER TABLE components_golds ADD COLUMN gold INTEGER NOT NULL DEFAULT 0;
                     ALTER TABLE components_golds ADD COLUMN platinum INTEGER NOT NULL DEFAULT 0;",
                )?;
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (7)",
                [],
            )?;
        }

        if current < 8 {
            // Migration 8: components_skills table
            // Table is created by CREATE TABLE IF NOT EXISTS in SCHEMA,
            // so running the full schema batch handles it.
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (8)",
                [],
            )?;
        }

        if current < 9 {
            // Migration 9: add screen_width column to components_player
            let has_col: bool = self
                .conn
                .prepare("SELECT screen_width FROM components_player LIMIT 0")
                .is_ok();
            if !has_col {
                self.conn.execute_batch(
                    "ALTER TABLE components_player ADD COLUMN screen_width INTEGER NOT NULL DEFAULT 80;",
                )?;
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (9)",
                [],
            )?;
        }

        if current < 10 {
            // Migration 10: add gender columns to characters table
            let has_col: bool = self
                .conn
                .prepare("SELECT gender FROM characters LIMIT 0")
                .is_ok();
            if !has_col {
                self.conn.execute_batch(
                    "ALTER TABLE characters ADD COLUMN gender TEXT NOT NULL DEFAULT 'neutral';
                     ALTER TABLE characters ADD COLUMN pronoun_subject TEXT NOT NULL DEFAULT 'they';
                     ALTER TABLE characters ADD COLUMN pronoun_object TEXT NOT NULL DEFAULT 'them';
                     ALTER TABLE characters ADD COLUMN pronoun_possessive TEXT NOT NULL DEFAULT 'their';",
                )?;
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (10)",
                [],
            )?;
        }

        if current < 11 {
            // Migration 11: add unspent_skill_points to components_player
            let has_col: bool = self
                .conn
                .prepare("SELECT unspent_skill_points FROM components_player LIMIT 0")
                .is_ok();
            if !has_col {
                self.conn.execute_batch(
                    "ALTER TABLE components_player ADD COLUMN unspent_skill_points INTEGER NOT NULL DEFAULT 0;",
                )?;
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (11)",
                [],
            )?;
        }

        if current < 12 {
            // Migration 12: add spawn_key to components_room
            let has_col: bool = self
                .conn
                .prepare("SELECT spawn_key FROM components_room LIMIT 0")
                .is_ok();
            if !has_col {
                self.conn
                    .execute_batch("ALTER TABLE components_room ADD COLUMN spawn_key TEXT;")?;
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (12)",
                [],
            )?;
        }

        if current < 13 {
            // Migration 13: drop NOT NULL + DEFAULT from components_player.prompt
            // so that prompt can be NULL ("use server config default").
            // NOTE: guard uses column index (3 = notnull) to avoid keyword conflict
            // in SQLite 3.51+.
            let prompt_not_null: bool = self
                .conn
                .prepare(
                    "SELECT * FROM pragma_table_info('components_player') \
                     WHERE name = 'prompt'",
                )
                .and_then(|mut s| s.query_row([], |row| row.get::<_, i64>(3)))
                .map(|v| v != 0)
                .unwrap_or(false);
            if prompt_not_null {
                recreate_player_table(&self.conn)?;
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (13)",
                [],
            )?;
        }

        if current < 14 {
            // Migration 14: redo migration 13 for databases where the guard
            // was broken (notnull keyword not quoted).
            let prompt_not_null: bool = self
                .conn
                .prepare(
                    "SELECT * FROM pragma_table_info('components_player') \
                     WHERE name = 'prompt'",
                )
                .and_then(|mut s| s.query_row([], |row| row.get::<_, i64>(3)))
                .map(|v| v != 0)
                .unwrap_or(false);
            if prompt_not_null {
                recreate_player_table(&self.conn)?;
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (14)",
                [],
            )?;
        }

        if current < 15 {
            // Migration 15: components_practice_points table and retro calculation
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS components_practice_points (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    points INTEGER NOT NULL DEFAULT 0
                );",
            )?;

            // Check if the legacy unspent_skill_points column exists in components_player
            let has_unspent: bool = self
                .conn
                .prepare("SELECT unspent_skill_points FROM components_player LIMIT 0")
                .is_ok();

            let query = if has_unspent {
                "SELECT 
                    p.entity_id, 
                    COALESCE(l.level, 1) as level, 
                    COALESCE(a.wisdom, 10) as wisdom, 
                    COALESCE(a.intelligence, 10) as intelligence, 
                    COALESCE(p.unspent_skill_points, 0) as unspent 
                 FROM components_player p
                 LEFT JOIN components_level l ON p.entity_id = l.entity_id
                 LEFT JOIN components_attributes a ON p.entity_id = a.entity_id;"
            } else {
                "SELECT 
                    p.entity_id, 
                    COALESCE(l.level, 1) as level, 
                    COALESCE(a.wisdom, 10) as wisdom, 
                    COALESCE(a.intelligence, 10) as intelligence, 
                    0 as unspent 
                 FROM components_player p
                 LEFT JOIN components_level l ON p.entity_id = l.entity_id
                 LEFT JOIN components_attributes a ON p.entity_id = a.entity_id;"
            };

            let mut stmt = self.conn.prepare(query)?;
            let mut rows = stmt.query([])?;

            let mut updates = Vec::new();
            while let Some(row) = rows.next()? {
                let entity_id: i64 = row.get(0)?;
                let level: i64 = row.get(1)?;
                let wisdom: i64 = row.get(2)?;
                let intelligence: i64 = row.get(3)?;
                let unspent: i64 = row.get(4)?;

                let wis_mod = (wisdom - 10) / 2;
                let int_mod = (intelligence - 10) / 2;
                let gain_per_level = (2 + wis_mod + int_mod).max(1);
                let retro_points = level * gain_per_level + unspent;
                updates.push((entity_id, retro_points));
            }
            drop(rows);
            drop(stmt);

            let tx = self.conn.transaction()?;
            {
                let mut insert_stmt = tx.prepare(
                    "INSERT INTO components_practice_points (entity_id, points) VALUES (?1, ?2)",
                )?;
                for (entity_id, points) in updates {
                    insert_stmt.execute(rusqlite::params![entity_id, points])?;
                }
            }
            tx.commit()?;

            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (15)",
                [],
            )?;
        }

        if current < 16 {
            // Migration 16: components_appearance, components_age, components_deity tables
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS components_appearance (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    height INTEGER NOT NULL,
                    weight INTEGER NOT NULL,
                    build TEXT NOT NULL,
                    hair_color TEXT NOT NULL,
                    hair_style TEXT NOT NULL,
                    eye_color TEXT NOT NULL,
                    skin_tone TEXT NOT NULL
                );
                CREATE TABLE IF NOT EXISTS components_age (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    age INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS components_deity (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    deity TEXT NOT NULL
                );",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (16)",
                [],
            )?;
        }

        if current < 17 {
            // Migration 17: add recall_room_id column to characters
            let has_col: bool = self
                .conn
                .prepare("SELECT recall_room_id FROM characters LIMIT 0")
                .is_ok();
            if !has_col {
                self.conn.execute_batch(
                    "ALTER TABLE characters ADD COLUMN recall_room_id INTEGER REFERENCES entities(id);",
                )?;
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (17)",
                [],
            )?;
        }

        if current < 18 {
            // Migration 18: add current_room_key column to characters
            let has_col: bool = self
                .conn
                .prepare("SELECT current_room_key FROM characters LIMIT 0")
                .is_ok();
            if !has_col {
                self.conn
                    .execute_batch("ALTER TABLE characters ADD COLUMN current_room_key TEXT;")?;
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (18)",
                [],
            )?;
        }

        if current < 19 {
            // Migration 19: add recall_room_key column to characters
            let has_col: bool = self
                .conn
                .prepare("SELECT recall_room_key FROM characters LIMIT 0")
                .is_ok();
            if !has_col {
                self.conn
                    .execute_batch("ALTER TABLE characters ADD COLUMN recall_room_key TEXT;")?;
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (19)",
                [],
            )?;
        }

        if current < 20 {
            // Migration 20: add api_keys table
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS api_keys (
                    key TEXT PRIMARY KEY NOT NULL,
                    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
                    description TEXT,
                    created_at TEXT NOT NULL DEFAULT (datetime('now'))
                );",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (20)",
                [],
            )?;
        }

        if current < 21 {
            // Migration 21: add components_quest_log table
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS components_quest_log (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    log_json TEXT NOT NULL
                );",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (21)",
                [],
            )?;
        }

        if current < 22 {
            // Migration 22: add components_faction_standing table
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS components_faction_standing (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    standing_json TEXT NOT NULL
                );",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (22)",
                [],
            )?;
        }

        if current < 23 {
            // Migration 23: add components_learned_recipes table
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS components_learned_recipes (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    recipes_json TEXT NOT NULL
                );",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (23)",
                [],
            )?;
        }

        if current < 24 {
            // Migration 24: add components_multiclass table
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS components_multiclass (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    multiclass_json TEXT NOT NULL
                );",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (24)",
                [],
            )?;
        }

        if current < 25 {
            // Migration 25: add expires_at to api_keys + api_key_scopes table
            // Guard: only add column if it doesn't exist (fresh DBs using SCHEMA already have it)
            let has_col: bool = self
                .conn
                .prepare("SELECT expires_at FROM api_keys LIMIT 0")
                .is_ok();
            if !has_col {
                self.conn
                    .execute_batch("ALTER TABLE api_keys ADD COLUMN expires_at TEXT;")?;
            }
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS api_key_scopes (
                    key TEXT NOT NULL REFERENCES api_keys(key) ON DELETE CASCADE,
                    scope TEXT NOT NULL CHECK(scope IN ('mcp', 'spade')),
                    PRIMARY KEY (key, scope)
                );",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (25)",
                [],
            )?;
        }

        if current < 26 {
            // Migration 26: add world_time table
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS world_time (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    hour INTEGER NOT NULL DEFAULT 6,
                    minute INTEGER NOT NULL DEFAULT 0,
                    day INTEGER NOT NULL DEFAULT 1,
                    season TEXT NOT NULL DEFAULT 'spring',
                    year INTEGER NOT NULL DEFAULT 1
                );",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (26)",
                [],
            )?;
        }

        if current < 27 {
            // Migration 27: add weather_states table
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS weather_states (
                    zone_id TEXT PRIMARY KEY NOT NULL,
                    base TEXT,
                    modifier TEXT
                );",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (27)",
                [],
            )?;
        }

        if current < 28 {
            // Migration 28: add components_channel_prefs table
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS components_channel_prefs (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    prefs_json TEXT NOT NULL DEFAULT '{}'
                );",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (28)",
                [],
            )?;
        }

        if current < 29 {
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS reports (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    reporter_name TEXT NOT NULL,
                    report_type TEXT NOT NULL CHECK(report_type IN ('bug','idea','typo','complaint')),
                    message TEXT NOT NULL,
                    room_key TEXT,
                    status TEXT NOT NULL DEFAULT 'open' CHECK(status IN ('open','closed')),
                    staff_notes TEXT NOT NULL DEFAULT '',
                    closed_by TEXT,
                    created_at TEXT NOT NULL DEFAULT (datetime('now')),
                    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
                );
                CREATE TABLE IF NOT EXISTS report_replies (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    report_id INTEGER NOT NULL REFERENCES reports(id) ON DELETE CASCADE,
                    staff_name TEXT NOT NULL,
                    message TEXT NOT NULL,
                    created_at TEXT NOT NULL DEFAULT (datetime('now')),
                    seen_by_player INTEGER NOT NULL DEFAULT 0
                );
                CREATE INDEX IF NOT EXISTS idx_reports_status ON reports(status);
                CREATE INDEX IF NOT EXISTS idx_reports_reporter ON reports(reporter_name);
                CREATE INDEX IF NOT EXISTS idx_report_replies_report ON report_replies(report_id);",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (29)",
                [],
            )?;
        }

        if current < 30 {
            // Migration 30: add components_player_aliases table
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS components_player_aliases (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    aliases_json TEXT NOT NULL DEFAULT '{}'
                );",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (30)",
                [],
            )?;
        }

        if current < 31 {
            // Migration 31: add components_bank_account table
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS components_bank_account (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    gold INTEGER NOT NULL DEFAULT 0
                );",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (31)",
                [],
            )?;
        }

        if current < 32 {
            // Migration 32: add components_item_instance and components_container_items tables
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS components_item_instance (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    custom_name TEXT,
                    affix_names_json TEXT,
                    affix_mods_json TEXT,
                    consumable_charges INTEGER,
                    drink_charges INTEGER,
                    drink_liquid_type TEXT,
                    container_is_closed INTEGER,
                    container_is_locked INTEGER
                );
                CREATE TABLE IF NOT EXISTS components_container_items (
                    container_entity_id INTEGER NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
                    item_entity_id INTEGER NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
                    slot INTEGER NOT NULL,
                    PRIMARY KEY (container_entity_id, item_entity_id)
                );
                CREATE INDEX IF NOT EXISTS idx_components_container_item ON components_container_items(item_entity_id);",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (32)",
                [],
            )?;
        }

        if current < 33 {
            // Migration 33: case-insensitive unique indexes on accounts.username and characters.name.
            // If legacy case-colliding rows already exist, log a warning rather than failing startup.
            for (index_name, sql) in [
                (
                    "idx_accounts_username_nocase",
                    "CREATE UNIQUE INDEX IF NOT EXISTS idx_accounts_username_nocase ON accounts(LOWER(username))",
                ),
                (
                    "idx_characters_name_nocase",
                    "CREATE UNIQUE INDEX IF NOT EXISTS idx_characters_name_nocase ON characters(LOWER(name))",
                ),
            ] {
                if let Err(e) = self.conn.execute_batch(sql) {
                    if queries::is_unique_constraint_error(&e) {
                        tracing::warn!(
                            index = index_name,
                            error = %e,
                            "Skipping case-insensitive unique index due to existing colliding rows"
                        );
                    } else {
                        return Err(e);
                    }
                }
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (33)",
                [],
            )?;
        }

        if current < 34 {
            // Migration 34: add components_learned_groups table for skill/spell groups
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS components_learned_groups (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    groups_json TEXT NOT NULL
                );",
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (34)",
                [],
            )?;
        }

        if current < 35 {
            // Migration 35: add components_train_points table and persisted max columns
            // on components_mana and components_stamina for accumulative pool growth.
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS components_train_points (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    points INTEGER NOT NULL DEFAULT 0
                );",
            )?;
            for table in ["components_mana", "components_stamina"] {
                let has_max: bool = self
                    .conn
                    .prepare(&format!("PRAGMA table_info({table})"))?
                    .query_map([], |row| row.get::<_, String>(1))?
                    .filter_map(|r| r.ok())
                    .any(|col| col == "max");
                if !has_max {
                    self.conn
                        .execute(&format!("ALTER TABLE {table} ADD COLUMN max INTEGER"), [])?;
                }
            }
            self.conn.execute(
                "INSERT OR IGNORE INTO schema_version (version) VALUES (35)",
                [],
            )?;
        }

        if current < 35 {
            tracing::info!(
                from = current,
                to = 35,
                "Applied SQLite database migrations"
            );
        }

        if current < 36 {
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS components_player_state (
                    entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                    state TEXT NOT NULL
                );
                INSERT OR IGNORE INTO schema_version (version) VALUES (36);",
            )?;
            tracing::info!(
                from = current,
                to = 36,
                "Applied SQLite database migrations"
            );
        }

        Ok(())
    }

    pub fn run_backup(&self, backup_dir: impl AsRef<Path>) -> Result<(), rusqlite::Error> {
        Self::run_backup_with_conn(&self.conn, backup_dir.as_ref())
    }

    /// Run a WAL-safe online backup using a dedicated read-only connection so
    /// the main database mutex does not need to be held during disk I/O.
    pub fn run_backup_from_path(
        source_path: &Path,
        backup_dir: impl AsRef<Path>,
    ) -> Result<(), rusqlite::Error> {
        let flags =
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let src_conn = Connection::open_with_flags(source_path, flags)?;
        src_conn.execute_batch("PRAGMA busy_timeout = 5000;")?;
        Self::run_backup_with_conn(&src_conn, backup_dir.as_ref())
    }

    fn run_backup_with_conn(
        src_conn: &Connection,
        backup_dir: &Path,
    ) -> Result<(), rusqlite::Error> {
        if let Err(e) = std::fs::create_dir_all(backup_dir) {
            tracing::error!(
                dir = %backup_dir.display(),
                error = %e,
                "Failed to create backup directory"
            );
            return Err(rusqlite::Error::InvalidPath(backup_dir.to_path_buf()));
        }
        #[cfg(unix)]
        restrict_dir_permissions(backup_dir);

        let now = chrono::Local::now();
        let filename = format!("backup_{}.db", now.format("%Y%m%d_%H%M%S"));
        let backup_path = backup_dir.join(filename);

        let mut dest_conn = Connection::open(&backup_path)?;
        #[cfg(unix)]
        restrict_db_file_and_sidecars(&backup_path);

        let backup = rusqlite::backup::Backup::new(src_conn, &mut dest_conn)?;
        backup.run_to_completion(5, std::time::Duration::from_millis(50), None)?;
        drop(backup);
        drop(dest_conn);

        #[cfg(unix)]
        restrict_db_file_and_sidecars(&backup_path);

        Self::prune_backups_in_dir(backup_dir)?;

        Ok(())
    }

    pub fn prune_backups(&self, backup_dir: impl AsRef<Path>) -> Result<(), rusqlite::Error> {
        Self::prune_backups_in_dir(backup_dir.as_ref())
    }

    fn prune_backups_in_dir(backup_dir: &Path) -> Result<(), rusqlite::Error> {
        use chrono::Datelike;

        let entries = std::fs::read_dir(backup_dir)
            .map_err(|_| rusqlite::Error::InvalidPath(backup_dir.to_path_buf()))?;

        struct BackupFile {
            path: std::path::PathBuf,
            date: chrono::NaiveDate,
            filename: String,
        }

        let mut backups = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let filename = path
                    .file_name()
                    .and_then(|f| f.to_str())
                    .map(|s| s.to_string());
                if let Some(filename) = filename
                    && filename.starts_with("backup_")
                    && filename.ends_with(".db")
                    && filename.len() == 25
                {
                    let date_part = &filename[7..15];
                    if let Ok(date) = chrono::NaiveDate::parse_from_str(date_part, "%Y%m%d") {
                        backups.push(BackupFile {
                            path,
                            date,
                            filename,
                        });
                    }
                }
            }
        }

        backups.sort_by_key(|b| b.date);

        let mut daily_groups = std::collections::HashMap::new();
        for b in &backups {
            daily_groups.insert(b.date, b.path.clone());
        }

        let mut daily_dates: Vec<chrono::NaiveDate> = daily_groups.keys().copied().collect();
        daily_dates.sort();
        let daily_to_keep: std::collections::HashSet<std::path::PathBuf> = daily_dates
            .iter()
            .rev()
            .take(7)
            .filter_map(|d| daily_groups.get(d).cloned())
            .collect();

        let mut weekly_groups = std::collections::HashMap::new();
        for b in &backups {
            let week = b.date.iso_week();
            let key = (week.year(), week.week());
            weekly_groups.insert(key, b.path.clone());
        }

        let mut weekly_keys: Vec<(i32, u32)> = weekly_groups.keys().copied().collect();
        weekly_keys.sort();
        let weekly_to_keep: std::collections::HashSet<std::path::PathBuf> = weekly_keys
            .iter()
            .rev()
            .take(4)
            .filter_map(|k| weekly_groups.get(k).cloned())
            .collect();

        for b in &backups {
            if !daily_to_keep.contains(&b.path) && !weekly_to_keep.contains(&b.path) {
                if let Err(e) = std::fs::remove_file(&b.path) {
                    tracing::error!("Failed to delete old backup {}: {}", b.filename, e);
                } else {
                    tracing::info!("Pruned old backup: {}", b.filename);
                }
            }
        }

        Ok(())
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn save_world_time(
        &self,
        hour: u8,
        minute: u8,
        day: u32,
        season: &str,
        year: u32,
    ) -> Result<(), rusqlite::Error> {
        queries::save_world_time(&self.conn, hour, minute, day, season, year)
    }

    pub fn load_world_time(&self) -> Result<Option<WorldTimeRecord>, rusqlite::Error> {
        queries::load_world_time(&self.conn)
    }

    pub fn save_weather_state(
        &self,
        zone_id: &str,
        base: Option<&str>,
        modifier: Option<&str>,
    ) -> Result<(), rusqlite::Error> {
        queries::save_weather_state(&self.conn, zone_id, base, modifier)
    }

    pub fn load_weather_states(&self) -> Result<Vec<WeatherStateRecord>, rusqlite::Error> {
        queries::load_weather_states(&self.conn)
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

fn recreate_player_table(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(
        "PRAGMA defer_foreign_keys = ON;
         CREATE TABLE components_player_v2 (
             entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
             account_id INTEGER NOT NULL,
             prompt TEXT,
             screen_width INTEGER NOT NULL DEFAULT 80,
             unspent_skill_points INTEGER NOT NULL DEFAULT 0
         );
         INSERT INTO components_player_v2
             (entity_id, account_id, prompt, screen_width, unspent_skill_points)
             SELECT entity_id, account_id, prompt, screen_width, unspent_skill_points
             FROM components_player;
         DROP TABLE components_player;
         ALTER TABLE components_player_v2 RENAME TO components_player;
         PRAGMA defer_foreign_keys = OFF;",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_migration_15() {
        // 1. Setup a version 14 database structure
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")
            .unwrap();

        // Execute the SCHEMA. Note that schema::SCHEMA has version 15 (no unspent_skill_points, components_practice_points exists).
        conn.execute_batch(crate::schema::SCHEMA).unwrap();

        // Let's drop components_practice_points to simulate version 14.
        conn.execute_batch("DROP TABLE IF EXISTS components_practice_points;")
            .unwrap();

        // Re-create components_player with the unspent_skill_points column to match version 14.
        conn.execute_batch(
            "
            DROP TABLE IF EXISTS components_player;
            CREATE TABLE components_player (
                entity_id INTEGER PRIMARY KEY REFERENCES entities(id) ON DELETE CASCADE,
                account_id INTEGER NOT NULL,
                prompt TEXT,
                screen_width INTEGER NOT NULL DEFAULT 80,
                unspent_skill_points INTEGER NOT NULL DEFAULT 0
            );
        ",
        )
        .unwrap();

        // Delete version 15 from schema_version.
        conn.execute_batch("DELETE FROM schema_version WHERE version = 15;")
            .unwrap();

        // 2. Insert test data
        let eid = queries::insert_entity(&conn, "player").unwrap();

        // Player components
        conn.execute(
            "INSERT INTO components_player (entity_id, account_id, prompt, screen_width, unspent_skill_points) VALUES (?1, 42, NULL, 80, 5)",
            rusqlite::params![eid],
        ).unwrap();

        // Level component (level = 5)
        queries::save_level_component(&conn, eid, 5).unwrap();

        // Attributes component (wisdom = 14, intelligence = 12)
        queries::save_attributes_component(
            &conn,
            eid,
            &queries::AttributesRow {
                strength: 10,
                dexterity: 10,
                intelligence: 12,
                wisdom: 14,
                constitution: 10,
                charisma: 10,
            },
        )
        .unwrap();

        // 3. Wrap in Database struct and run migrations (which will run Migration 15)
        let mut db = Database { conn, path: None };
        db.run_migrations().unwrap();

        // 4. Verify results
        // wis_mod = (14 - 10) / 2 = 2
        // int_mod = (12 - 10) / 2 = 1
        // gain_per_level = max(1, 2 + 2 + 1) = 5
        // expected_points = 5 (level) * 5 (gain) + 5 (unspent) = 30
        let points = queries::load_practice_points(&db.conn, eid)
            .unwrap()
            .unwrap();
        assert_eq!(points, 30);
    }

    #[test]
    fn test_run_migrations_new_db() {
        let db = Database::open_in_memory().unwrap();
        let version: i64 = db
            .conn
            .query_row("SELECT MAX(version) FROM schema_version", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(version, schema::VERSION);
    }

    #[test]
    fn test_database_backup_and_pruning() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_dir = std::env::temp_dir().join(format!(
            "temp_backups_test_{}_{}",
            std::process::id(),
            nanos
        ));
        if temp_dir.exists() {
            let _ = std::fs::remove_dir_all(&temp_dir);
        }
        std::fs::create_dir_all(&temp_dir).unwrap();

        let db = Database::open_in_memory().unwrap();

        // 1. Verify hot backup can run to completion
        db.run_backup(&temp_dir).unwrap();

        // Count files created by run_backup and verify no WAL/SHM sidecars are left behind
        let created_names: Vec<String> = std::fs::read_dir(&temp_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        let backup_files_count = created_names
            .iter()
            .filter(|name| name.starts_with("backup_") && name.ends_with(".db"))
            .count();
        assert!(backup_files_count >= 1);
        assert!(
            !created_names
                .iter()
                .any(|name| name.ends_with("-wal") || name.ends_with("-shm")),
            "backup should produce standalone .db without WAL/SHM sidecars: {:?}",
            created_names
        );

        // Clear the directory to start with a clean slate for pruning test
        for entry in std::fs::read_dir(&temp_dir).unwrap() {
            let entry = entry.unwrap();
            std::fs::remove_file(entry.path()).unwrap();
        }

        // 2. Generate dummy backup files to verify daily/weekly retention
        let base_date = chrono::NaiveDate::from_ymd_opt(2026, 7, 1).unwrap();
        for offset in 0..15 {
            let date = base_date + chrono::Duration::days(offset);
            let filename = format!("backup_{}_120000.db", date.format("%Y%m%d"));
            let file_path = temp_dir.join(&filename);
            std::fs::write(&file_path, b"dummy").unwrap();
        }

        // Run pruning
        db.prune_backups(&temp_dir).unwrap();

        let mut remaining: Vec<String> = std::fs::read_dir(&temp_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        remaining.sort();

        let expected = vec![
            "backup_20260705_120000.db",
            "backup_20260709_120000.db",
            "backup_20260710_120000.db",
            "backup_20260711_120000.db",
            "backup_20260712_120000.db",
            "backup_20260713_120000.db",
            "backup_20260714_120000.db",
            "backup_20260715_120000.db",
        ];

        let test_dummies: Vec<String> = remaining
            .into_iter()
            .filter(|f| f.contains("120000"))
            .collect();

        assert_eq!(test_dummies, expected);

        // Clean up
        std::fs::remove_dir_all(&temp_dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn test_run_backup_from_path_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("oxide_backup_perm_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("game.db");
        let backup_dir = dir.join("backups");

        let db = Database::open(&db_path).unwrap();
        assert_eq!(db.path(), Some(db_path.as_path()));
        Database::run_backup_from_path(&db_path, &backup_dir).unwrap();

        let dir_mode = std::fs::metadata(&backup_dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);

        let mut found = 0;
        for entry in std::fs::read_dir(&backup_dir).unwrap().flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("db") {
                let file_mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
                assert_eq!(file_mode, 0o600);
                found += 1;
            }
        }
        assert_eq!(found, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
