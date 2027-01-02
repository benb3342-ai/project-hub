//! Backups: downloading one, and the ones Project Hub makes every night.

use std::fs::File;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::IntoResponse;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};

use super::attachments::download_as;
use super::in_background;
use crate::audit::{self, Kind};
use crate::auth::User;
use crate::error::{Result, internal, invalid, not_found};
use crate::{App, backup, db, nightly};

const MOST_KEPT: usize = 90;

/// The nightly settings, and the backups on this server.
pub async fn get(State(app): State<App>, user: User) -> Result<Json<Value>> {
    user.require_admin()?;
    let settings = nightly::settings(&app.read())?;
    Ok(Json(json!({
        "time": settings.time.map(|time| time.format("%H:%M").to_string()),
        "kept": settings.kept,
        "problem": Some(settings.problem).filter(|problem| !problem.is_empty()),
        "folder": app.backups,
        "backups": nightly::list(&app.backups),
    })))
}

#[derive(Deserialize)]
pub struct NightlySettings {
    /// The time of day in UTC, such as 02:00, or nothing to turn nightly backups off.
    time: Option<String>,
    kept: usize,
}

pub async fn update(State(app): State<App>, user: User, Json(new): Json<NightlySettings>) -> Result<Json<Value>> {
    user.require_admin()?;
    if !(1..=MOST_KEPT).contains(&new.kept) {
        return Err(invalid(format!("Keep between 1 and {MOST_KEPT} backups.")));
    }
    let time = match new.time.as_deref() {
        None => String::new(),
        Some(text) => {
            let time = nightly::parse_time(text).ok_or_else(|| invalid("The time must look like 02:00."))?;
            time.format("%H:%M").to_string()
        }
    };
    let mut db = app.db();
    let tx = db.transaction()?;
    let before = nightly::settings(&tx)?;
    if nightly::parse_time(&time) != before.time {
        // So that the new time counts from now, rather than one being made straight away.
        nightly::set(&tx, "backup_tried_at", &Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string())?;
    }
    nightly::set(&tx, "backup_time", &time)?;
    nightly::set(&tx, "backups_kept", &new.kept.to_string())?;
    let when = if time.is_empty() { "off".to_owned() } else { format!("to {time} UTC, keeping {}", new.kept) };
    audit::note(&tx, user.id, Kind::Settings, format!("set nightly backups {when}"))?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// Makes one now, in the same place as the nightly ones.
pub async fn create(State(app): State<App>, user: User) -> Result<Json<Value>> {
    user.require_admin()?;
    in_background(move || nightly::back_up(&app, Utc::now())).await??;
    Ok(Json(json!({ "ok": true })))
}

pub async fn download(State(app): State<App>, user: User, Path(name): Path<String>) -> Result<impl IntoResponse> {
    user.require_admin()?;
    let path = nightly::find(&app.backups, &name).ok_or_else(|| not_found("That backup"))?;
    audit::note(&app.db(), user.id, Kind::Access, format!("downloaded the backup {name}"))?;
    Ok(send(File::open(path)?, &name))
}

/// Builds a backup as a file on disk, then sends it, so a large one
/// doesn't have to fit in memory.
pub async fn download_new(State(app): State<App>, user: User) -> Result<impl IntoResponse> {
    user.require_admin()?;
    let (file, date) = in_background(move || -> Result<_> {
        let path = app.data_dir.join(format!("download-{}.tmp", crate::auth::random_token()));
        let db = app.db();
        audit::note(&db, user.id, Kind::Access, "downloaded a new backup")?;
        let date: Option<String> = db::value(&db, "SELECT date('now')", [])?;
        let written = File::create_new(&path)
            .map_err(Into::into)
            .and_then(|file| backup::write(&db, &app.data_dir, file))
            .map_err(internal);
        let file = File::open(&path);
        // The open file stays readable after its name is removed.
        let _ = std::fs::remove_file(&path);
        written?;
        Ok((file?, date.unwrap_or_default()))
    })
    .await??;
    Ok(send(file, &format!("project-hub-backup-{date}.tar")))
}

/// Sends a file a piece at a time.
fn send(file: File, name: &str) -> impl IntoResponse + use<> {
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
    let headers = [(CONTENT_TYPE, "application/x-tar".to_owned()), (CONTENT_DISPOSITION, download_as(name))];
    (headers, Body::from_stream(chunks))
}
