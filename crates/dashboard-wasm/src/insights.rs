//! Short, actionable summary insights derived from the current range/key filter.

use chrono::NaiveDate;
use serde::Serialize;
use tracker_core::streak_over_dates;

use crate::charts::{fmt_count, fmt_time};
use crate::data::RangeStats;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Insight {
    pub title: String,
    pub text: String,
}

impl Insight {
    fn new(title: &str, text: String) -> Self {
        Insight {
            title: title.to_string(),
            text,
        }
    }
}

const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// Build the insight cards for the currently filtered range. The stats are
/// already key-filter aware; `key_filter` is only used to avoid showing the
/// unfiltered all-keys top-note insight while a key filter is active.
pub fn build(
    stats: &RangeStats,
    sessions_secs: &[u32],
    key_filter: Option<u8>,
    today: NaiveDate,
) -> Vec<Insight> {
    let total_minutes: f64 = stats.daily.iter().map(|(_, m)| *m).sum();
    if total_minutes <= 0.0 {
        return vec![Insight::new(
            "No practice",
            "No practice in this range yet.".to_string(),
        )];
    }

    let active: Vec<(NaiveDate, f64)> = stats
        .daily
        .iter()
        .filter(|(_, m)| *m > 0.0)
        .filter_map(|(d, m)| {
            NaiveDate::parse_from_str(d, "%Y-%m-%d")
                .ok()
                .map(|date| (date, *m))
        })
        .collect();
    let active_days = active.len();
    let total_notes: u64 = stats.daily_notes.iter().map(|(_, n)| *n).sum();
    let mut out = Vec::new();

    let total_dow: f64 = stats.day_of_week.iter().sum();
    if total_dow > 0.0 {
        if let Some((idx, max)) = stats
            .day_of_week
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
        {
            if *max > 0.0 {
                let pct = (*max / total_dow * 100.0).round() as i64;
                out.push(Insight::new(
                    "Best day",
                    format!(
                        "{} leads with {} of practice ({}% of the total).",
                        WEEKDAYS[idx],
                        fmt_time(*max),
                        pct
                    ),
                ));
            }
        }
    }

    let total_tod: f64 = stats.time_of_day.iter().sum();
    if total_tod > 0.0 {
        if let Some((hour, max)) = stats
            .time_of_day
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
        {
            if *max > 0.0 {
                let pct = (*max / total_tod * 100.0).round() as i64;
                out.push(Insight::new(
                    "Peak hour",
                    format!(
                        "{:02}:00–{:02}:00 is your most active hour ({} of practice, {}%).",
                        hour,
                        hour + 1,
                        fmt_time(*max),
                        pct
                    ),
                ));
            }
        }
    }

    if let Some((week, max)) = stats.weekly.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
        if *max > 0.0 {
            out.push(Insight::new(
                "Best week",
                format!("Week of {}: {} of practice.", week, fmt_time(*max)),
            ));
        }
    }

    if let Some(&longest) = sessions_secs.iter().max() {
        if longest > 0 {
            let avg =
                sessions_secs.iter().map(|&s| s as f64).sum::<f64>() / sessions_secs.len() as f64;
            out.push(Insight::new(
                "Sessions",
                format!(
                    "{} sessions — longest {}, average {}.",
                    fmt_count(sessions_secs.len() as u64),
                    fmt_time(longest as f64 / 60.0),
                    fmt_time(avg / 60.0)
                ),
            ));
        }
    }

    if let (Some((first, _)), Some((last, _))) = (active.first(), active.last()) {
        let span = (*last - *first).num_days() + 1;
        let text = if span <= 1 {
            format!("Practiced on 1 day ({}) in this range.", first)
        } else {
            let pct = (active_days as f64 / span as f64 * 100.0).round() as i64;
            format!(
                "Practiced on {} of {} days ({}%) between {} and {}.",
                active_days, span, pct, first, last
            )
        };
        out.push(Insight::new("Consistency", text));
    }

    let dates: Vec<NaiveDate> = active.iter().map(|(d, _)| *d).collect();
    let (now, best) = streak_over_dates(&dates, today);
    if best > 0 {
        out.push(Insight::new(
            "Streak",
            format!(
                "Current streak {} day{}; best {} day{}.",
                now,
                if now == 1 { "" } else { "s" },
                best,
                if best == 1 { "" } else { "s" }
            ),
        ));
    }

    if total_notes > 0 {
        let density = total_notes as f64 / total_minutes;
        out.push(Insight::new(
            "Note density",
            format!(
                "{:.1} notes/min across {} notes.",
                density,
                fmt_count(total_notes)
            ),
        ));
    }

    if key_filter.is_none() {
        if let Some((note, hits)) = stats.top_notes.first() {
            out.push(Insight::new(
                "Top note",
                format!(
                    "{} was played most in this range ({} hits).",
                    note,
                    fmt_count(*hits)
                ),
            ));
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::build;
    use crate::data::RangeStats;
    use chrono::NaiveDate;

    fn sample_stats() -> RangeStats {
        let mut stats = RangeStats::default();
        stats.day_of_week[5] = 90.0;
        stats.day_of_week[0] = 10.0;
        stats.time_of_day[14] = 80.0;
        stats.time_of_day[9] = 20.0;
        stats.weekly = vec![
            ("2026-03-30".to_string(), 25.0),
            ("2026-04-06".to_string(), 75.0),
        ];
        stats.daily = vec![
            ("2026-04-02".to_string(), 30.0),
            ("2026-04-03".to_string(), 0.0),
            ("2026-04-04".to_string(), 70.0),
        ];
        stats.daily_notes = vec![
            ("2026-04-02".to_string(), 100),
            ("2026-04-03".to_string(), 0),
            ("2026-04-04".to_string(), 200),
        ];
        stats.top_notes = vec![("C4".to_string(), 250)];
        stats
    }

    #[test]
    fn builds_insights_for_range() {
        let today = NaiveDate::from_ymd_opt(2026, 4, 4).unwrap();
        let out = build(&sample_stats(), &[120, 1800], None, today);
        let titles: Vec<&str> = out.iter().map(|i| i.title.as_str()).collect();
        assert!(titles.contains(&"Best day"));
        assert!(titles.contains(&"Peak hour"));
        assert!(titles.contains(&"Best week"));
        assert!(titles.contains(&"Sessions"));
        assert!(titles.contains(&"Consistency"));
        assert!(titles.contains(&"Streak"));
        assert!(titles.contains(&"Note density"));
        assert!(titles.contains(&"Top note"));

        let best_day = out.iter().find(|i| i.title == "Best day").unwrap();
        assert!(best_day.text.contains("Saturday"));
        assert!(best_day.text.contains("90%"));
        let best_week = out.iter().find(|i| i.title == "Best week").unwrap();
        assert!(best_week.text.contains("2026-04-06"));
        assert!(best_week.text.contains("1h 15m"));
        let consistency = out.iter().find(|i| i.title == "Consistency").unwrap();
        assert!(consistency.text.contains("2 of 3 days"));
        let sessions = out.iter().find(|i| i.title == "Sessions").unwrap();
        assert!(sessions.text.contains("2 sessions"));
        assert!(sessions.text.contains("30m"));
    }

    #[test]
    fn hides_top_note_when_key_filtered_and_handles_empty() {
        let today = NaiveDate::from_ymd_opt(2026, 4, 4).unwrap();
        let out = build(&sample_stats(), &[], Some(60), today);
        assert!(!out.iter().any(|i| i.title == "Top note"));
        assert!(out.iter().any(|i| i.title == "Best day"));

        let empty = build(&RangeStats::default(), &[], None, today);
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].title, "No practice");
    }
}
