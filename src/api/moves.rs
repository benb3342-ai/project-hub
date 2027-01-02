//! Limits on moving work between columns: where it can come from, who can move it, and what
//! must be filled in first.
//!
//! They hold people back, but not rules or merged pull requests, which a project admin has set up.

use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::items;
use crate::auth::{Role, User, require_role};
use crate::db;
use crate::error::{Result, forbidden, internal, invalid, not_found};

/// What a column can ask for, and how to say it. A project's own fields are written `field:7`, where 7 is the id.
const NEEDS: [(&str, &str); 15] = [
    ("description", "a description"),
    ("assignee", "someone assigned to it"),
    ("points", "points"),
    ("hours", "estimated hours"),
    ("start_date", "a start date"),
    ("due_date", "a due date"),
    ("sprint", "a sprint"),
    ("milestone", "a milestone"),
    ("release", "a release"),
    ("module", "a module"),
    ("parent", "a parent"),
    ("labels", "a label"),
    ("checklist", "its checklist ticked off"),
    ("criteria", "its acceptance criteria met"),
    ("children", "everything inside it finished"),
];

/// A column's limits. Each one that is left out of a request stays as it is.
#[derive(Deserialize)]
pub struct Limits {
    /// Null means work can come from any column.
    #[serde(default, deserialize_with = "given")]
    comes_from: Option<Option<Vec<i64>>>,
    /// Null means anyone who can change work can move it here. An empty list leaves only project admins.
    #[serde(default, deserialize_with = "given")]
    movers: Option<Option<Vec<i64>>>,
    needs: Option<Vec<String>>,
}

/// Tells null, which takes a limit away, from a field that was left out.
fn given<'de, D: serde::Deserializer<'de>>(from: D) -> std::result::Result<Option<Option<Vec<i64>>>, D::Error> {
    Option::deserialize(from).map(Some)
}

/// Turns the limits in a row from `states` from JSON into lists.
pub fn unpack(state: &mut Value) -> Result<()> {
    for name in ["comes_from", "movers", "needs"] {
        if let Some(stored) = state[name].as_str() {
            state[name] = serde_json::from_str(stored).map_err(internal)?;
        }
    }
    Ok(())
}

pub fn set_limits(db: &Connection, project_id: i64, state_id: i64, limits: Limits) -> Result<()> {
    if let Some(columns) = &limits.comes_from {
        for column in columns.iter().flatten() {
            items::checked_value(db, project_id, "state_id", &json!(column))?;
        }
        let columns = columns.as_ref().map(|columns| json!(columns).to_string());
        db.execute("UPDATE states SET comes_from = ? WHERE id = ?", params![columns, state_id])?;
    }
    if let Some(people) = &limits.movers {
        for person in people.iter().flatten() {
            items::checked_value(db, project_id, "assignee_id", &json!(person))?;
        }
        let people = people.as_ref().map(|people| json!(people).to_string());
        db.execute("UPDATE states SET movers = ? WHERE id = ?", params![people, state_id])?;
    }
    if let Some(needs) = &limits.needs {
        for need in needs {
            let is_ours = NEEDS.iter().any(|(word, _)| word == need);
            if !is_ours && own_field(db, project_id, need)?.is_none() {
                return Err(invalid("That isn't something a column can ask for."));
            }
        }
        db.execute("UPDATE states SET needs = ? WHERE id = ?", params![json!(needs).to_string(), state_id])?;
    }
    Ok(())
}

/// Takes a column that is being deleted out of the other columns' limits.
pub fn forget_column(db: &Connection, project_id: i64, state_id: i64) -> Result<()> {
    db.execute(
        "UPDATE states SET comes_from =
             (SELECT iif(count(*) = 0, NULL, json_group_array(value)) FROM json_each(comes_from) WHERE value <> ?1)
         WHERE project_id = ?2 AND EXISTS (SELECT 1 FROM json_each(comes_from) WHERE value = ?1)",
        [state_id, project_id],
    )?;
    Ok(())
}

/// The id, name and types of a project's own field, if that is what `need` names.
fn own_field(db: &Connection, project_id: i64, need: &str) -> Result<Option<Value>> {
    let Some(id) = need.strip_prefix("field:").and_then(|id| id.parse::<i64>().ok()) else { return Ok(None) };
    Ok(db::row(db, "SELECT id, name, shown_on FROM fields WHERE id = ? AND project_id = ?", [id, project_id])?)
}

fn find(db: &Connection, state_id: i64) -> Result<Value> {
    let sql = "SELECT project_id, name, comes_from, movers, needs FROM states WHERE id = ?";
    let mut state = db::row(db, sql, [state_id])?.ok_or_else(|| not_found("That column"))?;
    unpack(&mut state)?;
    Ok(state)
}

/// "A, B or C".
fn either(names: &[String], word: &str) -> String {
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [first @ .., last] => format!("{} {word} {last}", first.join(", ")),
    }
}

fn names(db: &Connection, sql: &str, ids: &Value) -> Result<Vec<String>> {
    Ok(db.prepare(sql)?.query_map([ids.to_string()], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// Checks someone is allowed to put work in a column.
pub fn check_person(db: &Connection, user: &User, to: i64) -> Result<()> {
    let state = find(db, to)?;
    let Some(movers) = state["movers"].as_array() else { return Ok(()) };
    let project_id = state["project_id"].as_i64().unwrap_or_default();
    if movers.contains(&json!(user.id)) || require_role(db, user, project_id, Role::Admin).is_ok() {
        return Ok(());
    }
    let people = "SELECT name FROM users WHERE id IN (SELECT value FROM json_each(?)) ORDER BY name COLLATE NOCASE";
    let mut people = names(db, people, &state["movers"])?;
    people.push("a project admin".into());
    let message = format!("Only {} can move work to {}.", either(&people, "or"), state["name"].as_str().unwrap_or(""));
    Err(forbidden(message))
}

/// Checks work can go straight from one column to another.
pub fn check_route(db: &Connection, from: i64, to: i64) -> Result<()> {
    let state = find(db, to)?;
    let Some(allowed) = state["comes_from"].as_array() else { return Ok(()) };
    if allowed.contains(&json!(from)) {
        return Ok(());
    }
    let to = state["name"].as_str().unwrap_or_default();
    let from = find(db, from)?;
    let from = from["name"].as_str().unwrap_or_default();
    let columns = "SELECT name FROM states WHERE id IN (SELECT value FROM json_each(?)) ORDER BY position";
    let columns = names(db, columns, &state["comes_from"])?;
    Err(invalid(if columns.is_empty() {
        format!("Work can't be moved to {to}.")
    } else {
        format!("Work can't go straight from {from} to {to}. It has to come from {}.", either(&columns, "or"))
    }))
}

/// Checks a work item has everything that its column asks for.
pub fn check_needs(db: &Connection, item_id: i64, to: i64) -> Result<()> {
    let state = find(db, to)?;
    let needs = state["needs"].as_array().cloned().unwrap_or_default();
    if needs.is_empty() {
        return Ok(());
    }
    let item =
        db::row(db, "SELECT * FROM items WHERE id = ?", [item_id])?.ok_or_else(|| not_found("That work item"))?;
    // Epics and features aren't planned into sprints, and their size comes from what is inside them.
    let is_large = item["type"] == "epic" || item["type"] == "feature";
    let has_none = |sql: &str| -> Result<bool> { Ok(!db::exists(db, sql, [item_id])?) };
    let mut missing = Vec::new();
    for need in needs.iter().filter_map(Value::as_str) {
        let is_missing = match need {
            "points" | "hours" | "sprint" if is_large => false,
            "description" => item["description"].as_str().unwrap_or_default().trim().is_empty(),
            "points" | "hours" | "start_date" | "due_date" => item[need].is_null(),
            "assignee" | "sprint" | "milestone" | "release" | "module" | "parent" => {
                item[format!("{need}_id")].is_null()
            }
            "labels" => has_none("SELECT 1 FROM item_labels WHERE item_id = ?")?,
            "checklist" | "criteria" => {
                let unticked = "SELECT 1 FROM checklist_lines WHERE item_id = ? AND list = ? AND NOT is_done";
                db::exists(db, unticked, params![item_id, need])?
            }
            "children" => !db::viewing_as(db, db::ITSELF, || {
                has_none(
                    "SELECT 1 FROM live_items AS items JOIN states ON states.id = state_id
                     WHERE parent_id = ? AND category NOT IN ('done', 'cancelled')",
                )
            })?,
            _ => {
                let project_id = state["project_id"].as_i64().unwrap_or_default();
                // Fields that have been deleted since, or that this type of work doesn't show, don't matter.
                let Some(field) = own_field(db, project_id, need)? else { continue };
                let types: Vec<String> =
                    serde_json::from_str(field["shown_on"].as_str().unwrap_or_default()).map_err(internal)?;
                let item_type = match item["work_type_id"].as_i64() {
                    Some(own) => own.to_string(),
                    None => item["type"].as_str().unwrap_or_default().to_owned(),
                };
                let is_shown = types.is_empty() || types.contains(&item_type);
                let has_value = "SELECT 1 FROM field_values WHERE item_id = ? AND field_id = ?";
                if is_shown && !db::exists(db, has_value, params![item_id, field["id"].as_i64()])? {
                    missing.push(field["name"].as_str().unwrap_or_default().to_owned());
                }
                continue;
            }
        };
        if is_missing {
            let words = NEEDS.iter().find(|(word, _)| *word == need).map_or(need, |(_, words)| words);
            missing.push(words.to_owned());
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    let to = state["name"].as_str().unwrap_or_default();
    Err(invalid(format!("Before this can move to {to}, it needs {}.", either(&missing, "and"))))
}
