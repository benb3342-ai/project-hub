//! Rules: when something happens to a work item, change it in some way, such as finishing
//! a story once all its tasks are done.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{details, items, required_text, types};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, internal, invalid, not_found};
use crate::{App, db};

const EVENTS: [&str; 4] = ["created", "moved", "started_inside", "finished_inside"];
/// What a rule can change. `label_id` adds a label to the ones that are there.
const CHANGES: [&str; 4] = ["state_id", "assignee_id", "priority", "label_id"];
const MOST_RULES: i64 = 50;
const ADD: &str = "INSERT INTO rules (project_id, name, event, state_id, type, changes) VALUES (?, ?, ?, ?, ?, ?)";

#[derive(Deserialize)]
pub struct Rule {
    name: String,
    event: String,
    state_id: Option<i64>,
    #[serde(rename = "type")]
    for_type: Option<String>,
    changes: Map<String, Value>,
}

#[derive(Deserialize)]
pub struct Pause {
    is_paused: bool,
}

/// Checks a rule, and returns what it changes in the form we store.
fn checked(db: &Connection, project_id: i64, rule: &mut Rule) -> Result<String> {
    rule.name = required_text(&rule.name, "The rule's name", 100)?;
    types::check_word(&rule.event, &EVENTS, "something a rule can wait for")?;
    if rule.event == "moved" {
        items::checked_value(db, project_id, "state_id", &json!(rule.state_id))?;
    } else {
        rule.state_id = None;
    }
    if let Some(name) = rule.for_type.as_deref().filter(|name| !types::BUILT_IN.contains(name)) {
        types::base_of(db, project_id, &json!(name.parse::<i64>().ok()))?;
    }
    if let Some(name) = rule.changes.keys().find(|name| !CHANGES.contains(&name.as_str())) {
        return Err(invalid(format!("A rule can't change {name}.")));
    }
    rule.changes.retain(|_, value| !value.is_null());
    if rule.changes.is_empty() {
        return Err(invalid("Choose at least one thing for the rule to do."));
    }
    if rule.changes.get("state_id").and_then(Value::as_i64).is_some_and(|to| rule.state_id == Some(to)) {
        return Err(invalid("Choose a different column to move it to, because the work is already in that one."));
    }
    for (name, value) in &rule.changes {
        check_change(db, project_id, name, value)?;
    }
    Ok(json!(rule.changes).to_string())
}

fn check_change(db: &Connection, project_id: i64, name: &str, value: &Value) -> Result<Value> {
    if name == "label_id" {
        details::check_label(db, project_id, value)
    } else {
        items::checked_value(db, project_id, name, value)
    }
}

pub async fn list(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    let mut rules = db::rows(
        &db,
        "SELECT id, name, event, state_id, type, changes, is_paused, last_used FROM rules
         WHERE project_id = ? ORDER BY id",
        [project_id],
    )?;
    for rule in &mut rules {
        rule["changes"] = serde_json::from_str(rule["changes"].as_str().unwrap_or_default()).map_err(internal)?;
    }
    Ok(Json(rules))
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(mut rule): Json<Rule>,
) -> Result<Json<Value>> {
    let db = app.db();
    require_role(&db, &user, project_id, Role::Admin)?;
    if db::value(&db, "SELECT count(*) FROM rules WHERE project_id = ?", [project_id])? >= Some(MOST_RULES) {
        return Err(invalid(format!("A project can have at most {MOST_RULES} rules.")));
    }
    let changes = checked(&db, project_id, &mut rule)?;
    db.execute(ADD, params![project_id, rule.name, rule.event, rule.state_id, rule.for_type, changes])?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

/// Adds a rule that is known to be right, from a template.
pub fn insert(
    db: &Connection,
    project_id: i64,
    name: Option<&str>,
    event: Option<&str>,
    state_id: Option<i64>,
    for_type: Option<String>,
    changes: &Value,
) -> Result<()> {
    db.execute(ADD, params![project_id, name, event, state_id, for_type, changes.to_string()])?;
    Ok(())
}

/// Finds a rule, checks the person can change it, and returns its project.
fn open(db: &Connection, user: &User, id: i64) -> Result<i64> {
    let project_id =
        db::value(db, "SELECT project_id FROM rules WHERE id = ?", [id])?.ok_or_else(|| not_found("That rule"))?;
    require_role(db, user, project_id, Role::Admin)?;
    Ok(project_id)
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(mut rule): Json<Rule>,
) -> Result<Json<Value>> {
    let db = app.db();
    let project_id = open(&db, &user, id)?;
    let changes = checked(&db, project_id, &mut rule)?;
    db.execute(
        "UPDATE rules SET name = ?, event = ?, state_id = ?, type = ?, changes = ? WHERE id = ?",
        params![rule.name, rule.event, rule.state_id, rule.for_type, changes, id],
    )?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn pause(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(pause): Json<Pause>,
) -> Result<Json<Value>> {
    let db = app.db();
    open(&db, &user, id)?;
    db.execute("UPDATE rules SET is_paused = ? WHERE id = ?", params![pause.is_paused, id])?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    open(&db, &user, id)?;
    db.execute("DELETE FROM rules WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}

/// The name of a rule that needs a column, if there is one.
pub fn using_column(db: &Connection, project_id: i64, state_id: i64) -> Result<Option<String>> {
    Ok(db::value(
        db,
        "SELECT name FROM rules WHERE project_id = ?1 AND (state_id = ?2 OR changes ->> 'state_id' = ?2)",
        [project_id, state_id],
    )?)
}

/// Each rule changes each work item at most once for one thing that a person does, so rules can set each
/// other off without ever going round in circles.
type Used = BTreeSet<(i64, i64)>;

/// Does what the rules say about new work.
pub fn after_creating(db: &Connection, user: &User, item_id: i64) -> Result<()> {
    let mut used = Used::new();
    // Rules work the same whoever sets them off, even on a private epic that they can't see.
    db::viewing_as(db, db::ITSELF, || {
        happened(db, user, item_id, "created", &mut used)?;
        happened(db, user, item_id, "moved", &mut used)
    })
}

/// Does what the rules say about work that has changed column.
pub fn after_moving(db: &Connection, user: &User, item_id: i64) -> Result<()> {
    db::viewing_as(db, db::ITSELF, || moved(db, user, item_id, &mut Used::new()))
}

fn moved(db: &Connection, user: &User, item_id: i64, used: &mut Used) -> Result<()> {
    happened(db, user, item_id, "moved", used)?;

    // The rest is about what it is inside. Look again, as a rule may just have moved it somewhere else.
    let parent: Option<(i64, String, String)> = db
        .prepare_cached(
            "SELECT parents.id, own.category, above.category FROM live_items AS items
             JOIN live_items AS parents ON parents.id = items.parent_id
             JOIN states AS own ON own.id = items.state_id JOIN states AS above ON above.id = parents.state_id
             WHERE items.id = ?",
        )?
        .query_map([item_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .next()
        .transpose()?;
    let Some((parent, category, above)) = parent else { return Ok(()) };
    let is_over = |category: &str| category == "done" || category == "cancelled";
    if (category == "in_progress" || category == "done") && (above == "backlog" || above == "todo") {
        happened(db, user, parent, "started_inside", used)?;
    }
    let is_unfinished = "SELECT 1 FROM live_items AS items JOIN states ON states.id = state_id
                         WHERE parent_id = ? AND category NOT IN ('done', 'cancelled')";
    let any_done = "SELECT 1 FROM live_items AS items JOIN states ON states.id = state_id
                    WHERE parent_id = ? AND category = 'done'";
    if is_over(&category)
        && !is_over(&above)
        && !db::exists(db, is_unfinished, [parent])?
        && db::exists(db, any_done, [parent])?
    {
        happened(db, user, parent, "finished_inside", used)?;
    }
    Ok(())
}

/// Uses every rule that waits for something that has just happened to a work item.
fn happened(db: &Connection, user: &User, item_id: i64, event: &str, used: &mut Used) -> Result<()> {
    let rules: Vec<(i64, String, String, i64)> = db
        .prepare_cached(
            "SELECT rules.id, name, changes, rules.project_id FROM rules JOIN items ON items.project_id = rules.project_id
             WHERE items.id = ?1 AND event = ?2 AND NOT is_paused
               AND (rules.type IS NULL OR rules.type = coalesce(CAST(work_type_id AS TEXT), items.type))
               AND (event <> 'moved' OR rules.state_id = items.state_id)
             ORDER BY rules.id",
        )?
        .query_map(params![item_id, event], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (rule, name, changes, project_id) in rules {
        if !used.insert((rule, item_id)) {
            continue;
        }
        let changes: Map<String, Value> = serde_json::from_str(&changes).map_err(internal)?;
        let mut fields = Map::new();
        for (name, value) in changes {
            match check_change(db, project_id, &name, &value) {
                Ok(label) if name == "label_id" => {
                    let mut labels: BTreeSet<i64> = db
                        .prepare_cached("SELECT label_id FROM item_labels WHERE item_id = ?")?
                        .query_map([item_id], |row| row.get(0))?
                        .collect::<rusqlite::Result<_>>()?;
                    labels.extend(label.as_i64());
                    fields.insert("label_ids".into(), json!(labels));
                }
                Ok(value) => {
                    fields.insert(name, value);
                }
                // Leave out anyone who has left the project, and labels that have gone,
                // so that an old rule never stops people getting on with their work.
                Err(problem) if problem.status == StatusCode::UNPROCESSABLE_ENTITY => {}
                Err(problem) => return Err(problem),
            }
        }
        let before = state_of(db, item_id)?;
        if items::change_by_itself(db, user, item_id, fields, &format!("The rule “{name}”"))? {
            db.execute(&format!("UPDATE rules SET last_used = {} WHERE id = ?", db::NOW), [rule])?;
        }
        if state_of(db, item_id)? != before {
            moved(db, user, item_id, used)?;
        }
    }
    Ok(())
}

fn state_of(db: &Connection, item_id: i64) -> Result<Option<i64>> {
    Ok(db::value(db, "SELECT state_id FROM items WHERE id = ?", [item_id])?)
}
