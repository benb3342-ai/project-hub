//! The wiki: pages written in Markdown, with every version kept.

use axum::Json;
use axum::extract::{Path, Query, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::attachments::{self, Holder};
use super::bin::{self, Kind};
use super::notifications::has_unread;
use super::required_text;
use super::{page_comments, page_drafts};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, conflict, invalid, not_found};
use crate::mentions::mentioned_numbers;
use crate::notifications::{self, Subject};
use crate::{App, db};

pub const MAX_BODY: usize = 1_000_000;

pub fn project_of_page(db: &Connection, id: i64) -> Result<i64> {
    db::value(db, "SELECT project_id FROM live_pages WHERE id = ?", [id])?.ok_or_else(|| not_found("That page"))
}

#[derive(Deserialize)]
pub struct Search {
    #[serde(default)]
    q: String,
}

/// Every page's title and place in the tree, or just the pages containing some text.
pub async fn list(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Query(search): Query<Search>,
) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    Ok(Json(db::rows(
        &db,
        "SELECT id, title, updated_at,
                (SELECT id FROM live_pages AS parents WHERE parents.id = pages.parent_id) AS parent_id
         FROM live_pages AS pages
         WHERE project_id = ?1 AND (?2 = '' OR instr(lower(title), lower(?2)) OR instr(lower(body), lower(?2)))
         ORDER BY position, title COLLATE NOCASE, id",
        params![project_id, search.q.trim()],
    )?))
}

#[derive(Deserialize)]
pub struct NewPage {
    title: String,
    #[serde(default)]
    body: String,
    parent_id: Option<i64>,
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewPage>,
) -> Result<Json<Value>> {
    let title = required_text(&new.title, "The page title", 200)?;
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Member)?;
    let id = insert(&tx, &user, project_id, &title, &new.body)?;
    if let Some(parent) = new.parent_id {
        put_under(&tx, project_id, id, parent)?;
    }
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

/// Adds a page at the end of the top level, and returns its id.
pub fn insert(db: &Connection, user: &User, project_id: i64, title: &str, body: &str) -> Result<i64> {
    db.execute(
        &format!("INSERT INTO pages (project_id, title, updated_by, updated_at) VALUES (?, ?, ?, {})", db::NOW),
        params![project_id, title, user.id],
    )?;
    let id = db.last_insert_rowid();
    place(db, project_id, id, None, None)?;
    save(db, user, id, 1, title, "", body)?;
    Ok(id)
}

/// Puts a page last under another.
pub fn put_under(db: &Connection, project_id: i64, id: i64, parent_id: i64) -> Result<()> {
    set_parent(db, project_id, id, Some(parent_id))?;
    place(db, project_id, id, Some(parent_id), None)
}

pub async fn get(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    require_role(&db, &user, project_of_page(&db, id)?, Role::Viewer)?;
    let mut page = db::row(
        &db,
        "SELECT pages.id, title, body, version, updated_at, users.name AS updated_by_name,
                (SELECT id FROM live_pages AS parents WHERE parents.id = pages.parent_id) AS parent_id
         FROM pages JOIN users ON users.id = updated_by WHERE pages.id = ?",
        [id],
    )?
    .ok_or_else(|| not_found("That page"))?;
    page["versions"] = json!(db::rows(
        &db,
        "SELECT version, title, users.name AS user_name, page_versions.created_at
         FROM page_versions JOIN users ON users.id = user_id WHERE page_id = ? ORDER BY version DESC",
        [id],
    )?);
    page["attachments"] = json!(attachments::list(&db, Holder::Page(id))?);
    page["comments"] = json!(page_comments::list(&db, &user, id)?);
    page["draft"] = json!(page_drafts::of(&db, id, &user)?);
    page["followers"] = json!(notifications::followers(&db, Subject::Page(id))?);
    page["is_unread"] = json!(has_unread(&db, &user, Subject::Page(id))?);
    Ok(Json(page))
}

pub async fn get_version(
    State(app): State<App>,
    user: User,
    Path((id, version)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let db = app.read();
    require_role(&db, &user, project_of_page(&db, id)?, Role::Viewer)?;
    let found = db::row(
        &db,
        "SELECT version, title, body FROM page_versions WHERE page_id = ? AND version = ?",
        [id, version],
    )?;
    Ok(Json(found.ok_or_else(|| not_found("That version"))?))
}

#[derive(Deserialize)]
pub struct PageChanges {
    title: String,
    body: String,
    parent_id: Option<i64>,
    /// The version the person started editing from.
    version: i64,
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<PageChanges>,
) -> Result<Json<Value>> {
    let title = required_text(&changes.title, "The page title", 200)?;
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = project_of_page(&tx, id)?;
    require_role(&tx, &user, project_id, Role::Member)?;
    let (version, old_title, old_body): (i64, String, String) =
        tx.query_row("SELECT version, title, body FROM pages WHERE id = ?", [id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
    if version != changes.version {
        return Err(conflict("Someone else changed this page while you were editing."));
    }
    if set_parent(&tx, project_id, id, changes.parent_id)? {
        place(&tx, project_id, id, changes.parent_id, None)?;
    }
    // Moving a page isn't a new version of what it says.
    if title != old_title || changes.body != old_body {
        save(&tx, &user, id, version + 1, &title, &old_body, &changes.body)?;
    }
    page_drafts::remove(&tx, id, &user)?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Move {
    parent_id: Option<i64>,
    /// The page to go in front of, or null to go last.
    before_id: Option<i64>,
}

/// Puts a page somewhere else in the tree. Nobody is told, because what it says hasn't changed.
pub async fn move_page(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(to): Json<Move>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = project_of_page(&tx, id)?;
    require_role(&tx, &user, project_id, Role::Member)?;
    set_parent(&tx, project_id, id, to.parent_id)?;
    place(&tx, project_id, id, to.parent_id, to.before_id)?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// Puts a page in front of another under the same parent, or last, and numbers them all again.
fn place(db: &Connection, project_id: i64, id: i64, parent_id: Option<i64>, before_id: Option<i64>) -> Result<()> {
    // The same pages that `list` shows there, which at the top includes those whose parent is in the bin.
    let mut order: Vec<i64> = db
        .prepare(
            "SELECT id FROM live_pages AS pages WHERE project_id = ?1 AND id <> ?2
               AND (SELECT id FROM live_pages AS parents WHERE parents.id = pages.parent_id) IS ?3
             ORDER BY position, title COLLATE NOCASE, id",
        )?
        .query_map(params![project_id, id, parent_id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let index = before_id.and_then(|before| order.iter().position(|other| *other == before)).unwrap_or(order.len());
    order.insert(index, id);
    let mut number = db.prepare("UPDATE pages SET position = ? WHERE id = ?")?;
    for (position, page) in order.iter().enumerate() {
        number.execute(params![position as i64 + 1, page])?;
    }
    Ok(())
}

/// Moves a page to the bin. Pages underneath show at the top level unless it is restored.
pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    require_role(&db, &user, project_of_page(&db, id)?, Role::Admin)?;
    bin::put(&db, &user, Kind::Page, id)?;
    Ok(Json(json!({ "ok": true })))
}

/// Writes the page's words, keeps a copy as one of its versions, and tells people about it.
fn save(db: &Connection, user: &User, id: i64, version: i64, title: &str, old_body: &str, body: &str) -> Result<()> {
    if body.len() > MAX_BODY {
        return Err(invalid("The page is too long. Split it into several pages."));
    }
    db.execute(
        &format!(
            "UPDATE pages SET title = ?, body = ?, version = ?, updated_by = ?, updated_at = {} WHERE id = ?",
            db::NOW
        ),
        params![title, body, version, user.id, id],
    )?;
    db.execute(
        "INSERT INTO page_versions (page_id, version, title, body, user_id, created_at)
         SELECT id, version, title, body, updated_by, updated_at FROM pages WHERE id = ?",
        [id],
    )?;
    let key: String =
        db.query_row("SELECT key FROM projects WHERE id = (SELECT project_id FROM pages WHERE id = ?)", [id], |row| {
            row.get(0)
        })?;
    db.execute("DELETE FROM page_items WHERE page_id = ?", [id])?;
    for number in mentioned_numbers(body, &key) {
        db.execute(
            "INSERT OR IGNORE INTO page_items (page_id, item_id)
             SELECT pages.id, item_id FROM pages JOIN every_number ON every_number.project_id = pages.project_id
             WHERE pages.id = ? AND number = ?",
            [id, number],
        )?;
    }
    notifications::follow_if_new(db, Subject::Page(id), user.id)?;
    let told = notifications::mentioned(db, Subject::Page(id), user.id, None, old_body, body)?;
    notifications::page_changed(db, id, user.id, told)
}

/// Puts a page under another, or at the top. Returns whether that moved it.
fn set_parent(db: &Connection, project_id: i64, id: i64, parent_id: Option<i64>) -> Result<bool> {
    if let Some(parent_id) = parent_id {
        if !db::exists(db, "SELECT 1 FROM live_pages WHERE id = ? AND project_id = ?", [parent_id, project_id])? {
            return Err(invalid("That parent page isn't in this project."));
        }
        // Walk up from the new parent, to make sure we don't meet the page itself.
        let mut above = Some(parent_id);
        while let Some(page) = above {
            if page == id {
                return Err(invalid("A page can't go underneath itself."));
            }
            above = db
                .query_row("SELECT parent_id FROM live_pages WHERE id = ?", [page], |row| row.get(0))
                .optional()?
                .flatten();
        }
    }
    // A page whose parent is in the bin looks as if it has none. Saving it shouldn't lose its place.
    let moved = db.execute(
        "UPDATE pages SET parent_id = ?1 WHERE id = ?2 AND parent_id IS NOT ?1
           AND (?1 IS NOT NULL OR parent_id IN (SELECT id FROM live_pages))",
        params![parent_id, id],
    )?;
    Ok(moved > 0)
}
