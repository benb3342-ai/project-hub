//! Waterfall planning: dependencies, milestones, scheduling and recorded time.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet, VecDeque};

use axum::Json;
use axum::extract::{Path, State};
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::items::{History, apply_changes, key_and_title, project_of_item, record};
use super::{amount, baselines, critical_path, holidays, optional_date, required_text};
use crate::auth::{Role, User, require_role};
use crate::calendar::{WorkingDays, parse_date};
use crate::error::{Result, forbidden, invalid, not_found};
use crate::{App, db};

fn done() -> Result<Json<Value>> {
    Ok(Json(json!({ "ok": true })))
}

/// The parts of the timeline that aren't work items.
pub async fn get(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    Ok(Json(json!({
        "dependencies": dependencies(&db, project_id)?,
        "milestones": milestones(&db, project_id)?,
        "critical_path": critical_path::find(&db, project_id)?,
        "baselines": baselines::list(&db, project_id)?,
    })))
}

pub fn dependencies(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT item_id, waits_for_id FROM dependencies JOIN live_items AS items ON items.id = item_id
         WHERE project_id = ? AND waits_for_id IN (SELECT id FROM live_items)",
        [project_id],
    )?)
}

pub fn milestones(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT id, name, date, is_reached FROM milestones WHERE project_id = ? ORDER BY date, id",
        [project_id],
    )?)
}

// Dependencies

/// Makes one work item wait for another to finish.
pub async fn add_dependency(
    State(app): State<App>,
    user: User,
    Path((id, waits_for)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = project_of_item(&tx, id)?;
    require_role(&tx, &user, project_id, Role::Member)?;
    if !db::exists(&tx, "SELECT 1 FROM live_items WHERE id = ? AND project_id = ?", [waits_for, project_id])? {
        return Err(invalid("Choose a work item in the same project."));
    }
    // Follow the chain from the other item. If it leads back here, neither could ever start.
    let loops = db::exists(
        &tx,
        "WITH RECURSIVE chain(id) AS (
             SELECT ?1 UNION SELECT waits_for_id FROM dependencies JOIN chain ON item_id = chain.id)
         SELECT 1 FROM chain WHERE id = ?2",
        [waits_for, id],
    )?;
    if loops {
        return Err(invalid("That would make the two work items wait for each other."));
    }
    let added =
        tx.execute("INSERT OR IGNORE INTO dependencies (item_id, waits_for_id) VALUES (?, ?)", [id, waits_for])?;
    if added > 0 {
        record(&tx, id, user.id, "waits_for", None, key_and_title(&tx, waits_for)?.as_deref())?;
    }
    tx.commit()?;
    done()
}

pub async fn remove_dependency(
    State(app): State<App>,
    user: User,
    Path((id, waits_for)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_of_item(&tx, id)?, Role::Member)?;
    if tx.execute("DELETE FROM dependencies WHERE item_id = ? AND waits_for_id = ?", [id, waits_for])? > 0 {
        record(&tx, id, user.id, "waits_for", key_and_title(&tx, waits_for)?.as_deref(), None)?;
    }
    tx.commit()?;
    done()
}

// Milestones

#[derive(Deserialize)]
pub struct Milestone {
    name: String,
    date: Value,
    #[serde(default)]
    is_reached: bool,
}

impl Milestone {
    fn checked(&self) -> Result<(String, String)> {
        let date = optional_date(&self.date)?.ok_or_else(|| invalid("A milestone needs a date."))?;
        Ok((required_text(&self.name, "The milestone name", 100)?, date))
    }
}

pub async fn create_milestone(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<Milestone>,
) -> Result<Json<Value>> {
    let (name, date) = new.checked()?;
    let db = app.db();
    require_role(&db, &user, project_id, Role::Member)?;
    db.execute(
        "INSERT INTO milestones (project_id, name, date, is_reached) VALUES (?, ?, ?, ?)",
        params![project_id, name, date, new.is_reached],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

fn require_milestone(db: &Connection, user: &User, id: i64) -> Result<()> {
    let project_id = db::value(db, "SELECT project_id FROM milestones WHERE id = ?", [id])?;
    require_role(db, user, project_id.ok_or_else(|| not_found("That milestone"))?, Role::Member)?;
    Ok(())
}

pub async fn update_milestone(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(milestone): Json<Milestone>,
) -> Result<Json<Value>> {
    let (name, date) = milestone.checked()?;
    let db = app.db();
    require_milestone(&db, &user, id)?;
    db.execute(
        "UPDATE milestones SET name = ?, date = ?, is_reached = ? WHERE id = ?",
        params![name, date, milestone.is_reached, id],
    )?;
    done()
}

pub async fn delete_milestone(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    require_milestone(&db, &user, id)?;
    db.execute("DELETE FROM milestones WHERE id = ?", [id])?;
    done()
}

// Scheduling

#[derive(Deserialize)]
pub struct Schedule {
    /// Undated work items to give dates to, from their hours.
    #[serde(default)]
    item_ids: HashSet<i64>,
    /// The earliest day that undated work can start.
    #[serde(default)]
    from: Value,
}

/// What the dates of a piece of work depend on.
pub struct Planned {
    pub is_finished: bool,
    hours: Option<f64>,
    pub start: Option<NaiveDate>,
    pub due: Option<NaiveDate>,
    assignee_id: Option<i64>,
    pub parent_id: Option<i64>,
}

impl Planned {
    /// Its first and last day. With only one date, they are the same.
    pub fn span(&self) -> Option<(NaiveDate, NaiveDate)> {
        self.start.or(self.due).zip(self.due.or(self.start))
    }
}

/// Gives dates to the chosen work, and moves later anything that would start
/// before the work it waits for has finished. Nothing is ever moved earlier.
/// Holidays don't count as working days, and nor do the days off of whoever has the work.
pub async fn schedule(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(request): Json<Schedule>,
) -> Result<Json<Value>> {
    let from = optional_date(&request.from)?.as_deref().and_then(parse_date);
    if !request.item_ids.is_empty() && from.is_none() {
        return Err(invalid("Choose the day the work can start."));
    }
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Member)?;
    let everyone = working_days(&tx, project_id)?;
    let mut people: HashMap<i64, WorkingDays> = HashMap::new();
    // Private work can push other work back, so it counts whoever is asking.
    db::view_as(&tx, db::ITSELF)?;
    let mut items = load_plan(&tx, project_id)?;
    let waits_for = load_dependencies(&tx, project_id)?;

    let mut changed = 0;
    for id in in_order(&items, &waits_for) {
        let earliest = waits_for
            .get(&id)
            .into_iter()
            .flatten()
            .filter_map(|other| items.get(other))
            .filter_map(|other| other.due.or(other.start))
            .max();
        let Some(item) = items.get_mut(&id).filter(|item| !item.is_finished) else { continue };
        let days = match item.assignee_id {
            None => &everyone,
            Some(person) => match people.entry(person) {
                Entry::Occupied(known) => known.into_mut(),
                Entry::Vacant(new) => new.insert(holidays::without_days_off(&tx, &everyone, person)?),
            },
        };
        let earliest = earliest.map(|finish| days.after(finish));
        let (start, due) = match (item.span(), from) {
            (Some((start, due)), _) => match earliest {
                Some(earliest) if start < earliest => (earliest, days.finish_after_move(start, due, earliest)),
                _ => continue,
            },
            (None, Some(from)) if request.item_ids.contains(&id) => {
                let start = days.on_or_after(earliest.map_or(from, |earliest| earliest.max(from)));
                (start, days.finish(start, item.hours.unwrap_or_default()))
            }
            _ => continue,
        };
        (item.start, item.due) = (Some(start), Some(due));
        let dates = Map::from_iter([
            ("start_date".to_owned(), json!(start.to_string())),
            ("due_date".to_owned(), json!(due.to_string())),
        ]);
        apply_changes(&tx, &user, id, dates, History::Record)?;
        changed += 1;
    }
    tx.commit()?;
    Ok(Json(json!({ "changed": changed })))
}

/// A project's usual week, without looking at holidays.
pub fn working_week(db: &Connection, project_id: i64) -> Result<WorkingDays> {
    let hours: Option<String> = db::value(db, "SELECT working_hours FROM projects WHERE id = ?", [project_id])?;
    WorkingDays::from_json(&hours.ok_or_else(|| not_found("That project"))?)
}

/// When a project's people work, leaving out holidays.
pub fn working_days(db: &Connection, project_id: i64) -> Result<WorkingDays> {
    holidays::without_holidays(db, working_week(db, project_id)?)
}

pub fn load_plan(db: &Connection, project_id: i64) -> Result<HashMap<i64, Planned>> {
    let mut statement = db.prepare(
        "SELECT items.id, category IN ('done', 'cancelled'), hours, start_date, due_date, assignee_id, parent_id
         FROM live_items AS items JOIN states ON states.id = state_id WHERE items.project_id = ?",
    )?;
    let date = |text: Option<String>| text.as_deref().and_then(parse_date);
    let rows = statement.query_map([project_id], |row| {
        let planned = Planned {
            is_finished: row.get(1)?,
            hours: row.get(2)?,
            start: date(row.get(3)?),
            due: date(row.get(4)?),
            assignee_id: row.get(5)?,
            parent_id: row.get(6)?,
        };
        Ok((row.get(0)?, planned))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// For each work item, the ones it waits for.
pub fn load_dependencies(db: &Connection, project_id: i64) -> Result<HashMap<i64, Vec<i64>>> {
    let mut statement = db.prepare(
        "SELECT item_id, waits_for_id FROM dependencies JOIN live_items AS items ON items.id = item_id
         WHERE project_id = ? AND waits_for_id IN (SELECT id FROM live_items)",
    )?;
    let mut waits_for: HashMap<i64, Vec<i64>> = HashMap::new();
    for pair in statement.query_map([project_id], |row| Ok((row.get(0)?, row.get(1)?)))? {
        let (item, other) = pair?;
        waits_for.entry(item).or_default().push(other);
    }
    Ok(waits_for)
}

/// Sorts work items so that each one comes after everything it waits for.
pub fn in_order(items: &HashMap<i64, Planned>, waits_for: &HashMap<i64, Vec<i64>>) -> Vec<i64> {
    let mut waiting: HashMap<i64, usize> = items.keys().map(|id| (*id, 0)).collect();
    let mut blocks: HashMap<i64, Vec<i64>> = HashMap::new();
    for (item, others) in waits_for {
        waiting.insert(*item, others.len());
        for other in others {
            blocks.entry(*other).or_default().push(*item);
        }
    }
    let mut ready: VecDeque<i64> = waiting.iter().filter(|(_, count)| **count == 0).map(|(id, _)| *id).collect();
    let mut order = Vec::new();
    while let Some(id) = ready.pop_front() {
        order.push(id);
        for next in blocks.get(&id).into_iter().flatten() {
            if let Some(count) = waiting.get_mut(next) {
                *count -= 1;
                if *count == 0 {
                    ready.push_back(*next);
                }
            }
        }
    }
    order
}

// Recorded time

#[derive(Deserialize)]
pub struct TimeEntry {
    day: Value,
    hours: f64,
    #[serde(default)]
    note: String,
}

pub async fn record_time(
    State(app): State<App>,
    user: User,
    Path(item_id): Path<i64>,
    Json(entry): Json<TimeEntry>,
) -> Result<Json<Value>> {
    let day = optional_date(&entry.day)?.ok_or_else(|| invalid("Choose the day you did the work."))?;
    if amount(entry.hours, "The hours")? == 0.0 || entry.hours > 24.0 {
        return Err(invalid("Record more than 0 and up to 24 hours for a day."));
    }
    let note = entry.note.trim();
    if note.chars().count() > 500 {
        return Err(invalid("The note can be at most 500 characters."));
    }
    let db = app.db();
    require_role(&db, &user, project_of_item(&db, item_id)?, Role::Member)?;
    db.execute(
        "INSERT INTO time_entries (item_id, user_id, day, hours, note) VALUES (?, ?, ?, ?, ?)",
        params![item_id, user.id, day, entry.hours, note],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

pub async fn delete_time(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    let (item_id, owner): (i64, i64) = db
        .query_row("SELECT item_id, user_id FROM time_entries WHERE id = ?", [id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?
        .ok_or_else(|| not_found("That time entry"))?;
    let role = require_role(&db, &user, project_of_item(&db, item_id)?, Role::Member)?;
    if owner != user.id && role < Role::Admin {
        return Err(forbidden("Only the person who recorded this time, or a project admin, can delete it."));
    }
    db.execute("DELETE FROM time_entries WHERE id = ?", [id])?;
    done()
}
