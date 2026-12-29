use chrono::{NaiveDate, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};

/// Lowest MIDI note shown on the 88-key keyboard (A0).
pub const MIDI_MIN: u8 = 21;
/// Highest MIDI note shown on the 88-key keyboard (C8).
pub const MIDI_MAX: u8 = 108;
/// Number of keys between MIDI_MIN and MIDI_MAX inclusive.
pub const NUM_KEYS: usize = (MIDI_MAX - MIDI_MIN) as usize + 1;
/// Index offset such that note `n` maps to index `n - NOTE_OFFSET`.
pub const NOTE_OFFSET: usize = MIDI_MIN as usize;

/// Map a MIDI note number to a keyboard index in `[0, NUM_KEYS)`, or `None`
/// if it falls outside the 88-key range.
pub fn note_index(note: u8) -> Option<usize> {
    (MIDI_MIN..=MIDI_MAX)
        .contains(&note)
        .then(|| (note as usize) - NOTE_OFFSET)
}

/// Scientific pitch name for a MIDI note number, e.g. `60 -> "C4"`.
pub fn note_name(midi: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let name = NAMES[midi as usize % 12];
    let octave = (midi / 12) as i32 - 1;
    format!("{}{}", name, octave)
}

/// Per-note aggregates extracted from a MIDI file body.
///
/// Arrays are `NUM_KEYS` long, indexed by `note - MIDI_MIN`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NoteData {
    /// Number of `note_on` events per key (velocity > 0).
    pub hits: Vec<u32>,
    /// Sum of note-on velocities per key.
    pub vel_sums: Vec<u32>,
}

impl NoteData {
    pub fn new() -> Self {
        NoteData {
            hits: vec![0; NUM_KEYS],
            vel_sums: vec![0; NUM_KEYS],
        }
    }

    /// Total number of hits across all keys.
    pub fn total_hits(&self) -> u64 {
        self.hits.iter().map(|&h| h as u64).sum()
    }
}

/// Metadata parsed from a Pianoteq archive filename.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionMeta {
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub notes: u32,
}

/// A single practice session, attributed to its start date.
#[derive(Debug, Clone, Copy)]
pub struct SessionRecord {
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub notes: u32,
}

/// A single aggregated calendar day of practice.
#[derive(Debug, Clone)]
pub struct DayRecord {
    pub date: NaiveDate,
    /// Total practice seconds attributed to this date (hour-chunked, so a
    /// session crossing midnight contributes to both dates).
    pub duration: u64,
    /// Number of sessions that started on this date.
    pub sessions: u32,
    /// Longest single session that started on this date, in seconds.
    pub max_session: u32,
    /// Total notes played on this date (sum of per-key hits).
    pub notes: u64,
    /// Per-key hit counts, `NUM_KEYS` long.
    pub hits: Vec<u32>,
    /// Per-key velocity sums, `NUM_KEYS` long.
    pub vel_sums: Vec<u32>,
    /// Practice seconds per hour of day, `24` long.
    pub hour_buckets: Vec<u64>,
    /// The individual sessions that started on this date.
    pub session_records: Vec<SessionRecord>,
}

/// Aggregated metrics for a date range.
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct QuickStats {
    /// Total practice time in seconds.
    pub practice_time: u64,
    pub sessions: u32,
    pub active_days: u32,
    /// Longest single session in seconds.
    pub max_session: u32,
    pub total_notes: u64,
}

/// Compact serialized form of a [`DayRecord`] embedded in the dashboard HTML.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DayRecordJson {
    /// ISO date, e.g. `"2026-07-31"`.
    pub d: String,
    /// Practice seconds.
    pub secs: u32,
    pub sessions: u32,
    /// Longest session of the day, seconds.
    pub max: u32,
    pub notes: u32,
    /// Per-key hits, `NUM_KEYS` long.
    pub hits: Vec<u32>,
    /// Per-key velocity sums, `NUM_KEYS` long.
    pub vel: Vec<u32>,
    /// Seconds per hour of day, `24` long.
    pub hr: Vec<u32>,
}

impl From<&DayRecord> for DayRecordJson {
    fn from(r: &DayRecord) -> Self {
        DayRecordJson {
            d: r.date.format("%Y-%m-%d").to_string(),
            secs: r.duration as u32,
            sessions: r.sessions,
            max: r.max_session,
            notes: r.notes as u32,
            hits: r.hits.clone(),
            vel: r.vel_sums.clone(),
            hr: r.hour_buckets.iter().map(|&s| s as u32).collect(),
        }
    }
}

/// Compact serialized form of a single practice session, embedded in the
/// dashboard HTML for per-session views (e.g. the session-length histogram).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecordJson {
    /// Start date, ISO `YYYY-MM-DD` (the session's start date).
    pub d: String,
    /// Seconds from midnight at the session's start.
    pub start_secs: u32,
    /// Total session duration, seconds.
    pub secs: u32,
    /// Notes played in the session.
    pub notes: u32,
}

impl From<&SessionRecord> for SessionRecordJson {
    fn from(s: &SessionRecord) -> Self {
        SessionRecordJson {
            d: s.start.format("%Y-%m-%d").to_string(),
            start_secs: s.start.hour() * 3600 + s.start.minute() * 60 + s.start.second(),
            secs: (s.end - s.start).num_seconds().max(0) as u32,
            notes: s.notes,
        }
    }
}

/// The complete dataset handed to the browser (serialized to JSON and inlined
/// in the generated HTML).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardData {
    /// Local date + time the dashboard was generated.
    pub generated_at: String,
    /// Chronologically sorted daily records.
    pub records: Vec<DayRecordJson>,
    /// Every session (start-date attributed), chronologically sorted.
    pub sessions: Vec<SessionRecordJson>,
}

/// Build the browser-facing dataset from finalized daily records.
pub fn dashboard_data(records: &[DayRecord]) -> DashboardData {
    DashboardData {
        generated_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        records: records.iter().map(DayRecordJson::from).collect(),
        sessions: records
            .iter()
            .flat_map(|r| r.session_records.iter().map(SessionRecordJson::from))
            .collect(),
    }
}
