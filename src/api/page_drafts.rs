//! What people have typed into wiki pages and not saved yet. Each person has one draft of a page, and only they see it.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::pages::{MAX_BODY, project_of_page};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, invalid};
use crate::{App, db};

#[derive(Deserialize)]
pub struct Draft {
    title: String,
    body: String,
    parent_id: Option<i64>,
    /// The version of the page they started from.
    version: i64,
}

pub fn of(db: &Connection, page_id: i64, user: &User) -> Result<Option<Value>> {
    let sql = "SELECT title, body, parent_id, version, saved_at FROM page_drafts WHERE page_id = ? AND user_id = ?";
    Ok(db::row(db, sql, [page_id, user.id])?)
}

pub fn remove(db: &Connection, page_id: i64, user: &User) -> Result<()> {
    db.execute("DELETE FROM page_drafts WHERE page_id = ? AND user_id = ?", [page_id, user.id])?;
    Ok(())
}

pub async fn save(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(draft): Json<Draft>,
) -> Result<Json<Value>> {
    if draft.body.len() > MAX_BODY || draft.title.len() > 1000 {
        return Err(invalid("The page is too long. Split it into several pages."));
    }
    let db = app.db();
    let project_id = project_of_page(&db, id)?;
    require_role(&db, &user, project_id, Role::Member)?;
    db.execute(
        &format!(
            "INSERT OR REPLACE INTO page_drafts (page_id, user_id, title, body, parent_id, version, saved_at)
             VALUES (?1, ?2, ?3, ?4, (SELECT id FROM pages WHERE id = ?5 AND project_id = ?6), ?7, {})",
            db::NOW
        ),
        params![id, user.id, draft.title, draft.body, draft.parent_id, project_id, draft.version],
    )?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    require_role(&db, &user, project_of_page(&db, id)?, Role::Viewer)?;
    remove(&db, id, &user)?;
    Ok(Json(json!({ "ok": true })))
}
