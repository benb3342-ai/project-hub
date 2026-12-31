//! Working days: turning hours into dates, and moving dates around weekends.

use chrono::{Datelike, Days, NaiveDate};

use crate::error::{Result, internal, invalid};

/// Hours worked on each day of the week, Monday first. At least one is above zero.
pub struct WorkingWeek([f64; 7]);

pub fn parse_date(text: &str) -> Option<NaiveDate> {
    // chrono also accepts forms such as 2027-1-5, which wouldn't sort correctly as text.
    if text.len() != 10 { None } else { NaiveDate::parse_from_str(text, "%Y-%m-%d").ok() }
}

impl WorkingWeek {
    pub fn new(hours: [f64; 7]) -> Result<WorkingWeek> {
        if hours.iter().any(|hours| !(0.0..=24.0).contains(hours)) {
            return Err(invalid("Working hours must be between 0 and 24 for each day."));
        }
        // Less than this in a whole week can only be a mistake, and would make bars years long.
        if hours.iter().sum::<f64>() < 1.0 {
            return Err(invalid("The working week needs at least one hour in it."));
        }
        Ok(WorkingWeek(hours))
    }

    pub fn from_json(text: &str) -> Result<WorkingWeek> {
        WorkingWeek::new(serde_json::from_str(text).map_err(internal)?)
    }

    fn hours_on(&self, day: NaiveDate) -> f64 {
        self.0[day.weekday().num_days_from_monday() as usize]
    }

    /// The length of a typical working day, used to turn hours into day rates.
    pub fn average_day(&self) -> f64 {
        let working_days = self.0.iter().filter(|hours| **hours > 0.0).count();
        self.0.iter().sum::<f64>() / working_days as f64
    }

    /// The day itself if people work then, or the next one they do.
    pub fn on_or_after(&self, mut day: NaiveDate) -> NaiveDate {
        while self.hours_on(day) == 0.0 {
            day = next(day);
        }
        day
    }

    /// The first working day after this one.
    pub fn after(&self, day: NaiveDate) -> NaiveDate {
        self.on_or_after(next(day))
    }

    /// The last working day before this one.
    pub fn last_before(&self, day: NaiveDate) -> NaiveDate {
        let mut day = day - Days::new(1);
        while self.hours_on(day) == 0.0 {
            day = day - Days::new(1);
        }
        day
    }

    /// The day one person would finish, working only on this from `start`.
    pub fn finish(&self, start: NaiveDate, hours: f64) -> NaiveDate {
        let mut day = self.on_or_after(start);
        let mut left = hours - self.hours_on(day);
        // The small allowance stops rounding from adding a day.
        while left > 1e-6 {
            day = self.after(day);
            left -= self.hours_on(day);
        }
        day
    }

    /// Moves work to a new start, keeping the same number of working days.
    pub fn finish_after_move(&self, old_start: NaiveDate, old_end: NaiveDate, new_start: NaiveDate) -> NaiveDate {
        let working_days =
            old_start.iter_days().take_while(|day| *day <= old_end).filter(|day| self.hours_on(*day) > 0.0);
        let mut day = self.on_or_after(new_start);
        for _ in 1..working_days.count() {
            day = self.after(day);
        }
        day
    }
}

fn next(day: NaiveDate) -> NaiveDate {
    day.checked_add_days(Days::new(1)).unwrap_or(day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        parse_date(text).unwrap()
    }

    fn week() -> WorkingWeek {
        WorkingWeek::new([7.5, 7.5, 7.5, 7.5, 7.0, 0.0, 0.0]).unwrap()
    }

    #[test]
    fn dates_are_checked_against_the_calendar() {
        assert!(parse_date("2028-02-29").is_some());
        for wrong in ["2027-02-29", "2027-13-01", "2027-1-01", "2027-1-001", "2027-01-0é", ""] {
            assert!(parse_date(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn hours_fill_each_working_day_in_turn() {
        // 4 January 2027 is a Monday, and 8 January a Friday.
        assert_eq!(week().finish(day("2027-01-04"), 7.5), day("2027-01-04"));
        assert_eq!(week().finish(day("2027-01-04"), 7.6), day("2027-01-05"));
        assert_eq!(week().finish(day("2027-01-08"), 7.0), day("2027-01-08"));
        // Friday is half an hour shorter, so this runs over the weekend into Monday.
        assert_eq!(week().finish(day("2027-01-08"), 7.5), day("2027-01-11"));
        assert_eq!(week().finish(day("2027-01-04"), 37.0), day("2027-01-08"));
        assert_eq!(week().finish(day("2027-01-09"), 0.0), day("2027-01-11"));
    }

    #[test]
    fn moved_work_keeps_its_length_in_working_days() {
        // Thursday to Monday is three working days, so from Wednesday it ends on Friday.
        assert_eq!(
            week().finish_after_move(day("2027-01-07"), day("2027-01-11"), day("2027-01-13")),
            day("2027-01-15")
        );
    }

    #[test]
    fn a_typical_day_leaves_out_the_weekend() {
        assert!((week().average_day() - 7.4).abs() < 1e-9);
        assert!(WorkingWeek::new([0.0; 7]).is_err());
        assert!(WorkingWeek::new([25.0; 7]).is_err());
        assert!(WorkingWeek::new([f64::NAN; 7]).is_err());
    }
}
