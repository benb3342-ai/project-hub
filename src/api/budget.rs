//! Budget against actual: what an estimate's work has cost so far, and what it is likely to cost in the end.
//!
//! The budget is the estimate without its margin, because margin isn't spent.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::estimates::{cost, open, whole};
use super::{amount, optional_date, required_text};
use crate::auth::{Role, User};
use crate::error::{Result, forbidden, invalid, not_found};
use crate::{App, db};

/// The most that one payment or refund can be, in hundredths.
const MOST_PAID: i64 = 1_000_000_000_000;

/// What something is likely to come to: what it came to if it's finished, and otherwise
/// what was expected, unless it has gone past that already.
fn forecast<T: PartialOrd>(is_finished: bool, expected: T, so_far: T) -> T {
    if is_finished || so_far > expected { so_far } else { expected }
}

/// Everything about one estimate's budget. Money is in hundredths.
pub async fn get(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.read();
    let (project_id, _) = open(&db, &user, id, Role::Member)?;
    let estimate = whole(&db, project_id, id)?;
    let average_day = estimate["average_day"].as_f64().unwrap_or(1.0);
    let mut unpriced_hours = 0.0;

    // The estimate's own tasks.
    let mut lines = db::rows(
        &db,
        "SELECT estimate_lines.id, phase, task, key || '-' || number AS item_key, states.name AS state_name,
                coalesce(category IN ('done', 'cancelled'), 0) AS is_finished, hours_expected,
                quantity * hours_each AS hours, rate_type, rate,
                coalesce((SELECT sum(hours) FROM time_entries WHERE item_id = items.id), 0) AS hours_spent
         FROM estimate_lines
         LEFT JOIN live_items AS items ON items.id = item_id
         LEFT JOIN projects ON projects.id = items.project_id
         LEFT JOIN states ON states.id = state_id
         WHERE estimate_id = ? ORDER BY estimate_lines.id",
        [id],
    )?;
    for line in &mut lines {
        let expected = line["hours_expected"].as_f64().or(line["hours"].as_f64()).unwrap_or_default();
        unpriced_hours += add_costs(line, expected, average_day);
    }

    // Work that someone has since added to the epic made from the estimate. It has no budget.
    let mut extra_work = db::rows(
        &db,
        "WITH RECURSIVE inside(id) AS (
             SELECT id FROM live_items WHERE id = (SELECT epic_id FROM estimates WHERE id = ?1)
             UNION SELECT live_items.id FROM live_items JOIN inside ON parent_id = inside.id),
         work AS (
             SELECT items.*, coalesce((SELECT sum(hours) FROM time_entries WHERE item_id = items.id), 0) AS hours_spent,
                    -- What holds other work says how long that should take, so only the work itself counts.
                    iif(EXISTS (SELECT 1 FROM live_items AS children WHERE children.parent_id = items.id),
                        0, coalesce(items.hours, 0)) AS hours_planned
             FROM live_items AS items JOIN inside ON inside.id = items.id
             WHERE items.id NOT IN (SELECT item_id FROM estimate_lines WHERE estimate_id = ?1 AND item_id IS NOT NULL))
         SELECT work.id, work.title AS task, key || '-' || number AS item_key, states.name AS state_name,
                category IN ('done', 'cancelled') AS is_finished, hours_planned, hours_spent,
                iif(hourly_rate IS NULL AND day_rate IS NOT NULL, 'day', 'hour') AS rate_type,
                coalesce(hourly_rate, day_rate) AS rate
         FROM work JOIN projects ON projects.id = work.project_id JOIN states ON states.id = work.state_id
         LEFT JOIN skills ON skills.id = work.skill_id
         WHERE hours_spent > 0 OR (hours_planned > 0 AND category <> 'cancelled') ORDER BY work.id",
        [id],
    )?;
    for item in &mut extra_work {
        let expected = item["hours_planned"].as_f64().unwrap_or_default();
        unpriced_hours += add_costs(item, expected, average_day);
    }

    let mut costs = db::rows(
        &db,
        "SELECT id, kind, phase, name, is_settled, CAST(round(quantity * unit_cost) AS INTEGER) AS cost,
                coalesce((SELECT sum(amount) FROM spending WHERE cost_id = estimate_costs.id), 0) AS spent_cost
         FROM estimate_costs WHERE estimate_id = ? ORDER BY id",
        [id],
    )?;
    for entry in &mut costs {
        let [planned, spent] = ["cost", "spent_cost"].map(|name| entry[name].as_i64().unwrap_or_default());
        entry["forecast_cost"] = json!(forecast(entry["is_settled"] == true, planned, spent));
    }
    let spending = db::rows(
        &db,
        "SELECT spending.id, cost_id, day, spending.name, amount, created_by, users.name AS created_by_name
         FROM spending JOIN users ON users.id = created_by WHERE estimate_id = ? ORDER BY day DESC, spending.id DESC",
        [id],
    )?;
    let not_planned: i64 =
        spending.iter().filter(|entry| entry["cost_id"].is_null()).filter_map(|entry| entry["amount"].as_i64()).sum();

    let whole_numbers = |lists: &[&Vec<Value>], name: &str| -> i64 {
        lists.iter().copied().flatten().filter_map(|entry| entry[name].as_i64()).sum()
    };
    let hours = |name: &str| -> f64 { lines.iter().chain(&extra_work).filter_map(|entry| entry[name].as_f64()).sum() };
    let everything = [&lines, &extra_work, &costs];
    let planned = whole_numbers(&[&lines, &costs], "cost");
    let contingency = estimate["contingency_cost"].as_i64().unwrap_or_default();
    let totals = json!({
        "planned_cost": planned,
        "contingency_cost": contingency,
        "budget": planned + contingency,
        "spent_cost": whole_numbers(&everything, "spent_cost") + not_planned,
        "forecast_cost": whole_numbers(&everything, "forecast_cost") + not_planned,
        "hours": hours("hours"),
        "hours_spent": hours("hours_spent"),
        "forecast_hours": hours("forecast_hours"),
        "unpriced_hours": unpriced_hours,
    });
    Ok(Json(json!({
        "id": id, "name": estimate["name"], "approved_at": estimate["approved_at"], "lines": lines,
        "extra_work": extra_work, "costs": costs, "spending": spending, "totals": totals,
    })))
}

/// Works out what some work has cost and will cost, from its hours and rate.
/// Returns any hours that we can't put a price on.
fn add_costs(work: &mut Value, expected: f64, average_day: f64) -> f64 {
    let spent = work["hours_spent"].as_f64().unwrap_or_default();
    let in_all = forecast(work["is_finished"] == true, expected, spent);
    let price =
        |hours: f64| cost(hours, work["rate_type"].as_str().unwrap_or("hour"), work["rate"].as_i64(), average_day);
    let prices = [work["hours"].as_f64().unwrap_or_default(), spent, in_all].map(price);
    for (name, price) in ["cost", "spent_cost", "forecast_cost"].into_iter().zip(prices) {
        work[name] = json!(price);
    }
    work["forecast_hours"] = json!(in_all);
    if prices[1].is_none() { spent } else { 0.0 }
}

#[derive(Deserialize)]
pub struct Expected {
    /// Null to go by the estimate again.
    hours: Option<f64>,
}

/// Says how many hours a task is now likely to take in all. Unlike the estimate, this can change after approval.
pub async fn set_expected_hours(
    State(app): State<App>,
    user: User,
    Path(line_id): Path<i64>,
    Json(expected): Json<Expected>,
) -> Result<Json<Value>> {
    let hours = expected.hours.map(|hours| amount(hours, "The hours")).transpose()?;
    let db = app.db();
    let estimate = db::value(&db, "SELECT estimate_id FROM estimate_lines WHERE id = ?", [line_id])?;
    open(&db, &user, estimate.ok_or_else(|| not_found("That line"))?, Role::Member)?;
    db.execute("UPDATE estimate_lines SET hours_expected = ? WHERE id = ?", params![hours, line_id])?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Settled {
    is_settled: bool,
}

/// Says whether there is nothing more to pay for one of the estimate's costs.
pub async fn set_settled(
    State(app): State<App>,
    user: User,
    Path(cost_id): Path<i64>,
    Json(settled): Json<Settled>,
) -> Result<Json<Value>> {
    let db = app.db();
    let estimate = db::value(&db, "SELECT estimate_id FROM estimate_costs WHERE id = ?", [cost_id])?;
    open(&db, &user, estimate.ok_or_else(|| not_found("That cost"))?, Role::Member)?;
    db.execute("UPDATE estimate_costs SET is_settled = ? WHERE id = ?", params![settled.is_settled, cost_id])?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Payment {
    /// The estimate's cost that it pays for, or null if it wasn't planned.
    cost_id: Option<i64>,
    day: Value,
    name: String,
    /// In hundredths. Below zero for a refund.
    amount: i64,
}

pub async fn add_spending(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(new): Json<Payment>,
) -> Result<Json<Value>> {
    let name = required_text(&new.name, "What it was for", 250)?;
    let day = optional_date(&new.day)?.ok_or_else(|| invalid("Choose the day it was paid."))?;
    if new.amount == 0 || !(-MOST_PAID..=MOST_PAID).contains(&new.amount) {
        return Err(invalid("Enter the amount that was paid. Use a minus sign for a refund."));
    }
    let db = app.db();
    open(&db, &user, id, Role::Member)?;
    if let Some(cost_id) = new.cost_id
        && !belongs(&db, cost_id, id)?
    {
        return Err(not_found("That cost"));
    }
    db.execute(
        "INSERT INTO spending (estimate_id, cost_id, day, name, amount, created_by) VALUES (?, ?, ?, ?, ?, ?)",
        params![id, new.cost_id, day, name, new.amount, user.id],
    )?;
    Ok(Json(json!({ "id": db.last_insert_rowid() })))
}

fn belongs(db: &Connection, cost_id: i64, estimate_id: i64) -> Result<bool> {
    Ok(db::exists(db, "SELECT 1 FROM estimate_costs WHERE id = ? AND estimate_id = ?", [cost_id, estimate_id])?)
}

pub async fn delete_spending(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let db = app.db();
    let (estimate_id, author): (i64, i64) = db
        .query_row("SELECT estimate_id, created_by FROM spending WHERE id = ?", [id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?
        .ok_or_else(|| not_found("That payment"))?;
    open(&db, &user, estimate_id, Role::Member)?;
    if author != user.id && open(&db, &user, estimate_id, Role::Admin).is_err() {
        return Err(forbidden("Only the person who recorded this payment, or a project admin, can delete it."));
    }
    db.execute("DELETE FROM spending WHERE id = ?", [id])?;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::forecast;

    #[test]
    fn forecasts_go_past_the_plan_but_not_below_it_until_finished() {
        assert_eq!(forecast(false, 10, 4), 10);
        assert_eq!(forecast(false, 10, 12), 12);
        assert_eq!(forecast(true, 10, 4), 4);
    }
}
