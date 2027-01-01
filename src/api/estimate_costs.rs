//! The parts of an estimate that aren't hours: materials, licences, travel and anything else that is bought.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::estimate_versions;
use super::estimates::open_draft;
use super::types::check_word;
use super::{amount, required_text};
use crate::auth::User;
use crate::error::{Result, invalid, not_found};
use crate::{App, db};

const KINDS: [&str; 4] = ["material", "licence", "travel", "other"];
/// The most that one of anything can cost, in hundredths.
const MOST_EACH: i64 = 10_000_000_000;

#[derive(Deserialize)]
pub struct Cost {
    kind: String,
    #[serde(default)]
    phase: String,
    name: String,
    #[serde(default)]
    basis: String,
    quantity: f64,
    /// What the quantity counts, such as miles.
    #[serde(default)]
    unit: String,
    /// In hundredths, such as pence.
    unit_cost: i64,
}

impl Cost {
    fn checked(self) -> Result<Cost> {
        check_word(&self.kind, &KINDS, "a kind of cost")?;
        let tidy = |text: &str, most: usize| {
            if text.chars().count() > most {
                return Err(invalid("The phase, the unit or the reasoning is too long."));
            }
            Ok(text.trim().to_owned())
        };
        if !(0..=MOST_EACH).contains(&self.unit_cost) {
            return Err(invalid("The cost must be 0 or more."));
        }
        Ok(Cost {
            phase: tidy(&self.phase, 100)?,
            name: required_text(&self.name, "The cost", 250)?,
            basis: tidy(&self.basis, 5_000)?,
            quantity: amount(self.quantity, "The quantity")?,
            unit: tidy(&self.unit, 30)?,
            ..self
        })
    }
}

/// Everything an estimate needs to buy, in order, each with what it comes to.
pub fn costs(db: &Connection, estimate_id: i64) -> Result<Vec<Value>> {
    Ok(db::rows(
        db,
        "SELECT id, kind, phase, name, basis, quantity, unit, unit_cost,
                CAST(round(quantity * unit_cost) AS INTEGER) AS cost
         FROM estimate_costs WHERE estimate_id = ? ORDER BY id",
        [estimate_id],
    )?)
}

pub async fn add(
    State(app): State<App>,
    user: User,
    Path(estimate_id): Path<i64>,
    Json(new): Json<Cost>,
) -> Result<Json<Value>> {
    let new = new.checked()?;
    let db = app.db();
    open_draft(&db, &user, estimate_id)?;
    db.execute(
        "INSERT INTO estimate_costs (id, estimate_id, kind, phase, name, basis, quantity, unit, unit_cost)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            estimate_versions::unused_id(&db, estimate_id, "costs")?,
            estimate_id,
            new.kind,
            new.phase,
            new.name,
            new.basis,
            new.quantity,
            new.unit,
            new.unit_cost
        ],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

/// Checks the person can change a cost.
fn open(db: &Connection, user: &User, id: i64) -> Result<()> {
    let estimate = db::value(db, "SELECT estimate_id FROM estimate_costs WHERE id = ?", [id])?;
    open_draft(db, user, estimate.ok_or_else(|| not_found("That cost"))?)
}

pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(cost): Json<Cost>,
) -> Result<Json<Value>> {
    let cost = cost.checked()?;
    let db = app.db();
    open(&db, &user, id)?;
    db.execute(
        "UPDATE estimate_costs SET kind = ?, phase = ?, name = ?, basis = ?, quantity = ?, unit = ?, unit_cost = ?
         WHERE id = ?",
        params![cost.kind, cost.phase, cost.name, cost.basis, cost.quantity, cost.unit, cost.unit_cost, id],
    )?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    open(&db, &user, id)?;
    db.execute("DELETE FROM estimate_costs WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}
