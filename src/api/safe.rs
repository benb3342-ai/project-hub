//! SAFe planning for several teams: Planning Intervals, objectives and ranking features.

use axum::Json;
use axum::extract::{Path, State};
use chrono::{Days, NaiveDate};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::dependencies;
use super::timeline::{load_plan, milestones, working_days, working_week};
use super::{optional_date, required_text};
use crate::auth::{Role, User, require_role};
use crate::calendar::{WorkingDays, parse_date};
use crate::error::{Result, conflict, invalid, not_found};
use crate::{App, db};

/// What features are scored on, to rank them by Weighted Shortest Job First.
pub const SCORES: [&str; 4] = ["business_value", "time_criticality", "risk_reduction", "job_size"];

fn done() -> Result<Json<Value>> {
    Ok(Json(json!({ "ok": true })))
}

/// What the planning screens need besides the project and its work items.
pub async fn get(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    // The cost of waiting, divided by the size of the job. Empty until all four scores are in.
    let features = db::rows(
        &db,
        "SELECT id, interval_id, business_value, time_criticality, risk_reduction, job_size,
                round(1.0 * (business_value + time_criticality + risk_reduction) / job_size, 1) AS wsjf
         FROM live_items WHERE project_id = ? AND type = 'feature'
         ORDER BY wsjf DESC NULLS LAST, rank, id",
        [project_id],
    )?;
    let objectives = db::rows(
        &db,
        "SELECT objectives.id, interval_id, team_id, description, is_committed, planned_value, actual_value
         FROM objectives JOIN intervals ON intervals.id = interval_id WHERE project_id = ?
         ORDER BY is_committed DESC, objectives.id",
        [project_id],
    )?;
    Ok(Json(json!({
        "features": features,
        "objectives": objectives,
        "dependencies": dependencies::list(&working_days(&db, project_id)?, &load_plan(&db, project_id, None)?, &dependencies::load(&db, project_id)?),
        "milestones": milestones(&db, project_id)?,
    })))
}

// Planning Intervals

struct Interval {
    project_id: i64,
    name: String,
    start: NaiveDate,
    sprint_count: i64,
    sprint_weeks: i64,
    is_innovation_last: bool,
}

/// One step of an interval: the name and dates every team's sprint starts out with.
struct Step {
    iteration: i64,
    name: String,
    start: NaiveDate,
    end: NaiveDate,
}

impl Interval {
    fn find(db: &Connection, id: i64) -> Result<Interval> {
        let (interval, start) = db
            .query_row(
                "SELECT project_id, name, start_date, sprint_count, sprint_weeks, is_innovation_last
                 FROM intervals WHERE id = ?",
                [id],
                |row| {
                    let interval = Interval {
                        project_id: row.get(0)?,
                        name: row.get(1)?,
                        start: NaiveDate::default(),
                        sprint_count: row.get(3)?,
                        sprint_weeks: row.get(4)?,
                        is_innovation_last: row.get(5)?,
                    };
                    Ok((interval, row.get::<_, String>(2)?))
                },
            )
            .optional()?
            .ok_or_else(|| not_found("That Planning Interval"))?;
        Ok(Interval { start: start_date(&json!(start))?, ..interval })
    }

    fn steps(&self, week: &WorkingDays) -> Vec<Step> {
        let length = Days::new(self.sprint_weeks as u64 * 7);
        let mut start = self.start;
        (1..=self.sprint_count)
            .map(|iteration| {
                let next = start + length;
                let name = if self.is_innovation_last && iteration == self.sprint_count {
                    format!("{} Innovation and Planning", self.name)
                } else {
                    format!("{} Sprint {iteration}", self.name)
                };
                let step = Step { iteration, name, start, end: week.last_before(next) };
                start = next;
                step
            })
            .collect()
    }
}

fn start_date(value: &Value) -> Result<NaiveDate> {
    let date = optional_date(value)?.as_deref().and_then(parse_date);
    date.ok_or_else(|| invalid("Choose the day the Planning Interval starts."))
}

/// A project's intervals, oldest first, with the steps that make up each one.
pub fn intervals_of(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    let week = working_week(db, project_id)?;
    let mut intervals = db::rows(
        db,
        "SELECT id, name, start_date FROM intervals WHERE project_id = ? ORDER BY start_date, id",
        [project_id],
    )?;
    for interval in &mut intervals {
        let steps = Interval::find(db, interval["id"].as_i64().unwrap_or_default())?.steps(&week);
        interval["end_date"] = json!(steps.last().map(|step| step.end.to_string()));
        interval["steps"] = steps
            .iter()
            .map(|step| {
                json!({
                    "iteration": step.iteration,
                    "name": step.name,
                    "start_date": step.start.to_string(),
                    "end_date": step.end.to_string(),
                })
            })
            .collect();
    }
    Ok(intervals)
}

/// Gives a team a sprint for each step of the interval that it doesn't have one for yet.
fn add_sprints(db: &Connection, interval_id: i64, team_id: i64) -> Result<()> {
    let interval = Interval::find(db, interval_id)?;
    for step in interval.steps(&working_week(db, interval.project_id)?) {
        db.execute(
            "INSERT OR IGNORE INTO sprints (project_id, team_id, interval_id, iteration, name, start_date, end_date)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![
                interval.project_id,
                team_id,
                interval_id,
                step.iteration,
                step.name,
                step.start.to_string(),
                step.end.to_string()
            ],
        )?;
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct NewInterval {
    name: String,
    start_date: Value,
    sprint_count: i64,
    sprint_weeks: i64,
    #[serde(default)]
    is_innovation_last: bool,
}

/// Creates an interval, with sprints for every team.
pub async fn create_interval(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewInterval>,
) -> Result<Json<Value>> {
    let name = required_text(&new.name, "The Planning Interval's name", 50)?;
    let start = start_date(&new.start_date)?;
    if !(1..=12).contains(&new.sprint_count) || !(1..=6).contains(&new.sprint_weeks) {
        return Err(invalid("Choose 1 to 12 sprints, each 1 to 6 weeks long."));
    }
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Member)?;
    require_unused_name(&tx, project_id, &name, None)?;
    tx.execute(
        "INSERT INTO intervals (project_id, name, start_date, sprint_count, sprint_weeks, is_innovation_last)
         VALUES (?, ?, ?, ?, ?, ?)",
        params![project_id, name, start.to_string(), new.sprint_count, new.sprint_weeks, new.is_innovation_last],
    )?;
    let id = tx.last_insert_rowid();
    let teams: Vec<i64> = tx
        .prepare("SELECT id FROM teams WHERE project_id = ? ORDER BY id")?
        .query_map([project_id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for team_id in teams {
        add_sprints(&tx, id, team_id)?;
    }
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

fn require_unused_name(db: &Connection, project_id: i64, name: &str, except: Option<i64>) -> Result<()> {
    let used = "SELECT 1 FROM intervals WHERE project_id = ? AND name = ? AND id IS NOT ?";
    if db::exists(db, used, params![project_id, name, except])? {
        return Err(conflict("Another Planning Interval already has that name."));
    }
    Ok(())
}

fn has_started(db: &Connection, interval_id: i64) -> Result<bool> {
    Ok(db::exists(db, "SELECT 1 FROM sprints WHERE interval_id = ? AND status <> 'planned'", [interval_id])?)
}

#[derive(Deserialize)]
pub struct IntervalChanges {
    name: String,
    start_date: Value,
}

/// Renames an interval or moves it to another date, taking its sprints with it.
pub async fn update_interval(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<IntervalChanges>,
) -> Result<Json<Value>> {
    let name = required_text(&changes.name, "The Planning Interval's name", 50)?;
    let start = start_date(&changes.start_date)?;
    let mut db = app.db();
    let tx = db.transaction()?;
    let before = Interval::find(&tx, id)?;
    require_role(&tx, &user, before.project_id, Role::Member)?;
    require_unused_name(&tx, before.project_id, &name, Some(id))?;
    let is_moving = start != before.start;
    if is_moving && has_started(&tx, id)? {
        return Err(conflict("A sprint in this Planning Interval has started, so its dates can't move."));
    }
    let week = working_week(&tx, before.project_id)?;
    let old_steps = before.steps(&week);
    let after = Interval { name, start, ..before };
    tx.execute(
        "UPDATE intervals SET name = ?, start_date = ? WHERE id = ?",
        params![after.name, start.to_string(), id],
    )?;
    for (old, new) in old_steps.iter().zip(after.steps(&week)) {
        // Leave the names people have chosen for themselves.
        tx.execute(
            "UPDATE sprints SET name = ? WHERE interval_id = ? AND iteration = ? AND name = ?",
            params![new.name, id, new.iteration, old.name],
        )?;
        if is_moving {
            tx.execute(
                "UPDATE sprints SET start_date = ?, end_date = ? WHERE interval_id = ? AND iteration = ?",
                params![new.start.to_string(), new.end.to_string(), id, new.iteration],
            )?;
        }
    }
    tx.commit()?;
    done()
}

/// Deletes an interval with its sprints and objectives. The work items go back to the backlog.
pub async fn delete_interval(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, Interval::find(&tx, id)?.project_id, Role::Member)?;
    if has_started(&tx, id)? {
        return Err(conflict("A sprint in this Planning Interval has started, so it can't be deleted."));
    }
    tx.execute("DELETE FROM sprints WHERE interval_id = ?", [id])?;
    tx.execute("DELETE FROM intervals WHERE id = ?", [id])?;
    tx.commit()?;
    done()
}

#[derive(Deserialize)]
pub struct ForTeam {
    team_id: i64,
}

/// Brings a team into an interval, such as one that was added after it was planned.
pub async fn add_team_sprints(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(request): Json<ForTeam>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = Interval::find(&tx, id)?.project_id;
    require_role(&tx, &user, project_id, Role::Member)?;
    require_team(&tx, project_id, request.team_id)?;
    add_sprints(&tx, id, request.team_id)?;
    tx.commit()?;
    done()
}

fn require_team(db: &Connection, project_id: i64, team_id: i64) -> Result<()> {
    if db::exists(db, "SELECT 1 FROM teams WHERE id = ? AND project_id = ?", [team_id, project_id])? {
        Ok(())
    } else {
        Err(invalid("That team isn't in this project."))
    }
}

// Objectives

#[derive(Deserialize)]
pub struct Objective {
    description: String,
    /// Uncommitted objectives are planned for, but the team doesn't promise them.
    is_committed: bool,
    planned_value: Option<i64>,
    actual_value: Option<i64>,
}

impl Objective {
    fn checked(&self) -> Result<String> {
        if [self.planned_value, self.actual_value].iter().flatten().any(|value| !(0..=10).contains(value))
            || self.planned_value == Some(0)
        {
            return Err(invalid("Score business value from 1 to 10, or 0 for an objective that wasn't met."));
        }
        required_text(&self.description, "The objective", 500)
    }
}

#[derive(Deserialize)]
pub struct NewObjective {
    team_id: i64,
    #[serde(flatten)]
    objective: Objective,
}

pub async fn create_objective(
    State(app): State<App>,
    user: User,
    Path(interval_id): Path<i64>,
    Json(new): Json<NewObjective>,
) -> Result<Json<Value>> {
    let description = new.objective.checked()?;
    let db = app.db();
    let project_id = Interval::find(&db, interval_id)?.project_id;
    require_role(&db, &user, project_id, Role::Member)?;
    require_team(&db, project_id, new.team_id)?;
    db.execute(
        "INSERT INTO objectives (interval_id, team_id, description, is_committed, planned_value, actual_value)
         VALUES (?, ?, ?, ?, ?, ?)",
        params![
            interval_id,
            new.team_id,
            description,
            new.objective.is_committed,
            new.objective.planned_value,
            new.objective.actual_value
        ],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

fn require_objective(db: &Connection, user: &User, id: i64) -> Result<()> {
    let project_id = db::value(
        db,
        "SELECT project_id FROM objectives JOIN intervals ON intervals.id = interval_id WHERE objectives.id = ?",
        [id],
    )?;
    require_role(db, user, project_id.ok_or_else(|| not_found("That objective"))?, Role::Member)?;
    Ok(())
}

pub async fn update_objective(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(objective): Json<Objective>,
) -> Result<Json<Value>> {
    let description = objective.checked()?;
    let db = app.db();
    require_objective(&db, &user, id)?;
    db.execute(
        "UPDATE objectives SET description = ?, is_committed = ?, planned_value = ?, actual_value = ? WHERE id = ?",
        params![description, objective.is_committed, objective.planned_value, objective.actual_value, id],
    )?;
    done()
}

pub async fn delete_objective(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    require_objective(&db, &user, id)?;
    db.execute("DELETE FROM objectives WHERE id = ?", [id])?;
    done()
}

// Features

/// Checks one of a feature's scores, which use SAFe's scale. Null clears it.
pub fn checked_score(value: &Value) -> Result<Value> {
    match value.as_i64() {
        _ if value.is_null() => Ok(Value::Null),
        Some(1 | 2 | 3 | 5 | 8 | 13 | 20) => Ok(value.clone()),
        _ => Err(invalid("Score features 1, 2, 3, 5, 8, 13 or 20.")),
    }
}

/// Adds whatever else has to change so that a feature's interval always matches its sprint,
/// and nothing but a feature has an interval or scores.
pub fn keep_features_consistent(db: &Connection, current: &Value, fields: &mut Map<String, Value>) -> Result<()> {
    let latest = |fields: &Map<String, Value>, name: &str| fields.get(name).unwrap_or(&current[name]).clone();
    if latest(fields, "type") != "feature" {
        for name in SCORES.into_iter().chain(["interval_id"]) {
            if fields.get(name).is_some_and(|value| !value.is_null()) {
                return Err(invalid("Only features have a Planning Interval and scores."));
            }
            if !current[name].is_null() {
                fields.insert(name.into(), Value::Null);
            }
        }
        return Ok(());
    }
    let Some(sprint_id) = latest(fields, "sprint_id").as_i64() else { return Ok(()) };
    let sprints_interval: Option<i64> =
        db::value(db, "SELECT interval_id FROM sprints WHERE id = ?", [sprint_id])?.flatten();
    let is_choosing_interval = fields.contains_key("interval_id") && !fields.contains_key("sprint_id");
    if !is_choosing_interval {
        fields.insert("interval_id".into(), json!(sprints_interval));
    } else if fields["interval_id"] != json!(sprints_interval) {
        fields.insert("sprint_id".into(), Value::Null);
    }
    Ok(())
}
