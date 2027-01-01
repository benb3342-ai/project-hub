//! Repeating work: tasks that Project Hub creates by itself, such as patching every month.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use chrono::{Days, NaiveDate, Utc};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::details::{self, Details};
use super::{items, optional_date, required_text};
use crate::auth::{Role, User, require_role};
use crate::calendar::{Repetition, Unit, parse_date};
use crate::error::{Result, internal, invalid, not_found};
use crate::{App, db};

const MOST_REPEATS: i64 = 100;
/// The longest gap, in days, weeks or months.
const MOST_BETWEEN: u32 = 60;
const MOST_DAYS_TO_DO: i64 = 365;
/// Who the history and the inbox say made the work.
const MADE_BY: &str = "Repeating work";

/// Everything about a piece of repeating work. Changing it sends all of this again.
#[derive(Deserialize)]
pub struct Repeat {
    details: Details,
    start_date: Value,
    every: u32,
    unit: String,
    /// How many days after it starts each one is due, or nothing for no due date.
    due_after: Option<i64>,
    #[serde(default)]
    is_for_sprint: bool,
    #[serde(default)]
    is_paused: bool,
}

impl Repeat {
    /// Checks everything except the details, which depend on the project.
    fn repetition(&self) -> Result<Repetition> {
        let title = self.details.get("title").and_then(Value::as_str).unwrap_or_default();
        required_text(title, "The title", 300)?;
        let start = optional_date(&self.start_date)?.as_deref().and_then(parse_date);
        let start = start.ok_or_else(|| invalid("Choose the first day."))?;
        if !(1..=MOST_BETWEEN).contains(&self.every) {
            return Err(invalid(format!("Choose how often, from 1 to {MOST_BETWEEN}.")));
        }
        if self.due_after.is_some_and(|days| !(0..=MOST_DAYS_TO_DO).contains(&days)) {
            return Err(invalid(format!("It can be due up to {MOST_DAYS_TO_DO} days after it starts.")));
        }
        let unit = Unit::parse(&self.unit).ok_or_else(|| invalid("Choose days, weeks or months."))?;
        Ok(Repetition { start, every: self.every, unit })
    }
}

/// The server's date, which is UTC. In Britain in summer, the day's work appears at 1 am.
fn today() -> NaiveDate {
    Utc::now().date_naive()
}

pub async fn list(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    let mut repeats = db::rows(
        &db,
        "SELECT repeats.id, details, start_date, every, unit, due_after, is_for_sprint, is_paused, next_date,
                (SELECT key || '-' || number FROM live_items AS items JOIN projects ON projects.id = project_id
                 WHERE repeat_id = repeats.id ORDER BY items.id DESC LIMIT 1) AS last_key
         FROM repeats WHERE project_id = ? ORDER BY is_paused, next_date, id",
        [project_id],
    )?;
    for repeat in &mut repeats {
        let stored = repeat["details"].as_str().unwrap_or_default().to_owned();
        repeat["details"] = Value::Object(details::read(&db, project_id, &stored)?);
    }
    Ok(Json(repeats))
}

pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<Repeat>,
) -> Result<Json<Value>> {
    let repetition = new.repetition()?;
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Member)?;
    if db::value(&tx, "SELECT count(*) FROM repeats WHERE project_id = ?", [project_id])? >= Some(MOST_REPEATS) {
        return Err(invalid(format!("A project can have at most {MOST_REPEATS} kinds of repeating work.")));
    }
    tx.execute(
        "INSERT INTO repeats (project_id, details, start_date, every, unit, next_date, created_by)
         VALUES (?1, '{}', ?2, ?3, ?4, ?2, ?5)",
        params![project_id, repetition.start.to_string(), new.every, new.unit, user.id],
    )?;
    let id = tx.last_insert_rowid();
    save(&tx, id, project_id, &new, &repetition)?;
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(new): Json<Repeat>,
) -> Result<Json<Value>> {
    let repetition = new.repetition()?;
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = open(&tx, &user, id)?;
    save(&tx, id, project_id, &new, &repetition)?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// Stops some work repeating. What it has already created stays.
pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    open(&db, &user, id)?;
    db.execute("DELETE FROM repeats WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}

/// Finds some repeating work, checks the person can change it, and returns its project.
fn open(db: &Connection, user: &User, id: i64) -> Result<i64> {
    let project_id = db::value(db, "SELECT project_id FROM repeats WHERE id = ?", [id])?
        .ok_or_else(|| not_found("That repeating work"))?;
    require_role(db, user, project_id, Role::Member)?;
    Ok(project_id)
}

/// Saves what someone entered, and creates today's work straight away if there is any.
fn save(db: &Connection, id: i64, project_id: i64, new: &Repeat, repetition: &Repetition) -> Result<()> {
    let last: Option<String> = db::value(db, "SELECT last_date FROM repeats WHERE id = ?", [id])?.flatten();
    // Days that have gone by are left alone, and today's work is never created twice.
    let after_last = last.as_deref().and_then(parse_date).map(|last| last + Days::new(1));
    let next = repetition.on_or_after(after_last.map_or(today(), |day| day.max(today())));
    db.execute(
        "UPDATE repeats SET details = ?, start_date = ?, every = ?, unit = ?, due_after = ?, is_for_sprint = ?,
                is_paused = ?, next_date = ? WHERE id = ?",
        params![
            json!(details::checked(db, project_id, &new.details)?).to_string(),
            repetition.start.to_string(),
            new.every,
            new.unit,
            new.due_after,
            new.is_for_sprint,
            new.is_paused,
            next.to_string(),
            id,
        ],
    )?;
    if !new.is_paused && next <= today() {
        create_work(db, id, today())?;
    }
    Ok(())
}

/// Creates work that is due, now and then every ten minutes.
pub async fn keep_creating(app: App) {
    loop {
        let app = app.clone();
        let _ = tokio::task::spawn_blocking(move || create_due(&app, today())).await;
        tokio::time::sleep(Duration::from_secs(10 * 60)).await;
    }
}

/// Creates all the repeating work that is due. A problem with one doesn't hold up the others.
pub fn create_due(app: &App, today: NaiveDate) {
    let mut db = app.db();
    let due = due_by(&db, today).unwrap_or_else(|problem| {
        eprintln!("error: could not look for repeating work: {}", problem.message);
        Vec::new()
    });
    for id in due {
        let mut create = || -> Result<()> {
            let tx = db.transaction()?;
            create_work(&tx, id, today)?;
            Ok(tx.commit()?)
        };
        if let Err(problem) = create() {
            eprintln!("error: could not create repeating work {id}: {}", problem.message);
        }
    }
}

fn due_by(db: &Connection, today: NaiveDate) -> Result<Vec<i64>> {
    Ok(db
        .prepare("SELECT id FROM repeats WHERE NOT is_paused AND next_date <= ?
                    AND project_id IN (SELECT id FROM projects WHERE archived_at IS NULL AND deleted_at IS NULL) ORDER BY next_date, id")?
        .query_map([today.to_string()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Creates one piece of work. If the server was off for a while, only the latest day it missed
/// counts, so nobody comes back to a pile of old tasks.
fn create_work(db: &Connection, id: i64, today: NaiveDate) -> Result<()> {
    let row =
        db::row(db, "SELECT * FROM repeats WHERE id = ?", [id])?.ok_or_else(|| not_found("That repeating work"))?;
    let number = |name: &str| row[name].as_i64().unwrap_or_default();
    let text = |name: &str| row[name].as_str().unwrap_or_default();
    let project_id = number("project_id");
    let repetition = Repetition {
        start: parse_date(text("start_date")).ok_or_else(|| internal("repeating work has no first day"))?,
        every: number("every") as u32,
        unit: Unit::parse(text("unit")).ok_or_else(|| internal("repeating work has an unknown unit"))?,
    };
    let tomorrow = today + Days::new(1);
    let day = repetition.last_before(tomorrow).ok_or_else(|| internal("repeating work isn't due yet"))?;

    let mut fields = details::read(db, project_id, text("details"))?;
    let title = fields.remove("title").unwrap_or_default();
    fields.insert("start_date".into(), json!(day.to_string()));
    if let Some(days) = row["due_after"].as_u64() {
        fields.insert("due_date".into(), json!((day + Days::new(days)).to_string()));
    }
    // Epics and features aren't planned into sprints.
    let is_large = fields.get("type").is_some_and(|kind| kind == "epic" || kind == "feature");
    if row["is_for_sprint"] == true && !is_large {
        let sprint: Option<i64> = db::value(
            db,
            "SELECT id FROM sprints WHERE status = 'active'
               AND team_id = coalesce(?, (SELECT min(id) FROM teams WHERE project_id = ?))",
            params![fields.get("team_id").and_then(Value::as_i64), project_id],
        )?;
        fields.extend(sprint.map(|sprint| ("sprint_id".to_owned(), json!(sprint))));
    }

    let owner = User { id: number("created_by"), is_admin: false };
    let item_id =
        items::insert_automatically(db, &owner, project_id, title.as_str().unwrap_or_default(), fields, MADE_BY)?;
    db.execute("UPDATE items SET repeat_id = ? WHERE id = ?", [id, item_id])?;
    db.execute(
        "UPDATE repeats SET last_date = ?, next_date = ? WHERE id = ?",
        params![day.to_string(), repetition.on_or_after(tomorrow).to_string(), id],
    )?;
    Ok(())
}
