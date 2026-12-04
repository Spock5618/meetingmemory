use rusqlite::Connection;

use super::error::{DbError, DbResult};

/// Entities with monotonic, never-reused IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdEntity {
    Person,
    VoiceProfile,
    MeetingSpeaker,
}

impl IdEntity {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::VoiceProfile => "voice_profile",
            Self::MeetingSpeaker => "meeting_speaker",
        }
    }

    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Person => "spk_",
            Self::VoiceProfile => "vp_",
            Self::MeetingSpeaker => "ms_",
        }
    }
}

/// Reserve the next ID value for an entity and return the formatted ID.
///
/// The `UPDATE ... RETURNING` statement is atomic, so the counter can only move
/// forward. A rollback of the caller's transaction also rolls the counter back,
/// which is fine: no ID was handed out.
pub fn allocate(conn: &Connection, entity: IdEntity) -> DbResult<String> {
    let next_value: i64 = conn.query_row(
        "UPDATE id_sequences
         SET next_value = next_value + 1
         WHERE entity = ?1
         RETURNING next_value - 1",
        [entity.as_str()],
        |row| row.get(0),
    )?;
    format_id(entity, next_value)
}

/// Format an already-reserved sequence value with at least four digits.
pub fn format_id(entity: IdEntity, value: i64) -> DbResult<String> {
    if value < 1 {
        return Err(DbError::invalid("ID sequence value must be positive"));
    }
    Ok(format!("{}{value:04}", entity.prefix()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_with_minimum_padding() {
        assert_eq!(format_id(IdEntity::Person, 7).expect("format"), "spk_0007");
        assert_eq!(
            format_id(IdEntity::VoiceProfile, 42).expect("format"),
            "vp_0042"
        );
        assert_eq!(
            format_id(IdEntity::MeetingSpeaker, 10_000).expect("format"),
            "ms_10000"
        );
    }

    #[test]
    fn rejects_non_positive_values() {
        assert!(format_id(IdEntity::Person, 0).is_err());
        assert!(format_id(IdEntity::Person, -1).is_err());
    }
}
