//! Settings that apply to the whole installation: skills and backups.

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{in_background, required_text};
use crate::auth::User;
use crate::error::{Result, internal, not_found};
use crate::{App, backup as backups, db};

#[derive(Deserialize)]
pub struct Named {
    name: String,
}

pub async fn list_skills(State(app): State<App>, _user: User) -> Result<Json<Vec<Value>>> {
    Ok(Json(db::rows(&app.db(), "SELECT id, name FROM skills ORDER BY name COLLATE NOCASE", [])?))
}

pub async fn create_skill(State(app): State<App>, user: User, Json(new): Json<Named>) -> Result<Json<Value>> {
    user.require_admin()?;
    let db = app.db();
    db.execute("INSERT INTO skills (name) VALUES (?)", [required_text(&new.name, "The skill name", 100)?])?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

pub async fn delete_skill(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    user.require_admin()?;
    if app.db().execute("DELETE FROM skills WHERE id = ?", [id])? == 0 {
        return Err(not_found("That skill"));
    }
    Ok(Json(json!({ "ok": true })))
}

/// Builds the backup as a file on disk, then sends it, so a large one
/// doesn't have to fit in memory.
pub async fn backup(State(app): State<App>, user: User) -> Result<impl IntoResponse> {
    user.require_admin()?;
    let (file, date) = in_background(move || -> Result<_> {
        let path = app.data_dir.join(format!("download-{}.tmp", crate::auth::random_token()));
        let db = app.db();
        let date: Option<String> = db::value(&db, "SELECT date('now')", [])?;
        let written = std::fs::File::create_new(&path)
            .map_err(Into::into)
            .and_then(|file| backups::write(&db, &app.data_dir, file))
            .map_err(internal);
        let file = std::fs::File::open(&path);
        // The open file stays readable after its name is removed.
        let _ = std::fs::remove_file(&path);
        written?;
        Ok((file?, date.unwrap_or_default()))
    })
    .await??;

    let chunks = futures_util::stream::unfold(file, |mut file| async move {
        tokio::task::spawn_blocking(move || {
            use std::io::Read;
            let mut chunk = vec![0; 256 * 1024];
            match file.read(&mut chunk) {
                Ok(0) => None,
                Ok(size) => {
                    chunk.truncate(size);
                    Some((Ok(chunk), file))
                }
                Err(problem) => Some((Err(problem), file)),
            }
        })
        .await
        .unwrap_or(None)
    });
    Ok((
        [
            (CONTENT_TYPE, "application/x-tar".to_owned()),
            (CONTENT_DISPOSITION, format!("attachment; filename=\"project-hub-backup-{date}.tar\"")),
        ],
        Body::from_stream(chunks),
    ))
}
