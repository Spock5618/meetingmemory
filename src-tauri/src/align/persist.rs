//! Writing an alignment into the `segments` table.

use std::collections::BTreeSet;

use rusqlite::Connection;

use crate::db::Database;
use crate::db::meeting_speakers::MeetingSpeakersRepo;
use crate::db::meetings::MeetingsRepo;
use crate::db::segments::{NewSegment, SegmentsRepo};

use super::Alignment;
use super::error::{AlignError, AlignResult};

/// Replace all segments of one meeting with the given alignment.
///
/// The meeting must exist and every distinct `local_label` must already be
/// registered in `meeting_speakers`. The repository replaces rows in a single
/// transaction, so a failed write leaves the previous segments untouched.
pub fn persist_alignment(
    db: &Database,
    meeting_id: &str,
    alignment: &Alignment,
) -> AlignResult<usize> {
    db.with_conn(|conn| Ok(persist_in(conn, meeting_id, alignment)))?
}

fn persist_in(
    conn: &mut Connection,
    meeting_id: &str,
    alignment: &Alignment,
) -> AlignResult<usize> {
    if MeetingsRepo::get(conn, meeting_id)?.is_none() {
        return Err(AlignError::MeetingNotFound);
    }

    let registered: BTreeSet<String> = MeetingSpeakersRepo::list_labels(conn, meeting_id)?
        .into_iter()
        .collect();
    for segment in &alignment.segments {
        if !registered.contains(&segment.local_label) {
            return Err(AlignError::UnregisteredLabel(segment.local_label.clone()));
        }
    }

    let new_segments: Vec<NewSegment> = alignment
        .segments
        .iter()
        .map(|segment| NewSegment {
            start_ms: segment.start_ms,
            end_ms: segment.end_ms,
            local_label: segment.local_label.clone(),
            text: segment.text.clone(),
            words: segment.words.clone(),
            speakers: segment.speakers.clone(),
        })
        .collect();
    SegmentsRepo::replace_for_meeting(conn, meeting_id, &new_segments)?;
    Ok(new_segments.len())
}
