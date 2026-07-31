//! Dataset storage + range filtering + chart aggregation.
//!
//! The CLI pre-aggregates everything into per-day [`DayRecordJson`]s; the WASM
//! keeps them in memory and derives every chart series from the range slice.

use chrono::{Datelike, Duration, NaiveDate};
use tracker_core::{note_name, DashboardData, DayRecordJson, MIDI_MIN};

/// Practice seconds -> rounded minutes (matches the previous JS charts).
fn minutes(secs: f64) -> f64 {
    (secs / 60.0).round()
}

#[derive(Debug, Clone, Default)]
pub struct RangeStats {
    /// Practice minutes per hour of day (0..24).
    pub time_of_day: [f64; 24],
    /// Practice minutes per weekday, Monday = 0.
    pub day_of_week: [f64; 7],
    /// Punchcard grid: minutes at weekday `r` (Monday = 0), hour `h`.
    pub punchcard: [[f64; 24]; 7],
    /// Sorted (week-start ISO, minutes) — every week present in the range.
    pub weekly: Vec<(String, f64)>,
    /// Top-10 (note name, hit count) sorted descending.
    pub top_notes: Vec<(String, u64)>,
    /// Per-week per-key hit counts, chronologically sorted. `[u64; 88]` is
    /// indexed by `midi - MIDI_MIN` (21..=108).
    pub key_weeks: Vec<(String, [u64; 88])>,
}

pub struct Dataset {
    records: Vec<DayRecordJson>,
    range: (String, String),
    filtered: Vec<usize>,
}

impl Dataset {
    pub fn from_json(data_json: &str) -> Result<Self, String> {
        let data: DashboardData = serde_json::from_str(data_json).map_err(|e| e.to_string())?;
        Ok(Self {
            records: data.records,
            range: ("1970-01-01".into(), "9999-12-31".into()),
            filtered: Vec::new(),
        })
    }

    /// Recompute the range filter (inclusive, ISO dates compare lexically).
    pub fn set_range(&mut self, start: String, end: String) {
        self.range = (start.clone(), end.clone());
        self.filtered = self
            .records
            .iter()
            .enumerate()
            .filter(|(_, r)| r.d >= start && r.d <= end)
            .map(|(i, _)| i)
            .collect();
    }

    pub fn filtered(&self) -> impl Iterator<Item = &DayRecordJson> {
        self.filtered.iter().map(|&i| &self.records[i])
    }

    pub fn all(&self) -> impl Iterator<Item = &DayRecordJson> {
        self.records.iter()
    }

    /// Chart series for the currently selected range.
    pub fn range_stats(&self) -> RangeStats {
        aggregate(self.filtered())
    }

    /// Monthly practice minutes over ALL records (the monthly chart is
    /// intentionally all-time, independent of the timeframe selection).
    pub fn monthly(&self) -> Vec<(String, f64)> {
        let mut months: Vec<(String, f64)> = Vec::new();
        for r in self.all() {
            let key = r.d[..7].to_string();
            match months.last_mut() {
                Some((k, v)) if *k == key => *v += r.secs as f64,
                _ => months.push((key, r.secs as f64)),
            }
        }
        months.into_iter().map(|(m, s)| (m, minutes(s))).collect()
    }

    /// Per-day practice minutes over ALL records, sorted by date (calendar).
    pub fn daily_minutes(&self) -> Vec<(String, f64)> {
        self.all()
            .map(|r| (r.d.clone(), minutes(r.secs as f64)))
            .collect()
    }
}

/// Aggregate all per-range series from daily records.
pub fn aggregate<'a>(records: impl Iterator<Item = &'a DayRecordJson>) -> RangeStats {
    let mut stats = RangeStats::default();
    let mut weeks: Vec<(String, f64)> = Vec::new();
    let mut key_weeks: Vec<(String, [u64; 88])> = Vec::new();
    let mut hits = vec![0u64; 88];

    for r in records {
        for (h, secs) in r.hr.iter().enumerate() {
            stats.time_of_day[h] += *secs as f64;
        }
        let date = parse_date(&r.d);
        let dow = date.weekday().num_days_from_monday() as usize;
        stats.day_of_week[dow] += r.secs as f64;
        for (h, secs) in r.hr.iter().enumerate() {
            stats.punchcard[dow][h] += *secs as f64;
        }

        let week_start = date - Duration::days(dow as i64);
        let key = week_start.format("%Y-%m-%d").to_string();
        match weeks.last_mut() {
            Some((k, v)) if *k == key => *v += r.secs as f64,
            _ => weeks.push((key.clone(), r.secs as f64)),
        }
        match key_weeks.last_mut() {
            Some((k, arr)) if *k == key => {
                for (i, h) in r.hits.iter().enumerate() {
                    arr[i] += *h as u64;
                }
            }
            _ => {
                let mut arr = [0u64; 88];
                for (i, h) in r.hits.iter().enumerate() {
                    arr[i] += *h as u64;
                }
                key_weeks.push((key, arr));
            }
        }

        for (i, h) in r.hits.iter().enumerate() {
            hits[i] += *h as u64;
        }
    }

    stats.time_of_day.iter_mut().for_each(|v| *v = minutes(*v));
    stats.day_of_week.iter_mut().for_each(|v| *v = minutes(*v));
    stats.punchcard.iter_mut().for_each(|row| {
        row.iter_mut().for_each(|v| *v = minutes(*v));
    });
    stats.weekly = weeks.into_iter().map(|(k, v)| (k, minutes(v))).collect();
    stats.key_weeks = key_weeks;

    let mut ranked: Vec<(u8, u64)> = hits
        .iter()
        .enumerate()
        .map(|(i, &c)| (MIDI_MIN + i as u8, c))
        .filter(|(_, c)| *c > 0)
        .collect();
    ranked.sort_by_key(|&(_, c)| std::cmp::Reverse(c));
    stats.top_notes = ranked
        .iter()
        .take(10)
        .map(|(n, c)| (note_name(*n), *c))
        .collect();

    stats
}

fn parse_date(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .unwrap_or_else(|_| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap())
}
