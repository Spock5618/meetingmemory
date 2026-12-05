use rusqlite::{Connection, OptionalExtension, Row};

use super::codec::{encode_json, row_json};
use super::error::{DbError, DbResult};
use super::ids::{self, IdEntity};
use super::models::Person;

/// Input for creating a person. The ID and sequence are assigned by the repo.
#[derive(Debug, Clone, PartialEq)]
pub struct NewPerson {
    pub display_name: Option<String>,
    pub aliases: Vec<String>,
    pub notes: Option<String>,
    pub color: Option<String>,
    pub created_at: String,
}

/// Reader and writer for the `people` table.
pub struct PeopleRepo;

impl PeopleRepo {
    pub fn create(conn: &mut Connection, new: &NewPerson) -> DbResult<Person> {
        let tx = conn.transaction()?;
        let person = Self::create_in(&tx, new)?;
        tx.commit()?;
        Ok(person)
    }

    /// Insert a person without opening a transaction. The caller owns the
    /// transaction and may roll back the whole registration on any failure.
    pub fn create_in(conn: &Connection, new: &NewPerson) -> DbResult<Person> {
        validate_aliases(&new.aliases)?;
        validate_color(new.color.as_deref())?;
        let id = ids::allocate(conn, IdEntity::Person)?;
        conn.execute(
            "INSERT INTO people
                (id, display_name, aliases_json, notes, color, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                id,
                new.display_name,
                encode_json(&new.aliases)?,
                new.notes,
                new.color,
                new.created_at,
            ],
        )?;
        get(conn, &id)?.ok_or_else(|| DbError::not_found("person", &id))
    }

    pub fn get(conn: &Connection, id: &str) -> DbResult<Option<Person>> {
        get(conn, id)
    }

    /// Every active person: neither soft-deleted nor merged into another one.
    /// Merged tombstones stay hidden from the directory and speaker search.
    pub fn list_active(conn: &Connection) -> DbResult<Vec<Person>> {
        let mut statement = conn.prepare(
            "SELECT id, display_name, aliases_json, notes, color, created_at, merged_into, deleted_at
             FROM people
             WHERE deleted_at IS NULL AND merged_into IS NULL
             ORDER BY id",
        )?;
        let rows = statement.query_map([], person_from_row)?;
        let mut people = Vec::new();
        for row in rows {
            people.push(row?);
        }
        Ok(people)
    }

    pub fn list(conn: &Connection, include_deleted: bool) -> DbResult<Vec<Person>> {
        let sql = if include_deleted {
            "SELECT id, display_name, aliases_json, notes, color, created_at, merged_into, deleted_at
             FROM people ORDER BY id"
        } else {
            "SELECT id, display_name, aliases_json, notes, color, created_at, merged_into, deleted_at
             FROM people WHERE deleted_at IS NULL ORDER BY id"
        };
        let mut statement = conn.prepare(sql)?;
        let rows = statement.query_map([], person_from_row)?;
        let mut people = Vec::new();
        for row in rows {
            people.push(row?);
        }
        Ok(people)
    }

    /// Replace the editable person fields. Passing `None` clears a nullable field.
    pub fn update(
        conn: &Connection,
        id: &str,
        display_name: Option<&str>,
        aliases: &[String],
        notes: Option<&str>,
        color: Option<&str>,
    ) -> DbResult<Person> {
        validate_aliases(aliases)?;
        validate_color(color)?;
        let changed = conn.execute(
            "UPDATE people
             SET display_name = ?1, aliases_json = ?2, notes = ?3, color = ?4
             WHERE id = ?5",
            rusqlite::params![display_name, encode_json(aliases)?, notes, color, id],
        )?;
        if changed == 0 {
            return Err(DbError::not_found("person", id));
        }
        get(conn, id)?.ok_or_else(|| DbError::not_found("person", id))
    }

    /// Soft-delete a person and clear their personal fields. The ID remains
    /// reserved and the history is untouched.
    pub fn soft_delete(conn: &Connection, id: &str, deleted_at: &str) -> DbResult<()> {
        let changed = conn.execute(
            "UPDATE people
             SET display_name = NULL, aliases_json = '[]', notes = NULL, color = NULL,
                 deleted_at = ?1
             WHERE id = ?2 AND deleted_at IS NULL",
            rusqlite::params![deleted_at, id],
        )?;
        if changed == 0 {
            return Err(DbError::not_found("person", id));
        }
        Ok(())
    }

    /// Mark a source person as merged into a target. Cascade rules live in the
    /// future identity layer, not in this repository.
    pub fn set_merged_into(conn: &Connection, id: &str, target: &str) -> DbResult<()> {
        if id == target {
            return Err(DbError::invalid(
                "a person cannot be merged into themselves",
            ));
        }
        let changed = conn.execute(
            "UPDATE people SET merged_into = ?1 WHERE id = ?2 AND deleted_at IS NULL",
            rusqlite::params![target, id],
        )?;
        if changed == 0 {
            return Err(DbError::not_found("person", id));
        }
        Ok(())
    }
}

fn get(conn: &Connection, id: &str) -> DbResult<Option<Person>> {
    Ok(conn
        .query_row(
            "SELECT id, display_name, aliases_json, notes, color, created_at, merged_into, deleted_at
             FROM people WHERE id = ?1",
            [id],
            person_from_row,
        )
        .optional()?)
}

fn person_from_row(row: &Row<'_>) -> rusqlite::Result<Person> {
    Ok(Person {
        id: row.get(0)?,
        display_name: row.get(1)?,
        aliases: row_json(row, 2)?,
        notes: row.get(3)?,
        color: row.get(4)?,
        created_at: row.get(5)?,
        merged_into: row.get(6)?,
        deleted_at: row.get(7)?,
    })
}

fn validate_aliases(aliases: &[String]) -> DbResult<()> {
    if aliases.len() > 32 {
        return Err(DbError::invalid("a person may have at most 32 aliases"));
    }
    if aliases.iter().any(|alias| alias.trim().is_empty()) {
        return Err(DbError::invalid("aliases must not be empty"));
    }
    // Keep the check deterministic and case-insensitive, matching merge rules.
    let mut normalized: Vec<String> = aliases.iter().map(|alias| alias.to_lowercase()).collect();
    normalized.sort();
    normalized.dedup();
    if normalized.len() != aliases.len() {
        return Err(DbError::invalid("aliases must be unique"));
    }
    Ok(())
}

/// Structural check only: the domain layer trims and upper-cases the value.
fn validate_color(color: Option<&str>) -> DbResult<()> {
    let Some(color) = color else {
        return Ok(());
    };
    let mut chars = color.chars();
    let valid = chars.next() == Some('#')
        && color.len() == 7
        && chars.all(|character| character.is_ascii_hexdigit());
    if !valid {
        return Err(DbError::invalid("color must use the #RRGGBB format"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_are_validated() {
        assert!(validate_aliases(&["Person A".to_string()]).is_ok());
        assert!(validate_aliases(&["Person A".to_string(), "person a".to_string()]).is_err());
        assert!(validate_aliases(&["".to_string()]).is_err());
        assert!(validate_aliases(&vec!["x".to_string(); 33]).is_err());
    }
}
