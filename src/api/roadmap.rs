//! The roadmap: initiatives, which are larger than epics and can span projects, and the epics that make them up.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

use super::items::project_of_item;
use super::types::LOOK;
use super::{check_date_order, optional_date, progress, required_text};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, forbidden, invalid, not_found};
use crate::{App, db};

const LONGEST_DESCRIPTION: usize = 5000;

fn done() -> Result<Json<Value>> {
    Ok(Json(json!({ "ok": true })))
}

/// Every initiative, and the epics in the projects that the person can open. Everyone with an account can see
/// the initiatives, and how much of their work is done.
pub async fn get(State(app): State<App>, user: User) -> Result<Json<Value>> {
    let db = app.read();
    let mut initiatives = db::rows(
        &db,
        "SELECT initiatives.id, initiatives.name, description, owner_id, users.name AS owner_name, start_date, end_date,
                ?1 OR owner_id = ?2 OR created_by = ?2 AS is_mine
         FROM initiatives JOIN users ON users.id = owner_id
         ORDER BY start_date IS NULL, start_date, initiatives.name COLLATE NOCASE",
        params![user.is_admin, user.id],
    )?;
    let mut epics = db::rows(
        &db,
        &format!(
            "SELECT items.id, projects.key || '-' || number AS key, title, type, {LOOK}, start_date, due_date, category,
                    projects.id AS project_id, projects.name AS project_name,
                    (SELECT initiative_id FROM initiative_epics WHERE item_id = items.id) AS initiative_id
             FROM live_items AS items JOIN projects ON projects.id = items.project_id JOIN states ON states.id = state_id
             WHERE type = 'epic' AND category <> 'cancelled' AND projects.archived_at IS NULL AND projects.deleted_at IS NULL
               AND (?1 OR items.project_id IN (SELECT project_id FROM memberships WHERE user_id = ?2))
             ORDER BY projects.name COLLATE NOCASE, rank, items.id"
        ),
        params![user.is_admin, user.id],
    )?;
    let fill = |list: &mut Vec<Value>, links: &str| -> Result<()> {
        let mut work = progress::of_linked(&db, links)?;
        for one in list {
            one["work"] = one["id"].as_i64().and_then(|id| work.remove(&id)).unwrap_or_else(progress::none);
        }
        Ok(())
    };
    fill(&mut initiatives, "SELECT initiative_id AS owner, item_id FROM initiative_epics")?;
    fill(&mut epics, "SELECT id AS owner, id AS item_id FROM items WHERE type = 'epic'")?;
    Ok(Json(json!({
        "initiatives": initiatives,
        "epics": epics,
        "can_add": progress::can_work_somewhere(&db, &user)?,
    })))
}

#[derive(Deserialize)]
pub struct Initiative {
    name: String,
    #[serde(default)]
    description: String,
    /// Leave out for whoever is asking.
    owner_id: Option<i64>,
    /// Leave either date out to take it from the work.
    #[serde(default)]
    start_date: Value,
    #[serde(default)]
    end_date: Value,
}

fn save(db: &rusqlite::Connection, user: &User, id: i64, initiative: &Initiative) -> Result<()> {
    let name = required_text(&initiative.name, "The initiative's name", 200)?;
    if initiative.description.chars().count() > LONGEST_DESCRIPTION {
        return Err(invalid(format!("The description can be at most {LONGEST_DESCRIPTION} characters.")));
    }
    let owner = initiative.owner_id.unwrap_or(user.id);
    if !db::exists(db, "SELECT 1 FROM users WHERE id = ?", [owner])? {
        return Err(invalid("Choose someone with an account to own the initiative."));
    }
    let (start, end) = (optional_date(&initiative.start_date)?, optional_date(&initiative.end_date)?);
    check_date_order(start.as_deref(), end.as_deref())?;
    db.execute(
        "UPDATE initiatives SET name = ?, description = ?, owner_id = ?, start_date = ?, end_date = ? WHERE id = ?",
        params![name, initiative.description.trim(), owner, start, end, id],
    )?;
    Ok(())
}

pub async fn create(State(app): State<App>, user: User, Json(new): Json<Initiative>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    if !progress::can_work_somewhere(&tx, &user)? {
        return Err(forbidden("You need to be able to change work in a project to add an initiative."));
    }
    tx.execute(
        &format!("INSERT INTO initiatives (name, owner_id, created_by, created_at) VALUES ('', ?1, ?1, {})", db::NOW),
        [user.id],
    )?;
    let id = tx.last_insert_rowid();
    save(&tx, &user, id, &new)?;
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(initiative): Json<Initiative>,
) -> Result<Json<Value>> {
    let db = app.db();
    progress::require_keeper(&db, &user, "initiatives", id, "initiative")?;
    save(&db, &user, id, &initiative)?;
    done()
}

/// Its epics stay, without an initiative.
pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    progress::require_keeper(&db, &user, "initiatives", id, "initiative")?;
    db.execute("DELETE FROM initiatives WHERE id = ?", [id])?;
    done()
}

#[derive(Deserialize)]
pub struct Place {
    /// Null takes the epic out of its initiative.
    initiative_id: Option<i64>,
}

/// Puts an epic in an initiative. Anyone who can change the epic can do this.
pub async fn place(
    State(app): State<App>,
    user: User,
    Path(item): Path<i64>,
    Json(place): Json<Place>,
) -> Result<Json<Value>> {
    let db = app.db();
    require_role(&db, &user, project_of_item(&db, item)?, Role::Member)?;
    let Some(initiative) = place.initiative_id else {
        db.execute("DELETE FROM initiative_epics WHERE item_id = ?", [item])?;
        return done();
    };
    if !db::exists(&db, "SELECT 1 FROM items WHERE id = ? AND type = 'epic'", [item])? {
        return Err(invalid("Only epics can be in an initiative."));
    }
    if !db::exists(&db, "SELECT 1 FROM initiatives WHERE id = ?", [initiative])? {
        return Err(not_found("That initiative"));
    }
    db.execute("INSERT OR REPLACE INTO initiative_epics (item_id, initiative_id) VALUES (?, ?)", [item, initiative])?;
    done()
}
