//! Work that waits for other work, which decides the order of a plan. It can be in different projects.
//! Links that don't affect dates are in `links.rs`.

use std::collections::{HashMap, VecDeque};

use axum::Json;
use axum::extract::{Path, State};
use chrono::NaiveDate;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::items::{key_and_title, project_of_item, record};
use super::timeline::Planned;
use crate::auth::{Role, User, require_role};
use crate::calendar::WorkingDays;
use crate::error::{Result, internal, invalid};
use crate::{App, db};

const MOST_DAYS: i64 = 250;

#[derive(Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// It can't start until the other has finished.
    #[default]
    FinishStart,
    /// It can't start until the other has started.
    StartStart,
    /// It can't finish until the other has.
    FinishFinish,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::FinishStart => "finish_start",
            Kind::StartStart => "start_start",
            Kind::FinishFinish => "finish_finish",
        }
    }

    fn parse(name: &str) -> Result<Kind> {
        serde_json::from_value(json!(name)).map_err(internal)
    }
}

/// What a work item waits for, and how.
#[derive(Clone, Copy)]
pub struct Wait {
    pub other: i64,
    kind: Kind,
    /// How many working days later it must be. Below zero, it can be that many earlier.
    gap: i64,
}

type Span = (NaiveDate, NaiveDate);

impl Wait {
    /// The first day that work can start because of this, given when the other piece runs.
    pub fn earliest_start(&self, days: &WorkingDays, other: Span) -> Option<NaiveDate> {
        match self.kind {
            Kind::FinishStart => Some(days.shift(days.after(other.1), self.gap)),
            Kind::StartStart => Some(days.shift(other.0, self.gap)),
            Kind::FinishFinish => None,
        }
    }

    /// The first day that work can finish because of this.
    pub fn earliest_finish(&self, days: &WorkingDays, other: Span) -> Option<NaiveDate> {
        (self.kind == Kind::FinishFinish).then(|| days.shift(other.1, self.gap))
    }

    /// How many working days the other piece can slip before it holds this one up.
    /// Below zero, this one is already too early.
    pub fn spare(&self, days: &WorkingDays, own: Span, other: Span) -> i64 {
        let between = match self.kind {
            Kind::FinishStart => days.days_later(other.1, days.on_or_after(own.0)) - 1,
            Kind::StartStart => days.days_later(other.0, days.on_or_after(own.0)),
            Kind::FinishFinish => days.days_later(other.1, days.on_or_after(own.1)),
        };
        between - self.gap
    }
}

/// For each of a project's work items, what it waits for. That can be work in another project.
pub fn load(db: &Connection, project_id: i64) -> Result<HashMap<i64, Vec<Wait>>> {
    let mut statement = db.prepare(
        "SELECT item_id, waits_for_id, kind, gap FROM dependencies JOIN live_items AS items ON items.id = item_id
         WHERE project_id = ? AND waits_for_id IN (SELECT id FROM live_items)",
    )?;
    let mut waits: HashMap<i64, Vec<Wait>> = HashMap::new();
    let mut rows = statement.query([project_id])?;
    while let Some(row) = rows.next()? {
        let wait = Wait { other: row.get(1)?, kind: Kind::parse(&row.get::<_, String>(2)?)?, gap: row.get(3)? };
        waits.entry(row.get(0)?).or_default().push(wait);
    }
    Ok(waits)
}

/// Everything in a project that waits for something, for the screens that draw it. `is_clash` is true
/// if its dates are too early for what it waits for.
pub fn list(days: &WorkingDays, items: &HashMap<i64, Planned>, waits: &HashMap<i64, Vec<Wait>>) -> Vec<Value> {
    let mut found: Vec<(i64, &Wait)> = waits.iter().flat_map(|(id, all)| all.iter().map(|wait| (*id, wait))).collect();
    found.sort_by_key(|(id, wait)| (*id, wait.other));
    let is_clash = |id: i64, wait: &Wait| {
        let (Some(item), Some(other)) = (items.get(&id), items.get(&wait.other)) else { return false };
        let spans = item.span().zip(other.span());
        !item.is_finished && spans.is_some_and(|(own, other)| wait.spare(days, own, other) < 0)
    };
    let describe = |(id, wait): (i64, &Wait)| json!({ "item_id": id, "waits_for_id": wait.other, "kind": wait.kind, "gap": wait.gap, "is_clash": is_clash(id, wait) });
    found.into_iter().map(describe).collect()
}

/// Sorts work items so that each one comes after everything it waits for.
pub fn in_order(items: &HashMap<i64, Planned>, waits: &HashMap<i64, Vec<Wait>>) -> Vec<i64> {
    let mut waiting: HashMap<i64, usize> = items.keys().map(|id| (*id, 0)).collect();
    let mut blocks: HashMap<i64, Vec<i64>> = HashMap::new();
    for (item, others) in waits {
        waiting.insert(*item, others.len());
        for wait in others {
            blocks.entry(wait.other).or_default().push(*item);
        }
    }
    let mut first: Vec<i64> = waiting.iter().filter(|(_, count)| **count == 0).map(|(id, _)| *id).collect();
    first.sort();
    let mut ready = VecDeque::from(first);
    let mut order = Vec::new();
    while let Some(id) = ready.pop_front() {
        order.push(id);
        for next in blocks.get(&id).into_iter().flatten() {
            if let Some(count) = waiting.get_mut(next) {
                *count -= 1;
                if *count == 0 {
                    ready.push_back(*next);
                }
            }
        }
    }
    order
}

#[derive(Default, Deserialize)]
pub struct Timing {
    #[serde(default)]
    kind: Kind,
    #[serde(default)]
    gap: i64,
}

/// Makes one work item wait for another, or changes how it waits. Without a body, it waits for the other to finish.
pub async fn add(
    State(app): State<App>,
    user: User,
    Path((id, waits_for)): Path<(i64, i64)>,
    timing: Option<Json<Option<Timing>>>,
) -> Result<Json<Value>> {
    let Timing { kind, gap } = timing.and_then(|Json(timing)| timing).unwrap_or_default();
    if gap.abs() > MOST_DAYS {
        return Err(invalid(format!("The gap can be at most {MOST_DAYS} working days.")));
    }
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_of_item(&tx, id)?, Role::Member)?;
    // Nobody can link to work in a project that they can't open, or find out that it exists.
    let other_project = project_of_item(&tx, waits_for)?;
    require_role(&tx, &user, other_project, Role::Viewer)?;
    // Follow the chain from the other item. If it leads back here, neither could ever start.
    let loops = db::exists(
        &tx,
        "WITH RECURSIVE chain(id) AS (
             SELECT ?1 UNION SELECT waits_for_id FROM dependencies JOIN chain ON item_id = chain.id)
         SELECT 1 FROM chain WHERE id = ?2",
        [waits_for, id],
    )?;
    if loops {
        return Err(invalid("That would make the two work items wait for each other."));
    }
    let is_new =
        !db::exists(&tx, "SELECT 1 FROM dependencies WHERE item_id = ? AND waits_for_id = ?", [id, waits_for])?;
    tx.execute(
        "INSERT INTO dependencies (item_id, waits_for_id, kind, gap) VALUES (?, ?, ?, ?)
         ON CONFLICT (item_id, waits_for_id) DO UPDATE SET kind = excluded.kind, gap = excluded.gap",
        params![id, waits_for, kind.name(), gap],
    )?;
    if is_new {
        record(&tx, id, user.id, "waits_for", None, key_and_title(&tx, waits_for)?.as_deref())?;
    }
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn remove(
    State(app): State<App>,
    user: User,
    Path((id, waits_for)): Path<(i64, i64)>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_of_item(&tx, id)?, Role::Member)?;
    if tx.execute("DELETE FROM dependencies WHERE item_id = ? AND waits_for_id = ?", [id, waits_for])? > 0 {
        record(&tx, id, user.id, "waits_for", key_and_title(&tx, waits_for)?.as_deref(), None)?;
    }
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}
