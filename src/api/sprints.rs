//! Planning, running and finishing sprints, and the data for their charts and reports.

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

/// Saves today's totals, and what it holds, for every running sprint in a project. Call this after
/// any change that could affect them; the last call each day is the one that counts.
pub fn snapshot_active(db: &Connection, project_id: i64) -> Result<()> {
    // The totals are the same for everyone, so they include private work.
    db::viewing_as(db, db::ITSELF, || save_totals(db, project_id))
}

fn save_totals(db: &Connection, project_id: i64) -> Result<()> {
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
    record_work(db, project_id)
}

/// Keeps `sprint_work` up to date, so that a sprint's report can say what was added, finished or taken out.
fn record_work(db: &Connection, project_id: i64) -> Result<()> {
    db.prepare_cached(
        "INSERT INTO sprint_work (sprint_id, item_id, points, outcome)
         SELECT sprints.id, items.id, points, CASE WHEN category IN ('done', 'cancelled') THEN category ELSE 'unfinished' END
         FROM sprints JOIN live_items AS items ON items.sprint_id = sprints.id JOIN states ON states.id = state_id
         WHERE sprints.project_id = ? AND status = 'active' AND type NOT IN ('epic', 'feature')
         ON CONFLICT (sprint_id, item_id) DO UPDATE SET points = excluded.points, outcome = excluded.outcome",
    )?
    .execute([project_id])?;
    db.prepare_cached(
        "UPDATE sprint_work SET outcome = 'removed'
         WHERE sprint_id IN (SELECT id FROM sprints WHERE project_id = ? AND status = 'active')
           AND NOT EXISTS (SELECT 1 FROM live_items AS items WHERE items.id = item_id
                             AND items.sprint_id = sprint_work.sprint_id AND type NOT IN ('epic', 'feature'))",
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
    begin(&tx, id, sprint.project_id)?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// Starts a sprint, and notes what was planned for it.
pub fn begin(db: &Connection, id: i64, project_id: i64) -> Result<()> {
    db.execute("UPDATE sprints SET status = 'active' WHERE id = ?", [id])?;
    snapshot_active(db, project_id)?;
    db.execute("UPDATE sprint_work SET is_planned = 1, planned_points = points WHERE sprint_id = ?", [id])?;
    Ok(())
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
    // Private work moves on too, even if this person can't see it.
    db::view_as(&tx, db::ITSELF)?;
    let unfinished = finish(&tx, id, sprint.project_id)?;
    for item in &unfinished {
        let change = Map::from_iter([("sprint_id".to_owned(), json!(completion.move_to))]);
        apply_changes(&tx, &user, *item, change, History::Record)?;
    }
    tx.commit()?;
    Ok(Json(json!({ "moved": unfinished.len() })))
}

/// Completes a sprint, and returns the work that is unfinished, which needs somewhere else to go.
/// Look as `db::ITSELF` first, so that private work isn't left behind.
pub fn finish(db: &Connection, id: i64, project_id: i64) -> Result<Vec<i64>> {
    // Save the final totals before unfinished work leaves, so the burndown stays true.
    snapshot_active(db, project_id)?;
    db.execute("UPDATE sprints SET status = 'completed' WHERE id = ?", [id])?;
    Ok(db
        .prepare(
            "SELECT items.id FROM live_items AS items JOIN states ON states.id = state_id
             WHERE sprint_id = ? AND category NOT IN ('done', 'cancelled')",
        )?
        .query_map([id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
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

/// What the sprint held at the start, and what became of each piece of work.
pub async fn report(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    let sprint = find(&db, id)?;
    require_role(&db, &user, sprint.project_id, Role::Viewer)?;
    // Work that has since been deleted, or moved to a project this person may not see, still counts but has no name.
    let work = db::rows(
        &db,
        "SELECT items.id, key || '-' || number AS key, title, type, work_type_id, is_planned, planned_points,
                sprint_work.points, outcome
         FROM sprint_work
         LEFT JOIN live_items AS items ON items.id = item_id AND items.project_id = ?2
         LEFT JOIN projects ON projects.id = items.project_id
         WHERE sprint_work.sprint_id = ?1 ORDER BY items.rank IS NULL, items.rank, items.id",
        [id, sprint.project_id],
    )?;
    // Sprints completed before version 1.14 have daily totals but no record of their work.
    let is_recorded = !work.is_empty()
        || !db::exists(&db, "SELECT 1 FROM sprint_days WHERE sprint_id = ? AND total_items > 0", [id])?;
    Ok(Json(json!({ "is_recorded": is_recorded, "work": work })))
}

/// What each completed sprint planned and finished, oldest first.
pub async fn velocity(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    // For sprints completed before version 1.14, what was planned is what they held at the end of their first day.
    let sprints = db::rows(
        &db,
        "SELECT sprints.id, team_id, name, start_date, end_date, last.done_items, last.done_points,
                coalesce(planned.items, first.total_items) AS planned_items,
                coalesce(planned.points, first.total_points) AS planned_points
         FROM sprints
         JOIN sprint_days AS last ON last.sprint_id = sprints.id
              AND last.day = (SELECT max(day) FROM sprint_days WHERE sprint_id = sprints.id)
         JOIN sprint_days AS first ON first.sprint_id = sprints.id
              AND first.day = (SELECT min(day) FROM sprint_days WHERE sprint_id = sprints.id)
         LEFT JOIN (SELECT sprint_id, count(*) FILTER (WHERE is_planned) AS items,
                           coalesce(sum(planned_points), 0) AS points
                    FROM sprint_work GROUP BY sprint_id) AS planned ON planned.sprint_id = sprints.id
         WHERE project_id = ? AND status = 'completed' ORDER BY end_date, sprints.id",
        [project_id],
    )?;
    Ok(Json(json!(sprints)))
}
