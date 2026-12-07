use rusqlite::{Connection, Row};

use super::codec::{encode_json, row_json, validate_local_label};
use super::error::{DbError, DbResult};
use super::models::{Segment, Word};

/// Input for inserting one transcript segment.
#[derive(Debug, Clone, PartialEq)]
pub struct NewSegment {
    pub start_ms: i64,
    pub end_ms: i64,
    pub local_label: String,
    pub text: String,
    pub words: Vec<Word>,
}

/// Reader and writer for `segments`.
pub struct SegmentsRepo;

impl SegmentsRepo {
    /// Replace all segments of a meeting inside one transaction.
    pub fn replace_for_meeting(
        conn: &mut Connection,
        meeting_id: &str,
        segments: &[NewSegment],
    ) -> DbResult<()> {
        for segment in segments {
            validate_segment(segment)?;
        }
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM segments WHERE meeting_id = ?1", [meeting_id])?;
        for segment in segments {
            tx.execute(
                "INSERT INTO segments
                    (meeting_id, start_ms, end_ms, local_label, text, words_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![
                    meeting_id,
                    segment.start_ms,
                    segment.end_ms,
                    segment.local_label,
                    segment.text,
                    encode_json(&segment.words)?,
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Remove every transcript segment of a meeting.
    pub fn delete_by_meeting(conn: &Connection, meeting_id: &str) -> DbResult<usize> {
        Ok(conn.execute("DELETE FROM segments WHERE meeting_id = ?1", [meeting_id])?)
    }

    /// Insert one segment inside the caller's transaction.
    pub fn insert_in(conn: &Connection, meeting_id: &str, segment: &NewSegment) -> DbResult<()> {
        validate_segment(segment)?;
        conn.execute(
            "INSERT INTO segments
                (meeting_id, start_ms, end_ms, local_label, text, words_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                meeting_id,
                segment.start_ms,
                segment.end_ms,
                segment.local_label,
                segment.text,
                encode_json(&segment.words)?,
            ],
        )?;
        Ok(())
    }

    /// Rewrite the label of every segment of one meeting from the given set.
    /// Returns the number of rewritten rows.
    pub fn relabel_in(
        conn: &Connection,
        meeting_id: &str,
        from_labels: &[String],
        to_label: &str,
    ) -> DbResult<usize> {
        validate_local_label(to_label)?;
        let mut rewritten = 0;
        for from_label in from_labels {
            validate_local_label(from_label)?;
            rewritten += conn.execute(
                "UPDATE segments SET local_label = ?1
                 WHERE meeting_id = ?2 AND local_label = ?3",
                rusqlite::params![to_label, meeting_id, from_label],
            )?;
        }
        Ok(rewritten)
    }

    /// Delete all segments of one meeting with a local label.
    pub fn delete_by_label_in(
        conn: &Connection,
        meeting_id: &str,
        local_label: &str,
    ) -> DbResult<usize> {
        validate_local_label(local_label)?;
        Ok(conn.execute(
            "DELETE FROM segments WHERE meeting_id = ?1 AND local_label = ?2",
            rusqlite::params![meeting_id, local_label],
        )?)
    }

    pub fn list_by_meeting(conn: &Connection, meeting_id: &str) -> DbResult<Vec<Segment>> {
        let mut statement = conn.prepare(
            "SELECT id, meeting_id, start_ms, end_ms, local_label, text, words_json
             FROM segments WHERE meeting_id = ?1 ORDER BY start_ms ASC, id ASC",
        )?;
        let rows = statement.query_map([meeting_id], segment_from_row)?;
        let mut segments = Vec::new();
        for row in rows {
            segments.push(row?);
        }
        Ok(segments)
    }
}

fn validate_segment(segment: &NewSegment) -> DbResult<()> {
    validate_local_label(&segment.local_label)?;
    if segment.start_ms < 0 || segment.end_ms <= segment.start_ms {
        return Err(DbError::invalid(
            "segment ranges must satisfy 0 <= start_ms < end_ms",
        ));
    }
    for word in &segment.words {
        if word.start_ms < 0 || word.end_ms < word.start_ms {
            return Err(DbError::invalid(
                "word ranges must satisfy 0 <= start_ms <= end_ms",
            ));
        }
        if let Some(confidence) = word.confidence
            && !(0.0..=1.0).contains(&confidence)
        {
            return Err(DbError::invalid(
                "word confidence must be between 0.0 and 1.0",
            ));
        }
    }
    Ok(())
}

fn segment_from_row(row: &Row<'_>) -> rusqlite::Result<Segment> {
    Ok(Segment {
        id: row.get(0)?,
        meeting_id: row.get(1)?,
        start_ms: row.get(2)?,
        end_ms: row.get(3)?,
        local_label: row.get(4)?,
        text: row.get(5)?,
        words: row_json(row, 6)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_input_is_validated() {
        let valid = NewSegment {
            start_ms: 0,
            end_ms: 1_000,
            local_label: "SPK_00".to_string(),
            text: "Synthetic text".to_string(),
            words: vec![Word {
                text: "Synthetic".to_string(),
                start_ms: 0,
                end_ms: 500,
                confidence: Some(0.9),
            }],
        };
        assert!(validate_segment(&valid).is_ok());

        let mut bad = valid.clone();
        bad.end_ms = bad.start_ms;
        assert!(validate_segment(&bad).is_err());

        let mut bad = valid;
        bad.local_label = "bad label".to_string();
        assert!(validate_segment(&bad).is_err());
    }
}
