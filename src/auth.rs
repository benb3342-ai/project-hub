//! Passwords, sessions and permissions.

use std::cell::Cell;
use std::time::{Duration, Instant};

use argon2::Argon2;
use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use axum::extract::{FromRequestParts, Request};
use axum::http::Method;
use axum::http::header::{AUTHORIZATION, COOKIE, HeaderMap, USER_AGENT};
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};

use crate::error::{Result, conflict, forbidden, internal, invalid, not_found, too_many_attempts, unauthorised};
use crate::{App, AppState, db};

/// How every access token begins, so that people and tools can tell what one is for.
pub const TOKEN_START: &str = "projecthub_";
const COOKIE_NAME: &str = "project_hub_session";
const SESSION_DAYS: i64 = 30;
const MIN_PASSWORD_LENGTH: usize = 10;
const MAX_FAILED_LOGINS: usize = 10;
const FAILED_LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);

/// The signed-in person. Adding this to a handler makes sign-in required.
#[derive(Clone, Debug)]
pub struct User {
    pub id: i64,
    pub is_admin: bool,
    /// Whether this is a script using one of their access tokens.
    pub is_script: bool,
}

impl User {
    /// For work that the server does by itself on behalf of whoever set it up.
    pub fn behind_the_scenes(id: i64) -> User {
        User { id, is_admin: false, is_script: false }
    }

    /// Keeps access tokens away from how someone signs in, so a stolen one can't lead to a stolen account.
    pub fn require_browser(&self) -> Result<()> {
        if self.is_script { Err(forbidden("An access token can't do that. Sign in to do it.")) } else { Ok(()) }
    }

    /// Access tokens are for work, so they can't change the installation even when they belong to an administrator.
    pub fn require_admin(&self) -> Result<()> {
        self.require_browser()?;
        if self.is_admin { Ok(()) } else { Err(forbidden("Only an administrator can do that.")) }
    }
}

tokio::task_local! {
    /// Who the request being answered is for, once we know.
    static VIEWER: Cell<i64>;
}

/// The id of whoever the current request is for, or nobody.
pub fn viewer() -> i64 {
    VIEWER.try_with(Cell::get).unwrap_or(db::NOBODY)
}

/// Remembers who each request is for while it is answered.
pub async fn remember_viewer(request: Request, next: Next) -> Response {
    VIEWER.scope(Cell::new(db::NOBODY), next.run(request)).await
}

impl FromRequestParts<App> for User {
    type Rejection = crate::error::AppError;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self> {
        let user = signed_in(parts, app)?;
        // There is nowhere to remember it while deciding which thread to use, which is fine.
        let _ = VIEWER.try_with(|viewer| viewer.set(user.id));
        Ok(user)
    }
}

fn signed_in(parts: &Parts, app: &App) -> Result<User> {
    if let Some(token) = access_token(parts) {
        return script(app, parts, &token);
    }
    let hash = hash_token(&session_token(parts).ok_or_else(|| unauthorised("Please sign in."))?);
    let (user, was_used_lately) = app
        .read()
        .prepare_cached(&format!(
            "SELECT users.id, users.is_admin, {USED_LATELY} FROM sessions JOIN users ON users.id = user_id
                 WHERE token_hash = ? AND expires_at > {} AND is_active AND NOT is_gone",
            db::NOW
        ))?
        .query_row([&hash], |row| {
            Ok((User { id: row.get(0)?, is_admin: row.get(1)?, is_script: false }, row.get::<_, bool>(2)?))
        })
        .optional()?
        .ok_or_else(|| unauthorised("Please sign in."))?;
    if !was_used_lately {
        note_use(app, "sessions", hash);
    }
    Ok(user)
}

/// Whether we noted in the last hour that this was used. Noting every request would mean a save for each.
const USED_LATELY: &str = "coalesce(unixepoch(used_at) > unixepoch('now') - 3600, 0)";

fn note_use(app: &App, table: &'static str, hash: String) {
    let app = app.clone();
    // Nobody should wait for this, so a slow disk doesn't hold up the page.
    tokio::task::spawn_blocking(move || {
        let sql = format!("UPDATE {table} SET used_at = {} WHERE token_hash = ?", db::NOW);
        if let Err(cause) = app.db().execute(&sql, [hash]) {
            eprintln!("error: {cause}");
        }
    });
}

fn access_token(parts: &Parts) -> Option<String> {
    let (word, token) = parts.headers.get(AUTHORIZATION)?.to_str().ok()?.trim().split_once(' ')?;
    word.eq_ignore_ascii_case("bearer").then(|| token.trim().to_owned())
}

/// The person whose access token a script is using.
fn script(app: &App, parts: &Parts, token: &str) -> Result<User> {
    let hash = hash_token(token);
    let (user, can_write, was_used_lately) = app
        .read()
        .prepare_cached(&format!(
            "SELECT users.id, users.is_admin, can_write, {USED_LATELY} FROM access_tokens
             JOIN users ON users.id = user_id
             WHERE token_hash = ? AND coalesce(last_day >= date('now'), 1) AND is_active AND NOT is_gone"
        ))?
        .query_row([&hash], |row| {
            let user = User { id: row.get(0)?, is_admin: row.get(1)?, is_script: true };
            Ok((user, row.get::<_, bool>(2)?, row.get::<_, bool>(3)?))
        })
        .optional()?
        .ok_or_else(|| unauthorised("That access token doesn't work. It may have been deleted, or run out."))?;
    if !can_write && parts.method != Method::GET && parts.method != Method::HEAD {
        return Err(forbidden("This access token can only read."));
    }
    if !was_used_lately {
        note_use(app, "access_tokens", hash);
    }
    Ok(user)
}

/// Whoever is asking, for the few pages that also work without signing in.
pub struct Visitor(pub Option<User>);

impl FromRequestParts<App> for Visitor {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> std::result::Result<Self, Self::Rejection> {
        Ok(Visitor(User::from_request_parts(parts, app).await.ok()))
    }
}

/// What someone may do in a project. Each role includes the ones before it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Role {
    Viewer,
    Member,
    Admin,
}

impl Role {
    pub fn parse(name: &str) -> Result<Role> {
        match name {
            "viewer" => Ok(Role::Viewer),
            "member" => Ok(Role::Member),
            "admin" => Ok(Role::Admin),
            _ => Err(invalid("The role must be admin, member or viewer.")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Member => "member",
            Role::Admin => "admin",
        }
    }
}

/// Checks the person has at least `needed` in the project, and returns their role.
/// People outside a project are told it doesn't exist, so its name can't be probed.
/// An archived project can only be read, which we can tell from the connection that the handler uses.
pub fn require_role(db: &Connection, user: &User, project_id: i64, needed: Role) -> Result<Role> {
    let is_live = "SELECT archived_at IS NOT NULL FROM projects WHERE id = ? AND deleted_at IS NULL";
    let Some(is_archived) = db::value::<bool>(db, is_live, [project_id])? else {
        return Err(not_found("That project"));
    };
    match role_in(db, user, project_id)? {
        None => Err(not_found("That project")),
        Some(role) if role < needed => Err(forbidden(format!("You need the {} role to do that.", needed.name()))),
        Some(_) if is_archived && needed > Role::Viewer && !db::is_reader(db)? => {
            Err(conflict("This project is archived, so nothing in it can change. A project admin can bring it back."))
        }
        Some(role) => Ok(role),
    }
}

/// Someone's role in a project, whether or not it is archived or deleted. Administrators can do anything.
pub fn role_in(db: &Connection, user: &User, project_id: i64) -> Result<Option<Role>> {
    if user.is_admin {
        return Ok(Some(Role::Admin));
    }
    let sql = "SELECT role FROM memberships WHERE project_id = ? AND user_id = ?";
    db::value::<String>(db, sql, [project_id, user.id])?.map(|name| Role::parse(&name)).transpose()
}

pub fn hash_password(password: &str) -> Result<String> {
    if password.chars().count() < MIN_PASSWORD_LENGTH {
        return Err(invalid(format!("Use a password of at least {MIN_PASSWORD_LENGTH} characters.")));
    }
    if password.len() > 1000 {
        return Err(invalid("That password is too long."));
    }
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default().hash_password(password.as_bytes(), &salt).map_err(internal)?;
    Ok(hash.to_string())
}

/// Checks a password. With no stored hash it still does the same amount of
/// work, so the response time doesn't reveal which accounts exist.
pub fn password_matches(password: &str, stored: Option<&str>) -> bool {
    match stored.and_then(|hash| PasswordHash::new(hash).ok()) {
        Some(hash) => Argon2::default().verify_password(password.as_bytes(), &hash).is_ok(),
        None => {
            let salt = SaltString::generate(&mut OsRng);
            let _ = Argon2::default().hash_password(password.as_bytes(), &salt);
            false
        }
    }
}

impl AppState {
    /// Call before checking a password. It counts as a failure until
    /// `clear_failed_logins` is called, so parallel guesses are limited too.
    pub fn count_login_attempt(&self, email: &str) -> Result<()> {
        let mut attempts = self.failed_logins.lock().unwrap_or_else(|p| p.into_inner());
        attempts.retain(|_, times| {
            times.retain(|time| time.elapsed() < FAILED_LOGIN_WINDOW);
            !times.is_empty()
        });
        let times = attempts.entry(email.to_lowercase()).or_default();
        if times.len() >= MAX_FAILED_LOGINS {
            return Err(too_many_attempts());
        }
        times.push(Instant::now());
        Ok(())
    }

    pub fn clear_failed_logins(&self, email: &str) {
        self.failed_logins.lock().unwrap_or_else(|p| p.into_inner()).remove(&email.to_lowercase());
    }

    /// Starts a session and returns the cookie that carries it.
    pub fn start_session(&self, user_id: i64, headers: &HeaderMap) -> Result<String> {
        let token = random_token();
        let db = self.db();
        db.execute(&format!("DELETE FROM sessions WHERE expires_at <= {}", db::NOW), [])?;
        db.execute(
            &format!(
                "INSERT INTO sessions (token_hash, user_id, expires_at, device, started_at, used_at)
                 VALUES (?, ?, strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ? || ' days'), ?, {now}, {now})",
                now = db::NOW
            ),
            params![hash_token(&token), user_id, SESSION_DAYS, device(headers)],
        )?;
        Ok(self.cookie(&token, SESSION_DAYS * 24 * 60 * 60))
    }

    pub fn expired_cookie(&self) -> String {
        self.cookie("", 0)
    }

    fn cookie(&self, token: &str, max_age: i64) -> String {
        let secure = if self.secure_cookies { "; Secure" } else { "" };
        // SameSite=Strict stops other websites from making requests as this person.
        format!("{COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}")
    }
}

/// Names the browser and the kind of computer, such as "Firefox on Windows", from what the browser says about itself.
fn device(headers: &HeaderMap) -> String {
    let about = headers.get(USER_AGENT).and_then(|value| value.to_str().ok()).unwrap_or_default();
    // Most browsers also claim to be the ones further down, so the order matters.
    let find =
        |choices: &[(&str, &'static str)]| choices.iter().find(|(sign, _)| about.contains(sign)).map(|(_, name)| *name);
    let browser = find(&[
        ("Edg", "Edge"),
        ("OPR/", "Opera"),
        ("Firefox/", "Firefox"),
        ("FxiOS/", "Firefox"),
        ("Chrome/", "Chrome"),
        ("CriOS/", "Chrome"),
        ("Safari/", "Safari"),
    ]);
    let system = find(&[
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Windows", "Windows"),
        ("CrOS", "ChromeOS"),
        ("Mac OS", "Mac"),
        ("Linux", "Linux"),
    ]);
    match (browser, system) {
        (Some(browser), Some(system)) => format!("{browser} on {system}"),
        (one, other) => one.or(other).unwrap_or("Another device").to_owned(),
    }
}

pub fn session_token(parts: &Parts) -> Option<String> {
    parts
        .headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|header| header.to_str().ok())
        .flat_map(|header| header.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(COOKIE_NAME)?.strip_prefix('='))
        .map(str::to_owned)
}

pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex(&bytes)
}

pub fn hash_token(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_have_short_names() {
        for (about, name) in [
            (
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0",
                "Edge on Windows",
            ),
            ("Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0", "Firefox on Linux"),
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1",
                "Safari on iPhone",
            ),
            ("curl/8.5.0", "Another device"),
        ] {
            let headers = HeaderMap::from_iter([(USER_AGENT, about.parse().unwrap())]);
            assert_eq!(device(&headers), name);
        }
    }
}
