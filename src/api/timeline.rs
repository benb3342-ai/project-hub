//! Waterfall planning: milestones, scheduling and recorded time.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use axum::Json;
use axum::extract::{Path, Query, State};
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::dependencies::Wait;
use super::items::{History, apply_changes, project_of_item};
use super::{
    amount, baselines, critical_path, dependencies, holidays, optional_date, required_text, sent_weeks, what_if,
};
use crate::auth::{Role, User, require_role};
use crate::calendar::{WorkingDays, parse_date};
use crate::error::{Result, forbidden, invalid, not_found};
use crate::{App, db};

fn done() -> Result<Json<Value>> {
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Shown {
    /// A what-if plan to show in place of the real one.
    plan: Option<i64>,
}

/// The parts of the timeline that aren't work items.
pub async fn get(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Query(shown): Query<Shown>,
) -> Result<Json<Value>> {
    let db = app.read();
    let role = require_role(&db, &user, project_id, Role::Viewer)?;
    if let Some(plan) = shown.plan {
        what_if::check(&db, &user, project_id, plan)?;
    }
    let (days, items) = (working_days(&db, project_id)?, load_plan(&db, project_id, shown.plan)?);
    let plan = shown.plan.map(|plan| what_if::describe(&db, project_id, plan, &days, &items)).transpose()?;
    Ok(Json(json!({
        "dependencies": dependencies::list(&days, &items, &dependencies::load(&db, project_id)?),
        "milestones": milestones(&db, project_id)?,
        "critical_path": critical_path::find(&db, project_id, shown.plan)?,
        "baselines": baselines::list(&db, project_id)?,
        "what_if_plans": if role >= Role::Member { what_if::list(&db, project_id)? } else { Vec::new() },
        "what_if": plan,
    })))
}

pub fn milestones(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT id, name, date, is_reached FROM milestones WHERE project_id = ? ORDER BY date, id",
        [project_id],
    )?)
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
    /// The what-if plan to change, or nothing for the real one.
    plan_id: Option<i64>,
}

/// What the dates of a piece of work depend on.
pub struct Planned {
    pub is_finished: bool,
    hours: Option<f64>,
    pub start: Option<NaiveDate>,
    pub due: Option<NaiveDate>,
    assignee_id: Option<i64>,
    pub parent_id: Option<i64>,
    /// Whether it is in another project, and only here because something waits for it.
    pub is_elsewhere: bool,
}

impl Planned {
    /// Its first and last day. With only one date, they are the same.
    pub fn span(&self) -> Option<(NaiveDate, NaiveDate)> {
        self.start.or(self.due).zip(self.due.or(self.start))
    }
}

/// Gives dates to the chosen work, and moves later anything that would start
/// before the work it waits for allows. Nothing is ever moved earlier, and nothing in another project moves.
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
    if let Some(plan) = request.plan_id {
        what_if::check(&tx, &user, project_id, plan)?;
    }
    let everyone = working_days(&tx, project_id)?;
    let mut people: HashMap<i64, WorkingDays> = HashMap::new();
    // Private work can push other work back, so it counts whoever is asking.
    db::view_as(&tx, db::ITSELF)?;
    let mut items = load_plan(&tx, project_id, request.plan_id)?;
    let waits = dependencies::load(&tx, project_id)?;

    let mut changed = 0;
    for id in dependencies::in_order(&items, &waits) {
        let held = held_by(&items, &waits, id);
        let Some(item) = items.get_mut(&id).filter(|item| !item.is_finished && !item.is_elsewhere) else { continue };
        let days = match item.assignee_id {
            None => &everyone,
            Some(person) => match people.entry(person) {
                Entry::Occupied(known) => known.into_mut(),
                Entry::Vacant(new) => new.insert(holidays::without_days_off(&tx, &everyone, person)?),
            },
        };
        let (start, due) = match (item.span(), from) {
            (Some(span), _) => match fit(days, span, &held) {
                Some(moved) => moved,
                None => continue,
            },
            (None, Some(from)) if request.item_ids.contains(&id) => {
                let (earliest, earliest_finish) = limits(days, &held);
                let start = days.on_or_after(earliest.map_or(from, |earliest| earliest.max(from)));
                let finish = |start| days.finish(start, item.hours.unwrap_or_default());
                match earliest_finish.filter(|earliest| finish(start) < *earliest) {
                    Some(earliest) => days.later_to_finish(start, earliest, finish),
                    None => (start, finish(start)),
                }
            }
            _ => continue,
        };
        (item.start, item.due) = (Some(start), Some(due));
        match request.plan_id {
            Some(plan) => what_if::save(&tx, plan, id, start, due)?,
            None => apply_changes(&tx, &user, id, what_if::dates(start, due), History::Record)?,
        }
        changed += 1;
    }
    tx.commit()?;
    Ok(Json(json!({ "changed": changed })))
}

/// What a piece of work waits for that has dates, and those dates.
type Held<'a> = Vec<(&'a Wait, (NaiveDate, NaiveDate))>;

pub fn held_by<'a>(items: &HashMap<i64, Planned>, waits: &'a HashMap<i64, Vec<Wait>>, id: i64) -> Held<'a> {
    let waits = waits.get(&id).into_iter().flatten();
    waits.filter_map(|wait| Some((wait, items.get(&wait.other)?.span()?))).collect()
}

/// The first days that work can start and finish, because of what it waits for.
fn limits(days: &WorkingDays, held: &Held) -> (Option<NaiveDate>, Option<NaiveDate>) {
    (
        held.iter().filter_map(|(wait, other)| wait.earliest_start(days, *other)).max(),
        held.iter().filter_map(|(wait, other)| wait.earliest_finish(days, *other)).max(),
    )
}

/// Moves dated work later if what it waits for needs that, keeping its length. Returns nothing if it can stay.
pub fn fit(days: &WorkingDays, (start, due): (NaiveDate, NaiveDate), held: &Held) -> Option<(NaiveDate, NaiveDate)> {
    let (earliest, earliest_finish) = limits(days, held);
    let finish = |new_start| days.finish_after_move(start, due, new_start);
    let moved = earliest.filter(|earliest| start < *earliest).map(|start| (start, finish(start)));
    let (begin, end) = moved.unwrap_or((start, due));
    match earliest_finish.filter(|earliest| end < *earliest) {
        Some(earliest) => Some(days.later_to_finish(begin, earliest, finish)),
        None => moved,
    }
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

/// A project's work, and the work in other projects that it waits for. Give a what-if plan to use its dates.
pub fn load_plan(db: &Connection, project_id: i64, what_if: Option<i64>) -> Result<HashMap<i64, Planned>> {
    let mut statement = db.prepare(
        "SELECT items.id, category IN ('done', 'cancelled'), hours, start_date, due_date, assignee_id, parent_id,
                items.project_id <> ?1
         FROM live_items AS items JOIN states ON states.id = state_id
         WHERE items.project_id = ?1
            OR items.id IN (SELECT waits_for_id FROM dependencies JOIN live_items AS waiting ON waiting.id = item_id
                            WHERE waiting.project_id = ?1)",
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
            is_elsewhere: row.get(7)?,
        };
        Ok((row.get(0)?, planned))
    })?;
    let mut items = rows.collect::<rusqlite::Result<_>>()?;
    if let Some(plan) = what_if {
        what_if::overlay(db, plan, &mut items)?;
    }
    Ok(items)
}

// Recorded time

#[derive(Deserialize)]
pub struct TimeEntry {
    day: Value,
    hours: f64,
    #[serde(default)]
    note: String,
    #[serde(default)]
    is_overtime: bool,
}

impl TimeEntry {
    pub fn of(day: Value, hours: f64) -> TimeEntry {
        TimeEntry { day, hours, note: String::new(), is_overtime: false }
    }
}

pub async fn record_time(
    State(app): State<App>,
    user: User,
    Path(item_id): Path<i64>,
    Json(entry): Json<TimeEntry>,
) -> Result<Json<Value>> {
    Ok(Json(json!({ "id": add_time(&app.db(), &user, item_id, &entry)? })))
}

/// Records a person's own time on some work, and returns its id.
pub fn add_time(db: &Connection, user: &User, item_id: i64, entry: &TimeEntry) -> Result<i64> {
    let day = optional_date(&entry.day)?.ok_or_else(|| invalid("Choose the day you did the work."))?;
    if amount(entry.hours, "The hours")? == 0.0 || entry.hours > 24.0 {
        return Err(invalid("Record more than 0 and up to 24 hours for a day."));
    }
    let note = entry.note.trim();
    if note.chars().count() > 500 {
        return Err(invalid("The note can be at most 500 characters."));
    }
    require_role(db, user, project_of_item(db, item_id)?, Role::Member)?;
    sent_weeks::check_open(db, user.id, &day)?;
    db.execute(
        "INSERT INTO time_entries (item_id, user_id, day, hours, note, is_overtime) VALUES (?, ?, ?, ?, ?, ?)",
        params![item_id, user.id, day, entry.hours, note, entry.is_overtime],
    )?;
    Ok(db.last_insert_rowid())
}

pub async fn delete_time(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    let (item_id, owner, day): (i64, i64, String) = db
        .query_row("SELECT item_id, user_id, day FROM time_entries WHERE id = ?", [id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()?
        .ok_or_else(|| not_found("That time entry"))?;
    let role = require_role(&db, &user, project_of_item(&db, item_id)?, Role::Member)?;
    if owner != user.id && role < Role::Admin {
        return Err(forbidden("Only the person who recorded this time, or a project admin, can delete it."));
    }
    sent_weeks::check_open(&db, owner, &day)?;
    db.execute("DELETE FROM time_entries WHERE id = ?", [id])?;
    done()
}
