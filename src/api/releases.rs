//! Releases, which say what goes out together and when, and modules, the parts that a product is made of.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::items::{History, apply_changes};
use super::{optional_date, required_text};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, conflict, invalid, not_found};
use crate::{App, db};

const LONGEST_NOTES: usize = 100_000;
const LONGEST_DESCRIPTION: usize = 2000;

fn done() -> Result<Json<Value>> {
    Ok(Json(json!({ "ok": true })))
}

// Releases

/// A project's releases, the next one first and then the ones that are out, without their notes.
pub fn releases_of(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT id, name, date, released_on FROM releases WHERE project_id = ?
         ORDER BY released_on IS NOT NULL, iif(released_on IS NULL, coalesce(date, '9999'), ''), released_on DESC, id",
        [project_id],
    )?)
}

fn find_release(db: &Connection, user: &User, id: i64, needed: Role) -> Result<Value> {
    let missing = || not_found("That release");
    let sql = "SELECT id, project_id, name, date, released_on, notes FROM releases WHERE id = ?";
    let release = db::row(db, sql, [id])?.ok_or_else(missing)?;
    require_role(db, user, release["project_id"].as_i64().unwrap_or_default(), needed)?;
    Ok(release)
}

pub async fn get_release(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    Ok(Json(find_release(&app.read(), &user, id, Role::Viewer)?))
}

#[derive(Deserialize)]
pub struct ReleaseFields {
    name: String,
    #[serde(default)]
    date: Value,
}

pub async fn create_release(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<ReleaseFields>,
) -> Result<Json<Value>> {
    let name = required_text(&new.name, "The release's name", 100)?;
    let date = optional_date(&new.date)?;
    let db = app.db();
    require_role(&db, &user, project_id, Role::Member)?;
    db.execute("INSERT INTO releases (project_id, name, date) VALUES (?, ?, ?)", params![project_id, name, date])?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

/// Changes any of `name`, `date` and `notes`. With `"released_on": null`, it isn't out after all.
pub async fn update_release(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<Map<String, Value>>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    find_release(&tx, &user, id, Role::Member)?;
    for (field, value) in &changes {
        let text = value.as_str().unwrap_or_default();
        let value = match field.as_str() {
            "name" => Some(required_text(text, "The release's name", 100)?),
            "date" => optional_date(value)?,
            "notes" if text.len() > LONGEST_NOTES => return Err(invalid("The release notes are too long.")),
            "notes" => Some(text.to_owned()),
            "released_on" if value.is_null() => None,
            _ => return Err(invalid(format!("A release's {field} can't be changed like that."))),
        };
        // Only the names above get this far.
        tx.execute(&format!("UPDATE releases SET {field} = ? WHERE id = ?"), params![value, id])?;
    }
    tx.commit()?;
    done()
}

/// Work in the release stays, without one.
pub async fn delete_release(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    find_release(&db, &user, id, Role::Member)?;
    db.execute("DELETE FROM releases WHERE id = ?", [id])?;
    done()
}

#[derive(Deserialize)]
pub struct Shipping {
    /// The day it went out.
    released_on: Value,
    /// The release that takes the unfinished work, or null for none.
    move_to: Option<i64>,
}

/// Marks a release as out. Its unfinished work goes to another release, or none.
pub async fn ship(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(shipping): Json<Shipping>,
) -> Result<Json<Value>> {
    let day = optional_date(&shipping.released_on)?.ok_or_else(|| invalid("Say which day it was released."))?;
    let mut db = app.db();
    let tx = db.transaction()?;
    let release = find_release(&tx, &user, id, Role::Member)?;
    if !release["released_on"].is_null() {
        return Err(conflict("That release is out already."));
    }
    if let Some(next) = shipping.move_to {
        let next = find_release(&tx, &user, next, Role::Member)?;
        if next["project_id"] != release["project_id"] || next["id"] == release["id"] || !next["released_on"].is_null()
        {
            return Err(invalid("Move unfinished work to another release in this project that isn't out yet."));
        }
    }
    // Private work moves on too, even if this person can't see it.
    db::view_as(&tx, db::ITSELF)?;
    let change = |release: Option<i64>| Map::from_iter([("release_id".to_owned(), json!(release))]);
    // Work belongs to the release of whatever it is inside. What is finished inside something that moves on
    // did go out in this one, so it has to say so itself.
    for item in finished_inside_unfinished(&tx, id)? {
        apply_changes(&tx, &user, item, change(Some(id)), History::Record)?;
    }
    let unfinished = ids(
        &tx,
        "SELECT items.id FROM live_items AS items JOIN states ON states.id = state_id
         WHERE release_id = ? AND category NOT IN ('done', 'cancelled')",
        id,
    )?;
    for &item in &unfinished {
        apply_changes(&tx, &user, item, change(shipping.move_to), History::Record)?;
    }
    tx.execute("UPDATE releases SET released_on = ? WHERE id = ?", params![day, id])?;
    tx.commit()?;
    Ok(Json(json!({ "moved": unfinished.len() })))
}

fn ids(db: &Connection, sql: &str, id: i64) -> Result<Vec<i64>> {
    Ok(db.prepare(sql)?.query_map([id], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
}

fn finished_inside_unfinished(db: &Connection, release_id: i64) -> Result<Vec<i64>> {
    ids(
        db,
        "WITH RECURSIVE moving(id) AS (
             SELECT items.id FROM live_items AS items JOIN states ON states.id = state_id
             WHERE release_id = ? AND category NOT IN ('done', 'cancelled')
             UNION
             SELECT children.id FROM live_items AS children JOIN moving ON parent_id = moving.id
             JOIN states ON states.id = children.state_id
             WHERE release_id IS NULL AND category NOT IN ('done', 'cancelled'))
         SELECT items.id FROM live_items AS items JOIN states ON states.id = state_id
         WHERE parent_id IN (SELECT id FROM moving) AND release_id IS NULL AND category = 'done'",
        release_id,
    )
}

// Modules

pub fn modules_of(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT modules.id, modules.name, description, lead_id, users.name AS lead_name
         FROM modules LEFT JOIN users ON users.id = lead_id WHERE project_id = ? ORDER BY modules.name",
        [project_id],
    )?)
}

#[derive(Deserialize)]
pub struct ModuleFields {
    name: String,
    #[serde(default)]
    description: String,
    /// Who looks after it.
    lead_id: Option<i64>,
}

impl ModuleFields {
    fn checked(&self, db: &Connection, project_id: i64) -> Result<String> {
        if self.description.chars().count() > LONGEST_DESCRIPTION {
            return Err(invalid(format!("The description can be at most {LONGEST_DESCRIPTION} characters.")));
        }
        let is_member = "SELECT 1 FROM memberships WHERE user_id = ? AND project_id = ?";
        if let Some(lead) = self.lead_id
            && !db::exists(db, is_member, [lead, project_id])?
        {
            return Err(invalid("Choose someone in this project to look after it."));
        }
        required_text(&self.name, "The module's name", 100)
    }
}

pub async fn create_module(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<ModuleFields>,
) -> Result<Json<Value>> {
    let db = app.db();
    require_role(&db, &user, project_id, Role::Member)?;
    let name = new.checked(&db, project_id)?;
    db.execute(
        "INSERT INTO modules (project_id, name, description, lead_id) VALUES (?, ?, ?, ?)",
        params![project_id, name, new.description.trim(), new.lead_id],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

fn project_of_module(db: &Connection, user: &User, id: i64) -> Result<i64> {
    let project_id = db::value(db, "SELECT project_id FROM modules WHERE id = ?", [id])?;
    let project_id = project_id.ok_or_else(|| not_found("That module"))?;
    require_role(db, user, project_id, Role::Member)?;
    Ok(project_id)
}

pub async fn update_module(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(module): Json<ModuleFields>,
) -> Result<Json<Value>> {
    let db = app.db();
    let project_id = project_of_module(&db, &user, id)?;
    let name = module.checked(&db, project_id)?;
    db.execute(
        "UPDATE modules SET name = ?, description = ?, lead_id = ? WHERE id = ?",
        params![name, module.description.trim(), module.lead_id, id],
    )?;
    done()
}

/// Work in the module stays, without one.
pub async fn delete_module(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    project_of_module(&db, &user, id)?;
    db.execute("DELETE FROM modules WHERE id = ?", [id])?;
    done()
}
