//! Deterministic Markdown rendering of the exported transcript.
//!
//! The renderer is a pure function of `TranscriptExport` and `ExportLocale`:
//! it does not read the clock, the database, or the filesystem. The same JSON
//! and locale always produce the same bytes.
//!
//! The Markdown intentionally omits `exported_at` and `generator`; the JSON is
//! the provenance source. It also never prints absolute paths.

use super::ExportLocale;
use super::transcript::{SegmentExport, SegmentStatus, SpeakerExport, TranscriptExport};

/// Render one meeting as Markdown.
pub fn render_markdown(transcript: &TranscriptExport, locale: ExportLocale) -> String {
    let labels = Labels::for_locale(locale);
    let mut lines = Vec::new();

    let title = transcript
        .meeting
        .title
        .as_deref()
        .map(escape_markdown)
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| labels.untitled.to_string());

    lines.push(format!("# {title}"));
    lines.push(String::new());
    lines.push(format!(
        "- **{}:** `{}`",
        labels.meeting, transcript.meeting.id
    ));
    lines.push(format!(
        "- **{}:** {}",
        labels.date,
        transcript
            .meeting
            .date
            .as_deref()
            .map(escape_markdown)
            .filter(|date| !date.is_empty())
            .unwrap_or_else(|| labels.empty.to_string())
    ));
    lines.push(format!(
        "- **{}:** {}",
        labels.duration,
        render_timestamp(transcript.meeting.duration_ms)
    ));
    lines.push(format!(
        "- **{}:** {}",
        labels.language,
        transcript
            .meeting
            .language
            .as_deref()
            .map(escape_markdown)
            .filter(|language| !language.is_empty())
            .unwrap_or_else(|| labels.empty.to_string())
    ));
    lines.push(String::new());

    lines.push(format!("## {}", labels.speakers));
    lines.push(String::new());
    for speaker in &transcript.speakers {
        lines.push(speaker_legend(speaker, locale));
    }
    if !transcript.speakers.is_empty() {
        lines.push(String::new());
    }

    lines.push(format!("## {}", labels.transcript));
    lines.push(String::new());
    let mut first_block = true;
    for segment in &transcript.segments {
        if !first_block {
            lines.push(String::new());
        }
        first_block = false;
        lines.extend(segment_block(segment, locale));
    }

    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    let mut rendered = lines.join("\n");
    rendered.push('\n');
    rendered
}

/// Format a non-negative millisecond offset as `HH:MM:SS`.
///
/// Hours intentionally may exceed 99; minutes and seconds always use two
/// digits.
pub fn render_timestamp(milliseconds: i64) -> String {
    let total_seconds = milliseconds.max(0) / 1_000;
    let hours = total_seconds / 3_600;
    let minutes = (total_seconds % 3_600) / 60;
    let seconds = total_seconds % 60;
    format!("{hours:02}:{minutes:02}:{seconds:02}")
}

/// Collapse every run of whitespace or control characters into one space.
pub fn collapse_whitespace(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut pending_space = false;
    for character in text.chars() {
        if character.is_whitespace() || character.is_control() {
            pending_space = true;
            continue;
        }
        if pending_space && !result.is_empty() {
            result.push(' ');
        }
        pending_space = false;
        result.push(character);
    }
    result
}

/// Escape characters that would otherwise change Markdown structure.
pub fn escape_markdown(text: &str) -> String {
    let collapsed = collapse_whitespace(text);
    let mut escaped = String::with_capacity(collapsed.len());
    for character in collapsed.chars() {
        if matches!(
            character,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|'
        ) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

fn speaker_legend(speaker: &SpeakerExport, locale: ExportLocale) -> String {
    let display = speaker_display_name(speaker, locale);
    if let Some(id) = speaker.id.as_deref() {
        if speaker.name.is_some() {
            format!("- `{}` — {} (`{id}`)", speaker.local_label, display)
        } else {
            format!("- `{}` — `{id}`", speaker.local_label)
        }
    } else {
        format!("- `{}` — {display}", speaker.local_label)
    }
}

fn segment_block(segment: &SegmentExport, locale: ExportLocale) -> Vec<String> {
    let labels = Labels::for_locale(locale);
    let mut lines = Vec::new();
    let timestamp = render_timestamp(segment.start_ms);

    if segment.status == SegmentStatus::Unintelligible {
        lines.push(format!("[{timestamp}] {}", labels.unintelligible));
        return lines;
    }

    let mut entries = Vec::new();
    let mut below_threshold = false;
    for speaker in &segment.speakers {
        let Some(name) = attributed_name(speaker) else {
            continue;
        };
        let similarity = speaker
            .similarity
            .map(|score| {
                format!(
                    " · {}",
                    labels.similarity.replace("{value}", &format!("{score:.2}"))
                )
            })
            .unwrap_or_default();
        below_threshold |= speaker.below_threshold;
        entries.push(format!("{name}{similarity}"));
    }

    let mut header = if entries.is_empty() {
        let best = segment
            .speakers
            .iter()
            .filter_map(|speaker| speaker.similarity)
            .fold(None, |best: Option<f64>, value| {
                Some(best.map_or(value, |current| current.max(value)))
            });
        let similarity = best
            .map(|score| {
                format!(
                    " · {}",
                    labels.similarity.replace("{value}", &format!("{score:.2}"))
                )
            })
            .unwrap_or_default();
        format!("{}{similarity}", labels.unknown_speaker)
    } else {
        entries.join(" + ")
    };

    if segment.overlap && !entries.is_empty() {
        header.push_str(" · ");
        header.push_str(labels.overlap);
    }
    if below_threshold {
        header.push_str(" · ");
        header.push_str(labels.below_threshold);
    }
    lines.push(format!("[{timestamp}] {header}"));

    let text = escape_markdown(&segment.text);
    if !text.is_empty() {
        lines.push(text);
    }
    lines
}

fn attributed_name(speaker: &super::transcript::SegmentSpeakerExport) -> Option<String> {
    if let Some(name) = speaker.name.as_deref() {
        let escaped = escape_markdown(name);
        if !escaped.is_empty() {
            return Some(escaped);
        }
    }
    speaker
        .person_id
        .as_deref()
        .map(escape_markdown)
        .filter(|value| !value.is_empty())
}

fn speaker_display_name(speaker: &SpeakerExport, locale: ExportLocale) -> String {
    if let Some(name) = speaker.name.as_deref() {
        let escaped = escape_markdown(name);
        if !escaped.is_empty() {
            return escaped;
        }
    }
    if let Some(id) = speaker.id.as_deref() {
        return escape_markdown(id);
    }
    unknown_speaker(speaker, locale)
}

fn unknown_speaker(speaker: &SpeakerExport, locale: ExportLocale) -> String {
    let labels = Labels::for_locale(locale);
    format!("{} ({})", labels.unknown_speaker, speaker.local_label)
}

struct Labels {
    untitled: &'static str,
    meeting: &'static str,
    date: &'static str,
    duration: &'static str,
    language: &'static str,
    speakers: &'static str,
    transcript: &'static str,
    unknown_speaker: &'static str,
    unintelligible: &'static str,
    similarity: &'static str,
    overlap: &'static str,
    below_threshold: &'static str,
    empty: &'static str,
}

impl Labels {
    const fn for_locale(locale: ExportLocale) -> Self {
        match locale {
            ExportLocale::Ru => Self {
                untitled: "Без названия",
                meeting: "Встреча",
                date: "Дата",
                duration: "Длительность",
                language: "Язык",
                speakers: "Спикеры",
                transcript: "Транскрипт",
                unknown_speaker: "Не определён",
                unintelligible: "Не разборчиво",
                similarity: "сходство {value}",
                overlap: "одновременно",
                below_threshold: "ниже порога, может быть ошибочно",
                empty: "—",
            },
            ExportLocale::En => Self {
                untitled: "Untitled",
                meeting: "Meeting",
                date: "Date",
                duration: "Duration",
                language: "Language",
                speakers: "Speakers",
                transcript: "Transcript",
                unknown_speaker: "Unidentified speaker",
                unintelligible: "Unintelligible",
                similarity: "similarity {value}",
                overlap: "simultaneous",
                below_threshold: "below threshold, may be wrong",
                empty: "—",
            },
        }
    }
}
