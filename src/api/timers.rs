//! Timers: each person can time one piece of work at a time, and the time is recorded when they stop.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::items::project_of_item;
use super::timeline::{TimeEntry, add_time};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, conflict, not_found};
use crate::{App, db};

/// What the person is timing, or null. The work has no key if they can't open it any more.
pub async fn get(State(app): State<App>, user: User) -> Result<Json<Value>> {
    Ok(Json(json!(db::row(
        &app.read(),
        "SELECT started_at, items.id AS item_id, key || '-' || number AS key, title
         FROM timers LEFT JOIN live_items AS items ON items.id = item_id LEFT JOIN projects ON projects.id = project_id
         WHERE user_id = ?",
        [user.id],
    )?)))
}

#[derive(Deserialize)]
pub struct Today {
    /// What day it is where the person is.
    day: Value,
}

/// Starts timing some work. If the person was timing something else, that is stopped and recorded first.
pub async fn start(
    State(app): State<App>,
    user: User,
    Path(item_id): Path<i64>,
    Json(today): Json<Today>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_of_item(&tx, item_id)?, Role::Member)?;
    if let Some((timed, hours)) = running(&tx, &user)? {
        if timed == item_id {
            return Err(conflict("You are timing this already."));
        }
        // Less than half a minute rounds to nothing, which is most likely a slip.
        if hours > 0.0 {
            add_time(&tx, &user, timed, &TimeEntry::of(today.day, hours)).map_err(|problem| {
                conflict(format!(
                    "Stop the timer you have running first, because it can't be recorded. {}",
                    problem.message
                ))
            })?;
        }
    }
    tx.execute(
        &format!("INSERT OR REPLACE INTO timers (user_id, item_id, started_at) VALUES (?, ?, {})", db::NOW),
        [user.id, item_id],
    )?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// What the person is timing and for how many hours so far, to two decimal places.
fn running(db: &Connection, user: &User) -> Result<Option<(i64, f64)>> {
    let found = db::row(
        db,
        "SELECT item_id, round((julianday('now') - julianday(started_at)) * 24, 2) AS hours FROM timers WHERE user_id = ?",
        [user.id],
    )?;
    Ok(found.and_then(|timer| timer["item_id"].as_i64().zip(timer["hours"].as_f64())))
}

/// Stops the timer and records the time, which the person may have corrected.
pub async fn stop(State(app): State<App>, user: User, Json(entry): Json<TimeEntry>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let (item_id, _) = running(&tx, &user)?.ok_or_else(|| not_found("A running timer"))?;
    let id = add_time(&tx, &user, item_id, &entry)?;
    tx.execute("DELETE FROM timers WHERE user_id = ?", [user.id])?;
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

/// Stops the timer without recording anything.
pub async fn discard(State(app): State<App>, user: User) -> Result<Json<Value>> {
    app.db().execute("DELETE FROM timers WHERE user_id = ?", params![user.id])?;
    Ok(Json(json!({ "ok": true })))
}
