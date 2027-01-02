//! The audit log: who signed in, and who changed what people can do or how the installation is set up.

use rusqlite::{Connection, params};

use crate::db;
use crate::error::Result;

const DAYS_TO_KEEP: i64 = 730;
/// Strangers can fail to sign in as often as they like, so stop writing each one down after this many in an hour.
const MAX_FAILURES_AN_HOUR: i64 = 200;

#[derive(Clone, Copy)]
pub enum Kind {
    SignIn,
    /// What people are allowed to do.
    Access,
    Settings,
    Project,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::SignIn => "sign_in",
            Kind::Access => "access",
            Kind::Settings => "settings",
            Kind::Project => "project",
        }
    }
}

/// Writes down something that a person did. `what` follows their name, as in "signed in".
/// Call it inside the same transaction as the change, so that the two are saved together.
pub fn note(db: &Connection, user_id: i64, kind: Kind, what: impl AsRef<str>) -> Result<()> {
    db.execute(
        &format!(
            "INSERT INTO audit (at, user_id, name, kind, what) SELECT {}, id, name, ?, ? FROM users WHERE id = ?",
            db::NOW
        ),
        params![kind.name(), what.as_ref(), user_id],
    )?;
    Ok(())
}

pub fn note_failed_sign_in(db: &Connection, email: &str) -> Result<()> {
    let recent: Option<i64> = db::value(
        db,
        "SELECT count(*) FROM audit WHERE user_id IS NULL AND at > strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-1 hour')",
        [],
    )?;
    if recent >= Some(MAX_FAILURES_AN_HOUR) {
        return Ok(());
    }
    // People sometimes type a password in the wrong box, which must not end up in the log.
    let email: String = email.trim().chars().take(200).collect();
    let what = if email.contains('@') && !email.contains(char::is_whitespace) {
        format!("Someone failed to sign in as {email}")
    } else {
        "Someone failed to sign in".to_owned()
    };
    db.execute(&format!("INSERT INTO audit (at, kind, what) VALUES ({}, 'sign_in', ?)", db::NOW), [what])?;
    Ok(())
}

/// Forgets what happened more than two years ago.
pub fn delete_old(db: &Connection) -> rusqlite::Result<usize> {
    db.execute("DELETE FROM audit WHERE at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ? || ' days')", [-DAYS_TO_KEEP])
}

/// Someone's name, for a line in the log.
pub fn name_of(db: &Connection, user_id: i64) -> Result<String> {
    Ok(db::value(db, "SELECT name FROM users WHERE id = ?", [user_id])?.unwrap_or_default())
}

/// A project's name and key, for a line in the log.
pub fn project_name(db: &Connection, project_id: i64) -> Result<String> {
    Ok(db::value(db, "SELECT name || ' (' || key || ')' FROM projects WHERE id = ?", [project_id])?.unwrap_or_default())
}
