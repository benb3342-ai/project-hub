//! Turning two-step sign-in on and off for your own account.

use axum::Json;
use axum::extract::State;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

use super::accounts::confirm_password;
use crate::audit::{self, Kind};
use crate::auth::User;
use crate::error::{Result, conflict, invalid, not_found};
use crate::{App, db, two_step};

#[derive(Deserialize)]
pub struct Confirmation {
    password: String,
}

#[derive(Deserialize)]
pub struct Code {
    code: String,
}

/// Makes a secret for a phone app. Nothing changes until a code from the app shows that it worked.
pub async fn start(State(app): State<App>, user: User, Json(given): Json<Confirmation>) -> Result<Json<Value>> {
    user.require_browser()?;
    confirm_password(&app, &user, given.password).await?;
    let db = app.db();
    if two_step::is_on(&db, user.id)? {
        return Err(conflict("Two-step sign-in is already on."));
    }
    let email: String =
        db::value(&db, "SELECT email FROM users WHERE id = ?", [user.id])?.ok_or_else(|| not_found("Your account"))?;
    let secret = two_step::new_secret();
    db.execute("INSERT OR REPLACE INTO two_step (user_id, secret) VALUES (?, ?)", params![user.id, secret])?;
    let (link, picture) = two_step::link_and_picture(&secret, &email)?;
    Ok(Json(json!({ "secret": secret, "link": link, "picture": picture })))
}

pub async fn turn_on(State(app): State<App>, user: User, Json(given): Json<Code>) -> Result<Json<Value>> {
    user.require_browser()?;
    let limit_name = format!("two-step setup for user {}", user.id);
    app.count_login_attempt(&limit_name)?;
    let mut db = app.db();
    let tx = db.transaction()?;
    if two_step::is_on(&tx, user.id)? {
        return Err(conflict("Two-step sign-in is already on."));
    }
    if !two_step::accept_code(&tx, user.id, &given.code)? {
        return Err(invalid(
            "That code isn't right. Check that your phone shows the right time, and try the next code.",
        ));
    }
    tx.execute("UPDATE two_step SET is_on = 1 WHERE user_id = ?", [user.id])?;
    let codes = two_step::new_recovery_codes(&tx, user.id)?;
    audit::note(&tx, user.id, Kind::Access, "turned on two-step sign-in")?;
    tx.commit()?;
    app.clear_failed_logins(&limit_name);
    Ok(Json(json!({ "recovery_codes": codes })))
}

pub async fn turn_off(State(app): State<App>, user: User, Json(given): Json<Confirmation>) -> Result<Json<Value>> {
    user.require_browser()?;
    confirm_password(&app, &user, given.password).await?;
    let mut db = app.db();
    let tx = db.transaction()?;
    two_step::turn_off(&tx, user.id)?;
    audit::note(&tx, user.id, Kind::Access, "turned off their two-step sign-in")?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// Replaces the recovery codes, for someone who has used or lost them.
pub async fn new_codes(State(app): State<App>, user: User, Json(given): Json<Confirmation>) -> Result<Json<Value>> {
    user.require_browser()?;
    confirm_password(&app, &user, given.password).await?;
    let mut db = app.db();
    let tx = db.transaction()?;
    if !two_step::is_on(&tx, user.id)? {
        return Err(conflict("Turn two-step sign-in on first."));
    }
    let codes = two_step::new_recovery_codes(&tx, user.id)?;
    audit::note(&tx, user.id, Kind::Access, "made new recovery codes")?;
    tx.commit()?;
    Ok(Json(json!({ "recovery_codes": codes })))
}
