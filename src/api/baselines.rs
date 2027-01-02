//! Baselines: the dates a plan had when people agreed it, to see what has slipped since.

use axum::Json;
use axum::extract::{Path, State};
use chrono::NaiveDate;
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::required_text;
use super::timeline::working_days;
use crate::auth::{Role, User, require_role};
use crate::calendar::{WorkingDays, parse_date};
use crate::error::{Result, forbidden, invalid, not_found};
use crate::{App, db};

/// Latest first.
pub fn list(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT baselines.id, baselines.name, created_by, users.name AS created_by_name, baselines.created_at
         FROM baselines JOIN users ON users.id = created_by WHERE project_id = ? ORDER BY baselines.id DESC",
        [project_id],
    )?)
}

#[derive(Deserialize)]
pub struct NewBaseline {
    name: String,
}

/// Saves the dates that everything has now.
pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewBaseline>,
) -> Result<Json<Value>> {
    let name = required_text(&new.name, "The baseline's name", 100)?;
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Member)?;
    tx.execute(
        &format!("INSERT INTO baselines (project_id, name, created_by, created_at) VALUES (?, ?, ?, {})", db::NOW),
        params![project_id, name, user.id],
    )?;
    let id = tx.last_insert_rowid();
    // It is for everyone, so it holds private work too. `comparison` leaves that out for people who can't see it.
    db::view_as(&tx, db::ITSELF)?;
    let saved = tx.execute(
        "INSERT INTO baseline_items (baseline_id, item_id, title, start_date, due_date)
         SELECT ?, id, title, coalesce(start_date, due_date), coalesce(due_date, start_date)
         FROM live_items WHERE project_id = ? AND coalesce(start_date, due_date) IS NOT NULL",
        [id, project_id],
    )?;
    let milestones = tx.execute(
        "INSERT INTO baseline_milestones (baseline_id, milestone_id, name, date)
         SELECT ?, id, name, date FROM milestones WHERE project_id = ?",
        [id, project_id],
    )?;
    if saved + milestones == 0 {
        return Err(invalid("Nothing has dates yet, so there is no plan to save."));
    }
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

/// Finds a baseline's project and who saved it.
fn find(db: &Connection, id: i64) -> Result<(i64, i64)> {
    let found = db::row(db, "SELECT project_id, created_by FROM baselines WHERE id = ?", [id])?;
    let ids = found.and_then(|found| found["project_id"].as_i64().zip(found["created_by"].as_i64()));
    ids.ok_or_else(|| not_found("That baseline"))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    let (project_id, author) = find(&db, id)?;
    if require_role(&db, &user, project_id, Role::Member)? < Role::Admin && author != user.id {
        return Err(forbidden("Only the person who saved this baseline, or a project admin, can delete it."));
    }
    db.execute("DELETE FROM baselines WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn compare(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    let (project_id, _) = find(&db, id)?;
    require_role(&db, &user, project_id, Role::Viewer)?;
    Ok(Json(comparison(&db, project_id, id)?))
}

fn date_in(value: &Value) -> Option<NaiveDate> {
    value.as_str().and_then(parse_date)
}

/// How many working days later something is now, if it had a date then and still has.
fn slip(days: &WorkingDays, before: &Value, now: &Value) -> Value {
    json!(date_in(before).zip(date_in(now)).map(|(before, now)| days.days_later(before, now)))
}

/// Each thing in the baseline, with the dates it had and the ones it has now. Work that has been deleted
/// or moved to another project has no `item_id`.
pub fn comparison(db: &Connection, project_id: i64, id: i64) -> Result<Value> {
    let days = working_days(db, project_id)?;
    let mut items = db::rows(
        db,
        "SELECT items.id AS item_id, key || '-' || number AS key, coalesce(items.title, saved.title) AS title,
                saved.start_date, saved.due_date,
                coalesce(items.start_date, items.due_date) AS start_now, coalesce(items.due_date, items.start_date) AS due_now
         FROM baseline_items AS saved
         LEFT JOIN live_items AS items ON items.id = item_id AND items.project_id = ?2
         LEFT JOIN projects ON projects.id = items.project_id
         WHERE baseline_id = ?1
           AND (items.id IS NOT NULL OR item_id IS NULL OR item_id NOT IN (SELECT id FROM items WHERE is_private))
         ORDER BY saved.start_date, saved.rowid",
        [id, project_id],
    )?;
    for item in &mut items {
        item["slip"] = slip(&days, &item["due_date"], &item["due_now"]);
    }
    let mut milestones = db::rows(
        db,
        "SELECT milestone_id, coalesce(milestones.name, saved.name) AS name, saved.date, milestones.date AS date_now
         FROM baseline_milestones AS saved LEFT JOIN milestones ON milestones.id = milestone_id
         WHERE baseline_id = ? ORDER BY saved.date, saved.rowid",
        [id],
    )?;
    for milestone in &mut milestones {
        milestone["slip"] = slip(&days, &milestone["date"], &milestone["date_now"]);
    }
    let added = db::rows(
        db,
        "SELECT items.id AS item_id, key || '-' || number AS key, title
         FROM live_items AS items JOIN projects ON projects.id = project_id
         WHERE project_id = ?2 AND coalesce(start_date, due_date) IS NOT NULL
           AND items.id NOT IN (SELECT item_id FROM baseline_items WHERE baseline_id = ?1 AND item_id IS NOT NULL)
         ORDER BY items.start_date, items.id",
        [id, project_id],
    )?;
    let mut end = db::row(
        db,
        "SELECT (SELECT max(due_date) FROM baseline_items WHERE baseline_id = ?1) AS date,
                (SELECT max(coalesce(due_date, start_date)) FROM live_items AS items JOIN states ON states.id = state_id
                 WHERE items.project_id = ?2 AND category <> 'cancelled') AS date_now",
        [id, project_id],
    )?
    .unwrap_or_default();
    end["slip"] = slip(&days, &end["date"], &end["date_now"]);
    Ok(json!({ "id": id, "items": items, "milestones": milestones, "added": added, "end": end }))
}
