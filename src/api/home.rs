//! The home screen: the person's own work, and what changed recently.

use axum::Json;
use axum::extract::State;
use serde_json::{Value, json};

use super::types::LOOK;
use crate::auth::User;
use crate::error::Result;
use crate::{App, db, nightly};

pub async fn home(State(app): State<App>, user: User) -> Result<Json<Value>> {
    let db = app.read();
    let assigned = db::rows(
        &db,
        &format!(
            "SELECT projects.key || '-' || number AS key, title, type, {LOOK}, priority, due_date,
                projects.name AS project_name, states.name AS state_name, states.category
         FROM live_items AS items
         JOIN projects ON projects.id = items.project_id
         JOIN states ON states.id = state_id
         WHERE assignee_id = ?1 AND category NOT IN ('done', 'cancelled')
           AND (?2 OR items.project_id IN (SELECT project_id FROM memberships WHERE user_id = ?1))
         ORDER BY due_date IS NULL, due_date, items.updated_at DESC
         LIMIT 100"
        ),
        (user.id, user.is_admin),
    )?;
    let activity = db::rows(
        &db,
        "SELECT activity.id, coalesce(made_by, users.name) AS user_name, field, old_value, new_value, activity.created_at,
                projects.key || '-' || number AS key, title
         FROM activity
         JOIN live_items AS items ON items.id = item_id
         JOIN projects ON projects.id = items.project_id
         JOIN users ON users.id = activity.user_id
         WHERE ?2 OR items.project_id IN (SELECT project_id FROM memberships WHERE user_id = ?1)
         ORDER BY activity.id DESC
         LIMIT 30",
        (user.id, user.is_admin),
    )?;
    // Administrators need to know if backups have stopped working.
    let backup_problem = if user.is_admin { Some(nightly::settings(&db)?.problem) } else { None };
    let backup_problem = backup_problem.filter(|problem| !problem.is_empty());
    Ok(Json(json!({ "assigned": assigned, "activity": activity, "backup_problem": backup_problem })))
}
