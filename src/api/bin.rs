//! The bin. Deleted work items, wiki pages, comments and estimates wait here, in case someone wants them back.
//!
//! Something in the bin stays in its own table with `deleted_at` filled in, which hides it from
//! the `live_` views that everything else reads. It keeps its links, so restoring it puts them back.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::attachments::{self, Holder};
use super::{items, put_away, sprints};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, forbidden, not_found};
use crate::{App, db};

pub const DAYS_TO_KEEP: i64 = 30;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Item,
    Page,
    Comment,
    PageComment,
    Estimate,
}

impl Kind {
    const ALL: [Kind; 5] = [Kind::Item, Kind::Page, Kind::Comment, Kind::PageComment, Kind::Estimate];

    fn parse(name: &str) -> Result<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.name() == name).ok_or_else(|| not_found("That kind of thing"))
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Item => "item",
            Kind::Page => "page",
            Kind::Comment => "comment",
            Kind::PageComment => "page_comment",
            Kind::Estimate => "estimate",
        }
    }

    fn table(self) -> &'static str {
        match self {
            Kind::Item => "items",
            Kind::Page => "pages",
            Kind::Comment => "comments",
            Kind::PageComment => "page_comments",
            Kind::Estimate => "estimates",
        }
    }

    /// Where the files attached to it are listed, for the kinds that can have any.
    fn holder(self, id: i64) -> Option<Holder> {
        match self {
            Kind::Item => Some(Holder::Item(id)),
            Kind::Page => Some(Holder::Page(id)),
            Kind::Comment | Kind::PageComment | Kind::Estimate => None,
        }
    }
}

/// Puts something in the bin. Check first that the person is allowed to delete it.
pub fn put(db: &Connection, user: &User, kind: Kind, id: i64) -> Result<()> {
    db.execute(
        &format!("UPDATE {} SET deleted_at = {}, deleted_by = ? WHERE id = ?", kind.table(), db::NOW),
        [user.id, id],
    )?;
    Ok(())
}

/// Finds something in the bin, checks the person could have deleted it, and returns its project.
/// That means project admins, and people who wrote a comment themselves.
fn open(db: &Connection, user: &User, kind: Kind, id: i64) -> Result<i64> {
    let missing = || not_found("What you chose in the bin");
    let sql = match kind {
        Kind::Comment => {
            "SELECT project_id, user_id FROM comments JOIN live_items ON live_items.id = item_id
             WHERE comments.id = ? AND comments.deleted_at IS NOT NULL"
        }
        Kind::PageComment => {
            "SELECT project_id, user_id FROM page_comments JOIN live_pages ON live_pages.id = page_id
             WHERE page_comments.id = ? AND page_comments.deleted_at IS NOT NULL"
        }
        _ => &format!("SELECT project_id, NULL FROM {} WHERE id = ? AND deleted_at IS NOT NULL", kind.table()),
    };
    let (project_id, author): (i64, Option<i64>) =
        db.query_row(sql, [id], |row| Ok((row.get(0)?, row.get(1)?))).optional()?.ok_or_else(missing)?;
    let role = require_role(db, user, project_id, Role::Member)?;
    if role < Role::Admin && author != Some(user.id) {
        return Err(forbidden("Only a project admin can do that."));
    }
    Ok(project_id)
}

/// What the person can restore in a project, most recently deleted first.
pub async fn list(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    let role = require_role(&db, &user, project_id, Role::Member)?;
    Ok(Json(db::rows(
        &db,
        "SELECT kind, bin.id, title, type, type_name, key, users.name AS deleted_by_name, bin.deleted_at,
                date(bin.deleted_at, ?4 || ' days') AS kept_until
         FROM (
             SELECT 'item' AS kind, items.id, title, type,
                    (SELECT name FROM work_types WHERE id = work_type_id) AS type_name, key || '-' || number AS key, items.deleted_by, items.deleted_at,
                    project_id, NULL AS author_id
             FROM items JOIN projects ON projects.id = project_id
             UNION ALL
             SELECT 'page', id, title, NULL, NULL, NULL, deleted_by, deleted_at, project_id, NULL FROM pages
             UNION ALL
             SELECT 'comment', comments.id, substr(body, 1, 200), NULL, NULL, key || '-' || number, comments.deleted_by,
                    comments.deleted_at, project_id, user_id
             FROM comments JOIN live_items AS items ON items.id = item_id JOIN projects ON projects.id = project_id
             UNION ALL
             -- For these, the key is the title of the page.
             SELECT 'page_comment', page_comments.id, substr(page_comments.body, 1, 200), NULL, NULL, title,
                    page_comments.deleted_by, page_comments.deleted_at, project_id, user_id
             FROM page_comments JOIN live_pages AS pages ON pages.id = page_id
             UNION ALL
             SELECT 'estimate', id, name, NULL, NULL, NULL, deleted_by, deleted_at, project_id, NULL FROM estimates
         ) AS bin LEFT JOIN users ON users.id = bin.deleted_by
         WHERE bin.deleted_at IS NOT NULL AND project_id = ?1 AND (?2 OR author_id = ?3)
         ORDER BY bin.deleted_at DESC, bin.id DESC",
        params![project_id, role == Role::Admin, user.id, DAYS_TO_KEEP],
    )?))
}

pub async fn restore(State(app): State<App>, user: User, Path((kind, id)): Path<(String, i64)>) -> Result<Json<Value>> {
    let kind = Kind::parse(&kind)?;
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = open(&tx, &user, kind, id)?;
    tx.execute(&format!("UPDATE {} SET deleted_at = NULL, deleted_by = NULL WHERE id = ?", kind.table()), [id])?;
    match kind {
        Kind::Item => {
            fit_item_back_in(&tx, id)?;
            items::record(&tx, id, user.id, "restored", None, None)?;
            sprints::snapshot_active(&tx, project_id)?;
        }
        Kind::Page => fit_page_back_in(&tx, id)?,
        Kind::Comment | Kind::PageComment | Kind::Estimate => {}
    }
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// Undoes links that stopped making sense while a work item was in the bin.
fn fit_item_back_in(db: &Connection, id: i64) -> Result<()> {
    // Unfinished work in a completed sprint would be forgotten, so it goes back to the backlog.
    db.execute(
        "UPDATE items SET sprint_id = NULL WHERE id = ?
           AND sprint_id IN (SELECT id FROM sprints WHERE status = 'completed')
           AND state_id IN (SELECT id FROM states WHERE category NOT IN ('done', 'cancelled'))",
        [id],
    )?;
    // Its parent or children may have changed to a type that can't hold it, or go inside it.
    let family: Vec<(i64, String, String)> = db
        .prepare(
            "SELECT children.id, parents.type, children.type
             FROM items AS children JOIN items AS parents ON parents.id = children.parent_id
             WHERE ?1 IN (children.id, parents.id)",
        )?
        .query_map([id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (child, parent_type, child_type) in family {
        if items::level(&parent_type) >= items::level(&child_type) {
            db.execute("UPDATE items SET parent_id = NULL WHERE id = ?", [child])?;
        }
    }
    Ok(())
}

/// Moves a page to the top level if the page it was under has since been put beneath it.
fn fit_page_back_in(db: &Connection, id: i64) -> Result<()> {
    db.execute(
        "UPDATE pages SET parent_id = NULL WHERE id = ?1 AND ?1 IN (
             WITH RECURSIVE above(id) AS (
                 SELECT parent_id FROM live_pages WHERE id = ?1
                 UNION SELECT parent_id FROM live_pages JOIN above ON live_pages.id = above.id)
             SELECT id FROM above WHERE id IS NOT NULL)",
        [id],
    )?;
    Ok(())
}

/// Deletes something in the bin for good, without waiting.
pub async fn delete(State(app): State<App>, user: User, Path((kind, id)): Path<(String, i64)>) -> Result<Json<Value>> {
    let kind = Kind::parse(&kind)?;
    let stored_names = {
        let mut db = app.db();
        let tx = db.transaction()?;
        open(&tx, &user, kind, id)?;
        let names = delete_for_good(&tx, kind, id)?;
        tx.commit()?;
        names
    };
    attachments::remove_files(&app, &stored_names);
    Ok(Json(json!({ "ok": true })))
}

/// Returns the names of its files, to remove once the change is saved.
fn delete_for_good(db: &Connection, kind: Kind, id: i64) -> Result<Vec<String>> {
    let names = kind.holder(id).map_or(Ok(Vec::new()), |holder| attachments::stored_names(db, holder))?;
    db.execute(&format!("DELETE FROM {} WHERE id = ?", kind.table()), [id])?;
    Ok(names)
}

/// Deletes what has been in the bin long enough, now and then every hour.
pub async fn keep_emptying(app: App) {
    loop {
        let app = app.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Err(problem) = empty(&app) {
                eprintln!("error: could not empty the bin: {}", problem.message);
            }
        })
        .await;
        tokio::time::sleep(Duration::from_secs(60 * 60)).await;
    }
}

pub fn empty(app: &App) -> Result<()> {
    let mut stored_names = Vec::new();
    {
        let mut db = app.db();
        let tx = db.transaction()?;
        for kind in Kind::ALL {
            let old: Vec<i64> = tx
                .prepare(&format!(
                    "SELECT id FROM {} WHERE deleted_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ? || ' days')",
                    kind.table()
                ))?
                .query_map([-DAYS_TO_KEEP], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in old {
                stored_names.extend(delete_for_good(&tx, kind, id)?);
            }
        }
        stored_names.extend(put_away::delete_old(&tx, DAYS_TO_KEEP)?);
        crate::audit::delete_old(&tx)?;
        tx.commit()?;
    }
    attachments::remove_files(app, &stored_names);
    Ok(())
}
