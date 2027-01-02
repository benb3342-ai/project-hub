//! The weekly timesheet: a person's own hours for each day of a week, on work in every project they are in.

use axum::Json;
use axum::extract::{Path, Query, State};
use chrono::Days;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

use super::items::project_of_item;
use super::sent_weeks::{self, monday_of};
use super::types::LOOK;
use crate::auth::{Role, User, require_role};
use crate::calendar::parse_date;
use crate::error::{Result, invalid};
use crate::{App, db};

#[derive(Deserialize)]
pub struct Week {
    /// Any day in the week.
    day: String,
}

/// The work to show is what the person recorded time on that week, and whatever they are likely to want next:
/// unfinished work from the week before, and work in progress that is assigned to them.
pub async fn get(State(app): State<App>, user: User, Query(week): Query<Week>) -> Result<Json<Value>> {
    let monday = parse_date(&week.day).map(monday_of).ok_or_else(|| invalid("Dates must look like 2027-01-31."))?;
    let day_after = |days: u64| monday.checked_add_days(Days::new(days)).unwrap_or(monday).to_string();
    let (first, last) = (monday.to_string(), day_after(6));
    let week_before = monday.checked_sub_days(Days::new(7)).unwrap_or(monday).to_string();

    let db = app.read();
    let mut items = db::rows(
        &db,
        &format!(
            "WITH mine AS (SELECT item_id, day FROM time_entries WHERE user_id = ?1 AND day BETWEEN ?5 AND ?4)
             SELECT items.id, projects.key || '-' || number AS key, title, type, {LOOK}, projects.name AS project_name,
                    states.name AS state_name, coalesce(?2 OR role <> 'viewer', 0) AND archived_at IS NULL AS is_open
             FROM live_items AS items
             JOIN projects ON projects.id = items.project_id
             JOIN states ON states.id = state_id
             LEFT JOIN memberships ON memberships.project_id = projects.id AND memberships.user_id = ?1
             WHERE (?2 OR role IS NOT NULL) AND (
                 items.id IN (SELECT item_id FROM mine WHERE day >= ?3)
                 OR ((?2 OR role <> 'viewer') AND archived_at IS NULL AND (
                     (items.id IN (SELECT item_id FROM mine) AND category NOT IN ('done', 'cancelled'))
                     OR ((assignee_id = ?1 OR items.id IN (SELECT item_id FROM item_helpers WHERE user_id = ?1))
                         AND category = 'in_progress' AND type NOT IN ('epic', 'feature')))))
             ORDER BY projects.name COLLATE NOCASE, projects.id, number"
        ),
        params![user.id, user.is_admin, first, last, week_before],
    )?;
    let recorded = db::rows(
        &db,
        "SELECT item_id, day, sum(hours) AS hours, group_concat(nullif(note, ''), '; ') AS notes
         FROM time_entries WHERE user_id = ? AND day BETWEEN ? AND ? GROUP BY item_id, day",
        params![user.id, first, last],
    )?;
    for item in &mut items {
        let days = recorded.iter().filter(|entry| entry["item_id"] == item["id"]);
        item["days"] = json!(Vec::from_iter(days));
    }
    let away = |sql: &str, with_user: bool| match with_user {
        true => db::rows(&db, sql, params![last, first, user.id]),
        false => db::rows(&db, sql, params![last, first]),
    };
    Ok(Json(json!({
        "monday": first,
        "approval": sent_weeks::for_timesheet(&db, &user, &first)?,
        "items": items,
        "holidays": away("SELECT id, name, start_date, end_date FROM holidays WHERE start_date <= ? AND end_date >= ?", false)?,
        "days_off": away(
            "SELECT id, user_id, start_date, end_date, is_half FROM days_off
             WHERE start_date <= ? AND end_date >= ? AND user_id = ?", true)?,
    })))
}

#[derive(Deserialize)]
pub struct Hours {
    hours: f64,
}

/// Makes the person's time on some work on one day add up to a number of hours. Where they recorded it in
/// several parts, the latest changes first, so that as many of the others and their notes stay as they were.
pub async fn set_hours(
    State(app): State<App>,
    user: User,
    Path((item_id, day)): Path<(i64, String)>,
    Json(new): Json<Hours>,
) -> Result<Json<Value>> {
    let day = parse_date(&day).ok_or_else(|| invalid("Dates must look like 2027-01-31."))?.to_string();
    if !(0.0..=24.0).contains(&new.hours) {
        return Err(invalid("Record from 0 to 24 hours for a day."));
    }
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_of_item(&tx, item_id)?, Role::Member)?;
    sent_weeks::check_open(&tx, user.id, &day)?;
    let entries: Vec<(i64, f64)> = tx
        .prepare("SELECT id, hours FROM time_entries WHERE item_id = ? AND user_id = ? AND day = ? ORDER BY id DESC")?
        .query_map(params![item_id, user.id, day], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut more = new.hours - entries.iter().map(|(_, hours)| hours).sum::<f64>();
    if entries.is_empty() && more > 0.0 {
        tx.execute(
            "INSERT INTO time_entries (item_id, user_id, day, hours) VALUES (?, ?, ?, ?)",
            params![item_id, user.id, day, more],
        )?;
    }
    for (id, hours) in entries {
        if new.hours > 0.0 && more.abs() < 1e-9 {
            break;
        }
        let left = hours + more;
        if left > 1e-9 {
            tx.execute("UPDATE time_entries SET hours = ? WHERE id = ?", params![left, id])?;
            break;
        }
        tx.execute("DELETE FROM time_entries WHERE id = ?", [id])?;
        more = left;
    }
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}
