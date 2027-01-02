//! Basis of estimate: the tasks in a piece of work, with hours, skills and cost.
//!
//! Estimates show what people are charged at, so viewers can't open them.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::bin::{self, Kind};
use super::estimate_costs::costs;
use super::estimate_versions;
use super::timeline::working_week;
use super::{amount, items, optional_date, required_text};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, conflict, forbidden, invalid, not_found};
use crate::rates::{self, Rate, Rates};
use crate::{App, db};

/// The highest percentage that someone can add for contingency or margin.
const MOST_EXTRA: f64 = 500.0;

fn done() -> Result<Json<Value>> {
    Ok(Json(json!({ "ok": true })))
}

/// Finds an estimate's project, checks the person's role, and says whether it's approved.
pub fn open(db: &Connection, user: &User, id: i64, needed: Role) -> Result<(i64, bool)> {
    let (project_id, approved) = db
        .query_row("SELECT project_id, approved_at IS NOT NULL FROM live_estimates WHERE id = ?", [id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?
        .ok_or_else(|| not_found("That estimate"))?;
    require_role(db, user, project_id, needed)?;
    Ok((project_id, approved))
}

/// Like `open`, for changes that are only allowed before approval.
pub fn open_draft(db: &Connection, user: &User, id: i64) -> Result<()> {
    match open(db, user, id, Role::Member)? {
        (_, false) => Ok(()),
        (_, true) => Err(conflict("This estimate is approved. A project admin can reopen it to make changes.")),
    }
}

pub async fn list(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Member)?;
    Ok(Json(db::rows(
        &db,
        "SELECT id, name, approved_at,
                (SELECT coalesce(sum(quantity * hours_each), 0) FROM estimate_lines WHERE estimate_id = estimates.id) AS hours
         FROM live_estimates AS estimates WHERE project_id = ? ORDER BY id DESC",
        [project_id],
    )?))
}

#[derive(Deserialize)]
pub struct EstimateFields {
    name: String,
    #[serde(default)]
    assumptions: String,
    /// Percentages to add to the cost. Leave either out to keep what it was.
    contingency: Option<f64>,
    margin: Option<f64>,
    /// The day whose rates to use, or null for whenever each task is added. Leave out to keep what it was.
    #[serde(default, deserialize_with = "given")]
    rates_on: Option<Value>,
}

/// Tells null apart from something that was left out.
fn given<'de, D: serde::Deserializer<'de>>(value: D) -> std::result::Result<Option<Value>, D::Error> {
    Value::deserialize(value).map(Some)
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<EstimateFields>,
) -> Result<Json<Value>> {
    let name = required_text(&new.name, "The estimate name", 200)?;
    let db = app.db();
    require_role(&db, &user, project_id, Role::Member)?;
    db.execute(
        &format!(
            "INSERT INTO estimates (project_id, name, assumptions, created_by, created_at) VALUES (?, ?, ?, ?, {})",
            db::NOW
        ),
        params![project_id, name, new.assumptions.trim(), user.id],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

#[derive(Default)]
struct Total {
    hours: f64,
    cost: i64,
}

fn totals(groups: BTreeMap<String, Total>) -> Vec<Value> {
    groups.into_iter().map(|(name, t)| json!({ "name": name, "hours": t.hours, "cost": t.cost })).collect()
}

/// What a line costs, in hundredths. Without a rate we can't say.
pub fn cost(hours: f64, rate_type: &str, rate: Option<i64>, average_day: f64) -> Option<i64> {
    let units = if rate_type == "day" { hours / average_day } else { hours };
    rate.map(|rate| (units * rate as f64).round() as i64)
}

/// An estimate's tasks in order, each with its hours and cost.
fn lines(db: &Connection, id: i64, average_day: f64) -> Result<Vec<Value>> {
    let mut lines = db::rows(
        db,
        "SELECT estimate_lines.id, phase, task, basis, quantity, hours_each, best_hours, worst_hours, estimate_lines.skill_id,
                skills.name AS skill_name, iif(is_overtime, 'overtime', rate_type) AS rate_type, rate, items.id AS item_id, key || '-' || number AS item_key,
                quantity * hours_each AS hours,
                (SELECT sum(hours) FROM time_entries WHERE time_entries.item_id = items.id) AS hours_spent
         FROM estimate_lines
         LEFT JOIN skills ON skills.id = estimate_lines.skill_id
         LEFT JOIN live_items AS items ON items.id = item_id
         LEFT JOIN projects ON projects.id = project_id
         WHERE estimate_id = ? ORDER BY estimate_lines.id",
        [id],
    )?;
    for line in &mut lines {
        let hours = line["hours"].as_f64().unwrap_or_default();
        let rate_type = line["rate_type"].as_str().unwrap_or("hour");
        line["cost"] = json!(cost(hours, rate_type, line["rate"].as_i64(), average_day));
    }
    Ok(lines)
}

pub async fn get(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    let (project_id, _) = open(&db, &user, id, Role::Member)?;
    Ok(Json(whole(&db, project_id, id)?))
}

/// What to add to a cost for contingency, and then for margin on both, in hundredths.
fn extras(subtotal: i64, contingency: f64, margin: f64) -> (i64, i64) {
    let percent = |amount: i64, percentage: f64| (amount as f64 * percentage / 100.0).round() as i64;
    let for_risk = percent(subtotal, contingency);
    (for_risk, percent(subtotal + for_risk, margin))
}

/// The whole estimate, with its sums worked out.
pub fn whole(db: &Connection, project_id: i64, id: i64) -> Result<Value> {
    let average_day = working_week(db, project_id)?.average_day();
    let mut estimate = db::row(
        db,
        "SELECT estimates.id, estimates.name, assumptions, contingency, margin, rates_on, approved_at,
                users.name AS approved_by_name
         FROM estimates LEFT JOIN users ON users.id = approved_by WHERE estimates.id = ?",
        [id],
    )?
    .ok_or_else(|| not_found("That estimate"))?;
    let lines = lines(db, id, average_day)?;
    let costs = costs(db, id)?;
    let phase_of =
        |line: &Value| line["phase"].as_str().filter(|phase| !phase.is_empty()).unwrap_or("No phase").to_owned();

    let (mut by_skill, mut by_phase, mut labour) = (BTreeMap::new(), BTreeMap::new(), Total::default());
    let (mut best, mut worst, mut has_range) = (Total::default(), Total::default(), false);
    let (mut without_rate, mut hours_spent) = (0, 0.0);
    for line in &lines {
        let hours = line["hours"].as_f64().unwrap_or_default();
        let line_cost = line["cost"].as_i64();
        without_rate += i64::from(line_cost.is_none());
        hours_spent += line["hours_spent"].as_f64().unwrap_or_default();
        let skill = line["skill_name"].as_str().unwrap_or("No skill chosen").to_owned();
        for group in [by_skill.entry(skill).or_default(), by_phase.entry(phase_of(line)).or_default(), &mut labour] {
            group.hours += hours;
            group.cost += line_cost.unwrap_or_default();
        }
        // A task without a range counts as its likely hours in both.
        for (total, each) in [(&mut best, &line["best_hours"]), (&mut worst, &line["worst_hours"])] {
            let each = each.as_f64();
            has_range |= each.is_some();
            let hours = each.map_or(hours, |each| each * line["quantity"].as_f64().unwrap_or_default());
            let rate_type = line["rate_type"].as_str().unwrap_or("hour");
            total.hours += hours;
            total.cost += cost(hours, rate_type, line["rate"].as_i64(), average_day).unwrap_or_default();
        }
    }
    let mut other_cost = 0;
    for line in &costs {
        let cost = line["cost"].as_i64().unwrap_or_default();
        other_cost += cost;
        by_phase.entry(phase_of(line)).or_default().cost += cost;
    }

    let [contingency, margin] = ["contingency", "margin"].map(|name| estimate[name].as_f64().unwrap_or_default());
    let with_extras = |labour: i64| {
        let (for_risk, for_profit) = extras(labour + other_cost, contingency, margin);
        labour + other_cost + for_risk + for_profit
    };
    if has_range {
        estimate["range"] = json!({
            "best_hours": best.hours,
            "worst_hours": worst.hours,
            "best_cost": with_extras(best.cost),
            "worst_cost": with_extras(worst.cost),
        });
    }
    let (contingency_cost, margin_cost) = extras(labour.cost + other_cost, contingency, margin);
    estimate["lines"] = json!(lines);
    estimate["costs"] = json!(costs);
    estimate["by_skill"] = json!(totals(by_skill));
    estimate["by_phase"] = json!(totals(by_phase));
    estimate["hours"] = json!(labour.hours);
    estimate["days"] = json!(labour.hours / average_day);
    estimate["labour_cost"] = json!(labour.cost);
    estimate["other_cost"] = json!(other_cost);
    estimate["contingency_cost"] = json!(contingency_cost);
    estimate["margin_cost"] = json!(margin_cost);
    estimate["cost"] = json!(with_extras(labour.cost));
    estimate["average_day"] = json!(average_day);
    estimate["lines_without_rate"] = json!(without_rate);
    estimate["hours_spent"] = json!(hours_spent);
    Ok(estimate)
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(fields): Json<EstimateFields>,
) -> Result<Json<Value>> {
    let name = required_text(&fields.name, "The estimate name", 200)?;
    if [fields.contingency, fields.margin].into_iter().flatten().any(|given| !(0.0..=MOST_EXTRA).contains(&given)) {
        return Err(invalid(format!("Contingency and margin must be from 0 to {MOST_EXTRA}%.")));
    }
    let rates_on = fields.rates_on.as_ref().map(optional_date).transpose()?;
    let db = app.db();
    open_draft(&db, &user, id)?;
    db.execute(
        "UPDATE estimates SET name = ?, assumptions = ?, contingency = coalesce(?, contingency),
                margin = coalesce(?, margin), rates_on = iif(?, ?, rates_on) WHERE id = ?",
        params![
            name,
            fields.assumptions.trim(),
            fields.contingency,
            fields.margin,
            rates_on.is_some(),
            rates_on.flatten(),
            id
        ],
    )?;
    done()
}

/// Moves an estimate to the bin.
pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    open(&db, &user, id, Role::Admin)?;
    bin::put(&db, &user, Kind::Estimate, id)?;
    done()
}

// Lines

#[derive(Deserialize)]
pub struct LineFields {
    #[serde(default)]
    phase: String,
    task: String,
    #[serde(default)]
    basis: String,
    quantity: f64,
    /// The likely hours, which the cost is based on.
    hours_each: f64,
    best_hours: Option<f64>,
    worst_hours: Option<f64>,
    skill_id: Option<i64>,
    /// "hour", "day" or "overtime". Leave out to use whichever rate the skill has.
    rate_type: Option<String>,
}

struct CheckedLine {
    phase: String,
    task: String,
    basis: String,
    quantity: f64,
    hours_each: f64,
    best_hours: Option<f64>,
    worst_hours: Option<f64>,
    skill_id: Option<i64>,
    rate_type: &'static str,
    rate: Option<i64>,
}

impl CheckedLine {
    /// The table keeps overtime as an hourly rate, and says apart that it is overtime.
    fn stored_kind(&self) -> &'static str {
        if self.rate_type == "day" { "day" } else { "hour" }
    }
}

/// `day` is the day whose rates to use.
fn check_line(db: &Connection, line: LineFields, day: &str) -> Result<CheckedLine> {
    let rate = match line.skill_id {
        None => Rate::default(),
        Some(id) => {
            let found = Rates::load(db)?.on(id, day).map(|(_, rate)| rate);
            found.ok_or_else(|| invalid("That skill doesn't exist any more."))?
        }
    };
    let rate_type = match line.rate_type.as_deref() {
        Some("day") => "day",
        Some("hour") => "hour",
        Some("overtime") => "overtime",
        None => rate.usual_kind(),
        Some(_) => return Err(invalid("Choose an hourly rate, a day rate or the overtime rate.")),
    };
    if line.phase.chars().count() > 100 || line.basis.chars().count() > 5_000 {
        return Err(invalid("The phase or the reasoning is too long."));
    }
    let best_hours = line.best_hours.map(|hours| amount(hours, "The best case")).transpose()?;
    let worst_hours = line.worst_hours.map(|hours| amount(hours, "The worst case")).transpose()?;
    if best_hours.is_some_and(|best| best > line.hours_each) || worst_hours.is_some_and(|worst| worst < line.hours_each)
    {
        return Err(invalid("The likely hours must be between the best and worst cases."));
    }
    Ok(CheckedLine {
        phase: line.phase.trim().to_owned(),
        task: required_text(&line.task, "The task", 250)?,
        basis: line.basis.trim().to_owned(),
        quantity: amount(line.quantity, "The quantity")?,
        hours_each: amount(line.hours_each, "The hours")?,
        best_hours,
        worst_hours,
        skill_id: line.skill_id,
        rate_type,
        rate: rate.of(rate_type),
    })
}

pub async fn add_line(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(line): Json<LineFields>,
) -> Result<Json<Value>> {
    let db = app.db();
    open_draft(&db, &user, id)?;
    let line = check_line(&db, line, &rates::day_for_estimate(&db, id)?)?;
    db.execute(
        "INSERT INTO estimate_lines (id, estimate_id, phase, task, basis, quantity, hours_each, best_hours, worst_hours,
                                     skill_id, rate_type, rate, is_overtime)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            estimate_versions::unused_id(&db, id, "lines")?,
            id,
            line.phase,
            line.task,
            line.basis,
            line.quantity,
            line.hours_each,
            line.best_hours,
            line.worst_hours,
            line.skill_id,
            line.stored_kind(),
            line.rate,
            line.rate_type == "overtime"
        ],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

fn estimate_of_line(db: &Connection, id: i64) -> Result<i64> {
    db::value(db, "SELECT estimate_id FROM estimate_lines WHERE id = ?", [id])?.ok_or_else(|| not_found("That line"))
}

pub async fn update_line(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(line): Json<LineFields>,
) -> Result<Json<Value>> {
    let db = app.db();
    let estimate_id = estimate_of_line(&db, id)?;
    open_draft(&db, &user, estimate_id)?;
    let line = check_line(&db, line, &rates::day_for_estimate(&db, estimate_id)?)?;
    // Editing the words or hours keeps the rate already agreed; choosing another skill or type looks it up again.
    db.execute(
        "UPDATE estimate_lines SET phase = ?1, task = ?2, basis = ?3, quantity = ?4, hours_each = ?5,
                rate = CASE WHEN skill_id IS ?6 AND rate_type = ?7 AND is_overtime = ?12 THEN rate ELSE ?8 END,
                skill_id = ?6, rate_type = ?7, is_overtime = ?12, best_hours = ?10, worst_hours = ?11
         WHERE id = ?9",
        params![
            line.phase,
            line.task,
            line.basis,
            line.quantity,
            line.hours_each,
            line.skill_id,
            line.stored_kind(),
            line.rate,
            id,
            line.best_hours,
            line.worst_hours,
            line.rate_type == "overtime"
        ],
    )?;
    done()
}

pub async fn delete_line(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    open_draft(&db, &user, estimate_of_line(&db, id)?)?;
    db.execute("DELETE FROM estimate_lines WHERE id = ?", [id])?;
    done()
}

/// Brings a draft up to date with the rates on its day, or today's.
pub async fn refresh_rates(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    open_draft(&db, &user, id)?;
    let (every, day) = (Rates::load(&db)?, rates::day_for_estimate(&db, id)?);
    let lines = db::rows(
        &db,
        "SELECT id, skill_id, iif(is_overtime, 'overtime', rate_type) AS kind FROM estimate_lines WHERE estimate_id = ?",
        [id],
    )?;
    for line in lines {
        let rate = line["skill_id"].as_i64().and_then(|skill| every.on(skill, &day)).map(|(_, rate)| rate);
        let rate = rate.and_then(|rate| rate.of(line["kind"].as_str().unwrap_or_default()));
        db.execute("UPDATE estimate_lines SET rate = ? WHERE id = ?", params![rate, line["id"].as_i64()])?;
    }
    done()
}

// Approval

pub async fn approve(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let (project_id, approved) = open(&tx, &user, id, Role::Admin)?;
    if approved {
        return Err(conflict("This estimate is already approved."));
    }
    if !db::exists(
        &tx,
        "SELECT 1 FROM estimate_lines WHERE estimate_id = ?1 UNION SELECT 1 FROM estimate_costs WHERE estimate_id = ?1",
        [id],
    )? {
        return Err(invalid("Add at least one task or cost before approving."));
    }
    tx.execute(
        &format!("UPDATE estimates SET approved_by = ?, approved_at = {} WHERE id = ?", db::NOW),
        [user.id, id],
    )?;
    estimate_versions::save(&tx, &user, project_id, id, "", true)?;
    tx.commit()?;
    done()
}

pub async fn reopen(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let (project_id, _) = open(&tx, &user, id, Role::Admin)?;
    // Approving saves a version, but estimates approved before 1.18.0 have none. Keep what was agreed.
    if !db::exists(
        &tx,
        "SELECT 1 FROM estimate_versions JOIN live_estimates ON live_estimates.id = estimate_id
         WHERE estimate_id = ? AND is_approved AND estimate_versions.created_at >= approved_at",
        [id],
    )? {
        estimate_versions::save(&tx, &user, project_id, id, "", true)?;
    }
    tx.execute("UPDATE estimates SET approved_by = NULL, approved_at = NULL WHERE id = ?", [id])?;
    tx.commit()?;
    done()
}

/// Turns an approved estimate into work items: an epic for the estimate, a
/// feature for each phase, and a task for each line that doesn't have one yet.
/// Tasks added to the estimate later go in the same epic and features.
pub async fn create_items(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let (project_id, approved) = open(&tx, &user, id, Role::Member)?;
    if !approved {
        return Err(conflict("Approve the estimate first."));
    }
    // A task that has become private still has its work item.
    db::view_as(&tx, db::ITSELF)?;
    let lines = db::rows(
        &tx,
        "SELECT id, phase, task, basis, quantity, quantity * hours_each AS hours, skill_id
         FROM estimate_lines WHERE estimate_id = ? AND (item_id IS NULL OR item_id NOT IN (SELECT id FROM live_items)) ORDER BY id",
        [id],
    )?;
    if lines.is_empty() {
        return Err(conflict("Every task in this estimate already has a work item."));
    }
    let (name, epic): (String, Option<i64>) = tx.query_row(
        "SELECT name, (SELECT id FROM live_items WHERE id = epic_id AND type = 'epic' AND project_id = estimates.project_id)
         FROM estimates WHERE id = ?",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let fields = |pairs: Vec<(&str, Value)>| Map::from_iter(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)));
    let epic = match epic {
        Some(epic) => epic,
        None => items::insert(&tx, &user, project_id, &name, fields(vec![("type", json!("epic"))]))?,
    };
    tx.execute("UPDATE estimates SET epic_id = ? WHERE id = ?", [epic, id])?;
    let mut phases: BTreeMap<String, i64> = BTreeMap::new();
    for line in &lines {
        let phase = line["phase"].as_str().unwrap_or_default();
        let parent = match phases.get(phase) {
            _ if phase.is_empty() => epic,
            Some(feature) => *feature,
            None => {
                let same_name = "SELECT id FROM live_items WHERE parent_id = ? AND type = 'feature' AND title = ?";
                let feature = match db::value(&tx, same_name, params![epic, phase])? {
                    Some(feature) => feature,
                    None => {
                        let of = fields(vec![("type", json!("feature")), ("parent_id", json!(epic))]);
                        items::insert(&tx, &user, project_id, phase, of)?
                    }
                };
                phases.insert(phase.to_owned(), feature);
                feature
            }
        };
        let quantity = line["quantity"].as_f64().unwrap_or(1.0);
        let task = line["task"].as_str().unwrap_or_default();
        let title = if quantity == 1.0 { task.to_owned() } else { format!("{task} (× {quantity})") };
        let item = items::insert(
            &tx,
            &user,
            project_id,
            &title,
            fields(vec![
                ("type", json!("task")),
                ("parent_id", json!(parent)),
                ("description", line["basis"].clone()),
                ("hours", line["hours"].clone()),
                ("skill_id", line["skill_id"].clone()),
            ]),
        )?;
        tx.execute("UPDATE estimate_lines SET item_id = ? WHERE id = ?", params![item, line["id"].as_i64()])?;
    }
    tx.commit()?;
    Ok(Json(json!({ "created": lines.len() })))
}

// Task library

#[derive(Deserialize)]
pub struct LibraryTask {
    task: String,
    #[serde(default)]
    basis: String,
    hours_each: f64,
    best_hours: Option<f64>,
    worst_hours: Option<f64>,
    skill_id: Option<i64>,
}

impl LibraryTask {
    fn checked(self, db: &Connection) -> Result<CheckedLine> {
        check_line(
            db,
            LineFields {
                phase: String::new(),
                task: self.task,
                basis: self.basis,
                quantity: 1.0,
                hours_each: self.hours_each,
                best_hours: self.best_hours,
                worst_hours: self.worst_hours,
                skill_id: self.skill_id,
                rate_type: None,
            },
            &rates::today(),
        )
    }
}

pub async fn list_library(State(app): State<App>, _user: User) -> Result<Json<Vec<Value>>> {
    Ok(Json(db::rows(
        &app.read(),
        "SELECT library_tasks.id, task, basis, hours_each, best_hours, worst_hours, skill_id, skills.name AS skill_name, created_by
         FROM library_tasks LEFT JOIN skills ON skills.id = skill_id ORDER BY task COLLATE NOCASE",
        [],
    )?))
}

pub async fn add_to_library(State(app): State<App>, user: User, Json(new): Json<LibraryTask>) -> Result<Json<Value>> {
    let db = app.db();
    // The library is shared, so adding to it takes more than being a viewer somewhere.
    let can_work = "SELECT 1 FROM memberships WHERE user_id = ? AND role <> 'viewer'";
    if !user.is_admin && !db::exists(&db, can_work, [user.id])? {
        return Err(forbidden("Only people who can change work in a project can add to the library."));
    }
    let new = new.checked(&db)?;
    if db::exists(&db, "SELECT 1 FROM library_tasks WHERE task = ?", [&new.task])? {
        return Err(conflict("The library already has a task with that name."));
    }
    db.execute(
        "INSERT INTO library_tasks (task, basis, hours_each, best_hours, worst_hours, skill_id, created_by)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
        params![new.task, new.basis, new.hours_each, new.best_hours, new.worst_hours, new.skill_id, user.id],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

fn require_library_owner(db: &Connection, user: &User, id: i64) -> Result<()> {
    let owner: Option<i64> = db::value(db, "SELECT created_by FROM library_tasks WHERE id = ?", [id])?;
    match owner {
        None => Err(not_found("That library task")),
        Some(owner) if owner == user.id || user.is_admin => Ok(()),
        Some(_) => Err(forbidden("Only the person who added this task, or an administrator, can change it.")),
    }
}

pub async fn update_library(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(task): Json<LibraryTask>,
) -> Result<Json<Value>> {
    let db = app.db();
    require_library_owner(&db, &user, id)?;
    let task = task.checked(&db)?;
    db.execute(
        "UPDATE library_tasks SET task = ?, basis = ?, hours_each = ?, best_hours = ?, worst_hours = ?, skill_id = ?
         WHERE id = ?",
        params![task.task, task.basis, task.hours_each, task.best_hours, task.worst_hours, task.skill_id, id],
    )?;
    done()
}

pub async fn delete_from_library(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    require_library_owner(&db, &user, id)?;
    db.execute("DELETE FROM library_tasks WHERE id = ?", [id])?;
    done()
}

#[cfg(test)]
mod tests {
    use super::{cost, extras};

    #[test]
    fn margin_is_added_after_contingency() {
        // 10% of £1,000 is £100, and 20% of £1,100 is £220.
        assert_eq!(extras(100_000, 10.0, 20.0), (10_000, 22_000));
        assert_eq!(extras(100_000, 0.0, 0.0), (0, 0));
    }

    #[test]
    fn costs_use_hours_or_typical_days() {
        // 6 hours at £55.50, and a 37-hour week at £600 a day over five days.
        assert_eq!(cost(6.0, "hour", Some(5_550), 7.4), Some(33_300));
        assert_eq!(cost(37.0, "day", Some(60_000), 7.4), Some(300_000));
        assert_eq!(cost(6.0, "hour", None, 7.4), None);
    }
}
