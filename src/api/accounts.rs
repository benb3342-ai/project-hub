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
use crate::directory::{self, Entry, Refusal, Who};
use crate::error::{Result, conflict, forbidden, invalid, not_found, unauthorised, unavailable};
use crate::{App, db, two_step};

const PUBLIC_COLUMNS: &str = "id, name, email, is_admin, is_active, is_gone,
    directory_id IS NOT NULL AS is_from_directory, password_hash <> '' AS is_password_here,
    EXISTS (SELECT 1 FROM two_step WHERE user_id = users.id AND is_on) AS is_two_step_on";

#[derive(Deserialize)]
pub struct NewUser {
    name: String,
    email: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    is_admin: bool,
    /// Whether they sign in with their company account, and so need no password here.
    #[serde(default)]
    is_from_directory: bool,
}

#[derive(Deserialize)]
pub struct Credentials {
    /// Or their username, when company accounts are turned on.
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
    is_from_directory: Option<bool>,
    skill_ids: Option<Vec<i64>>,
    /// Who approves their time each week, or 0 for nobody.
    approver_id: Option<i64>,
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
    let db = app.read();
    Ok(Json(json!({ "needs_setup": needs_setup(&db)?, "is_directory_on": directory::if_on(&db)?.is_some() })))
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

/// Finds whose email address and password these are, here or in the company directory.
async fn find_by_password(app: &App, email: &str, password: String) -> Result<Option<i64>> {
    let (account, company) = {
        let db = app.db();
        let account = db
            .query_row(
                "SELECT id, password_hash, directory_id IS NOT NULL, is_gone FROM users WHERE email = ? AND is_active",
                [email.trim()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        (account, directory::if_on(&db)?)
    };
    let account: Option<(i64, String, bool, bool)> = account;
    // Someone with a password here isn't looked for in the directory, unless an administrator said so.
    let is_company_account = account.as_ref().is_none_or(|(_, _, is_from_directory, _)| *is_from_directory);
    if let Some(settings) = company.filter(|_| is_company_account) {
        match directory::sign_in(&settings, Who::Name(email), &password).await {
            Ok(entry) => return find_or_add(&app.db(), &settings, entry),
            Err(Refusal::Wrong) => {}
            Err(Refusal::Broken(problem)) => {
                eprintln!("error: {problem}");
                // Administrators can still use their password here, to put things right.
                if account.as_ref().is_none_or(|(_, hash, ..)| hash.is_empty()) {
                    return Err(unavailable("Company accounts can't be checked just now. Try again in a few minutes."));
                }
            }
        }
    }
    let (id, hash) = account.filter(|(.., is_gone)| !is_gone).map(|(id, hash, ..)| (id, hash)).unzip();
    let correct = in_background(move || auth::password_matches(&password, hash.as_deref())).await?;
    Ok(id.filter(|_| correct))
}

/// The account of someone whom the directory has let in.
fn find_or_add(db: &Connection, settings: &directory::Settings, entry: Entry) -> Result<Option<i64>> {
    let account: Option<(i64, Option<String>, bool)> = db
        .query_row(
            "SELECT id, directory_id, is_active FROM users WHERE directory_id = ?1 OR email = ?2
             ORDER BY directory_id = ?1 DESC LIMIT 1",
            params![entry.id, entry.email],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    match account {
        Some((_, _, false)) => Ok(None),
        // Some directories let people change their own email address, so matching one isn't enough by itself
        // to hand over an account.
        Some((_, None, true)) => Err(forbidden(
            "There is already an account here with your email address and its own password. Sign in with that, or ask an administrator to change it to your company account.",
        )),
        Some((_, Some(id), true)) if !id.is_empty() && id != entry.id => Ok(None),
        Some((id, Some(_), true)) => {
            db.execute("UPDATE users SET directory_id = ?, is_gone = 0 WHERE id = ?", params![entry.id, id])?;
            Ok(Some(id))
        }
        None if !settings.adds_people => {
            Err(forbidden("You don't have an account here yet. Ask an administrator to add you."))
        }
        None => {
            let email = clean_email(&entry.email).map_err(|_| {
                forbidden("Your company account has no email address, so an administrator has to add you.")
            })?;
            let name: String = entry.name.chars().take(100).collect();
            let id = insert_user(db, &name, &email, "", false)?;
            db.execute("UPDATE users SET directory_id = ? WHERE id = ?", params![entry.id, id])?;
            audit::note(db, id, Kind::Access, "got an account by signing in with their company account")?;
            Ok(Some(id))
        }
    }
}

pub async fn login(
    State(app): State<App>,
    headers: HeaderMap,
    Json(given): Json<Credentials>,
) -> Result<impl IntoResponse> {
    app.count_login_attempt(&given.email)?;
    let Some(id) = find_by_password(&app, &given.email, given.password).await? else {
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
    let sql = format!(
        "SELECT {PUBLIC_COLUMNS}, email_news,
                coalesce((SELECT json_extract(value, '$.is_on') FROM settings WHERE name = 'mail'), 0) AS is_mail_on
         FROM users WHERE id = ?"
    );
    Ok(Json(db::row(&app.read(), &sql, [user.id])?.ok_or_else(|| not_found("Your account"))?))
}

/// Asks for the password again before changing how someone signs in.
pub async fn confirm_password(app: &App, user: &User, password: String) -> Result<()> {
    let limit_name = format!("password check for user {}", user.id);
    app.count_login_attempt(&limit_name)?;
    let (stored, company) = {
        let db = app.db();
        let sql = "SELECT password_hash, directory_id FROM users WHERE id = ?";
        let stored: (String, Option<String>) = db.query_row(sql, [user.id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        (stored, directory::if_on(&db)?)
    };
    let (hash, directory_id) = stored;
    let company = company.zip(directory_id.filter(|id| !id.is_empty()));
    let is_right = match &company {
        Some((settings, id)) => match directory::sign_in(settings, Who::Id(id), &password).await {
            Ok(_) => true,
            Err(Refusal::Wrong) => false,
            Err(Refusal::Broken(problem)) => {
                eprintln!("error: {problem}");
                false
            }
        },
        None => false,
    };
    if !is_right && !in_background(move || auth::password_matches(&password, Some(&hash))).await? {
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
    if db::exists(&app.read(), "SELECT 1 FROM users WHERE id = ? AND password_hash = ''", [user.id])? {
        return Err(conflict(
            "You sign in with your company account, so change its password where your company keeps it.",
        ));
    }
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
    let sql = format!("SELECT {PUBLIC_COLUMNS}, approver_id FROM users ORDER BY name COLLATE NOCASE");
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
    // An administrator needs a password here as well, for when the directory can't be reached.
    let hash = if new.is_from_directory && (!new.is_admin || new.password.is_empty()) {
        String::new()
    } else {
        in_background(move || auth::hash_password(&new.password)).await??
    };
    let mut db = app.db();
    let tx = db.transaction()?;
    let id = insert_user(&tx, &name, &email, &hash, new.is_admin)?;
    if new.is_from_directory {
        tx.execute("UPDATE users SET directory_id = '' WHERE id = ?", [id])?;
    }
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
    let was = "SELECT name, email, is_admin, is_active, directory_id IS NOT NULL FROM users WHERE id = ?";
    let (old_name, old_email, was_admin, was_active, was_from_directory): (String, String, bool, bool, bool) = tx
        .query_row(was, [id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)))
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
    if let Some(approver) = changes.approver_id {
        if approver == id || (approver != 0 && !db::exists(&tx, "SELECT 1 FROM users WHERE id = ?", [approver])?) {
            return Err(invalid("Choose someone else to approve their time."));
        }
        tx.execute("UPDATE users SET approver_id = nullif(?, 0) WHERE id = ?", [approver, id])?;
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
    if let Some(is_from_directory) = changes.is_from_directory {
        set_company_account(&tx, id, is_from_directory)?;
        if is_from_directory != was_from_directory {
            let what = if is_from_directory { "their company account" } else { "a password kept here" };
            note(format!("changed {old_name} to sign in with {what}"))?;
        }
    }
    // Only administrators have both kinds.
    tx.execute("UPDATE users SET password_hash = '' WHERE id = ? AND directory_id IS NOT NULL AND NOT is_admin", [id])?;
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

/// Lets someone sign in with their company account, or go back to a password kept here.
fn set_company_account(db: &Connection, id: i64, is_from_directory: bool) -> Result<()> {
    if is_from_directory {
        db.execute("UPDATE users SET directory_id = coalesce(directory_id, '') WHERE id = ?", [id])?;
        return Ok(());
    }
    if db::exists(db, "SELECT 1 FROM users WHERE id = ? AND password_hash = ''", [id])? {
        return Err(invalid("Give them a password to sign in with instead."));
    }
    db.execute("UPDATE users SET directory_id = NULL, is_gone = 0 WHERE id = ?", [id])?;
    Ok(())
}
