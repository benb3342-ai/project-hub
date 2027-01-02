//! Reading the audit log, which only administrators can do.

use axum::Json;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::Value;

use super::export::csv_file;
use crate::auth::User;
use crate::error::Result;
use crate::{App, db};

const PAGE: i64 = 100;

/// Leave anything out to see all of it.
#[derive(Deserialize)]
pub struct Question {
    kind: Option<String>,
    user_id: Option<i64>,
    from: Option<String>,
    to: Option<String>,
    /// The oldest line already shown, to carry on from there.
    before: Option<i64>,
}

fn find(db: &Connection, question: &Question, limit: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT id, at, name, kind, what FROM audit
         WHERE (?1 IS NULL OR kind = ?1) AND (?2 IS NULL OR user_id = ?2) AND (?3 IS NULL OR date(at) >= ?3)
           AND (?4 IS NULL OR date(at) <= ?4) AND (?5 IS NULL OR id < ?5)
         ORDER BY id DESC LIMIT ?6",
        params![question.kind, question.user_id, question.from, question.to, question.before, limit],
    )?)
}

pub async fn list(State(app): State<App>, user: User, Query(question): Query<Question>) -> Result<Json<Vec<Value>>> {
    user.require_admin()?;
    Ok(Json(find(&app.read(), &question, PAGE)?))
}

pub async fn export(
    State(app): State<App>,
    user: User,
    Query(question): Query<Question>,
) -> Result<impl IntoResponse + use<>> {
    user.require_admin()?;
    let rows = find(&app.read(), &question, -1)?;
    Ok(csv_file("audit log", &[("Time (UTC)", "at"), ("Who", "name"), ("What happened", "what")], &rows))
}
