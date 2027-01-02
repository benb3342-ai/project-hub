//! The home screen: the person's own work, and what changed recently.

use axum::Json;
use axum::extract::State;
use serde_json::{Value, json};

use super::types::LOOK;
use crate::auth::User;
use crate::error::Result;
use crate::mail;
use crate::{App, db, nightly};

pub async fn home(State(app): State<App>, user: User) -> Result<Json<Value>> {
    let db = app.read();
    let assigned = db::rows(
        &db,
        &format!(
            "SELECT projects.key || '-' || number AS key, title, type, {LOOK}, priority, due_date,
                projects.name AS project_name, states.name AS state_name, states.category,
                assignee_id IS NOT ?1 AS is_helping
         FROM live_items AS items
         JOIN projects ON projects.id = items.project_id
         JOIN states ON states.id = state_id
         WHERE (assignee_id = ?1 OR items.id IN (SELECT item_id FROM item_helpers WHERE user_id = ?1)) AND archived_at IS NULL AND category NOT IN ('done', 'cancelled')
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
    // Work that people have asked for, in projects where this person can accept it.
    let requests = db::rows(
        &db,
        "SELECT projects.key, projects.name, count(*) AS waiting
         FROM requests JOIN projects ON projects.id = project_id JOIN memberships USING (project_id)
         WHERE status = 'waiting' AND archived_at IS NULL AND projects.deleted_at IS NULL AND memberships.user_id = ? AND role <> 'viewer'
         GROUP BY projects.id ORDER BY projects.name COLLATE NOCASE",
        [user.id],
    )?;
    // Administrators need to know if backups have stopped working.
    let backup_problem = if user.is_admin { Some(nightly::settings(&db)?.problem) } else { None };
    let backup_problem = backup_problem.filter(|problem| !problem.is_empty());
    let mail_problem = if user.is_admin { mail::problem(&db)? } else { None };
    Ok(Json(
        json!({ "assigned": assigned, "activity": activity, "requests": requests, "backup_problem": backup_problem, "mail_problem": mail_problem }),
    ))
}
