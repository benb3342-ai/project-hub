//! Retrospectives: what went well in a sprint, what didn't, and actions that become work items.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::types::check_word;
use super::{items, required_text};
use crate::auth::{Role, User, require_role};
use crate::error::{Result, conflict, forbidden, invalid, not_found};
use crate::{App, db};

const LISTS: [&str; 3] = ["good", "bad", "action"];
const MOST_TEXT: usize = 1000;
const MOST_CARDS: i64 = 500;

/// Finds the project of a sprint, and checks the person is one of its members.
/// Viewers may be from outside the team, so they can't read what was said.
fn open_sprint(db: &Connection, user: &User, sprint_id: i64) -> Result<(i64, Role)> {
    let project_id = db::value(db, "SELECT project_id FROM sprints WHERE id = ?", [sprint_id])?;
    let project_id = project_id.ok_or_else(|| not_found("That sprint"))?;
    Ok((project_id, require_role(db, user, project_id, Role::Member)?))
}

pub async fn get(State(app): State<App>, user: User, Path(sprint_id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    let (project_id, _) = open_sprint(&db, &user, sprint_id)?;
    // A work item that has moved to another project still counts, but has no name, because
    // this person may not be able to open that project.
    Ok(Json(json!(db::rows(
        &db,
        "SELECT retro_cards.id, list, text, user_id, users.name AS user_name, made.id IS NOT NULL AS is_made,
                items.id AS item_id, projects.key || '-' || items.number AS item_key, states.name AS state_name,
                states.category
         FROM retro_cards JOIN users ON users.id = user_id
         LEFT JOIN live_items AS made ON made.id = item_id
         LEFT JOIN live_items AS items ON items.id = item_id AND items.project_id = ?2
         LEFT JOIN projects ON projects.id = items.project_id
         LEFT JOIN states ON states.id = items.state_id
         WHERE retro_cards.sprint_id = ?1 ORDER BY retro_cards.position, retro_cards.id",
        [sprint_id, project_id],
    )?)))
}

#[derive(Deserialize)]
pub struct NewCard {
    list: String,
    text: String,
}

fn checked_text(text: &str) -> Result<String> {
    required_text(text, "The card", MOST_TEXT)
}

pub async fn add_card(
    State(app): State<App>,
    user: User,
    Path(sprint_id): Path<i64>,
    Json(new): Json<NewCard>,
) -> Result<Json<Value>> {
    let text = checked_text(&new.text)?;
    check_word(&new.list, &LISTS, "a list in a retrospective")?;
    let db = app.db();
    open_sprint(&db, &user, sprint_id)?;
    if db::exists(&db, "SELECT 1 FROM sprints WHERE id = ? AND status = 'planned'", [sprint_id])? {
        return Err(conflict("The retrospective opens once the sprint starts."));
    }
    if db::value(&db, "SELECT count(*) FROM retro_cards WHERE sprint_id = ?", [sprint_id])? >= Some(MOST_CARDS) {
        return Err(invalid(format!("A retrospective can have at most {MOST_CARDS} cards.")));
    }
    db.execute(
        &format!(
            "INSERT INTO retro_cards (sprint_id, list, text, user_id, position, created_at)
             VALUES (?1, ?2, ?3, ?4, (SELECT coalesce(max(position), -1) + 1 FROM retro_cards
                                      WHERE sprint_id = ?1 AND list = ?2), {})",
            db::NOW
        ),
        params![sprint_id, new.list, text, user.id],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

struct Card {
    sprint_id: i64,
    project_id: i64,
    list: String,
    author: i64,
    /// What the person looking at it can do in the project.
    role: Role,
}

impl Card {
    fn open(db: &Connection, user: &User, id: i64) -> Result<Card> {
        let (sprint_id, list, author) = db
            .query_row("SELECT sprint_id, list, user_id FROM retro_cards WHERE id = ?", [id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .optional()?
            .ok_or_else(|| not_found("That card"))?;
        let (project_id, role) = open_sprint(db, user, sprint_id)?;
        Ok(Card { sprint_id, project_id, list, author, role })
    }

    /// These are people's own words, so others can move a card but not change what it says.
    fn require_author(&self, user: &User) -> Result<()> {
        if self.author == user.id || self.role == Role::Admin {
            Ok(())
        } else {
            Err(forbidden("Only the person who wrote a card, or a project admin, can change or delete it."))
        }
    }
}

#[derive(Deserialize)]
pub struct CardChanges {
    text: Option<String>,
    list: Option<String>,
    /// Where it should go in its list, counting from 0. Leave out for the end when it changes list.
    position: Option<usize>,
}

pub async fn update_card(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(changes): Json<CardChanges>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let card = Card::open(&tx, &user, id)?;
    if let Some(text) = changes.text {
        card.require_author(&user)?;
        tx.execute("UPDATE retro_cards SET text = ? WHERE id = ?", params![checked_text(&text)?, id])?;
    }
    if changes.list.is_some() || changes.position.is_some() {
        let list = changes.list.unwrap_or(card.list);
        check_word(&list, &LISTS, "a list in a retrospective")?;
        let mut order: Vec<i64> = tx
            .prepare("SELECT id FROM retro_cards WHERE sprint_id = ? AND list = ? AND id <> ? ORDER BY position, id")?
            .query_map(params![card.sprint_id, list, id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        order.insert(changes.position.unwrap_or(order.len()).min(order.len()), id);
        for (position, other) in order.iter().enumerate() {
            tx.execute("UPDATE retro_cards SET position = ? WHERE id = ?", [position as i64, *other])?;
        }
        tx.execute("UPDATE retro_cards SET list = ? WHERE id = ?", params![list, id])?;
    }
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete_card(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    Card::open(&db, &user, id)?.require_author(&user)?;
    db.execute("DELETE FROM retro_cards WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}

/// Makes a work item from an action. The body is the same as for creating any other work item.
pub async fn create_item(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(mut fields): Json<Map<String, Value>>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let card = Card::open(&tx, &user, id)?;
    if card.list != "action" {
        return Err(invalid("Move the card to Actions first."));
    }
    let made = "SELECT 1 FROM retro_cards JOIN live_items AS items ON items.id = item_id WHERE retro_cards.id = ?";
    if db::viewing_as(&tx, db::ITSELF, || db::exists(&tx, made, [id]))? {
        return Err(conflict("This action already has a work item."));
    }
    let title = fields.remove("title").unwrap_or_default();
    let item_id = items::insert(&tx, &user, card.project_id, title.as_str().unwrap_or_default(), fields)?;
    tx.execute("UPDATE retro_cards SET item_id = ? WHERE id = ?", [item_id, id])?;
    let item = items::full_item(&tx, &user, item_id)?;
    tx.commit()?;
    Ok(Json(item))
}
