//! Files attached to work items.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::IntoResponse;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::items::{project_of_item, record};
use super::required_text;
use crate::auth::{self, Role, User, require_role};
use crate::error::{Result, forbidden, not_found};
use crate::{App, db};

pub const MAX_SIZE: usize = 50 * 1024 * 1024;

#[derive(Deserialize)]
pub struct FileName {
    name: String,
}

struct Attachment {
    item_id: i64,
    user_id: i64,
    name: String,
    stored_name: String,
}

fn find(db: &Connection, id: i64) -> Result<Attachment> {
    db.query_row("SELECT item_id, user_id, name, stored_name FROM attachments WHERE id = ?", [id], |row| {
        Ok(Attachment { item_id: row.get(0)?, user_id: row.get(1)?, name: row.get(2)?, stored_name: row.get(3)? })
    })
    .optional()?
    .ok_or_else(|| not_found("That file"))
}

/// The request body is the file itself; its name is in the address.
pub async fn upload(
    State(app): State<App>,
    user: User,
    Path(item_id): Path<i64>,
    Query(file): Query<FileName>,
    body: Bytes,
) -> Result<Json<Value>> {
    let name = required_text(&file.name, "The file name", 200)?;
    {
        let db = app.db();
        require_role(&db, &user, project_of_item(&db, item_id)?, Role::Member)?;
    }
    // Files are saved under a random name, so nothing in the original name
    // can affect where they go.
    let stored_name = auth::random_token();
    let path = app.data_dir.join(db::FILES_FOLDER).join(&stored_name);
    let size = body.len() as i64;
    let destination = path.clone();
    super::in_background(move || std::fs::write(destination, body)).await??;

    let save = || -> Result<i64> {
        let mut db = app.db();
        let tx = db.transaction()?;
        project_of_item(&tx, item_id)?;
        tx.execute(
            &format!(
                "INSERT INTO attachments (item_id, user_id, name, size, stored_name, created_at)
                 VALUES (?, ?, ?, ?, ?, {})",
                db::NOW
            ),
            params![item_id, user.id, name, size, stored_name],
        )?;
        let id = tx.last_insert_rowid();
        record(&tx, item_id, user.id, "attachment", None, Some(&name))?;
        tx.commit()?;
        Ok(id)
    };
    match save() {
        Ok(id) => Ok(Json(json!({ "id": id }))),
        Err(problem) => {
            let _ = std::fs::remove_file(path);
            Err(problem)
        }
    }
}

/// Always sent as a download, so an uploaded web page can't run as part of Project Hub.
pub async fn download(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<impl IntoResponse> {
    let file = {
        let db = app.read();
        let file = find(&db, id)?;
        require_role(&db, &user, project_of_item(&db, file.item_id)?, Role::Viewer)?;
        file
    };
    let path = app.data_dir.join(db::FILES_FOLDER).join(&file.stored_name);
    let content = super::in_background(move || std::fs::read(path)).await??;
    let headers = [
        (CONTENT_TYPE, "application/octet-stream".to_owned()),
        (CONTENT_DISPOSITION, format!("attachment; filename*=UTF-8''{}", percent_encode(&file.name))),
    ];
    Ok((headers, content))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let stored_name = {
        let mut db = app.db();
        let tx = db.transaction()?;
        let file = find(&tx, id)?;
        let role = require_role(&tx, &user, project_of_item(&tx, file.item_id)?, Role::Member)?;
        if file.user_id != user.id && role < Role::Admin {
            return Err(forbidden("Only the person who added a file, or a project admin, can delete it."));
        }
        tx.execute("DELETE FROM attachments WHERE id = ?", [id])?;
        record(&tx, file.item_id, user.id, "attachment", Some(&file.name), None)?;
        tx.commit()?;
        file.stored_name
    };
    let _ = std::fs::remove_file(app.data_dir.join(db::FILES_FOLDER).join(stored_name));
    Ok(Json(json!({ "ok": true })))
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}
