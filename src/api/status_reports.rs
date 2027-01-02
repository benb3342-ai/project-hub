//! Status reports: one page for a manager, with a few words from the team and figures from the project.
//!
//! The figures are worked out once, when the report is written, so a report says the same whenever it is read.
//! They never include rates or costs, because viewers can read reports.

use axum::Json;
use axum::extract::{Path, State};
use chrono::{Days, NaiveDate, Utc};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{baselines, optional_date};
use crate::auth::{Role, User, require_role};
use crate::calendar::parse_date;
use crate::error::{Result, forbidden, internal, invalid, not_found};
use crate::{App, db};

const HEALTHS: [&str; 3] = ["on_track", "at_risk", "off_track"];
/// How many days a report can look back, and forward.
const PERIODS: [i64; 3] = [7, 14, 30];
/// A report should fit on a page, so longer lists are cut short. Their counts are always whole.
const MOST_LISTED: usize = 10;
const MOST_WORDS: usize = 5_000;

#[derive(Deserialize)]
pub struct Words {
    health: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    risks: String,
}

impl Words {
    fn check(&self) -> Result<()> {
        if !HEALTHS.contains(&self.health.as_str()) {
            return Err(invalid("Say whether the project is on track, at risk or off track."));
        }
        if [&self.summary, &self.risks].iter().any(|text| text.chars().count() > MOST_WORDS) {
            return Err(invalid(format!("Each part of a report can be at most {MOST_WORDS} characters.")));
        }
        Ok(())
    }
}

#[derive(Deserialize)]
pub struct NewReport {
    #[serde(flatten)]
    words: Words,
    period: i64,
    /// Today, where the person is.
    #[serde(default)]
    day: Value,
}

/// Latest first, without their figures.
pub async fn list(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    Ok(Json(db::rows(
        &db,
        "SELECT status_reports.id, day, health, summary, name AS created_by_name
         FROM status_reports JOIN users ON users.id = created_by WHERE project_id = ? ORDER BY status_reports.id DESC",
        [project_id],
    )?))
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewReport>,
) -> Result<Json<Value>> {
    new.words.check()?;
    if !PERIODS.contains(&new.period) {
        return Err(invalid("A report can cover the last 7, 14 or 30 days."));
    }
    let day = optional_date(&new.day)?.as_deref().and_then(parse_date).unwrap_or_else(|| Utc::now().date_naive());
    let db = app.db();
    require_role(&db, &user, project_id, Role::Member)?;
    // Anyone in the project can read a report, so it leaves out private work.
    let figures = db::viewing_as(&db, db::NOBODY, || figures(&db, project_id, day, new.period))?;
    db.execute(
        &format!(
            "INSERT INTO status_reports (project_id, day, period, health, summary, risks, figures, created_by, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, {})",
            db::NOW
        ),
        params![
            project_id,
            day.to_string(),
            new.period,
            new.words.health,
            new.words.summary.trim(),
            new.words.risks.trim(),
            figures.to_string(),
            user.id
        ],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

pub async fn get(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    let mut report = db::row(
        &db,
        "SELECT status_reports.id, project_id, day, period, health, summary, risks, figures, created_by,
                name AS created_by_name
         FROM status_reports JOIN users ON users.id = created_by WHERE status_reports.id = ?",
        [id],
    )?
    .ok_or_else(|| not_found("That report"))?;
    require_role(&db, &user, report["project_id"].as_i64().unwrap_or_default(), Role::Viewer)?;
    report["figures"] = serde_json::from_str(report["figures"].as_str().unwrap_or_default()).map_err(internal)?;
    Ok(Json(report))
}

/// Only its author, or a project admin, can change what a report says.
fn require_say(db: &Connection, user: &User, id: i64) -> Result<()> {
    let found = db::row(db, "SELECT project_id, created_by FROM status_reports WHERE id = ?", [id])?;
    let found = found.ok_or_else(|| not_found("That report"))?;
    let role = require_role(db, user, found["project_id"].as_i64().unwrap_or_default(), Role::Member)?;
    if role < Role::Admin && found["created_by"] != user.id {
        return Err(forbidden("Only the person who wrote this report, or a project admin, can change it."));
    }
    Ok(())
}

/// Changes the words. The figures stay as they were.
pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(words): Json<Words>,
) -> Result<Json<Value>> {
    words.check()?;
    let db = app.db();
    require_say(&db, &user, id)?;
    db.execute(
        "UPDATE status_reports SET health = ?, summary = ?, risks = ? WHERE id = ?",
        params![words.health, words.summary.trim(), words.risks.trim(), id],
    )?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    require_say(&db, &user, id)?;
    db.execute("DELETE FROM status_reports WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}

/// The work that reports count. Epics and features are left out, because they group other work.
const WORK: &str = "SELECT items.id, key || '-' || number AS key, title, start_date, due_date, category, state_since,
        items.created_at, EXISTS (SELECT 1 FROM dependencies JOIN live_items AS others ON others.id = waits_for_id
                            JOIN states ON states.id = others.state_id
                            WHERE item_id = items.id AND category NOT IN ('done', 'cancelled')) AS is_blocked,
        (SELECT name FROM users WHERE id = assignee_id) AS assignee
    FROM live_items AS items JOIN projects ON projects.id = items.project_id JOIN states ON states.id = state_id
    WHERE items.project_id = ?1 AND type NOT IN ('epic', 'feature') AND category <> 'cancelled'";

fn figures(db: &Connection, project_id: i64, day: NaiveDate, period: i64) -> Result<Value> {
    let days = Days::new(period.unsigned_abs());
    let (since, soon) = ((day - days).to_string(), (day + days).to_string());
    let day = day.to_string();
    let listed = |condition: &str, order: &str| -> Result<Value> {
        // The comparison of dates is always true. It lets each condition use only the dates it needs.
        let sql = format!(
            "WITH work AS ({WORK}) SELECT key, title, due_date, assignee FROM work
             WHERE {condition} AND ?2 <= ?3 AND ?3 <= ?4 ORDER BY {order}"
        );
        let mut found = db::rows(db, &sql, params![project_id, since, day, soon])?;
        let count = found.len();
        found.truncate(MOST_LISTED);
        Ok(json!({ "count": count, "items": found }))
    };
    let progress = db::row(
        db,
        &format!(
            "WITH work AS ({WORK}) SELECT count(*) AS total, count(*) FILTER (WHERE category = 'done') AS done,
                    count(*) FILTER (WHERE category = 'in_progress') AS in_progress,
                    count(*) FILTER (WHERE date(created_at) > ?2) AS added FROM work"
        ),
        params![project_id, since],
    )?;
    Ok(json!({
        "progress": progress,
        "finished": listed("category = 'done' AND date(state_since) > ?2", "state_since DESC")?,
        "overdue": listed("category <> 'done' AND due_date < ?3", "due_date")?,
        // Work that should be under way, but waits for something else.
        "held_up": listed("category <> 'done' AND is_blocked AND (category = 'in_progress' OR start_date <= ?3)", "due_date")?,
        "coming": listed("category <> 'done' AND due_date BETWEEN ?3 AND ?4", "due_date")?,
        "moved": moved(db, project_id, &since)?,
        "milestones": milestones(db, project_id)?,
        "plan": plan(db, project_id)?,
    }))
}

/// Work whose due date has changed in the period, with what it was before and is now.
fn moved(db: &Connection, project_id: i64, since: &str) -> Result<Value> {
    let mut found = db::rows(
        db,
        &format!(
            "WITH work AS ({WORK}), changes AS (
                 SELECT item_id, old_value, row_number() OVER (PARTITION BY item_id ORDER BY id) AS place
                 FROM activity WHERE field = 'due_date' AND date(created_at) > ?2)
             SELECT key, title, old_value AS before, due_date AS now FROM work JOIN changes ON item_id = work.id
             WHERE place = 1 AND old_value IS NOT NULL AND due_date IS NOT NULL AND old_value <> due_date
             ORDER BY julianday(due_date) - julianday(old_value) DESC"
        ),
        params![project_id, since],
    )?;
    let count = found.len();
    found.truncate(MOST_LISTED);
    Ok(json!({ "count": count, "items": found }))
}

/// Each milestone with how much of its work is done, counted as `web/src/milestones.tsx` does: work inside
/// something that is linked counts too, and parents aren't counted themselves.
fn milestones(db: &Connection, project_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "WITH RECURSIVE linked(id, milestone_id) AS (
             SELECT id, milestone_id FROM live_items WHERE project_id = ?1 AND milestone_id IS NOT NULL
             UNION ALL
             SELECT children.id, linked.milestone_id FROM live_items AS children JOIN linked ON parent_id = linked.id
             WHERE children.milestone_id IS NULL),
         work AS (
             SELECT linked.id, linked.milestone_id, parent_id, category
             FROM linked JOIN live_items AS items ON items.id = linked.id JOIN states ON states.id = state_id
             WHERE category <> 'cancelled'),
         pieces AS (
             SELECT * FROM work WHERE NOT EXISTS (
                 SELECT 1 FROM work AS inner_work
                 WHERE inner_work.parent_id = work.id AND inner_work.milestone_id = work.milestone_id))
         SELECT name, date, is_reached,
                (SELECT count(*) FROM pieces WHERE milestone_id = milestones.id) AS total,
                (SELECT count(*) FROM pieces WHERE milestone_id = milestones.id AND category = 'done') AS done
         FROM milestones WHERE project_id = ?1 ORDER BY date, id",
        [project_id],
    )?)
}

/// When the plan ends, and how that compares with the latest baseline.
fn plan(db: &Connection, project_id: i64) -> Result<Value> {
    let end: Option<String> = db::value::<Option<String>>(
        db,
        "SELECT max(coalesce(due_date, start_date)) FROM live_items AS items JOIN states ON states.id = state_id
         WHERE items.project_id = ? AND category <> 'cancelled'",
        [project_id],
    )?
    .flatten();
    let mut plan = json!({ "end": end, "baseline": null });
    if let Some(baseline) = baselines::list(db, project_id)?.first() {
        let found = baselines::comparison(db, project_id, baseline["id"].as_i64().unwrap_or_default())?;
        plan["baseline"] =
            json!({ "name": baseline["name"], "end": found["end"]["date"], "slip": found["end"]["slip"] });
    }
    Ok(plan)
}
