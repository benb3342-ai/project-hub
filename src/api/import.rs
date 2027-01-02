//! Bringing in work items from a CSV file made by Excel, Jira, Azure DevOps or Project Hub.
//!
//! The same request does both steps. A preview works out what each row would become and changes
//! nothing. Sending it again with `is_preview` false works it out afresh and saves it.

use std::collections::{BTreeMap, HashMap, HashSet};

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::fields::{self, Field, MOST_NUMBER, MOST_TEXT};
use super::items::{History, change_fields, insert_imported, level};
use super::{sprints, types};
use crate::auth::{Role, User, require_role};
use crate::error::{AppError, Result, invalid};
use crate::spreadsheet::{self, DateOrder};
use crate::{App, db};

pub const MAX_SIZE: usize = 20 * 1024 * 1024;
/// Keeps one import from holding up everyone else for long.
const MOST_ROWS: usize = 5000;
/// How much of a preview to send.
const SAMPLE_ROWS: usize = 8;
const PROBLEMS_SHOWN: usize = 100;
const MOST_DESCRIPTION: usize = 50_000;

/// What a column can hold, and the headings that usually mean it, most likely first.
/// `number` is the item's number in the tool it came from, which rows use to name their parent.
const FIELDS: [(&str, &[&str]); 18] = [
    ("title", &["title", "title 1", "summary", "name", "task", "task name", "subject"]),
    ("type", &["type", "issue type", "work item type"]),
    ("description", &["description", "details", "notes"]),
    ("state_id", &["status", "state"]),
    ("assignee_id", &["assignee", "assigned to", "owner", "person"]),
    ("helper_ids", &["helpers"]),
    ("priority", &["priority"]),
    ("sprint_id", &["sprint", "iteration path", "iteration"]),
    ("team_id", &["team"]),
    ("number", &["number", "issue key", "key", "id", "no.", "no"]),
    ("parent_id", &["parent", "parent key", "parent id", "epic link", "epic"]),
    ("label_ids", &["labels", "label", "tags"]),
    ("points", &["points", "story points", "story point estimate", "effort"]),
    ("hours", &["hours", "original estimate", "estimated hours", "remaining work"]),
    ("skill_id", &["skill needed", "skill"]),
    ("start_date", &["starts", "start date", "start"]),
    ("due_date", &["due", "due date", "target date", "finish date", "end date", "finish", "deadline"]),
    ("is_private", &["private"]),
];

/// Built-in fields that are chosen from a list, so what the file says has to be matched to something.
const MATCHED_FIELDS: [&str; 7] = ["type", "state_id", "assignee_id", "priority", "sprint_id", "team_id", "skill_id"];

const TYPES: [(&str, &[&str]); 5] = [
    ("epic", &["epic", "initiative"]),
    ("feature", &["feature", "new feature", "capability"]),
    ("story", &["story", "user story", "product backlog item", "requirement", "issue", "improvement"]),
    ("bug", &["bug", "defect", "fault"]),
    ("task", &["task", "sub-task", "subtask", "test case"]),
];

/// Azure DevOps numbers its priorities from 1 to 4.
const PRIORITIES: [(&str, &[&str]); 5] = [
    ("urgent", &["urgent", "highest", "critical", "blocker", "1"]),
    ("high", &["high", "major", "2"]),
    ("medium", &["medium", "normal", "3"]),
    ("low", &["low", "lowest", "minor", "trivial", "4"]),
    ("none", &["none", "no priority"]),
];

/// Names other tools give their columns, by the category of ours that they belong in.
const STATES: [(&str, &[&str]); 5] = [
    ("backlog", &["backlog", "new", "proposed"]),
    ("todo", &["to do", "todo", "open", "approved", "ready", "selected for development", "reopened", "not started"]),
    ("in_progress", &["in progress", "active", "doing", "committed", "in review", "in test", "testing", "started"]),
    ("done", &["done", "closed", "completed", "complete", "resolved", "finished"]),
    ("cancelled", &["cancelled", "canceled", "removed", "won't do", "rejected", "cut"]),
];

const LABEL_COLOURS: [&str; 6] = ["#2f6fc4", "#2e7d46", "#a86200", "#7a4fc0", "#b3261e", "#2f6b5e"];

#[derive(Deserialize)]
pub struct Import {
    /// Everything in the file.
    text: String,
    is_preview: bool,
    /// Which of the file's columns holds each field. Leave out to work it out from the headings.
    columns: Option<HashMap<String, Option<usize>>>,
    /// For each matched field, what someone chose for a value in the file: a number or word that
    /// the field accepts, "new" to make a sprint, or null for nothing. Values are in lower case.
    #[serde(default)]
    choices: HashMap<String, HashMap<String, Value>>,
    /// Whether 03/04/2027 is in April. Leave out to work it out from the other dates.
    is_day_first: Option<bool>,
    /// "hours", "minutes" or "seconds". Leave out to work it out from the headings.
    hours_in: Option<String>,
    /// Adds each item's number in the other tool to its description, so people can still search for it.
    #[serde(default)]
    keep_numbers: bool,
}

pub async fn import(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(import): Json<Import>,
) -> Result<Json<Value>> {
    if import.is_preview {
        let db = app.read();
        require_role(&db, &user, project_id, Role::Member)?;
        return Ok(Json(Plan::new(&db, project_id, &import)?.preview()));
    }
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Member)?;
    let plan = Plan::new(&tx, project_id, &import)?;
    if plan.items.is_empty() {
        return Err(invalid("There is nothing to import. Choose the column that holds the titles."));
    }
    plan.save(&tx, &user, project_id)?;
    tx.commit()?;
    Ok(Json(json!({ "created": plan.items.len() })))
}

// The file

/// One of the file's columns. Jira repeats a heading when something has several values,
/// and Azure DevOps uses "Title 1", "Title 2" and so on to show what is inside what.
struct Column {
    name: String,
    heading: String,
    cells: Vec<usize>,
    is_levels: bool,
}

struct Sheet {
    columns: Vec<Column>,
    /// Each row with the number Excel shows beside it. Blank rows are left out.
    rows: Vec<(usize, Vec<String>)>,
}

/// A heading in lower case, without what Jira and our own export add to some of them.
fn tidy_heading(name: &str) -> String {
    let name = name.to_lowercase();
    let inner = name.strip_prefix("custom field (").and_then(|rest| rest.strip_suffix(')'));
    inner.unwrap_or(&name).trim().to_owned()
}

impl Sheet {
    fn read(text: &str) -> Result<Sheet> {
        let rows = spreadsheet::read(text).map_err(|_| invalid("That doesn't look like a CSV file."))?;
        let mut rows = rows.into_iter().enumerate().map(|(index, row)| (index + 1, row));
        let (_, headings) = rows.next().ok_or_else(|| invalid("That file is empty."))?;
        let rows: Vec<_> = rows.filter(|(_, row)| row.iter().any(|cell| !cell.is_empty())).collect();
        if rows.is_empty() {
            return Err(invalid("That file needs a row of headings, with at least one row of work under it."));
        }
        if rows.len() > MOST_ROWS {
            return Err(invalid(format!("Import at most {MOST_ROWS} rows at once. This file has {}.", rows.len())));
        }

        let mut columns: Vec<Column> = Vec::new();
        for (index, name) in headings.iter().enumerate() {
            let heading = tidy_heading(name);
            let level = heading.strip_prefix("title ").filter(|level| level.parse::<u8>().is_ok());
            let same = columns.iter_mut().find(|column| match level {
                Some(_) => column.is_levels,
                None => !heading.is_empty() && column.heading == heading,
            });
            if let Some(column) = same {
                column.cells.push(index);
                if let Some(level) = level {
                    column.name = format!("Title 1 to {level}");
                }
                continue;
            }
            let name = if name.is_empty() { format!("Column {}", index + 1) } else { name.clone() };
            let is_levels = level.is_some();
            columns.push(Column { name, heading, cells: vec![index], is_levels });
        }
        // Jira's files have dozens of columns that nobody has filled in.
        columns.retain(|column| rows.iter().any(|(_, row)| column.values(row).next().is_some()));
        Ok(Sheet { columns, rows })
    }

    fn column(&self, heading: &str) -> Option<&Column> {
        self.columns.iter().find(|column| column.heading == heading)
    }

    /// Finds the column for each field from the headings.
    fn guess_columns(&self, own_fields: &[Field]) -> HashMap<String, Option<usize>> {
        let find = |name: &str| self.columns.iter().position(|column| column.heading == name);
        // The project's own fields come first, so that one called Owner isn't taken for the assignee.
        let mut columns: HashMap<String, Option<usize>> =
            own_fields.iter().map(|field| (field.code(), find(&field.name.to_lowercase()))).collect();
        let taken: HashSet<usize> = columns.values().flatten().copied().collect();
        for (field, names) in FIELDS {
            let found = names.iter().filter_map(|name| find(name)).find(|index| !taken.contains(index));
            columns.insert(field.to_owned(), found);
        }
        columns
    }
}

impl Column {
    /// What a row has in this column, leaving out blanks.
    fn values<'a>(&'a self, row: &'a [String]) -> impl DoubleEndedIterator<Item = &'a str> {
        self.cells.iter().filter_map(|index| row.get(*index)).map(String::as_str).filter(|value| !value.is_empty())
    }
}

// What is already in the project

struct Sprint {
    id: i64,
    name: String,
    team_id: i64,
}

struct Project {
    /// Each of these is a name and what to store for it.
    names: HashMap<String, Vec<(String, Value)>>,
    fields: Vec<Field>,
    /// The name and base of each of the project's own types of work, by its id.
    types: HashMap<i64, (String, String)>,
    /// The id and category of each board column, in order.
    states: Vec<(i64, String)>,
    sprints: Vec<Sprint>,
    first_team: i64,
    labels: HashMap<String, i64>,
    /// Each work item's id and type, by its number and by its title, in lower case.
    items_by_key: HashMap<String, (i64, String)>,
    items_by_title: HashMap<String, (i64, String)>,
}

impl Project {
    fn load(db: &Connection, id: i64) -> Result<Project> {
        let list = |sql: &str| -> Result<Vec<(i64, String)>> {
            let mut statement = db.prepare(sql)?;
            let rows = statement.query_map([id], |row| Ok((row.get(0)?, row.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        };
        let named = |rows: &[(i64, String)]| rows.iter().map(|(id, name)| (name.clone(), json!(id))).collect();
        // The same people as the assignee list shows. Each can be named by email address too.
        let people = "JOIN memberships ON user_id = users.id WHERE project_id = ? AND role <> 'viewer' AND is_active";
        let mut assignees = list(&format!("SELECT users.id, name FROM users {people} ORDER BY users.id"))?;
        assignees.extend(list(&format!("SELECT users.id, email FROM users {people}"))?);
        let teams = list("SELECT id, name FROM teams WHERE project_id = ? ORDER BY id")?;
        let mut names = HashMap::from([
            (
                "state_id".to_owned(),
                named(&list("SELECT id, name FROM states WHERE project_id = ? ORDER BY position")?),
            ),
            ("assignee_id".to_owned(), named(&assignees)),
            ("team_id".to_owned(), named(&teams)),
            ("skill_id".to_owned(), named(&list("SELECT id, name FROM skills WHERE ? IS NOT NULL")?)),
        ]);
        let named_rows = |rows: Vec<Value>| -> Vec<(String, Value)> {
            rows.into_iter()
                .map(|row| (row["name"].as_str().unwrap_or_default().to_owned(), row["id"].clone()))
                .collect()
        };
        let own_types = types::types_of(db, id)?;
        let text = |row: &Value, name: &str| row[name].as_str().unwrap_or_default().to_owned();
        let types = own_types
            .iter()
            .map(|row| (row["id"].as_i64().unwrap_or_default(), (text(row, "name"), text(row, "base"))))
            .collect();
        names.insert("type".to_owned(), named_rows(own_types));
        let fields = fields::list(db, id)?;
        for field in fields.iter().filter(|field| field.kind == "choice") {
            names.insert(field.code(), named_rows(fields::options_of(db, field.id)?));
        }
        let sprints = db
            .prepare(
                "SELECT id, name, team_id FROM sprints WHERE project_id = ? AND status <> 'completed' ORDER BY id",
            )?
            .query_map([id], |row| Ok(Sprint { id: row.get(0)?, name: row.get(1)?, team_id: row.get(2)? }))?
            .collect::<rusqlite::Result<_>>()?;
        let labels = list("SELECT id, name FROM labels WHERE project_id = ?")?;
        let (mut items_by_key, mut items_by_title) = (HashMap::new(), HashMap::new());
        for item in db::rows(
            db,
            "SELECT items.id, type, title, key || '-' || number AS key
             FROM live_items AS items JOIN projects ON projects.id = project_id WHERE project_id = ? ORDER BY items.id DESC",
            [id],
        )? {
            let text = |name: &str| item[name].as_str().unwrap_or_default().to_lowercase();
            let found = (item["id"].as_i64().unwrap_or_default(), text("type"));
            items_by_key.insert(text("key"), found.clone());
            items_by_title.insert(text("title"), found);
        }
        Ok(Project {
            names,
            fields,
            types,
            states: list("SELECT id, category FROM states WHERE project_id = ? ORDER BY position")?,
            sprints,
            first_team: teams.first().map(|(id, _)| *id).unwrap_or_default(),
            labels: labels.into_iter().map(|(id, name)| (name.to_lowercase(), id)).collect(),
            items_by_key,
            items_by_title,
        })
    }

    /// The best match for a value, and whether it is the very same name.
    fn suggest(&self, field: &str, value: &str) -> (Value, bool) {
        let value = value.to_lowercase();
        let value = value.as_str();
        let in_words = |words: &[(&'static str, &[&str])]| {
            words.iter().find(|(_, names)| names.contains(&value)).map(|(word, _)| *word)
        };
        let in_names = |name: &str| {
            let names = self.names.get(field)?;
            names.iter().find(|(other, _)| other.to_lowercase() == name).map(|(_, stored)| stored.clone())
        };
        match field {
            "type" => match in_names(value) {
                Some(id) => (id, true),
                None => in_words(&TYPES).map_or((json!("story"), false), |word| (json!(word), word == value)),
            },
            "priority" => in_words(&PRIORITIES).map_or((json!("none"), false), |word| (json!(word), word == value)),
            "state_id" => {
                if let Some(id) = in_names(value) {
                    return (id, true);
                }
                let of = |wanted: &str| self.states.iter().find(|(_, category)| category == wanted).map(|(id, _)| *id);
                let same = in_words(&STATES).and_then(of);
                let first_open =
                    || self.states.iter().find(|(_, category)| category != "done" && category != "cancelled");
                (json!(same.or_else(|| first_open().map(|(id, _)| *id))), false)
            }
            "sprint_id" => {
                let named = |name: &str| self.sprints.iter().find(|sprint| sprint.name.to_lowercase() == name);
                let found = named(value).or_else(|| named(end_of_path(value)));
                (json!(found.map(|sprint| sprint.id)), found.is_some())
            }
            "assignee_id" => {
                // Azure DevOps writes "Ada Lovelace <ada@example.com>".
                let (name, email) = value.trim_end_matches('>').split_once('<').unwrap_or((value, ""));
                let found = in_names(email.trim()).or_else(|| in_names(name.trim()));
                let is_found = found.is_some();
                (found.unwrap_or_default(), is_found)
            }
            _ => in_names(value).map_or((Value::Null, false), |id| (id, true)),
        }
    }

    /// Several teams can have a sprint with the same name, so prefer the one for this team.
    fn sprint_for_team(&self, sprint_id: i64, team_id: Option<i64>) -> i64 {
        let chosen = self.sprints.iter().find(|sprint| sprint.id == sprint_id);
        let same = self
            .sprints
            .iter()
            .find(|sprint| Some(sprint.team_id) == team_id && chosen.is_some_and(|chosen| chosen.name == sprint.name));
        same.map_or(sprint_id, |sprint| sprint.id)
    }
}

/// Azure DevOps writes a sprint as "Project\Release 1\Sprint 3".
fn end_of_path(name: &str) -> &str {
    name.rsplit('\\').next().unwrap_or(name)
}

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

// Working out what each row becomes

#[derive(Clone, Copy)]
enum Parent {
    /// Another of the new items, by its place in the plan.
    New(usize),
    Existing(i64),
}

/// A work item that is ready to save.
struct NewItem {
    row: usize,
    title: String,
    /// What `items::insert` accepts, apart from the labels, parent and any new sprint.
    fields: Map<String, Value>,
    /// What to call its type in a message.
    type_name: String,
    labels: Vec<String>,
    /// The name and team of a sprint to make.
    new_sprint: Option<(String, i64)>,
    parent: Option<Parent>,
    /// What the file calls the parent.
    parent_name: String,
}

impl NewItem {
    fn item_type(&self) -> &str {
        self.fields.get("type").and_then(Value::as_str).unwrap_or("story")
    }
}

/// A value in the file that isn't exactly one of ours, and what it will become.
struct Match {
    field: String,
    value: String,
    /// The value in lower case.
    key: String,
    count: usize,
    choice: Value,
}

struct Plan {
    column_names: Vec<String>,
    columns: HashMap<String, Option<usize>>,
    matches: Vec<Match>,
    is_day_first: bool,
    is_date_order_clear: bool,
    hours_in: String,
    items: Vec<NewItem>,
    /// The row and what is wrong with it. None of these stop the import.
    problems: Vec<(usize, String)>,
    new_labels: Vec<String>,
    labels: HashMap<String, i64>,
    /// How many rows have the number of a work item that is already in the project.
    already_here: usize,
}

impl Plan {
    fn new(db: &Connection, project_id: i64, import: &Import) -> Result<Plan> {
        let sheet = Sheet::read(&import.text)?;
        let project = Project::load(db, project_id)?;
        let columns = import.columns.clone().unwrap_or_else(|| sheet.guess_columns(&project.fields));
        if columns.values().flatten().any(|index| *index >= sheet.columns.len()) {
            return Err(invalid("That file doesn't have all of those columns. Choose it again."));
        }
        let column = |field: &str| columns.get(field).copied().flatten().map(|index| &sheet.columns[index]);

        let own_dates = project.fields.iter().filter(|field| field.kind == "date").map(Field::code);
        let dates = ["start_date".to_owned(), "due_date".to_owned()].into_iter().chain(own_dates);
        let dates = dates.filter_map(|field| column(&field));
        let orders: HashSet<_> = dates
            .flat_map(|column| sheet.rows.iter().filter_map(|(_, row)| column.values(row).next()))
            .filter_map(spreadsheet::date_order)
            .map(|order| order as u8)
            .collect();
        let has = |order: DateOrder| orders.contains(&(order as u8));
        let is_date_order_clear = orders.is_empty() || (has(DateOrder::DayFirst) != has(DateOrder::MonthFirst));
        let is_day_first = import.is_day_first.unwrap_or(!has(DateOrder::MonthFirst) || has(DateOrder::DayFirst));

        // Jira exports its estimates in seconds.
        let is_jira = sheet.column("issue key").is_some();
        let is_in_seconds = is_jira && column("hours").is_some_and(|column| column.heading.ends_with("estimate"));
        let hours_in = import.hours_in.clone().unwrap_or(if is_in_seconds { "seconds" } else { "hours" }.to_owned());

        let mut plan = Plan {
            column_names: sheet.columns.iter().map(|column| column.name.clone()).collect(),
            columns: columns.clone(),
            matches: Vec::new(),
            is_day_first,
            is_date_order_clear,
            hours_in,
            items: Vec::new(),
            problems: Vec::new(),
            new_labels: Vec::new(),
            labels: project.labels.clone(),
            already_here: 0,
        };
        let Some(titles) = column("title") else { return Ok(plan) };
        plan.match_values(&sheet, &project, import, column);

        // Where each new item is in the plan, by everything another row might call it.
        let (mut by_number, mut by_title) = (HashMap::new(), HashMap::new());
        // For "Title 1", "Title 2" and so on, the last item at each level so far.
        let mut latest: Vec<Option<usize>> = vec![None; titles.cells.len()];
        for (row_number, row) in &sheet.rows {
            let Some(title) = titles.values(row).next() else {
                plan.problems.push((*row_number, "There is no title, so this row is left out.".into()));
                continue;
            };
            let place = plan.items.len();
            let number = column("number").and_then(|column| column.values(row).next());
            // Jira names a parent by either its key or its internal number.
            let other_number = sheet.column("issue id").and_then(|column| column.values(row).next());
            for name in [number, other_number].into_iter().flatten() {
                by_number.entry(name.to_lowercase()).or_insert(place);
                plan.already_here += usize::from(project.items_by_key.contains_key(&name.to_lowercase()));
            }
            by_title.entry(title.to_lowercase()).or_insert(place);

            let mut item = plan.read_row(&sheet, &project, import, *row_number, row, title, column);
            if titles.is_levels {
                let level = titles.cells.iter().position(|index| row.get(*index).is_some_and(|cell| !cell.is_empty()));
                let level = level.unwrap_or_default();
                item.parent = latest[..level].iter().rev().find_map(|above| *above).map(Parent::New);
                latest[level] = Some(place);
                latest[level + 1..].fill(None);
            }
            plan.items.push(item);
        }
        plan.find_parents(&project, &by_number, &by_title);
        Ok(plan)
    }

    /// Lists the values that need matching, with what someone chose or else the best guess.
    fn match_values<'a>(
        &mut self,
        sheet: &'a Sheet,
        project: &Project,
        import: &Import,
        column: impl Fn(&str) -> Option<&'a Column>,
    ) {
        let own = project.fields.iter().filter(|field| field.kind == "choice").map(Field::code);
        for field in MATCHED_FIELDS.into_iter().map(str::to_owned).chain(own) {
            let field = field.as_str();
            let Some(column) = column(field) else { continue };
            let mut found: BTreeMap<String, (String, usize)> = BTreeMap::new();
            for value in sheet.rows.iter().filter_map(|(_, row)| one_value(field, column, row)) {
                found.entry(value.to_lowercase()).or_insert_with(|| (value.to_owned(), 0)).1 += 1;
            }
            for (key, (value, count)) in found {
                let (suggestion, is_same) = project.suggest(field, &value);
                if is_same {
                    continue;
                }
                let chosen = import.choices.get(field).and_then(|choices| choices.get(&key));
                let choice = chosen.cloned().unwrap_or(suggestion);
                self.matches.push(Match { field: field.to_owned(), value, key, count, choice });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn read_row<'a>(
        &mut self,
        sheet: &'a Sheet,
        project: &Project,
        import: &Import,
        row_number: usize,
        row: &'a [String],
        title: &str,
        column: impl Fn(&str) -> Option<&'a Column>,
    ) -> NewItem {
        let value = |field: &str| column(field).and_then(|column| one_value(field, column, row));
        let mut problem = |text: String| self.problems.push((row_number, text));
        let mut fields = Map::new();
        if title.chars().count() > 300 {
            problem("The title is over 300 characters, so the end is cut off.".into());
        }

        for (field, name) in [("points", "Points"), ("hours", "Hours")] {
            let Some(text) = value(field) else { continue };
            let size = match self.hours_in.as_str() {
                _ if field == "points" => 1.0,
                "seconds" => 3600.0,
                "minutes" => 60.0,
                _ => 1.0,
            };
            match spreadsheet::parse_number(text).map(|number| number / size) {
                Some(number) if (0.0..=100_000.0).contains(&number) => {
                    fields.insert(field.into(), json!(spreadsheet::round(number)));
                }
                _ => problem(format!("“{}” isn't a number we can use, so {name} is left empty.", cut(text, 40))),
            }
        }
        for (field, name) in [("start_date", "Starts"), ("due_date", "Due")] {
            let Some(text) = value(field) else { continue };
            match spreadsheet::parse_date(text, self.is_day_first) {
                Some(day) => _ = fields.insert(field.into(), json!(day.to_string())),
                None => problem(format!("“{}” isn't a date we recognise, so {name} is left empty.", cut(text, 40))),
            }
        }
        if let (Some(start), Some(due)) = (fields.get("start_date"), fields.get("due_date"))
            && start.as_str() > due.as_str()
        {
            problem("It starts after it is due, so Starts is left empty.".into());
            fields.remove("start_date");
        }

        let mut helpers = Vec::new();
        for name in value("helper_ids").unwrap_or_default().split(';').map(str::trim).filter(|name| !name.is_empty()) {
            match project.suggest("assignee_id", name) {
                (helper, true) => helpers.push(helper),
                _ => {
                    problem(format!("{} can't be given work in this project, so they aren't a helper.", cut(name, 60)))
                }
            }
        }
        fields.insert("helper_ids".into(), json!(helpers));
        // Anything but a clear no keeps it private, as that is the safer mistake.
        let is_private = value("is_private").is_some_and(|text| !is_no(text));
        fields.insert("is_private".into(), json!(is_private));

        let mut own_values = Map::new();
        for field in &project.fields {
            let Some(text) = value(&field.code()) else { continue };
            let found = match field.kind.as_str() {
                "text" => {
                    if text.chars().count() > MOST_TEXT {
                        problem(format!("{} is over {MOST_TEXT} characters, so the end is cut off.", field.name));
                    }
                    Some(json!(cut(text, MOST_TEXT)))
                }
                "number" => spreadsheet::parse_number(text)
                    .filter(|number| number.abs() <= MOST_NUMBER)
                    .map(|number| json!(number)),
                "date" => spreadsheet::parse_date(text, self.is_day_first).map(|day| json!(day.to_string())),
                "checkbox" => match text.to_lowercase().as_str() {
                    "yes" | "y" | "true" | "1" | "x" | "on" => Some(json!(true)),
                    _ if is_no(text) => Some(json!(false)),
                    _ => None,
                },
                // Choices are matched up below.
                _ => continue,
            };
            match found {
                Some(found) => _ = own_values.insert(field.id.to_string(), found),
                None => {
                    let wanted = match field.kind.as_str() {
                        "number" => "a number we can use",
                        "date" => "a date we recognise",
                        _ => "yes or no",
                    };
                    problem(format!("“{}” isn't {wanted}, so {} is left empty.", cut(text, 40), field.name));
                }
            }
        }

        let mut description = value("description").unwrap_or_default().to_owned();
        let is_from_devops = sheet.column("work item type").is_some();
        if is_from_devops && (description.contains("</") || description.contains("<br")) {
            description = spreadsheet::from_html(&description);
        }
        if description.chars().count() > MOST_DESCRIPTION {
            problem(format!("The description is over {MOST_DESCRIPTION} characters, so the end is cut off."));
            description = cut(&description, MOST_DESCRIPTION);
        }
        if let Some(number) = value("number").filter(|_| import.keep_numbers) {
            let space = if description.is_empty() { "" } else { "\n\n" };
            description += &format!("{space}Number before import: {}", cut(number, 100));
        }
        fields.insert("description".into(), json!(description));

        let choice_for = |field: &str, value: &str| {
            let key = value.to_lowercase();
            let found = self.matches.iter().find(|found| found.field == field && found.key == key);
            found.map_or_else(|| project.suggest(field, value).0, |found| found.choice.clone())
        };
        for field in project.fields.iter().filter(|field| field.kind == "choice") {
            if let Some(value) = value(&field.code()) {
                own_values.insert(field.id.to_string(), choice_for(&field.code(), value));
            }
        }
        if !own_values.is_empty() {
            fields.insert("field_values".into(), Value::Object(own_values));
        }
        let mut new_sprint = None;
        for field in MATCHED_FIELDS {
            let Some(value) = value(field) else { continue };
            let choice = choice_for(field, value);
            if field == "sprint_id" && choice == "new" {
                new_sprint = Some(cut(end_of_path(value).trim(), 100));
            } else if field == "type" && choice.is_number() {
                fields.insert("work_type_id".into(), choice);
            } else if !choice.is_null() {
                fields.insert(field.into(), choice);
            }
        }
        let own_type = fields.get("work_type_id").and_then(Value::as_i64).and_then(|id| project.types.get(&id));
        if let Some((_, base)) = own_type {
            fields.insert("type".into(), json!(base));
        }
        let built_in = fields.get("type").and_then(Value::as_str).unwrap_or("story");
        let type_name = own_type.map_or(built_in, |(name, _)| name).to_owned();
        let team_id = fields.get("team_id").and_then(Value::as_i64);
        if let Some(sprint_id) = fields.get("sprint_id").and_then(Value::as_i64) {
            fields.insert("sprint_id".into(), json!(project.sprint_for_team(sprint_id, team_id)));
        }

        let mut labels: Vec<String> = Vec::new();
        for cell in column("label_ids").into_iter().flat_map(|column| column.values(row)) {
            let is_one = self.labels.contains_key(&cell.to_lowercase());
            let separator = if is_one {
                '\0'
            } else if cell.contains(';') {
                ';'
            } else {
                ','
            };
            for name in cell.split(separator).map(|name| cut(name.trim(), 50)).filter(|name| !name.is_empty()) {
                let lower = name.to_lowercase();
                let is_known = self.labels.contains_key(&lower);
                if !is_known && !self.new_labels.iter().any(|label| label.to_lowercase() == lower) {
                    self.new_labels.push(name);
                }
                labels.push(lower);
            }
        }

        // Older Jira files name the parent of a sub-task in one column and a story's epic in another.
        let epic = || sheet.column("epic link").filter(|_| column("parent_id").is_some())?.values(row).next();
        NewItem {
            row: row_number,
            title: cut(title, 300),
            fields,
            type_name,
            labels,
            new_sprint: new_sprint.map(|name| (name, team_id.unwrap_or(project.first_team))),
            parent: None,
            parent_name: value("parent_id").or_else(epic).unwrap_or_default().to_owned(),
        }
    }

    /// Finds each parent in the file or the project, and checks that it can hold the item.
    fn find_parents(
        &mut self,
        project: &Project,
        by_number: &HashMap<String, usize>,
        by_title: &HashMap<String, usize>,
    ) {
        for place in 0..self.items.len() {
            let item = &self.items[place];
            let name = item.parent_name.to_lowercase();
            let new = |list: &HashMap<String, usize>| list.get(&name).map(|other| Parent::New(*other));
            let existing = |list: &HashMap<String, (i64, String)>| list.get(&name).map(|(id, _)| Parent::Existing(*id));
            let found = item.parent.filter(|_| name.is_empty()).or_else(|| {
                new(by_number)
                    .or_else(|| existing(&project.items_by_key))
                    .or_else(|| new(by_title))
                    .or_else(|| existing(&project.items_by_title))
            });
            let problem = match found {
                None if name.is_empty() => None,
                None => Some(format!("The parent “{}” wasn't found, so it has none.", cut(&item.parent_name, 60))),
                Some(parent) => {
                    let (parent_type, parent_name) = match parent {
                        Parent::New(other) => (self.items[other].item_type(), self.items[other].type_name.as_str()),
                        Parent::Existing(id) => {
                            let mut items = project.items_by_key.values();
                            let found = items.find(|(other, _)| *other == id).map_or("", |(_, item_type)| item_type);
                            (found, found)
                        }
                    };
                    (level(parent_type) >= level(item.item_type()))
                        .then(|| format!("A {} can't go inside a {parent_name}, so it has no parent.", item.type_name))
                }
            };
            let row = item.row;
            self.items[place].parent = found.filter(|_| problem.is_none());
            self.problems.extend(problem.map(|text| (row, text)));
        }
        self.problems.sort_by_key(|(row, _)| *row);
    }

    fn new_sprints(&self) -> Vec<&(String, i64)> {
        let mut sprints: Vec<&(String, i64)> = Vec::new();
        for sprint in self.items.iter().filter_map(|item| item.new_sprint.as_ref()) {
            if !sprints.contains(&sprint) {
                sprints.push(sprint);
            }
        }
        sprints
    }

    fn preview(&self) -> Value {
        let parent = |item: &NewItem| match item.parent {
            Some(Parent::New(other)) => self.items[other].title.clone(),
            Some(Parent::Existing(_)) => item.parent_name.clone(),
            None => String::new(),
        };
        let sample = self.items.iter().take(SAMPLE_ROWS).map(|item| {
            json!({
                "row": item.row, "title": item.title, "type": item.item_type(),
                "work_type_id": item.fields.get("work_type_id"), "parent": parent(item),
                "state_id": item.fields.get("state_id"), "assignee_id": item.fields.get("assignee_id"),
                "due_date": item.fields.get("due_date"),
            })
        });
        let matches = self.matches.iter().map(|found| {
            json!({
                "field": found.field, "value": found.value, "key": found.key, "count": found.count, "choice": found.choice,
            })
        });
        let problems = self.problems.iter().take(PROBLEMS_SHOWN).map(|(row, text)| json!({ "row": row, "text": text }));
        json!({
            "column_names": self.column_names,
            "columns": self.columns,
            "matches": matches.collect::<Vec<_>>(),
            "is_day_first": self.is_day_first,
            "is_date_order_clear": self.is_date_order_clear,
            "hours_in": self.hours_in,
            "count": self.items.len(),
            "sample": sample.collect::<Vec<_>>(),
            "problems": problems.collect::<Vec<_>>(),
            "problem_count": self.problems.len(),
            "new_labels": self.new_labels,
            "new_sprint_count": self.new_sprints().len(),
            "already_here": self.already_here,
        })
    }

    fn save(&self, db: &Connection, user: &User, project_id: i64) -> Result<()> {
        let mut labels = self.labels.clone();
        for (index, name) in self.new_labels.iter().enumerate() {
            let colour = LABEL_COLOURS[index % LABEL_COLOURS.len()];
            db.execute(
                "INSERT INTO labels (project_id, name, colour) VALUES (?, ?, ?)",
                params![project_id, name, colour],
            )?;
            labels.insert(name.to_lowercase(), db.last_insert_rowid());
        }
        let mut sprint_ids = HashMap::new();
        for sprint in self.new_sprints() {
            db.execute(
                "INSERT INTO sprints (project_id, team_id, name) VALUES (?, ?, ?)",
                params![project_id, sprint.1, sprint.0],
            )?;
            sprint_ids.insert(sprint, db.last_insert_rowid());
        }

        let because_of = |row: usize| {
            move |problem: AppError| AppError {
                message: format!("Nothing was imported, because of row {row}. {}", problem.message),
                ..problem
            }
        };
        let mut ids = Vec::new();
        for item in &self.items {
            let mut fields = item.fields.clone();
            let label_ids: HashSet<i64> = item.labels.iter().filter_map(|name| labels.get(name)).copied().collect();
            fields.insert("label_ids".into(), json!(label_ids));
            if let Some(sprint) = &item.new_sprint {
                fields.insert("sprint_id".into(), json!(sprint_ids[sprint]));
            }
            ids.push(insert_imported(db, user, project_id, &item.title, fields).map_err(because_of(item.row))?);
        }
        // A parent can come after its children in the file, so these wait until everything exists.
        for (item, id) in self.items.iter().zip(&ids) {
            let parent = match item.parent {
                None => continue,
                Some(Parent::New(place)) => ids[place],
                Some(Parent::Existing(parent)) => parent,
            };
            let fields = Map::from_iter([("parent_id".to_owned(), json!(parent))]);
            change_fields(db, user, *id, fields, History::SkipAndTellNobody).map_err(because_of(item.row))?;
        }
        sprints::snapshot_active(db, project_id)
    }
}

fn is_no(text: &str) -> bool {
    ["no", "n", "false", "0", "off"].contains(&text.to_lowercase().as_str())
}

/// What a row says for a field that holds one thing. Jira lists every sprint an item was in, latest last.
fn one_value<'a>(field: &str, column: &'a Column, row: &'a [String]) -> Option<&'a str> {
    let mut values = column.values(row);
    if field == "sprint_id" { values.next_back() } else { values.next() }
}
