//! Saved versions of an estimate, to see what changed between them. Approving one saves a version too.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::estimates::{open, whole};
use crate::auth::{Role, User};
use crate::error::{Result, forbidden, invalid, not_found};
use crate::{App, db};

/// What an estimate's own record says about progress and approval, which isn't part of what was estimated.
const NOT_KEPT: [&str; 4] = ["id", "approved_at", "approved_by_name", "hours_spent"];
const NOT_KEPT_OF_LINES: [&str; 3] = ["item_id", "item_key", "hours_spent"];

/// Saves the estimate as it is now, as its next version.
pub fn save(db: &Connection, user: &User, project_id: i64, id: i64, name: &str, is_approved: bool) -> Result<i64> {
    let mut content = whole(db, project_id, id)?;
    if let Some(estimate) = content.as_object_mut() {
        estimate.retain(|field, _| !NOT_KEPT.contains(&field.as_str()));
    }
    for line in content["lines"].as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) {
        line.retain(|field, _| !NOT_KEPT_OF_LINES.contains(&field.as_str()));
    }
    db.execute(
        &format!(
            "INSERT INTO estimate_versions (estimate_id, number, name, is_approved, content, created_by, created_at)
             SELECT ?1, 1 + coalesce(max(number), 0), ?2, ?3, ?4, ?5, {} FROM estimate_versions WHERE estimate_id = ?1",
            db::NOW
        ),
        params![id, name, is_approved, content.to_string(), user.id],
    )?;
    Ok(db.last_insert_rowid())
}

/// The id for a new task or cost (`list` is "lines" or "costs"). SQLite would give it the id of the last one
/// if that had been deleted, and then comparing versions would take one for the other.
pub fn unused_id(db: &Connection, estimate_id: i64, list: &str) -> Result<i64> {
    let table = if list == "lines" { "estimate_lines" } else { "estimate_costs" };
    let sql = format!(
        "SELECT 1 + max(coalesce((SELECT max(id) FROM {table}), 0),
                        coalesce((SELECT max(entry.value ->> '$.id')
                                  FROM estimate_versions, json_each(content, '$.{list}') AS entry
                                  WHERE estimate_id = ?), 0))"
    );
    Ok(db::value(db, &sql, [estimate_id])?.unwrap_or(1))
}

/// Latest first, with enough to tell them apart.
pub async fn list(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    open(&db, &user, id, Role::Member)?;
    Ok(Json(db::rows(
        &db,
        "SELECT estimate_versions.id, number, estimate_versions.name, is_approved, estimate_versions.created_at,
                created_by, users.name AS created_by_name, content ->> '$.cost' AS cost, content ->> '$.hours' AS hours
         FROM estimate_versions JOIN users ON users.id = created_by WHERE estimate_id = ? ORDER BY number DESC",
        [id],
    )?))
}

#[derive(Deserialize)]
pub struct NewVersion {
    #[serde(default)]
    name: String,
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(new): Json<NewVersion>,
) -> Result<Json<Value>> {
    let name = new.name.trim();
    if name.chars().count() > 100 {
        return Err(invalid("The version's name can be at most 100 characters."));
    }
    let mut db = app.db();
    let tx = db.transaction()?;
    let (project_id, _) = open(&tx, &user, id, Role::Member)?;
    let version = save(&tx, &user, project_id, id, name, false)?;
    tx.commit()?;
    Ok(Json(json!({ "id": version })))
}

/// The whole estimate as it was, in the same form as the estimate itself.
pub async fn get(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    let (estimate_id, content): (i64, String) = db
        .query_row("SELECT estimate_id, content FROM estimate_versions WHERE id = ?", [id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?
        .ok_or_else(|| not_found("That version"))?;
    open(&db, &user, estimate_id, Role::Member)?;
    Ok(Json(serde_json::from_str(&content).map_err(crate::error::internal)?))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    let (estimate_id, author, is_approved): (i64, i64, bool) = db
        .query_row("SELECT estimate_id, created_by, is_approved FROM estimate_versions WHERE id = ?", [id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()?
        .ok_or_else(|| not_found("That version"))?;
    let is_admin = open(&db, &user, estimate_id, Role::Admin).is_ok();
    open(&db, &user, estimate_id, Role::Member)?;
    if is_approved && !is_admin {
        return Err(forbidden("Only a project admin can delete a version that was approved."));
    }
    if !is_admin && author != user.id {
        return Err(forbidden("Only the person who saved this version, or a project admin, can delete it."));
    }
    db.execute("DELETE FROM estimate_versions WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}
