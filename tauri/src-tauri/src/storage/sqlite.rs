//! SQLite connection, schema migrations, and the key/value settings table.
//!
//! One connection behind a mutex is plenty for a single-user desktop app: every query is a few
//! milliseconds, and WAL mode lets the separate `--mcp` process read and write at the same time.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::{params, Connection, OptionalExtension, Transaction};

use crate::error::{AppError, AppResult};

/// Each entry upgrades the schema by one version (`PRAGMA user_version`). Never edit an entry
/// that has shipped; append a new one instead.
const MIGRATIONS: &[&str] = &[
    // v1: initial schema
    r#"
    CREATE TABLE jobs (
        id               TEXT PRIMARY KEY,
        name             TEXT NOT NULL,
        source_type      TEXT NOT NULL,
        source_url       TEXT,
        source_file      TEXT,
        thumbnail_path   TEXT,
        status           TEXT NOT NULL,
        stage            TEXT,
        progress         REAL NOT NULL DEFAULT 0,
        error            TEXT,
        aspect           TEXT,
        layout           TEXT,
        duration_sec     REAL,
        width            INTEGER,
        height           INTEGER,
        fps              REAL,
        has_audio        INTEGER,
        summary          TEXT,
        options_json     TEXT NOT NULL DEFAULT '{}',
        ai_agent_id      TEXT,
        ai_model         TEXT,
        ai_output_json   TEXT,
        is_pinned        INTEGER NOT NULL DEFAULT 0,
        requeued_count   INTEGER NOT NULL DEFAULT 0,
        created_at       INTEGER NOT NULL,
        updated_at       INTEGER NOT NULL,
        retention_hours  INTEGER
    );
    CREATE INDEX idx_jobs_updated ON jobs(updated_at DESC);
    CREATE INDEX idx_jobs_status ON jobs(status);

    CREATE TABLE clips (
        id                   TEXT NOT NULL,
        job_id               TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
        sort_order           INTEGER NOT NULL,
        title                TEXT NOT NULL,
        start_sec            REAL NOT NULL,
        end_sec              REAL NOT NULL,
        duration_out         REAL,
        hook                 TEXT NOT NULL DEFAULT '',
        reason               TEXT NOT NULL DEFAULT '',
        score                INTEGER,
        hashtags_json        TEXT NOT NULL DEFAULT '[]',
        captions_json        TEXT NOT NULL DEFAULT '[]',
        ai_captions_json     TEXT NOT NULL DEFAULT '[]',
        status               TEXT NOT NULL,
        stage                TEXT,
        progress             REAL NOT NULL DEFAULT 0,
        error                TEXT,
        file_path            TEXT,
        srt_path             TEXT,
        vtt_path             TEXT,
        publish_status_json  TEXT,
        hosted_json          TEXT,
        version              INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (job_id, id)
    );

    CREATE TABLE job_logs (
        id      INTEGER PRIMARY KEY AUTOINCREMENT,
        job_id  TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
        ts      REAL NOT NULL,
        line    TEXT NOT NULL
    );
    CREATE INDEX idx_job_logs_job ON job_logs(job_id, id);

    CREATE TABLE branding_assets (
        id           TEXT PRIMARY KEY,
        kind         TEXT NOT NULL,
        label        TEXT NOT NULL,
        file_path    TEXT NOT NULL,
        config_json  TEXT NOT NULL DEFAULT '{}',
        is_default   INTEGER NOT NULL DEFAULT 0,
        created_at   INTEGER NOT NULL
    );

    CREATE TABLE app_settings (
        key         TEXT PRIMARY KEY,
        value_json  TEXT NOT NULL
    );

    CREATE TABLE buffer_accounts (
        id          TEXT PRIMARY KEY,
        label       TEXT NOT NULL,
        created_at  INTEGER NOT NULL
    );

    CREATE TABLE usage_records (
        id                  TEXT PRIMARY KEY,
        job_id              TEXT,
        agent_id            TEXT NOT NULL,
        model               TEXT,
        input_tokens        INTEGER,
        output_tokens       INTEGER,
        estimated_cost_usd  REAL,
        billing             TEXT NOT NULL DEFAULT 'cli_session',
        created_at          INTEGER NOT NULL
    );
    CREATE INDEX idx_usage_job ON usage_records(job_id);
    "#,
    // v2: last 4 characters of each Buffer key, so Settings can tell accounts apart without
    // reading the keychain.
    r#"
    ALTER TABLE buffer_accounts ADD COLUMN key_hint TEXT NOT NULL DEFAULT '';
    "#,
];

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn open(path: &Path) -> AppResult<Db> {
        let conn = Connection::open(path)?;
        Db::init(conn)
    }

    pub fn open_in_memory() -> AppResult<Db> {
        Db::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> AppResult<Db> {
        // WAL lets the MCP server process write while the app reads; busy_timeout absorbs the
        // short lock windows between the two processes.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&conn)?;
        Ok(Db { conn: Arc::new(Mutex::new(conn)) })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // A panic while holding the lock leaves the connection usable; recover it.
        self.conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn with<T>(&self, f: impl FnOnce(&Connection) -> AppResult<T>) -> AppResult<T> {
        let conn = self.lock();
        f(&conn)
    }

    pub fn with_tx<T>(&self, f: impl FnOnce(&Transaction) -> AppResult<T>) -> AppResult<T> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    pub fn schema_version(&self) -> AppResult<i64> {
        self.with(|c| Ok(c.query_row("PRAGMA user_version", [], |r| r.get(0))?))
    }

    // ---- key/value settings ----

    pub fn get_setting(&self, key: &str) -> AppResult<Option<serde_json::Value>> {
        self.with(|c| {
            let raw: Option<String> = c
                .query_row("SELECT value_json FROM app_settings WHERE key = ?1", [key], |r| r.get(0))
                .optional()?;
            Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
        })
    }

    pub fn set_setting(&self, key: &str, value: &serde_json::Value) -> AppResult<()> {
        self.with(|c| {
            c.execute(
                "INSERT INTO app_settings(key, value_json) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
                params![key, serde_json::to_string(value)?],
            )?;
            Ok(())
        })
    }

    pub fn delete_setting(&self, key: &str) -> AppResult<()> {
        self.with(|c| {
            c.execute("DELETE FROM app_settings WHERE key = ?1", [key])?;
            Ok(())
        })
    }

    pub fn all_settings(&self) -> AppResult<serde_json::Map<String, serde_json::Value>> {
        self.with(|c| {
            let mut stmt = c.prepare("SELECT key, value_json FROM app_settings")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            let mut map = serde_json::Map::new();
            for row in rows {
                let (k, v) = row?;
                if let Ok(value) = serde_json::from_str(&v) {
                    map.insert(k, value);
                }
            }
            Ok(map)
        })
    }
}

fn migrate(conn: &Connection) -> AppResult<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let target = MIGRATIONS.len() as i64;
    if current > target {
        return Err(AppError::msg(format!(
            "Database dibuat oleh versi aplikasi yang lebih baru (skema v{current}, aplikasi ini v{target})."
        )));
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(current as usize) {
        let version = index as i64 + 1;
        conn.execute_batch(&format!("BEGIN;\n{sql}\nPRAGMA user_version = {version};\nCOMMIT;"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_to_latest_and_is_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.db");
        let db = Db::open(&path).unwrap();
        assert_eq!(db.schema_version().unwrap(), MIGRATIONS.len() as i64);
        drop(db);
        let db = Db::open(&path).unwrap();
        assert_eq!(db.schema_version().unwrap(), MIGRATIONS.len() as i64);
    }

    #[test]
    fn settings_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.get_setting("default_agent").unwrap(), None);
        db.set_setting("default_agent", &serde_json::json!("claude")).unwrap();
        db.set_setting("default_agent", &serde_json::json!("agy")).unwrap();
        assert_eq!(db.get_setting("default_agent").unwrap(), Some(serde_json::json!("agy")));
        assert_eq!(db.all_settings().unwrap().len(), 1);
        db.delete_setting("default_agent").unwrap();
        assert_eq!(db.get_setting("default_agent").unwrap(), None);
    }

    #[test]
    fn refuses_newer_schema() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("future.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "user_version", 999).unwrap();
        }
        assert!(Db::open(&path).is_err());
    }
}
