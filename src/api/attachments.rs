//! Files attached to work items and wiki pages.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::IntoResponse;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::items::{project_of_item, record};
use super::pages::project_of_page;
use super::required_text;
use crate::auth::{self, Role, User, require_role};
use crate::error::{Result, forbidden, not_found};
use crate::{App, db};

pub const MAX_SIZE: usize = 50 * 1024 * 1024;

#[derive(Deserialize)]
pub struct FileName {
    name: String,
}

/// What a file is attached to.
#[derive(Clone, Copy)]
pub enum Holder {
    Item(i64),
    Page(i64),
}

impl Holder {
    /// The column that holds its number, and the number.
    fn column(self) -> (&'static str, i64) {
        match self {
            Holder::Item(id) => ("item_id", id),
            Holder::Page(id) => ("page_id", id),
        }
    }

    fn project(self, db: &Connection) -> Result<i64> {
        match self {
            Holder::Item(id) => project_of_item(db, id),
            Holder::Page(id) => project_of_page(db, id),
        }
    }

    /// Adds a file coming or going to a work item's history. Pages only keep a history of their words.
    fn record(self, db: &Connection, user: &User, before: Option<&str>, after: Option<&str>) -> Result<()> {
        match self {
            Holder::Item(id) => record(db, id, user.id, "attachment", before, after),
            Holder::Page(_) => Ok(()),
        }
    }
}

struct Attachment {
    holder: Holder,
    user_id: i64,
    name: String,
    stored_name: String,
}

fn find(db: &Connection, id: i64) -> Result<Attachment> {
    db.query_row("SELECT item_id, page_id, user_id, name, stored_name FROM attachments WHERE id = ?", [id], |row| {
        let holder = match row.get(0)? {
            Some(item_id) => Holder::Item(item_id),
            None => Holder::Page(row.get(1)?),
        };
        Ok(Attachment { holder, user_id: row.get(2)?, name: row.get(3)?, stored_name: row.get(4)? })
    })
    .optional()?
    .ok_or_else(|| not_found("That file"))
}

/// The files attached to a work item or page, oldest first.
pub fn list(db: &Connection, holder: Holder) -> Result<Vec<Value>> {
    let (column, id) = holder.column();
    let sql = format!(
        "SELECT attachments.id, user_id, users.name AS user_name, attachments.name, size, attachments.created_at
         FROM attachments JOIN users ON users.id = user_id WHERE {column} = ? ORDER BY attachments.id"
    );
    Ok(db::rows(db, &sql, [id])?)
}

/// Where the files attached to something are saved. Read this before deleting it, then use [`remove_files`].
pub fn stored_names(db: &Connection, holder: Holder) -> Result<Vec<String>> {
    let (column, id) = holder.column();
    let mut statement = db.prepare(&format!("SELECT stored_name FROM attachments WHERE {column} = ?"))?;
    let names = statement.query_map([id], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(names)
}

/// Gives a work item its own copy of each file on another. Returns the old and new id of each, and adds the names
/// they are saved under to `stored_names`. Use [`remove_files`] on those if the change isn't saved after all.
pub fn copy_all(
    app: &App,
    db: &Connection,
    user: &User,
    from: i64,
    to: i64,
    stored_names: &mut Vec<String>,
) -> Result<Vec<(i64, i64)>> {
    let files: Vec<(i64, String)> = db
        .prepare_cached("SELECT id, stored_name FROM attachments WHERE item_id = ? ORDER BY id")?
        .query_map([from], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let folder = app.data_dir.join(db::FILES_FOLDER);
    let mut ids = Vec::new();
    for (old, stored_name) in files {
        let new_name = auth::random_token();
        let (source, copy) = (folder.join(stored_name), folder.join(&new_name));
        stored_names.push(new_name.clone());
        // Files never change, so two names can share one file and take no more space. Some disks can't do that.
        if std::fs::hard_link(&source, &copy).is_err() {
            std::fs::copy(&source, &copy)?;
        }
        db.execute(
            &format!(
                "INSERT INTO attachments (item_id, user_id, name, size, stored_name, created_at)
                 SELECT ?, ?, name, size, ?, {} FROM attachments WHERE id = ?",
                db::NOW
            ),
            params![to, user.id, new_name, old],
        )?;
        ids.push((old, db.last_insert_rowid()));
    }
    Ok(ids)
}

pub fn remove_files(app: &App, stored_names: &[String]) {
    for name in stored_names {
        let _ = std::fs::remove_file(app.data_dir.join(db::FILES_FOLDER).join(name));
    }
}

pub async fn upload_to_item(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Query(file): Query<FileName>,
    body: Bytes,
) -> Result<Json<Value>> {
    upload(app, user, Holder::Item(id), file, body).await
}

pub async fn upload_to_page(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Query(file): Query<FileName>,
    body: Bytes,
) -> Result<Json<Value>> {
    upload(app, user, Holder::Page(id), file, body).await
}

/// The request body is the file itself; its name is in the address.
async fn upload(app: App, user: User, holder: Holder, file: FileName, body: Bytes) -> Result<Json<Value>> {
    let name = required_text(&file.name, "The file name", 200)?;
    {
        let db = app.db();
        require_role(&db, &user, holder.project(&db)?, Role::Member)?;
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
        holder.project(&tx)?;
        let (column, holder_id) = holder.column();
        tx.execute(
            &format!(
                "INSERT INTO attachments ({column}, user_id, name, size, stored_name, created_at)
                 VALUES (?, ?, ?, ?, ?, {})",
                db::NOW
            ),
            params![holder_id, user.id, name, size, stored_name],
        )?;
        let id = tx.last_insert_rowid();
        holder.record(&tx, &user, None, Some(&name))?;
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

/// Finds a file the person is allowed to see, and reads what it holds.
async fn read(app: &App, user: &User, id: i64) -> Result<(Attachment, Vec<u8>)> {
    let file = {
        let db = app.read();
        let file = find(&db, id)?;
        require_role(&db, user, file.holder.project(&db)?, Role::Viewer)?;
        file
    };
    let path = app.data_dir.join(db::FILES_FOLDER).join(&file.stored_name);
    let content = super::in_background(move || std::fs::read(path)).await??;
    Ok((file, content))
}

/// Always sent as a download, so an uploaded web page can't run as part of Project Hub.
pub async fn download(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<impl IntoResponse> {
    let (file, content) = read(&app, &user, id).await?;
    let headers =
        [(CONTENT_TYPE, "application/octet-stream".to_owned()), (CONTENT_DISPOSITION, download_as(&file.name))];
    Ok((headers, content))
}

/// Shows a picture inside a page. Refuses every other kind of file, whatever its name says.
pub async fn picture(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<impl IntoResponse> {
    let (_, content) = read(&app, &user, id).await?;
    let kind = picture_type(&content).ok_or_else(|| not_found("That picture"))?;
    // A file never changes once it is attached, so the browser can keep it for a while.
    Ok(([(CONTENT_TYPE, kind), (CACHE_CONTROL, "private, max-age=3600")], content))
}

/// Recognises pictures by how the file starts. SVG is left out, because it can hold scripts.
fn picture_type(content: &[u8]) -> Option<&'static str> {
    match content {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let stored_name = {
        let mut db = app.db();
        let tx = db.transaction()?;
        let file = find(&tx, id)?;
        let role = require_role(&tx, &user, file.holder.project(&tx)?, Role::Member)?;
        if file.user_id != user.id && role < Role::Admin {
            return Err(forbidden("Only the person who added a file, or a project admin, can delete it."));
        }
        tx.execute("DELETE FROM attachments WHERE id = ?", [id])?;
        file.holder.record(&tx, &user, Some(&file.name), None)?;
        tx.commit()?;
        file.stored_name
    };
    remove_files(&app, &[stored_name]);
    Ok(Json(json!({ "ok": true })))
}

/// Tells the browser to save something as a file with this name.
pub fn download_as(name: &str) -> String {
    format!("attachment; filename*=UTF-8''{}", percent_encode(name))
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}
