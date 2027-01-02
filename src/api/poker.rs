//! Planning poker: everyone in a team picks a card in secret, then all the cards are shown at once.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::amount;
use crate::auth::{Role, User, require_role};
use crate::error::{Result, conflict, invalid, not_found};
use crate::{App, db};

/// Checks the person is in the team's project, and returns the project. Estimating is for its members, not viewers.
fn open_team(db: &Connection, user: &User, team_id: i64) -> Result<i64> {
    let project_id = db::value(db, "SELECT project_id FROM teams WHERE id = ?", [team_id])?;
    let project_id = project_id.ok_or_else(|| not_found("That team"))?;
    require_role(db, user, project_id, Role::Member)?;
    Ok(project_id)
}

/// What the team is estimating and whether the cards are showing. Work that has since been
/// deleted, moved away or made private ends the round.
fn round(db: &Connection, team_id: i64, project_id: i64) -> Result<Option<(i64, bool)>> {
    let sql = "SELECT item_id, is_shown FROM poker_rounds JOIN live_items AS items ON items.id = item_id
               WHERE poker_rounds.team_id = ? AND project_id = ? AND NOT is_private";
    Ok(db
        .prepare_cached(sql)?
        .query_map([team_id, project_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .next()
        .transpose()?)
}

pub async fn get(State(app): State<App>, user: User, Path(team_id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    let project_id = open_team(&db, &user, team_id)?;
    let Some((item_id, is_shown)) = round(&db, team_id, project_id)? else {
        return Ok(Json(json!({ "item_id": null, "is_shown": false, "cards": [] })));
    };
    // Until they are shown, people only learn who has picked a card, and what their own says.
    let cards = db::rows(
        &db,
        "SELECT user_id, name AS user_name, CASE WHEN ?2 OR user_id = ?3 THEN points END AS points
         FROM poker_cards JOIN users ON users.id = user_id WHERE team_id = ?1 ORDER BY name COLLATE NOCASE",
        params![team_id, is_shown, user.id],
    )?;
    Ok(Json(json!({ "item_id": item_id, "is_shown": is_shown, "cards": cards })))
}

#[derive(Deserialize)]
pub struct Choice {
    item_id: i64,
}

/// Starts estimating a piece of work, or estimates the same one again.
pub async fn start(
    State(app): State<App>,
    user: User,
    Path(team_id): Path<i64>,
    Json(choice): Json<Choice>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = open_team(&tx, &user, team_id)?;
    let sql = "SELECT is_private FROM live_items WHERE id = ? AND project_id = ? AND type NOT IN ('epic', 'feature')";
    match db::value::<bool>(&tx, sql, [choice.item_id, project_id])? {
        None => return Err(invalid("Choose a story, task or bug in this project.")),
        Some(true) => {
            return Err(invalid("Private work can't be estimated together, because not everyone can see it."));
        }
        Some(false) => {}
    }
    // Deleting the old round takes its cards with it.
    tx.execute("DELETE FROM poker_rounds WHERE team_id = ?", [team_id])?;
    tx.execute("INSERT INTO poker_rounds (team_id, item_id) VALUES (?, ?)", [team_id, choice.item_id])?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Card {
    /// What the person thinks they are estimating, in case the team has just moved on.
    item_id: i64,
    /// Nothing means they aren't sure.
    points: Option<f64>,
}

pub async fn pick(
    State(app): State<App>,
    user: User,
    Path(team_id): Path<i64>,
    Json(card): Json<Card>,
) -> Result<Json<Value>> {
    let points = card.points.map(|points| amount(points, "An estimate")).transpose()?;
    let db = app.db();
    let project_id = open_team(&db, &user, team_id)?;
    match round(&db, team_id, project_id)? {
        Some((item_id, false)) if item_id == card.item_id => {}
        Some((item_id, true)) if item_id == card.item_id => {
            return Err(conflict("The cards are already showing. Estimate it again to change yours."));
        }
        _ => return Err(conflict("The team has moved on to something else.")),
    }
    db.execute(
        "INSERT OR REPLACE INTO poker_cards (team_id, user_id, points) VALUES (?, ?, ?)",
        params![team_id, user.id, points],
    )?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn show(State(app): State<App>, user: User, Path(team_id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    open_team(&db, &user, team_id)?;
    if !db::exists(&db, "SELECT 1 FROM poker_cards WHERE team_id = ?", [team_id])? {
        return Err(conflict("Nobody has picked a card yet."));
    }
    db.execute("UPDATE poker_rounds SET is_shown = 1 WHERE team_id = ?", [team_id])?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn stop(State(app): State<App>, user: User, Path(team_id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    open_team(&db, &user, team_id)?;
    db.execute("DELETE FROM poker_rounds WHERE team_id = ?", [team_id])?;
    Ok(Json(json!({ "ok": true })))
}
