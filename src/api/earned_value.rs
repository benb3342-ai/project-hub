//! Earned value: compares what an estimate's work has cost with what it was planned to cost by now.
//!
//! - Planned value is the budget for the work that should be finished by a day.
//! - Earned value is the budget for the work that really was.
//! - Actual cost is what it cost.
//!
//! Only what the estimate includes has a budget. Time on other work in its epic still adds to the actual cost.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use chrono::{Days, NaiveDate, Utc};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};

use super::budget::{self, Budget, Price};
use super::estimates::open;
use super::{baselines, timeline::working_days};
use crate::auth::{Role, User};
use crate::calendar::{WorkingDays, parse_date};
use crate::error::{Result, not_found};
use crate::{App, db};

/// Unfinished work never counts as more done than this, however many hours it has had.
const MOST_WHILE_UNFINISHED: f64 = 0.9;
/// About how many days the chart has a figure for.
const POINTS: i64 = 60;

/// How much of some unfinished work counts as done.
#[derive(Clone, Copy, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum Method {
    /// The share of its likely hours that have been recorded.
    #[default]
    Hours,
    /// Half once it starts.
    Half,
    /// Nothing until it is finished.
    Finished,
}

#[derive(Deserialize)]
pub struct Choices {
    #[serde(default)]
    method: Method,
    /// The baseline whose dates to use, or none for the plan as it is now.
    baseline: Option<i64>,
}

/// A task that the estimate has a price for.
struct Task {
    budget: f64,
    dates: Option<(NaiveDate, NaiveDate)>,
    started_on: Option<NaiveDate>,
    finished_on: Option<NaiveDate>,
    likely_hours: f64,
    /// The day and number of hours of each time entry.
    hours: Vec<(NaiveDate, f64)>,
}

impl Task {
    /// The share of it that should be done by the end of a day. We can't say if it has no dates.
    fn planned(&self, day: NaiveDate, days: &WorkingDays) -> Option<f64> {
        let (start, due) = self.dates?;
        let all = days.count(start, due);
        Some(if day >= due {
            1.0
        } else if day < start || all == 0 {
            0.0
        } else {
            days.count(start, day) as f64 / all as f64
        })
    }

    /// The share of it that was done by the end of a day.
    fn earned(&self, day: NaiveDate, method: Method) -> f64 {
        if self.finished_on.is_some_and(|finished| finished <= day) {
            return 1.0;
        }
        match method {
            Method::Finished => 0.0,
            Method::Half => {
                if self.started_on.is_some_and(|started| started <= day) {
                    0.5
                } else {
                    0.0
                }
            }
            Method::Hours if self.likely_hours > 0.0 => {
                let so_far: f64 = self.hours.iter().filter(|(on, _)| *on <= day).map(|(_, hours)| hours).sum();
                (so_far / self.likely_hours).min(MOST_WHILE_UNFINISHED)
            }
            Method::Hours => 0.0,
        }
    }
}

/// The figures at the end of one day, in hundredths.
#[derive(Default, Clone, Copy)]
struct Figures {
    planned: f64,
    earned: f64,
    actual: f64,
}

pub async fn get(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Query(choices): Query<Choices>,
) -> Result<Json<Value>> {
    let db = app.read();
    let (project_id, _) = open(&db, &user, id, Role::Member)?;
    let found = budget::load(&db, project_id, id)?;
    let days = working_days(&db, project_id)?;
    let dates = dates_of(&db, project_id, choices.baseline)?;
    let progress = progress_of(&db, project_id)?;
    let today = Utc::now().date_naive();

    let mut tasks = Vec::new();
    let mut lines = Vec::new();
    let mut without_dates = 0.0;
    let mut without_price = 0;
    // Cancelled work was never going to be earned, so it leaves the plan. What it cost still counts.
    for line in found.lines.iter().filter(|line| line["category"] != "cancelled") {
        let Some(budget) = line["cost"].as_f64() else {
            without_price += 1;
            continue;
        };
        let item = line["item_id"].as_i64();
        let hours: Vec<_> = found
            .time
            .on(&line["item_id"])
            .iter()
            .filter_map(|spent| Some((parse_date(&spent.day)?, spent.hours)))
            .collect();
        let (moved_on, finished_on) = item.and_then(|item| progress.get(&item).copied()).unwrap_or_default();
        let task = Task {
            budget,
            dates: item.and_then(|item| dates.get(&item).copied()),
            started_on: hours.iter().map(|(day, _)| *day).chain(moved_on).min(),
            finished_on,
            likely_hours: line["forecast_hours"].as_f64().unwrap_or_default(),
            hours,
        };
        if task.dates.is_none() {
            without_dates += budget;
        }
        let share = task.earned(today, choices.method);
        let spent = found.pricing.spent(&Price::of(line), found.time.on(&line["item_id"]));
        lines.push(json!({
            "id": line["id"], "task": line["task"], "phase": line["phase"], "item_key": line["item_key"],
            "start_date": task.dates.map(|(start, _)| start.to_string()),
            "due_date": task.dates.map(|(_, due)| due.to_string()),
            "budget": whole(budget), "done": share,
            "planned": task.planned(today, &days).map(|share| whole(budget * share)),
            "earned": whole(budget * share), "actual": whole(spent.unwrap_or_default()),
        }));
        tasks.push(task);
    }

    let plan = Plan { found, tasks, days, method: choices.method, today };
    let now = plan.on(today);
    let all = plan.budget();
    let points: Vec<Value> = plan
        .chart_days()
        .into_iter()
        .map(|day| {
            let on = plan.on(day);
            let known = |value: f64| (day <= today).then(|| whole(value));
            json!({ "day": day.to_string(), "planned": whole(on.planned), "earned": known(on.earned), "actual": known(on.actual) })
        })
        .collect();
    Ok(Json(json!({
        "id": id, "name": plan.found.estimate["name"], "approved_at": plan.found.estimate["approved_at"],
        "day": today.to_string(), "figures": measures(all, now), "lines": lines, "points": points,
        "without_dates": whole(without_dates), "without_price": without_price,
        "baselines": baselines::list(&db, project_id)?,
    })))
}

fn whole(amount: f64) -> i64 {
    amount.round() as i64
}

/// Every figure that a contract might ask for. The ones that would divide by nothing are empty.
fn measures(all: f64, now: Figures) -> Value {
    let Figures { planned, earned, actual } = now;
    let over = |top: f64, bottom: f64| (bottom > 0.0).then_some(top / bottom);
    let cost_index = over(earned, actual);
    // At the rate things have gone so far, the rest will cost in proportion.
    let at_end = cost_index.and_then(|index| over(all, index));
    json!({
        "budget": whole(all), "planned": whole(planned), "earned": whole(earned), "actual": whole(actual),
        "schedule_variance": whole(earned - planned), "cost_variance": whole(earned - actual),
        "schedule_index": over(earned, planned), "cost_index": cost_index,
        "at_end": at_end.map(whole), "to_go": at_end.map(|end| whole(end - actual)),
        "variance_at_end": at_end.map(|end| whole(all - end)),
        // How well the rest must go to still finish on budget.
        "index_needed": over(all - earned, all - actual),
    })
}

struct Plan {
    found: Budget,
    tasks: Vec<Task>,
    days: WorkingDays,
    method: Method,
    today: NaiveDate,
}

impl Plan {
    fn budget(&self) -> f64 {
        let costs = self.found.costs.iter().filter_map(|cost| cost["cost"].as_f64());
        self.tasks.iter().map(|task| task.budget).chain(costs).sum()
    }

    fn on(&self, day: NaiveDate) -> Figures {
        let (found, text) = (&self.found, day.to_string());
        let mut sums = Figures::default();
        for task in &self.tasks {
            let earned = task.earned(day, self.method);
            sums.earned += task.budget * earned;
            // Nobody has said when work without dates should happen, so it is never early or late.
            sums.planned += task.budget * task.planned(day, &self.days).unwrap_or(earned);
        }
        for cost in &found.costs {
            let planned = cost["cost"].as_f64().unwrap_or_default();
            let paid: f64 = self.paid(&text, |payment| payment["cost_id"] == cost["id"]);
            let is_settled = cost["is_settled"] == true && day >= self.today;
            // Costs have no dates either, so each is earned as it is paid.
            let earned = if is_settled { planned } else { paid.clamp(0.0, planned.max(0.0)) };
            sums.earned += earned;
            sums.planned += earned;
        }
        // The plan ends with everything done, even what nobody gave a date.
        if day > self.today && Some(day) == self.last_day() {
            sums.planned = self.budget();
        }
        let work = found.lines.iter().map(|line| (line, &line["item_id"], &found.time, &found.pricing));
        let extra = found.extra_work.iter().map(|item| (item, &item["id"], &found.extra_time, &found.extra_pricing));
        for (row, item, time, pricing) in work.chain(extra) {
            let so_far = time.on(item).iter().filter(|spent| spent.day <= text);
            sums.actual += pricing.spent(&Price::of(row), so_far).unwrap_or_default();
        }
        sums.actual += self.paid(&text, |_| true);
        sums
    }

    /// What had been paid by the end of a day.
    fn paid(&self, day: &str, is_wanted: impl Fn(&Value) -> bool) -> f64 {
        let wanted =
            self.found.spending.iter().filter(|payment| payment["day"].as_str() <= Some(day) && is_wanted(payment));
        wanted.filter_map(|payment| payment["amount"].as_f64()).sum()
    }

    fn last_day(&self) -> Option<NaiveDate> {
        self.tasks.iter().filter_map(|task| Some(task.dates?.1)).max()
    }

    /// The days to put on the chart, from when the work began or should have to when it should end.
    /// Today is always one of them.
    fn chart_days(&self) -> Vec<NaiveDate> {
        let paid = self.found.spending.iter().filter_map(|payment| parse_date(payment["day"].as_str()?));
        let worked = self.tasks.iter().flat_map(|task| task.hours.iter().map(|(day, _)| *day));
        let planned = self.tasks.iter().filter_map(|task| Some(task.dates?.0));
        let first = paid.chain(worked).chain(planned).min().unwrap_or(self.today).min(self.today);
        let last = self.last_day().unwrap_or(self.today).max(self.today);
        let step = ((last - first).num_days() / POINTS + 1) as usize;
        let mut days: Vec<NaiveDate> = first.iter_days().take_while(|day| *day < last).step_by(step).collect();
        // Most plans start from nothing the day before.
        days.extend([first - Days::new(1), self.today, last]);
        days.sort();
        days.dedup();
        days
    }
}

/// When each piece of work was planned to happen, by a baseline or as it is now.
fn dates_of(db: &Connection, project_id: i64, baseline: Option<i64>) -> Result<HashMap<i64, (NaiveDate, NaiveDate)>> {
    let (sql, id) = match baseline {
        Some(baseline) => {
            if !db::exists(db, "SELECT 1 FROM baselines WHERE id = ? AND project_id = ?", [baseline, project_id])? {
                return Err(not_found("That baseline"));
            }
            ("SELECT item_id, start_date, due_date FROM baseline_items WHERE baseline_id = ? AND item_id IS NOT NULL", baseline)
        }
        None => (
            "SELECT id AS item_id, coalesce(start_date, due_date) AS start_date, coalesce(due_date, start_date) AS due_date
             FROM live_items WHERE project_id = ? AND coalesce(start_date, due_date) IS NOT NULL",
            project_id,
        ),
    };
    let read = |row: Value| {
        let date = |name: &str| row[name].as_str().and_then(parse_date);
        Some((row["item_id"].as_i64()?, (date("start_date")?, date("due_date")?)))
    };
    Ok(db::rows(db, sql, [id])?.into_iter().filter_map(read).collect())
}

/// When each piece of work first went into progress, and when it was finished if it is.
type Progress = HashMap<i64, (Option<NaiveDate>, Option<NaiveDate>)>;

fn progress_of(db: &Connection, project_id: i64) -> Result<Progress> {
    let rows = db::rows(
        db,
        "SELECT items.id, iif(category = 'done', substr(state_since, 1, 10), NULL) AS finished_on,
                (SELECT substr(min(since), 1, 10) FROM stays JOIN states AS were ON were.id = stays.state_id
                 WHERE item_id = items.id AND were.category = 'in_progress') AS started_on
         FROM live_items AS items JOIN states ON states.id = state_id WHERE items.project_id = ?",
        [project_id],
    )?;
    let date = |value: &Value| value.as_str().and_then(parse_date);
    Ok(rows
        .iter()
        .filter_map(|row| Some((row["id"].as_i64()?, (date(&row["started_on"]), date(&row["finished_on"])))))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::{Figures, measures};

    #[test]
    fn measures_say_how_cost_and_time_are_going() {
        // A £1,000 job that should be half done, is 40% done, and has cost £500.
        let found = measures(100_000.0, Figures { planned: 50_000.0, earned: 40_000.0, actual: 50_000.0 });
        assert_eq!((&found["schedule_variance"], &found["cost_variance"]), (&(-10_000).into(), &(-10_000).into()));
        assert_eq!((&found["schedule_index"], &found["cost_index"]), (&0.8.into(), &0.8.into()));
        assert_eq!((&found["at_end"], &found["to_go"]), (&125_000.into(), &75_000.into()));
        assert_eq!((&found["variance_at_end"], &found["index_needed"]), (&(-25_000).into(), &1.2.into()));
        // Nothing has happened yet, so there is nothing to divide by.
        let found = measures(100_000.0, Figures::default());
        assert!(found["cost_index"].is_null() && found["at_end"].is_null());
    }
}
