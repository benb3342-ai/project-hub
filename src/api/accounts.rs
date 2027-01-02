//! First-time setup, signing in and out, and managing people's accounts.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::header::{HeaderMap, SET_COOKIE};
use axum::http::request::Parts;
use axum::response::{AppendHeaders, IntoResponse};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{in_background, required_text};
use crate::audit::{self, Kind};
use crate::auth::{self, User};
use crate::error::{Result, conflict, invalid, not_found, unauthorised};
use crate::{App, db, two_step};

const PUBLIC_COLUMNS: &str = "id, name, email, is_admin, is_active,
    EXISTS (SELECT 1 FROM two_step WHERE user_id = users.id AND is_on) AS is_two_step_on";

#[derive(Deserialize)]
pub struct NewUser {
    name: String,
    email: String,
    password: String,
    #[serde(default)]
    is_admin: bool,
}

#[derive(Deserialize)]
pub struct Credentials {
    email: String,
    password: String,
    /// From their phone app, or a recovery code. Only for people who have turned on two-step sign-in.
    #[serde(default)]
    code: String,
}

#[derive(Deserialize)]
pub struct PasswordChange {
    current: String,
    new: String,
}

#[derive(Deserialize)]
pub struct UserChanges {
    name: Option<String>,
    email: Option<String>,
    password: Option<String>,
    is_admin: Option<bool>,
    is_active: Option<bool>,
    skill_ids: Option<Vec<i64>>,
    /// Lets in someone who has lost their phone.
    #[serde(default)]
    turn_off_two_step: bool,
}

fn clean_email(email: &str) -> Result<String> {
    let email = required_text(email, "The email address", 200)?;
    if !email.contains('@') || email.contains(char::is_whitespace) {
        return Err(invalid("That doesn't look like an email address."));
    }
    Ok(email)
}

fn insert_user(db: &Connection, name: &str, email: &str, hash: &str, is_admin: bool) -> Result<i64> {
    if db::exists(db, "SELECT 1 FROM users WHERE email = ?", [email])? {
        return Err(conflict("Someone already has that email address."));
    }
    db.execute(
        &format!(
            "INSERT INTO users (name, email, password_hash, is_admin, created_at) VALUES (?, ?, ?, ?, {})",
            db::NOW
        ),
        params![name, email, hash, is_admin],
    )?;
    Ok(db.last_insert_rowid())
}

fn needs_setup(db: &Connection) -> Result<bool> {
    Ok(!db::exists(db, "SELECT 1 FROM users", [])?)
}

pub async fn status(State(app): State<App>) -> Result<Json<Value>> {
    Ok(Json(json!({ "needs_setup": needs_setup(&app.read())? })))
}

/// Creates the first administrator. It only works while there are no accounts.
pub async fn setup(State(app): State<App>, headers: HeaderMap, Json(new): Json<NewUser>) -> Result<impl IntoResponse> {
    let name = required_text(&new.name, "The name", 100)?;
    let email = clean_email(&new.email)?;
    if !needs_setup(&app.db())? {
        return Err(conflict("Project Hub has already been set up."));
    }
    let hash = in_background(move || auth::hash_password(&new.password)).await??;
    let id = {
        let mut db = app.db();
        let tx = db.transaction()?;
        // Check again now we hold the database, in case two people did this at once.
        if !needs_setup(&tx)? {
            return Err(conflict("Project Hub has already been set up."));
        }
        let id = insert_user(&tx, &name, &email, &hash, true)?;
        audit::note(&tx, id, Kind::Settings, "set up Project Hub")?;
        tx.commit()?;
        id
    };
    let cookie = app.start_session(id, &headers)?;
    Ok((AppendHeaders([(SET_COOKIE, cookie)]), Json(json!({ "ok": true }))))
}

pub async fn login(
    State(app): State<App>,
    headers: HeaderMap,
    Json(given): Json<Credentials>,
) -> Result<impl IntoResponse> {
    app.count_login_attempt(&given.email)?;
    let account: Option<(i64, String)> = app
        .db()
        .query_row("SELECT id, password_hash FROM users WHERE email = ? AND is_active", [given.email.trim()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    let (id, hash) = account.unzip();
    let correct = in_background(move || auth::password_matches(&given.password, hash.as_deref())).await?;
    let Some(id) = id.filter(|_| correct) else {
        audit::note_failed_sign_in(&app.db(), &given.email)?;
        return Err(unauthorised("That email address and password don't match."));
    };
    {
        let mut db = app.db();
        let tx = db.transaction()?;
        if two_step::is_on(&tx, id)? {
            if given.code.trim().is_empty() {
                return Ok((AppendHeaders(None), Json(json!({ "needs_code": true }))));
            }
            if !two_step::accept_code(&tx, id, &given.code)? && !two_step::accept_recovery_code(&tx, id, &given.code)? {
                drop(tx);
                audit::note_failed_sign_in(&db, &given.email)?;
                return Err(unauthorised("That code isn't right. Each code works once, so try the next one."));
            }
        }
        audit::note(&tx, id, Kind::SignIn, "signed in")?;
        tx.commit()?;
    }
    app.clear_failed_logins(&given.email);
    let cookie = app.start_session(id, &headers)?;
    Ok((AppendHeaders(Some((SET_COOKIE, cookie))), Json(json!({ "ok": true }))))
}

pub async fn logout(State(app): State<App>, parts: Parts) -> Result<impl IntoResponse> {
    if let Some(token) = auth::session_token(&parts) {
        app.db().execute("DELETE FROM sessions WHERE token_hash = ?", [auth::hash_token(&token)])?;
    }
    Ok((AppendHeaders([(SET_COOKIE, app.expired_cookie())]), Json(json!({ "ok": true }))))
}

pub async fn me(State(app): State<App>, user: User) -> Result<Json<Value>> {
    let sql = format!("SELECT {PUBLIC_COLUMNS} FROM users WHERE id = ?");
    Ok(Json(db::row(&app.read(), &sql, [user.id])?.ok_or_else(|| not_found("Your account"))?))
}

/// Asks for the password again before changing how someone signs in.
pub async fn confirm_password(app: &App, user: &User, password: String) -> Result<()> {
    let limit_name = format!("password check for user {}", user.id);
    app.count_login_attempt(&limit_name)?;
    let stored: Option<String> = db::value(&app.db(), "SELECT password_hash FROM users WHERE id = ?", [user.id])?;
    if !in_background(move || auth::password_matches(&password, stored.as_deref())).await? {
        return Err(invalid("Your current password isn't right."));
    }
    app.clear_failed_logins(&limit_name);
    Ok(())
}

pub async fn change_password(
    State(app): State<App>,
    user: User,
    headers: HeaderMap,
    Json(change): Json<PasswordChange>,
) -> Result<impl IntoResponse> {
    user.require_browser()?;
    confirm_password(&app, &user, change.current).await?;
    let hash = in_background(move || auth::hash_password(&change.new)).await??;
    {
        let mut db = app.db();
        let tx = db.transaction()?;
        tx.execute("UPDATE users SET password_hash = ? WHERE id = ?", params![hash, user.id])?;
        // Sign out every other device, in case the old password had leaked.
        tx.execute("DELETE FROM sessions WHERE user_id = ?", [user.id])?;
        audit::note(&tx, user.id, Kind::Access, "changed their password")?;
        tx.commit()?;
    }
    let cookie = app.start_session(user.id, &headers)?;
    Ok((AppendHeaders([(SET_COOKIE, cookie)]), Json(json!({ "ok": true }))))
}

/// Everyone can see names, so they can add people to projects.
/// Only administrators see email addresses and account settings.
pub async fn list_users(State(app): State<App>, user: User) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    if !user.is_admin {
        let sql = "SELECT id, name FROM users WHERE is_active ORDER BY name COLLATE NOCASE";
        return Ok(Json(db::rows(&db, sql, [])?));
    }
    let sql = format!("SELECT {PUBLIC_COLUMNS} FROM users ORDER BY name COLLATE NOCASE");
    let mut people = db::rows(&db, &sql, [])?;
    for person in &mut people {
        let mut skills = db.prepare_cached("SELECT skill_id FROM user_skills WHERE user_id = ?")?;
        let ids = skills.query_map([person["id"].as_i64()], |row| row.get(0))?;
        person["skill_ids"] = json!(ids.collect::<rusqlite::Result<Vec<i64>>>()?);
    }
    Ok(Json(people))
}

pub async fn create_user(State(app): State<App>, user: User, Json(new): Json<NewUser>) -> Result<Json<Value>> {
    user.require_admin()?;
    let name = required_text(&new.name, "The name", 100)?;
    let email = clean_email(&new.email)?;
    let hash = in_background(move || auth::hash_password(&new.password)).await??;
    let mut db = app.db();
    let tx = db.transaction()?;
    let id = insert_user(&tx, &name, &email, &hash, new.is_admin)?;
    let role = if new.is_admin { " as an administrator" } else { "" };
    audit::note(&tx, user.id, Kind::Access, format!("added {name} ({email}){role}"))?;
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

pub async fn update_user(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<UserChanges>,
) -> Result<Json<Value>> {
    user.require_admin()?;
    if id == user.id && (changes.is_admin == Some(false) || changes.is_active == Some(false)) {
        return Err(invalid("You can't remove your own access. Ask another administrator."));
    }
    let hash = match changes.password {
        Some(password) => Some(in_background(move || auth::hash_password(&password)).await??),
        None => None,
    };
    let mut db = app.db();
    let tx = db.transaction()?;
    let (old_name, old_email, was_admin, was_active): (String, String, bool, bool) = tx
        .query_row("SELECT name, email, is_admin, is_active FROM users WHERE id = ?", [id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .optional()?
        .ok_or_else(|| not_found("That person"))?;
    let note = |what: String| audit::note(&tx, user.id, Kind::Access, what);
    if let Some(name) = changes.name {
        let name = required_text(&name, "The name", 100)?;
        tx.execute("UPDATE users SET name = ? WHERE id = ?", params![name, id])?;
        if name != old_name {
            note(format!("changed the name of {old_name} to {name}"))?;
        }
    }
    if let Some(email) = changes.email {
        let email = clean_email(&email)?;
        if db::exists(&tx, "SELECT 1 FROM users WHERE email = ? AND id <> ?", params![email, id])? {
            return Err(conflict("Someone already has that email address."));
        }
        tx.execute("UPDATE users SET email = ? WHERE id = ?", params![email, id])?;
        if email != old_email {
            note(format!("changed the email address of {old_name} from {old_email} to {email}"))?;
        }
    }
    if let Some(is_admin) = changes.is_admin {
        tx.execute("UPDATE users SET is_admin = ? WHERE id = ?", params![is_admin, id])?;
        match (was_admin, is_admin) {
            (false, true) => note(format!("made {old_name} an administrator"))?,
            (true, false) => note(format!("stopped {old_name} being an administrator"))?,
            _ => {}
        }
    }
    if let Some(is_active) = changes.is_active {
        tx.execute("UPDATE users SET is_active = ? WHERE id = ?", params![is_active, id])?;
        match (was_active, is_active) {
            (false, true) => note(format!("let {old_name} sign in again"))?,
            (true, false) => note(format!("stopped {old_name} signing in"))?,
            _ => {}
        }
    }
    if let Some(skill_ids) = changes.skill_ids {
        tx.execute("DELETE FROM user_skills WHERE user_id = ?", [id])?;
        for skill_id in skill_ids {
            tx.execute("INSERT OR IGNORE INTO user_skills SELECT ?, id FROM skills WHERE id = ?", [id, skill_id])?;
        }
    }
    if let Some(hash) = &hash {
        tx.execute("UPDATE users SET password_hash = ? WHERE id = ?", params![hash, id])?;
        note(format!("gave {old_name} a new password"))?;
    }
    if changes.turn_off_two_step {
        if id == user.id {
            return Err(invalid("Turn off your own two-step sign-in on your account page."));
        }
        two_step::turn_off(&tx, id)?;
        note(format!("turned off two-step sign-in for {old_name}"))?;
    }
    if id != user.id && (hash.is_some() || changes.is_active == Some(false)) {
        tx.execute("DELETE FROM sessions WHERE user_id = ?", [id])?;
        // Whoever had the old password may have made these.
        tx.execute("DELETE FROM access_tokens WHERE user_id = ?", [id])?;
    }
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}
