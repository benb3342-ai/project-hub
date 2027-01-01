//! The critical path: the work that decides when a plan ends, because any delay to it delays the end.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::Connection;
use serde_json::{Value, json};

use super::timeline::{in_order, load_dependencies, load_plan, working_days};
use crate::error::Result;

/// Says when the plan ends, and how many working days each piece of unfinished work can slip before that moves.
/// Work with no days to spare is on the critical path. Below zero, it already overlaps work that waits for it.
pub fn find(db: &Connection, project_id: i64) -> Result<Value> {
    let days = working_days(db, project_id)?;
    let items = load_plan(db, project_id)?;
    let waits_for = load_dependencies(db, project_id)?;

    // Work that holds other dated work only sums it up, so it doesn't count unless something is linked to it.
    let parents: HashSet<i64> =
        items.values().filter(|item| item.span().is_some()).filter_map(|item| item.parent_id).collect();
    let linked: HashSet<i64> = waits_for.iter().flat_map(|(id, others)| others.iter().chain([id])).copied().collect();
    let spans: HashMap<i64, _> = items
        .iter()
        .filter(|(id, item)| !item.is_finished && (!parents.contains(id) || linked.contains(id)))
        .filter_map(|(id, item)| Some((*id, item.span()?)))
        .collect();
    let Some(end) = spans.values().map(|(_, due)| *due).max() else {
        return Ok(json!({ "end": null, "spare": {} }));
    };

    let mut spare: BTreeMap<i64, i64> = spans.iter().map(|(id, (_, due))| (*id, days.days_later(*due, end))).collect();
    // Last first, so that what waits for each piece of work is settled before the work itself.
    for id in in_order(&items, &waits_for).into_iter().rev() {
        let Some(((start, _), own_spare)) = spans.get(&id).zip(spare.get(&id).copied()) else { continue };
        for other in waits_for.get(&id).into_iter().flatten() {
            if let Some(((_, due), other_spare)) = spans.get(other).zip(spare.get_mut(other)) {
                let gap = days.days_later(*due, days.on_or_after(*start)) - 1;
                *other_spare = (*other_spare).min(gap + own_spare);
            }
        }
    }
    Ok(json!({ "end": end.to_string(), "spare": spare }))
}
