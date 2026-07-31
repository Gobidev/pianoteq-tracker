use chrono::{Datelike, Duration, NaiveDate};

/// Named timeframes mirroring the dashboard's quick-select buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timeframe {
    Today,
    Week,
    Month,
    All,
}

/// The Monday that starts the calendar week containing `date`.
pub fn week_start(date: NaiveDate) -> NaiveDate {
    date - Duration::days(date.weekday().num_days_from_monday() as i64)
}

/// Return the inclusive `(start, end)` date range for a timeframe relative to
/// `today`. `Month` runs from the 1st to `today`; `Week` from Monday to today.
pub fn timeframe_range(tf: Timeframe, today: NaiveDate) -> (NaiveDate, NaiveDate) {
    match tf {
        Timeframe::Today => (today, today),
        Timeframe::Week => (week_start(today), today),
        Timeframe::Month => (
            today
                .with_day(1)
                .unwrap_or_else(|| NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap()),
            today,
        ),
        Timeframe::All => (NaiveDate::MIN, NaiveDate::MAX),
    }
}

/// The Monday of the week containing `date`, and the Sunday ending it.
pub fn week_range(date: NaiveDate) -> (NaiveDate, NaiveDate) {
    let monday = week_start(date);
    (monday, monday + Duration::days(6))
}

#[cfg(test)]
mod tests {
    use super::{timeframe_range, week_range, week_start, Timeframe};
    use chrono::NaiveDate;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn week_starts_on_monday() {
        // 2026-04-02 is a Thursday.
        assert_eq!(week_start(d(2026, 4, 2)), d(2026, 3, 30));
        // Monday itself.
        assert_eq!(week_start(d(2026, 3, 30)), d(2026, 3, 30));
        // Sunday.
        assert_eq!(week_start(d(2026, 4, 5)), d(2026, 3, 30));
    }

    #[test]
    fn timeframe_bounds() {
        let today = d(2026, 4, 2);
        assert_eq!(timeframe_range(Timeframe::Today, today), (today, today));
        assert_eq!(
            timeframe_range(Timeframe::Week, today),
            (d(2026, 3, 30), today)
        );
        assert_eq!(
            timeframe_range(Timeframe::Month, today),
            (d(2026, 4, 1), today)
        );
        assert_eq!(
            timeframe_range(Timeframe::All, today),
            (NaiveDate::MIN, NaiveDate::MAX)
        );
    }

    #[test]
    fn week_range_spans_monday_to_sunday() {
        assert_eq!(week_range(d(2026, 4, 2)), (d(2026, 3, 30), d(2026, 4, 5)));
        assert_eq!(week_range(d(2026, 4, 5)), (d(2026, 3, 30), d(2026, 4, 5)));
    }
}
