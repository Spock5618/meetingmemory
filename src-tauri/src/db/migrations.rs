use rusqlite::Connection;
use rusqlite_migration::{M, Migrations};

use super::error::DbResult;

const INIT_SQL: &str = include_str!("../../migrations/0001_init.sql");

/// All schema migrations, embedded in the binary. Never edit an applied
/// migration; append a new one instead.
fn migrations() -> Migrations<'static> {
    Migrations::new(vec![M::up(INIT_SQL)])
}

/// Apply pending migrations. Running this repeatedly is a no-op.
pub fn apply(conn: &mut Connection) -> DbResult<()> {
    migrations().to_latest(conn)?;
    Ok(())
}

/// Current schema version stored in `PRAGMA user_version`.
pub fn schema_version(conn: &Connection) -> DbResult<u32> {
    Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_is_idempotent() {
        let mut conn = Connection::open_in_memory().expect("open");
        apply(&mut conn).expect("first apply");
        assert_eq!(schema_version(&conn).expect("version"), 1);
        apply(&mut conn).expect("second apply");
        assert_eq!(schema_version(&conn).expect("version"), 1);
    }
}
