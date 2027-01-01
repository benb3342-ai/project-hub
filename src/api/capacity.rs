//! Who has time for a team's work: people's days off, and how much of their week each team has.
//! The web interface works out the hours from these and the project's working week.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{check_date_order, optional_date};
use crate::auth::{Role, User, require_role};
use crate::calendar::parse_date;
use crate::error::{Result, conflict, forbidden, invalid, not_found};
use crate::{App, db};

/// The longest that someone can be off in one go. Anything longer is probably a mistyped year.
const MOST_DAYS: i64 = 366;

/// Viewers may be from outside the team, so they can't see when people are away.
pub async fn get(State(app): State<App>, user: User, Path(project_id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Member)?;
    let time_shares = db::rows(
        &db,
        "SELECT team_id, user_id, time_share FROM team_members JOIN teams ON teams.id = team_id WHERE project_id = ?",
        [project_id],
    )?;
    let days_off = db::rows(
        &db,
        "SELECT id, user_id, start_date, end_date, is_half FROM days_off
         WHERE user_id IN (SELECT user_id FROM memberships WHERE project_id = ?) ORDER BY start_date",
        [project_id],
    )?;
    Ok(Json(json!({ "time_shares": time_shares, "days_off": days_off })))
}

/// Checks that someone may plan a person's time: their own, or anyone's in a project they are an admin of.
fn require_say(db: &Connection, user: &User, project_id: i64, person_id: i64) -> Result<()> {
    let role = require_role(db, user, project_id, Role::Member)?;
    if person_id != user.id && role < Role::Admin {
        return Err(forbidden("Only a project admin can change someone else's time."));
    }
    let is_member = "SELECT 1 FROM memberships WHERE project_id = ? AND user_id = ?";
    if db::exists(db, is_member, [project_id, person_id])? { Ok(()) } else { Err(not_found("That person")) }
}

#[derive(Deserialize)]
pub struct TimeShare {
    /// A percentage of their working week.
    time_share: f64,
}

pub async fn set_time_share(
    State(app): State<App>,
    user: User,
    Path((team_id, person_id)): Path<(i64, i64)>,
    Json(TimeShare { time_share }): Json<TimeShare>,
) -> Result<Json<Value>> {
    if !(0.0..=100.0).contains(&time_share) {
        return Err(invalid("The time for a team must be from 0 to 100%."));
    }
    let db = app.db();
    let project_id = db::value(&db, "SELECT project_id FROM teams WHERE id = ?", [team_id])?;
    require_say(&db, &user, project_id.ok_or_else(|| not_found("That team"))?, person_id)?;
    let changed = db.execute(
        "UPDATE team_members SET time_share = ? WHERE team_id = ? AND user_id = ?",
        params![time_share, team_id, person_id],
    )?;
    if changed == 0 { Err(invalid("That person isn't in this team.")) } else { Ok(Json(json!({ "ok": true }))) }
}

#[derive(Deserialize)]
pub struct NewDaysOff {
    user_id: i64,
    start_date: Value,
    end_date: Value,
    #[serde(default)]
    is_half: bool,
}

pub async fn add_days_off(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(new): Json<NewDaysOff>,
) -> Result<Json<Value>> {
    let (Some(start), Some(end)) = (optional_date(&new.start_date)?, optional_date(&new.end_date)?) else {
        return Err(invalid("Choose the first and last day off."));
    };
    check_date_order(Some(&start), Some(&end))?;
    if parse_date(&end).zip(parse_date(&start)).is_none_or(|(end, start)| (end - start).num_days() >= MOST_DAYS) {
        return Err(invalid("Days off can cover at most a year at a time."));
    }
    let db = app.db();
    require_say(&db, &user, project_id, new.user_id)?;
    // Otherwise it wouldn't be clear whether two halves make a whole day.
    let overlaps = "SELECT 1 FROM days_off WHERE user_id = ? AND start_date <= ? AND end_date >= ?";
    if db::exists(&db, overlaps, params![new.user_id, end, start])? {
        return Err(conflict("They already have time off on some of those days. Remove that first."));
    }
    db.execute(
        "INSERT INTO days_off (user_id, start_date, end_date, is_half) VALUES (?, ?, ?, ?)",
        params![new.user_id, start, end, new.is_half],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

pub async fn delete_days_off(
    State(app): State<App>,
    user: User,
    Path((project_id, id)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let db = app.db();
    require_role(&db, &user, project_id, Role::Member)?;
    let person: Option<i64> = db::value(&db, "SELECT user_id FROM days_off WHERE id = ?", [id])?;
    require_say(&db, &user, project_id, person.ok_or_else(|| not_found("That time off"))?)?;
    db.execute("DELETE FROM days_off WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}
