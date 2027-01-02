//! Approving time: a person sends each week of their time to whoever approves it, who signs it off or sends it back.
//!
//! An administrator chooses who approves each person's time. Nobody has to approve it until they do.
//! While a week is waiting or approved, nobody can change its time.

use axum::Json;
use axum::extract::{Path, State};
use chrono::{Datelike, Days, NaiveDate};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::required_text;
use super::types::LOOK;
use crate::auth::User;
use crate::calendar::parse_date;
use crate::error::{Result, conflict, forbidden, invalid, not_found};
use crate::{App, db};

/// How many weeks that were already dealt with to show.
const RECENT: i64 = 30;

/// The Monday of a day's week.
pub fn monday_of(day: NaiveDate) -> NaiveDate {
    day.checked_sub_days(Days::new(day.weekday().num_days_from_monday().into())).unwrap_or(day)
}

fn week(day: &str) -> Result<(String, String)> {
    let monday = monday_of(parse_date(day).ok_or_else(|| invalid("Dates must look like 2027-01-31."))?);
    let sunday = monday.checked_add_days(Days::new(6)).unwrap_or(monday);
    Ok((monday.to_string(), sunday.to_string()))
}

/// Refuses to change time in a week that has been sent or approved.
pub fn check_open(db: &Connection, user_id: i64, day: &str) -> Result<()> {
    let sql = "SELECT status FROM sent_weeks WHERE user_id = ? AND monday = ?";
    match db::value::<String>(db, sql, params![user_id, week(day)?.0])?.as_deref() {
        Some("waiting") => Err(conflict("That week is waiting to be approved. Take it back to change its time.")),
        Some("approved") => {
            Err(conflict("That week has been approved. Whoever approved it can send it back to let you change it."))
        }
        _ => Ok(()),
    }
}

/// What a person's own timesheet says about approval.
pub fn for_timesheet(db: &Connection, user: &User, monday: &str) -> Result<Value> {
    Ok(json!(db::row(
        db,
        "SELECT approvers.name AS approver_name, status, reason, deciders.name AS decided_by_name
         FROM users LEFT JOIN users AS approvers ON approvers.id = users.approver_id
         LEFT JOIN sent_weeks ON sent_weeks.user_id = users.id AND monday = ?2
         LEFT JOIN users AS deciders ON deciders.id = decided_by
         WHERE users.id = ?1",
        params![user.id, monday],
    )?))
}

/// Sends a week of the person's own time to be approved. Sending it again after changes is fine.
pub async fn send(State(app): State<App>, user: User, Path(day): Path<String>) -> Result<Json<Value>> {
    let (monday, _) = week(&day)?;
    let db = app.db();
    if !db::exists(&db, "SELECT 1 FROM users WHERE id = ? AND approver_id IS NOT NULL", [user.id])? {
        return Err(conflict("Nobody approves your time. An administrator can choose someone."));
    }
    check_open(&db, user.id, &monday)?;
    db.execute(
        &format!(
            "INSERT OR REPLACE INTO sent_weeks (user_id, monday, status, sent_at) VALUES (?, ?, 'waiting', {})",
            db::NOW
        ),
        params![user.id, monday],
    )?;
    Ok(Json(json!({ "ok": true })))
}

/// Takes a week back before anyone has approved it.
pub async fn take_back(State(app): State<App>, user: User, Path(day): Path<String>) -> Result<Json<Value>> {
    let (monday, _) = week(&day)?;
    let sql = "DELETE FROM sent_weeks WHERE user_id = ? AND monday = ? AND status = 'waiting'";
    if app.db().execute(sql, params![user.id, monday])? == 0 {
        return Err(conflict("That week isn't waiting to be approved."));
    }
    Ok(Json(json!({ "ok": true })))
}

/// Weeks that someone can approve: of the people whose time they approve, and for administrators of everyone else.
const MINE: &str = "user_id <> ?1 AND (?2 OR people.approver_id = ?1)";

/// Everyone's weeks that the person can approve. The ones that are waiting come first.
pub async fn list(State(app): State<App>, user: User) -> Result<Json<Vec<Value>>> {
    let weeks = format!(
        "SELECT user_id, people.name, monday, status, reason, sent_at, decided_at, deciders.name AS decided_by_name,
                people.approver_id IS ?1 AS is_mine,
                (SELECT coalesce(sum(hours), 0) FROM time_entries
                 WHERE time_entries.user_id = sent_weeks.user_id AND day BETWEEN monday AND date(monday, '+6 days')) AS hours
         FROM sent_weeks JOIN users AS people ON people.id = user_id
         LEFT JOIN users AS deciders ON deciders.id = decided_by WHERE {MINE}"
    );
    Ok(Json(db::rows(
        &app.read(),
        &format!(
            "SELECT * FROM (SELECT * FROM ({weeks} AND status = 'waiting')
                 UNION ALL SELECT * FROM ({weeks} AND status <> 'waiting' ORDER BY decided_at DESC LIMIT {RECENT}))
             ORDER BY status = 'waiting' DESC, is_mine DESC, decided_at DESC, monday, name"
        ),
        params![user.id, user.is_admin],
    )?))
}

/// How many weeks wait for this person in particular.
pub async fn count(State(app): State<App>, user: User) -> Result<Json<Value>> {
    let sql =
        "SELECT count(*) FROM sent_weeks JOIN users ON users.id = user_id WHERE status = 'waiting' AND approver_id = ?";
    Ok(Json(json!({ "waiting": db::value::<i64>(&app.read(), sql, [user.id])? })))
}

fn require_approver(db: &Connection, user: &User, person: i64) -> Result<()> {
    let sql =
        format!("SELECT 1 FROM (SELECT id AS user_id, approver_id FROM users) AS people WHERE user_id = ?3 AND {MINE}");
    if db::exists(db, &sql, params![user.id, user.is_admin, person])? {
        Ok(())
    } else {
        Err(forbidden("Only the person who approves their time, or another administrator, can do that."))
    }
}

/// One person's week, for whoever approves it. Work that the approver can't open has no title.
pub async fn get(State(app): State<App>, user: User, Path((person, day)): Path<(i64, String)>) -> Result<Json<Value>> {
    let (monday, sunday) = week(&day)?;
    let db = app.read();
    require_approver(&db, &user, person)?;
    let entries = db::rows(
        &db,
        &format!(
            "SELECT time_entries.item_id, day, sum(time_entries.hours) AS hours,
                    sum(iif(is_overtime, time_entries.hours, 0)) AS overtime,
                    group_concat(nullif(note, ''), '; ') AS notes, key || '-' || number AS key, title, type, {LOOK}
             FROM time_entries
             LEFT JOIN live_items AS items ON items.id = item_id AND
                 (?4 OR project_id IN (SELECT project_id FROM memberships WHERE memberships.user_id = ?5))
             LEFT JOIN projects ON projects.id = project_id
             WHERE time_entries.user_id = ?1 AND day BETWEEN ?2 AND ?3
             GROUP BY time_entries.item_id, day ORDER BY key IS NULL, key, time_entries.item_id, day"
        ),
        params![person, monday, sunday, user.is_admin, user.id],
    )?;
    Ok(Json(json!({ "monday": monday, "entries": entries })))
}

#[derive(Deserialize)]
pub struct Decision {
    is_approved: bool,
    /// Needed when sending it back.
    #[serde(default)]
    reason: String,
}

/// Approves a week, or sends it back to be changed, even if it was approved before.
pub async fn decide(
    State(app): State<App>,
    user: User,
    Path((person, day)): Path<(i64, String)>,
    Json(decision): Json<Decision>,
) -> Result<Json<Value>> {
    let (monday, _) = week(&day)?;
    let reason = if decision.is_approved { String::new() } else { required_text(&decision.reason, "The reason", 500)? };
    let db = app.db();
    require_approver(&db, &user, person)?;
    let changed = db.execute(
        &format!(
            "UPDATE sent_weeks SET status = ?1, reason = ?2, decided_by = ?3, decided_at = {}
             WHERE user_id = ?4 AND monday = ?5 AND (status = 'waiting' OR (status = 'approved' AND ?1 = 'returned'))",
            db::NOW
        ),
        params![if decision.is_approved { "approved" } else { "returned" }, reason, user.id, person, monday],
    )?;
    if changed == 0 {
        return Err(not_found("A week waiting to be approved"));
    }
    Ok(Json(json!({ "ok": true })))
}
