use rusqlite::{Connection, Row};

use super::codec::{encode_json, row_json, validate_local_label};
use super::error::{DbError, DbResult};
use super::models::{Segment, Word, WordSpeaker};

/// Input for inserting one transcript segment.
#[derive(Debug, Clone, PartialEq)]
pub struct NewSegment {
    pub start_ms: i64,
    pub end_ms: i64,
    pub local_label: String,
    pub text: String,
    pub words: Vec<Word>,
    pub speakers: Vec<WordSpeaker>,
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
                    (meeting_id, start_ms, end_ms, local_label, text, words_json, speakers_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![
                    meeting_id,
                    segment.start_ms,
                    segment.end_ms,
                    segment.local_label,
                    segment.text,
                    encode_json(&segment.words)?,
                    encode_json(&segment.speakers)?,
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
        for from_label in from_labels {
            validate_local_label(from_label)?;
        }
        let mut rewritten = 0;
        for mut segment in Self::list_by_meeting(conn, meeting_id)? {
            let segment_changed = from_labels.contains(&segment.local_label);
            let mut words_changed = false;
            for word in &mut segment.words {
                words_changed |= relabel_speakers(&mut word.speakers, from_labels, to_label);
            }
            let speakers_changed = relabel_speakers(&mut segment.speakers, from_labels, to_label);
            if !segment_changed && !words_changed && !speakers_changed {
                continue;
            }
            if segment_changed {
                segment.local_label = to_label.to_string();
            }
            conn.execute(
                "UPDATE segments
                 SET local_label = ?1, words_json = ?2, speakers_json = ?3
                 WHERE id = ?4",
                rusqlite::params![
                    segment.local_label,
                    encode_json(&segment.words)?,
                    encode_json(&segment.speakers)?,
                    segment.id,
                ],
            )?;
            rewritten += 1;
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
            "SELECT id, meeting_id, start_ms, end_ms, local_label, text, words_json, speakers_json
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

fn validate_attributed<'a>(speakers: impl Iterator<Item = &'a WordSpeaker>) -> DbResult<()> {
    for speaker in speakers {
        validate_local_label(&speaker.local_label)?;
        if let Some(similarity) = speaker.similarity
            && !(0.0..=1.0).contains(&similarity)
        {
            return Err(DbError::invalid(
                "speaker similarity must be between 0.0 and 1.0",
            ));
        }
    }
    Ok(())
}

/// Replace every source label in an attribution list and remove duplicates.
/// Returns whether anything changed.
fn relabel_speakers(
    speakers: &mut Vec<WordSpeaker>,
    from_labels: &[String],
    to_label: &str,
) -> bool {
    let mut changed = false;
    for speaker in speakers.iter_mut() {
        if from_labels.contains(&speaker.local_label) {
            speaker.local_label = to_label.to_string();
            changed = true;
        }
    }
    if changed {
        speakers.sort_by(|left, right| left.local_label.cmp(&right.local_label));
        speakers.dedup_by(|left, right| left.local_label == right.local_label);
    }
    changed
}

fn validate_segment(segment: &NewSegment) -> DbResult<()> {
    validate_local_label(&segment.local_label)?;
    if segment.start_ms < 0 || segment.end_ms <= segment.start_ms {
        return Err(DbError::invalid(
            "segment ranges must satisfy 0 <= start_ms < end_ms",
        ));
    }
    validate_attributed(segment.speakers.iter())?;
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
        validate_attributed(word.speakers.iter())?;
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
        speakers: row_json(row, 7)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relabel_rewrites_word_and_segment_attribution() {
        let mut conn = Connection::open_in_memory().expect("open");
        crate::db::migrations::apply(&mut conn).expect("migrate");
        conn.execute(
            "INSERT INTO meetings (id, started_at, duration_ms, status)
             VALUES ('meeting_01', '2026-12-04T00:00:00Z', 1000, 'ready')",
            [],
        )
        .expect("meeting");
        SegmentsRepo::replace_for_meeting(
            &mut conn,
            "meeting_01",
            &[NewSegment {
                start_ms: 0,
                end_ms: 1_000,
                local_label: "SPK_00".to_string(),
                text: "Synthetic".to_string(),
                words: vec![Word {
                    text: "Synthetic".to_string(),
                    start_ms: 0,
                    end_ms: 500,
                    confidence: Some(0.9),
                    speakers: vec![WordSpeaker {
                        local_label: "SPK_00".to_string(),
                        similarity: Some(0.8),
                    }],
                }],
                speakers: vec![WordSpeaker {
                    local_label: "SPK_00".to_string(),
                    similarity: Some(0.8),
                }],
            }],
        )
        .expect("insert");

        let changed =
            SegmentsRepo::relabel_in(&conn, "meeting_01", &["SPK_00".to_string()], "SPK_09")
                .expect("relabel");
        assert_eq!(changed, 1);

        let segments = SegmentsRepo::list_by_meeting(&conn, "meeting_01").expect("list");
        assert_eq!(segments[0].local_label, "SPK_09");
        assert_eq!(segments[0].speakers[0].local_label, "SPK_09");
        assert_eq!(segments[0].words[0].speakers[0].local_label, "SPK_09");
    }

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
                speakers: Vec::new(),
            }],
            speakers: Vec::new(),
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
