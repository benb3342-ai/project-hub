//! Working days: turning hours into dates, and moving dates around weekends and holidays.

use std::collections::BTreeSet;

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};

use crate::error::{Result, internal, invalid};

/// When people work: the usual week, and any days that are different.
#[derive(Clone)]
pub struct WorkingDays {
    /// Hours worked on each day of the week, Monday first. At least one is above zero.
    week: [f64; 7],
    /// Holidays and days off.
    off: BTreeSet<NaiveDate>,
    /// Days off for only half of the day.
    half_off: BTreeSet<NaiveDate>,
}

pub fn parse_date(text: &str) -> Option<NaiveDate> {
    // chrono also accepts forms such as 2027-1-5, which wouldn't sort correctly as text.
    if text.len() != 10 { None } else { NaiveDate::parse_from_str(text, "%Y-%m-%d").ok() }
}

impl WorkingDays {
    pub fn new(hours: [f64; 7]) -> Result<WorkingDays> {
        if hours.iter().any(|hours| !(0.0..=24.0).contains(hours)) {
            return Err(invalid("Working hours must be between 0 and 24 for each day."));
        }
        // Less than this in a whole week can only be a mistake, and would make bars years long.
        if hours.iter().sum::<f64>() < 1.0 {
            return Err(invalid("The working week needs at least one hour in it."));
        }
        Ok(WorkingDays { week: hours, off: BTreeSet::new(), half_off: BTreeSet::new() })
    }

    pub fn from_json(text: &str) -> Result<WorkingDays> {
        WorkingDays::new(serde_json::from_str(text).map_err(internal)?)
    }

    /// Leaves out some days, which both count, or half of each one.
    pub fn leave_out(&mut self, first: NaiveDate, last: NaiveDate, is_half: bool) {
        let days = if is_half { &mut self.half_off } else { &mut self.off };
        days.extend(first.iter_days().take_while(|day| *day <= last));
    }

    fn usual_hours(&self, day: NaiveDate) -> f64 {
        self.week[day.weekday().num_days_from_monday() as usize]
    }

    pub fn hours_on(&self, day: NaiveDate) -> f64 {
        match self.usual_hours(day) {
            _ if self.off.contains(&day) => 0.0,
            hours if self.half_off.contains(&day) => hours / 2.0,
            hours => hours,
        }
    }

    /// How many days people work between two days, which both count.
    pub fn count(&self, first: NaiveDate, last: NaiveDate) -> i64 {
        if first > last {
            return 0;
        }
        // Whole weeks are all the same, so this is quick even if someone types the wrong century.
        let weeks = (last - first).num_days() / 7;
        let in_a_week = self.week.iter().filter(|hours| **hours > 0.0).count() as i64;
        let rest = (first + Days::new(weeks as u64 * 7)).iter_days().take_while(|day| *day <= last);
        let is_usual = |day: &NaiveDate| self.usual_hours(*day) > 0.0;
        let off = self.off.range(first..=last).filter(|day| is_usual(day)).count();
        weeks * in_a_week + rest.filter(is_usual).count() as i64 - off as i64
    }

    /// How many working days later the second day is. It's below zero if it is earlier.
    pub fn days_later(&self, before: NaiveDate, after: NaiveDate) -> i64 {
        if after >= before { self.count(next(before), after) } else { -self.count(next(after), before) }
    }

    /// The length of a typical working day, used to turn hours into day rates.
    pub fn average_day(&self) -> f64 {
        let working_days = self.week.iter().filter(|hours| **hours > 0.0).count();
        self.week.iter().sum::<f64>() / working_days as f64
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

    /// The day some working days later, or earlier if `count` is below zero.
    pub fn shift(&self, day: NaiveDate, count: i64) -> NaiveDate {
        let mut day = self.on_or_after(day);
        for _ in 0..count.abs() {
            day = if count > 0 { self.after(day) } else { self.last_before(day) };
        }
        day
    }

    /// Starts work later, so that it doesn't finish before a certain day. `finish` says when it ends, given a start.
    pub fn later_to_finish(
        &self,
        start: NaiveDate,
        earliest: NaiveDate,
        finish: impl Fn(NaiveDate) -> NaiveDate,
    ) -> (NaiveDate, NaiveDate) {
        let mut start = self.shift(start, self.days_later(finish(start), earliest).max(0));
        // Half days can leave it a little short.
        while finish(start) < earliest {
            start = self.after(start);
        }
        (start, finish(start))
    }

    /// Moves work to a new start, keeping the same number of working days.
    pub fn finish_after_move(&self, old_start: NaiveDate, old_end: NaiveDate, new_start: NaiveDate) -> NaiveDate {
        let mut day = self.on_or_after(new_start);
        for _ in 1..self.count(old_start, old_end) {
            day = self.after(day);
        }
        day
    }
}

fn next(day: NaiveDate) -> NaiveDate {
    day.checked_add_days(Days::new(1)).unwrap_or(day)
}

/// The usual bank holidays in England and Wales, in order. One-off ones, such as for a coronation, aren't here.
pub fn bank_holidays(year: i32) -> Option<Vec<(NaiveDate, &'static str)>> {
    let date = |month, day| NaiveDate::from_ymd_opt(year, month, day);
    let monday = |month, place| NaiveDate::from_weekday_of_month_opt(year, month, Weekday::Mon, place);
    let last_monday = |month| monday(month, 5).or_else(|| monday(month, 4));
    // A holiday at the weekend moves to the next weekday that isn't one already.
    let on_weekday = |day: NaiveDate, taken: Option<NaiveDate>| {
        let is_free = |day: &NaiveDate| day.weekday().num_days_from_monday() < 5 && Some(*day) != taken;
        day.iter_days().find(is_free)
    };
    let easter = easter(year)?;
    // When Christmas Day is a Sunday, Boxing Day keeps its Monday and Christmas Day's holiday is the Tuesday.
    let boxing_day = date(12, 26)?;
    let (christmas, boxing_day) = if boxing_day.weekday() == Weekday::Mon {
        (on_weekday(date(12, 25)?, Some(boxing_day))?, boxing_day)
    } else {
        let christmas = on_weekday(date(12, 25)?, None)?;
        (christmas, on_weekday(boxing_day, Some(christmas))?)
    };
    let mut days = vec![
        (on_weekday(date(1, 1)?, None)?, "New Year's Day"),
        (easter - Days::new(2), "Good Friday"),
        (easter + Days::new(1), "Easter Monday"),
        (monday(5, 1)?, "Early May bank holiday"),
        (last_monday(5)?, "Spring bank holiday"),
        (last_monday(8)?, "Summer bank holiday"),
        (christmas, "Christmas Day"),
        (boxing_day, "Boxing Day"),
    ];
    days.sort();
    Some(days)
}

/// Easter Sunday, by the method known as the Anonymous Gregorian algorithm.
fn easter(year: i32) -> Option<NaiveDate> {
    let (a, b, c) = (year % 19, year / 100, year % 100);
    let g = (8 * b + 13) / 25;
    let h = (19 * a + b - b / 4 - g + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let days = h + l - 7 * m + 114;
    NaiveDate::from_ymd_opt(year, (days / 31) as u32, (days % 31 + 1) as u32)
}

/// What repeating work counts in.
#[derive(Clone, Copy)]
pub enum Unit {
    Day,
    Week,
    /// The same day of each month, or the last one in months that are too short.
    Month,
    /// The same weekday of each month, such as the second Tuesday. A fifth one means the last.
    Weekday,
}

impl Unit {
    pub fn parse(name: &str) -> Option<Unit> {
        match name {
            "day" => Some(Unit::Day),
            "week" => Some(Unit::Week),
            "month" => Some(Unit::Month),
            "weekday" => Some(Unit::Weekday),
            _ => None,
        }
    }
}

/// Days that come round again and again, such as every 2 weeks from 4 January.
pub struct Repetition {
    pub start: NaiveDate,
    /// At least 1.
    pub every: u32,
    pub unit: Unit,
}

impl Repetition {
    /// Every day, in order. Each is counted from the first, so 31 January leads to 28 February and then 31 March.
    fn days(&self) -> impl Iterator<Item = NaiveDate> {
        (0..).map_while(|count: u32| {
            let count = count.checked_mul(self.every)?;
            match self.unit {
                Unit::Day => self.start.checked_add_days(Days::new(count.into())),
                Unit::Week => self.start.checked_add_days(Days::new(u64::from(count) * 7)),
                Unit::Month => self.start.checked_add_months(Months::new(count)),
                Unit::Weekday => {
                    let month = self.start.with_day(1)?.checked_add_months(Months::new(count))?;
                    let place = (self.start.day0() / 7 + 1) as u8;
                    let find = |place| {
                        NaiveDate::from_weekday_of_month_opt(month.year(), month.month(), self.start.weekday(), place)
                    };
                    find(place).or_else(|| find(4))
                }
            }
        })
    }

    pub fn on_or_after(&self, day: NaiveDate) -> NaiveDate {
        self.days().find(|found| *found >= day).unwrap_or(NaiveDate::MAX)
    }

    /// The latest one before a day, if it had started by then.
    pub fn last_before(&self, day: NaiveDate) -> Option<NaiveDate> {
        self.days().take_while(|found| *found < day).last()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        parse_date(text).unwrap()
    }

    fn week() -> WorkingDays {
        WorkingDays::new([7.5, 7.5, 7.5, 7.5, 7.0, 0.0, 0.0]).unwrap()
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
    fn holidays_and_days_off_are_left_out() {
        let mut days = week();
        // Monday is a holiday, and only half of Tuesday is worked.
        days.leave_out(day("2027-01-04"), day("2027-01-04"), false);
        days.leave_out(day("2027-01-05"), day("2027-01-05"), true);
        assert_eq!(days.on_or_after(day("2027-01-02")), day("2027-01-05"));
        assert_eq!(days.finish(day("2027-01-04"), 7.5), day("2027-01-06"));
        assert_eq!(days.count(day("2027-01-01"), day("2027-01-08")), 5);
        assert_eq!(days.count(day("2027-01-01"), day("2027-01-31")), 20);
        assert_eq!(days.count(day("2027-01-08"), day("2027-01-01")), 0);
        assert_eq!(days.days_later(day("2027-01-01"), day("2027-01-05")), 1);
        assert_eq!(days.days_later(day("2027-01-05"), day("2027-01-01")), -1);
        assert_eq!(days.days_later(day("2027-01-05"), day("2027-01-05")), 0);
    }

    #[test]
    fn bank_holidays_move_off_the_weekend() {
        let found = |year| {
            bank_holidays(year).unwrap().iter().map(|(day, _)| day.to_string()[5..].to_owned()).collect::<Vec<_>>()
        };
        // As listed on gov.uk.
        assert_eq!(found(2025), ["01-01", "04-18", "04-21", "05-05", "05-26", "08-25", "12-25", "12-26"]);
        assert_eq!(found(2026), ["01-01", "04-03", "04-06", "05-04", "05-25", "08-31", "12-25", "12-28"]);
        assert_eq!(found(2027), ["01-01", "03-26", "03-29", "05-03", "05-31", "08-30", "12-27", "12-28"]);
        // Christmas Day was a Sunday, and so was New Year's Day.
        assert_eq!(found(2033)[6..], ["12-26", "12-27"]);
        assert_eq!(found(2023)[0], "01-02");
    }

    #[test]
    fn repeating_days_keep_their_place_in_the_month() {
        let next = |start: &str, every: u32, unit: Unit, count: usize| {
            let repetition = Repetition { start: day(start), every, unit };
            repetition.days().skip(1).take(count).map(|day| day.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(next("2027-01-04", 2, Unit::Week, 2), ["2027-01-18", "2027-02-01"]);
        assert_eq!(next("2027-01-31", 1, Unit::Month, 3), ["2027-02-28", "2027-03-31", "2027-04-30"]);
        // The second Tuesday of each month.
        assert_eq!(next("2027-01-12", 1, Unit::Weekday, 3), ["2027-02-09", "2027-03-09", "2027-04-13"]);
        // The fifth Friday of January is the last one, and so are these.
        assert_eq!(next("2027-01-29", 1, Unit::Weekday, 3), ["2027-02-26", "2027-03-26", "2027-04-30"]);
    }

    #[test]
    fn repeating_days_can_be_found_from_any_day() {
        let daily = Repetition { start: day("2027-01-04"), every: 3, unit: Unit::Day };
        assert_eq!(daily.on_or_after(day("2026-12-25")), day("2027-01-04"));
        assert_eq!(daily.on_or_after(day("2027-01-07")), day("2027-01-07"));
        assert_eq!(daily.on_or_after(day("2027-01-08")), day("2027-01-10"));
        assert_eq!(daily.last_before(day("2027-01-10")), Some(day("2027-01-07")));
        assert_eq!(daily.last_before(day("2027-01-04")), None);
    }

    #[test]
    fn a_typical_day_leaves_out_the_weekend() {
        assert!((week().average_day() - 7.4).abs() < 1e-9);
        assert!(WorkingDays::new([0.0; 7]).is_err());
        assert!(WorkingDays::new([25.0; 7]).is_err());
        assert!(WorkingDays::new([f64::NAN; 7]).is_err());
    }
}
