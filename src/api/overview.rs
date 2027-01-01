//! The links on a project's overview. The web interface works out the rest of that page from the project itself.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::required_text;
use crate::auth::{Role, User, require_role};
use crate::error::{Result, invalid, not_found};
use crate::{App, db};

const MOST_LINKS: i64 = 50;

#[derive(Deserialize)]
pub struct Link {
    title: String,
    address: String,
}

impl Link {
    fn checked(self) -> Result<Link> {
        let address = required_text(&self.address, "The address", 2000)?;
        // Anything else, such as javascript:, could do harm when someone follows it.
        let is_safe = ["https://", "http://", "mailto:"]
            .iter()
            .any(|start| address.get(..start.len()).is_some_and(|given| given.eq_ignore_ascii_case(start)));
        if !is_safe {
            return Err(invalid("The address must start with https://, http:// or mailto:"));
        }
        let title = if self.title.trim().is_empty() { address.clone() } else { self.title };
        Ok(Link { title: required_text(&title, "The name", 2000)?, address })
    }
}

pub fn links_of(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    let sql = "SELECT id, title, address FROM project_links WHERE project_id = ? ORDER BY title COLLATE NOCASE, id";
    Ok(db::rows(db, sql, [project_id])?)
}

pub async fn add_link(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(link): Json<Link>,
) -> Result<Json<Value>> {
    let link = link.checked()?;
    let db = app.db();
    require_role(&db, &user, project_id, Role::Member)?;
    if db::value(&db, "SELECT count(*) FROM project_links WHERE project_id = ?", [project_id])? >= Some(MOST_LINKS) {
        return Err(invalid(format!("A project can have at most {MOST_LINKS} links.")));
    }
    db.execute(
        "INSERT INTO project_links (project_id, title, address) VALUES (?, ?, ?)",
        params![project_id, link.title, link.address],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

fn open(db: &Connection, user: &User, id: i64) -> Result<()> {
    let project = db::value(db, "SELECT project_id FROM project_links WHERE id = ?", [id])?;
    require_role(db, user, project.ok_or_else(|| not_found("That link"))?, Role::Member)?;
    Ok(())
}

pub async fn change_link(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(link): Json<Link>,
) -> Result<Json<Value>> {
    let link = link.checked()?;
    let db = app.db();
    open(&db, &user, id)?;
    db.execute("UPDATE project_links SET title = ?, address = ? WHERE id = ?", params![link.title, link.address, id])?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete_link(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    open(&db, &user, id)?;
    db.execute("DELETE FROM project_links WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}
