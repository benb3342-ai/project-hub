//! Projects and their settings: members, board columns, labels and teams.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, State};
use chrono::Utc;
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::types::{COLOURS, check_word};
use super::{moves, optional_date, overview, project_templates, requests, required_text, rules};
use crate::audit::{self, Kind};
use crate::auth::{Role, User, require_role};
use crate::calendar::{WorkingDays, parse_date};
use crate::error::{Result, conflict, internal, invalid, not_found};
use crate::{App, db};

/// The columns a new project starts with.
const FIRST_STATES: [(&str, &str); 5] = [
    ("Backlog", "backlog"),
    ("To do", "todo"),
    ("In progress", "in_progress"),
    ("Done", "done"),
    ("Cancelled", "cancelled"),
];
const CATEGORIES: [&str; 5] = ["backlog", "todo", "in_progress", "done", "cancelled"];
/// Why a card can have a colour.
const CONCERNS: [&str; 3] = ["blocked", "overdue", "urgent"];
/// How long a column's definition of done can be, in characters.
const LONGEST_DEFINITION: usize = 2000;
/// The highest limit a column can have.
const MOST_WIP: i64 = 999;

#[derive(Deserialize)]
pub struct NewProject {
    name: String,
    key: String,
    #[serde(default)]
    description: String,
    /// What to start with, from `project_templates::list`. Leave out for the usual columns and nothing else.
    template: Option<String>,
    /// The day to count a template's dates from. Leave out for today.
    #[serde(default)]
    starts_on: Value,
}

#[derive(Deserialize)]
pub struct ProjectChanges {
    name: Option<String>,
    description: Option<String>,
    /// Hours for each day of the week, Monday first.
    working_hours: Option<[f64; 7]>,
    is_safe_on: Option<bool>,
    /// Colours to change, by the reason for them. Null leaves those cards plain.
    #[serde(default)]
    card_colours: BTreeMap<String, Option<String>>,
}

#[derive(Deserialize)]
pub struct Membership {
    role: String,
}

#[derive(Deserialize)]
pub struct NewState {
    name: String,
    category: String,
}

#[derive(Deserialize)]
pub struct StateChanges {
    name: Option<String>,
    category: Option<String>,
    /// Where the column should sit, counting from 0.
    position: Option<usize>,
    /// How much work the column should hold, or 0 for no limit.
    wip_limit: Option<i64>,
    /// What must be true before work leaves the column, one thing on each line.
    definition_of_done: Option<String>,
    #[serde(flatten)]
    limits: moves::Limits,
}

#[derive(Deserialize)]
pub struct LabelFields {
    name: String,
    colour: String,
}

#[derive(Deserialize)]
pub struct NewTeam {
    name: String,
}

#[derive(Deserialize)]
pub struct TeamChanges {
    name: Option<String>,
    member_ids: Option<Vec<i64>>,
}

fn done() -> Result<Json<Value>> {
    Ok(Json(json!({ "ok": true })))
}

/// Finds which project a state, label or team belongs to.
/// `table` is always one of our own table names, never something a person typed.
fn project_of(db: &Connection, table: &str, id: i64, what: &str) -> Result<i64> {
    db::value(db, &format!("SELECT project_id FROM {table} WHERE id = ?"), [id])?.ok_or_else(|| not_found(what))
}

fn ids(db: &Connection, sql: &str, owner: Option<i64>) -> Result<Vec<i64>> {
    Ok(db.prepare_cached(sql)?.query_map([owner], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
}

pub async fn list(State(app): State<App>, user: User) -> Result<Json<Vec<Value>>> {
    Ok(Json(db::rows(
        &app.read(),
        "SELECT id, name, key, description, archived_at IS NOT NULL AS is_archived,
                iif(?2, 'admin', (SELECT role FROM memberships WHERE project_id = projects.id AND user_id = ?1)) AS role
         FROM projects
         WHERE deleted_at IS NULL AND (?2 OR id IN (SELECT project_id FROM memberships WHERE user_id = ?1))
         ORDER BY name COLLATE NOCASE",
        (user.id, user.is_admin),
    )?))
}

pub async fn create(State(app): State<App>, user: User, Json(new): Json<NewProject>) -> Result<Json<Value>> {
    let name = required_text(&new.name, "The project name", 100)?;
    let key = new.key.trim().to_uppercase();
    let starts_with_letter = key.starts_with(|c: char| c.is_ascii_uppercase());
    if !(2..=10).contains(&key.len()) || !starts_with_letter || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(invalid("The key must be 2 to 10 letters or numbers, starting with a letter."));
    }
    let mut db = app.db();
    let tx = db.transaction()?;
    if db::exists(&tx, "SELECT 1 FROM projects WHERE key = ?", [&key])? {
        return Err(conflict("Another project already uses that key. It may have been deleted in the last 30 days."));
    }
    tx.execute(
        &format!("INSERT INTO projects (name, key, description, created_at) VALUES (?, ?, ?, {})", db::NOW),
        params![name, key, new.description.trim()],
    )?;
    let id = tx.last_insert_rowid();
    tx.execute("INSERT INTO memberships (project_id, user_id, role) VALUES (?, ?, 'admin')", [id, user.id])?;
    tx.execute("INSERT INTO teams (project_id, name) VALUES (?, 'Main team')", [id])?;
    tx.execute("INSERT INTO team_members (team_id, user_id) VALUES (?, ?)", [tx.last_insert_rowid(), user.id])?;
    super::panels::add_first(&tx, id)?;
    if let Some(template) = &new.template {
        let starts_on = optional_date(&new.starts_on)?.as_deref().and_then(parse_date);
        let contents = project_templates::find(&tx, template)?;
        project_templates::fill(&tx, &user, id, &contents, starts_on.unwrap_or_else(|| Utc::now().date_naive()))?;
    } else {
        for (position, (name, category)) in FIRST_STATES.iter().enumerate() {
            tx.execute(
                "INSERT INTO states (project_id, name, category, position) VALUES (?, ?, ?, ?)",
                params![id, name, category, position as i64],
            )?;
        }
    }
    audit::note(&tx, user.id, Kind::Project, format!("created the project {name} ({key})"))?;
    tx.commit()?;
    Ok(Json(json!({ "id": id, "key": key })))
}

/// Everything the screens need to know about a project, apart from its work items.
pub async fn get_by_key(State(app): State<App>, user: User, Path(key): Path<String>) -> Result<Json<Value>> {
    let db = app.read();
    let mut project = db::row(
        &db,
        "SELECT id, name, key, description, working_hours, is_safe_on, card_colours, archived_at IS NOT NULL AS is_archived
         FROM projects WHERE key = ?",
        [key.to_uppercase()],
    )?
    .ok_or_else(|| not_found("That project"))?;
    let id = project["id"].as_i64().unwrap_or_default();
    let role = require_role(&db, &user, id, Role::Viewer)?;

    let mut teams = db::rows(
        &db,
        "SELECT id, name, weeks AS sprint_weeks FROM teams LEFT JOIN sprint_routines ON team_id = id
         WHERE project_id = ? ORDER BY id",
        [id],
    )?;
    for team in &mut teams {
        let members = "SELECT user_id FROM team_members WHERE team_id = ?";
        team["member_ids"] = json!(ids(&db, members, team["id"].as_i64())?);
    }
    let hours = project["working_hours"].as_str().unwrap_or_default();
    project["working_hours"] = serde_json::from_str(hours).map_err(internal)?;
    let colours = project["card_colours"].as_str().unwrap_or_default();
    project["card_colours"] = serde_json::from_str(colours).map_err(internal)?;
    project["role"] = json!(role.name());
    project["teams"] = json!(teams);
    let mut members = db::rows(
        &db,
        "SELECT users.id, name, role, is_active FROM memberships JOIN users ON users.id = user_id
         WHERE project_id = ? ORDER BY name COLLATE NOCASE",
        [id],
    )?;
    for member in &mut members {
        let skills = "SELECT skill_id FROM user_skills WHERE user_id = ?";
        member["skill_ids"] = json!(ids(&db, skills, member["id"].as_i64())?);
    }
    project["members"] = json!(members);
    let mut states = db::rows(
        &db,
        "SELECT id, name, category, wip_limit, definition_of_done, comes_from, movers, needs
         FROM states WHERE project_id = ? ORDER BY position",
        [id],
    )?;
    for state in &mut states {
        moves::unpack(state)?;
    }
    project["states"] = json!(states);
    project["labels"] = json!(db::rows(
        &db,
        "SELECT id, name, colour FROM labels WHERE project_id = ? ORDER BY name COLLATE NOCASE",
        [id],
    )?);
    project["sprints"] = json!(db::rows(
        &db,
        "SELECT id, team_id, name, goal, start_date, end_date, status, interval_id, iteration, capacity
         FROM sprints WHERE project_id = ? ORDER BY id",
        [id],
    )?);
    project["milestones"] = json!(super::timeline::milestones(&db, id)?);
    project["releases"] = json!(super::releases::releases_of(&db, id)?);
    project["modules"] = json!(super::releases::modules_of(&db, id)?);
    project["holidays"] = json!(super::holidays::all(&db)?);
    project["intervals"] = json!(super::safe::intervals_of(&db, id)?);
    project["types"] = json!(super::types::types_of(&db, id)?);
    project["fields"] = json!(super::fields::fields_of(&db, id)?);
    project["templates"] = json!(super::templates::templates_of(&db, id)?);
    project["panels"] = json!(super::panels::panels_of(&db, id)?);
    // Viewers can't see requests, which may say how to reach people.
    let waiting = if role >= Role::Member { requests::count_waiting(&db, id)? } else { 0 };
    project["requests_waiting"] = json!(waiting);
    let has_form = "SELECT 1 FROM request_forms WHERE project_id = ?1 AND is_open UNION SELECT 1 FROM requests WHERE project_id = ?1";
    project["has_requests"] = json!(role >= Role::Member && db::exists(&db, has_form, [id])?);
    project["links"] = json!(overview::links_of(&db, id)?);
    project["views"] = json!(super::views::views_for(&db, &user, id)?);
    Ok(Json(project))
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<ProjectChanges>,
) -> Result<Json<Value>> {
    let db = app.db();
    require_role(&db, &user, id, Role::Admin)?;
    let name = changes.name.map(|name| required_text(&name, "The project name", 100)).transpose()?;
    if let Some(hours) = changes.working_hours {
        WorkingDays::new(hours)?;
        db.execute("UPDATE projects SET working_hours = ? WHERE id = ?", params![json!(hours).to_string(), id])?;
    }
    for (concern, colour) in &changes.card_colours {
        check_word(concern, &CONCERNS, "a reason to colour cards")?;
        if let Some(colour) = colour {
            check_word(colour, &COLOURS, "a colour")?;
        }
    }
    for (concern, colour) in &changes.card_colours {
        db.execute(
            "UPDATE projects SET card_colours = json_set(card_colours, '$.' || ?, ?) WHERE id = ?",
            params![concern, colour, id],
        )?;
    }
    db.execute(
        "UPDATE projects SET name = coalesce(?, name), description = coalesce(?, description),
                is_safe_on = coalesce(?, is_safe_on) WHERE id = ?",
        params![name, changes.description, changes.is_safe_on, id],
    )?;
    done()
}

// Members

/// Adds someone to the project, or changes their role if they are already in it.
pub async fn set_member(
    State(app): State<App>,
    user: User,
    Path((project_id, user_id)): Path<(i64, i64)>,
    Json(membership): Json<Membership>,
) -> Result<Json<Value>> {
    let role = Role::parse(&membership.role)?;
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Admin)?;
    if !db::exists(&tx, "SELECT 1 FROM users WHERE id = ? AND is_active", [user_id])? {
        return Err(not_found("That person"));
    }
    let before = "SELECT role FROM memberships WHERE project_id = ? AND user_id = ?";
    let before: Option<String> = db::value(&tx, before, [project_id, user_id])?;
    let is_new = before.is_none();
    tx.execute(
        "INSERT INTO memberships (project_id, user_id, role) VALUES (?, ?, ?)
         ON CONFLICT DO UPDATE SET role = excluded.role",
        params![project_id, user_id, role.name()],
    )?;
    // While a project has a single team, everyone who joins is in it.
    let team_count: Option<i64> = db::value(&tx, "SELECT count(*) FROM teams WHERE project_id = ?", [project_id])?;
    if is_new && team_count == Some(1) {
        tx.execute(
            "INSERT OR IGNORE INTO team_members (team_id, user_id) SELECT id, ? FROM teams WHERE project_id = ?",
            [user_id, project_id],
        )?;
    }
    require_an_admin(&tx, project_id)?;
    if before.as_deref() != Some(role.name()) {
        let (person, project) = (audit::name_of(&tx, user_id)?, audit::project_name(&tx, project_id)?);
        let what = match before {
            None => format!("added {person} to {project} as {}", role.name()),
            Some(before) => format!("changed {person} from {before} to {} in {project}", role.name()),
        };
        audit::note(&tx, user.id, Kind::Access, what)?;
    }
    tx.commit()?;
    done()
}

pub async fn remove_member(
    State(app): State<App>,
    user: User,
    Path((project_id, user_id)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Admin)?;
    if tx.execute("DELETE FROM memberships WHERE project_id = ? AND user_id = ?", [project_id, user_id])? > 0 {
        let (person, project) = (audit::name_of(&tx, user_id)?, audit::project_name(&tx, project_id)?);
        audit::note(&tx, user.id, Kind::Access, format!("removed {person} from {project}"))?;
    }
    tx.execute(
        "DELETE FROM team_members WHERE user_id = ? AND team_id IN (SELECT id FROM teams WHERE project_id = ?)",
        [user_id, project_id],
    )?;
    // Give up their unfinished work, so it doesn't look as if someone has it in hand.
    tx.execute(
        "UPDATE items SET assignee_id = NULL WHERE assignee_id = ? AND project_id = ?
         AND state_id IN (SELECT id FROM states WHERE category NOT IN ('done', 'cancelled'))",
        [user_id, project_id],
    )?;
    tx.execute(
        "DELETE FROM item_helpers WHERE user_id = ? AND item_id IN
             (SELECT items.id FROM items JOIN states ON states.id = state_id
              WHERE items.project_id = ? AND category NOT IN ('done', 'cancelled'))",
        [user_id, project_id],
    )?;
    require_an_admin(&tx, project_id)?;
    tx.commit()?;
    done()
}

fn require_an_admin(db: &Connection, project_id: i64) -> Result<()> {
    if db::exists(db, "SELECT 1 FROM memberships WHERE project_id = ? AND role = 'admin'", [project_id])? {
        Ok(())
    } else {
        Err(invalid("A project needs at least one admin."))
    }
}

// Board columns

pub async fn create_state(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewState>,
) -> Result<Json<Value>> {
    let name = required_text(&new.name, "The column name", 50)?;
    check_category(&new.category)?;
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Admin)?;
    // Put it after the last column of the same or an earlier category.
    let mut order = state_ids(&tx, project_id)?;
    let place = CATEGORIES.iter().position(|c| *c == new.category).unwrap_or_default();
    let mut index = 0;
    for (position, id) in order.iter().enumerate() {
        let category: Option<String> = db::value(&tx, "SELECT category FROM states WHERE id = ?", [id])?;
        if CATEGORIES.iter().position(|c| Some(*c) == category.as_deref()) <= Some(place) {
            index = position + 1;
        }
    }
    tx.execute(
        "INSERT INTO states (project_id, name, category, position) VALUES (?, ?, ?, 0)",
        params![project_id, name, new.category],
    )?;
    let id = tx.last_insert_rowid();
    order.insert(index, id);
    save_order(&tx, &order)?;
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

pub async fn update_state(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<StateChanges>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = project_of(&tx, "states", id, "That column")?;
    require_role(&tx, &user, project_id, Role::Admin)?;
    if let Some(name) = changes.name {
        let name = required_text(&name, "The column name", 50)?;
        tx.execute("UPDATE states SET name = ? WHERE id = ?", params![name, id])?;
    }
    if let Some(category) = changes.category {
        check_category(&category)?;
        tx.execute("UPDATE states SET category = ? WHERE id = ?", params![category, id])?;
        require_usable_states(&tx, project_id)?;
        super::sprints::snapshot_active(&tx, project_id)?;
    }
    if let Some(limit) = changes.wip_limit {
        if !(0..=MOST_WIP).contains(&limit) {
            return Err(invalid(format!("The limit must be from 1 to {MOST_WIP}, or 0 for no limit.")));
        }
        tx.execute("UPDATE states SET wip_limit = nullif(?, 0) WHERE id = ?", [limit, id])?;
    }
    if let Some(definition) = changes.definition_of_done {
        let definition = definition.trim();
        if definition.chars().count() > LONGEST_DEFINITION {
            return Err(invalid(format!("Keep the definition of done under {LONGEST_DEFINITION} characters.")));
        }
        tx.execute("UPDATE states SET definition_of_done = ? WHERE id = ?", params![definition, id])?;
    }
    moves::set_limits(&tx, project_id, id, changes.limits)?;
    if let Some(position) = changes.position {
        let mut order = state_ids(&tx, project_id)?;
        order.retain(|other| *other != id);
        order.insert(position.min(order.len()), id);
        save_order(&tx, &order)?;
    }
    tx.commit()?;
    done()
}

pub async fn delete_state(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = project_of(&tx, "states", id, "That column")?;
    require_role(&tx, &user, project_id, Role::Admin)?;
    db::view_as(&tx, db::ITSELF)?;
    if db::exists(&tx, "SELECT 1 FROM live_items WHERE state_id = ?", [id])? {
        return Err(conflict("Move the work items out of this column first."));
    }
    if let Some(rule) = rules::using_column(&tx, project_id, id)? {
        return Err(conflict(format!("The rule “{rule}” uses this column. Change or delete the rule first.")));
    }
    moves::forget_column(&tx, project_id, id)?;
    // Work in the bin moves to the most similar column, in case it is restored.
    // The charts count work that was once in this column as being there too.
    for table in ["items", "stays"] {
        tx.execute(
            &format!(
                "UPDATE {table} SET state_id = coalesce(
                     (SELECT id FROM states WHERE project_id = ?2 AND id <> ?1
                      ORDER BY category = (SELECT category FROM states WHERE id = ?1) DESC, position LIMIT 1), state_id)
                 WHERE state_id = ?1"
            ),
            [id, project_id],
        )?;
    }
    tx.execute("DELETE FROM states WHERE id = ?", [id])?;
    require_usable_states(&tx, project_id)?;
    tx.commit()?;
    done()
}

fn check_category(category: &str) -> Result<()> {
    if CATEGORIES.contains(&category) { Ok(()) } else { Err(invalid("That isn't a column category.")) }
}

/// New work needs somewhere to start, and finished work needs somewhere to go.
fn require_usable_states(db: &Connection, project_id: i64) -> Result<()> {
    let open = "SELECT 1 FROM states WHERE project_id = ? AND category NOT IN ('done', 'cancelled')";
    let finished = "SELECT 1 FROM states WHERE project_id = ? AND category = 'done'";
    if db::exists(db, open, [project_id])? && db::exists(db, finished, [project_id])? {
        Ok(())
    } else {
        Err(invalid("A project needs at least one open column and one done column."))
    }
}

fn state_ids(db: &Connection, project_id: i64) -> Result<Vec<i64>> {
    let mut statement = db.prepare("SELECT id FROM states WHERE project_id = ? ORDER BY position")?;
    Ok(statement.query_map([project_id], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
}

fn save_order(db: &Connection, state_ids: &[i64]) -> Result<()> {
    for (position, id) in state_ids.iter().enumerate() {
        db.execute("UPDATE states SET position = ? WHERE id = ?", [position as i64, *id])?;
    }
    Ok(())
}

// Labels

fn check_colour(colour: &str) -> Result<()> {
    let valid = colour.len() == 7 && colour.starts_with('#') && colour[1..].bytes().all(|b| b.is_ascii_hexdigit());
    if valid { Ok(()) } else { Err(invalid("Colours must look like #3366cc.")) }
}

pub async fn create_label(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<LabelFields>,
) -> Result<Json<Value>> {
    let name = required_text(&new.name, "The label name", 50)?;
    check_colour(&new.colour)?;
    let db = app.db();
    require_role(&db, &user, project_id, Role::Member)?;
    db.execute(
        "INSERT INTO labels (project_id, name, colour) VALUES (?, ?, ?)",
        params![project_id, name, new.colour],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

pub async fn update_label(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(label): Json<LabelFields>,
) -> Result<Json<Value>> {
    let name = required_text(&label.name, "The label name", 50)?;
    check_colour(&label.colour)?;
    let db = app.db();
    require_role(&db, &user, project_of(&db, "labels", id, "That label")?, Role::Member)?;
    db.execute("UPDATE labels SET name = ?, colour = ? WHERE id = ?", params![name, label.colour, id])?;
    done()
}

pub async fn delete_label(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    require_role(&db, &user, project_of(&db, "labels", id, "That label")?, Role::Admin)?;
    db.execute("DELETE FROM labels WHERE id = ?", [id])?;
    done()
}

// Teams

pub async fn create_team(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewTeam>,
) -> Result<Json<Value>> {
    let name = required_text(&new.name, "The team name", 50)?;
    let db = app.db();
    require_role(&db, &user, project_id, Role::Admin)?;
    db.execute("INSERT INTO teams (project_id, name) VALUES (?, ?)", params![project_id, name])?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

pub async fn update_team(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<TeamChanges>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = project_of(&tx, "teams", id, "That team")?;
    require_role(&tx, &user, project_id, Role::Admin)?;
    if let Some(name) = changes.name {
        let name = required_text(&name, "The team name", 50)?;
        tx.execute("UPDATE teams SET name = ? WHERE id = ?", params![name, id])?;
    }
    if let Some(member_ids) = changes.member_ids {
        // People who stay in the team keep the share of their time that it has.
        tx.execute(
            "DELETE FROM team_members WHERE team_id = ? AND user_id NOT IN (SELECT value FROM json_each(?))",
            params![id, json!(member_ids).to_string()],
        )?;
        for member_id in member_ids {
            // Only people already in the project can join its teams.
            tx.execute(
                "INSERT OR IGNORE INTO team_members (team_id, user_id)
                 SELECT ?, user_id FROM memberships WHERE project_id = ? AND user_id = ?",
                [id, project_id, member_id],
            )?;
        }
    }
    tx.commit()?;
    done()
}

pub async fn delete_team(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = project_of(&tx, "teams", id, "That team")?;
    require_role(&tx, &user, project_id, Role::Admin)?;
    let in_use = "SELECT 1 FROM live_items WHERE team_id = ?1 UNION SELECT 1 FROM sprints WHERE team_id = ?1
                  UNION SELECT 1 FROM objectives WHERE team_id = ?1";
    db::view_as(&tx, db::ITSELF)?;
    if db::exists(&tx, in_use, [id])? {
        return Err(conflict(
            "Move this team's work items to another team, and delete its sprints and objectives, first.",
        ));
    }
    if !db::exists(&tx, "SELECT 1 FROM teams WHERE project_id = ? AND id <> ?", [project_id, id])? {
        return Err(invalid("A project needs at least one team."));
    }
    // Work in the bin moves to another team, in case it is restored.
    tx.execute(
        "UPDATE items SET team_id = (SELECT min(id) FROM teams WHERE project_id = ?2 AND id <> ?1) WHERE team_id = ?1",
        [id, project_id],
    )?;
    tx.execute("DELETE FROM teams WHERE id = ?", [id])?;
    tx.commit()?;
    done()
}
