//! Who has too much or too little to do, week by week.
//!
//! The hours left on each piece of work are spread over the days that its person works between its dates.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use chrono::{Datelike, Days, NaiveDate, Utc};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::timeline::working_days;
use super::{holidays, optional_date};
use crate::App;
use crate::auth::{Role, User, require_role};
use crate::calendar::{WorkingDays, parse_date};
use crate::error::Result;

const WEEKS: usize = 12;

#[derive(Deserialize)]
pub struct Start {
    /// Today, where the person is.
    #[serde(default)]
    from: Value,
}

/// A piece of unfinished work that someone has.
struct Work {
    id: i64,
    project_id: i64,
    /// What is left of its estimate, or nothing if it has none.
    hours: Option<f64>,
    /// Its own dates, or its sprint's.
    dates: Option<(NaiveDate, NaiveDate)>,
}

/// Each person's hours for the next weeks: what they can work, and what their work needs. Viewers may be from
/// outside the team, so they can't see this. Work in other projects is only a total, as not everyone can open those.
pub async fn get(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Query(start): Query<Start>,
) -> Result<Json<Value>> {
    let from = optional_date(&start.from)?.as_deref().and_then(parse_date).unwrap_or_else(|| Utc::now().date_naive());
    let db = app.read();
    require_role(&db, &user, project_id, Role::Member)?;
    let everyone = working_days(&db, project_id)?;
    let calendar = Calendar::new(from);

    let mut people = Vec::new();
    for person in people_in(&db, project_id)? {
        let days = holidays::without_days_off(&db, &everyone, person)?;
        let mut elsewhere = [0.0; WEEKS];
        let mut items = Vec::new();
        for work in work_of(&db, person)? {
            let weeks = work.dates.zip(work.hours).map(|(dates, hours)| calendar.spread(&days, dates, hours));
            if work.project_id == project_id {
                items.push(json!({ "id": work.id, "weeks": weeks }));
            } else if let Some(weeks) = weeks {
                elsewhere.iter_mut().zip(weeks).for_each(|(total, hours)| *total += hours);
            }
        }
        people.push(json!({
            "user_id": person,
            "available": calendar.weeks().map(|days_in| days_in.map(|day| days.hours_on(day)).sum::<f64>()).collect::<Vec<_>>(),
            "elsewhere": elsewhere,
            "items": items,
        }));
    }
    let weeks: Vec<_> = (0..WEEKS as u64).map(|week| (calendar.monday + Days::new(week * 7)).to_string()).collect();
    Ok(Json(json!({ "weeks": weeks, "people": people })))
}

/// Everyone who can be given work in the project, in the order of their names.
fn people_in(db: &Connection, project_id: i64) -> Result<Vec<i64>> {
    let sql = "SELECT user_id FROM memberships JOIN users ON users.id = user_id
               WHERE project_id = ? AND role <> 'viewer' AND is_active ORDER BY name COLLATE NOCASE";
    Ok(db.prepare(sql)?.query_map([project_id], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// Epics and features are left out, because the hours are on the work inside them.
fn work_of(db: &Connection, person: i64) -> Result<Vec<Work>> {
    let mut statement = db.prepare_cached(
        "SELECT items.id, items.project_id,
                max(0, hours - (SELECT coalesce(sum(time_entries.hours), 0) FROM time_entries WHERE item_id = items.id)),
                coalesce(items.start_date, items.due_date), coalesce(items.due_date, items.start_date),
                sprints.start_date, sprints.end_date
         FROM live_items AS items JOIN states ON states.id = state_id LEFT JOIN sprints ON sprints.id = sprint_id
         WHERE assignee_id = ? AND category NOT IN ('done', 'cancelled') AND type NOT IN ('epic', 'feature')
         ORDER BY coalesce(items.due_date, items.start_date, sprints.end_date, '9'), items.rank",
    )?;
    let date = |text: Option<String>| text.as_deref().and_then(parse_date);
    let rows = statement.query_map(params![person], |row| {
        let own = date(row.get(3)?).zip(date(row.get(4)?));
        let sprint = date(row.get(5)?).zip(date(row.get(6)?));
        Ok(Work { id: row.get(0)?, project_id: row.get(1)?, hours: row.get(2)?, dates: own.or(sprint) })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The weeks being looked at. Days that have gone can't be worked, so the first one starts today.
struct Calendar {
    today: NaiveDate,
    monday: NaiveDate,
}

impl Calendar {
    fn new(today: NaiveDate) -> Calendar {
        Calendar { today, monday: today - Days::new(today.weekday().num_days_from_monday().into()) }
    }

    /// The days that are left in each week.
    fn weeks(&self) -> impl Iterator<Item = impl Iterator<Item = NaiveDate>> {
        (0..WEEKS as u64).map(|week| {
            let monday = self.monday + Days::new(week * 7);
            monday.iter_days().take(7).filter(|day| *day >= self.today)
        })
    }

    /// Shares out hours between the days from `first` to `last`, by how long the person works on each.
    /// Anything that is overdue has to be done now.
    fn spread(&self, days: &WorkingDays, (first, last): (NaiveDate, NaiveDate), hours: f64) -> [f64; WEEKS] {
        let (first, last) = (first.max(self.today), last.max(self.today));
        let mut weeks = [0.0; WEEKS];
        let mut by_week: HashMap<usize, f64> = HashMap::new();
        // Nobody plans ten years ahead, but a mistyped date shouldn't keep everyone waiting.
        for day in first.iter_days().take(3660).take_while(|day| *day <= last) {
            *by_week.entry(self.week_of(day)).or_default() += days.hours_on(day);
        }
        let total: f64 = by_week.values().sum();
        if total == 0.0 {
            // They don't work on any of those days, so it shows in the week it is needed.
            by_week = HashMap::from([(self.week_of(last), 1.0)]);
        }
        for (week, worked) in by_week {
            if let Some(found) = weeks.get_mut(week) {
                *found = hours * worked / if total == 0.0 { 1.0 } else { total };
            }
        }
        weeks
    }

    fn week_of(&self, day: NaiveDate) -> usize {
        ((day - self.monday).num_days() / 7) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_are_shared_between_working_days() {
        let day = |text| parse_date(text).unwrap();
        let mut days = WorkingDays::new([7.5, 7.5, 7.5, 7.5, 7.0, 0.0, 0.0]).unwrap();
        // 6 January 2027 is a Wednesday.
        let calendar = Calendar::new(day("2027-01-06"));
        let spread = |days: &WorkingDays, first, last, hours| {
            calendar.spread(days, (day(first), day(last)), hours)[..3]
                .iter()
                .map(|hours| hours.round())
                .collect::<Vec<_>>()
        };
        // 22 hours are left this week, and 37 in the next.
        assert_eq!(spread(&days, "2027-01-04", "2027-01-15", 59.0), [22.0, 37.0, 0.0]);
        // Overdue work is needed now, and work for the weekend shows in its week.
        assert_eq!(spread(&days, "2026-12-01", "2026-12-02", 10.0), [10.0, 0.0, 0.0]);
        assert_eq!(spread(&days, "2027-01-16", "2027-01-17", 10.0), [0.0, 10.0, 0.0]);
        // A week off moves the work to either side of it.
        days.leave_out(day("2027-01-11"), day("2027-01-17"), false);
        assert_eq!(spread(&days, "2027-01-06", "2027-01-22", 59.0), [22.0, 0.0, 37.0]);
    }
}
