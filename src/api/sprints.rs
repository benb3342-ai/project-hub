//! Planning, running and finishing sprints, and the burndown chart's data.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::items::{History, apply_changes};
use super::{amount, check_date_order, optional_date, required_text};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, conflict, invalid, not_found};
use crate::{App, db};

struct Sprint {
    project_id: i64,
    team_id: i64,
    status: String,
    start_date: Option<String>,
    end_date: Option<String>,
}

fn find(db: &Connection, id: i64) -> Result<Sprint> {
    db.query_row("SELECT project_id, team_id, status, start_date, end_date FROM sprints WHERE id = ?", [id], |row| {
        Ok(Sprint {
            project_id: row.get(0)?,
            team_id: row.get(1)?,
            status: row.get(2)?,
            start_date: row.get(3)?,
            end_date: row.get(4)?,
        })
    })
    .optional()?
    .ok_or_else(|| not_found("That sprint"))
}

/// Saves today's totals for every running sprint in a project. Call this after
/// any change that could affect them; the last call each day is the one that counts.
pub fn snapshot_active(db: &Connection, project_id: i64) -> Result<()> {
    // Epics and features are left out because their work is in the stories below
    // them, and cancelled work is left out because nobody is going to do it.
    db.prepare_cached(
        "INSERT OR REPLACE INTO sprint_days (sprint_id, day, total_items, done_items, total_points, done_points)
         SELECT sprints.id, date('now'),
                count(work.id), count(work.id) FILTER (WHERE category = 'done'),
                coalesce(sum(points), 0), coalesce(sum(points) FILTER (WHERE category = 'done'), 0)
         FROM sprints
         LEFT JOIN (SELECT items.id, sprint_id, points, category FROM live_items AS items JOIN states ON states.id = state_id
                    WHERE type NOT IN ('epic', 'feature') AND category <> 'cancelled') AS work
                ON work.sprint_id = sprints.id
         WHERE sprints.project_id = ? AND status = 'active'
         GROUP BY sprints.id",
    )?
    .execute([project_id])?;
    Ok(())
}

#[derive(Deserialize)]
pub struct NewSprint {
    name: String,
    #[serde(default)]
    goal: String,
    /// Leave out to use the project's first team.
    team_id: Option<i64>,
    #[serde(default)]
    start_date: Value,
    #[serde(default)]
    end_date: Value,
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewSprint>,
) -> Result<Json<Value>> {
    let name = required_text(&new.name, "The sprint name", 100)?;
    let (start, end) = (optional_date(&new.start_date)?, optional_date(&new.end_date)?);
    check_date_order(start.as_deref(), end.as_deref())?;
    let db = app.db();
    require_role(&db, &user, project_id, Role::Member)?;
    let team: Option<i64> = db::value(
        &db,
        "SELECT id FROM teams WHERE project_id = ?1 AND (?2 IS NULL OR id = ?2) ORDER BY id LIMIT 1",
        params![project_id, new.team_id],
    )?;
    let team = team.ok_or_else(|| invalid("That team isn't in this project."))?;
    db.execute(
        "INSERT INTO sprints (project_id, team_id, name, goal, start_date, end_date) VALUES (?, ?, ?, ?, ?, ?)",
        params![project_id, team, name, new.goal.trim(), start, end],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<Map<String, Value>>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let sprint = find(&tx, id)?;
    require_role(&tx, &user, sprint.project_id, Role::Member)?;
    if sprint.status == "completed" {
        return Err(conflict("A completed sprint can't be changed."));
    }
    for (field, value) in &changes {
        if field == "capacity" {
            let capacity = value.as_f64().map(|points| amount(points, "The capacity")).transpose()?;
            tx.execute("UPDATE sprints SET capacity = ? WHERE id = ?", params![capacity, id])?;
            continue;
        }
        let value = match field.as_str() {
            "name" => Some(required_text(value.as_str().unwrap_or_default(), "The sprint name", 100)?),
            "goal" => Some(value.as_str().unwrap_or_default().trim().to_owned()),
            "start_date" | "end_date" => optional_date(value)?,
            _ => return Err(invalid(format!("Sprints have no field called {field}."))),
        };
        // The match above has refused any name that isn't one of our columns.
        tx.execute(&format!("UPDATE sprints SET {field} = ? WHERE id = ?"), params![value, id])?;
    }
    let sprint = find(&tx, id)?;
    check_date_order(sprint.start_date.as_deref(), sprint.end_date.as_deref())?;
    if sprint.status == "active" && (sprint.start_date.is_none() || sprint.end_date.is_none()) {
        return Err(invalid("A running sprint needs a start and an end date."));
    }
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    let sprint = find(&db, id)?;
    require_role(&db, &user, sprint.project_id, Role::Member)?;
    if sprint.status != "planned" {
        return Err(conflict("Only a sprint that hasn't started can be deleted."));
    }
    // Its work items go back to the backlog.
    db.execute("DELETE FROM sprints WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn start(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let sprint = find(&tx, id)?;
    require_role(&tx, &user, sprint.project_id, Role::Member)?;
    if sprint.status != "planned" {
        return Err(conflict("This sprint has already started."));
    }
    if sprint.start_date.is_none() || sprint.end_date.is_none() {
        return Err(invalid("Give the sprint a start and an end date first."));
    }
    if db::exists(&tx, "SELECT 1 FROM sprints WHERE team_id = ? AND status = 'active'", [sprint.team_id])? {
        return Err(conflict("This team already has a sprint running. Complete that one first."));
    }
    tx.execute("UPDATE sprints SET status = 'active' WHERE id = ?", [id])?;
    snapshot_active(&tx, sprint.project_id)?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Completion {
    /// Where unfinished work goes: another sprint, or nothing for the backlog.
    move_to: Option<i64>,
}

pub async fn complete(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(completion): Json<Completion>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let sprint = find(&tx, id)?;
    require_role(&tx, &user, sprint.project_id, Role::Member)?;
    if sprint.status != "active" {
        return Err(conflict("Only a running sprint can be completed."));
    }
    if let Some(next) = completion.move_to {
        let next = find(&tx, next)?;
        if next.team_id != sprint.team_id || next.status != "planned" {
            return Err(invalid("Move unfinished work to a planned sprint for the same team."));
        }
    }
    // Save the final totals before unfinished work leaves, so the burndown stays true.
    snapshot_active(&tx, sprint.project_id)?;
    tx.execute("UPDATE sprints SET status = 'completed' WHERE id = ?", [id])?;
    let unfinished: Vec<i64> = tx
        .prepare(
            "SELECT items.id FROM live_items AS items JOIN states ON states.id = state_id
             WHERE sprint_id = ? AND category NOT IN ('done', 'cancelled')",
        )?
        .query_map([id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for item in &unfinished {
        let change = Map::from_iter([("sprint_id".to_owned(), json!(completion.move_to))]);
        apply_changes(&tx, &user, *item, change, History::Record)?;
    }
    tx.commit()?;
    Ok(Json(json!({ "moved": unfinished.len() })))
}

pub async fn burndown(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    let sprint = find(&db, id)?;
    require_role(&db, &user, sprint.project_id, Role::Viewer)?;
    let days = db::rows(
        &db,
        "SELECT day, total_items, done_items, total_points, done_points FROM sprint_days
         WHERE sprint_id = ? ORDER BY day",
        [id],
    )?;
    let today: Option<String> = db::value(&db, "SELECT date('now')", [])?;
    Ok(Json(json!({
        "start_date": sprint.start_date,
        "end_date": sprint.end_date,
        "status": sprint.status,
        "today": today,
        "days": days,
    })))
}
