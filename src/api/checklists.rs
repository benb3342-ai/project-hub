//! Lists to tick off on a work item: a checklist of things to do, and its acceptance criteria.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::items::{History, project_of_item, record};
use super::required_text;
use crate::auth::{Role, User, require_role};
use crate::error::{Result, invalid, not_found};
use crate::{App, db};

/// The two lists. Work items, templates and the history use these names.
pub const LISTS: [&str; 2] = ["checklist", "criteria"];
const MOST_LINES: i64 = 200;
const MOST_TEXT: usize = 500;

/// Both lists of a work item, in order.
pub fn lines_of(db: &Connection, item_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT id, list, text, is_done FROM checklist_lines WHERE item_id = ? ORDER BY list, position, id",
        [item_id],
    )?)
}

/// Checks the lines for one list, given as a JSON list of texts.
pub fn checked_lines(given: &Value) -> Result<Vec<String>> {
    let lines: Vec<String> =
        serde_json::from_value(given.clone()).map_err(|_| invalid("A checklist must be a list of lines."))?;
    if lines.len() as i64 > MOST_LINES {
        return Err(too_long());
    }
    lines.iter().map(|line| checked_text(line)).collect()
}

fn checked_text(text: &str) -> Result<String> {
    required_text(text, "A line in a checklist", MOST_TEXT)
}

fn too_long() -> crate::error::AppError {
    invalid(format!("A checklist can have at most {MOST_LINES} lines."))
}

/// Adds lines to the end of a list. Says whether there were any.
pub fn add_lines(
    db: &Connection,
    user: &User,
    item_id: i64,
    list: &str,
    given: &Value,
    history: History,
) -> Result<bool> {
    let lines = checked_lines(given)?;
    for line in &lines {
        db.prepare_cached(
            "INSERT INTO checklist_lines (item_id, list, text, position)
             VALUES (?1, ?2, ?3, (SELECT coalesce(max(position), -1) + 1 FROM checklist_lines
                                  WHERE item_id = ?1 AND list = ?2))",
        )?
        .execute(params![item_id, list, line])?;
    }
    let count = "SELECT count(*) FROM checklist_lines WHERE item_id = ? AND list = ?";
    if db::value(db, count, params![item_id, list])? > Some(MOST_LINES) {
        return Err(too_long());
    }
    if history == History::Record && !lines.is_empty() {
        record(db, item_id, user.id, list, None, Some(&lines.join("\n")))?;
    }
    Ok(!lines.is_empty())
}

#[derive(Deserialize)]
pub struct LineChanges {
    text: Option<String>,
    is_done: Option<bool>,
    /// Where it should go in its list, counting from 0.
    position: Option<usize>,
}

struct Line {
    item_id: i64,
    list: String,
    text: String,
    is_done: bool,
}

/// Finds a line, and checks the person can change it.
fn open(db: &Connection, user: &User, id: i64) -> Result<Line> {
    let line = db
        .query_row("SELECT item_id, list, text, is_done FROM checklist_lines WHERE id = ?", [id], |row| {
            Ok(Line { item_id: row.get(0)?, list: row.get(1)?, text: row.get(2)?, is_done: row.get(3)? })
        })
        .optional()?
        .ok_or_else(|| not_found("That line"))?;
    require_role(db, user, project_of_item(db, line.item_id)?, Role::Member)?;
    Ok(line)
}

/// Lets open pages know that the work item has changed.
fn touch(db: &Connection, item_id: i64) -> Result<()> {
    db.execute(&format!("UPDATE items SET updated_at = {} WHERE id = ?", db::NOW), [item_id])?;
    Ok(())
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<LineChanges>,
) -> Result<Json<Value>> {
    let new_text = changes.text.map(|text| checked_text(&text)).transpose()?;
    let mut db = app.db();
    let tx = db.transaction()?;
    let Line { item_id, list, mut text, is_done } = open(&tx, &user, id)?;
    if let Some(new) = new_text.filter(|new| *new != text) {
        tx.execute("UPDATE checklist_lines SET text = ? WHERE id = ?", params![new, id])?;
        record(&tx, item_id, user.id, &list, Some(&text), Some(&new))?;
        text = new;
    }
    if let Some(new) = changes.is_done.filter(|new| *new != is_done) {
        tx.execute("UPDATE checklist_lines SET is_done = ? WHERE id = ?", params![new, id])?;
        let (old, new) = if new { (None, Some(text.as_str())) } else { (Some(text.as_str()), None) };
        record(&tx, item_id, user.id, &format!("{list}_done"), old, new)?;
    }
    if let Some(position) = changes.position {
        let mut order: Vec<i64> = tx
            .prepare("SELECT id FROM checklist_lines WHERE item_id = ? AND list = ? ORDER BY position, id")?
            .query_map(params![item_id, list], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        order.retain(|other| *other != id);
        order.insert(position.min(order.len()), id);
        for (position, id) in order.iter().enumerate() {
            tx.execute("UPDATE checklist_lines SET position = ? WHERE id = ?", [position as i64, *id])?;
        }
    }
    touch(&tx, item_id)?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let line = open(&tx, &user, id)?;
    tx.execute("DELETE FROM checklist_lines WHERE id = ?", [id])?;
    record(&tx, line.item_id, user.id, &line.list, Some(&line.text), None)?;
    touch(&tx, line.item_id)?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}
