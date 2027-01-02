//! Sprints that start and finish by themselves. When one ends, its unfinished work moves to the next.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use chrono::{Days, NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{items, sprints};
use crate::auth::{Role, User, require_role};
use crate::calendar::parse_date;
use crate::error::{Result, invalid, not_found};
use crate::{App, db};

const MADE_BY: &str = "Automatic sprints";
const MOST_WEEKS: u64 = 8;

#[derive(Deserialize)]
pub struct NewRoutine {
    /// How long each new sprint is.
    weeks: u64,
    /// When the first one starts, for a team that has no sprints with dates.
    starts_on: Option<String>,
}

fn open_team(db: &Connection, user: &User, team_id: i64) -> Result<i64> {
    let project_id = db::value(db, "SELECT project_id FROM teams WHERE id = ?", [team_id])?;
    let project_id = project_id.ok_or_else(|| not_found("That team"))?;
    require_role(db, user, project_id, Role::Admin)?;
    Ok(project_id)
}

/// Turns it on for a team, or changes it, and does anything that is already due.
pub async fn set(
    State(app): State<App>,
    user: User,
    Path(team_id): Path<i64>,
    Json(new): Json<NewRoutine>,
) -> Result<Json<Value>> {
    if !(1..=MOST_WEEKS).contains(&new.weeks) {
        return Err(invalid(format!("Sprints can last 1 to {MOST_WEEKS} weeks.")));
    }
    let today = Utc::now().date_naive();
    let starts_on = match new.starts_on.as_deref().filter(|day| !day.is_empty()) {
        Some(day) => parse_date(day).ok_or_else(|| invalid("Enter the first day as a date, such as 2027-01-04."))?,
        None => today,
    };
    let mut db = app.db();
    let tx = db.transaction()?;
    open_team(&tx, &user, team_id)?;
    tx.execute(
        "INSERT OR REPLACE INTO sprint_routines (team_id, weeks, starts_on, user_id) VALUES (?, ?, ?, ?)",
        params![team_id, new.weeks as i64, starts_on.to_string(), user.id],
    )?;
    run(&tx, team_id, today)?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// Turns it off. The sprints stay as they are.
pub async fn stop(State(app): State<App>, user: User, Path(team_id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    open_team(&db, &user, team_id)?;
    db.execute("DELETE FROM sprint_routines WHERE team_id = ?", [team_id])?;
    Ok(Json(json!({ "ok": true })))
}

/// Starts and finishes sprints that are due, now and then every ten minutes.
pub async fn keep_running(app: App) {
    loop {
        let app = app.clone();
        let _ = tokio::task::spawn_blocking(move || run_due(&app, Utc::now().date_naive())).await;
        tokio::time::sleep(Duration::from_secs(10 * 60)).await;
    }
}

/// Does what is due for every team. A problem with one doesn't hold up the others.
pub fn run_due(app: &App, today: NaiveDate) {
    let mut db = app.db();
    let teams = teams(&db).unwrap_or_else(|problem| {
        eprintln!("error: could not look for automatic sprints: {}", problem.message);
        Vec::new()
    });
    for team_id in teams {
        let mut attempt = || -> Result<()> {
            let tx = db.transaction()?;
            run(&tx, team_id, today)?;
            Ok(tx.commit()?)
        };
        if let Err(problem) = attempt() {
            eprintln!("error: could not run the sprints of team {team_id}: {}", problem.message);
        }
    }
}

fn teams(db: &Connection) -> Result<Vec<i64>> {
    Ok(db
        .prepare(
            "SELECT team_id FROM sprint_routines JOIN teams ON teams.id = team_id JOIN projects ON projects.id = project_id
             WHERE archived_at IS NULL AND deleted_at IS NULL",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

struct Team {
    id: i64,
    project_id: i64,
    days: u64,
    starts_on: NaiveDate,
    /// Whoever turned this on.
    owner: User,
}

/// A sprint that has its dates.
struct Dated {
    id: i64,
    start: NaiveDate,
    end: NaiveDate,
}

fn run(db: &Connection, team_id: i64, today: NaiveDate) -> Result<()> {
    // Private work moves on with the rest.
    db::viewing_as(db, db::ITSELF, || {
        let sql = "SELECT project_id, weeks, starts_on, user_id FROM sprint_routines JOIN teams ON teams.id = team_id
                   WHERE team_id = ?";
        let team = db.query_row(sql, [team_id], |row| {
            Ok(Team {
                id: team_id,
                project_id: row.get(0)?,
                days: row.get::<_, i64>(1)? as u64 * 7,
                starts_on: parse_date(&row.get::<_, String>(2)?).unwrap_or(today),
                owner: User::behind_the_scenes(row.get(3)?),
            })
        })?;

        let mut running = find(db, &team, "status = 'active'")?;
        let next = next_sprint(db, &team, today)?;
        if let Some(over) = running.take_if(|sprint| sprint.end < today) {
            for item in sprints::finish(db, over.id, team.project_id)? {
                let change = Map::from_iter([("sprint_id".to_owned(), json!(next.id))]);
                items::change_by_itself(db, &team.owner, item, change, MADE_BY)?;
            }
        }
        if running.is_none() && next.start <= today {
            sprints::begin(db, next.id, team.project_id)?;
            // There is always one to plan ahead for.
            next_sprint(db, &team, today)?;
        }
        Ok(())
    })
}

/// `which` is always one of our own conditions, never something a person typed.
fn find(db: &Connection, team: &Team, which: &str) -> Result<Option<Dated>> {
    let sql = format!("SELECT id, start_date, end_date FROM sprints WHERE team_id = ? AND {which} LIMIT 1");
    let found = db.prepare_cached(&sql)?.query_row([team.id], |row| {
        Ok((row.get(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, Option<String>>(2)?))
    });
    let day = |text: Option<String>| text.as_deref().and_then(parse_date);
    Ok(found.optional()?.and_then(|(id, start, end)| Some(Dated { id, start: day(start)?, end: day(end)? })))
}

/// The sprint to start next. It is made if there isn't one, and given dates if it has none or they have gone by.
fn next_sprint(db: &Connection, team: &Team, today: NaiveDate) -> Result<Dated> {
    let planned =
        "SELECT id FROM sprints WHERE team_id = ? AND status = 'planned' ORDER BY start_date IS NULL, start_date, id";
    let planned: Option<i64> = db::value(db, planned, [team.id])?;
    let dated = match planned {
        Some(id) => find(db, team, &format!("id = {id} AND start_date IS NOT NULL AND end_date IS NOT NULL"))?,
        None => None,
    };
    let (mut start, mut end) = match dated {
        Some(sprint) if sprint.end >= today => return Ok(sprint),
        Some(sprint) => (sprint.start, sprint.end),
        None => dates_after_last(db, team)?,
    };
    // If Project Hub was off for a while, keep to the same day of the week.
    while end < today {
        (start, end) = (start + Days::new(team.days), end + Days::new(team.days));
    }
    let id = match planned {
        Some(id) => id,
        None => {
            db.execute(
                "INSERT INTO sprints (project_id, team_id, name, goal) VALUES (?, ?, ?, '')",
                params![team.project_id, team.id, next_name(db, team)?],
            )?;
            db.last_insert_rowid()
        }
    };
    db.execute(
        "UPDATE sprints SET start_date = ?, end_date = ? WHERE id = ?",
        params![start.to_string(), end.to_string(), id],
    )?;
    Ok(Dated { id, start, end })
}

/// Follows the team's latest sprint, and its pattern: if sprints end on a Friday, they go on doing so.
fn dates_after_last(db: &Connection, team: &Team) -> Result<(NaiveDate, NaiveDate)> {
    let last = "start_date IS NOT NULL AND end_date IS NOT NULL ORDER BY end_date DESC, id DESC";
    let Some(last) = find(db, team, last)? else {
        return Ok((team.starts_on, team.starts_on + Days::new(team.days - 1)));
    };
    let gap = team.days as i64 - (last.end - last.start).num_days();
    let start = if (1..=7).contains(&gap) { last.start + Days::new(team.days) } else { last.end + Days::new(1) };
    let length = if (1..=7).contains(&gap) { team.days - gap as u64 } else { team.days - 1 };
    Ok((start, start + Days::new(length)))
}

/// "Sprint 12" is followed by "Sprint 13".
fn next_name(db: &Connection, team: &Team) -> Result<String> {
    let last: Option<String> =
        db::value(db, "SELECT name FROM sprints WHERE team_id = ? ORDER BY end_date DESC, id DESC", [team.id])?;
    let Some(last) = last else { return Ok("Sprint 1".into()) };
    let words = last.trim_end_matches(|letter: char| letter.is_ascii_digit());
    let name = match last[words.len()..].parse::<u32>() {
        Ok(number) => format!("{words}{}", number.saturating_add(1)),
        Err(_) => format!("{last} 2"),
    };
    Ok(if name.chars().count() > 100 { "Next sprint".into() } else { name })
}
