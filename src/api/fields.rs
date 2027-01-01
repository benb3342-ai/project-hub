//! Fields that a project adds to its work items, such as Customer or Asset number.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params, types};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::items::{History, record};
use super::{export, optional_date, required_text, types as work_types};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, conflict, internal, invalid, not_found};
use crate::{App, db};

const KINDS: [&str; 5] = ["text", "number", "date", "choice", "checkbox"];
const MOST_FIELDS: i64 = 50;
const MOST_OPTIONS: i64 = 200;
pub const MOST_TEXT: usize = 500;
pub const MOST_NUMBER: f64 = 1_000_000_000.0;

/// A field as the import and export need it.
pub struct Field {
    pub id: i64,
    pub name: String,
    pub kind: String,
}

impl Field {
    /// What filters, the history and imports call it, so it can't be mistaken for a built-in field.
    pub fn code(&self) -> String {
        format!("field:{}", self.id)
    }
}

pub fn list(db: &Connection, project_id: i64) -> Result<Vec<Field>> {
    Ok(db
        .prepare_cached("SELECT id, name, kind FROM fields WHERE project_id = ? ORDER BY position")?
        .query_map([project_id], |row| Ok(Field { id: row.get(0)?, name: row.get(1)?, kind: row.get(2)? }))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Every field in a project, as the web interface needs them.
pub fn fields_of(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    let mut fields = db::rows(
        db,
        "SELECT id, name, kind, shown_on FROM fields WHERE project_id = ? ORDER BY position",
        [project_id],
    )?;
    for field in &mut fields {
        field["shown_on"] = serde_json::from_str(field["shown_on"].as_str().unwrap_or_default()).map_err(internal)?;
        field["options"] = json!(options_of(db, field["id"].as_i64().unwrap_or_default())?);
    }
    Ok(fields)
}

pub fn options_of(db: &Connection, field_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(db, "SELECT id, name FROM field_options WHERE field_id = ? ORDER BY id", [field_id])?)
}

/// Finds a field by its id, as it is written in `field_values`.
fn find(db: &Connection, project_id: i64, id: &str) -> Result<Field> {
    db.prepare_cached("SELECT id, name, kind FROM fields WHERE id = ? AND project_id = ?")?
        .query_row(params![id.parse::<i64>().ok(), project_id], |row| {
            Ok(Field { id: row.get(0)?, name: row.get(1)?, kind: row.get(2)? })
        })
        .optional()?
        .ok_or_else(|| invalid("That field isn't available in this project."))
}

// Values

/// Changes some of a work item's own fields. `given` has a value for each field's id, or null to empty it.
pub fn change_values(
    db: &Connection,
    user: &User,
    item_id: i64,
    project_id: i64,
    given: &Value,
    history: History,
) -> Result<bool> {
    let given = given.as_object().ok_or_else(|| invalid("Say which fields to change, by their ids."))?;
    let mut is_changed = false;
    for (id, value) in given {
        let Field { id, name, kind } = find(db, project_id, id)?;
        let new = checked_value(db, id, &name, &kind, value)?;
        let text = || -> Result<Option<String>> {
            Ok(db::value(db, "SELECT text FROM field_texts WHERE item_id = ? AND field_id = ?", [item_id, id])?)
        };
        let old: Option<types::Value> =
            db::value(db, "SELECT value FROM field_values WHERE item_id = ? AND field_id = ?", [item_id, id])?;
        if old == new {
            continue;
        }
        is_changed = true;
        let old_text = text()?;
        match new {
            Some(value) => db
                .prepare_cached("INSERT OR REPLACE INTO field_values (item_id, field_id, value) VALUES (?, ?, ?)")?
                .execute(params![item_id, id, value])?,
            None => db.execute("DELETE FROM field_values WHERE item_id = ? AND field_id = ?", [item_id, id])?,
        };
        if history == History::Record {
            // Keeps the name, so the history still makes sense once the field is renamed or deleted.
            record(db, item_id, user.id, &format!("field:{name}"), old_text.as_deref(), text()?.as_deref())?;
        }
    }
    Ok(is_changed)
}

/// A work item's own fields, in the form that `change_values` takes.
pub fn values_of(db: &Connection, item_id: i64) -> Result<Map<String, Value>> {
    let sql = "SELECT field_id, kind, value FROM field_values JOIN fields ON fields.id = field_id WHERE item_id = ?";
    let values = db::rows(db, sql, [item_id])?.into_iter().map(|row| {
        let value = if row["kind"] == "checkbox" { json!(true) } else { row["value"].clone() };
        (row["field_id"].to_string(), value)
    });
    Ok(values.collect())
}

/// Checks a value that a template or repeating work will fill in later. It stays in the form it was given.
pub fn check_value(db: &Connection, project_id: i64, id: &str, value: &Value) -> Result<Value> {
    let field = find(db, project_id, id)?;
    checked_value(db, field.id, &field.name, &field.kind, value)?;
    Ok(value.clone())
}

/// Checks a value for a field and returns it in the form we store, or nothing if it is empty.
fn checked_value(
    db: &Connection,
    field_id: i64,
    name: &str,
    kind: &str,
    value: &Value,
) -> Result<Option<types::Value>> {
    if value.is_null() {
        return Ok(None);
    }
    match kind {
        "text" => {
            let text = value.as_str().ok_or_else(|| invalid(format!("{name} must be text.")))?.trim();
            if text.chars().count() > MOST_TEXT {
                return Err(invalid(format!("{name} can be at most {MOST_TEXT} characters.")));
            }
            Ok((!text.is_empty()).then(|| text.to_owned().into()))
        }
        "number" => match value.as_f64() {
            Some(number) if number.abs() <= MOST_NUMBER => Ok(Some(number.into())),
            _ => Err(invalid(format!("{name} must be a number, up to a billion."))),
        },
        "date" => Ok(optional_date(value)?.map(Into::into)),
        "checkbox" => match value {
            Value::Bool(is_ticked) => Ok(is_ticked.then(|| 1.into())),
            _ => Err(invalid(format!("{name} must be ticked or not."))),
        },
        _ => match value.as_i64() {
            Some(option)
                if db::exists(db, "SELECT 1 FROM field_options WHERE id = ? AND field_id = ?", [option, field_id])? =>
            {
                Ok(Some(option.into()))
            }
            _ => Err(invalid(format!("That isn't one of the choices for {name}."))),
        },
    }
}

// Settings

#[derive(Deserialize)]
pub struct NewField {
    name: String,
    kind: String,
    /// What people can choose from, for a choice field.
    #[serde(default)]
    options: Vec<String>,
    #[serde(default)]
    shown_on: Vec<String>,
}

#[derive(Deserialize)]
pub struct FieldChanges {
    name: Option<String>,
    shown_on: Option<Vec<String>>,
    /// Where it should go in the list, counting from 0.
    position: Option<usize>,
}

fn checked_name(name: &str) -> Result<String> {
    let name = required_text(name, "The field's name", 50)?;
    if export::is_heading(&name) {
        return Err(conflict(format!("Work items already have a field called {name}.")));
    }
    Ok(name)
}

/// Checks a list of types of work, and returns it in the form we store.
fn checked_shown_on(db: &Connection, project_id: i64, types: &[String]) -> Result<String> {
    for name in types {
        if !work_types::BUILT_IN.contains(&name.as_str()) {
            work_types::base_of(db, project_id, &json!(name.parse::<i64>().ok()))?;
        }
    }
    Ok(json!(types).to_string())
}

/// Puts one type of work in place of another wherever fields are shown on it.
pub fn replace_shown_on(db: &Connection, project_id: i64, old: &str, new: &str) -> Result<()> {
    for field in fields_of(db, project_id)? {
        let mut types: Vec<String> = serde_json::from_value(field["shown_on"].clone()).map_err(internal)?;
        if !types.iter().any(|name| name == old) {
            continue;
        }
        types.retain(|name| name != old && name != new);
        types.push(new.to_owned());
        db.execute(
            "UPDATE fields SET shown_on = ? WHERE id = ?",
            params![json!(types).to_string(), field["id"].as_i64()],
        )?;
    }
    Ok(())
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewField>,
) -> Result<Json<Value>> {
    let name = checked_name(&new.name)?;
    if !KINDS.contains(&new.kind.as_str()) {
        return Err(invalid("That isn't a kind of field we recognise."));
    }
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Admin)?;
    let count: i64 =
        db::value(&tx, "SELECT count(*) FROM fields WHERE project_id = ?", [project_id])?.unwrap_or_default();
    if count >= MOST_FIELDS {
        return Err(invalid(format!("A project can have at most {MOST_FIELDS} fields of its own.")));
    }
    tx.execute(
        "INSERT INTO fields (project_id, name, kind, position, shown_on)
         VALUES (?1, ?2, ?3, (SELECT coalesce(max(position), -1) + 1 FROM fields WHERE project_id = ?1), ?4)",
        params![project_id, name, new.kind, checked_shown_on(&tx, project_id, &new.shown_on)?],
    )?;
    let id = tx.last_insert_rowid();
    if new.kind == "choice" {
        if new.options.is_empty() {
            return Err(invalid("Add at least one choice."));
        }
        insert_options(&tx, id, &new.options)?;
    }
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

/// Finds a field, checks the person can change it, and returns its project.
fn open(db: &Connection, user: &User, id: i64) -> Result<i64> {
    let project_id =
        db::value(db, "SELECT project_id FROM fields WHERE id = ?", [id])?.ok_or_else(|| not_found("That field"))?;
    require_role(db, user, project_id, Role::Admin)?;
    Ok(project_id)
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<FieldChanges>,
) -> Result<Json<Value>> {
    let name = changes.name.map(|name| checked_name(&name)).transpose()?;
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = open(&tx, &user, id)?;
    let shown_on = changes.shown_on.map(|types| checked_shown_on(&tx, project_id, &types)).transpose()?;
    tx.execute(
        "UPDATE fields SET name = coalesce(?, name), shown_on = coalesce(?, shown_on) WHERE id = ?",
        params![name, shown_on, id],
    )?;
    if let Some(position) = changes.position {
        let mut order: Vec<i64> = list(&tx, project_id)?.iter().map(|field| field.id).collect();
        order.retain(|other| *other != id);
        order.insert(position.min(order.len()), id);
        for (position, id) in order.iter().enumerate() {
            tx.execute("UPDATE fields SET position = ? WHERE id = ?", [position as i64, *id])?;
        }
    }
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// Deletes a field, everything entered in it, and any filters on it in saved views.
pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = open(&tx, &user, id)?;
    super::views::remove_rules_on(&tx, project_id, &format!("field:{id}"))?;
    tx.execute("DELETE FROM fields WHERE id = ?", [id])?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

// What a choice field can be set to

#[derive(Deserialize)]
pub struct NewOptions {
    names: Vec<String>,
}

#[derive(Deserialize)]
pub struct OptionChanges {
    name: String,
}

fn insert_options(db: &Connection, field_id: i64, names: &[String]) -> Result<()> {
    for name in names {
        let name = required_text(name, "A choice", 100)?;
        let is_there = "SELECT 1 FROM field_options WHERE field_id = ? AND name = ?";
        if db::exists(db, is_there, params![field_id, name])? {
            return Err(conflict(format!("{name} is in the list twice.")));
        }
        db.execute("INSERT INTO field_options (field_id, name) VALUES (?, ?)", params![field_id, name])?;
    }
    if db::value(db, "SELECT count(*) FROM field_options WHERE field_id = ?", [field_id])? > Some(MOST_OPTIONS) {
        return Err(invalid(format!("A field can have at most {MOST_OPTIONS} choices.")));
    }
    Ok(())
}

pub async fn add_options(
    State(app): State<App>,
    user: User,
    Path(field_id): Path<i64>,
    Json(new): Json<NewOptions>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    open(&tx, &user, field_id)?;
    if !db::exists(&tx, "SELECT 1 FROM fields WHERE id = ? AND kind = 'choice'", [field_id])? {
        return Err(invalid("Only choice fields have a list of choices."));
    }
    insert_options(&tx, field_id, &new.names)?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// Finds a choice, checks the person can change it, and returns its field.
fn open_option(db: &Connection, user: &User, id: i64) -> Result<i64> {
    let field_id = db::value(db, "SELECT field_id FROM field_options WHERE id = ?", [id])?
        .ok_or_else(|| not_found("That choice"))?;
    open(db, user, field_id)?;
    Ok(field_id)
}

pub async fn update_option(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<OptionChanges>,
) -> Result<Json<Value>> {
    let name = required_text(&changes.name, "A choice", 100)?;
    let db = app.db();
    open_option(&db, &user, id)?;
    db.execute("UPDATE field_options SET name = ? WHERE id = ?", params![name, id])?;
    Ok(Json(json!({ "ok": true })))
}

/// Deletes a choice, and empties the field wherever it was chosen.
pub async fn delete_option(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let field_id = open_option(&tx, &user, id)?;
    tx.execute("DELETE FROM field_values WHERE field_id = ? AND value = ?", [field_id, id])?;
    tx.execute("DELETE FROM field_options WHERE id = ?", [id])?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// Reads the values that SQLite gives us as JSON text.
pub fn read_values(text: &Value) -> Value {
    text.as_str().and_then(|text| serde_json::from_str(text).ok()).unwrap_or_else(|| Value::Object(Map::new()))
}
