//! Saving work items, recorded time and estimates as CSV files, for Excel and other tools.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::IntoResponse;
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};

use super::attachments::download_as;
use super::estimates::{open, whole};
use super::fields::{self, Field};
use crate::auth::{Role, User, require_role};
use crate::error::Result;
use crate::{App, db, spreadsheet};

/// The headings and what goes under them. `import` recognises the same headings.
pub const ITEM_COLUMNS: [(&str, &str); 23] = [
    ("Number", "key"),
    ("Type", "type"),
    ("Title", "title"),
    ("Description", "description"),
    ("Status", "state"),
    ("Assignee", "assignee"),
    ("Helpers", "helpers"),
    ("Priority", "priority"),
    ("Sprint", "sprint"),
    ("Team", "team"),
    ("Parent", "parent"),
    ("Labels", "labels"),
    ("Points", "points"),
    ("Hours", "hours"),
    ("Hours recorded", "hours_spent"),
    ("Skill needed", "skill"),
    ("Starts", "start_date"),
    ("Due", "due_date"),
    ("Votes", "votes"),
    ("Private", "private"),
    ("Created by", "created_by"),
    ("Created (UTC)", "created_at"),
    ("Updated (UTC)", "updated_at"),
];

/// True for a name that a project's own field can't have, because people would mix them up.
pub fn is_heading(name: &str) -> bool {
    let name = name.to_lowercase();
    ITEM_COLUMNS.iter().any(|(heading, _)| heading.to_lowercase() == name) || name == "created" || name == "updated"
}

const TIME_COLUMNS: [(&str, &str); 8] = [
    ("Day", "day"),
    ("Person", "person"),
    ("Hours", "hours"),
    ("Note", "note"),
    ("Number", "key"),
    ("Title", "title"),
    ("Type", "type"),
    ("Sprint", "sprint"),
];

/// The work items to save, in the order to list them.
#[derive(Deserialize)]
pub struct Chosen {
    item_ids: Vec<i64>,
}

pub fn csv_file(name: &str, columns: &[(&str, &str)], rows: &[Value]) -> impl IntoResponse + use<> {
    let headers = [
        (CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
        (CONTENT_DISPOSITION, download_as(&format!("{name}.csv"))),
    ];
    (headers, spreadsheet::write(columns, rows))
}

/// Writes "in_progress" style words the way people see them.
fn capitalise(row: &mut Value, field: &str) {
    let text = row[field].as_str().unwrap_or_default();
    row[field] = json!(text[..text.len().min(1)].to_uppercase() + text.get(1..).unwrap_or_default());
}

/// Writes a type of work the way people see it. The project's own are already written as they chose.
pub fn name_type(row: &mut Value) {
    if row["type_name"].is_null() {
        capitalise(row, "type");
    } else {
        row["type"] = row["type_name"].take();
    }
}

pub async fn items(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(chosen): Json<Chosen>,
) -> Result<impl IntoResponse> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    let rows = db::rows(
        &db,
        "SELECT items.id, projects.key || '-' || items.number AS key, items.type,
                (SELECT name FROM work_types WHERE id = items.work_type_id) AS type_name, items.title, items.description,
                states.name AS state, people.name AS assignee, nullif(items.priority, 'none') AS priority,
                sprints.name AS sprint, teams.name AS team, projects.key || '-' || parents.number AS parent,
                (SELECT group_concat(name, '; ' ORDER BY name) FROM labels JOIN item_labels ON label_id = labels.id
                 WHERE item_id = items.id) AS labels,
                (SELECT group_concat(name, '; ' ORDER BY name) FROM item_helpers JOIN users ON users.id = user_id
                 WHERE item_id = items.id) AS helpers,
                items.points, items.hours,
                (SELECT sum(hours) FROM time_entries WHERE item_id = items.id) AS hours_spent,
                (SELECT nullif(count(*), 0) FROM votes WHERE item_id = items.id) AS votes,
                iif(items.is_private, 'Yes', NULL) AS private,
                skills.name AS skill, items.start_date, items.due_date, creators.name AS created_by,
                strftime('%Y-%m-%d %H:%M', items.created_at) AS created_at,
                strftime('%Y-%m-%d %H:%M', items.updated_at) AS updated_at
         FROM live_items AS items
         JOIN projects ON projects.id = items.project_id
         JOIN states ON states.id = items.state_id
         JOIN teams ON teams.id = items.team_id
         JOIN users AS creators ON creators.id = items.created_by
         LEFT JOIN users AS people ON people.id = items.assignee_id
         LEFT JOIN sprints ON sprints.id = items.sprint_id
         LEFT JOIN skills ON skills.id = items.skill_id
         LEFT JOIN live_items AS parents ON parents.id = items.parent_id
         WHERE items.project_id = ?",
        [project_id],
    )?;
    let mut by_id: HashMap<i64, Value> =
        rows.into_iter().filter_map(|row| row["id"].as_i64().map(|id| (id, row))).collect();
    // Anything deleted since the list was shown is left out.
    let mut rows: Vec<Value> = chosen.item_ids.iter().filter_map(|id| by_id.remove(id)).collect();
    for row in &mut rows {
        name_type(row);
        capitalise(row, "priority");
    }

    let fields = fields::list(&db, project_id)?;
    let codes: Vec<String> = fields.iter().map(Field::code).collect();
    let places: HashMap<i64, usize> =
        rows.iter().enumerate().filter_map(|(place, row)| row["id"].as_i64().map(|id| (id, place))).collect();
    let sql = "SELECT item_id, 'field:' || field_id AS code, iif(kind = 'number', value, text) AS value
               FROM field_texts JOIN live_items ON live_items.id = item_id WHERE project_id = ?";
    for found in db::rows(&db, sql, [project_id])? {
        if let (Some(id), Some(code)) = (found["item_id"].as_i64(), found["code"].as_str())
            && let Some(place) = places.get(&id)
        {
            rows[*place][code] = found["value"].clone();
        }
    }
    let own = fields.iter().zip(&codes).map(|(field, code)| (field.name.as_str(), code.as_str()));
    let columns: Vec<(&str, &str)> = ITEM_COLUMNS.into_iter().chain(own).collect();
    Ok(csv_file("Work items", &columns, &rows))
}

/// The time recorded on some work items, latest first.
pub async fn time(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(chosen): Json<Chosen>,
) -> Result<impl IntoResponse> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    let mut rows = db::rows(
        &db,
        "SELECT day, users.name AS person, time_entries.hours, note, key || '-' || number AS key, title, type,
                (SELECT name FROM work_types WHERE id = work_type_id) AS type_name, sprints.name AS sprint
         FROM time_entries
         JOIN users ON users.id = user_id
         JOIN live_items AS items ON items.id = item_id
         JOIN projects ON projects.id = items.project_id
         LEFT JOIN sprints ON sprints.id = sprint_id
         WHERE items.project_id = ?1 AND items.id IN (SELECT value FROM json_each(?2))
         ORDER BY day DESC, time_entries.id DESC",
        (project_id, json!(chosen.item_ids).to_string()),
    )?;
    rows.iter_mut().for_each(name_type);
    Ok(csv_file("Recorded time", &TIME_COLUMNS, &rows))
}

/// Every task and cost in some estimates, and then what is added to each one, so the costs add up to the total.
/// These show rates, so check the person is at least a member first.
fn estimate_file(db: &Connection, project_id: i64, name: &str, chosen: &[Value]) -> Result<impl IntoResponse + use<>> {
    let currency: String = db::value(db, "SELECT value FROM settings WHERE name = 'currency'", [])?.unwrap_or_default();
    let mut rows = Vec::new();
    for found in chosen {
        let mut estimate = whole(db, project_id, found["id"].as_i64().unwrap_or_default())?;
        let list = |value: Value| if let Value::Array(list) = value { list } else { Vec::new() };
        let mut entries = Vec::new();
        for mut line in list(estimate["lines"].take()) {
            line["kind"] = json!("labour");
            if line["rate"].is_null() {
                line["rate_type"] = Value::Null;
            }
            capitalise(&mut line, "rate_type");
            entries.push(line);
        }
        for mut line in list(estimate["costs"].take()) {
            line["task"] = line["name"].take();
            line["rate"] = line["unit_cost"].take();
            line["rate_type"] = line["unit"].take();
            entries.push(line);
        }
        for extra in ["contingency", "margin"] {
            if estimate[extra].as_f64() > Some(0.0) {
                let task = format!("{}%", estimate[extra].as_f64().unwrap_or_default());
                entries.push(json!({ "kind": extra, "task": task, "cost": estimate[format!("{extra}_cost")] }));
            }
        }
        for mut entry in entries {
            entry["estimate"] = found["name"].clone();
            entry["status"] = json!(if found["approved_at"].is_null() { "Draft" } else { "Approved" });
            for amount in ["rate", "cost"] {
                entry[amount] = json!(entry[amount].as_f64().map(|hundredths| hundredths / 100.0));
            }
            capitalise(&mut entry, "kind");
            rows.push(entry);
        }
    }
    let (rate, cost) = (format!("Rate ({currency})"), format!("Cost ({currency})"));
    let columns = [
        ("Estimate", "estimate"),
        ("Approval", "status"),
        ("Kind", "kind"),
        ("Phase", "phase"),
        ("Task", "task"),
        ("Basis", "basis"),
        ("Skill", "skill_name"),
        ("Quantity", "quantity"),
        ("Hours each", "hours_each"),
        ("Best case each", "best_hours"),
        ("Worst case each", "worst_hours"),
        ("Hours", "hours"),
        (rate.as_str(), "rate"),
        ("Rate is for each", "rate_type"),
        (cost.as_str(), "cost"),
        ("Work item", "item_key"),
        ("Hours recorded", "hours_spent"),
    ];
    Ok(csv_file(name, &columns, &rows))
}

pub async fn estimate(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<impl IntoResponse> {
    let db = app.read();
    let (project_id, _) = open(&db, &user, id, Role::Member)?;
    let found = db::rows(&db, "SELECT id, name, approved_at FROM live_estimates WHERE id = ?", [id])?;
    let name = found.first().and_then(|estimate| estimate["name"].as_str()).unwrap_or_default();
    estimate_file(&db, project_id, name, &found)
}

pub async fn estimates(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<impl IntoResponse> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Member)?;
    let found = db::rows(
        &db,
        "SELECT id, name, approved_at FROM live_estimates WHERE project_id = ? ORDER BY id DESC",
        [project_id],
    )?;
    estimate_file(&db, project_id, "Estimates", &found)
}
