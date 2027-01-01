//! The details that new work starts with, as templates and repeating work keep them.
//!
//! They use the same names as a work item's own fields, and are stored as JSON.

use axum::http::StatusCode;
use rusqlite::Connection;
use serde_json::{Map, Value, json};

use super::{checklists, fields, items, types};
use crate::db;
use crate::error::{AppError, Result, internal, invalid};

pub type Details = Map<String, Value>;

/// What can be kept. Dates, sprints and parents are left out, because they only suit one piece of work.
const KEPT: [&str; 15] = [
    "type",
    "work_type_id",
    "title",
    "description",
    "priority",
    "state_id",
    "team_id",
    "assignee_id",
    "skill_id",
    "points",
    "hours",
    "label_ids",
    "field_values",
    "checklist",
    "criteria",
];

/// Checks details that someone entered, and returns them without the empty ones.
pub fn checked(db: &Connection, project_id: i64, given: &Details) -> Result<Details> {
    if let Some(name) = given.keys().find(|name| !KEPT.contains(&name.as_str())) {
        return Err(invalid(format!("Templates and repeating work can't set {name}.")));
    }
    check(db, project_id, given, Err)
}

/// Reads stored details, leaving out anything that has been deleted since, such as a label.
pub fn read(db: &Connection, project_id: i64, stored: &str) -> Result<Details> {
    let stored: Details = serde_json::from_str(stored).map_err(internal)?;
    check(db, project_id, &stored, |problem| {
        if problem.status == StatusCode::UNPROCESSABLE_ENTITY { Ok(()) } else { Err(problem) }
    })
}

/// Checks each detail. `on_problem` decides whether one that is wrong is left out, or stops everything.
fn check(
    db: &Connection,
    project_id: i64,
    details: &Details,
    on_problem: impl Fn(AppError) -> Result<()>,
) -> Result<Details> {
    let keep = |result: Result<Value>| match result {
        Ok(value) => Ok(Some(value)),
        Err(problem) => on_problem(problem).map(|()| None),
    };
    let mut checked = Details::new();
    for (name, value) in details.iter().filter(|(_, value)| !value.is_null() && *value != "") {
        match name.as_str() {
            "label_ids" => {
                let given = value.as_array().ok_or_else(|| invalid("Labels must be a list of numbers."))?;
                let labels = given.iter().map(|id| keep(check_label(db, project_id, id)));
                checked.insert(name.clone(), labels.filter_map(Result::transpose).collect::<Result<_>>()?);
            }
            list if checklists::LISTS.contains(&list) => {
                if let Some(lines) = keep(checklists::checked_lines(value).map(Value::from))? {
                    checked.insert(name.clone(), lines);
                }
            }
            "field_values" => {
                let given = value.as_object().ok_or_else(|| invalid("Say which fields to fill in, by their ids."))?;
                let mut values = Map::new();
                for (id, value) in given {
                    if let Some(value) = keep(fields::check_value(db, project_id, id, value))? {
                        values.insert(id.clone(), value);
                    }
                }
                checked.insert(name.clone(), Value::Object(values));
            }
            "work_type_id" => {
                if let Some(base) = keep(types::base_of(db, project_id, value).map(Value::from))? {
                    checked.insert("type".into(), base);
                    checked.insert(name.clone(), value.clone());
                }
            }
            // The project's own type, just above, has the last word on this.
            "type" if checked.contains_key("work_type_id") => {}
            "assignee_id" => {
                let person =
                    items::checked_value(db, project_id, name, value).and_then(|person| check_can_sign_in(db, person));
                if let Some(person) = keep(person)? {
                    checked.insert(name.clone(), person);
                }
            }
            _ => {
                if let Some(value) = keep(items::checked_value(db, project_id, name, value))? {
                    checked.insert(name.clone(), value);
                }
            }
        }
    }
    Ok(checked)
}

/// Nobody is waiting for new work once their account has been turned off.
fn check_can_sign_in(db: &Connection, person: Value) -> Result<Value> {
    if db::exists(db, "SELECT 1 FROM users WHERE id = ? AND is_active", [person.as_i64()])? {
        Ok(person)
    } else {
        Err(invalid("Choose someone whose account is turned on."))
    }
}

pub fn check_label(db: &Connection, project_id: i64, id: &Value) -> Result<Value> {
    let is_ours = "SELECT 1 FROM labels WHERE id = ? AND project_id = ?";
    match id.as_i64() {
        Some(label) if db::exists(db, is_ours, [label, project_id])? => Ok(json!(label)),
        _ => Err(invalid("That label isn't available in this project.")),
    }
}

/// Adds what someone chose to the details from a template. Their choices win, and lists are put together.
pub fn combine(mut details: Details, chosen: Details) -> Details {
    if chosen.contains_key("type") || chosen.contains_key("work_type_id") {
        details.remove("type");
        details.remove("work_type_id");
    }
    for (name, value) in chosen {
        match (details.get_mut(&name), value) {
            (Some(Value::Array(list)), Value::Array(more)) => list.extend(more),
            (Some(Value::Object(values)), Value::Object(more)) => values.extend(more),
            (_, value) => {
                details.insert(name, value);
            }
        }
    }
    details
}
