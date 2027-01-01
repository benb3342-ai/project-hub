//! Templates: details that new work can start with, such as the headings of a bug report.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::details::{self, Details};
use super::required_text;
use crate::auth::{Role, User, require_role};
use crate::error::{Result, invalid, not_found};
use crate::{App, db};

const MOST_TEMPLATES: i64 = 100;

#[derive(Deserialize)]
pub struct Template {
    name: String,
    details: Details,
}

/// A project's templates, with only what is needed to choose one.
pub fn templates_of(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    let stored: Vec<(i64, String, String)> = db
        .prepare_cached("SELECT id, name, details FROM templates WHERE project_id = ? ORDER BY name")?
        .query_map([project_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let summary = |(id, name, details): (i64, String, String)| {
        let details = details::read(db, project_id, &details)?;
        Ok(json!({
            "id": id,
            "name": name,
            "type": details.get("type").unwrap_or(&json!("story")),
            "work_type_id": details.get("work_type_id"),
            "title": details.get("title").unwrap_or(&json!("")),
        }))
    };
    stored.into_iter().map(summary).collect()
}

/// A template's project, name and details.
fn find(db: &Connection, id: i64) -> Result<(i64, String, Details)> {
    let (project_id, name, stored): (i64, String, String) = db
        .query_row("SELECT project_id, name, details FROM templates WHERE id = ?", [id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()?
        .ok_or_else(|| not_found("That template"))?;
    Ok((project_id, name, details::read(db, project_id, &stored)?))
}

/// What new work starts with, given the template someone chose and anything else they set.
pub fn fill_in(db: &Connection, project_id: i64, template_id: &Value, chosen: Details) -> Result<Details> {
    let id = template_id.as_i64().ok_or_else(|| invalid("Choose a template."))?;
    match find(db, id)? {
        (owner, _, details) if owner == project_id => Ok(details::combine(details, chosen)),
        _ => Err(not_found("That template")),
    }
}

pub async fn get(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    let (project_id, name, details) = find(&db, id)?;
    require_role(&db, &user, project_id, Role::Viewer)?;
    Ok(Json(json!({ "id": id, "name": name, "details": details })))
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<Template>,
) -> Result<Json<Value>> {
    let name = required_text(&new.name, "The template's name", 50)?;
    let db = app.db();
    require_role(&db, &user, project_id, Role::Member)?;
    if db::value(&db, "SELECT count(*) FROM templates WHERE project_id = ?", [project_id])? >= Some(MOST_TEMPLATES) {
        return Err(invalid(format!("A project can have at most {MOST_TEMPLATES} templates.")));
    }
    let details = details::checked(&db, project_id, &new.details)?;
    db.execute(
        "INSERT INTO templates (project_id, name, details) VALUES (?, ?, ?)",
        params![project_id, name, json!(details).to_string()],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(new): Json<Template>,
) -> Result<Json<Value>> {
    let name = required_text(&new.name, "The template's name", 50)?;
    let db = app.db();
    let (project_id, ..) = find(&db, id)?;
    require_role(&db, &user, project_id, Role::Member)?;
    let details = details::checked(&db, project_id, &new.details)?;
    db.execute(
        "UPDATE templates SET name = ?, details = ? WHERE id = ?",
        params![name, json!(details).to_string(), id],
    )?;
    Ok(Json(json!({ "ok": true })))
}

/// Deletes a template. Work that started from it stays as it is.
pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    let (project_id, ..) = find(&db, id)?;
    require_role(&db, &user, project_id, Role::Member)?;
    db.execute("DELETE FROM templates WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}
