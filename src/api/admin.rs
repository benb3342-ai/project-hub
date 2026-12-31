//! Settings that apply to the whole installation: currency, skills and backups.

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::IntoResponse;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{in_background, required_text};
use crate::auth::User;
use crate::error::{Result, conflict, internal, invalid, not_found};
use crate::{App, backup as backups, db};

const CURRENCIES: [&str; 9] = ["GBP", "EUR", "USD", "AUD", "CAD", "NZD", "CHF", "SEK", "ZAR"];

fn done() -> Result<Json<Value>> {
    Ok(Json(json!({ "ok": true })))
}

pub async fn settings(State(app): State<App>, _user: User) -> Result<Json<Value>> {
    let currency: Option<String> = db::value(&app.read(), "SELECT value FROM settings WHERE name = 'currency'", [])?;
    Ok(Json(json!({ "currency": currency, "currencies": CURRENCIES, "version": env!("CARGO_PKG_VERSION") })))
}

#[derive(Deserialize)]
pub struct Settings {
    currency: String,
}

pub async fn update_settings(State(app): State<App>, user: User, Json(new): Json<Settings>) -> Result<Json<Value>> {
    user.require_admin()?;
    if !CURRENCIES.contains(&new.currency.as_str()) {
        return Err(invalid("That isn't a currency we support."));
    }
    app.db().execute("UPDATE settings SET value = ? WHERE name = 'currency'", [new.currency])?;
    done()
}

/// Rates are in hundredths, such as pence. Leave one empty if the skill has no such rate.
#[derive(Deserialize)]
pub struct SkillFields {
    name: String,
    hourly_rate: Option<i64>,
    day_rate: Option<i64>,
}

impl SkillFields {
    fn checked(self) -> Result<SkillFields> {
        if [self.hourly_rate, self.day_rate].into_iter().flatten().any(|rate| !(0..=100_000_000).contains(&rate)) {
            return Err(invalid("Rates must be 0 or more."));
        }
        Ok(SkillFields { name: required_text(&self.name, "The skill name", 100)?, ..self })
    }
}

/// Everyone can choose a skill, but only administrators see the rates here.
pub async fn list_skills(State(app): State<App>, user: User) -> Result<Json<Vec<Value>>> {
    let columns = if user.is_admin { "id, name, hourly_rate, day_rate" } else { "id, name" };
    Ok(Json(db::rows(&app.read(), &format!("SELECT {columns} FROM skills ORDER BY name COLLATE NOCASE"), [])?))
}

pub async fn create_skill(State(app): State<App>, user: User, Json(new): Json<SkillFields>) -> Result<Json<Value>> {
    user.require_admin()?;
    let new = new.checked()?;
    let db = app.db();
    db.execute(
        "INSERT INTO skills (name, hourly_rate, day_rate) VALUES (?, ?, ?)",
        params![new.name, new.hourly_rate, new.day_rate],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

pub async fn update_skill(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(skill): Json<SkillFields>,
) -> Result<Json<Value>> {
    user.require_admin()?;
    let skill = skill.checked()?;
    let changed = app.db().execute(
        "UPDATE skills SET name = ?, hourly_rate = ?, day_rate = ? WHERE id = ?",
        params![skill.name, skill.hourly_rate, skill.day_rate, id],
    )?;
    if changed == 0 { Err(not_found("That skill")) } else { done() }
}

pub async fn delete_skill(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    user.require_admin()?;
    let db = app.db();
    if db::exists(&db, "SELECT 1 FROM estimate_lines WHERE skill_id = ?", [id])? {
        return Err(conflict("Estimates use this skill, so it can't be deleted."));
    }
    if db.execute("DELETE FROM skills WHERE id = ?", [id])? == 0 {
        return Err(not_found("That skill"));
    }
    done()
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
