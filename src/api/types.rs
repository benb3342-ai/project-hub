//! Types of work that a project adds to the built-in ones, such as Risk or Site visit.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::fields::replace_shown_on;
use super::required_text;
use crate::auth::{Role, User, require_role};
use crate::error::{Result, conflict, invalid, not_found};
use crate::{App, db};

pub const BUILT_IN: [&str; 5] = ["epic", "feature", "story", "bug", "task"];
/// The built-in types that a new one can work like.
const BASES: [&str; 4] = ["epic", "feature", "story", "task"];
/// `web/src/type-icons.tsx` draws these.
const ICONS: [&str; 20] = [
    "warning", "swap", "pin", "wrench", "shield", "question", "bulb", "phone", "clock", "calendar", "document", "box",
    "truck", "person", "flask", "flag", "ring", "key", "server", "lock",
];
pub const COLOURS: [&str; 8] = ["red", "amber", "green", "teal", "blue", "purple", "pink", "grey"];
const MOST_TYPES: i64 = 50;

/// Columns that say how to draw a work item's type, for lists that cover several projects.
/// They are empty for the built-in types.
pub const LOOK: &str = "
    (SELECT name FROM work_types WHERE id = work_type_id) AS type_name,
    (SELECT icon FROM work_types WHERE id = work_type_id) AS type_icon,
    (SELECT colour FROM work_types WHERE id = work_type_id) AS type_colour";

#[derive(Deserialize)]
pub struct NewType {
    name: String,
    base: String,
    icon: String,
    colour: String,
}

#[derive(Deserialize)]
pub struct TypeChanges {
    name: Option<String>,
    base: Option<String>,
    icon: Option<String>,
    colour: Option<String>,
}

fn checked_name(name: &str) -> Result<String> {
    let name = required_text(name, "The type's name", 50)?;
    if BUILT_IN.contains(&name.to_lowercase().as_str()) {
        return Err(conflict(format!("There is already a built-in type called {name}.")));
    }
    Ok(name)
}

/// Checks a word is one of ours.
pub fn check_word(word: &str, allowed: &[&str], what: &str) -> Result<()> {
    if allowed.contains(&word) { Ok(()) } else { Err(invalid(format!("That isn't {what} we recognise."))) }
}

pub fn types_of(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT id, name, base, icon, colour FROM work_types WHERE project_id = ? ORDER BY name",
        [project_id],
    )?)
}

/// The built-in type that one of a project's own works like.
pub fn base_of(db: &Connection, project_id: i64, type_id: &Value) -> Result<String> {
    let sql = "SELECT base FROM work_types WHERE id = ? AND project_id = ?";
    let base = type_id.as_i64().map(|id| db::value(db, sql, [id, project_id])).transpose()?.flatten();
    base.ok_or_else(|| invalid("That type isn't available in this project."))
}

/// What people call a work item's type.
pub fn name_for(db: &Connection, item_id: i64) -> Result<String> {
    let sql = "SELECT coalesce((SELECT name FROM work_types WHERE id = work_type_id), type) FROM items WHERE id = ?";
    db::value(db, sql, [item_id])?.ok_or_else(|| not_found("That work item"))
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewType>,
) -> Result<Json<Value>> {
    let name = checked_name(&new.name)?;
    check_word(&new.base, &BASES, "a level")?;
    check_word(&new.icon, &ICONS, "an icon")?;
    check_word(&new.colour, &COLOURS, "a colour")?;
    let db = app.db();
    require_role(&db, &user, project_id, Role::Admin)?;
    if db::value(&db, "SELECT count(*) FROM work_types WHERE project_id = ?", [project_id])? >= Some(MOST_TYPES) {
        return Err(invalid(format!("A project can have at most {MOST_TYPES} types of its own.")));
    }
    db.execute(
        "INSERT INTO work_types (project_id, name, base, icon, colour) VALUES (?, ?, ?, ?, ?)",
        params![project_id, name, new.base, new.icon, new.colour],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

/// Finds a type, checks the person can change it, and returns its project.
fn open(db: &Connection, user: &User, id: i64) -> Result<i64> {
    let project_id = db::value(db, "SELECT project_id FROM work_types WHERE id = ?", [id])?
        .ok_or_else(|| not_found("That type of work"))?;
    require_role(db, user, project_id, Role::Admin)?;
    Ok(project_id)
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<TypeChanges>,
) -> Result<Json<Value>> {
    let name = changes.name.map(|name| checked_name(&name)).transpose()?;
    for (word, allowed, what) in [
        (&changes.base, &BASES[..], "a level"),
        (&changes.icon, &ICONS[..], "an icon"),
        (&changes.colour, &COLOURS[..], "a colour"),
    ] {
        word.as_ref().map(|word| check_word(word, allowed, what)).transpose()?;
    }
    let db = app.db();
    open(&db, &user, id)?;
    // Moving existing work to another level could break up what is inside what.
    let is_used_at_another_level = "SELECT 1 FROM items WHERE work_type_id = ?1 AND type <> ?2";
    if let Some(base) = &changes.base
        && db::exists(&db, is_used_at_another_level, params![id, base])?
    {
        return Err(conflict(
            "There is work of this type, or some in the bin, so its level can't change. Add another type instead.",
        ));
    }
    db.execute(
        "UPDATE work_types SET name = coalesce(?, name), base = coalesce(?, base), icon = coalesce(?, icon),
                colour = coalesce(?, colour) WHERE id = ?",
        params![name, changes.base, changes.icon, changes.colour, id],
    )?;
    Ok(Json(json!({ "ok": true })))
}

/// Deletes a type. Work that had it becomes the built-in type it worked like.
pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = open(&tx, &user, id)?;
    let base = base_of(&tx, project_id, &json!(id))?;
    replace_shown_on(&tx, project_id, &id.to_string(), &base)?;
    tx.execute(
        "UPDATE rules SET type = ? WHERE type = ? AND project_id = ?",
        params![base, id.to_string(), project_id],
    )?;
    tx.execute("DELETE FROM work_types WHERE id = ?", [id])?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}
