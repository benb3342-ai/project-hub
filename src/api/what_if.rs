//! What-if plans: a copy of a project's dates that people can change freely, then use or throw away.
//! Only the dates that differ are kept, so the rest of the plan stays up to date by itself.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, State};
use chrono::NaiveDate;
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::items::{History, apply_changes};
use super::timeline::{Planned, load_plan};
use super::{check_date_order, critical_path, optional_date, required_text};
use crate::auth::{Role, User, require_role};
use crate::calendar::{WorkingDays, parse_date};
use crate::error::{Result, forbidden, invalid, not_found};
use crate::{App, db};

const MOST_PLANS: i64 = 50;

/// Latest first. Trying things out is for the team, so viewers don't see these.
pub fn list(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT plans.id, plans.name, created_by, users.name AS created_by_name, plans.created_at
         FROM what_if_plans AS plans JOIN users ON users.id = created_by WHERE project_id = ? ORDER BY plans.id DESC",
        [project_id],
    )?)
}

/// Checks the person can change a what-if plan, and returns its project and who made it.
fn open(db: &Connection, user: &User, id: i64) -> Result<(i64, i64, Role)> {
    let found = db::row(db, "SELECT project_id, created_by FROM what_if_plans WHERE id = ?", [id])?;
    let ids = found.and_then(|found| found["project_id"].as_i64().zip(found["created_by"].as_i64()));
    let (project_id, author) = ids.ok_or_else(|| not_found("That plan"))?;
    Ok((project_id, author, require_role(db, user, project_id, Role::Member)?))
}

/// Checks that a plan belongs to a project that the person can change.
pub fn check(db: &Connection, user: &User, project_id: i64, id: i64) -> Result<()> {
    if open(db, user, id)?.0 == project_id { Ok(()) } else { Err(not_found("That plan")) }
}

/// Puts a plan's own dates in place of the real ones.
pub fn overlay(db: &Connection, id: i64, items: &mut HashMap<i64, Planned>) -> Result<()> {
    let mut statement =
        db.prepare_cached("SELECT item_id, start_date, due_date FROM what_if_dates WHERE plan_id = ?")?;
    let mut rows = statement.query([id])?;
    while let Some(row) = rows.next()? {
        let item = items.get_mut(&row.get(0)?).filter(|item| !item.is_finished && !item.is_elsewhere);
        if let Some(item) = item {
            (item.start, item.due) = (parse_date(&row.get::<_, String>(1)?), parse_date(&row.get::<_, String>(2)?));
        }
    }
    Ok(())
}

/// What a plan changes, and when the real plan ends, for the timeline to show beside it.
pub fn describe(
    db: &Connection,
    project_id: i64,
    id: i64,
    days: &WorkingDays,
    tried: &HashMap<i64, Planned>,
) -> Result<Value> {
    let real = load_plan(db, project_id, None)?;
    let mut changes: Vec<_> = tried
        .iter()
        .filter_map(|(item, now)| {
            let (before, (start, due)) = (real.get(item)?.span(), now.span()?);
            let slip = before.map(|(_, end)| days.days_later(end, due));
            (before != Some((start, due))).then_some((start, *item, due, slip))
        })
        .collect();
    changes.sort();
    let changes: Vec<Value> = changes
        .into_iter()
        .map(|(start, item, due, slip)| {
            json!({ "item_id": item, "start_date": start.to_string(), "due_date": due.to_string(), "slip": slip })
        })
        .collect();
    let name: Option<String> = db::value(db, "SELECT name FROM what_if_plans WHERE id = ?", [id])?;
    Ok(
        json!({ "id": id, "name": name, "changes": changes, "real_end": critical_path::find(db, project_id, None)?["end"] }),
    )
}

#[derive(Deserialize)]
pub struct NewPlan {
    name: String,
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewPlan>,
) -> Result<Json<Value>> {
    let db = app.db();
    require_role(&db, &user, project_id, Role::Member)?;
    Ok(Json(json!({ "id": add(&db, &user, project_id, &new.name)? })))
}

pub fn add(db: &Connection, user: &User, project_id: i64, name: &str) -> Result<i64> {
    let name = required_text(name, "The plan's name", 100)?;
    if db::value(db, "SELECT count(*) FROM what_if_plans WHERE project_id = ?", [project_id])? >= Some(MOST_PLANS) {
        return Err(invalid(format!("A project can have at most {MOST_PLANS} what-if plans. Delete one first.")));
    }
    db.execute(
        &format!("INSERT INTO what_if_plans (project_id, name, created_by, created_at) VALUES (?, ?, ?, {})", db::NOW),
        params![project_id, name, user.id],
    )?;
    Ok(db.last_insert_rowid())
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    let (_, author, role) = open(&db, &user, id)?;
    if role < Role::Admin && author != user.id {
        return Err(forbidden("Only the person who made this plan, or a project admin, can delete it."));
    }
    db.execute("DELETE FROM what_if_plans WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Dates {
    start_date: Value,
    due_date: Value,
}

/// Gives a piece of work other dates in the plan.
pub async fn move_item(
    State(app): State<App>,
    user: User,
    Path((id, item_id)): Path<(i64, i64)>,
    Json(dates): Json<Dates>,
) -> Result<Json<Value>> {
    let (start, due) = (optional_date(&dates.start_date)?, optional_date(&dates.due_date)?);
    check_date_order(start.as_deref(), due.as_deref())?;
    let span = start.as_deref().and_then(parse_date).zip(due.as_deref().and_then(parse_date));
    let (start, due) = span.ok_or_else(|| invalid("Give it a start date and a due date."))?;
    let db = app.db();
    let (project_id, ..) = open(&db, &user, id)?;
    if !db::exists(&db, "SELECT 1 FROM live_items WHERE id = ? AND project_id = ?", [item_id, project_id])? {
        return Err(not_found("That work item"));
    }
    save(&db, id, item_id, start, due)?;
    Ok(Json(json!({ "ok": true })))
}

pub fn save(db: &Connection, id: i64, item_id: i64, start: NaiveDate, due: NaiveDate) -> Result<()> {
    db.prepare_cached(
        "INSERT OR REPLACE INTO what_if_dates (plan_id, item_id, start_date, due_date) VALUES (?, ?, ?, ?)",
    )?
    .execute(params![id, item_id, start.to_string(), due.to_string()])?;
    Ok(())
}

/// Puts a piece of work back to its real dates.
pub async fn put_back(
    State(app): State<App>,
    user: User,
    Path((id, item_id)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let db = app.db();
    open(&db, &user, id)?;
    db.execute("DELETE FROM what_if_dates WHERE plan_id = ? AND item_id = ?", [id, item_id])?;
    Ok(Json(json!({ "ok": true })))
}

/// Makes the plan real. Each change goes in its work item's history, and the what-if plan is then finished with.
pub async fn apply(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let (project_id, ..) = open(&tx, &user, id)?;
    // Scheduling can have moved private work, which has to move with the rest.
    db::view_as(&tx, db::ITSELF)?;
    let (real, tried) = (load_plan(&tx, project_id, None)?, load_plan(&tx, project_id, Some(id))?);
    let mut changed = 0;
    for (item, now) in &tried {
        let Some((start, due)) = now.span().filter(|span| real[item].span() != Some(*span)) else { continue };
        apply_changes(&tx, &user, *item, dates(start, due), History::Record)?;
        changed += 1;
    }
    tx.execute("DELETE FROM what_if_plans WHERE id = ?", [id])?;
    tx.commit()?;
    Ok(Json(json!({ "changed": changed })))
}

pub fn dates(start: NaiveDate, due: NaiveDate) -> Map<String, Value> {
    Map::from_iter([
        ("start_date".to_owned(), json!(start.to_string())),
        ("due_date".to_owned(), json!(due.to_string())),
    ])
}
