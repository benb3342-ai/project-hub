//! Saved views: a set of filters kept under a name, for one person or the whole project.
//! The web interface does the filtering, because it already holds every work item in the project.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::required_text;
use crate::auth::{Role, User, require_role};
use crate::error::{Result, forbidden, internal, invalid, not_found};
use crate::{App, db};

/// Work items must contain the text and pass every rule.
#[derive(Deserialize, Serialize)]
pub struct Filters {
    text: String,
    rules: Vec<Rule>,
}

#[derive(Deserialize, Serialize)]
struct Rule {
    field: Field,
    /// True to leave out what matches, rather than keep it.
    is_not: bool,
    /// Matching any one of these is enough. Most are ids; `web/src/filter-rules.ts` lists the others, such as "me".
    values: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Field {
    State,
    Type,
    Assignee,
    Priority,
    Label,
    Sprint,
    Team,
    Parent,
    Skill,
    StartDate,
    DueDate,
    CreatedAt,
    UpdatedAt,
}

impl Filters {
    fn to_json(&self) -> Result<String> {
        let json = serde_json::to_string(self).map_err(internal)?;
        if json.len() > 20_000 {
            return Err(invalid("That's too many filters for one view."));
        }
        Ok(json)
    }
}

/// The person's own views, and the ones shared with everyone in the project.
pub fn views_for(db: &Connection, user: &User, project_id: i64) -> Result<Vec<Value>> {
    let mut views = db::rows(
        db,
        "SELECT views.id, views.name, filters, is_shared, user_id, users.name AS user_name
         FROM views JOIN users ON users.id = user_id
         WHERE project_id = ? AND (is_shared OR user_id = ?)
         ORDER BY views.name COLLATE NOCASE, views.id",
        [project_id, user.id],
    )?;
    for view in &mut views {
        view["filters"] = serde_json::from_str(view["filters"].as_str().unwrap_or_default()).map_err(internal)?;
    }
    Ok(views)
}

#[derive(Deserialize)]
pub struct NewView {
    name: String,
    filters: Filters,
    #[serde(default)]
    is_shared: bool,
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewView>,
) -> Result<Json<Value>> {
    let name = required_text(&new.name, "The view's name", 100)?;
    let db = app.db();
    require_role(&db, &user, project_id, needed_role(new.is_shared))?;
    db.execute(
        "INSERT INTO views (project_id, user_id, name, filters, is_shared) VALUES (?, ?, ?, ?, ?)",
        params![project_id, user.id, name, new.filters.to_json()?, new.is_shared],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

#[derive(Deserialize)]
pub struct ViewChanges {
    name: Option<String>,
    filters: Option<Filters>,
    is_shared: Option<bool>,
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<ViewChanges>,
) -> Result<Json<Value>> {
    let name = changes.name.map(|name| required_text(&name, "The view's name", 100)).transpose()?;
    let filters = changes.filters.map(|filters| filters.to_json()).transpose()?;
    let db = app.db();
    let project_id = require_change(&db, &user, id)?;
    if let Some(is_shared) = changes.is_shared {
        require_role(&db, &user, project_id, needed_role(is_shared))?;
    }
    db.execute(
        "UPDATE views SET name = coalesce(?, name), filters = coalesce(?, filters),
                is_shared = coalesce(?, is_shared) WHERE id = ?",
        params![name, filters, changes.is_shared, id],
    )?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    require_change(&db, &user, id)?;
    db.execute("DELETE FROM views WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}

/// Viewers can keep views for themselves, but what everyone sees is for members to decide.
fn needed_role(is_shared: bool) -> Role {
    if is_shared { Role::Member } else { Role::Viewer }
}

/// Checks the person may change a view, and returns its project.
fn require_change(db: &Connection, user: &User, id: i64) -> Result<i64> {
    let missing = || not_found("That view");
    let view =
        db::row(db, "SELECT project_id, user_id, is_shared FROM views WHERE id = ?", [id])?.ok_or_else(missing)?;
    let project_id = view["project_id"].as_i64().unwrap_or_default();
    let is_shared = view["is_shared"] == true;
    let is_owner = view["user_id"] == user.id;
    if !is_owner && !is_shared {
        return Err(missing());
    }
    let role = require_role(db, user, project_id, needed_role(is_shared))?;
    if !is_owner && role < Role::Admin {
        return Err(forbidden("Only the person who made a shared view, or a project admin, can change it."));
    }
    Ok(project_id)
}
