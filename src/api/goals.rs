//! Goals: what the work is for. They don't belong to a project, so the work for one can be in several.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::items::project_of_item;
use super::{optional_date, progress, required_text};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, forbidden, invalid, not_found};
use crate::{App, db};

const MOST_MEASURES: usize = 10;
const LONGEST_DESCRIPTION: usize = 5000;
const STATUSES: [&str; 3] = ["open", "met", "missed"];

fn done() -> Result<Json<Value>> {
    Ok(Json(json!({ "ok": true })))
}

/// Every goal, with its measures and how much of its work is done. Everyone with an account can see them.
fn load(db: &Connection, user: &User, id: Option<i64>) -> Result<Vec<Value>> {
    let mut goals = db::rows(
        db,
        "SELECT goals.id, goals.name, description, owner_id, users.name AS owner_name, due_date, status,
                ?2 OR owner_id = ?3 OR created_by = ?3 AS is_mine
         FROM goals JOIN users ON users.id = owner_id WHERE ?1 IS NULL OR goals.id = ?1
         ORDER BY status <> 'open', due_date IS NULL, due_date, goals.name COLLATE NOCASE",
        params![id, user.is_admin, user.id],
    )?;
    let mut work = progress::of_linked(db, "SELECT goal_id AS owner, item_id FROM goal_items")?;
    for goal in &mut goals {
        let id = goal["id"].as_i64().unwrap_or_default();
        goal["measures"] = json!(db::rows(
            db,
            "SELECT id, name, start, target, current, unit FROM goal_measures WHERE goal_id = ? ORDER BY position",
            [id],
        )?);
        goal["work"] = work.remove(&id).unwrap_or_else(progress::none);
    }
    Ok(goals)
}

pub async fn list(State(app): State<App>, user: User) -> Result<Json<Value>> {
    let db = app.read();
    Ok(Json(json!({ "goals": load(&db, &user, None)?, "can_add": progress::can_work_somewhere(&db, &user)? })))
}

/// One goal, with the linked work that the person can open.
pub async fn get(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    let mut goal = load(&db, &user, Some(id))?.pop().ok_or_else(|| not_found("That goal"))?;
    goal["items"] = json!(db::rows(
        &db,
        "SELECT items.id, projects.key || '-' || number AS key, title, type,
                work_types.name AS type_name, work_types.icon AS type_icon, work_types.colour AS type_colour,
                states.name AS state_name, category, due_date, projects.name AS project_name
         FROM goal_items JOIN live_items AS items ON items.id = item_id JOIN projects ON projects.id = items.project_id
         JOIN states ON states.id = state_id LEFT JOIN work_types ON work_types.id = work_type_id
         WHERE goal_id = ?1 AND projects.deleted_at IS NULL
           AND (?2 OR items.project_id IN (SELECT project_id FROM memberships WHERE user_id = ?3))
         ORDER BY projects.name COLLATE NOCASE, number",
        params![id, user.is_admin, user.id],
    )?);
    let linked = db::viewing_as(&db, db::ITSELF, || {
        let sql = "SELECT count(*) FROM goal_items JOIN live_items AS items ON items.id = item_id
                   JOIN projects ON projects.id = project_id WHERE goal_id = ? AND projects.deleted_at IS NULL";
        db::value::<i64>(&db, sql, [id])
    })?;
    goal["hidden"] = json!(linked.unwrap_or_default() - goal["items"].as_array().map_or(0, Vec::len) as i64);
    Ok(Json(goal))
}

#[derive(Deserialize)]
pub struct Measure {
    /// Empty for a new one.
    id: Option<i64>,
    name: String,
    start: f64,
    target: f64,
    /// Where it is now. Leave out for where it starts.
    current: Option<f64>,
    #[serde(default)]
    unit: String,
}

#[derive(Deserialize)]
pub struct GoalFields {
    name: String,
    #[serde(default)]
    description: String,
    /// Leave out for whoever is asking.
    owner_id: Option<i64>,
    #[serde(default)]
    due_date: Value,
    /// "open", "met" or "missed".
    status: Option<String>,
    /// All of them. Any that are left out are deleted.
    #[serde(default)]
    measures: Vec<Measure>,
}

fn check_number(number: f64) -> Result<f64> {
    if number.is_finite() && number.abs() < 1e12 { Ok(number) } else { Err(invalid("That number is too large.")) }
}

/// Saves everything about a goal except its work.
fn save(db: &Connection, user: &User, id: i64, goal: &GoalFields) -> Result<()> {
    let name = required_text(&goal.name, "The goal", 200)?;
    if goal.description.chars().count() > LONGEST_DESCRIPTION {
        return Err(invalid(format!("The description can be at most {LONGEST_DESCRIPTION} characters.")));
    }
    if goal.measures.len() > MOST_MEASURES {
        return Err(invalid(format!("A goal can have at most {MOST_MEASURES} measures.")));
    }
    let owner = goal.owner_id.unwrap_or(user.id);
    if !db::exists(db, "SELECT 1 FROM users WHERE id = ?", [owner])? {
        return Err(invalid("Choose someone with an account to own the goal."));
    }
    let status = goal.status.as_deref().unwrap_or("open");
    if !STATUSES.contains(&status) {
        return Err(invalid("A goal is open, met or missed."));
    }
    db.execute(
        "UPDATE goals SET name = ?, description = ?, owner_id = ?, due_date = ?, status = ? WHERE id = ?",
        params![name, goal.description.trim(), owner, optional_date(&goal.due_date)?, status, id],
    )?;
    let kept: Vec<i64> = goal.measures.iter().filter_map(|measure| measure.id).collect();
    db.execute(
        "DELETE FROM goal_measures WHERE goal_id = ? AND id NOT IN (SELECT value FROM json_each(?))",
        params![id, json!(kept).to_string()],
    )?;
    for (position, measure) in goal.measures.iter().enumerate() {
        let name = required_text(&measure.name, "A measure's name", 100)?;
        let unit = measure.unit.trim();
        if unit.chars().count() > 20 {
            return Err(invalid("A measure's unit can be at most 20 characters."));
        }
        let (start, target) = (check_number(measure.start)?, check_number(measure.target)?);
        if start == target {
            return Err(invalid(format!("{name} starts where it should end up, so there is nothing to measure.")));
        }
        let current = check_number(measure.current.unwrap_or(start))?;
        let position = position as i64;
        let Some(measure_id) = measure.id else {
            db.execute(
                "INSERT INTO goal_measures (goal_id, name, start, target, current, unit, position)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
                params![id, name, start, target, current, unit, position],
            )?;
            continue;
        };
        let changed = db.execute(
            "UPDATE goal_measures SET name = ?, start = ?, target = ?, current = ?, unit = ?, position = ?
             WHERE id = ? AND goal_id = ?",
            params![name, start, target, current, unit, position, measure_id, id],
        )?;
        if changed == 0 {
            return Err(not_found("One of those measures"));
        }
    }
    Ok(())
}

fn require_owner(db: &Connection, user: &User, id: i64) -> Result<()> {
    let sql = "SELECT owner_id = ?2 OR created_by = ?2 FROM goals WHERE id = ?1";
    match db::value::<bool>(db, sql, [id, user.id])? {
        None => Err(not_found("That goal")),
        Some(is_theirs) if is_theirs || user.is_admin => Ok(()),
        Some(_) => Err(forbidden("Only a goal's owner, whoever added it, or an administrator can change it.")),
    }
}

pub async fn create(State(app): State<App>, user: User, Json(new): Json<GoalFields>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    if !progress::can_work_somewhere(&tx, &user)? {
        return Err(forbidden("You need to be able to change work in a project to add a goal."));
    }
    tx.execute(
        &format!("INSERT INTO goals (name, owner_id, created_by, created_at) VALUES ('', ?1, ?1, {})", db::NOW),
        [user.id],
    )?;
    let id = tx.last_insert_rowid();
    save(&tx, &user, id, &new)?;
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(goal): Json<GoalFields>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    require_owner(&tx, &user, id)?;
    save(&tx, &user, id, &goal)?;
    tx.commit()?;
    done()
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    require_owner(&db, &user, id)?;
    db.execute("DELETE FROM goals WHERE id = ?", [id])?;
    done()
}

#[derive(Deserialize)]
pub struct Reading {
    current: f64,
}

/// Says where a measure is now.
pub async fn set_measure(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(reading): Json<Reading>,
) -> Result<Json<Value>> {
    let db = app.db();
    let goal = db::value(&db, "SELECT goal_id FROM goal_measures WHERE id = ?", [id])?;
    require_owner(&db, &user, goal.ok_or_else(|| not_found("That measure"))?)?;
    db.execute("UPDATE goal_measures SET current = ? WHERE id = ?", params![check_number(reading.current)?, id])?;
    done()
}

/// Says that some work is for a goal. Anyone who can change the work can do this.
pub async fn link(State(app): State<App>, user: User, Path((id, item)): Path<(i64, i64)>) -> Result<Json<Value>> {
    let db = app.db();
    require_role(&db, &user, project_of_item(&db, item)?, Role::Member)?;
    if !db::exists(&db, "SELECT 1 FROM goals WHERE id = ?", [id])? {
        return Err(not_found("That goal"));
    }
    db.execute("INSERT OR IGNORE INTO goal_items (goal_id, item_id) VALUES (?, ?)", [id, item])?;
    done()
}

pub async fn unlink(State(app): State<App>, user: User, Path((id, item)): Path<(i64, i64)>) -> Result<Json<Value>> {
    let db = app.db();
    let project_id = project_of_item(&db, item)?;
    if require_owner(&db, &user, id).is_err() {
        require_role(&db, &user, project_id, Role::Member)?;
    }
    db.execute("DELETE FROM goal_items WHERE goal_id = ? AND item_id = ?", [id, item])?;
    done()
}

/// The goals that a work item is for.
pub fn goals_of(db: &Connection, item_id: i64) -> Result<Vec<Value>> {
    let sql = "SELECT id, name, status FROM goals JOIN goal_items ON goal_id = id WHERE item_id = ? ORDER BY name";
    Ok(db::rows(db, sql, [item_id])?)
}
