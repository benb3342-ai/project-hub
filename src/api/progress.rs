//! How far along the work is for something that spans projects, such as a goal.

use std::collections::HashMap;

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::auth::User;
use crate::db;
use crate::error::{Result, forbidden, not_found};

/// Adds up the work linked to each thing. `links` is a query for `owner` and `item_id`. What is inside linked work
/// counts and the parents don't, so nothing counts twice. Cancelled work is left out. The sums include work that the
/// person asking can't see, so that everyone is told the same.
pub fn of_linked(db: &Connection, links: &str) -> Result<HashMap<i64, Value>> {
    let sql = format!(
        "WITH RECURSIVE work(owner, id) AS (
             SELECT owner, items.id FROM ({links}) JOIN live_items AS items ON items.id = item_id
             JOIN projects ON projects.id = project_id AND projects.deleted_at IS NULL
             UNION
             SELECT owner, children.id FROM live_items AS children JOIN work ON parent_id = work.id)
         SELECT owner, count(*) AS total, sum(category = 'done') AS done, min(coalesce(start_date, due_date)) AS start_date,
                max(coalesce(due_date, start_date)) AS due_date
         FROM work JOIN items ON items.id = work.id JOIN states ON states.id = state_id
         WHERE category <> 'cancelled' AND NOT EXISTS (
             SELECT 1 FROM live_items AS children JOIN states ON states.id = children.state_id
             WHERE children.parent_id = work.id AND category <> 'cancelled')
         GROUP BY owner"
    );
    let found = db::viewing_as(db, db::ITSELF, || db::rows(db, &sql, []))?;
    Ok(found.into_iter().filter_map(|row| Some((row["owner"].as_i64()?, row))).collect())
}

/// What to say about something that has no work linked.
pub fn none() -> Value {
    json!({ "total": 0, "done": 0, "start_date": null, "due_date": null })
}

/// Whether someone can change work in at least one project. Viewers only look.
pub fn can_work_somewhere(db: &Connection, user: &User) -> Result<bool> {
    let sql = "SELECT 1 FROM memberships WHERE user_id = ? AND role <> 'viewer'";
    Ok(user.is_admin || db::exists(db, sql, [user.id])?)
}

/// Checks that someone can change a goal or an initiative: its owner, whoever added it, or an administrator.
/// `table` is always one of our own table names.
pub fn require_keeper(db: &Connection, user: &User, table: &str, id: i64, what: &str) -> Result<()> {
    let sql = format!("SELECT owner_id = ?2 OR created_by = ?2 FROM {table} WHERE id = ?1");
    match db::value::<bool>(db, &sql, [id, user.id])? {
        None => Err(not_found(&format!("That {what}"))),
        Some(is_theirs) if is_theirs || user.is_admin => Ok(()),
        Some(_) => {
            Err(forbidden(format!("Only the {what}'s owner, whoever added it, or an administrator can change it.")))
        }
    }
}
