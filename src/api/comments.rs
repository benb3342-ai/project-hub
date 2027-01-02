//! Comments on work items, replies to them, and reactions to comments of every kind.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::bin::{self, Kind};
use super::items::project_of_item;
use super::{page_comments, required_text};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, forbidden, invalid, not_found};
use crate::notifications::{self, Subject};
use crate::{App, db};

/// A short list keeps reactions easy to read, and nobody can use one to say something unkind in a picture.
const EMOJI: [&str; 6] = ["👍", "❤️", "🎉", "😄", "👀", "✅"];

/// A work item's comments and replies, oldest first.
pub fn list(db: &Connection, user: &User, item_id: i64) -> Result<Vec<Value>> {
    let mut comments = db::rows(
        db,
        "SELECT comments.id, parent_id, user_id, name AS user_name, body, comments.created_at, edited_at
         FROM live_comments AS comments JOIN users ON users.id = user_id WHERE item_id = ? ORDER BY comments.id",
        [item_id],
    )?;
    add_reactions(db, user, "comment_id", &mut comments)?;
    Ok(comments)
}

/// Adds `reactions` to each comment. `column` says which kind of comment they are.
pub fn add_reactions(db: &Connection, user: &User, column: &str, comments: &mut [Value]) -> Result<()> {
    let sql = format!(
        "SELECT emoji, group_concat(name, ', ' ORDER BY reactions.rowid) AS names, count(*) AS count,
                max(user_id = ?2) AS is_mine
         FROM reactions JOIN users ON users.id = user_id WHERE {column} = ?1
         GROUP BY emoji ORDER BY min(reactions.rowid)"
    );
    for comment in comments {
        comment["reactions"] = json!(db::rows(db, &sql, params![comment["id"].as_i64(), user.id])?);
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct NewComment {
    body: String,
    /// The comment it replies to.
    #[serde(default)]
    parent_id: Option<i64>,
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(item_id): Path<i64>,
    Json(comment): Json<NewComment>,
) -> Result<Json<Value>> {
    let body = required_text(&comment.body, "The comment", 20_000)?;
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_of_item(&tx, item_id)?, Role::Member)?;
    if let Some(parent) = comment.parent_id {
        let can_reply = "SELECT 1 FROM live_comments WHERE id = ? AND item_id = ? AND parent_id IS NULL";
        if !db::exists(&tx, can_reply, [parent, item_id])? {
            return Err(invalid("That comment can't be replied to. It may have been deleted."));
        }
    }
    tx.execute(
        &format!(
            "INSERT INTO comments (item_id, parent_id, user_id, body, created_at) VALUES (?, ?, ?, ?, {})",
            db::NOW
        ),
        params![item_id, comment.parent_id, user.id, body],
    )?;
    let id = tx.last_insert_rowid();
    notifications::commented(&tx, Subject::Item(item_id), user.id, id, &body)?;
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

/// Finds a comment's author, and checks the person can still work in its project.
fn author_of(db: &Connection, user: &User, id: i64) -> Result<(i64, Role)> {
    let (item_id, author): (i64, i64) = db
        .query_row("SELECT item_id, user_id FROM live_comments WHERE id = ?", [id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?
        .ok_or_else(|| not_found("That comment"))?;
    let role = require_role(db, user, project_of_item(db, item_id)?, Role::Member)?;
    Ok((author, role))
}

#[derive(Deserialize)]
pub struct CommentText {
    body: String,
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(comment): Json<CommentText>,
) -> Result<Json<Value>> {
    let body = required_text(&comment.body, "The comment", 20_000)?;
    let mut db = app.db();
    let tx = db.transaction()?;
    let (author, _) = author_of(&tx, &user, id)?;
    if author != user.id {
        return Err(forbidden("You can only edit your own comments."));
    }
    let (item_id, before): (i64, String) =
        tx.query_row("SELECT item_id, body FROM comments WHERE id = ?", [id], |row| Ok((row.get(0)?, row.get(1)?)))?;
    tx.execute(&format!("UPDATE comments SET body = ?, edited_at = {} WHERE id = ?", db::NOW), params![body, id])?;
    notifications::mentioned(&tx, Subject::Item(item_id), user.id, Some(id), &before, &body)?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    let (author, role) = author_of(&db, &user, id)?;
    if author != user.id && role < Role::Admin {
        return Err(forbidden("Only the person who wrote a comment, or a project admin, can delete it."));
    }
    bin::put(&db, &user, Kind::Comment, id)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Reaction {
    emoji: String,
    /// Whether to add it or take it away.
    is_on: bool,
}

pub async fn react(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(reaction): Json<Reaction>,
) -> Result<Json<Value>> {
    let db = app.db();
    author_of(&db, &user, id)?;
    save_reaction(&db, &user, "comment_id", id, &reaction)
}

pub async fn react_to_page_comment(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(reaction): Json<Reaction>,
) -> Result<Json<Value>> {
    let db = app.db();
    page_comments::check_access(&db, &user, id)?;
    save_reaction(&db, &user, "page_comment_id", id, &reaction)
}

fn save_reaction(db: &Connection, user: &User, column: &str, id: i64, reaction: &Reaction) -> Result<Json<Value>> {
    if !EMOJI.contains(&reaction.emoji.as_str()) {
        return Err(invalid(format!("Choose one of {}.", EMOJI.join(" "))));
    }
    let sql = if reaction.is_on {
        format!("INSERT OR IGNORE INTO reactions ({column}, user_id, emoji) VALUES (?, ?, ?)")
    } else {
        format!("DELETE FROM reactions WHERE {column} = ? AND user_id = ? AND emoji = ?")
    };
    db.execute(&sql, params![id, user.id, reaction.emoji])?;
    Ok(Json(json!({ "ok": true })))
}
