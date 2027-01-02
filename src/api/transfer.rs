//! Moving work to another project.
//!
//! The work item stays the same row in the database, so its comments, files, recorded time and history go with it.
//! Statuses, labels and a project's own fields are matched by name. Whatever has no match is left behind,
//! and the history says what it was.

use axum::Json;
use axum::extract::{Path, State};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::items::{self, family, key_and_title, project_of_item, record, record_quietly};
use super::sprints;
use crate::auth::{Role, User, require_role};
use crate::error::{Result, invalid};
use crate::{App, db};

/// Keeps one request from holding up everyone else for long.
const MOST_AT_ONCE: usize = 500;

#[derive(Deserialize)]
pub struct Transfer {
    /// Where the work should go.
    project_id: i64,
    /// Whether the work inside it goes too.
    #[serde(default)]
    with_children: bool,
    /// Only says what would happen.
    #[serde(default)]
    is_check: bool,
}

/// Moves the work, and returns its new `key` and a sentence for each thing that had to change.
pub async fn transfer(
    State(app): State<App>,
    user: User,
    Path(id): Path<i64>,
    Json(request): Json<Transfer>,
) -> Result<Json<Value>> {
    let to = request.project_id;
    let mut db = app.db();
    let tx = db.transaction()?;
    let from = project_of_item(&tx, id)?;
    require_role(&tx, &user, from, Role::Member)?;
    require_role(&tx, &user, to, Role::Member)?;
    if from == to {
        return Err(invalid("It is already in that project."));
    }
    // Everything inside goes too, even what this person can't see. It stays private.
    db::view_as(&tx, db::ITSELF)?;
    let moving = if request.with_children { family(&tx, id)? } else { vec![id] };
    if moving.len() > MOST_AT_ONCE {
        return Err(invalid(format!("Move at most {MOST_AT_ONCE} work items at once.")));
    }
    let to_name = db::value(&tx, "SELECT name FROM projects WHERE id = ?", [to])?.unwrap_or_default();
    let mut mover = Mover { db: &tx, user: &user, from, to, to_name, moving: &moving, changes: Vec::new() };
    mover.leave_family(id)?;
    for &item in &moving {
        mover.move_item(item)?;
    }
    mover.loosen_dependencies()?;
    let changes = mover.changes;
    sprints::snapshot_active(&tx, from)?;
    sprints::snapshot_active(&tx, to)?;
    let key = key(&tx, id)?;
    // Without this, everything above is undone.
    if !request.is_check {
        tx.commit()?;
    }
    Ok(Json(json!({ "key": key, "changes": changes })))
}

fn key(db: &Connection, id: i64) -> Result<String> {
    let sql = "SELECT key || '-' || number FROM items JOIN projects ON projects.id = project_id WHERE items.id = ?";
    Ok(db.query_row(sql, [id], |row| row.get(0))?)
}

struct Mover<'a> {
    db: &'a Connection,
    user: &'a User,
    from: i64,
    to: i64,
    to_name: String,
    /// The ids of all the work that is moving.
    moving: &'a [i64],
    /// What to tell the person, without repeats.
    changes: Vec<String>,
}

/// What we need to know about a work item before it moves. Names are used to find a match.
struct Before {
    number: i64,
    item_type: String,
    state: String,
    category: String,
    team: String,
    sprint: Option<String>,
    interval: Option<String>,
    milestone: Option<String>,
    work_type: Option<String>,
    assignee_id: Option<i64>,
    assignee: Option<String>,
}

impl Mover<'_> {
    fn say(&mut self, change: String) {
        if !self.changes.contains(&change) {
            self.changes.push(change);
        }
    }

    /// Adds to the history without telling followers, who hear about the move itself.
    fn note(&self, item: i64, field: &str, old: Option<&str>, new: Option<&str>) -> Result<()> {
        if old != new {
            record_quietly(self.db, item, self.user.id, field, old, new)?;
        }
        Ok(())
    }

    /// Finds the id of something in the new project. `sql` is given the project and the name to match.
    fn find(&self, sql: &str, name: &str) -> Result<Option<i64>> {
        Ok(self.db.prepare_cached(sql)?.query_row(params![self.to, name], |row| row.get(0)).optional()?)
    }

    /// Takes the work out of its parent, and leaves behind any children that aren't moving.
    fn leave_family(&mut self, id: i64) -> Result<()> {
        let parent: Option<i64> = db::value(
            self.db,
            "SELECT parent_id FROM items WHERE id = ? AND parent_id IN (SELECT id FROM live_items)",
            [id],
        )?;
        if let Some(parent) = parent.map(|parent| key_and_title(self.db, parent)).transpose()?.flatten() {
            self.note(id, "parent_id", Some(&parent), None)?;
            self.say(format!("It is no longer inside {parent}."));
        }
        let name = key_and_title(self.db, id)?;
        let moving = json!(self.moving).to_string();
        let children: Vec<(i64, bool)> = self
            .db
            .prepare(
                "UPDATE items SET parent_id = NULL
                 WHERE parent_id IN (SELECT value FROM json_each(?1)) AND id NOT IN (SELECT value FROM json_each(?1))
                 RETURNING id, deleted_at IS NULL",
            )?
            .query_map([moving], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for &(child, _) in &children {
            self.note(child, "parent_id", name.as_deref(), None)?;
        }
        match children.iter().filter(|(_, is_live)| *is_live).count() {
            0 => {}
            1 => self.say("The work item inside it stays here, without a parent.".to_owned()),
            count => self.say(format!("The {count} work items inside it stay here, without a parent.")),
        }
        Ok(())
    }

    fn read(&self, id: i64) -> Result<Before> {
        Ok(self.db.query_row(
            "SELECT number, type, states.name, category, teams.name,
                    (SELECT name FROM sprints WHERE id = sprint_id), (SELECT name FROM intervals WHERE id = interval_id),
                    (SELECT name FROM work_types WHERE id = work_type_id), assignee_id,
                    (SELECT name FROM users WHERE id = assignee_id),
                    (SELECT name FROM milestones WHERE id = milestone_id)
             FROM items JOIN states ON states.id = state_id JOIN teams ON teams.id = team_id WHERE items.id = ?",
            [id],
            |row| {
                Ok(Before {
                    number: row.get(0)?,
                    item_type: row.get(1)?,
                    state: row.get(2)?,
                    category: row.get(3)?,
                    team: row.get(4)?,
                    sprint: row.get(5)?,
                    interval: row.get(6)?,
                    work_type: row.get(7)?,
                    assignee_id: row.get(8)?,
                    assignee: row.get(9)?,
                    milestone: row.get(10)?,
                })
            },
        )?)
    }

    fn move_item(&mut self, id: i64) -> Result<()> {
        let (db, to) = (self.db, self.to);
        let before = self.read(id)?;
        let old_key = key(db, id)?;

        // A column that means the same matters more than one with the same name.
        let (state_id, state): (i64, String) = db.query_row(
            "SELECT id, name FROM states WHERE project_id = ?
             ORDER BY category = ? DESC, name = ? COLLATE NOCASE DESC, position LIMIT 1",
            params![to, before.category, before.state],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        // Work that stays in a column of the same name has been there as long as it was.
        if state.to_lowercase() != before.state.to_lowercase() {
            db.execute(&format!("UPDATE items SET state_since = {} WHERE id = ?", db::NOW), [id])?;
            self.note(id, "state_id", Some(&before.state), Some(&state))?;
            self.say(format!("The status {} becomes {state}.", before.state));
        }
        let (team_id, team): (i64, String) = db.query_row(
            "SELECT id, name FROM teams WHERE project_id = ? ORDER BY name = ? COLLATE NOCASE DESC, id LIMIT 1",
            params![to, before.team],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if team.to_lowercase() != before.team.to_lowercase() {
            self.note(id, "team_id", Some(&before.team), Some(&team))?;
            self.say(format!("The team {} becomes {team}.", before.team));
        }
        for (field, what, name) in [
            ("sprint_id", "sprint", &before.sprint),
            ("interval_id", "Planning Interval", &before.interval),
            ("milestone_id", "milestone", &before.milestone),
        ] {
            if let Some(name) = name {
                self.note(id, field, Some(name), None)?;
                self.say(format!("It leaves the {what} {name}."));
            }
        }
        let mut work_type_id = None;
        if let Some(name) = &before.work_type {
            let same = "SELECT id FROM work_types WHERE project_id = ? AND name = ? AND base = ?";
            work_type_id = db::value::<i64>(db, same, params![to, name, before.item_type])?;
            if work_type_id.is_none() {
                self.note(id, "type", Some(name), Some(&before.item_type))?;
                self.say(format!("The type {name} becomes {}, as {} doesn't have it.", before.item_type, self.to_name));
            }
        }
        let can_work = "SELECT 1 FROM memberships WHERE user_id = ? AND project_id = ? AND role <> 'viewer'";
        let assignee_id = match before.assignee_id {
            Some(person) if db::exists(db, can_work, [person, to])? => Some(person),
            _ => None,
        };
        if let Some(name) = before.assignee.filter(|_| assignee_id.is_none()) {
            self.note(id, "assignee_id", Some(&name), None)?;
            self.say(format!("{name} is no longer assigned, as they can't change work in {}.", self.to_name));
        }

        // Work that comes back gets the number it had.
        let old_number = "DELETE FROM old_numbers WHERE project_id = ? AND item_id = ? RETURNING number";
        let number = match db::value(db, old_number, [to, id])? {
            Some(number) => number,
            None => items::take_number(db, to)?,
        };
        db.execute(
            &format!(
                "UPDATE items SET project_id = ?1, number = ?2, state_id = ?3, team_id = ?4, work_type_id = ?5,
                        assignee_id = ?6, sprint_id = NULL, interval_id = NULL, milestone_id = NULL,
                        repeat_id = NULL,
                        parent_id = iif(parent_id IN (SELECT value FROM json_each(?7)), parent_id, NULL),
                        rank = (SELECT coalesce(max(rank), 0) + 1 FROM items WHERE project_id = ?1),
                        updated_at = {} WHERE id = ?8",
                db::NOW
            ),
            params![to, number, state_id, team_id, work_type_id, assignee_id, json!(self.moving).to_string(), id],
        )?;
        db.execute(
            "INSERT INTO old_numbers (project_id, number, item_id) VALUES (?, ?, ?)",
            [self.from, before.number, id],
        )?;
        let left_behind: Vec<String> = db
            .prepare_cached(
                "DELETE FROM item_helpers WHERE item_id = ?1 AND user_id NOT IN
                     (SELECT user_id FROM memberships WHERE project_id = ?2 AND role <> 'viewer')
                 RETURNING (SELECT name FROM users WHERE id = user_id)",
            )?
            .query_map([id, to], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for name in left_behind {
            self.note(id, "helpers", Some(&name), None)?;
            self.say(format!("{name} is no longer helping, as they can't change work in {}.", self.to_name));
        }
        self.match_labels(id)?;
        self.match_fields(id)?;
        // Last, so that it is at the top of the history.
        record(db, id, self.user.id, "project", Some(&old_key), Some(&key(db, id)?))
    }

    fn match_labels(&mut self, id: i64) -> Result<()> {
        let old: Vec<String> = self
            .db
            .prepare_cached(
                "DELETE FROM item_labels WHERE item_id = ? RETURNING (SELECT name FROM labels WHERE id = label_id)",
            )?
            .query_map([id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for name in old {
            let same = "SELECT id FROM labels WHERE project_id = ?1 AND name = ?2 COLLATE NOCASE
                        ORDER BY name = ?2 DESC LIMIT 1";
            match self.find(same, &name)? {
                Some(label) => {
                    self.db
                        .execute("INSERT OR IGNORE INTO item_labels (item_id, label_id) VALUES (?, ?)", [id, label])?;
                }
                None => {
                    self.note(id, "label", Some(&name), None)?;
                    self.say(format!("The label {name} is left behind, as {} doesn't have it.", self.to_name));
                }
            }
        }
        Ok(())
    }

    fn match_fields(&mut self, id: i64) -> Result<()> {
        type Filled = (i64, String, String, String, rusqlite::types::Value);
        let filled: Vec<Filled> = self
            .db
            .prepare_cached(
                "SELECT field_id, name, kind, text, value FROM field_texts WHERE item_id = ? ORDER BY position",
            )?
            .query_map([id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (old_field, name, kind, text, value) in filled {
            self.db.execute("DELETE FROM field_values WHERE item_id = ? AND field_id = ?", [id, old_field])?;
            let same = "SELECT id FROM fields WHERE project_id = ? AND name = ? AND kind = ?";
            let field: Option<i64> = db::value(self.db, same, params![self.to, name, kind])?;
            let value = match field {
                Some(field) if kind == "choice" => {
                    let same = "SELECT id FROM field_options WHERE field_id = ? AND name = ?";
                    db::value::<i64>(self.db, same, params![field, text])?.map(Into::into)
                }
                _ => Some(value),
            };
            if let (Some(field), Some(value)) = (field, value) {
                self.db.execute(
                    "INSERT INTO field_values (item_id, field_id, value) VALUES (?, ?, ?)",
                    params![id, field, value],
                )?;
            } else {
                self.note(id, &format!("field:{name}"), Some(&text), None)?;
                self.say(format!("{name} ({text}) is left behind, as {} has nowhere for it.", self.to_name));
            }
        }
        Ok(())
    }

    /// Only work in the same project can hold up dates, so waiting for other work becomes a plain link.
    fn loosen_dependencies(&mut self) -> Result<()> {
        let pairs: Vec<(i64, i64)> = self
            .db
            .prepare(
                "DELETE FROM dependencies
                 WHERE (item_id IN (SELECT value FROM json_each(?1))) <> (waits_for_id IN (SELECT value FROM json_each(?1)))
                 RETURNING item_id, waits_for_id",
            )?
            .query_map([json!(self.moving).to_string()], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (waiting, other) in pairs {
            let (waiting_name, other_name) = (key_and_title(self.db, waiting)?, key_and_title(self.db, other)?);
            self.note(waiting, "waits_for", other_name.as_deref(), None)?;
            let (from, kind, to) = super::links::stored(waiting, "relates_to", other)?;
            let sql = "INSERT OR IGNORE INTO links (item_id, kind, other_id) VALUES (?, ?, ?)";
            if self.db.execute(sql, params![from, kind, to])? > 0 {
                self.note(waiting, kind, None, other_name.as_deref())?;
                self.note(other, kind, None, waiting_name.as_deref())?;
            }
            // Nothing in the bin is worth mentioning.
            let stays = if self.moving.contains(&waiting) { (other, other_name) } else { (waiting, waiting_name) };
            if let (stays, Some(name)) = stays
                && db::exists(self.db, "SELECT 1 FROM live_items WHERE id = ?", [stays])?
            {
                self.say(format!(
                    "The link with {name} becomes “relates to”, as work can only wait for work in its own project."
                ));
            }
        }
        Ok(())
    }
}
