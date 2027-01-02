//! Levelling the workload: moving work later until nobody has more to do in a day than they can.
//! The result is always a what-if plan, so nothing real changes until someone agrees.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};

use axum::Json;
use axum::extract::{Path, State};
use chrono::{NaiveDate, Utc};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};

use super::timeline::{fit, held_by, load_plan, working_days};
use super::{dependencies, holidays, optional_date, what_if};
use crate::auth::{Role, User, require_role};
use crate::calendar::{WorkingDays, parse_date};
use crate::error::Result;
use crate::{App, db};

/// How far ahead to look for room. Beyond this, work stays where it is.
const MOST_DAYS: usize = 3660;
/// Rounding shouldn't make a full day look too full.
const ALLOWANCE: f64 = 0.05;

#[derive(Deserialize)]
pub struct Request {
    /// A what-if plan to level, or nothing to start a new one from the real plan.
    plan_id: Option<i64>,
    /// Today, where the person is. What is before it has gone.
    #[serde(default)]
    from: Value,
}

/// One piece of someone's work, here or in another project.
struct Work {
    id: i64,
    person: i64,
    is_here: bool,
    is_started: bool,
    /// What is left of its estimate, or nothing if it has none.
    hours: Option<f64>,
    /// More urgent work keeps its place. 0 is the most urgent.
    urgency: i64,
    rank: f64,
    span: Option<(NaiveDate, NaiveDate)>,
}

/// Someone's working days, and how much of each is taken.
struct Diary {
    days: WorkingDays,
    taken: BTreeMap<NaiveDate, f64>,
}

impl Diary {
    /// The hours that work needs on each day from now on. Without an estimate, it needs every hour.
    fn needs(
        &self,
        hours: Option<f64>,
        (start, due): (NaiveDate, NaiveDate),
        today: NaiveDate,
    ) -> Vec<(NaiveDate, f64)> {
        let worked: Vec<_> = start
            .max(today)
            .iter_days()
            .take(MOST_DAYS)
            .take_while(|day| *day <= due)
            .map(|day| (day, self.days.hours_on(day)))
            .filter(|(_, hours)| *hours > 0.0)
            .collect();
        let total: f64 = worked.iter().map(|(_, hours)| hours).sum();
        // Work that needs more than there is can only take the whole day.
        let share = hours.map_or(1.0, |hours| (hours / total.max(0.01)).min(1.0));
        worked.into_iter().map(|(day, hours)| (day, hours * share)).collect()
    }

    fn first_clash(&self, needs: &[(NaiveDate, f64)]) -> Option<NaiveDate> {
        let is_full = |(day, hours): &&(NaiveDate, f64)| {
            self.taken.get(day).copied().unwrap_or(0.0) + hours > self.days.hours_on(*day) + ALLOWANCE
        };
        // Look from the end, as the work has to start after the last full day.
        needs.iter().rev().find(is_full).map(|(day, _)| *day)
    }

    fn take(&mut self, needs: &[(NaiveDate, f64)]) {
        for (day, hours) in needs {
            *self.taken.entry(*day).or_default() += hours;
        }
    }
}

pub async fn level(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(request): Json<Request>,
) -> Result<Json<Value>> {
    let today =
        optional_date(&request.from)?.as_deref().and_then(parse_date).unwrap_or_else(|| Utc::now().date_naive());
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Member)?;
    if let Some(plan) = request.plan_id {
        what_if::check(&tx, &user, project_id, plan)?;
    }
    // Private work takes up people's time too.
    db::view_as(&tx, db::ITSELF)?;
    let moves = find_moves(&tx, project_id, request.plan_id, today)?;
    if moves.is_empty() {
        return Ok(Json(json!({ "plan_id": request.plan_id, "changed": 0 })));
    }
    let plan = match request.plan_id {
        Some(plan) => plan,
        None => what_if::add(&tx, &user, project_id, "Levelled workload")?,
    };
    for (item, (start, due)) in &moves {
        what_if::save(&tx, plan, *item, *start, *due)?;
    }
    tx.commit()?;
    Ok(Json(json!({ "plan_id": plan, "changed": moves.len() })))
}

/// Goes through the work in order of urgency, after whatever it waits for. Each piece stays where it is
/// if its person has room, and otherwise moves later until they do. It keeps its length in working days.
fn find_moves(
    db: &Connection,
    project_id: i64,
    plan: Option<i64>,
    today: NaiveDate,
) -> Result<BTreeMap<i64, (NaiveDate, NaiveDate)>> {
    let everyone = working_days(db, project_id)?;
    let mut items = load_plan(db, project_id, plan)?;
    let waits = dependencies::load(db, project_id)?;
    let work: HashMap<i64, Work> = load_work(db, project_id)?.into_iter().map(|work| (work.id, work)).collect();

    let mut diaries: HashMap<i64, Diary> = HashMap::new();
    for person in work.values().map(|work| work.person) {
        if let Entry::Vacant(new) = diaries.entry(person) {
            new.insert(Diary { days: holidays::without_days_off(db, &everyone, person)?, taken: BTreeMap::new() });
        }
    }
    // What is under way, or in another project, can't move, so it takes its time first.
    for fixed in work.values().filter(|work| work.is_started || !work.is_here) {
        let span = if fixed.is_here { items.get(&fixed.id).and_then(|item| item.span()) } else { fixed.span };
        if let Some((span, diary)) = span.zip(diaries.get_mut(&fixed.person)) {
            diary.take(&diary.needs(fixed.hours, span, today));
        }
    }

    let order = dependencies::in_order(&items, &waits);
    let mut waiting: Vec<i64> = order.iter().copied().filter(|id| items[id].span().is_some()).collect();
    let mut settled: HashSet<i64> = order.into_iter().filter(|id| items[id].span().is_none()).collect();
    let mut moves = BTreeMap::new();
    while !waiting.is_empty() {
        let is_ready = |id: &i64| {
            waits
                .get(id)
                .into_iter()
                .flatten()
                .all(|wait| settled.contains(&wait.other) || !items.contains_key(&wait.other))
        };
        let place = |id: &i64| {
            let urgency = work.get(id).map_or((i64::MAX, 0.0), |work| (work.urgency, work.rank));
            (urgency.0, items[id].span().map(|(start, _)| start), urgency.1)
        };
        let next = (0..waiting.len())
            .filter(|index| is_ready(&waiting[*index]))
            .min_by(|a, b| place(&waiting[*a]).partial_cmp(&place(&waiting[*b])).unwrap_or(std::cmp::Ordering::Equal));
        // Nothing waits for itself, so something is always ready.
        let Some(next) = next else { break };
        let id = waiting.remove(next);
        settled.insert(id);

        let held = held_by(&items, &waits, id);
        let Some(item) = items.get_mut(&id).filter(|item| !item.is_finished && !item.is_elsewhere) else { continue };
        let own = work.get(&id);
        if own.is_some_and(|work| work.is_started) {
            continue;
        }
        let Some(before) = item.span() else { continue };
        let diary = own.and_then(|work| diaries.get_mut(&work.person));
        let days = diary.as_ref().map_or(&everyone, |diary| &diary.days);
        let mut span = fit(days, before, &held).unwrap_or(before);
        if let Some((diary, work)) = diary.zip(own) {
            let mut needs = diary.needs(work.hours, span, today);
            for _ in 0..MOST_DAYS {
                let Some(full) = diary.first_clash(&needs) else { break };
                let start = diary.days.after(full);
                span = (start, diary.days.finish_after_move(before.0, before.1, start));
                needs = diary.needs(work.hours, span, today);
            }
            diary.take(&needs);
        }
        if span != before {
            (item.start, item.due) = (Some(span.0), Some(span.1));
            moves.insert(id, span);
        }
    }
    Ok(moves)
}

/// The unfinished work of everyone who has some in this project, wherever it is. Epics and features are
/// left out, because the hours are on the work inside them.
fn load_work(db: &Connection, project_id: i64) -> Result<Vec<Work>> {
    let mut statement = db.prepare(
        "SELECT items.id, assignee_id, items.project_id = ?1, category = 'in_progress',
                max(0, hours - (SELECT coalesce(sum(time_entries.hours), 0) FROM time_entries WHERE item_id = items.id)),
                CASE priority WHEN 'urgent' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 WHEN 'low' THEN 3 ELSE 4 END, rank,
                coalesce(start_date, due_date), coalesce(due_date, start_date)
         FROM live_items AS items JOIN states ON states.id = state_id
         WHERE assignee_id IN (SELECT assignee_id FROM live_items WHERE project_id = ?1)
           AND category NOT IN ('done', 'cancelled') AND type NOT IN ('epic', 'feature')",
    )?;
    let date = |text: Option<String>| text.as_deref().and_then(parse_date);
    let rows = statement.query_map([project_id], |row| {
        Ok(Work {
            id: row.get(0)?,
            person: row.get(1)?,
            is_here: row.get(2)?,
            is_started: row.get(3)?,
            hours: row.get(4)?,
            urgency: row.get(5)?,
            rank: row.get(6)?,
            span: date(row.get(7)?).zip(date(row.get(8)?)),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
