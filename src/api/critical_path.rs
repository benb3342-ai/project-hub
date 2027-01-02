//! The critical path: the work that decides when a plan ends, because any delay to it delays the end.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::Connection;
use serde_json::{Value, json};

use super::dependencies::{self, in_order};
use super::timeline::{load_plan, working_days};
use crate::error::Result;

/// Says when the plan ends, and how many working days each piece of unfinished work can slip before that moves.
/// Work with no days to spare is on the critical path. Below zero, it already overlaps work that waits for it.
pub fn find(db: &Connection, project_id: i64, what_if: Option<i64>) -> Result<Value> {
    let days = working_days(db, project_id)?;
    let items = load_plan(db, project_id, what_if)?;
    let waits = dependencies::load(db, project_id)?;

    // Work that holds other dated work only sums it up, so it doesn't count unless something is linked to it.
    let parents: HashSet<i64> =
        items.values().filter(|item| item.span().is_some()).filter_map(|item| item.parent_id).collect();
    let linked: HashSet<i64> =
        waits.iter().flat_map(|(id, others)| others.iter().map(|wait| wait.other).chain([*id])).collect();
    let spans: HashMap<i64, _> = items
        .iter()
        .filter(|(id, item)| !item.is_finished && !item.is_elsewhere && (!parents.contains(id) || linked.contains(id)))
        .filter_map(|(id, item)| Some((*id, item.span()?)))
        .collect();
    let Some(end) = spans.values().map(|(_, due)| *due).max() else {
        return Ok(json!({ "end": null, "spare": {} }));
    };

    let mut spare: BTreeMap<i64, i64> = spans.iter().map(|(id, (_, due))| (*id, days.days_later(*due, end))).collect();
    // Last first, so that what waits for each piece of work is settled before the work itself.
    for id in in_order(&items, &waits).into_iter().rev() {
        let Some((own, own_spare)) = spans.get(&id).zip(spare.get(&id).copied()) else { continue };
        for wait in waits.get(&id).into_iter().flatten() {
            if let Some((other, other_spare)) = spans.get(&wait.other).zip(spare.get_mut(&wait.other)) {
                *other_spare = (*other_spare).min(wait.spare(&days, *own, *other) + own_spare);
            }
        }
    }
    Ok(json!({ "end": end.to_string(), "spare": spare }))
}
