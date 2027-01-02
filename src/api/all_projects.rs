//! Every project's plan together, with what one project waits for in another.

use std::collections::HashSet;

use axum::Json;
use axum::extract::State;
use serde_json::{Value, json};

use super::dependencies;
use super::timeline::{load_plan, milestones, working_days};
use super::types::types_of;
use crate::auth::User;
use crate::error::Result;
use crate::{App, db};

/// The dated work in every project that the person can open, and the epics and features that hold it.
pub async fn timeline(State(app): State<App>, user: User) -> Result<Json<Value>> {
    let db = app.read();
    let mut projects = db::rows(
        &db,
        "SELECT id, key, name FROM projects WHERE archived_at IS NULL AND deleted_at IS NULL
           AND (?1 OR id IN (SELECT project_id FROM memberships WHERE user_id = ?2)) ORDER BY name COLLATE NOCASE",
        (user.is_admin, user.id),
    )?;
    let mut waits = Vec::new();
    let mut shown = HashSet::new();
    for project in &mut projects {
        let id = project["id"].as_i64().unwrap_or_default();
        let items = db::rows(
            &db,
            "SELECT items.id, projects.key || '-' || items.number AS key, title, type, work_type_id, start_date, due_date,
                    (SELECT id FROM live_items AS parents WHERE parents.id = items.parent_id) AS parent_id,
                    category IN ('done', 'cancelled') AS is_finished
             FROM live_items AS items JOIN projects ON projects.id = items.project_id JOIN states ON states.id = state_id
             WHERE items.project_id = ? AND (start_date IS NOT NULL OR due_date IS NOT NULL OR type IN ('epic', 'feature'))
             ORDER BY rank, items.id",
            [id],
        )?;
        shown.extend(items.iter().filter_map(|item| item["id"].as_i64()));
        project["items"] = json!(items);
        project["types"] = json!(types_of(&db, id)?);
        project["milestones"] = json!(milestones(&db, id)?);
        waits.extend(dependencies::list(
            &working_days(&db, id)?,
            &load_plan(&db, id, None)?,
            &dependencies::load(&db, id)?,
        ));
    }
    // Leave out anything that waits for work in a project this person can't open.
    let is_shown = |id: &Value| id.as_i64().is_some_and(|id| shown.contains(&id));
    waits.retain(|wait| is_shown(&wait["item_id"]) && is_shown(&wait["waits_for_id"]));
    Ok(Json(json!({ "projects": projects, "dependencies": waits })))
}
