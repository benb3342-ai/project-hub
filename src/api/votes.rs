//! Votes, which show what work people want most. Anyone who can see a work item has one vote for it.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::Connection;
use serde_json::{Value, json};

use super::items::project_of_item;
use crate::App;
use crate::auth::{Role, User, require_role};
use crate::db;
use crate::error::Result;

/// Who has voted for a work item, in the order of their names.
pub fn voters(db: &Connection, item_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT users.id, name FROM votes JOIN users ON users.id = user_id WHERE item_id = ? ORDER BY name COLLATE NOCASE",
        [item_id],
    )?)
}

fn change(app: &App, user: &User, id: i64, sql: &str) -> Result<Json<Value>> {
    let db = app.db();
    require_role(&db, user, project_of_item(&db, id)?, Role::Viewer)?;
    db.execute(sql, [id, user.id])?;
    Ok(Json(json!({ "voters": voters(&db, id)? })))
}

pub async fn add(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    change(&app, &user, id, "INSERT OR IGNORE INTO votes (item_id, user_id) VALUES (?, ?)")
}

pub async fn remove(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    change(&app, &user, id, "DELETE FROM votes WHERE item_id = ? AND user_id = ?")
}
