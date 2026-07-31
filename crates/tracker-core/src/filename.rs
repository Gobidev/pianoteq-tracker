use std::sync::OnceLock;

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use regex::Regex;

/// Parse a Pianoteq archive filename of the form:
///
/// ```text
/// 2026-04-02 1953 (Thursday) 9 notes, 5 seconds.mid
/// ```
///
/// Returns `(start_datetime, notes, seconds)` or `None` if the name does not
/// match. The weekday text is validated as a literal but otherwise ignored.
pub fn parse_filename(name: &str) -> Option<(NaiveDateTime, u32, u32)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"^(\d{4}-\d{2}-\d{2}) (\d{4}) \([A-Za-z]+\) (\d+) notes, (\d+) seconds\.mid$")
            .expect("valid filename regex")
    });

    let caps = re.captures(name)?;
    let date = NaiveDate::parse_from_str(&caps[1], "%Y-%m-%d").ok()?;
    let time = NaiveTime::parse_from_str(&caps[2], "%H%M").ok()?;
    let notes = caps[3].parse::<u32>().ok()?;
    let seconds = caps[4].parse::<u32>().ok()?;
    Some((date.and_time(time), notes, seconds))
}

#[cfg(test)]
mod tests {
    use super::parse_filename;
    use chrono::NaiveDate;

    fn dt(y: i32, m: u32, d: u32, h: u32, min: u32) -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap()
    }

    #[test]
    fn parses_valid_names() {
        let (start, notes, secs) =
            parse_filename("2026-04-02 1953 (Thursday) 9 notes, 5 seconds.mid").unwrap();
        assert_eq!(start, dt(2026, 4, 2, 19, 53));
        assert_eq!(notes, 9);
        assert_eq!(secs, 5);

        let (start, notes, secs) =
            parse_filename("2026-04-02 0000 (Sunday) 0 notes, 0 seconds.mid").unwrap();
        assert_eq!(start, dt(2026, 4, 2, 0, 0));
        assert_eq!(notes, 0);
        assert_eq!(secs, 0);

        let (start, notes, secs) =
            parse_filename("2026-12-31 2359 (Wednesday) 123456 notes, 654321 seconds.mid").unwrap();
        assert_eq!(start, dt(2026, 12, 31, 23, 59));
        assert_eq!(notes, 123456);
        assert_eq!(secs, 654321);
    }

    #[test]
    fn rejects_malformed_names() {
        assert!(parse_filename("").is_none());
        assert!(parse_filename("notes, 5 seconds.mid").is_none());
        assert!(parse_filename("2026-04-02 1953 (Thursday) 9 notes, 5 seconds.mid ").is_none());
        assert!(parse_filename("2026-04-02 1953 (Thursday) notes, 5 seconds.mid").is_none());
        assert!(parse_filename("2026-04-02 1953 (Thu 4) 9 notes, 5 seconds.mid").is_none());
        assert!(parse_filename("2026-04-02 1953 (Thursday) 9 notes, 5 secs.mid").is_none());
        assert!(parse_filename("2026-04-02 99:99 (Thursday) 9 notes, 5 seconds.mid").is_none());
        assert!(parse_filename("2026-13-45 1953 (Thursday) 9 notes, 5 seconds.mid").is_none());
    }
}
