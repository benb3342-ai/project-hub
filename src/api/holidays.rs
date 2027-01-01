//! Days when nobody works, such as bank holidays, and working out who works when.

use axum::Json;
use axum::extract::{Path, State};
use chrono::{Datelike, Utc};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{optional_date, required_text};
use crate::auth::User;
use crate::calendar::{WorkingDays, bank_holidays, parse_date};
use crate::error::{Result, invalid, not_found};
use crate::{App, db};

/// Anything longer is probably a mistyped year.
const MOST_DAYS: i64 = 60;
/// How far ahead someone can add bank holidays.
const MOST_YEARS: i32 = 10;

pub fn all(db: &Connection) -> Result<Vec<Value>> {
    Ok(db::rows(db, "SELECT id, name, start_date, end_date FROM holidays ORDER BY start_date, id", [])?)
}

pub async fn list(State(app): State<App>, _user: User) -> Result<Json<Vec<Value>>> {
    Ok(Json(all(&app.read())?))
}

#[derive(Deserialize)]
pub struct NewHoliday {
    name: String,
    start_date: Value,
    /// Leave out for a single day.
    #[serde(default)]
    end_date: Value,
}

pub async fn create(State(app): State<App>, user: User, Json(new): Json<NewHoliday>) -> Result<Json<Value>> {
    user.require_admin()?;
    let name = required_text(&new.name, "The holiday's name", 100)?;
    let start = optional_date(&new.start_date)?.ok_or_else(|| invalid("Choose the day of the holiday."))?;
    let end = optional_date(&new.end_date)?.unwrap_or_else(|| start.clone());
    let length = parse_date(&end).zip(parse_date(&start)).map(|(end, start)| (end - start).num_days());
    if !length.is_some_and(|length| (0..MOST_DAYS).contains(&length)) {
        return Err(invalid(format!("The last day must come after the first, and at most {MOST_DAYS} days later.")));
    }
    let db = app.db();
    db.execute("INSERT INTO holidays (name, start_date, end_date) VALUES (?, ?, ?)", params![name, start, end])?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

#[derive(Deserialize)]
pub struct Year {
    year: i32,
}

/// Adds a year's bank holidays in England and Wales, apart from any that are already there.
pub async fn add_bank_holidays(
    State(app): State<App>,
    user: User,
    Json(Year { year }): Json<Year>,
) -> Result<Json<Value>> {
    user.require_admin()?;
    let this_year = Utc::now().year();
    let days =
        Some(year).filter(|year| (this_year - 1..=this_year + MOST_YEARS).contains(year)).and_then(bank_holidays);
    let days = days.ok_or_else(|| invalid("Choose a year from last year to ten years from now."))?;
    let mut db = app.db();
    let tx = db.transaction()?;
    let mut added = 0;
    for (day, name) in days {
        added += tx.execute(
            "INSERT INTO holidays (name, start_date, end_date) SELECT ?1, ?2, ?2
             WHERE NOT EXISTS (SELECT 1 FROM holidays WHERE start_date <= ?2 AND end_date >= ?2)",
            params![name, day.to_string()],
        )?;
    }
    tx.commit()?;
    Ok(Json(json!({ "added": added })))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    user.require_admin()?;
    if app.db().execute("DELETE FROM holidays WHERE id = ?", [id])? == 0 {
        return Err(not_found("That holiday"));
    }
    Ok(Json(json!({ "ok": true })))
}

pub fn without_holidays(db: &Connection, mut days: WorkingDays) -> Result<WorkingDays> {
    leave_out(db, &mut days, "SELECT start_date, end_date, 0 FROM holidays", [])?;
    Ok(days)
}

/// When one person works: the days everyone does, apart from their days off.
pub fn without_days_off(db: &Connection, everyone: &WorkingDays, person: i64) -> Result<WorkingDays> {
    let mut days = everyone.clone();
    leave_out(db, &mut days, "SELECT start_date, end_date, is_half FROM days_off WHERE user_id = ?", [person])?;
    Ok(days)
}

fn leave_out(db: &Connection, days: &mut WorkingDays, sql: &str, params: impl rusqlite::Params) -> Result<()> {
    let mut statement = db.prepare_cached(sql)?;
    let mut found = statement.query(params)?;
    while let Some(row) = found.next()? {
        let (start, end): (String, String) = (row.get(0)?, row.get(1)?);
        if let Some((start, end)) = parse_date(&start).zip(parse_date(&end)) {
            days.leave_out(start, end, row.get(2)?);
        }
    }
    Ok(())
}
