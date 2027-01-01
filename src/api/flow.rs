//! Where work has been over time: the cumulative flow chart, and how long work takes.
//! Both are worked out from `stays`, which says when each work item was in each column.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::{Role, User, require_role};
use crate::error::{Result, invalid};
use crate::{App, db};

const SECONDS_IN_A_DAY: i64 = 24 * 60 * 60;
const MOST_DAYS: i64 = 366;

#[derive(Deserialize)]
pub struct Period {
    /// How many days to look back over, including today.
    days: i64,
    /// Leave out for every team.
    team_id: Option<i64>,
}

impl Period {
    fn check(&self) -> Result<()> {
        if (1..=MOST_DAYS).contains(&self.days) { Ok(()) } else { Err(invalid("Choose from 1 to 366 days.")) }
    }
}

/// One time that a work item was in a column. Days are counted from 1 January 1970, in UTC.
struct Stay {
    item_id: i64,
    state_id: i64,
    is_done: bool,
    first_day: i64,
    /// The day it left, if it has.
    left: Option<i64>,
}

/// How much work was in each column at the end of each day. Work that was finished before the first day is left out,
/// or a long-running project's chart would show little else.
pub async fn flow(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Query(period): Query<Period>,
) -> Result<Json<Value>> {
    period.check()?;
    let (today, stays) = {
        let db = app.read();
        require_role(&db, &user, project_id, Role::Viewer)?;
        let today: i64 = db.query_row("SELECT unixepoch('now') / ?", [SECONDS_IN_A_DAY], |row| row.get(0))?;
        // Epics and features are left out because their work is in the stories below them.
        let stays: Vec<Stay> = db
            .prepare_cached(
                "SELECT item_id, stays.state_id, category = 'done', unixepoch(since) / ?3, unixepoch(until) / ?3
                 FROM stays JOIN states ON states.id = stays.state_id JOIN live_items AS items ON items.id = item_id
                 WHERE states.project_id = ?1 AND (?2 IS NULL OR team_id = ?2)
                   AND type NOT IN ('epic', 'feature') AND category <> 'cancelled'
                 ORDER BY item_id, since",
            )?
            .query_map(params![project_id, period.team_id, SECONDS_IN_A_DAY], |row| {
                Ok(Stay {
                    item_id: row.get(0)?,
                    state_id: row.get(1)?,
                    is_done: row.get(2)?,
                    first_day: row.get(3)?,
                    left: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        (today, stays)
    };

    // A newer project's chart starts from nothing, on the day before its first work.
    let earliest = stays.iter().map(|stay| stay.first_day).min().unwrap_or(today);
    let first_day = (today - period.days + 1).max(earliest - 1);
    let length = (today - first_day + 1).max(0) as usize;

    let mut columns: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    // The work item that was already finished on the first day, if it is the one being counted.
    let mut finished_before = None;
    for stay in stays {
        // Moving from one done column to another doesn't finish it again.
        if stay.is_done && (stay.first_day < first_day || finished_before == Some(stay.item_id)) {
            finished_before = Some(stay.item_id);
            continue;
        }
        if !stay.is_done {
            finished_before = None;
        }
        let counts = columns.entry(stay.state_id).or_insert_with(|| vec![0; length]);
        let from = (stay.first_day - first_day).max(0) as usize;
        let to = (stay.left.unwrap_or(today + 1) - first_day).clamp(0, length as i64) as usize;
        for count in counts.iter_mut().take(to).skip(from) {
            *count += 1;
        }
    }
    Ok(Json(json!({ "first_day": first_day, "columns": columns })))
}

/// When each piece of finished work was asked for, started and finished. Work that was already finished
/// when someone added it, such as from a spreadsheet, is left out because nobody knows how long it took.
pub async fn times(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Query(period): Query<Period>,
) -> Result<Json<Vec<Value>>> {
    period.check()?;
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    // Work that was reopened counts from when it was first started until it was last finished.
    Ok(Json(db::rows(
        &db,
        "WITH history AS (SELECT item_id, category, since, until FROM stays JOIN states ON states.id = state_id),
         finished AS (
             SELECT items.id, items.created_at AS asked_at,
                    (SELECT min(since) FROM history WHERE item_id = items.id AND category = 'in_progress') AS started_at,
                    (SELECT min(since) FROM history WHERE item_id = items.id AND category = 'done' AND since >= coalesce(
                        (SELECT max(until) FROM history WHERE item_id = items.id AND category <> 'done'), '')) AS finished_at
             FROM live_items AS items JOIN states ON states.id = state_id
             WHERE items.project_id = ?1 AND category = 'done' AND (?2 IS NULL OR team_id = ?2)
               AND type NOT IN ('epic', 'feature'))
         SELECT id, asked_at, started_at, finished_at FROM finished
         WHERE date(finished_at) > date('now', ?3 || ' days') AND unixepoch(finished_at) - unixepoch(asked_at) >= 60
         ORDER BY finished_at, id",
        params![project_id, period.team_id, -period.days],
    )?))
}
