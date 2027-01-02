//! Work items: creating, changing, ranking and discussing them.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::{Path, Query, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::attachments::{self, Holder};
use super::bin::{self, Kind};
use super::notifications::has_unread;
use super::{
    check_date_order, checklists, comments, fields as own_fields, links, moves, optional_date, required_text, rules,
    safe, sprints, templates, types, votes,
};
use crate::auth::{Role, User, require_role};
use crate::error::{AppError, Result, internal, invalid, not_found};
use crate::notifications::{self, Subject};
use crate::{App, db};

/// Keeps one request from holding up everyone else for long.
const MOST_AT_ONCE: usize = 1000;

/// What lists and boards show for each work item.
const SUMMARY: &str = "
    SELECT items.id, projects.key || '-' || number AS key, type, work_type_id, title, priority, points, hours,
           start_date, due_date, state_id, team_id, sprint_id, milestone_id, release_id, module_id, assignee_id,
           skill_id, is_private,
           (SELECT id FROM live_items AS parents WHERE parents.id = items.parent_id) AS parent_id,
           items.created_at, updated_at, state_since,
           EXISTS (SELECT 1 FROM held_up WHERE item_id = items.id) AS is_blocked,
           (SELECT coalesce(sum(time_entries.hours), 0) FROM time_entries WHERE item_id = items.id) AS hours_spent,
           (SELECT group_concat(label_id) FROM item_labels WHERE item_id = items.id) AS label_ids,
           (SELECT group_concat(user_id) FROM item_helpers WHERE item_id = items.id) AS helper_ids,
           (SELECT count(*) FROM votes WHERE item_id = items.id) AS votes,
           (SELECT count(*) FROM checklist_lines WHERE item_id = items.id) AS checks,
           (SELECT count(*) FROM checklist_lines WHERE item_id = items.id AND is_done) AS checks_done,
           (SELECT json_group_object(CAST(field_id AS TEXT), value) FROM field_values WHERE item_id = items.id)
               AS field_values
    FROM live_items AS items JOIN projects ON projects.id = items.project_id";

pub fn project_of_item(db: &Connection, item_id: i64) -> Result<i64> {
    db::value(db, "SELECT project_id FROM live_items WHERE id = ?", [item_id])?
        .ok_or_else(|| not_found("That work item"))
}

/// How the history names a work item, such as "WEB-12 Order the racks". The history of one thing can be read by
/// people who can't see the other, so private work is only a number.
const NAME: &str = "key || '-' || number || iif(is_private, ' (private)', ' ' || title)";

pub fn key_and_title(db: &Connection, item_id: i64) -> Result<Option<String>> {
    Ok(db::value(
        db,
        &format!("SELECT {NAME} FROM items JOIN projects ON projects.id = project_id WHERE items.id = ?"),
        [item_id],
    )?)
}

/// A work item and everything inside it, with each parent before its children.
pub fn family(db: &Connection, id: i64) -> Result<Vec<i64>> {
    let sql = "WITH RECURSIVE family(id, depth, rank) AS (
                   SELECT ?, 0, 0
                   UNION ALL
                   SELECT children.id, depth + 1, children.rank
                   FROM live_items AS children JOIN family ON children.parent_id = family.id)
               SELECT id FROM family ORDER BY depth, rank, id";
    Ok(db.prepare(sql)?.query_map([id], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// Gives out a project's next number.
pub fn take_number(db: &Connection, project_id: i64) -> Result<i64> {
    let sql = "UPDATE projects SET next_number = next_number + 1 WHERE id = ? RETURNING next_number - 1";
    Ok(db.query_row(sql, [project_id], |row| row.get(0))?)
}

/// The column that new work starts in.
pub fn first_state(db: &Connection, project_id: i64) -> Result<i64> {
    let sql = "SELECT id FROM states WHERE project_id = ? AND category NOT IN ('done', 'cancelled')
               ORDER BY position LIMIT 1";
    db::value(db, sql, [project_id])?.ok_or_else(|| internal("the project has no column for new work"))
}

/// Adds a line to a work item's history, and tells its followers.
pub fn record(
    db: &Connection,
    item_id: i64,
    user_id: i64,
    field: &str,
    old: Option<&str>,
    new: Option<&str>,
) -> Result<()> {
    let activity_id = record_quietly(db, item_id, user_id, field, old, new)?;
    notifications::item_changed(db, item_id, user_id, activity_id, field)
}

/// Adds a line to a work item's history without telling anyone, and returns its id.
pub fn record_quietly(
    db: &Connection,
    item_id: i64,
    user_id: i64,
    field: &str,
    old: Option<&str>,
    new: Option<&str>,
) -> Result<i64> {
    db.prepare_cached(&format!(
        "INSERT INTO activity (item_id, user_id, field, old_value, new_value, created_at)
         VALUES (?, ?, ?, ?, ?, {})",
        db::NOW
    ))?
    .execute(params![item_id, user_id, field, old, new])?;
    Ok(db.last_insert_rowid())
}

/// Turns the text that SQLite gives us for labels and helpers ("1,2,3") and a project's own fields into proper lists.
fn read_lists(items: &mut [Value]) {
    for item in items {
        for list in ["label_ids", "helper_ids"] {
            let ids: Vec<i64> =
                item[list].as_str().unwrap_or_default().split(',').filter_map(|id| id.parse().ok()).collect();
            item[list] = json!(ids);
        }
        item["field_values"] = own_fields::read_values(&item["field_values"]);
    }
}

#[derive(Deserialize)]
pub struct Search {
    #[serde(default)]
    q: String,
}

pub async fn list(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Query(search): Query<Search>,
) -> Result<Json<Vec<Value>>> {
    let db = app.read();
    require_role(&db, &user, project_id, Role::Viewer)?;
    let text = search.q.trim();
    // instr() treats what was typed as plain text, so % and _ need no special care.
    let sql = format!(
        "{SUMMARY} WHERE items.project_id = ?1
           AND (?2 = '' OR instr(lower(title), lower(?2)) OR instr(lower(items.description), lower(?2))
                OR projects.key || '-' || number = upper(?2)
                OR EXISTS (SELECT 1 FROM field_texts WHERE item_id = items.id AND kind <> 'checkbox'
                           AND instr(lower(text), lower(?2)))
                OR EXISTS (SELECT 1 FROM checklist_lines WHERE item_id = items.id AND instr(lower(text), lower(?2))))
         ORDER BY rank, items.id"
    );
    let mut items = db::rows(&db, &sql, params![project_id, text])?;
    read_lists(&mut items);
    Ok(Json(items))
}

/// Finds a work item by its key. An old key finds work that has since moved to another project.
pub async fn get_by_key(State(app): State<App>, user: User, Path(key): Path<String>) -> Result<Json<Value>> {
    let missing = || not_found("That work item");
    let (project_key, number) = key.rsplit_once('-').ok_or_else(missing)?;
    let number: i64 = number.parse().map_err(|_| missing())?;
    let db = app.read();
    let (id, project_id): (i64, i64) = db
        .query_row(
            "SELECT items.id, items.project_id
             FROM projects JOIN every_number ON every_number.project_id = projects.id
             JOIN live_items AS items ON items.id = item_id WHERE key = ? AND every_number.number = ?",
            params![project_key.to_uppercase(), number],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or_else(missing)?;
    require_role(&db, &user, project_id, Role::Viewer)?;
    let mut item = full_item(&db, &user, id)?;
    item["is_unread"] = json!(has_unread(&db, &user, Subject::Item(id))?);
    Ok(Json(item))
}

/// A work item with everything its side panel shows. It may be connected to things in other projects,
/// so those the person can't open are left out.
pub fn full_item(db: &Connection, user: &User, id: i64) -> Result<Value> {
    let mut found = db::rows(db, &format!("{SUMMARY} WHERE items.id = ?"), [id])?;
    read_lists(&mut found);
    let mut item = found.pop().ok_or_else(|| not_found("That work item"))?;
    item["description"] = json!(db::value::<String>(db, "SELECT description FROM items WHERE id = ?", [id])?);
    let planning =
        "SELECT interval_id, business_value, time_criticality, risk_reduction, job_size FROM items WHERE id = ?";
    if let Some(Value::Object(planning)) = db::row(db, planning, [id])? {
        planning.into_iter().for_each(|(name, value)| item[name] = value);
    }
    item["created_by_name"] = json!(db::value::<String>(
        db,
        "SELECT name FROM users WHERE id = (SELECT created_by FROM items WHERE id = ?)",
        [id],
    )?);
    item["voters"] = json!(votes::voters(db, id)?);
    item["reader_ids"] = json!(people_in(db, "item_readers", id)?);
    item["comments"] = json!(comments::list(db, user, id)?);
    item["attachments"] = json!(attachments::list(db, Holder::Item(id))?);
    item["activity"] = json!(db::rows(
        db,
        "SELECT activity.id, coalesce(made_by, name) AS user_name, field, old_value, new_value, activity.created_at
         FROM activity JOIN users ON users.id = user_id WHERE item_id = ? ORDER BY activity.id DESC",
        [id],
    )?);
    let linked =
        "SELECT items.id, projects.key || '-' || number AS key, title, type, work_type_id, start_date, due_date,
                states.name AS state_name, kind AS timing, gap
         FROM dependencies JOIN live_items AS items ON items.id = LINKED JOIN projects ON projects.id = items.project_id
         JOIN states ON states.id = state_id
         WHERE OWN = ?1 AND (?2 OR items.project_id IN (SELECT project_id FROM memberships WHERE user_id = ?3))
         ORDER BY items.id";
    let waits_for = linked.replace("LINKED", "waits_for_id").replace("OWN", "item_id");
    let blocks = linked.replace("LINKED", "item_id").replace("OWN", "waits_for_id");
    item["waits_for"] = json!(db::rows(db, &waits_for, params![id, user.is_admin, user.id])?);
    item["blocks"] = json!(db::rows(db, &blocks, params![id, user.is_admin, user.id])?);
    item["links"] = json!(links::links_of(db, user, id)?);
    item["checklist_lines"] = json!(checklists::lines_of(db, id)?);
    item["repeat"] = json!(db::row(
        db,
        "SELECT every, unit, repeats.start_date FROM repeats JOIN items ON repeat_id = repeats.id WHERE items.id = ?",
        [id],
    )?);
    item["time"] = json!(db::rows(
        db,
        "SELECT time_entries.id, user_id, name AS user_name, day, hours, note, is_overtime
         FROM time_entries JOIN users ON users.id = user_id WHERE item_id = ? ORDER BY day DESC, time_entries.id DESC",
        [id],
    )?);
    item["pages"] = json!(db::rows(
        db,
        "SELECT pages.id, title, key AS project_key FROM live_pages AS pages JOIN page_items ON page_id = pages.id
         JOIN projects ON projects.id = project_id
         WHERE item_id = ?1 AND (?2 OR project_id IN (SELECT project_id FROM memberships WHERE user_id = ?3))
         ORDER BY title COLLATE NOCASE",
        params![id, user.is_admin, user.id],
    )?);
    item["followers"] = json!(notifications::followers(db, Subject::Item(id))?);
    item["goals"] = json!(super::goals::goals_of(db, id)?);
    item["risks"] = json!(super::risks::risks_for(db, id)?);
    item["git"] = json!(super::git::links_for(db, id)?);
    Ok(item)
}

/// Creates a work item. The body holds a title, any other fields that `update` accepts,
/// and perhaps the `template_id` of a template to fill in the rest.
pub async fn create(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(mut fields): Json<Map<String, Value>>,
) -> Result<Json<Value>> {
    let template_id = fields.remove("template_id").filter(|id| !id.is_null());
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Member)?;
    if let Some(template_id) = template_id {
        fields = templates::fill_in(&tx, project_id, &template_id, fields)?;
    }
    let title = fields.remove("title").unwrap_or_default();
    let id = insert(&tx, &user, project_id, title.as_str().unwrap_or_default(), fields)?;
    let item = full_item(&tx, &user, id)?;
    tx.commit()?;
    Ok(Json(item))
}

/// Adds a work item at the end of the backlog and returns its id.
pub fn insert(db: &Connection, user: &User, project_id: i64, title: &str, fields: Map<String, Value>) -> Result<i64> {
    let id = insert_untold(db, user, project_id, title)?;
    notifications::follow_if_new(db, Subject::Item(id), user.id)?;
    let says_who_sees_it = fields.contains_key("is_private");
    change_fields(db, user, id, fields, History::Skip)?;
    if !says_who_sees_it {
        keep_private_inside(db, id)?;
    }
    rules::after_creating(db, user, id)?;
    sprints::snapshot_active(db, project_id)?;
    Ok(id)
}

/// New work inside something private starts private, and can be seen by the same people.
fn keep_private_inside(db: &Connection, id: i64) -> Result<()> {
    let sql = "UPDATE items SET is_private = 1 WHERE id = ? AND parent_id IN (SELECT id FROM items WHERE is_private)";
    if db.execute(sql, [id])? > 0 {
        db.execute(
            "INSERT INTO item_readers (item_id, user_id) SELECT items.id, user_id
             FROM items JOIN item_readers ON item_readers.item_id = items.parent_id WHERE items.id = ?",
            [id],
        )?;
    }
    Ok(())
}

/// Adds one of many work items from a file. Nobody is told, or they might find hundreds of
/// things in their inbox. Call `sprints::snapshot_active` after the last one.
pub fn insert_imported(
    db: &Connection,
    user: &User,
    project_id: i64,
    title: &str,
    fields: Map<String, Value>,
) -> Result<i64> {
    let id = insert_untold(db, user, project_id, title)?;
    if let Some(assignee) = fields.get("assignee_id").and_then(Value::as_i64) {
        notifications::follow_if_new(db, Subject::Item(id), assignee)?;
    }
    for helper in fields.get("helper_ids").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_i64) {
        notifications::follow_if_new(db, Subject::Item(id), helper)?;
    }
    change_fields(db, user, id, fields, History::SkipAndTellNobody)?;
    Ok(id)
}

/// Adds a work item that Project Hub makes by itself. The history and the inbox say it came from `made_by`,
/// and the person it is assigned to is told even if they are the one who set it up.
pub fn insert_automatically(
    db: &Connection,
    owner: &User,
    project_id: i64,
    title: &str,
    fields: Map<String, Value>,
    made_by: &str,
) -> Result<i64> {
    let id = insert_untold(db, owner, project_id, title)?;
    let created: i64 =
        db.query_row("UPDATE activity SET made_by = ? WHERE item_id = ? RETURNING id", params![made_by, id], |row| {
            row.get(0)
        })?;
    let assignee = fields.get("assignee_id").and_then(Value::as_i64);
    let description = fields.get("description").and_then(Value::as_str).unwrap_or_default().to_owned();
    change(db, owner, id, fields, History::SkipAndTellNobody, true)?;
    if let Some(assignee) = assignee {
        notifications::assigned_automatically(db, id, owner.id, assignee, created)?;
    }
    notifications::mentioned(db, Subject::Item(id), owner.id, None, "", &description)?;
    rules::after_creating(db, owner, id)?;
    sprints::snapshot_active(db, project_id)?;
    Ok(id)
}

/// Adds a work item with only a title.
fn insert_untold(db: &Connection, user: &User, project_id: i64, title: &str) -> Result<i64> {
    let title = required_text(title, "The title", 300)?;
    db.execute(
        &format!(
            "INSERT INTO items (project_id, number, title, rank, state_id, team_id, created_by, created_at, updated_at,
                                state_since)
             VALUES (?1, ?4, ?2, (SELECT coalesce(max(rank), 0) + 1 FROM items WHERE project_id = ?1), ?5,
                     (SELECT min(id) FROM teams WHERE project_id = ?1), ?3, {now}, {now}, {now})",
            now = db::NOW
        ),
        params![project_id, title, user.id, take_number(db, project_id)?, first_state(db, project_id)?],
    )?;
    let id = db.last_insert_rowid();
    record(db, id, user.id, "created", None, None)?;
    Ok(id)
}

/// Changes any of a work item's fields. Fields left out stay as they are.
pub async fn update(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(fields): Json<Map<String, Value>>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_of_item(&tx, id)?, Role::Member)?;
    apply_changes(&tx, &user, id, fields, History::Record)?;
    let item = full_item(&tx, &user, id)?;
    tx.commit()?;
    Ok(Json(item))
}

/// The same change to several work items.
#[derive(Deserialize)]
pub struct ChangeToMany {
    item_ids: BTreeSet<i64>,
    /// Any fields that `update` accepts, except `label_ids`.
    #[serde(default)]
    changes: Map<String, Value>,
    #[serde(default)]
    add_label_ids: BTreeSet<i64>,
    #[serde(default)]
    remove_label_ids: BTreeSet<i64>,
}

/// Changes several work items together. If any of them can't be changed, none are.
pub async fn update_many(
    State(app): State<App>,
    user: User,
    Path(project_id): Path<i64>,
    Json(change): Json<ChangeToMany>,
) -> Result<Json<Value>> {
    if change.item_ids.len() > MOST_AT_ONCE {
        return Err(invalid(format!("Change at most {MOST_AT_ONCE} work items at once.")));
    }
    if change.changes.contains_key("label_ids") {
        return Err(invalid("Say which labels to add or remove instead."));
    }
    let mut db = app.db();
    let tx = db.transaction()?;
    require_role(&tx, &user, project_id, Role::Member)?;
    for &id in &change.item_ids {
        let key: String = db::value(
            &tx,
            "SELECT key || '-' || number FROM live_items AS items JOIN projects ON projects.id = project_id
             WHERE items.id = ? AND project_id = ?",
            [id, project_id],
        )?
        .ok_or_else(|| not_found("One of those work items"))?;
        let mut fields = change.changes.clone();
        if !change.add_label_ids.is_empty() || !change.remove_label_ids.is_empty() {
            let current: BTreeSet<i64> = tx
                .prepare_cached("SELECT label_id FROM item_labels WHERE item_id = ?")?
                .query_map([id], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let labels = &(&current | &change.add_label_ids) - &change.remove_label_ids;
            fields.insert("label_ids".into(), json!(labels));
        }
        change_fields(&tx, &user, id, fields, History::Record).map_err(|problem| AppError {
            message: format!("Nothing was changed, because of {key}. {}", problem.message),
            ..problem
        })?;
    }
    sprints::snapshot_active(&tx, project_id)?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// Moves a work item to the bin. What was inside it stays, without a parent unless it is restored.
pub async fn delete(State(app): State<App>, user: User, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = project_of_item(&tx, id)?;
    require_role(&tx, &user, project_id, Role::Admin)?;
    bin::put(&tx, &user, Kind::Item, id)?;
    sprints::snapshot_active(&tx, project_id)?;
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Clone, Copy, PartialEq)]
pub enum History {
    Record,
    Skip,
    /// For work that comes from a file, where telling people about each item would be too much.
    SkipAndTellNobody,
}

/// Higher levels can hold lower ones: an epic holds features, stories, bugs and tasks.
pub fn level(item_type: &str) -> Option<u8> {
    match item_type {
        "epic" => Some(0),
        "feature" => Some(1),
        "story" | "bug" => Some(2),
        "task" => Some(3),
        _ => None,
    }
}

/// The one place work items are changed, so the rules and the history always apply.
pub fn apply_changes(
    db: &Connection,
    user: &User,
    id: i64,
    fields: Map<String, Value>,
    history: History,
) -> Result<()> {
    if change_fields(db, user, id, fields, history)? {
        sprints::snapshot_active(db, project_of_item(db, id)?)?;
    }
    Ok(())
}

/// Does the work of `apply_changes`, except for today's burndown figures. Says whether anything changed.
pub fn change_fields(
    db: &Connection,
    user: &User,
    id: i64,
    fields: Map<String, Value>,
    history: History,
) -> Result<bool> {
    let state = || db::value::<i64>(db, "SELECT state_id FROM items WHERE id = ?", [id]);
    let before = state()?;
    let is_changed = change(db, user, id, fields, history, false)?;
    if history == History::Record && state()? != before {
        rules::after_moving(db, user, id)?;
    }
    Ok(is_changed)
}

/// Makes a change that nobody asked for directly, because of a rule or a merged pull request.
/// The history and the inbox say it came from `made_by`. Says whether anything changed.
pub fn change_by_itself(
    db: &Connection,
    user: &User,
    id: i64,
    fields: Map<String, Value>,
    made_by: &str,
) -> Result<bool> {
    let last: i64 = db.query_row("SELECT coalesce(max(id), 0) FROM activity", [], |row| row.get(0))?;
    let is_changed = change(db, user, id, fields, History::Record, true)?;
    let changes = db
        .prepare_cached("UPDATE activity SET made_by = ? WHERE id > ? AND item_id = ? RETURNING id")?
        .query_map(params![made_by, last, id], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    for change in changes {
        notifications::item_changed_automatically(db, id, user.id, change)?;
    }
    Ok(is_changed)
}

/// Moves work to another column by itself, and does what the rules say about that.
pub fn move_by_itself(db: &Connection, user: &User, id: i64, state_id: i64, made_by: &str) -> Result<()> {
    if change_by_itself(db, user, id, Map::from_iter([("state_id".to_owned(), json!(state_id))]), made_by)? {
        rules::after_moving(db, user, id)?;
        sprints::snapshot_active(db, project_of_item(db, id)?)?;
    }
    Ok(())
}

/// Saves new values, records them and tells people. Limits on moving between columns hold back people,
/// but not what Project Hub does by itself.
fn change(
    db: &Connection,
    user: &User,
    id: i64,
    mut fields: Map<String, Value>,
    history: History,
    is_by_itself: bool,
) -> Result<bool> {
    let project_id = project_of_item(db, id)?;
    let current = db::row(db, "SELECT * FROM items WHERE id = ?", [id])?.ok_or_else(|| not_found("That work item"))?;

    // A sprint belongs to a team, so the two must agree.
    if let Some(sprint_id) = fields.get("sprint_id").and_then(Value::as_i64) {
        let team: Option<i64> = db::value(
            db,
            "SELECT team_id FROM sprints WHERE id = ? AND project_id = ? AND status <> 'completed'",
            [sprint_id, project_id],
        )?;
        let team = team.ok_or_else(|| invalid("Choose a sprint that hasn't finished."))?;
        fields.insert("team_id".into(), json!(team));
    } else if fields.get("team_id").is_some_and(|team| *team != current["team_id"]) {
        fields.insert("sprint_id".into(), Value::Null);
    }

    // `type` always says which built-in type it works like.
    if let Some(chosen) = fields.get("work_type_id").filter(|chosen| !chosen.is_null()) {
        fields.insert("type".into(), json!(types::base_of(db, project_id, chosen)?));
    } else if fields.contains_key("type") {
        fields.insert("work_type_id".into(), Value::Null);
    }
    let old_type = if fields.contains_key("type") { Some(types::name_for(db, id)?) } else { None };

    safe::keep_features_consistent(db, &current, &mut fields)?;
    let could_see = notifications::people_who_see(db, id, [user.id])?.contains(&user.id);

    let mut changed = false;
    let mut moved_to = None;
    for (field, given) in &fields {
        if field == "label_ids" {
            changed |= change_labels(db, user, id, project_id, given, history)?;
            continue;
        }
        if field == "helper_ids" {
            changed |= change_helpers(db, user, id, project_id, given, history)?;
            continue;
        }
        if field == "reader_ids" {
            changed |= change_readers(db, user, id, project_id, given, history)?;
            continue;
        }
        // Lines are added to a list here, and changed one by one in `checklists`.
        if checklists::LISTS.contains(&field.as_str()) {
            changed |= checklists::add_lines(db, user, id, field, given, history)?;
            continue;
        }
        if field == "field_values" {
            changed |= own_fields::change_values(db, user, id, project_id, given, history)?;
            continue;
        }
        let new = checked_value(db, project_id, field, given)?;
        let old = &current[field.as_str()];
        // Compare as numbers so that 3 and 3.0 count as the same.
        if *old == new || (old.is_number() && old.as_f64() == new.as_f64()) {
            continue;
        }
        changed = true;
        if field == "state_id" && !is_by_itself {
            let to = new.as_i64().unwrap_or_default();
            moves::check_person(db, user, to)?;
            // New work can start in any column, however much is filled in.
            if history == History::Record {
                moves::check_route(db, old.as_i64().unwrap_or_default(), to)?;
                moved_to = Some(to);
            }
        }
        // `checked_value` has already refused any name that isn't one of our columns.
        db.prepare_cached(&format!("UPDATE items SET {field} = ? WHERE id = ?"))?.execute(params![to_sql(&new), id])?;
        if field == "state_id" {
            db.execute(&format!("UPDATE items SET state_since = {} WHERE id = ?", db::NOW), [id])?;
        }
        let is_type = field == "type" || field == "work_type_id";
        if history == History::Record && !is_type {
            let (old, new) = if field == "description" {
                (None, None)
            } else {
                (readable(db, field, old)?, readable(db, field, &new)?)
            };
            record(db, id, user.id, field, old.as_deref(), new.as_deref())?;
        }
        match (field.as_str(), &new) {
            _ if history == History::SkipAndTellNobody => {}
            ("assignee_id", Value::Number(_)) => {
                notifications::assigned(db, id, user.id, new.as_i64().unwrap_or_default())?;
            }
            ("description", Value::String(text)) => {
                notifications::mentioned(db, Subject::Item(id), user.id, None, old.as_str().unwrap_or_default(), text)?;
            }
            _ => {}
        }
    }
    if let Some(old) = old_type.filter(|_| changed && history == History::Record) {
        let new = types::name_for(db, id)?;
        if old != new {
            record(db, id, user.id, "type", Some(&old), Some(&new))?;
        }
    }
    if let Some(to) = moved_to {
        moves::check_needs(db, id, to)?;
    }
    if changed {
        // Whoever it's assigned to doesn't need to be a helper as well.
        db.execute(
            "DELETE FROM item_helpers WHERE item_id = ?1 AND user_id = (SELECT assignee_id FROM items WHERE id = ?1)",
            [id],
        )?;
        if could_see && !notifications::people_who_see(db, id, [user.id])?.contains(&user.id) {
            // Nobody loses sight of something by making it private, or by giving it to someone else.
            db.execute("INSERT INTO item_readers (item_id, user_id) VALUES (?, ?)", [id, user.id])?;
        }
        if fields.get("is_private") == Some(&json!(true)) {
            forget_title_elsewhere(db, id)?;
        }
        check_dates_and_family(db, id)?;
        db.execute(&format!("UPDATE items SET updated_at = {} WHERE id = ?", db::NOW), [id])?;
    }
    Ok(changed)
}

/// Checks a new value for a field, and returns it in the form we store.
pub fn checked_value(db: &Connection, project_id: i64, field: &str, value: &Value) -> Result<Value> {
    let one_of = |allowed: &[&str]| match value.as_str() {
        Some(text) if allowed.contains(&text) => Ok(value.clone()),
        _ => Err(invalid(format!("That isn't a {field} we recognise."))),
    };
    // Checks that something chosen from a list exists and belongs to this project.
    let reference = |sql: &str, what: &str| match value {
        Value::Null => Ok(Value::Null),
        _ => match value.as_i64() {
            Some(id) if db::exists(db, sql, [id, project_id])? => Ok(json!(id)),
            _ => Err(invalid(format!("That {what} isn't available in this project."))),
        },
    };
    let required = |checked: Value| {
        if checked.is_null() {
            Err(invalid(format!("Choose a {}.", field.trim_end_matches("_id"))))
        } else {
            Ok(checked)
        }
    };
    match field {
        "title" => Ok(json!(required_text(value.as_str().unwrap_or_default(), "The title", 300)?)),
        "description" => match value.as_str() {
            Some(text) if text.len() <= 200_000 => Ok(value.clone()),
            Some(_) => Err(invalid("The description is too long.")),
            None => Err(invalid("The description must be text.")),
        },
        "type" => one_of(&types::BUILT_IN),
        // `types::base_of` has already checked this.
        "work_type_id" => Ok(value.clone()),
        "is_private" => match value {
            Value::Bool(_) => Ok(value.clone()),
            _ => Err(invalid("Say whether it is private with true or false.")),
        },
        "priority" => one_of(&["urgent", "high", "medium", "low", "none"]),
        "points" | "hours" => match value {
            Value::Null => Ok(Value::Null),
            _ => match value.as_f64() {
                Some(number) if (0.0..=100_000.0).contains(&number) => Ok(json!(number)),
                _ => Err(invalid(format!("The {field} must be a number, 0 or more."))),
            },
        },
        "start_date" | "due_date" => Ok(json!(optional_date(value)?)),
        "state_id" => required(reference("SELECT 1 FROM states WHERE id = ? AND project_id = ?", "column")?),
        "team_id" => required(reference("SELECT 1 FROM teams WHERE id = ? AND project_id = ?", "team")?),
        "sprint_id" => reference("SELECT 1 FROM sprints WHERE id = ? AND project_id = ?", "sprint"),
        "milestone_id" => reference("SELECT 1 FROM milestones WHERE id = ? AND project_id = ?", "milestone"),
        "release_id" => reference("SELECT 1 FROM releases WHERE id = ? AND project_id = ?", "release"),
        "module_id" => reference("SELECT 1 FROM modules WHERE id = ? AND project_id = ?", "module"),
        "parent_id" => reference("SELECT 1 FROM live_items WHERE id = ? AND project_id = ?", "parent"),
        "assignee_id" => {
            reference("SELECT 1 FROM memberships WHERE user_id = ? AND project_id = ? AND role <> 'viewer'", "person")
        }
        "interval_id" => reference("SELECT 1 FROM intervals WHERE id = ? AND project_id = ?", "Planning Interval"),
        score if safe::SCORES.contains(&score) => safe::checked_score(value),
        "skill_id" => reference("SELECT 1 FROM skills WHERE id = ?1 AND ?2 IS NOT NULL", "skill"),
        _ => Err(invalid(format!("Work items have no field called {field}."))),
    }
}

/// Rules that depend on several fields at once, checked after they have all been saved.
fn check_dates_and_family(db: &Connection, id: i64) -> Result<()> {
    type Parent = Option<(String, i64)>;
    let (item_type, start, due, parent): (String, Option<String>, Option<String>, Parent) = db.query_row(
        "SELECT items.type, items.start_date, items.due_date, parents.type, parents.id
         FROM items LEFT JOIN live_items AS parents ON parents.id = items.parent_id WHERE items.id = ?",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get::<_, Option<_>>(3)?.zip(row.get(4)?))),
    )?;
    check_date_order(start.as_deref(), due.as_deref())?;
    // A parent is always a higher level than its children, which also rules out loops.
    if let Some((parent_type, parent_id)) = parent
        && level(&parent_type) >= level(&item_type)
    {
        let (item_type, parent_type) = (types::name_for(db, id)?, types::name_for(db, parent_id)?);
        return Err(invalid(format!("A {item_type} can't go inside a {parent_type}.")));
    }
    let mut children = db.prepare_cached("SELECT type, min(id) FROM live_items WHERE parent_id = ? GROUP BY type")?;
    for child in children.query_map([id], |row| Ok((row.get::<_, String>(0)?, row.get(1)?)))? {
        let (child_type, child_id) = child?;
        if level(&item_type) >= level(&child_type) {
            let (item_type, child_type) = (types::name_for(db, id)?, types::name_for(db, child_id)?);
            return Err(invalid(format!("This holds a {child_type}, so it can't become a {item_type}.")));
        }
    }
    Ok(())
}

fn change_labels(
    db: &Connection,
    user: &User,
    id: i64,
    project_id: i64,
    given: &Value,
    history: History,
) -> Result<bool> {
    let mut new: Vec<i64> =
        serde_json::from_value(given.clone()).map_err(|_| invalid("Labels must be a list of numbers."))?;
    new.sort_unstable();
    new.dedup();
    let names = || -> Result<Option<String>> {
        Ok(db::value(
            db,
            "SELECT group_concat(name, ', ' ORDER BY name)
             FROM item_labels JOIN labels ON labels.id = label_id WHERE item_id = ?",
            [id],
        )?
        .flatten())
    };
    let old_names = names()?;
    db.execute("DELETE FROM item_labels WHERE item_id = ?", [id])?;
    for label_id in new {
        let added = db.execute(
            "INSERT INTO item_labels (item_id, label_id) SELECT ?, id FROM labels WHERE id = ? AND project_id = ?",
            [id, label_id, project_id],
        )?;
        if added == 0 {
            return Err(invalid("That label isn't available in this project."));
        }
    }
    let new_names = names()?;
    let changed = old_names != new_names;
    if changed && history == History::Record {
        record(db, id, user.id, "labels", old_names.as_deref(), new_names.as_deref())?;
    }
    Ok(changed)
}

/// Changes who is working on something besides its assignee.
/// The ids of the people in `item_helpers` or `item_readers` for a work item.
fn people_in(db: &Connection, table: &str, id: i64) -> Result<BTreeSet<i64>> {
    Ok(db
        .prepare_cached(&format!("SELECT user_id FROM {table} WHERE item_id = ?"))?
        .query_map([id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Changes who a private work item is shared with. They must be in the project, but can be viewers.
fn change_readers(
    db: &Connection,
    user: &User,
    id: i64,
    project_id: i64,
    given: &Value,
    history: History,
) -> Result<bool> {
    let new: BTreeSet<i64> = serde_json::from_value(given.clone())
        .map_err(|_| invalid("The people it is shared with must be a list of numbers."))?;
    let old = people_in(db, "item_readers", id)?;
    if new == old {
        return Ok(false);
    }
    let names = || -> Result<Option<String>> {
        Ok(db::value(
            db,
            "SELECT group_concat(name, ', ' ORDER BY name)
             FROM item_readers JOIN users ON users.id = user_id WHERE item_id = ?",
            [id],
        )?
        .flatten())
    };
    let old_names = names()?;
    db.execute("DELETE FROM item_readers WHERE item_id = ?", [id])?;
    for &reader in &new {
        let is_member = "SELECT 1 FROM memberships WHERE user_id = ? AND project_id = ?";
        if !old.contains(&reader) && !db::exists(db, is_member, [reader, project_id])? {
            return Err(invalid("It can only be shared with people in this project."));
        }
        db.execute("INSERT INTO item_readers (item_id, user_id) VALUES (?, ?)", [id, reader])?;
    }
    if history == History::Record {
        record(db, id, user.id, "readers", old_names.as_deref(), names()?.as_deref())?;
    }
    Ok(true)
}

/// Lines of history that name another work item.
const CONNECTIONS: &str = "'created', 'parent_id', 'waits_for', 'relates_to', 'duplicates', 'duplicated_by',
                           'caused_by', 'causes'";

/// Takes the title of work that has become private out of the history of everything it was connected to.
fn forget_title_elsewhere(db: &Connection, id: i64) -> Result<()> {
    let key: String = db.query_row(
        "SELECT key || '-' || number FROM items JOIN projects ON projects.id = project_id WHERE items.id = ?",
        [id],
        |row| row.get(0),
    )?;
    for column in ["old_value", "new_value"] {
        db.execute(
            &format!(
                "UPDATE activity SET {column} = ?1 || ' (private)'
                 WHERE field IN ({CONNECTIONS}) AND substr({column}, 1, length(?1) + 1) = ?1 || ' ' AND item_id <> ?2"
            ),
            params![key, id],
        )?;
    }
    Ok(())
}

fn change_helpers(
    db: &Connection,
    user: &User,
    id: i64,
    project_id: i64,
    given: &Value,
    history: History,
) -> Result<bool> {
    let new: BTreeSet<i64> =
        serde_json::from_value(given.clone()).map_err(|_| invalid("Helpers must be a list of numbers."))?;
    let old: BTreeSet<i64> = db
        .prepare_cached("SELECT user_id FROM item_helpers WHERE item_id = ?")?
        .query_map([id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if new == old {
        return Ok(false);
    }
    let names = || -> Result<Option<String>> {
        Ok(db::value(
            db,
            "SELECT group_concat(name, ', ' ORDER BY name)
             FROM item_helpers JOIN users ON users.id = user_id WHERE item_id = ?",
            [id],
        )?
        .flatten())
    };
    let old_names = names()?;
    db.execute("DELETE FROM item_helpers WHERE item_id = ?", [id])?;
    for &helper in &new {
        // Someone who has since become a viewer can stay, like an assignee.
        if !old.contains(&helper) {
            checked_value(db, project_id, "assignee_id", &json!(helper))?;
        }
        db.execute("INSERT INTO item_helpers (item_id, user_id) VALUES (?, ?)", [id, helper])?;
    }
    if history == History::Record {
        record(db, id, user.id, "helpers", old_names.as_deref(), names()?.as_deref())?;
    }
    if history != History::SkipAndTellNobody {
        for &helper in new.difference(&old) {
            notifications::assigned(db, id, user.id, helper)?;
        }
    }
    Ok(true)
}

fn to_sql(value: &Value) -> rusqlite::types::Value {
    match value {
        Value::Number(number) if number.is_i64() => number.as_i64().into(),
        Value::Number(number) => number.as_f64().into(),
        Value::String(text) => text.clone().into(),
        Value::Bool(is_so) => (*is_so).into(),
        _ => rusqlite::types::Value::Null,
    }
}

/// How a value reads in the history: names rather than numbers.
fn readable(db: &Connection, field: &str, value: &Value) -> Result<Option<String>> {
    let sql = match field {
        "state_id" => "SELECT name FROM states WHERE id = ?",
        "team_id" => "SELECT name FROM teams WHERE id = ?",
        "sprint_id" => "SELECT name FROM sprints WHERE id = ?",
        "interval_id" => "SELECT name FROM intervals WHERE id = ?",
        "milestone_id" => "SELECT name FROM milestones WHERE id = ?",
        "release_id" => "SELECT name FROM releases WHERE id = ?",
        "module_id" => "SELECT name FROM modules WHERE id = ?",
        "assignee_id" => "SELECT name FROM users WHERE id = ?",
        "skill_id" => "SELECT name FROM skills WHERE id = ?",
        "parent_id" => {
            &format!("SELECT {NAME} FROM items JOIN projects ON projects.id = project_id WHERE items.id = ?")
        }
        _ => {
            return Ok(match value {
                Value::Null => None,
                Value::String(text) => Some(text.clone()),
                Value::Number(number) => number.as_f64().map(|number| number.to_string()),
                Value::Bool(is_so) => Some(if *is_so { "yes" } else { "no" }.to_owned()),
                other => Some(other.to_string()),
            });
        }
    };
    match value.as_i64() {
        Some(id) => Ok(db::value(db, sql, [id])?),
        None => Ok(None),
    }
}

/// Where a dragged card landed.
#[derive(Deserialize)]
pub struct Move {
    /// The card it was dropped in front of, or nothing for the end of the list.
    before_id: Option<i64>,
    /// Other fields that changed with the move, such as `state_id` or `sprint_id`.
    #[serde(default)]
    changes: Map<String, Value>,
}

pub async fn move_item(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(to): Json<Move>,
) -> Result<Json<Value>> {
    let mut db = app.db();
    let tx = db.transaction()?;
    let project_id = project_of_item(&tx, id)?;
    require_role(&tx, &user, project_id, Role::Member)?;
    apply_changes(&tx, &user, id, to.changes, History::Record)?;
    if to.before_id != Some(id) {
        let rank = match rank_before(&tx, project_id, id, to.before_id)? {
            Some(rank) => rank,
            // Repeated moves into the same gap eventually use it up, so space everything out again.
            None => {
                tx.execute(
                    "UPDATE items SET rank = spaced.position FROM
                       (SELECT id, row_number() OVER (ORDER BY rank, id) AS position
                        FROM items WHERE project_id = ?1) AS spaced
                     WHERE items.id = spaced.id",
                    [project_id],
                )?;
                rank_before(&tx, project_id, id, to.before_id)?.ok_or_else(|| internal("no room to rank item"))?
            }
        };
        tx.execute("UPDATE items SET rank = ? WHERE id = ?", params![rank, id])?;
    }
    tx.commit()?;
    Ok(Json(json!({ "ok": true })))
}

/// A rank that sorts just before another item, or None if there is no space left there.
fn rank_before(db: &Connection, project_id: i64, moving: i64, before_id: Option<i64>) -> Result<Option<f64>> {
    let Some(before_id) = before_id else {
        let last: Option<f64> = db::value(
            db,
            "SELECT coalesce(max(rank), 0) FROM items WHERE project_id = ? AND id <> ?",
            [project_id, moving],
        )?;
        return Ok(last.map(|rank| rank + 1.0));
    };
    let after: f64 = db::value(db, "SELECT rank FROM items WHERE id = ? AND project_id = ?", [before_id, project_id])?
        .ok_or_else(|| not_found("The card you dropped this next to"))?;
    let before: Option<f64> = db::value::<Option<f64>>(
        db,
        "SELECT max(rank) FROM items WHERE project_id = ?1 AND id <> ?2 AND id <> ?3
           AND (rank < ?4 OR (rank = ?4 AND id < ?3))",
        params![project_id, moving, before_id, after],
    )?
    .flatten();
    let before = before.unwrap_or(after - 2.0);
    let middle = before + (after - before) / 2.0;
    Ok((before < middle && middle < after).then_some(middle))
}
