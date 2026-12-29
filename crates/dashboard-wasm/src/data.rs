//! Dataset storage + range filtering + chart aggregation.
//!
//! The CLI pre-aggregates everything into per-day [`DayRecordJson`]s; the WASM
//! keeps them in memory and derives every chart series from the range slice.

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate};
use tracker_core::{
    note_index, note_name, DashboardData, DayRecordJson, SessionRecordJson, MIDI_MIN,
};

/// Practice seconds -> minutes. Kept at full precision so key-filtered series
/// (even rarely-played keys with only seconds of attributable practice) keep
/// their real magnitude instead of collapsing to 0 when rounded; `fmt_time`
/// handles the display.
fn minutes(secs: f64) -> f64 {
    secs / 60.0
}

#[derive(Debug, Clone)]
pub struct RangeStats {
    /// Practice minutes per hour of day (0..24).
    pub time_of_day: [f64; 24],
    /// Practice minutes per weekday, Monday = 0.
    pub day_of_week: [f64; 7],
    /// Punchcard grid: minutes at weekday `r` (Monday = 0), hour `h`.
    pub punchcard: [[f64; 24]; 7],
    /// Sorted (week-start ISO, minutes) — every week present in the range.
    pub weekly: Vec<(String, f64)>,
    /// Weekly notes played within the range, aligned with [`RangeStats::weekly`]
    /// (same week keys and order).
    pub weekly_notes: Vec<(String, u64)>,
    /// Practice minutes per practice day within the range (key-filter aware),
    /// chronological. Feeds the cumulative charts' day granularity (fullscreen).
    pub daily: Vec<(String, f64)>,
    /// Notes played per practice day within the range, aligned with
    /// [`RangeStats::daily`].
    pub daily_notes: Vec<(String, u64)>,
    /// Per-week per-key practice minutes within the range, chronological.
    /// `[f64; 88]` is indexed by `midi - MIDI_MIN`. Unfiltered (all keys).
    pub key_weeks_minutes: Vec<(String, [f64; 88])>,
    /// Per-day per-key practice minutes within the range, chronological.
    /// Unfiltered (all keys).
    pub key_days_minutes: Vec<(String, [f64; 88])>,
    /// Top-10 (note name, hit count) sorted descending.
    pub top_notes: Vec<(String, u64)>,
    /// Per-week per-key hit counts, chronologically sorted. `[u64; 88]` is
    /// indexed by `midi - MIDI_MIN` (21..=108).
    pub key_weeks: Vec<(String, [u64; 88])>,
    /// Total hits per key over the range.
    pub hits: [u64; 88],
    /// Average velocity per key over the range (0 where unplayed).
    pub velocity: [f64; 88],
}

impl Default for RangeStats {
    fn default() -> Self {
        RangeStats {
            time_of_day: [0.0; 24],
            day_of_week: [0.0; 7],
            punchcard: [[0.0; 24]; 7],
            weekly: Vec::new(),
            weekly_notes: Vec::new(),
            daily: Vec::new(),
            daily_notes: Vec::new(),
            key_weeks_minutes: Vec::new(),
            key_days_minutes: Vec::new(),
            top_notes: Vec::new(),
            key_weeks: Vec::new(),
            hits: [0u64; 88],
            velocity: [0.0; 88],
        }
    }
}

pub struct Dataset {
    records: Vec<DayRecordJson>,
    sessions: Vec<SessionRecordJson>,
    range: (String, String),
    filtered: Vec<usize>,
    key: Option<u8>,
}

impl Dataset {
    pub fn from_json(data_json: &str) -> Result<Self, String> {
        let data: DashboardData = serde_json::from_str(data_json).map_err(|e| e.to_string())?;
        let filtered = (0..data.records.len()).collect();
        Ok(Self {
            records: data.records,
            sessions: data.sessions,
            range: ("1970-01-01".into(), "9999-12-31".into()),
            filtered,
            key: None,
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

    /// Sessions whose start date falls inside the current range.
    pub fn sessions_in_range(&self) -> impl Iterator<Item = &SessionRecordJson> {
        let (s, e) = (&self.range.0, &self.range.1);
        self.sessions.iter().filter(move |x| &x.d >= s && &x.d <= e)
    }

    /// The currently selected inclusive range (ISO date strings).
    pub fn range(&self) -> &(String, String) {
        &self.range
    }

    /// Activate a key cross-filter. Every derived series is then re-scaled so
    /// that only the practice attributable to this MIDI key is counted.
    pub fn set_key_filter(&mut self, midi: u8) {
        self.key = Some(midi);
    }

    /// Remove any active key cross-filter.
    pub fn clear_key_filter(&mut self) {
        self.key = None;
    }

    /// Fraction of `r`'s practice attributable to the filtered key, or `1.0`
    /// when no filter is active. Uses the key's share of the day's hits as an
    /// approximation (per-key seconds are not stored).
    pub fn share(&self, r: &DayRecordJson) -> f64 {
        key_share(r, self.key)
    }

    /// Weekly practice minutes within the range (scaled by the key filter),
    /// newest-first, capped at `limit` weeks, as (week-start ISO, minutes).
    /// Feeds the hero sparkline.
    pub fn weekly_points(&self, limit: usize) -> Vec<(String, f64)> {
        let mut weeks: Vec<(String, f64)> = Vec::new();
        for r in self.filtered() {
            let date = parse_date(&r.d);
            let dow = date.weekday().num_days_from_monday() as i64;
            let key = (date - Duration::days(dow)).format("%Y-%m-%d").to_string();
            let v = r.secs as f64 * self.share(r);
            match weeks.last_mut() {
                Some((k, acc)) if *k == key => *acc += v,
                _ => weeks.push((key, v)),
            }
        }
        weeks
            .iter()
            .rev()
            .take(limit)
            .map(|(k, v)| (k.clone(), minutes(*v)))
            .collect()
    }

    /// Chart series for the currently selected range (key-filter aware).
    pub fn range_stats(&self) -> RangeStats {
        aggregate(self.filtered(), self.key)
    }

    /// Per-day practice minutes, scaled by the key filter. Feeds the calendar
    /// so its colors reflect only the filtered key's practice.
    pub fn calendar_minutes(&self) -> Vec<(String, f64)> {
        self.all()
            .map(|r| (r.d.clone(), minutes(r.secs as f64 * self.share(r))))
            .collect()
    }

    /// Session lengths (seconds) within the range, scaled by each day's key
    /// share. Sessions on days with no practice attributable to the key are
    /// dropped; survivors are clamped to at least 1 second so a rare key still
    /// shows up in the session-length histogram. Feeds the histogram.
    pub fn sessions_secs_for_key(&self) -> Vec<u32> {
        let shares: HashMap<&str, f64> = self
            .records
            .iter()
            .map(|r| (r.d.as_str(), self.share(r)))
            .collect();
        self.sessions_in_range()
            .filter_map(|s| {
                let share = shares.get(s.d.as_str()).copied().unwrap_or(0.0);
                if share <= 0.0 {
                    None
                } else {
                    Some(((s.secs as f64) * share).round().max(1.0) as u32)
                }
            })
            .collect()
    }

    /// Monthly practice minutes over ALL records (the monthly chart is
    /// intentionally all-time, independent of the timeframe selection).
    pub fn monthly(&self) -> Vec<(String, f64)> {
        let mut months: Vec<(String, f64)> = Vec::new();
        for r in self.all() {
            let key = r.d.get(..7).unwrap_or(&r.d).to_string();
            match months.last_mut() {
                Some((k, v)) if *k == key => *v += r.secs as f64,
                _ => months.push((key, r.secs as f64)),
            }
        }
        months.into_iter().map(|(m, s)| (m, minutes(s))).collect()
    }
}

/// Aggregate all per-range series from daily records. When `key` is set, each
/// day's practice is attributed to that key by its share of the day's hits.
pub fn aggregate<'a>(
    records: impl Iterator<Item = &'a DayRecordJson>,
    key: Option<u8>,
) -> RangeStats {
    let mut stats = RangeStats::default();
    let mut weeks: Vec<(String, f64, u64)> = Vec::new();
    let mut key_weeks: Vec<(String, [u64; 88])> = Vec::new();
    let mut key_weeks_min: Vec<(String, [f64; 88])> = Vec::new();
    let mut hits = [0u64; 88];
    let mut vel_sums = [0u64; 88];

    for r in records {
        let total_hits: u64 = r.hits.iter().map(|&h| h as u64).sum();
        let share = key_share(r, key);

        for (h, secs) in r.hr.iter().enumerate() {
            stats.time_of_day[h] += *secs as f64 * share;
        }
        let date = parse_date(&r.d);
        let dow = date.weekday().num_days_from_monday() as usize;
        stats.day_of_week[dow] += r.secs as f64 * share;
        for (h, secs) in r.hr.iter().enumerate() {
            stats.punchcard[dow][h] += *secs as f64 * share;
        }

        // Notes attributable to this day: all hits without a key filter, or
        // just the filtered key's hits when one is active.
        let notes_attr: u64 = match key {
            None => total_hits,
            Some(k) => note_index(k)
                .and_then(|idx| r.hits.get(idx))
                .copied()
                .unwrap_or(0) as u64,
        };
        // Per-key practice minutes for this day (all keys, unfiltered) via the
        // day-share approximation — the cumulative-per-key chart always shows
        // every key regardless of the active filter.
        let day_min = minutes(r.secs as f64);
        let mut kmin = [0.0f64; 88];
        if total_hits > 0 {
            for (i, h) in r.hits.iter().enumerate() {
                kmin[i] = day_min * (*h as f64 / total_hits as f64);
            }
        }

        // Daily series (the cumulative charts switch to these in fullscreen).
        stats.daily.push((r.d.clone(), day_min * share));
        stats.daily_notes.push((r.d.clone(), notes_attr));
        stats.key_days_minutes.push((r.d.clone(), kmin));

        let week_start = date - Duration::days(dow as i64);
        let week_key = week_start.format("%Y-%m-%d").to_string();
        match weeks.last_mut() {
            Some((k, v, n)) if *k == week_key => {
                *v += r.secs as f64 * share;
                *n += notes_attr;
            }
            _ => weeks.push((week_key.clone(), r.secs as f64 * share, notes_attr)),
        }
        match key_weeks_min.last_mut() {
            Some((k, arr)) if *k == week_key => {
                for (i, v) in kmin.iter().enumerate() {
                    arr[i] += *v;
                }
            }
            _ => key_weeks_min.push((week_key.clone(), kmin)),
        }
        match key_weeks.last_mut() {
            Some((k, arr)) if *k == week_key => {
                for (i, h) in r.hits.iter().enumerate() {
                    arr[i] += *h as u64;
                }
            }
            _ => {
                let mut arr = [0u64; 88];
                for (i, h) in r.hits.iter().enumerate() {
                    arr[i] += *h as u64;
                }
                key_weeks.push((week_key, arr));
            }
        }

        for (i, h) in r.hits.iter().enumerate() {
            hits[i] += *h as u64;
        }
        for (i, v) in r.vel.iter().enumerate() {
            vel_sums[i] += *v as u64;
        }
    }

    stats.hits = hits;
    stats.velocity = hits
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            if c > 0 {
                vel_sums[i] as f64 / c as f64
            } else {
                0.0
            }
        })
        .collect::<Vec<f64>>()
        .try_into()
        .unwrap_or([0.0; 88]);

    stats.time_of_day.iter_mut().for_each(|v| *v = minutes(*v));
    stats.day_of_week.iter_mut().for_each(|v| *v = minutes(*v));
    stats.punchcard.iter_mut().for_each(|row| {
        row.iter_mut().for_each(|v| *v = minutes(*v));
    });
    stats.weekly = weeks
        .iter()
        .map(|(k, v, _)| (k.clone(), minutes(*v)))
        .collect();
    stats.weekly_notes = weeks.iter().map(|(k, _, n)| (k.clone(), *n)).collect();
    stats.key_weeks = key_weeks;
    stats.key_weeks_minutes = key_weeks_min;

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

/// Fraction of a day's practice attributable to `key`, or `1.0` when no key
/// filter is active. Invalid/out-of-range keys attribute nothing.
fn key_share(r: &DayRecordJson, key: Option<u8>) -> f64 {
    let Some(k) = key else { return 1.0 };
    let total: u64 = r.hits.iter().map(|&h| h as u64).sum();
    if total == 0 {
        return 0.0;
    }
    note_index(k)
        .and_then(|idx| r.hits.get(idx))
        .copied()
        .unwrap_or(0) as f64
        / total as f64
}

fn parse_date(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .unwrap_or_else(|_| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(d: &str, secs: u32, hour: usize, notes: &[(u8, u32, u32)]) -> serde_json::Value {
        let mut hits = vec![0u32; 88];
        let mut vel = vec![0u32; 88];
        for &(midi, count, avg_vel) in notes {
            let idx = note_index(midi).unwrap();
            hits[idx] = count;
            vel[idx] = count * avg_vel;
        }
        let mut hr = vec![0u32; 24];
        hr[hour] = secs;
        serde_json::json!({
            "d": d,
            "secs": secs,
            "sessions": 1,
            "max": secs,
            "notes": hits.iter().sum::<u32>(),
            "hits": hits,
            "vel": vel,
            "hr": hr,
        })
    }

    fn dataset() -> Dataset {
        let data = serde_json::json!({
            "generated_at": "2026-04-06 12:00:00",
            "records": [
                day("2026-04-02", 120, 10, &[(60, 3, 100), (72, 1, 80)]),
                day("2026-04-06", 60, 11, &[(60, 1, 90)]),
            ],
            "sessions": [
                { "d": "2026-04-02", "start_secs": 36000, "secs": 120, "notes": 4 },
                { "d": "2026-04-06", "start_secs": 39600, "secs": 60, "notes": 1 },
            ],
        });
        Dataset::from_json(&data.to_string()).unwrap()
    }

    #[test]
    fn aggregates_unfiltered_series() {
        let ds = dataset();
        let stats = ds.range_stats();
        assert_eq!(stats.time_of_day[10], 2.0);
        assert_eq!(stats.time_of_day[11], 1.0);
        assert_eq!(stats.day_of_week[3], 2.0); // Thursday
        assert_eq!(stats.day_of_week[0], 1.0); // Monday
        assert_eq!(
            stats.weekly,
            vec![
                ("2026-03-30".to_string(), 2.0),
                ("2026-04-06".to_string(), 1.0)
            ]
        );
        assert_eq!(
            stats.weekly_notes,
            vec![("2026-03-30".to_string(), 4), ("2026-04-06".to_string(), 1)]
        );
        assert_eq!(
            stats.top_notes,
            vec![("C4".to_string(), 4), ("C5".to_string(), 1)]
        );
        assert_eq!(stats.velocity[note_index(60).unwrap()], 97.5);
        assert_eq!(stats.velocity[note_index(72).unwrap()], 80.0);
        assert_eq!(ds.sessions_secs_for_key(), vec![120, 60]);
        assert_eq!(ds.monthly(), vec![("2026-04".to_string(), 3.0)]);
    }

    #[test]
    fn key_filter_scales_by_daily_hit_share() {
        let mut ds = dataset();
        ds.set_key_filter(60);
        let stats = ds.range_stats();
        assert_eq!(stats.time_of_day[10], 1.5); // 120s * 3/4
        assert_eq!(stats.time_of_day[11], 1.0); // 60s * 1/1
        assert_eq!(stats.weekly[0].1, 1.5);
        assert_eq!(stats.weekly_notes[0].1, 3);
        assert_eq!(
            stats.daily,
            vec![
                ("2026-04-02".to_string(), 1.5),
                ("2026-04-06".to_string(), 1.0)
            ]
        );
        assert_eq!(
            stats.daily_notes,
            vec![("2026-04-02".to_string(), 3), ("2026-04-06".to_string(), 1)]
        );
        assert_eq!(
            ds.calendar_minutes(),
            vec![
                ("2026-04-02".to_string(), 1.5),
                ("2026-04-06".to_string(), 1.0)
            ]
        );
        assert_eq!(ds.sessions_secs_for_key(), vec![90, 60]);
        // The per-key cumulative series stays unfiltered.
        assert_eq!(stats.key_weeks[0].1[note_index(72).unwrap()], 1);
        assert_eq!(stats.hits[note_index(72).unwrap()], 1);
    }

    #[test]
    fn range_and_key_filter_change_derived_series() {
        let mut ds = dataset();
        ds.set_range("2026-04-02".into(), "2026-04-02".into());
        assert_eq!(ds.range_stats().weekly.len(), 1);
        assert_eq!(ds.sessions_secs_for_key(), vec![120]);
        ds.set_key_filter(72);
        assert_eq!(ds.sessions_secs_for_key(), vec![30]); // 120s * 1/4
        ds.clear_key_filter();
        assert_eq!(ds.sessions_secs_for_key(), vec![120]);
    }

    #[test]
    fn invalid_key_matches_nothing() {
        let mut ds = dataset();
        ds.set_key_filter(10);
        assert_eq!(ds.share(ds.all().next().unwrap()), 0.0);
        assert!(ds.sessions_secs_for_key().is_empty());
        let stats = ds.range_stats();
        assert_eq!(stats.time_of_day.iter().sum::<f64>(), 0.0);
        assert_eq!(
            stats.top_notes,
            vec![("C4".to_string(), 4), ("C5".to_string(), 1)]
        );
    }
}
