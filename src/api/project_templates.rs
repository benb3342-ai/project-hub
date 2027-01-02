//! Templates for whole projects: columns, labels, types, fields, rules, pages and work, ready made.
//!
//! A template's contents are JSON, like the ready-made ones in `src/project_templates`. Its ids only join
//! its own parts together. Starting a project gives everything new ids, which `Ids` keeps track of.
//! Dates are days counted from the start of the project.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, State};
use chrono::{Days, NaiveDate};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{checklists, items, moves, pages, required_text, rules, types};
use crate::auth::{Role, User, require_role};
use crate::calendar::parse_date;
use crate::error::{Result, conflict, forbidden, internal, invalid, not_found};
use crate::{App, db};

/// The ready-made templates. People choose them by the first word.
const READY_MADE: [(&str, &str); 3] = [
    ("software", include_str!("../project_templates/software.json")),
    ("installation", include_str!("../project_templates/installation.json")),
    ("simple", include_str!("../project_templates/simple.json")),
];
const MOST_TEMPLATES: i64 = 200;
const MOST_WORK: usize = 2000;

fn list_in<'a>(contents: &'a Value, name: &str) -> &'a [Value] {
    contents[name].as_array().map_or(&[], Vec::as_slice)
}

fn parsed(text: &Value) -> Result<Value> {
    serde_json::from_str(text.as_str().unwrap_or_default()).map_err(internal)
}

/// What people see when they choose a template.
fn summary(contents: &Value) -> Value {
    let has_dates = !list_in(contents, "milestones").is_empty()
        || list_in(contents, "work").iter().any(|work| work["start_day"].is_i64() || work["due_day"].is_i64());
    json!({
        "columns": list_in(contents, "states").iter().map(|state| &state["name"]).collect::<Vec<_>>(),
        "pages": list_in(contents, "pages").len(),
        "work": list_in(contents, "work").len(),
        "has_dates": has_dates,
    })
}

pub async fn list(State(app): State<App>, user: User) -> Result<Json<Vec<Value>>> {
    let mut templates = Vec::new();
    for (word, contents) in READY_MADE {
        let contents: Value = serde_json::from_str(contents).map_err(internal)?;
        let mut template = summary(&contents);
        template["id"] = json!(word);
        template["name"] = contents["name"].clone();
        template["description"] = contents["description"].clone();
        template["can_delete"] = json!(false);
        templates.push(template);
    }
    let saved = "SELECT project_templates.id, project_templates.name, description, contents, created_by,
                        users.name AS created_by_name
                 FROM project_templates JOIN users ON users.id = created_by ORDER BY project_templates.name";
    for stored in db::rows(&app.read(), saved, [])? {
        let mut template = summary(&parsed(&stored["contents"])?);
        template["id"] = json!(stored["id"].to_string());
        for name in ["name", "description", "created_by_name"] {
            template[name] = stored[name].clone();
        }
        template["can_delete"] = json!(user.is_admin || stored["created_by"] == user.id);
        templates.push(template);
    }
    Ok(Json(templates))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    let author: i64 = db::value(&db, "SELECT created_by FROM project_templates WHERE id = ?", [id])?
        .ok_or_else(|| not_found("That template"))?;
    if author != user.id && !user.is_admin {
        return Err(forbidden("Only the person who saved a template, or an administrator, can delete it."));
    }
    db.execute("DELETE FROM project_templates WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}

// Saving a project as a template

#[derive(Deserialize)]
pub struct NewTemplate {
    name: String,
    #[serde(default)]
    description: String,
    with_work: bool,
    with_pages: bool,
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewTemplate>,
) -> Result<Json<Value>> {
    let name = required_text(&new.name, "The template's name", 100)?;
    if new.description.chars().count() > 500 {
        return Err(invalid("Keep the description under 500 characters."));
    }
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Admin)?;
    if db::value(&tx, "SELECT count(*) FROM project_templates", [])? >= Some(MOST_TEMPLATES) {
        return Err(invalid(format!("There can be at most {MOST_TEMPLATES} templates. Delete one first.")));
    }
    let is_taken = |contents: &str| {
        serde_json::from_str::<Value>(contents)
            .is_ok_and(|contents| contents["name"].as_str().is_some_and(|taken| taken.eq_ignore_ascii_case(&name)))
    };
    if READY_MADE.iter().any(|(_, contents)| is_taken(contents)) {
        return Err(conflict("That name is already in use."));
    }
    // Everyone can use a template, so it leaves out private work.
    let contents = db::viewing_as(&tx, db::NOBODY, || take(&tx, project_id, new.with_work, new.with_pages))?;
    tx.execute(
        &format!(
            "INSERT INTO project_templates (name, description, contents, created_by, created_at)
             VALUES (?, ?, ?, ?, {})",
            db::NOW
        ),
        params![name, new.description.trim(), contents.to_string(), user.id],
    )?;
    let id = tx.last_insert_rowid();
    tx.commit()?;
    Ok(Json(json!({ "id": id.to_string() })))
}

/// Reads everything about a project that a template keeps.
fn take(db: &Connection, project_id: i64, with_work: bool, with_pages: bool) -> Result<Value> {
    let rows = |sql: &str| db::rows(db, sql, [project_id]);
    let sql = "SELECT working_hours, is_safe_on, card_colours FROM projects WHERE id = ?";
    let mut contents = db::row(db, sql, [project_id])?.ok_or_else(|| not_found("That project"))?;
    for name in ["working_hours", "card_colours"] {
        contents[name] = parsed(&contents[name])?;
    }

    let mut states = rows(
        "SELECT id, name, category, wip_limit, definition_of_done, comes_from, movers, needs
         FROM states WHERE project_id = ? ORDER BY position",
    )?;
    for state in &mut states {
        moves::unpack(state)?;
        // The people will be different, so only admins can move work there until someone chooses.
        state["is_for_admins"] = json!(!state["movers"].is_null());
        state.as_object_mut().map(|state| state.remove("movers"));
    }
    contents["states"] = json!(states);
    contents["labels"] = json!(rows("SELECT id, name, colour FROM labels WHERE project_id = ? ORDER BY id")?);
    contents["types"] = json!(types::types_of(db, project_id)?);
    contents["fields"] = json!(super::fields::fields_of(db, project_id)?);
    let mut templates = rows("SELECT name, details FROM templates WHERE project_id = ? ORDER BY id")?;
    for template in &mut templates {
        template["details"] = parsed(&template["details"])?;
    }
    contents["templates"] = json!(templates);
    let mut rules = rows("SELECT name, event, state_id, type, changes FROM rules WHERE project_id = ? ORDER BY id")?;
    for rule in &mut rules {
        rule["changes"] = parsed(&rule["changes"])?;
    }
    contents["rules"] = json!(rules);
    contents["page_templates"] = json!(rows("SELECT name, body FROM page_templates WHERE project_id = ? ORDER BY id")?);

    if with_pages {
        let mut pages = rows(
            "SELECT id, title, body, (SELECT id FROM live_pages AS parents WHERE parents.id = pages.parent_id) AS parent_id
             FROM live_pages AS pages WHERE project_id = ? ORDER BY position, title COLLATE NOCASE, id",
        )?;
        for page in &mut pages {
            page["body"] = json!(without_files(page["body"].as_str().unwrap_or_default()));
        }
        contents["pages"] = json!(pages);
    }
    if with_work {
        take_work(db, project_id, &mut contents)?;
    }
    Ok(contents)
}

/// Keeps the work that wasn't cancelled, as if none of it had been started.
fn take_work(db: &Connection, project_id: i64, contents: &mut Value) -> Result<()> {
    let mut milestones = db::rows(db, "SELECT id, name, date FROM milestones WHERE project_id = ?", [project_id])?;
    let mut work = db::rows(
        db,
        "SELECT items.id, title, description, type, work_type_id, priority, points, hours, skill_id, milestone_id,
                module_id, start_date, due_date,
                (SELECT id FROM live_items AS parents WHERE parents.id = items.parent_id) AS parent_id,
                (SELECT json_group_array(json_object('id', waits_for_id, 'kind', kind, 'gap', gap))
                 FROM dependencies WHERE item_id = items.id) AS waits_for,
                (SELECT json_group_array(label_id) FROM item_labels WHERE item_id = items.id) AS label_ids
         FROM live_items AS items JOIN states ON states.id = state_id
         WHERE items.project_id = ? AND category <> 'cancelled' ORDER BY rank, items.id",
        [project_id],
    )?;
    if work.len() > MOST_WORK {
        return Err(invalid(format!("This project has more than {MOST_WORK} work items. Save it without its work.")));
    }
    let dates = work.iter().flat_map(|item| [&item["start_date"], &item["due_date"]]);
    let dates = dates.chain(milestones.iter().map(|milestone| &milestone["date"]));
    let first = dates.filter_map(Value::as_str).min().and_then(parse_date);
    let day = |date: &Value| {
        let date = date.as_str().and_then(parse_date);
        json!(first.zip(date).map(|(first, date)| (date - first).num_days()))
    };
    for milestone in &mut milestones {
        milestone["day"] = day(&milestone["date"]);
        milestone.as_object_mut().map(|milestone| milestone.remove("date"));
    }
    for item in &mut work {
        let id = item["id"].as_i64().unwrap_or_default();
        item["start_day"] = day(&item["start_date"]);
        item["due_day"] = day(&item["due_date"]);
        item["description"] = json!(without_files(item["description"].as_str().unwrap_or_default()));
        for name in ["waits_for", "label_ids"] {
            item[name] = parsed(&item[name])?;
        }
        item["field_values"] = Value::Object(super::fields::values_of(db, id)?);
        for list in checklists::LISTS {
            let lines = db
                .prepare_cached(
                    "SELECT text FROM checklist_lines WHERE item_id = ? AND list = ? ORDER BY position, id",
                )?
                .query_map(params![id, list], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            item[list] = json!(lines);
        }
        if let Some(item) = item.as_object_mut() {
            item.retain(|name, value| name != "start_date" && name != "due_date" && !value.is_null());
        }
    }
    contents["milestones"] = json!(milestones);
    contents["modules"] =
        json!(db::rows(db, "SELECT id, name, description FROM modules WHERE project_id = ?", [project_id])?);
    contents["work"] = json!(work);
    Ok(())
}

/// Leaves the name of each picture and file where it was, as templates don't keep the files themselves.
fn without_files(text: &str) -> String {
    const ADDRESS: &str = "](/api/attachments/";
    let mut kept = String::new();
    let mut rest = text;
    while let Some(middle) = rest.find(ADDRESS) {
        let (before, after) = rest.split_at(middle);
        let Some((open, close)) = before.rfind('[').zip(after.find(')')) else { break };
        kept.push_str(before[..open].strip_suffix('!').unwrap_or(&before[..open]));
        kept.push_str(&before[open + 1..]);
        rest = &after[close + 1..];
    }
    kept + rest
}

// Starting a project from a template

/// Finds a template's contents from a ready-made template's word, or the id of a saved one.
pub fn find(db: &Connection, chosen: &str) -> Result<Value> {
    if let Some((_, contents)) = READY_MADE.iter().find(|(word, _)| *word == chosen) {
        return serde_json::from_str(contents).map_err(internal);
    }
    let stored: Option<String> =
        db::value(db, "SELECT contents FROM project_templates WHERE id = ?", [chosen.parse::<i64>().ok()])?;
    parsed(&json!(stored.ok_or_else(|| not_found("That template"))?))
}

/// What each part of the template became in the new project.
#[derive(Default)]
struct Ids(HashMap<(&'static str, i64), i64>);

impl Ids {
    fn add(&mut self, kind: &'static str, old: &Value, new: i64) {
        self.0.extend(old.as_i64().map(|old| ((kind, old), new)));
    }

    fn get(&self, kind: &'static str, old: &Value) -> Option<i64> {
        self.0.get(&(kind, old.as_i64()?)).copied()
    }

    /// A type is a word such as "bug", or the id of one of the project's own.
    fn type_name(&self, old: &Value) -> Option<String> {
        let name = old.as_str()?;
        match name.parse::<i64>() {
            Ok(id) => self.get("type", &json!(id)).map(|id| id.to_string()),
            Err(_) => Some(name.to_owned()),
        }
    }

    /// Changes the ids in the details of a work item, leaving out the ones that only suited the old project.
    fn details(&self, old: &Map<String, Value>) -> Map<String, Value> {
        let mut new = Map::new();
        for (name, value) in old {
            let value = match name.as_str() {
                "state_id" => self.get("state", value).map(Value::from),
                "milestone_id" => self.get("milestone", value).map(Value::from),
                "module_id" => self.get("module", value).map(Value::from),
                "work_type_id" => self.get("type", value).map(Value::from),
                "label_ids" => {
                    let labels = value.as_array().into_iter().flatten();
                    Some(labels.filter_map(|label| self.get("label", label)).collect())
                }
                "field_values" => {
                    let values = value.as_object().into_iter().flatten().filter_map(|(field, value)| {
                        let old_field: i64 = field.parse().ok()?;
                        let field = self.get("field", &json!(old_field))?;
                        // For a choice, the value is the id of one of its options.
                        let is_choice = self.0.contains_key(&("choice field", old_field));
                        let value = if is_choice { json!(self.get("option", value)?) } else { value.clone() };
                        Some((field.to_string(), value))
                    });
                    Some(Value::Object(values.collect()))
                }
                "team_id" | "assignee_id" => None,
                _ => Some(value.clone()),
            };
            new.extend(value.map(|value| (name.clone(), value)));
        }
        new
    }
}

/// Fills a new project, which has no columns yet, with what is in a template.
pub fn fill(db: &Connection, user: &User, project_id: i64, contents: &Value, starts_on: NaiveDate) -> Result<()> {
    let mut ids = Ids::default();
    for name in ["working_hours", "is_safe_on", "card_colours"] {
        let value = match &contents[name] {
            Value::Null => continue,
            Value::Bool(value) => i64::from(*value).to_string(),
            value => value.to_string(),
        };
        db.execute(&format!("UPDATE projects SET {name} = ? WHERE id = ?"), params![value, project_id])?;
    }
    fill_settings(db, project_id, contents, &mut ids)?;

    let date = |day: &Value| day.as_u64().map(|day| (starts_on + Days::new(day)).to_string());
    for milestone in list_in(contents, "milestones") {
        db.execute(
            "INSERT INTO milestones (project_id, name, date, is_reached) VALUES (?, ?, ?, 0)",
            params![project_id, milestone["name"].as_str(), date(&milestone["day"])],
        )?;
        ids.add("milestone", &milestone["id"], db.last_insert_rowid());
    }
    for module in list_in(contents, "modules") {
        db.execute(
            "INSERT INTO modules (project_id, name, description) VALUES (?, ?, ?)",
            params![project_id, module["name"].as_str(), module["description"].as_str()],
        )?;
        ids.add("module", &module["id"], db.last_insert_rowid());
    }
    fill_work(db, user, project_id, contents, &mut ids, date)?;

    // A page can come before the one it goes under, so the pages are put in the tree once they are all there.
    for page in list_in(contents, "pages") {
        let [title, body] = ["title", "body"].map(|name| page[name].as_str().unwrap_or_default());
        ids.add("page", &page["id"], pages::insert(db, user, project_id, title, body)?);
    }
    for page in list_in(contents, "pages") {
        if let Some((page, parent)) = ids.get("page", &page["id"]).zip(ids.get("page", &page["parent_id"])) {
            pages::put_under(db, project_id, page, parent)?;
        }
    }

    for template in list_in(contents, "templates") {
        let details = ids.details(template["details"].as_object().unwrap_or(&Map::new()));
        db.execute(
            "INSERT INTO templates (project_id, name, details) VALUES (?, ?, ?)",
            params![project_id, template["name"].as_str(), json!(details).to_string()],
        )?;
    }
    for template in list_in(contents, "page_templates") {
        db.execute(
            "INSERT INTO page_templates (project_id, name, body) VALUES (?, ?, ?)",
            params![project_id, template["name"].as_str(), template["body"].as_str()],
        )?;
    }
    for rule in list_in(contents, "rules") {
        fill_rule(db, project_id, rule, &ids)?;
    }
    Ok(())
}

/// Adds the columns, labels, types of work and fields.
fn fill_settings(db: &Connection, project_id: i64, contents: &Value, ids: &mut Ids) -> Result<()> {
    for (position, state) in list_in(contents, "states").iter().enumerate() {
        db.execute(
            "INSERT INTO states (project_id, name, category, position, wip_limit, definition_of_done, movers)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![
                project_id,
                state["name"].as_str(),
                state["category"].as_str(),
                position as i64,
                state["wip_limit"].as_i64(),
                state["definition_of_done"].as_str().unwrap_or_default(),
                (state["is_for_admins"] == true).then_some("[]"),
            ],
        )?;
        ids.add("state", &state["id"], db.last_insert_rowid());
    }
    for label in list_in(contents, "labels") {
        db.execute(
            "INSERT INTO labels (project_id, name, colour) VALUES (?, ?, ?)",
            params![project_id, label["name"].as_str(), label["colour"].as_str()],
        )?;
        ids.add("label", &label["id"], db.last_insert_rowid());
    }
    for kind in list_in(contents, "types") {
        let [name, base, icon, colour] = ["name", "base", "icon", "colour"].map(|name| kind[name].as_str());
        db.execute(
            "INSERT INTO work_types (project_id, name, base, icon, colour) VALUES (?, ?, ?, ?, ?)",
            params![project_id, name, base, icon, colour],
        )?;
        ids.add("type", &kind["id"], db.last_insert_rowid());
    }
    for (position, field) in list_in(contents, "fields").iter().enumerate() {
        let shown_on: Vec<String> = list_in(field, "shown_on").iter().filter_map(|name| ids.type_name(name)).collect();
        db.execute(
            "INSERT INTO fields (project_id, name, kind, position, shown_on) VALUES (?, ?, ?, ?, ?)",
            params![
                project_id,
                field["name"].as_str(),
                field["kind"].as_str(),
                position as i64,
                json!(shown_on).to_string()
            ],
        )?;
        let id = db.last_insert_rowid();
        ids.add("field", &field["id"], id);
        if field["kind"] == "choice" {
            ids.add("choice field", &field["id"], id);
        }
        for option in list_in(field, "options") {
            db.execute(
                "INSERT INTO field_options (field_id, name) VALUES (?, ?)",
                params![id, option["name"].as_str()],
            )?;
            ids.add("option", &option["id"], db.last_insert_rowid());
        }
    }
    // Limits on moving work name other columns and fields, so they come last.
    for state in list_in(contents, "states") {
        let comes_from = state["comes_from"].as_array().map(|columns| {
            let columns: Vec<i64> = columns.iter().filter_map(|column| ids.get("state", column)).collect();
            json!(columns).to_string()
        });
        let needs = list_in(state, "needs").iter().filter_map(Value::as_str).filter_map(|need| {
            match need.strip_prefix("field:").map(|id| id.parse::<i64>()) {
                Some(Ok(id)) => ids.get("field", &json!(id)).map(|id| format!("field:{id}")),
                _ => Some(need.to_owned()),
            }
        });
        db.execute(
            "UPDATE states SET comes_from = ?, needs = ? WHERE id = ?",
            params![comes_from, json!(needs.collect::<Vec<_>>()).to_string(), ids.get("state", &state["id"])],
        )?;
    }
    Ok(())
}

fn fill_work(
    db: &Connection,
    user: &User,
    project_id: i64,
    contents: &Value,
    ids: &mut Ids,
    date: impl Fn(&Value) -> Option<String>,
) -> Result<()> {
    let work = list_in(contents, "work");
    for item in work {
        let mut fields = ids.details(item.as_object().unwrap_or(&Map::new()));
        let title = fields.remove("title").unwrap_or_default();
        for name in ["id", "parent_id", "waits_for", "start_day", "due_day"] {
            fields.remove(name);
        }
        fields.extend(date(&item["start_day"]).map(|day| ("start_date".to_owned(), json!(day))));
        fields.extend(date(&item["due_day"]).map(|day| ("due_date".to_owned(), json!(day))));
        // A skill may have been deleted since the template was saved.
        if let Some(skill) = fields.get("skill_id")
            && !db::exists(db, "SELECT 1 FROM skills WHERE id = ?", [skill.as_i64()])?
        {
            fields.remove("skill_id");
        }
        let id = items::insert_imported(db, user, project_id, title.as_str().unwrap_or_default(), fields)?;
        ids.add("item", &item["id"], id);
    }
    for item in work {
        let id = ids.get("item", &item["id"]);
        if let Some(parent) = ids.get("item", &item["parent_id"]) {
            db.execute("UPDATE items SET parent_id = ? WHERE id = ?", params![parent, id])?;
        }
        for wait in list_in(item, "waits_for") {
            // Templates saved before version 1.21 only have the other item's id.
            let Some(other) = ids.get("item", if wait.is_object() { &wait["id"] } else { wait }) else { continue };
            db.execute(
                "INSERT INTO dependencies (item_id, waits_for_id, kind, gap) VALUES (?, ?, ?, ?)",
                params![id, other, wait["kind"].as_str().unwrap_or("finish_start"), wait["gap"].as_i64().unwrap_or(0)],
            )?;
        }
    }
    Ok(())
}

fn fill_rule(db: &Connection, project_id: i64, rule: &Value, ids: &Ids) -> Result<()> {
    let changes = rule["changes"].as_object().into_iter().flatten().filter_map(|(name, value)| {
        let value = match name.as_str() {
            "state_id" => json!(ids.get("state", value)?),
            "label_id" => json!(ids.get("label", value)?),
            // The people will be different.
            "assignee_id" => return None,
            _ => value.clone(),
        };
        Some((name.clone(), value))
    });
    let changes: Map<String, Value> = changes.collect();
    let state = ids.get("state", &rule["state_id"]);
    let for_type = ids.type_name(&rule["type"]);
    if changes.is_empty()
        || (rule["event"] == "moved" && state.is_none())
        || for_type.is_none() != rule["type"].is_null()
    {
        return Ok(());
    }
    rules::insert(db, project_id, rule["name"].as_str(), rule["event"].as_str(), state, for_type, &json!(changes))
}
