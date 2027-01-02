//! What might go wrong in a project, how much it matters, and what is being done about it.

use axum::Json;
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use super::export::csv_file;
use super::items::project_of_item;
use super::types::LOOK;
use super::{optional_date, required_text};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, invalid, not_found};
use crate::{App, db};

const LONGEST_TEXT: usize = 5000;
const RESPONSES: [&str; 4] = ["avoid", "reduce", "share", "accept"];
const STATUSES: [&str; 3] = ["open", "happened", "closed"];
const ROAM: [&str; 4] = ["resolved", "owned", "accepted", "mitigated"];

fn done() -> Result<Json<Value>> {
    Ok(Json(json!({ "ok": true })))
}

/// A project's risks, with what is still open first and the worst at the top.
fn risks_of(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT risks.id, title, risks.description, likelihood, impact, likelihood * impact AS score, owner_id,
                owners.name AS owner_name, response, plan, status, review_date, risks.interval_id,
                intervals.name AS interval_name, roam, creators.name AS created_by, date(risks.created_at) AS raised_on
         FROM risks JOIN users AS creators ON creators.id = risks.created_by
         LEFT JOIN users AS owners ON owners.id = owner_id LEFT JOIN intervals ON intervals.id = risks.interval_id
         WHERE risks.project_id = ? ORDER BY status = 'closed', score DESC, impact DESC, risks.id",
        [project_id],
    )?)
}

pub async fn list(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    let mut risks = risks_of(&db, project_id)?;
    for risk in &mut risks {
        // Linked work may since have moved to a project that this person can't open.
        risk["items"] = json!(db::rows(
            &db,
            &format!(
                "SELECT items.id, key || '-' || number AS key, title, type, {LOOK}, states.name AS state_name, category
                 FROM risk_items JOIN live_items AS items ON items.id = item_id
                 JOIN projects ON projects.id = items.project_id JOIN states ON states.id = state_id
                 WHERE risk_id = ?1 AND (?2 OR items.project_id IN (SELECT project_id FROM memberships WHERE user_id = ?3))
                 ORDER BY number"
            ),
            params![risk["id"].as_i64(), user.is_admin, user.id],
        )?);
    }
    Ok(Json(risks))
}

const COLUMNS: [(&str, &str); 14] = [
    ("Risk", "title"),
    ("Description", "description"),
    ("Likelihood", "likelihood"),
    ("Impact", "impact"),
    ("Score", "score"),
    ("Owner", "owner_name"),
    ("Response", "response"),
    ("Plan", "plan"),
    ("Status", "status"),
    ("Review on", "review_date"),
    ("Planning Interval", "interval_name"),
    ("ROAM", "roam"),
    ("Raised by", "created_by"),
    ("Raised on", "raised_on"),
];

pub async fn export(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
) -> Result<impl IntoResponse + use<>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    let key: String = db::value(&db, "SELECT key FROM projects WHERE id = ?", [project_id])?.unwrap_or_default();
    Ok(csv_file(&format!("{key} risks"), &COLUMNS, &risks_of(&db, project_id)?))
}

/// Saves any of a risk's fields, by name.
fn change(db: &Connection, project_id: i64, id: i64, fields: &Map<String, Value>) -> Result<()> {
    let word = |value: &Value, allowed: &[&str], what: &str| match value.as_str() {
        Some(text) if allowed.contains(&text) => Ok(json!(text)),
        _ => Err(invalid(format!("That isn't {what} we recognise."))),
    };
    let belongs = |value: &Value, sql: &str, problem: &str| match value.as_i64() {
        Some(id) if db::exists(db, sql, [id, project_id])? => Ok(json!(id)),
        _ => Err(invalid(problem)),
    };
    for (field, value) in fields {
        let text = value.as_str().unwrap_or_default();
        let checked = match field.as_str() {
            "title" => json!(required_text(text, "The risk", 300)?),
            "description" | "plan" if text.chars().count() > LONGEST_TEXT => {
                return Err(invalid(format!("The {field} can be at most {LONGEST_TEXT} characters.")));
            }
            "description" | "plan" => json!(text.trim()),
            "likelihood" | "impact" => match value.as_i64() {
                Some(1..=5) => value.clone(),
                _ => return Err(invalid(format!("The {field} must be from 1 to 5."))),
            },
            "status" => word(value, &STATUSES, "a status")?,
            "review_date" => json!(optional_date(value)?),
            "owner_id" | "response" | "interval_id" | "roam" if value.is_null() => Value::Null,
            "response" => word(value, &RESPONSES, "a response")?,
            "roam" => word(value, &ROAM, "a ROAM column")?,
            "owner_id" => belongs(
                value,
                "SELECT 1 FROM memberships WHERE user_id = ? AND project_id = ?",
                "Choose someone in this project to own the risk.",
            )?,
            "interval_id" => belongs(
                value,
                "SELECT 1 FROM intervals WHERE id = ? AND project_id = ?",
                "That Planning Interval isn't in this project.",
            )?,
            _ => return Err(invalid(format!("Risks have no field called {field}."))),
        };
        // Only the names above get this far.
        let sql = format!("UPDATE risks SET {field} = ? WHERE id = ?");
        match &checked {
            Value::Null => db.execute(&sql, params![None::<i64>, id])?,
            Value::Number(number) => db.execute(&sql, params![number.as_i64(), id])?,
            other => db.execute(&sql, params![other.as_str(), id])?,
        };
    }
    // On a ROAM board, resolved means that it is no longer a risk.
    if let Some(roam) = fields.get("roam").filter(|_| !fields.contains_key("status")) {
        let status = if roam == "resolved" { "closed" } else { "open" };
        db.execute(
            "UPDATE risks SET status = ?1 WHERE id = ?2 AND (?1 = 'closed' OR status = 'closed')",
            params![status, id],
        )?;
    }
    db.execute(&format!("UPDATE risks SET updated_at = {} WHERE id = ?", db::NOW), [id])?;
    Ok(())
}

fn require_risk(db: &Connection, user: &User, id: i64) -> Result<i64> {
    let project_id = db::value(db, "SELECT project_id FROM risks WHERE id = ?", [id])?;
    let project_id = project_id.ok_or_else(|| not_found("That risk"))?;
    require_role(db, user, project_id, Role::Member)?;
    Ok(project_id)
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(mut fields): Json<Map<String, Value>>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Member)?;
    tx.execute(
        &format!(
            "INSERT INTO risks (project_id, title, likelihood, impact, created_by, created_at, updated_at)
             VALUES (?, '', 3, 3, ?, {now}, {now})",
            now = db::NOW
        ),
        [project_id, user.id],
    )?;
    let id = tx.last_insert_rowid();
    fields.entry("title").or_insert(Value::Null);
    change(&tx, project_id, id, &fields)?;
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

/// Fields left out stay as they are.
pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(fields): Json<Map<String, Value>>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = require_risk(&tx, &user, id)?;
    change(&tx, project_id, id, &fields)?;
    tx.commit()?;
    done()
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    require_risk(&db, &user, id)?;
    db.execute("DELETE FROM risks WHERE id = ?", [id])?;
    done()
}

/// Says that some work in the project is threatened by a risk, or deals with it.
pub async fn link(State(app): State<App>, user: User, Path((id, item)): Path<(i64, i64)>) -> Result<Json<Value>> {
    let db = app.db();
    if project_of_item(&db, item)? != require_risk(&db, &user, id)? {
        return Err(invalid("Link work in the same project as the risk."));
    }
    db.execute("INSERT OR IGNORE INTO risk_items (risk_id, item_id) VALUES (?, ?)", [id, item])?;
    done()
}

pub async fn unlink(State(app): State<App>, user: User, Path((id, item)): Path<(i64, i64)>) -> Result<Json<Value>> {
    let db = app.db();
    require_risk(&db, &user, id)?;
    db.execute("DELETE FROM risk_items WHERE risk_id = ? AND item_id = ?", [id, item])?;
    done()
}

/// The risks linked to a work item, in its own project.
pub fn risks_for(db: &Connection, item_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT risks.id, risks.title, likelihood * impact AS score, risks.status
         FROM risk_items JOIN risks ON risks.id = risk_id JOIN items ON items.id = item_id
         WHERE item_id = ? AND risks.project_id = items.project_id ORDER BY score DESC",
        [item_id],
    )?)
}
