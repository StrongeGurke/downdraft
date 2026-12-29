use crate::model::Schedule;
use chrono::{Datelike, NaiveDateTime, Timelike};

const DAY: u32 = 24 * 60;

fn minutes(hhmm: &str) -> Option<u32> {
    let (h, m) = hhmm.split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Whether a queue should be running at `now`. A window that passes midnight
/// belongs to the day it starts on; without a stop time it lasts until midnight.
pub fn in_window(s: &Schedule, now: NaiveDateTime) -> bool {
    let Some(start) = minutes(&s.start) else { return false };
    let stop = s.stop.as_deref().and_then(minutes).unwrap_or(DAY);
    let at = now.hour() * 60 + now.minute();
    let today = now.weekday().num_days_from_monday() as usize;
    let on = |day: usize| s.days[day % 7];
    if start < stop {
        on(today) && (start..stop).contains(&at)
    } else {
        (on(today) && at >= start) || (on(today + 6) && at < stop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn sched(start: &str, stop: Option<&str>, days: [bool; 7]) -> Schedule {
        Schedule { enabled: true, start: start.into(), stop: stop.map(Into::into), days }
    }
    // 2024-01-01 is a Monday.
    fn at(day: u32, h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2024, 1, day).unwrap().and_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn same_day_window() {
        let s = sched("08:30", Some("10:00"), [true; 7]);
        assert!(!in_window(&s, at(1, 8, 29)));
        assert!(in_window(&s, at(1, 8, 30)));
        assert!(!in_window(&s, at(1, 10, 0)));
    }

    #[test]
    fn overnight_window_belongs_to_start_day() {
        let mut days = [false; 7];
        days[0] = true;
        let s = sched("23:00", Some("06:00"), days);
        assert!(in_window(&s, at(1, 23, 30)));
        assert!(in_window(&s, at(2, 5, 59)));
        assert!(!in_window(&s, at(1, 5, 0)));
        assert!(!in_window(&s, at(2, 23, 30)));
    }

    #[test]
    fn open_end_and_garbage() {
        assert!(in_window(&sched("20:00", None, [true; 7]), at(3, 23, 59)));
        assert!(!in_window(&sched("25:00", None, [true; 7]), at(3, 23, 59)));
    }
}
