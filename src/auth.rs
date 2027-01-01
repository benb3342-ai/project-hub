//! Passwords, sessions and permissions.

use std::time::{Duration, Instant};

use argon2::Argon2;
use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use axum::extract::FromRequestParts;
use axum::http::header::COOKIE;
use axum::http::request::Parts;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};

use crate::error::{Result, conflict, forbidden, internal, invalid, not_found, too_many_attempts, unauthorised};
use crate::{App, AppState, db};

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
}

impl User {
    pub fn require_admin(&self) -> Result<()> {
        if self.is_admin { Ok(()) } else { Err(forbidden("Only an administrator can do that.")) }
    }
}

impl FromRequestParts<App> for User {
    type Rejection = crate::error::AppError;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self> {
        let token = session_token(parts).ok_or_else(|| unauthorised("Please sign in."))?;
        app.read()
            .prepare_cached(&format!(
                "SELECT users.id, users.is_admin FROM sessions JOIN users ON users.id = user_id
                 WHERE token_hash = ? AND expires_at > {} AND is_active",
                db::NOW
            ))?
            .query_row([hash_token(&token)], |row| Ok(User { id: row.get(0)?, is_admin: row.get(1)? }))
            .optional()?
            .ok_or_else(|| unauthorised("Please sign in."))
    }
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
    pub fn start_session(&self, user_id: i64) -> Result<String> {
        let token = random_token();
        let db = self.db();
        db.execute(&format!("DELETE FROM sessions WHERE expires_at <= {}", db::NOW), [])?;
        db.execute(
            "INSERT INTO sessions (token_hash, user_id, expires_at)
             VALUES (?, ?, strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ? || ' days'))",
            params![hash_token(&token), user_id, SESSION_DAYS],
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
