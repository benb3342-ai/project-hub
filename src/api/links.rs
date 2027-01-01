//! Links between work items that say how they are connected, without affecting any dates.
//! Work that waits for other work is in `timeline.rs`.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

use super::items::{key_and_title, project_of_item, record};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, invalid, not_found};
use crate::{App, db};

/// How each kind reads from the other end.
fn opposite(kind: &str) -> Result<&'static str> {
    match kind {
        "relates_to" => Ok("relates_to"),
        "duplicates" => Ok("duplicated_by"),
        "duplicated_by" => Ok("duplicates"),
        "caused_by" => Ok("causes"),
        "causes" => Ok("caused_by"),
        _ => Err(not_found("That kind of link")),
    }
}

/// The form a link is stored in, as `schema/11-templates-repeats-links.sql` explains.
pub fn stored(id: i64, kind: &str, other: i64) -> Result<(i64, &str, i64)> {
    let opposite = opposite(kind)?;
    Ok(match kind {
        "relates_to" => (id.min(other), kind, id.max(other)),
        "duplicates" | "caused_by" => (id, kind, other),
        _ => (other, opposite, id),
    })
}

/// What a work item is linked to. Each `kind` is how the link reads from this item.
/// Work that has moved to a project the person can't open is left out.
pub fn links_of(db: &Connection, user: &User, item_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT found.kind, items.id, projects.key || '-' || number AS key, title, type, work_type_id, start_date,
                due_date, states.name AS state_name
         FROM (SELECT kind, other_id AS id FROM links WHERE item_id = ?1
               UNION ALL
               SELECT CASE kind WHEN 'duplicates' THEN 'duplicated_by' WHEN 'caused_by' THEN 'causes' ELSE kind END,
                      item_id FROM links WHERE other_id = ?1) AS found
         JOIN live_items AS items ON items.id = found.id JOIN projects ON projects.id = items.project_id
         JOIN states ON states.id = state_id
         WHERE ?2 OR items.project_id IN (SELECT project_id FROM memberships WHERE user_id = ?3)
         ORDER BY items.id",
        params![item_id, user.is_admin, user.id],
    )?)
}

/// Adds the same line to both items' histories, each worded from its own side.
fn record_both(db: &Connection, user: &User, id: i64, kind: &str, other: i64, is_added: bool) -> Result<()> {
    for (item, field, linked) in [(id, kind, other), (other, opposite(kind)?, id)] {
        let name = key_and_title(db, linked)?;
        let (old, new) = if is_added { (None, name) } else { (name, None) };
        record(db, item, user.id, field, old.as_deref(), new.as_deref())?;
    }
    Ok(())
}

pub async fn add(
    State(app): State<App>,
    user: User,
    Path((id, kind, other)): Path<(i64, String, i64)>,
) -> Result<Json<Value>> {
    let (from, stored_kind, to) = stored(id, &kind, other)?;
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = project_of_item(&tx, id)?;
    require_role(&tx, &user, project_id, Role::Member)?;
    if id == other {
        return Err(invalid("A work item can't be linked to itself."));
    }
    if !db::exists(&tx, "SELECT 1 FROM live_items WHERE id = ? AND project_id = ?", [other, project_id])? {
        return Err(invalid("Choose a work item in the same project."));
    }
    let is_there = "SELECT 1 FROM links WHERE item_id = ? AND kind = ? AND other_id = ?";
    if db::exists(&tx, is_there, params![to, stored_kind, from])? {
        return Err(invalid("Those two are already linked the other way round. Remove that link first."));
    }
    let sql = "INSERT OR IGNORE INTO links (item_id, kind, other_id) VALUES (?, ?, ?)";
    if tx.execute(sql, params![from, stored_kind, to])? > 0 {
        record_both(&tx, &user, id, &kind, other, true)?;
    }
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn remove(
    State(app): State<App>,
    user: User,
    Path((id, kind, other)): Path<(i64, String, i64)>,
) -> Result<Json<Value>> {
    let (from, stored_kind, to) = stored(id, &kind, other)?;
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_of_item(&tx, id)?, Role::Member)?;
    let sql = "DELETE FROM links WHERE item_id = ? AND kind = ? AND other_id = ?";
    if tx.execute(sql, params![from, stored_kind, to])? > 0 {
        record_both(&tx, &user, id, &kind, other, false)?;
    }
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}
