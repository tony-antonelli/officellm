mod entities;
mod repositories;
mod schema;

use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;
use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};
use std::path::Path;
use std::sync::Mutex;

use crate::error::{AppError, AppResult};

const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");
const PRAGMAS: &str =
    "PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000; PRAGMA foreign_keys = ON;";

pub struct Database {
    conn: Mutex<SqliteConnection>,
}

impl Database {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Self::init(SqliteConnection::establish(&path.to_string_lossy())?)
    }

    #[cfg(test)]
    pub fn memory() -> AppResult<Self> {
        Self::init(SqliteConnection::establish(":memory:")?)
    }

    fn init(mut conn: SqliteConnection) -> AppResult<Self> {
        conn.batch_execute(PRAGMAS)?;
        conn.run_pending_migrations(MIGRATIONS)
            .map_err(|e| AppError::msg(format!("database migration failed: {e}")))?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn with<T>(&self, f: impl FnOnce(&mut SqliteConnection) -> QueryResult<T>) -> AppResult<T> {
        let mut conn = self.conn.lock().unwrap();
        Ok(f(&mut conn)?)
    }
}
