//! Copying a work item, with or without the work inside it.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::Value;

use super::attachments;
use super::items::{self, family, full_item, key_and_title, project_of_item, record};
use super::{required_text, sprints};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, invalid};
use crate::notifications::{self, Subject};
use crate::{App, db};

/// Keeps one request from holding up everyone else for long.
const MOST_AT_ONCE: usize = 500;

#[derive(Deserialize)]
pub struct Copy {
    /// What to call the copy. Work inside it keeps its titles.
    title: String,
    #[serde(default)]
    with_children: bool,
}

/// Makes the copy and returns it. It starts again: in the first column, with nothing ticked, and without
/// the comments, recorded time and history of the original.
pub async fn copy(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(request): Json<Copy>,
) -> Result<Json<Value>> {
    let title = required_text(&request.title, "The title", 300)?;
    let mut new_files = Vec::new();
    let mut save = || -> Result<Value> {
        let mut db = app.db();
        let tx = db.transaction()?;
        let project_id = project_of_item(&tx, id)?;
        require_role(&tx, &user, project_id, Role::Member)?;
        let originals = if request.with_children { family(&tx, id)? } else { vec![id] };
        if originals.len() > MOST_AT_ONCE {
            return Err(invalid(format!("Copy at most {MOST_AT_ONCE} work items at once.")));
        }

        // Which copy belongs to which original. Parents come first, so a parent's copy is there before it's needed.
        let mut copies: HashMap<i64, i64> = HashMap::new();
        for &original in &originals {
            let parent: Option<i64> = db::value(
                &tx,
                "SELECT parent_id FROM items WHERE id = ? AND parent_id IN (SELECT id FROM live_items)",
                [original],
            )?;
            let parent = parent.map(|parent| *copies.get(&parent).unwrap_or(&parent));
            copies.insert(original, copy_item(&tx, &user, project_id, original, parent)?);
        }
        let copied = copies[&id];
        tx.execute("UPDATE items SET title = ? WHERE id = ?", params![title, copied])?;
        copy_links(&tx, &copies)?;

        let mut pictures = Vec::new();
        for (&original, &copy) in &copies {
            pictures.extend(attachments::copy_all(&app, &tx, &user, original, copy, &mut new_files)?);
        }
        for &copy in copies.values() {
            show_own_pictures(&tx, copy, &pictures)?;
        }
        sprints::snapshot_active(&tx, project_id)?;
        let item = full_item(&tx, &user, copied)?;
        tx.commit()?;
        Ok(item)
    };
    let result = save();
    if result.is_err() {
        attachments::remove_files(&app, &new_files);
    }
    result.map(Json)
}

/// Copies one work item, except for its links and files, and returns the new one's id.
fn copy_item(db: &Connection, user: &User, project_id: i64, original: i64, parent: Option<i64>) -> Result<i64> {
    // A finished sprint can't take more work, and someone who has left can't be given any.
    db.prepare_cached(&format!(
        "INSERT INTO items (project_id, number, type, work_type_id, title, description, priority, points, hours,
                            start_date, due_date, rank, state_id, team_id, sprint_id, parent_id, assignee_id, skill_id,
                            milestone_id, release_id, module_id, interval_id, business_value, time_criticality,
                            risk_reduction, job_size, is_private, created_by, created_at, updated_at, state_since)
         SELECT project_id, ?2, type, work_type_id, title, description, priority, points, hours,
                start_date, due_date, (SELECT max(rank) + 1 FROM items WHERE project_id = ?6), ?3, team_id,
                (SELECT id FROM sprints WHERE id = sprint_id AND status <> 'completed'), ?4,
                (SELECT user_id FROM memberships JOIN users ON users.id = user_id
                 WHERE user_id = assignee_id AND memberships.project_id = ?6 AND role <> 'viewer' AND is_active),
                skill_id, milestone_id, release_id, module_id, interval_id, business_value, time_criticality,
                risk_reduction, job_size, is_private, ?5, {now}, {now}, {now}
         FROM items WHERE id = ?1",
        now = db::NOW
    ))?
    .execute(params![
        original,
        items::take_number(db, project_id)?,
        items::first_state(db, project_id)?,
        parent,
        user.id,
        project_id
    ])?;
    let copy = db.last_insert_rowid();
    for sql in [
        "INSERT INTO item_labels (item_id, label_id) SELECT ?2, label_id FROM item_labels WHERE item_id = ?1",
        "INSERT INTO item_helpers (item_id, user_id) SELECT ?2, item_helpers.user_id FROM item_helpers
         JOIN items ON items.id = ?2 JOIN memberships USING (project_id, user_id)
         WHERE item_id = ?1 AND role <> 'viewer'",
        "INSERT INTO item_readers (item_id, user_id) SELECT ?2, user_id FROM item_readers WHERE item_id = ?1",
        "INSERT INTO field_values (item_id, field_id, value)
         SELECT ?2, field_id, value FROM field_values WHERE item_id = ?1",
        "INSERT INTO checklist_lines (item_id, list, text, position)
         SELECT ?2, list, text, position FROM checklist_lines WHERE item_id = ?1",
    ] {
        db.prepare_cached(sql)?.execute([original, copy])?;
    }
    record(db, copy, user.id, "created", None, key_and_title(db, original)?.as_deref())?;
    notifications::follow_if_new(db, Subject::Item(copy), user.id)?;
    if let Some(assignee) =
        db::value::<Option<i64>>(db, "SELECT assignee_id FROM items WHERE id = ?", [copy])?.flatten()
    {
        notifications::assigned(db, copy, user.id, assignee)?;
    }
    let helpers: Vec<i64> = db
        .prepare_cached("SELECT user_id FROM item_helpers WHERE item_id = ?")?
        .query_map([copy], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for helper in helpers {
        notifications::assigned(db, copy, user.id, helper)?;
    }
    Ok(copy)
}

/// Links the copies to each other the way their originals are. Links to any other work stay with the originals.
fn copy_links(db: &Connection, copies: &HashMap<i64, i64>) -> Result<()> {
    for (&original, &copy) in copies {
        let waits_for: Vec<(i64, String, i64)> = db
            .prepare_cached("SELECT waits_for_id, kind, gap FROM dependencies WHERE item_id = ?")?
            .query_map([original], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (other, kind, gap) in waits_for {
            let Some(other) = copies.get(&other) else { continue };
            db.execute(
                "INSERT INTO dependencies (item_id, waits_for_id, kind, gap) VALUES (?, ?, ?, ?)",
                params![copy, other, kind, gap],
            )?;
        }
        let links: Vec<(String, i64)> = db
            .prepare_cached("SELECT kind, other_id FROM links WHERE item_id = ?")?
            .query_map([original], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (kind, other) in links {
            if let Some(&other) = copies.get(&other) {
                let (from, kind, to) = super::links::stored(copy, &kind, other)?;
                db.execute("INSERT INTO links (item_id, kind, other_id) VALUES (?, ?, ?)", params![from, kind, to])?;
            }
        }
    }
    Ok(())
}

/// Points the pictures in a copy's description at its own files, so they stay if the original is deleted.
fn show_own_pictures(db: &Connection, copy: i64, pictures: &[(i64, i64)]) -> Result<()> {
    let address = |id: i64| format!("/api/attachments/{id}/picture");
    let before: String = db::value(db, "SELECT description FROM items WHERE id = ?", [copy])?.unwrap_or_default();
    // New ids are always higher than old ones, so no picture can be replaced twice.
    let after = pictures.iter().fold(before.clone(), |text, &(old, new)| text.replace(&address(old), &address(new)));
    if after != before {
        db.execute("UPDATE items SET description = ? WHERE id = ?", params![after, copy])?;
    }
    Ok(())
}
