use std::collections::HashMap;

use chrono::{Duration, NaiveDate, Timelike};

use crate::model::{DayRecord, NoteData, QuickStats, SessionMeta, SessionRecord, NUM_KEYS};

/// Accumulator that merges parsed sessions into per-day [`DayRecord`]s.
#[derive(Default)]
pub struct Ingest {
    days: HashMap<NaiveDate, DayAcc>,
    sessions: Vec<SessionRecord>,
}

#[derive(Clone)]
struct DayAcc {
    duration: u64,
    sessions: u32,
    max_session: u32,
    notes: u64,
    hits: Vec<u32>,
    vel_sums: Vec<u32>,
    hour_buckets: Vec<u64>,
}

impl Default for DayAcc {
    fn default() -> Self {
        DayAcc {
            duration: 0,
            sessions: 0,
            max_session: 0,
            notes: 0,
            hits: vec![0; NUM_KEYS],
            vel_sums: vec![0; NUM_KEYS],
            hour_buckets: vec![0; 24],
        }
    }
}

impl Ingest {
    pub fn new() -> Self {
        Ingest::default()
    }

    /// Ingest one parsed session. Session-level aggregates (count, max
    /// duration, note data) are attributed to the session's start date; the
    /// practice duration is attributed hour-by-hour to each chunk's date so
    /// sessions crossing midnight split across both days.
    pub fn add(&mut self, meta: &SessionMeta, data: &NoteData) {
        {
            let day = self.days.entry(meta.start.date()).or_default();
            day.sessions += 1;
            day.max_session = day
                .max_session
                .max((meta.end - meta.start).num_seconds().max(0) as u32);
            day.notes += data.total_hits();
            for (i, &h) in data.hits.iter().enumerate() {
                day.hits[i] += h;
            }
            for (i, &v) in data.vel_sums.iter().enumerate() {
                day.vel_sums[i] += v;
            }
        }
        self.sessions.push(SessionRecord {
            start: meta.start,
            end: meta.end,
            notes: meta.notes,
        });

        let mut curr = meta.start;
        while curr < meta.end {
            let next_hour = curr
                .date()
                .and_hms_opt(curr.hour(), 0, 0)
                .expect("valid hour boundary")
                + Duration::hours(1);
            let chunk_end = meta.end.min(next_hour);
            let secs = (chunk_end - curr).num_seconds().max(0) as u64;
            let acc = self.days.entry(curr.date()).or_default();
            acc.duration += secs;
            acc.hour_buckets[curr.hour() as usize] += secs;
            curr = chunk_end;
        }
    }

    /// Finalize into chronologically sorted daily records.
    pub fn finish(mut self) -> Vec<DayRecord> {
        self.sessions.sort_by_key(|s| (s.start, s.end, s.notes));
        let mut by_date: HashMap<NaiveDate, Vec<SessionRecord>> = HashMap::new();
        for s in &self.sessions {
            by_date.entry(s.start.date()).or_default().push(*s);
        }

        let mut days: Vec<(NaiveDate, DayAcc)> = self.days.into_iter().collect();
        days.sort_by_key(|(date, _)| *date);
        days.into_iter()
            .map(|(date, acc)| DayRecord {
                date,
                duration: acc.duration,
                sessions: acc.sessions,
                max_session: acc.max_session,
                notes: acc.notes,
                hits: acc.hits,
                vel_sums: acc.vel_sums,
                hour_buckets: acc.hour_buckets,
                session_records: by_date.remove(&date).unwrap_or_default(),
            })
            .collect()
    }
}

/// Aggregate [`QuickStats`] over `records` whose date lies in `[start, end]`.
pub fn quick_stats(records: &[DayRecord], start: NaiveDate, end: NaiveDate) -> QuickStats {
    let mut stats = QuickStats::default();
    for r in records {
        if start <= r.date && r.date <= end {
            stats.practice_time += r.duration;
            stats.sessions += r.sessions;
            stats.active_days += 1;
            stats.max_session = stats.max_session.max(r.max_session);
            stats.total_notes += r.notes;
        }
    }
    stats
}

/// Compute `(current_streak, longest_streak)` in days over a set of practice
/// dates, relative to `today`. Matches the original JavaScript semantics: the
/// longest run of consecutive practice days, and the run ending on the most
/// recent practice day if it was today or yesterday.
pub fn streaks(records: &[DayRecord], today: NaiveDate) -> (u32, u32) {
    streak_over_dates(&records.iter().map(|r| r.date).collect::<Vec<_>>(), today)
}

/// Streak over an arbitrary set of dates (not necessarily a `DayRecord` slice),
/// e.g. the days inside a custom date range.
pub fn streak_over_dates(dates: &[NaiveDate], today: NaiveDate) -> (u32, u32) {
    let mut dates: Vec<NaiveDate> = dates.to_vec();
    dates.sort();
    dates.dedup();
    if dates.is_empty() {
        return (0, 0);
    }

    let mut longest = 1u32;
    let mut run = 1u32;
    for pair in dates.windows(2) {
        if (pair[1] - pair[0]).num_days() == 1 {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 1;
        }
    }

    let last = dates[dates.len() - 1];
    let mut current = 0u32;
    if (today - last).num_days() <= 1 {
        current = 1;
        for i in (1..dates.len()).rev() {
            if (dates[i] - dates[i - 1]).num_days() == 1 {
                current += 1;
            } else {
                break;
            }
        }
    }

    (current, longest)
}

#[cfg(test)]
mod tests {
    use super::{quick_stats, streak_over_dates, streaks, Ingest};
    use crate::model::{note_index, NoteData, SessionMeta};
    use chrono::{NaiveDate, NaiveDateTime};

    fn ndt(y: i32, m: u32, d: u32, h: u32, min: u32, sec: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, sec)
            .unwrap()
    }

    fn session(start: NaiveDateTime, end: NaiveDateTime, notes: u32) -> SessionMeta {
        SessionMeta { start, end, notes }
    }

    fn data(entries: &[(u8, u32)]) -> NoteData {
        let mut d = NoteData::new();
        for (note, count) in entries {
            d.hits[note_index(*note).unwrap()] = *count;
            d.vel_sums[note_index(*note).unwrap()] += *count * 100;
        }
        d
    }

    #[test]
    fn merges_sessions_by_day() {
        let mut ingest = Ingest::new();
        ingest.add(
            &session(ndt(2026, 4, 2, 19, 53, 0), ndt(2026, 4, 2, 19, 54, 0), 2),
            &data(&[(60, 2)]),
        );
        ingest.add(
            &session(ndt(2026, 4, 2, 20, 0, 0), ndt(2026, 4, 2, 20, 0, 30), 1),
            &data(&[(72, 1)]),
        );
        ingest.add(
            &session(ndt(2026, 4, 3, 8, 0, 0), ndt(2026, 4, 3, 8, 1, 0), 3),
            &data(&[(60, 3)]),
        );

        let records = ingest.finish();
        assert_eq!(records.len(), 2);

        assert_eq!(
            records[0].date,
            NaiveDate::from_ymd_opt(2026, 4, 2).unwrap()
        );
        assert_eq!(records[0].duration, 90);
        assert_eq!(records[0].sessions, 2);
        assert_eq!(records[0].max_session, 60);
        assert_eq!(records[0].notes, 3);
        assert_eq!(records[0].hits[60 - 21], 2);
        assert_eq!(records[0].hits[72 - 21], 1);
        assert_eq!(records[0].hour_buckets[19], 60);
        assert_eq!(records[0].hour_buckets[20], 30);

        assert_eq!(
            records[1].date,
            NaiveDate::from_ymd_opt(2026, 4, 3).unwrap()
        );
        assert_eq!(records[1].duration, 60);
        assert_eq!(records[1].sessions, 1);
        assert_eq!(records[1].hour_buckets[8], 60);
    }

    #[test]
    fn splits_sessions_across_hour_boundaries() {
        let mut ingest = Ingest::new();
        ingest.add(
            &session(ndt(2026, 4, 2, 19, 59, 0), ndt(2026, 4, 2, 20, 1, 0), 2),
            &data(&[(60, 2)]),
        );
        let records = ingest.finish();
        assert_eq!(records[0].duration, 120);
        assert_eq!(records[0].hour_buckets[19], 60);
        assert_eq!(records[0].hour_buckets[20], 60);
        assert_eq!(records[0].sessions, 1);
    }

    #[test]
    fn splits_sessions_across_midnight() {
        let mut ingest = Ingest::new();
        ingest.add(
            &session(ndt(2026, 4, 2, 23, 59, 0), ndt(2026, 4, 3, 0, 1, 0), 2),
            &data(&[(60, 2)]),
        );
        let records = ingest.finish();
        assert_eq!(records.len(), 2);
        assert_eq!(
            records[0].date,
            NaiveDate::from_ymd_opt(2026, 4, 2).unwrap()
        );
        assert_eq!(records[0].duration, 60);
        assert_eq!(records[0].hour_buckets[23], 60);
        assert_eq!(
            records[1].date,
            NaiveDate::from_ymd_opt(2026, 4, 3).unwrap()
        );
        assert_eq!(records[1].duration, 60);
        assert_eq!(records[1].hour_buckets[0], 60);
    }

    #[test]
    fn collects_session_records() {
        let mut ingest = Ingest::new();
        ingest.add(
            &session(ndt(2026, 4, 2, 19, 53, 0), ndt(2026, 4, 2, 19, 54, 0), 2),
            &data(&[(60, 2)]),
        );
        ingest.add(
            &session(ndt(2026, 4, 3, 8, 5, 0), ndt(2026, 4, 3, 8, 35, 0), 3),
            &data(&[(72, 3)]),
        );
        ingest.add(
            &session(ndt(2026, 4, 2, 23, 59, 0), ndt(2026, 4, 3, 0, 1, 0), 4),
            &data(&[(60, 4)]),
        );

        let records = ingest.finish();
        // Apr 2 has two sessions (incl. the midnight crosser, start-date attr.).
        assert_eq!(records[0].session_records.len(), 2);
        assert_eq!(records[0].session_records[0].notes, 2);
        assert_eq!(records[0].session_records[1].notes, 4);
        assert_eq!(records[1].session_records.len(), 1);

        // JSON conversion: start-attr date, seconds-from-midnight, duration.
        let data = crate::dashboard_data(&records);
        assert_eq!(data.sessions.len(), 3);
        let s = &data.sessions[0];
        assert_eq!(s.d, "2026-04-02");
        assert_eq!(s.start_secs, 19 * 3600 + 53 * 60);
        assert_eq!(s.secs, 60);
        assert_eq!(s.notes, 2);
        let mid = &data.sessions[1];
        assert_eq!(mid.d, "2026-04-02");
        assert_eq!(mid.start_secs, 23 * 3600 + 59 * 60);
        assert_eq!(mid.secs, 120);
        // Sessions are chronologically sorted by start time.
        assert_eq!(data.sessions[2].d, "2026-04-03");
    }

    #[test]
    fn quick_stats_range() {
        let mut ingest = Ingest::new();
        ingest.add(
            &session(ndt(2026, 4, 2, 19, 0, 0), ndt(2026, 4, 2, 19, 10, 0), 5),
            &data(&[(60, 5)]),
        );
        ingest.add(
            &session(ndt(2026, 4, 3, 8, 0, 0), ndt(2026, 4, 3, 8, 20, 0), 3),
            &data(&[(72, 3)]),
        );
        ingest.add(
            &session(ndt(2026, 4, 4, 8, 0, 0), ndt(2026, 4, 4, 8, 5, 0), 1),
            &data(&[(60, 1)]),
        );
        let records = ingest.finish();

        let apr2 = NaiveDate::from_ymd_opt(2026, 4, 2).unwrap();
        let apr3 = NaiveDate::from_ymd_opt(2026, 4, 3).unwrap();

        let s = quick_stats(&records, apr2, apr3);
        assert_eq!(s.practice_time, 1800);
        assert_eq!(s.sessions, 2);
        assert_eq!(s.active_days, 2);
        assert_eq!(s.max_session, 1200);
        assert_eq!(s.total_notes, 8);

        let s = quick_stats(&records, apr3, apr3);
        assert_eq!(s.practice_time, 1200);
        assert_eq!(s.sessions, 1);
        assert_eq!(s.active_days, 1);
    }

    #[test]
    fn streaks_semantics() {
        let apr2 = NaiveDate::from_ymd_opt(2026, 4, 2).unwrap();
        let apr3 = NaiveDate::from_ymd_opt(2026, 4, 3).unwrap();
        let apr5 = NaiveDate::from_ymd_opt(2026, 4, 5).unwrap();
        let apr6 = NaiveDate::from_ymd_opt(2026, 4, 6).unwrap();

        let mut ingest = Ingest::new();
        let mk = |date: NaiveDate| SessionMeta {
            start: date.and_hms_opt(12, 0, 0).unwrap(),
            end: date.and_hms_opt(12, 0, 10).unwrap(),
            notes: 1,
        };
        for d in [apr2, apr3, apr5, apr6] {
            ingest.add(&mk(d), &data(&[(60, 1)]));
        }
        let records = ingest.finish();

        // today = Apr 6 -> current streak 2 (5th+6th), longest 2
        assert_eq!(streaks(&records, apr6), (2, 2));
        // today = Apr 7 (yesterday was Apr 6) -> current 2
        let apr7 = NaiveDate::from_ymd_opt(2026, 4, 7).unwrap();
        assert_eq!(streaks(&records, apr7), (2, 2));
        // today = Apr 8 (two days since last) -> current 0
        let apr8 = NaiveDate::from_ymd_opt(2026, 4, 8).unwrap();
        assert_eq!(streaks(&records, apr8), (0, 2));
        // today = Apr 5 -> latest date is Apr 6 (future data present), so the
        // current streak counts backward from Apr 6 -> 2
        assert_eq!(streaks(&records, apr5), (2, 2));

        assert_eq!(streaks(&[], apr6), (0, 0));
    }

    #[test]
    fn streak_over_dates_subset() {
        let apr2 = NaiveDate::from_ymd_opt(2026, 4, 2).unwrap();
        let apr3 = NaiveDate::from_ymd_opt(2026, 4, 3).unwrap();
        let apr5 = NaiveDate::from_ymd_opt(2026, 4, 5).unwrap();
        let apr6 = NaiveDate::from_ymd_opt(2026, 4, 6).unwrap();

        // Full set has a 2-day run (5th+6th) and the 2nd+3rd run; a range that
        // only includes Apr 3..Apr 5 sees a broken streak (gap on the 4th).
        let mut ingest = Ingest::new();
        let mk = |date: NaiveDate| SessionMeta {
            start: date.and_hms_opt(12, 0, 0).unwrap(),
            end: date.and_hms_opt(12, 0, 10).unwrap(),
            notes: 1,
        };
        for d in [apr2, apr3, apr5, apr6] {
            ingest.add(&mk(d), &data(&[(60, 1)]));
        }

        // Apr 3..Apr 5 -> dates [3, 5], no consecutive pair -> longest 1.
        let subset = [apr3, apr5];
        assert_eq!(streak_over_dates(&subset, apr5), (1, 1));
        // Apr 2..Apr 6 -> dates [2,3,5,6] -> longest 2 (both runs), current 2
        // ending at Apr 6 with today Apr 6.
        let full = [apr2, apr3, apr5, apr6];
        assert_eq!(streak_over_dates(&full, apr6), (2, 2));
        // Empty.
        assert_eq!(streak_over_dates(&[], apr6), (0, 0));
        // Unsorted + dupes collapse to the same result.
        let messy = [apr6, apr5, apr2, apr6, apr3];
        assert_eq!(streak_over_dates(&messy, apr6), (2, 2));
    }
}
