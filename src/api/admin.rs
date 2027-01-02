//! Settings that apply to the whole installation: currency and skills.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::required_text;
use crate::audit::{self, Kind};
use crate::auth::User;
use crate::calendar::parse_date;
use crate::error::{Result, conflict, invalid, not_found};
use crate::rates::{self, Rates};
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
pub struct RateFields {
    hourly_rate: Option<i64>,
    day_rate: Option<i64>,
    /// For an hour of overtime. Leave it empty if overtime costs the same as any other hour.
    overtime_rate: Option<i64>,
}

impl RateFields {
    fn check(&self) -> Result<()> {
        let rates = [self.hourly_rate, self.day_rate, self.overtime_rate];
        if rates.into_iter().flatten().any(|rate| !(0..=100_000_000).contains(&rate)) {
            return Err(invalid("Rates must be 0 or more."));
        }
        Ok(())
    }

    /// Saves what a skill costs from a day on. An empty day is from the beginning.
    fn save(&self, db: &Connection, skill_id: i64, starts_on: &str) -> Result<()> {
        db.execute(
            "INSERT OR REPLACE INTO skill_rates (skill_id, starts_on, hourly_rate, day_rate, overtime_rate)
             VALUES (?, ?, ?, ?, ?)",
            params![skill_id, starts_on, self.hourly_rate, self.day_rate, self.overtime_rate],
        )?;
        Ok(())
    }
}

#[derive(Deserialize)]
pub struct SkillFields {
    name: String,
    #[serde(flatten)]
    rates: RateFields,
}

/// Everyone can choose a skill, but only administrators see the rates here: today's, and every one with its first day.
pub async fn list_skills(State(app): State<App>, user: User) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    let mut skills = db::rows(&db, "SELECT id, name FROM skills ORDER BY name COLLATE NOCASE", [])?;
    if user.is_admin {
        let today = rates::today();
        for skill in &mut skills {
            let every = db::rows(
                &db,
                "SELECT starts_on, hourly_rate, day_rate, overtime_rate FROM skill_rates WHERE skill_id = ? ORDER BY starts_on",
                [skill["id"].as_i64()],
            )?;
            let now = every.iter().rev().find(|rate| rate["starts_on"].as_str() <= Some(&today));
            for name in ["hourly_rate", "day_rate", "overtime_rate"] {
                skill[name] = json!(now.map(|rate| &rate[name]));
            }
            skill["rates"] = json!(every);
        }
    }
    Ok(Json(skills))
}

pub async fn create_skill(State(app): State<App>, user: User, Json(new): Json<SkillFields>) -> Result<Json<Value>> {
    user.require_admin()?;
    let name = required_text(&new.name, "The skill name", 100)?;
    new.rates.check()?;
    let mut db = app.db();
    let tx = db.transaction()?;
    tx.execute("INSERT INTO skills (name) VALUES (?)", [&name])?;
    let id = tx.last_insert_rowid();
    new.rates.save(&tx, id, "")?;
    audit::note(&tx, user.id, Kind::Settings, format!("added the skill {name}"))?;
    tx.commit()?;
    Ok(Json(json!({ "id": id })))
}

/// Changes a skill's name, and corrects the rates it has today.
pub async fn update_skill(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(skill): Json<SkillFields>,
) -> Result<Json<Value>> {
    user.require_admin()?;
    let name = required_text(&skill.name, "The skill name", 100)?;
    skill.rates.check()?;
    let mut db = app.db();
    let tx = db.transaction()?;
    if tx.execute("UPDATE skills SET name = ? WHERE id = ?", params![name, id])? == 0 {
        return Err(not_found("That skill"));
    }
    let started = Rates::load(&tx)?.on(id, &rates::today()).map(|(day, _)| day.to_owned());
    skill.rates.save(&tx, id, &started.unwrap_or_default())?;
    audit::note(&tx, user.id, Kind::Settings, format!("changed the skill {name} or its rates"))?;
    tx.commit()?;
    done()
}

fn name_of_skill(db: &Connection, id: i64) -> Result<String> {
    db::value(db, "SELECT name FROM skills WHERE id = ?", [id])?.ok_or_else(|| not_found("That skill"))
}

fn rate_day(day: &str) -> Result<&str> {
    parse_date(day).map(|_| day).ok_or_else(|| invalid("Choose the day the new rates start."))
}

/// Gives a skill new rates from a certain day, or corrects the ones that start then.
pub async fn set_rates(
    State(app): State<App>,
    user: User,
    Path((id, day)): Path<(i64, String)>,
    Json(new): Json<RateFields>,
) -> Result<Json<Value>> {
    user.require_admin()?;
    let day = rate_day(&day)?;
    new.check()?;
    let db = app.db();
    let name = name_of_skill(&db, id)?;
    new.save(&db, id, day)?;
    audit::note(&db, user.id, Kind::Settings, format!("set the rates for {name} from {day}"))?;
    done()
}

/// Takes away the rates that start on a day, so the ones before carry on.
pub async fn delete_rates(
    State(app): State<App>,
    user: User,
    Path((id, day)): Path<(i64, String)>,
) -> Result<Json<Value>> {
    user.require_admin()?;
    let day = rate_day(&day)?;
    let db = app.db();
    let name = name_of_skill(&db, id)?;
    if db.execute("DELETE FROM skill_rates WHERE skill_id = ? AND starts_on = ?", params![id, day])? == 0 {
        return Err(not_found("A rate that starts that day"));
    }
    audit::note(&db, user.id, Kind::Settings, format!("removed the rates for {name} from {day}"))?;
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
