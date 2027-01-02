//! What each skill costs, which can change from a certain day.

use std::collections::HashMap;

use chrono::Utc;
use rusqlite::Connection;

use crate::db;

/// In hundredths, such as pence. Empty if the skill has no such rate.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Rate {
    pub hourly: Option<i64>,
    pub daily: Option<i64>,
    pub overtime: Option<i64>,
}

impl Rate {
    /// The rate of one kind: "hour", "day" or "overtime". Overtime costs the same as any other hour unless it has its own.
    pub fn of(&self, kind: &str) -> Option<i64> {
        match kind {
            "day" => self.daily,
            "overtime" => self.overtime.or(self.hourly),
            _ => self.hourly,
        }
    }

    /// The kind to use when nobody has chosen one.
    pub fn usual_kind(&self) -> &'static str {
        if self.hourly.is_none() && self.daily.is_some() { "day" } else { "hour" }
    }
}

/// Every skill's rates, each with the day it starts, earliest first.
pub struct Rates(HashMap<i64, Vec<(String, Rate)>>);

impl Rates {
    pub fn load(db: &Connection) -> rusqlite::Result<Rates> {
        let mut statement = db.prepare_cached(
            "SELECT skill_id, starts_on, hourly_rate, day_rate, overtime_rate FROM skill_rates ORDER BY skill_id, starts_on",
        )?;
        let mut found = statement.query([])?;
        let mut rates: HashMap<i64, Vec<(String, Rate)>> = HashMap::new();
        while let Some(row) = found.next()? {
            let rate = Rate { hourly: row.get(2)?, daily: row.get(3)?, overtime: row.get(4)? };
            rates.entry(row.get(0)?).or_default().push((row.get(1)?, rate));
        }
        Ok(Rates(rates))
    }

    /// A skill's rates on a day, with the day they started. Nothing if the skill doesn't exist.
    pub fn on(&self, skill_id: i64, day: &str) -> Option<(&str, Rate)> {
        let rates = self.0.get(&skill_id)?;
        rates.iter().rev().find(|(starts_on, _)| starts_on.as_str() <= day).map(|(day, rate)| (day.as_str(), *rate))
    }
}

/// Today, in the form that every date is kept in.
pub fn today() -> String {
    Utc::now().date_naive().to_string()
}

/// The day to take an estimate's rates from.
pub fn day_for_estimate(db: &Connection, estimate_id: i64) -> rusqlite::Result<String> {
    let chosen: Option<Option<String>> = db::value(db, "SELECT rates_on FROM estimates WHERE id = ?", [estimate_id])?;
    Ok(chosen.flatten().unwrap_or_else(today))
}

#[cfg(test)]
mod tests {
    use super::{Rate, Rates};

    #[test]
    fn rates_apply_from_their_day_until_the_next() {
        let rate = |hourly| Rate { hourly: Some(hourly), ..Rate::default() };
        let rates = Rates([(1, vec![(String::new(), rate(50)), ("2027-04-01".to_owned(), rate(60))])].into());
        assert_eq!(rates.on(1, "2027-03-31"), Some(("", rate(50))));
        assert_eq!(rates.on(1, "2027-04-01"), Some(("2027-04-01", rate(60))));
        assert_eq!(rates.on(2, "2027-04-01"), None);
        assert_eq!(rate(50).of("overtime"), Some(50));
        assert_eq!(rate(50).of("day"), None);
    }
}
