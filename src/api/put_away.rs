//! Putting projects away. An archived project can still be read, but nothing in it changes until someone
//! brings it back. A deleted project is hidden, and waits 30 days in case someone wants it back.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::bin::DAYS_TO_KEEP;
use crate::audit::{self, Kind};
use crate::auth::{Role, User, role_in};
use crate::error::{Result, forbidden, invalid, not_found};
use crate::{App, db};

/// Finds a project, whether or not it is archived, and checks the person is an admin of it.
fn open(db: &Connection, user: &User, id: i64, is_deleted: bool) -> Result<String> {
    let missing = || not_found("That project");
    let sql = "SELECT key FROM projects WHERE id = ? AND (deleted_at IS NOT NULL) = ?";
    let key = db::value(db, sql, params![id, is_deleted])?.ok_or_else(missing)?;
    match role_in(db, user, id)?.ok_or_else(missing)? {
        Role::Admin => Ok(key),
        _ => Err(forbidden("You need the admin role to do that.")),
    }
}

/// The archived projects someone can read, and the deleted ones they can bring back.
pub async fn list(State(app): State<App>, user: User) -> Result<Json<Value>> {
    let db = app.read();
    let archived = db::rows(
        &db,
        "SELECT id, key, name, archived_at,
                iif(?2, 'admin', (SELECT role FROM memberships WHERE project_id = projects.id AND user_id = ?1)) AS role
         FROM projects WHERE archived_at IS NOT NULL AND deleted_at IS NULL
           AND (?2 OR id IN (SELECT project_id FROM memberships WHERE user_id = ?1))
         ORDER BY name COLLATE NOCASE",
        params![user.id, user.is_admin],
    )?;
    let deleted = db::rows(
        &db,
        "SELECT projects.id, key, projects.name, deleted_at, users.name AS deleted_by_name,
                date(deleted_at, ?3 || ' days') AS kept_until
         FROM projects LEFT JOIN users ON users.id = deleted_by WHERE deleted_at IS NOT NULL
           AND (?2 OR projects.id IN (SELECT project_id FROM memberships WHERE user_id = ?1 AND role = 'admin'))
         ORDER BY deleted_at DESC, projects.id",
        params![user.id, user.is_admin, DAYS_TO_KEEP],
    )?;
    Ok(Json(json!({ "archived": archived, "deleted": deleted })))
}

#[derive(Deserialize)]
pub struct Archive {
    is_archived: bool,
}

pub async fn archive(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(change): Json<Archive>,
) -> Result<Json<Value>> {
    let db = app.db();
    open(&db, &user, id, false)?;
    db.execute(
        &format!("UPDATE projects SET archived_at = iif(?, coalesce(archived_at, {}), NULL) WHERE id = ?", db::NOW),
        params![change.is_archived, id],
    )?;
    let what = if change.is_archived { "archived" } else { "brought back" };
    audit::note(&db, user.id, Kind::Project, format!("{what} the project {}", audit::project_name(&db, id)?))?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Confirmation {
    /// The project's key, typed again so that nobody deletes the wrong one.
    key: String,
}

pub async fn delete(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(typed): Json<Confirmation>,
) -> Result<Json<Value>> {
    let db = app.db();
    let key = open(&db, &user, id, false)?;
    if !typed.key.trim().eq_ignore_ascii_case(&key) {
        return Err(invalid(format!("Type {key} to delete this project.")));
    }
    let sql = format!("UPDATE projects SET deleted_at = {}, deleted_by = ? WHERE id = ?", db::NOW);
    db.execute(&sql, [user.id, id])?;
    audit::note(&db, user.id, Kind::Project, format!("deleted the project {}", audit::project_name(&db, id)?))?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn restore(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    open(&db, &user, id, true)?;
    db.execute("UPDATE projects SET deleted_at = NULL, deleted_by = NULL WHERE id = ?", [id])?;
    audit::note(&db, user.id, Kind::Project, format!("restored the project {}", audit::project_name(&db, id)?))?;
    Ok(Json(json!({ "ok": true })))
}

/// Deletes projects for good once they have waited long enough.
/// Returns the names of their files, to remove once the change is saved.
pub fn delete_old(db: &Connection, days: i64) -> Result<Vec<String>> {
    let old = "SELECT id FROM projects WHERE deleted_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ? || ' days')";
    let files = db
        .prepare(&format!(
            "SELECT stored_name FROM attachments WHERE item_id IN (SELECT id FROM items WHERE project_id IN ({old}))
                OR page_id IN (SELECT id FROM pages WHERE project_id IN ({old}))",
            old = old.replace('?', "?1")
        ))?
        .query_map([-days], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    db.execute(&format!("DELETE FROM projects WHERE id IN ({old})"), [-days])?;
    Ok(files)
}
