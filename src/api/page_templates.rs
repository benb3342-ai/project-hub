//! A project's own templates for wiki pages. The web interface adds a few that every project has.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::pages::MAX_BODY;
use super::required_text;
use crate::auth::{Role, User, require_role};
use crate::error::{Result, invalid, not_found};
use crate::{App, db};

const MOST_TEMPLATES: i64 = 100;

#[derive(Deserialize)]
pub struct PageTemplate {
    name: String,
    body: String,
}

impl PageTemplate {
    fn checked(self) -> Result<PageTemplate> {
        if self.body.len() > MAX_BODY {
            return Err(invalid("The template is too long."));
        }
        Ok(PageTemplate { name: required_text(&self.name, "The template's name", 50)?, ..self })
    }
}

pub async fn list(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    let sql = "SELECT id, name, body FROM page_templates WHERE project_id = ? ORDER BY name COLLATE NOCASE, id";
    Ok(Json(db::rows(&db, sql, [project_id])?))
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<PageTemplate>,
) -> Result<Json<Value>> {
    let new = new.checked()?;
    let db = app.db();
    require_role(&db, &user, project_id, Role::Member)?;
    let count = "SELECT count(*) FROM page_templates WHERE project_id = ?";
    if db::value(&db, count, [project_id])? >= Some(MOST_TEMPLATES) {
        return Err(invalid(format!("A project can have at most {MOST_TEMPLATES} page templates.")));
    }
    db.execute(
        "INSERT INTO page_templates (project_id, name, body) VALUES (?, ?, ?)",
        params![project_id, new.name, new.body],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

fn open(db: &Connection, user: &User, id: i64) -> Result<()> {
    let project = db::value(db, "SELECT project_id FROM page_templates WHERE id = ?", [id])?;
    require_role(db, user, project.ok_or_else(|| not_found("That template"))?, Role::Member)?;
    Ok(())
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(new): Json<PageTemplate>,
) -> Result<Json<Value>> {
    let new = new.checked()?;
    let db = app.db();
    open(&db, &user, id)?;
    db.execute("UPDATE page_templates SET name = ?, body = ? WHERE id = ?", params![new.name, new.body, id])?;
    Ok(Json(json!({ "ok": true })))
}

/// Deletes a template. Pages that started from it stay as they are.
pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    open(&db, &user, id)?;
    db.execute("DELETE FROM page_templates WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}
