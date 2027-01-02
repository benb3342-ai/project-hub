//! The inbox, and following work items and pages.

use axum::Json;
use axum::extract::{Path, Query, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::items::project_of_item;
use super::pages::project_of_page;
use super::types::LOOK;
use crate::auth::{Role, User, require_role};
use crate::error::Result;
use crate::notifications::{Subject, choose_following};
use crate::{App, db};

/// The most the inbox shows at once.
const MAX_SHOWN: i64 = 300;

/// A person's notifications (?1), leaving out anything in the bin, and projects they have since been removed from
/// (?2 is whether they're an admin).
const VISIBLE: &str = "
    FROM notifications
    LEFT JOIN live_items AS items ON items.id = notifications.item_id
    LEFT JOIN live_pages AS pages ON pages.id = notifications.page_id
    JOIN projects ON projects.id = coalesce(items.project_id, pages.project_id)
    WHERE notifications.user_id = ?1
      AND (comment_id IS NULL OR comment_id IN (SELECT id FROM live_comments))
      AND (page_comment_id IS NULL OR page_comment_id IN (SELECT id FROM live_page_comments))
      AND (?2 OR projects.id IN (SELECT project_id FROM memberships WHERE memberships.user_id = ?1))";

#[derive(Deserialize)]
pub struct Filter {
    #[serde(default)]
    unread: bool,
}

/// Finds someone's notifications, newest first. `only` narrows them down, in SQL.
pub fn find(db: &Connection, user: &User, only: &str) -> Result<Vec<Value>> {
    let sql = format!(
        "SELECT notifications.id, kind, is_read, notifications.created_at, notifications.due_date,
                notifications.item_id, notifications.page_id, projects.key AS project_key,
                projects.key || '-' || items.number AS item_key, items.type AS item_type, {LOOK},
                coalesce(items.title, pages.title) AS title,
                (SELECT name FROM users WHERE id = actor_id) AS user_name,
                (SELECT made_by FROM activity WHERE id = activity_id) AS made_by,
                (SELECT field FROM activity WHERE id = activity_id) AS field,
                (SELECT old_value FROM activity WHERE id = activity_id) AS old_value,
                (SELECT new_value FROM activity WHERE id = activity_id) AS new_value,
                coalesce((SELECT substr(body, 1, 300) FROM comments WHERE id = comment_id),
                         (SELECT substr(body, 1, 300) FROM page_comments WHERE id = page_comment_id)) AS comment
         {VISIBLE} AND {only} ORDER BY notifications.id DESC LIMIT {MAX_SHOWN}"
    );
    // Emails are written for each person in turn, so this can't rely on who is asking.
    db::viewing_as(db, user.id, || Ok(db::rows(db, &sql, params![user.id, user.is_admin])?))
}

pub async fn list(State(app): State<App>, user: User, Query(filter): Query<Filter>) -> Result<Json<Vec<Value>>> {
    Ok(Json(find(&app.read(), &user, if filter.unread { "NOT is_read" } else { "1" })?))
}

/// How many work items and pages have something new. The web interface asks for this often.
pub async fn count(State(app): State<App>, user: User) -> Result<Json<Value>> {
    let sql = format!(
        "SELECT count(DISTINCT notifications.item_id) + count(DISTINCT notifications.page_id) AS unread
         {VISIBLE} AND NOT is_read"
    );
    Ok(Json(json!(db::row(&app.read(), &sql, params![user.id, user.is_admin])?)))
}

/// Says what has been read: one work item, one page or, with neither, everything.
#[derive(Deserialize)]
pub struct Read {
    item_id: Option<i64>,
    page_id: Option<i64>,
}

pub async fn mark_read(State(app): State<App>, user: User, Json(read): Json<Read>) -> Result<Json<Value>> {
    app.db().execute(
        "UPDATE notifications SET is_read = 1
         WHERE user_id = ?1 AND NOT is_read AND (?2 IS NULL OR item_id = ?2) AND (?3 IS NULL OR page_id = ?3)",
        params![user.id, read.item_id, read.page_id],
    )?;
    Ok(Json(json!({ "ok": true })))
}

/// Whether the person has something new to read about a work item or page.
pub fn has_unread(db: &Connection, user: &User, subject: Subject) -> Result<bool> {
    let sql = format!("SELECT 1 FROM notifications WHERE user_id = ? AND {} = ? AND NOT is_read", subject.column());
    Ok(db::exists(db, &sql, [user.id, subject.id()])?)
}

fn set_following(app: &App, user: &User, subject: Subject, is_following: bool) -> Result<Json<Value>> {
    let db = app.db();
    let project_id = match subject {
        Subject::Item(id) => project_of_item(&db, id)?,
        Subject::Page(id) => project_of_page(&db, id)?,
    };
    require_role(&db, user, project_id, Role::Viewer)?;
    choose_following(&db, subject, user.id, is_following)?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn follow_item(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    set_following(&app, &user, Subject::Item(id), true)
}

pub async fn unfollow_item(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    set_following(&app, &user, Subject::Item(id), false)
}

pub async fn follow_page(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    set_following(&app, &user, Subject::Page(id), true)
}

pub async fn unfollow_page(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    set_following(&app, &user, Subject::Page(id), false)
}
