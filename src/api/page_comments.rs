//! Comments on wiki pages: about the whole page or some of its words, with replies.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::bin::{self, Kind};
use super::pages::project_of_page;
use super::{comments, required_text};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, forbidden, invalid, not_found};
use crate::notifications::{self, Subject};
use crate::{App, db};

const MOST_QUOTED: usize = 1_000;

/// A page's comments and replies, oldest first.
pub fn list(db: &Connection, user: &User, page_id: i64) -> Result<Vec<Value>> {
    let mut comments = db::rows(
        db,
        "SELECT comments.id, parent_id, user_id, name AS user_name, body, quote, place, is_resolved,
                comments.created_at, edited_at
         FROM live_page_comments AS comments JOIN users ON users.id = user_id
         WHERE page_id = ? ORDER BY comments.id",
        [page_id],
    )?;
    comments::add_reactions(db, user, "page_comment_id", &mut comments)?;
    Ok(comments)
}

#[derive(Deserialize)]
pub struct NewComment {
    body: String,
    /// The comment it replies to.
    parent_id: Option<i64>,
    /// The words it is about, and how many times the page says them before that.
    #[serde(default)]
    quote: String,
    #[serde(default)]
    place: u32,
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(page_id): Path<i64>,
    Json(new): Json<NewComment>,
) -> Result<Json<Value>> {
    let body = required_text(&new.body, "The comment", 20_000)?;
    if new.quote.chars().count() > MOST_QUOTED {
        return Err(invalid(format!("Choose at most {MOST_QUOTED} characters to comment on.")));
    }
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_of_page(&tx, page_id)?, Role::Member)?;
    if let Some(parent) = new.parent_id {
        let can_reply = "SELECT 1 FROM live_page_comments WHERE id = ? AND page_id = ? AND parent_id IS NULL";
        if !db::exists(&tx, can_reply, [parent, page_id])? {
            return Err(not_found("The comment you replied to"));
        }
        // Someone has more to say about it.
        tx.execute("UPDATE page_comments SET is_resolved = 0 WHERE id = ?", [parent])?;
    }
    tx.execute(
        &format!(
            "INSERT INTO page_comments (page_id, parent_id, user_id, body, quote, place, created_at)
             VALUES (?, ?, ?, ?, ?, ?, {})",
            db::NOW
        ),
        params![page_id, new.parent_id, user.id, body, new.quote, new.place],
    )?;
    let id = tx.last_insert_rowid();
    notifications::commented(&tx, Subject::Page(page_id), user.id, id, &body)?;
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

struct Found {
    page_id: i64,
    author: i64,
    body: String,
    is_reply: bool,
    role: Role,
}

/// Finds a comment and checks the person can still work in its project.
fn find(db: &Connection, user: &User, id: i64) -> Result<Found> {
    let (page_id, author, body, is_reply) = db
        .query_row(
            "SELECT page_id, user_id, body, parent_id IS NOT NULL FROM live_page_comments WHERE id = ?",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| not_found("That comment"))?;
    let role = require_role(db, user, project_of_page(db, page_id)?, Role::Member)?;
    Ok(Found { page_id, author, body, is_reply, role })
}

/// Checks that someone can work with a comment.
pub fn check_access(db: &Connection, user: &User, id: i64) -> Result<()> {
    find(db, user, id).map(|_| ())
}

#[derive(Deserialize)]
pub struct CommentChanges {
    body: Option<String>,
    is_resolved: Option<bool>,
}

/// People can reword their own comments. Any member can say that one has been dealt with.
pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<CommentChanges>,
) -> Result<Json<Value>> {
    let body = changes.body.map(|body| required_text(&body, "The comment", 20_000)).transpose()?;
    let mut db = app.db();
    let tx = db.transaction()?;
    let found = find(&tx, &user, id)?;
    if let Some(body) = body {
        if found.author != user.id {
            return Err(forbidden("You can only edit your own comments."));
        }
        tx.execute(
            &format!("UPDATE page_comments SET body = ?, edited_at = {} WHERE id = ?", db::NOW),
            params![body, id],
        )?;
        notifications::mentioned(&tx, Subject::Page(found.page_id), user.id, Some(id), &found.body, &body)?;
    }
    if let Some(is_resolved) = changes.is_resolved {
        if found.is_reply {
            return Err(invalid("Resolve the first comment, which covers its replies too."));
        }
        tx.execute("UPDATE page_comments SET is_resolved = ? WHERE id = ?", params![is_resolved, id])?;
    }
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    let found = find(&db, &user, id)?;
    if found.author != user.id && found.role < Role::Admin {
        return Err(forbidden("Only the person who wrote a comment, or a project admin, can delete it."));
    }
    bin::put(&db, &user, Kind::PageComment, id)?;
    Ok(Json(json!({ "ok": true })))
}
