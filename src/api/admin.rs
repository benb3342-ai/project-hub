//! Settings that apply to the whole installation: currency and skills.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

use super::required_text;
use crate::audit::{self, Kind};
use crate::auth::User;
use crate::error::{Result, conflict, invalid, not_found};
use crate::{App, db};

const CURRENCIES: [&str; 9] = ["GBP", "EUR", "USD", "AUD", "CAD", "NZD", "CHF", "SEK", "ZAR"];

fn done() -> Result<Json<Value>> {
    Ok(Json(json!({ "ok": true })))
}

pub async fn settings(State(app): State<App>, _user: User) -> Result<Json<Value>> {
    let currency: Option<String> = db::value(&app.read(), "SELECT value FROM settings WHERE name = 'currency'", [])?;
    Ok(Json(json!({ "currency": currency, "currencies": CURRENCIES, "version": env!("CARGO_PKG_VERSION") })))
}

#[derive(Deserialize)]
pub struct Settings {
    currency: String,
}

pub async fn update_settings(State(app): State<App>, user: User, Json(new): Json<Settings>) -> Result<Json<Value>> {
    user.require_admin()?;
    if !CURRENCIES.contains(&new.currency.as_str()) {
        return Err(invalid("That isn't a currency we support."));
    }
    let db = app.db();
    db.execute("UPDATE settings SET value = ? WHERE name = 'currency'", [&new.currency])?;
    audit::note(&db, user.id, Kind::Settings, format!("changed the currency to {}", new.currency))?;
    done()
}

/// Rates are in hundredths, such as pence. Leave one empty if the skill has no such rate.
#[derive(Deserialize)]
pub struct SkillFields {
    name: String,
    hourly_rate: Option<i64>,
    day_rate: Option<i64>,
}

impl SkillFields {
    fn checked(self) -> Result<SkillFields> {
        if [self.hourly_rate, self.day_rate].into_iter().flatten().any(|rate| !(0..=100_000_000).contains(&rate)) {
            return Err(invalid("Rates must be 0 or more."));
        }
        Ok(SkillFields { name: required_text(&self.name, "The skill name", 100)?, ..self })
    }
}

/// Everyone can choose a skill, but only administrators see the rates here.
pub async fn list_skills(State(app): State<App>, user: User) -> Result<Json<Vec<Value>>> {
    let columns = if user.is_admin { "id, name, hourly_rate, day_rate" } else { "id, name" };
    Ok(Json(db::rows(&app.read(), &format!("SELECT {columns} FROM skills ORDER BY name COLLATE NOCASE"), [])?))
}

pub async fn create_skill(State(app): State<App>, user: User, Json(new): Json<SkillFields>) -> Result<Json<Value>> {
    user.require_admin()?;
    let new = new.checked()?;
    let db = app.db();
    db.execute(
        "INSERT INTO skills (name, hourly_rate, day_rate) VALUES (?, ?, ?)",
        params![new.name, new.hourly_rate, new.day_rate],
    )?;
    let id = db.last_insert_rowid();
    audit::note(&db, user.id, Kind::Settings, format!("added the skill {}", new.name))?;
    Ok(Json(json!({ "id": id })))
}

pub async fn update_skill(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(skill): Json<SkillFields>,
) -> Result<Json<Value>> {
    user.require_admin()?;
    let skill = skill.checked()?;
    let db = app.db();
    let changed = db.execute(
        "UPDATE skills SET name = ?, hourly_rate = ?, day_rate = ? WHERE id = ?",
        params![skill.name, skill.hourly_rate, skill.day_rate, id],
    )?;
    if changed == 0 {
        return Err(not_found("That skill"));
    }
    audit::note(&db, user.id, Kind::Settings, format!("changed the skill {} or its rates", skill.name))?;
    done()
}

pub async fn delete_skill(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    user.require_admin()?;
    let db = app.db();
    if db::exists(&db, "SELECT 1 FROM estimate_lines WHERE skill_id = ?", [id])? {
        return Err(conflict("Estimates use this skill, so it can't be deleted. Check the bin for estimates too."));
    }
    let name: Option<String> = db::value(&db, "DELETE FROM skills WHERE id = ? RETURNING name", [id])?;
    let name = name.ok_or_else(|| not_found("That skill"))?;
    audit::note(&db, user.id, Kind::Settings, format!("deleted the skill {name}"))?;
    done()
}
