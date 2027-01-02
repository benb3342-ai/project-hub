//! Where you are signed in, and access tokens that let your own scripts act as you.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::request::Parts;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

use super::accounts::confirm_password;
use super::required_text;
use crate::audit::{self, Kind};
use crate::auth::{self, User};
use crate::error::{Result, conflict, invalid, not_found};
use crate::{App, db};

const MAX_TOKENS: i64 = 50;

/// The start of a session's hash is enough to tell it from the others, and can't be used to sign in.
const SESSION_ID: &str = "substr(token_hash, 1, 16)";

pub async fn list_sign_ins(State(app): State<App>, user: User, parts: Parts) -> Result<Json<Vec<Value>>> {
    user.require_browser()?;
    let this = auth::session_token(&parts).map(|token| auth::hash_token(&token));
    Ok(Json(db::rows(
        &app.read(),
        &format!(
            "SELECT {SESSION_ID} AS id, device, started_at, used_at, token_hash = ? AS is_this FROM sessions
             WHERE user_id = ? AND expires_at > {} ORDER BY token_hash = ?1 DESC, used_at DESC",
            db::NOW
        ),
        params![this, user.id],
    )?))
}

pub async fn end_sign_in(State(app): State<App>, user: User, Path(id): Path<String>) -> Result<Json<Value>> {
    user.require_browser()?;
    let mut db = app.db();
    let tx = db.transaction()?;
    let sql = format!("DELETE FROM sessions WHERE user_id = ? AND {SESSION_ID} = ?");
    if tx.execute(&sql, params![user.id, id])? == 0 {
        return Err(not_found("That sign-in"));
    }
    audit::note(&tx, user.id, Kind::SignIn, "signed out one of their devices")?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// Signs out everywhere but here.
pub async fn end_other_sign_ins(State(app): State<App>, user: User, parts: Parts) -> Result<Json<Value>> {
    user.require_browser()?;
    let this = auth::session_token(&parts).map(|token| auth::hash_token(&token)).unwrap_or_default();
    let mut db = app.db();
    let tx = db.transaction()?;
    tx.execute("DELETE FROM sessions WHERE user_id = ? AND token_hash <> ?", params![user.id, this])?;
    audit::note(&tx, user.id, Kind::SignIn, "signed out all of their other devices")?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

// Access tokens

pub async fn list_tokens(State(app): State<App>, user: User) -> Result<Json<Vec<Value>>> {
    user.require_browser()?;
    Ok(Json(db::rows(
        &app.read(),
        "SELECT id, name, NOT can_write AS is_read_only, created_at, used_at, last_day, coalesce(last_day < date('now'), 0) AS is_over
         FROM access_tokens WHERE user_id = ? ORDER BY name COLLATE NOCASE, id",
        [user.id],
    )?))
}

#[derive(Deserialize)]
pub struct NewToken {
    name: String,
    can_write: bool,
    /// How many days it works for. Leave it out for one that works until it is deleted.
    days: Option<i64>,
    password: String,
}

/// The token is only ever shown in this answer.
pub async fn create_token(State(app): State<App>, user: User, Json(new): Json<NewToken>) -> Result<Json<Value>> {
    user.require_browser()?;
    let name = required_text(&new.name, "The name", 100)?;
    if new.days.is_some_and(|days| !(1..=3650).contains(&days)) {
        return Err(invalid("Choose how long the token should work for."));
    }
    confirm_password(&app, &user, new.password).await?;
    let token = format!("{}{}", auth::TOKEN_START, auth::random_token());
    let mut db = app.db();
    let tx = db.transaction()?;
    let count: Option<i64> = db::value(&tx, "SELECT count(*) FROM access_tokens WHERE user_id = ?", [user.id])?;
    if count >= Some(MAX_TOKENS) {
        return Err(conflict(format!("You can have up to {MAX_TOKENS} tokens. Delete one that you no longer use.")));
    }
    tx.execute(
        &format!(
            "INSERT INTO access_tokens (user_id, name, token_hash, can_write, created_at, last_day)
             VALUES (?, ?, ?, ?, {}, date('now', ? || ' days'))",
            db::NOW
        ),
        params![user.id, name, auth::hash_token(&token), new.can_write, new.days],
    )?;
    let may = if new.can_write { "read and change work" } else { "only read" };
    audit::note(&tx, user.id, Kind::Access, format!("made an access token, \"{name}\", that can {may}"))?;
    tx.commit()?;
    Ok(Json(json!({ "token": token })))
}

pub async fn delete_token(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    user.require_browser()?;
    let mut db = app.db();
    let tx = db.transaction()?;
    let sql = "DELETE FROM access_tokens WHERE id = ? AND user_id = ? RETURNING name";
    let name: String = db::value(&tx, sql, [id, user.id])?.ok_or_else(|| not_found("That access token"))?;
    audit::note(&tx, user.id, Kind::Access, format!("deleted their access token \"{name}\""))?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}
